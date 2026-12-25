//! Instalar un modpack (Modrinth `.mrpack` o zip de CurseForge) como una instancia nueva: con su versión de Minecraft y su loader,
//! los archivos que pide y las carpetas de configuración que trae (`overrides`).

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::models::instance::{Instance, ModLoader};
use crate::models::modrinth::{InstalledMod, InstalledModsIndex};
use crate::services::file_downloader::{download, sha1_file, DownloadOptions};
use crate::services::http::HttpClient;
use crate::services::instances::{change_version, sanitize_name, unique_name};
use crate::services::mod_installer::{load_index, save_index, CfCatalog, CurseForge, ModCatalog, Modrinth};
use crate::services::paths::Paths;

/// Un archivo que el modpack pide bajar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFile {
    /// Dónde va, dentro de la carpeta del juego (por ejemplo `mods/sodium.jar`).
    pub path: String,
    /// Las direcciones de descarga (vacío si no se puede bajar desde afuera).
    pub urls: Vec<String>,
    pub sha1: Option<String>,
    pub size: u64,
    /// Para anotar el mod en `mods.json` (solo CurseForge): (proyecto, archivo).
    pub curseforge: Option<(i32, i32)>,
}

#[derive(Debug, Clone)]
pub struct PackPlan {
    pub mc_version: String,
    pub loader: ModLoader,
    pub loader_version: Option<String>,
    pub files: Vec<PackFile>,
    /// Las carpetas del zip cuyo contenido se copia tal cual a la carpeta del juego.
    pub override_dirs: Vec<String>,
}

/// De dónde viene el modpack, para anotarlo en la instancia.
#[derive(Debug, Clone, Default)]
pub struct PackOrigin {
    pub source: String,
    pub project_id: String,
    pub version_id: String,
    pub version_name: String,
}

/// Una ruta relativa segura: sin `..`, sin raíz ni letra de unidad. Lo que viene de un modpack ajeno no puede salirse de la instancia.
pub fn safe_relative(path: &str) -> Option<PathBuf> {
    let normalized = path.replace('\\', "/");
    let candidate = Path::new(&normalized);
    let ok = !normalized.is_empty() && candidate.components().all(|c| matches!(c, Component::Normal(_))) && !normalized.contains(':');
    ok.then(|| candidate.to_path_buf())
}

/// Lee `modrinth.index.json`.
pub fn parse_mrpack_index(json: &str) -> Result<PackPlan, String> {
    let root: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| format!("El modpack está dañado: {e}"))?;
    let deps = &root["dependencies"];
    let mc_version = deps["minecraft"].as_str().ok_or("El modpack no indica la versión de Minecraft.")?.to_string();
    let (loader, loader_version) = [("fabric-loader", ModLoader::Fabric), ("quilt-loader", ModLoader::Quilt), ("forge", ModLoader::Forge), ("neoforge", ModLoader::NeoForge)]
        .iter()
        .find_map(|(key, loader)| deps[*key].as_str().map(|v| (*loader, Some(v.to_string()))))
        .unwrap_or((ModLoader::Vanilla, None));
    let files = root["files"]
        .as_array()
        .into_iter()
        .flatten()
        // Lo que el modpack marca como "no sirve en el cliente" (por ejemplo, mods solo de servidor) se saltea.
        .filter(|f| f["env"]["client"].as_str() != Some("unsupported"))
        .filter_map(|f| {
            let path = f["path"].as_str()?.to_string();
            safe_relative(&path)?;
            let urls = f["downloads"].as_array()?.iter().filter_map(|u| u.as_str()).filter(|u| u.starts_with("https://")).map(str::to_string).collect();
            Some(PackFile { path, urls, sha1: f["hashes"]["sha1"].as_str().map(str::to_string), size: f["fileSize"].as_u64().unwrap_or(0), curseforge: None })
        })
        .collect();
    Ok(PackPlan { mc_version, loader, loader_version, files, override_dirs: vec!["overrides".into(), "client-overrides".into()] })
}

/// Lee `manifest.json` de CurseForge: el plan sin archivos (se resuelven aparte) y la lista de (proyecto, archivo).
pub fn parse_cf_manifest(json: &str) -> Result<(PackPlan, Vec<(i32, i32)>), String> {
    let root: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| format!("El modpack está dañado: {e}"))?;
    let mc_version = root["minecraft"]["version"].as_str().ok_or("El modpack no indica la versión de Minecraft.")?.to_string();
    let loaders = root["minecraft"]["modLoaders"].as_array().cloned().unwrap_or_default();
    let chosen = loaders.iter().find(|l| l["primary"] == true).or_else(|| loaders.first()).and_then(|l| l["id"].as_str());
    let (loader, loader_version) = match chosen.and_then(|id| id.split_once('-')) {
        Some(("forge", v)) => (ModLoader::Forge, Some(v.to_string())),
        Some(("fabric", v)) => (ModLoader::Fabric, Some(v.to_string())),
        Some(("quilt", v)) => (ModLoader::Quilt, Some(v.to_string())),
        Some(("neoforge", v)) => (ModLoader::NeoForge, Some(v.to_string())),
        _ => (ModLoader::Vanilla, None),
    };
    let ids = root["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["required"] != false)
        .filter_map(|f| Some((i32::try_from(f["projectID"].as_i64()?).ok()?, i32::try_from(f["fileID"].as_i64()?).ok()?)))
        .collect();
    let overrides = root["overrides"].as_str().filter(|o| safe_relative(o).is_some()).unwrap_or("overrides").to_string();
    Ok((PackPlan { mc_version, loader, loader_version, files: Vec::new(), override_dirs: vec![overrides] }, ids))
}

/// Copia las carpetas `override_dirs` del zip a la carpeta del juego y devuelve las rutas (relativas, con `/`) que trae el pack.
/// Con `keep` se puede pedir que un archivo que ya existe no se pise (al actualizar: la configuración del usuario se respeta).
fn extract_overrides(archive: &Path, dirs: &[String], game_dir: &Path, keep: &dyn Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("El modpack está dañado: {e}"))?;
    let mut listed = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let Some(relative) = dirs.iter().find_map(|d| name.strip_prefix(&format!("{d}/"))) else { continue };
        let Some(path) = safe_relative(relative) else { continue };
        let dest = game_dir.join(path);
        listed.push(relative.to_string());
        if dest.exists() && keep(relative) {
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&dest).map_err(|e| format!("No se pudo copiar {name}: {e}"))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("No se pudo copiar {name}: {e}"))?;
    }
    Ok(listed)
}

/// El archivo de la instancia con la lista de lo que puso el modpack: al actualizar se sabe qué se puede quitar.
const FILE_LIST: &str = "modpack-files.json";

fn read_file_list(paths: &Paths, instance: &Instance) -> Vec<String> {
    std::fs::read_to_string(instance.instance_dir(paths).join(FILE_LIST)).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or_default()
}

fn write_file_list(paths: &Paths, instance: &Instance, mut files: Vec<String>) {
    files.sort();
    files.dedup();
    if let Ok(text) = serde_json::to_string_pretty(&files) {
        let _ = std::fs::write(instance.instance_dir(paths).join(FILE_LIST), text);
    }
}

/// Solo se pueden actualizar los modpacks que Velin instaló (hay que saber qué archivos puso).
pub fn can_update(paths: &Paths, instance: &Instance) -> bool {
    !instance.modpack_source.is_empty() && !instance.modpack_project_id.is_empty() && instance.instance_dir(paths).join(FILE_LIST).is_file()
}

/// Las carpetas donde el modpack manda: ahí un archivo suyo se reemplaza. Lo demás (configuraciones, opciones) solo se agrega si falta.
fn is_managed(relative: &str) -> bool {
    ["mods/", "resourcepacks/", "shaderpacks/", "datapacks/", "kubejs/", "scripts/"].iter().any(|d| relative.to_ascii_lowercase().starts_with(d))
}

/// Aplica una versión nueva del modpack sobre una instancia. Conserva mundos, opciones, configuraciones y los mods agregados a mano.
/// Lo que el pack viejo tenía y el nuevo no, va a `modpack-update-trash` (no se borra). Devuelve lo que hay que bajar a mano.
pub fn update_instance(
    paths: &Paths,
    instance: &mut Instance,
    plan: &PackPlan,
    archive: &Path,
    origin: &PackOrigin,
    fetch: &mut dyn FnMut(&PackFile, &Path) -> Result<(), String>,
    status: &mut dyn FnMut(&str),
) -> Result<Vec<String>, String> {
    if !can_update(paths, instance) {
        return Err("Esta instancia no se puede actualizar: no se instaló como modpack desde Velin.".to_string());
    }
    let game = instance.game_dir(paths);
    let old = read_file_list(paths, instance);
    // Primero se baja todo lo nuevo: si falla a la mitad, todavía no se quitó nada.
    let (mut listed, mut skipped, total) = (Vec::new(), Vec::new(), plan.files.len());
    let mut index = load_index(paths, instance);
    for (i, file) in plan.files.iter().enumerate() {
        let relative = safe_relative(&file.path).ok_or("El modpack trae una ruta inválida.")?;
        listed.push(file.path.replace('\\', "/"));
        let dest = game.join(&relative);
        let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_string();
        let same = dest.is_file() && file.sha1.as_ref().map_or(false, |h| sha1_file(&dest).map_or(false, |x| x.eq_ignore_ascii_case(h)));
        if file.urls.is_empty() && !dest.is_file() {
            skipped.push(name.clone());
            continue;
        }
        if !same && !file.urls.is_empty() {
            status(&format!("Actualizando archivos ({}/{total})...", i + 1));
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fetch(file, &dest)?;
        }
        if let Some((project, file_id)) = file.curseforge {
            index.mods.retain(|m| !(m.source == "curseforge" && m.project_id == project.to_string()));
            index.mods.push(InstalledMod { source: "curseforge".into(), project_id: project.to_string(), version_id: file_id.to_string(), filename: name, sha1: file.sha1.clone().unwrap_or_default(), ..InstalledMod::default() });
        }
    }
    status("Copiando configuraciones...");
    listed.extend(extract_overrides(archive, &plan.override_dirs, &game, &|relative| !is_managed(relative))?);

    // Lo que ya no está en el pack se aparta.
    let trash = instance.instance_dir(paths).join("modpack-update-trash");
    for relative in old.iter().filter(|o| is_managed(o) && !listed.iter().any(|n| n.eq_ignore_ascii_case(o))) {
        let Some(path) = safe_relative(relative) else { continue };
        let source = game.join(&path);
        // Si el usuario lo había desactivado, también se aparta esa versión.
        for candidate in [source.clone(), PathBuf::from(format!("{}.disabled", source.display()))] {
            if candidate.is_file() {
                let dest = trash.join(&path).with_file_name(candidate.file_name().unwrap_or_default());
                if let Some(parent) = dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::remove_file(&dest);
                let _ = std::fs::rename(&candidate, &dest);
            }
        }
        index.mods.retain(|m| !relative.ends_with(&format!("/{}", m.filename)));
    }

    let loader_version = plan.loader_version.clone();
    change_version(paths, instance, &plan.mc_version, plan.loader, loader_version.as_deref())?;
    instance.modpack_source = origin.source.clone();
    instance.modpack_project_id = origin.project_id.clone();
    instance.modpack_version_id = origin.version_id.clone();
    instance.modpack_version_name = origin.version_name.clone();
    instance.save(paths).map_err(|e| format!("No se pudo guardar la instancia: {e}"))?;
    write_file_list(paths, instance, listed);
    let _ = save_index(paths, instance, &index);
    Ok(skipped)
}

fn read_zip_text(archive: &Path, name: &str) -> Result<String, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("El modpack está dañado: {e}"))?;
    let mut entry = zip.by_name(name).map_err(|_| format!("El modpack no trae {name}."))?;
    let mut text = String::new();
    entry.read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

/// Crea la instancia: baja los archivos, copia las configuraciones y recién al final la guarda (si algo falla, no queda a medias).
/// Devuelve el nombre de la instancia y los archivos que no se pudieron bajar desde afuera.
#[allow(clippy::too_many_arguments)]
pub fn build_instance(
    paths: &Paths,
    base_name: &str,
    plan: &PackPlan,
    archive: &Path,
    origin: &PackOrigin,
    defaults: (i32, &str),
    fetch: &mut dyn FnMut(&PackFile, &Path) -> Result<(), String>,
    status: &mut dyn FnMut(&str),
) -> Result<(String, Vec<String>), String> {
    let wanted = sanitize_name(base_name);
    let name = unique_name(paths, if wanted.trim().is_empty() { "Modpack" } else { wanted.trim() });
    let instance = Instance {
        name: name.clone(),
        mc_version: plan.mc_version.clone(),
        loader: plan.loader,
        loader_version: plan.loader_version.clone(),
        ram_mb: defaults.0,
        username: defaults.1.to_string(),
        modpack_source: origin.source.clone(),
        modpack_project_id: origin.project_id.clone(),
        modpack_version_id: origin.version_id.clone(),
        modpack_version_name: origin.version_name.clone(),
        ..Instance::default()
    };
    let game = instance.game_dir(paths);
    let result = (|| {
        std::fs::create_dir_all(&game).map_err(|e| format!("No se pudo crear la instancia: {e}"))?;
        let (mut skipped, mut index, total) = (Vec::new(), InstalledModsIndex::default(), plan.files.len());
        for (i, file) in plan.files.iter().enumerate() {
            let relative = safe_relative(&file.path).ok_or("El modpack trae una ruta inválida.")?;
            if file.urls.is_empty() {
                skipped.push(file.path.rsplit('/').next().unwrap_or(&file.path).to_string());
                continue;
            }
            status(&format!("Descargando archivos ({}/{total})...", i + 1));
            let dest = game.join(&relative);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fetch(file, &dest)?;
            if let Some((project, file_id)) = file.curseforge {
                index.mods.push(InstalledMod {
                    source: "curseforge".into(),
                    project_id: project.to_string(),
                    version_id: file_id.to_string(),
                    filename: file.path.rsplit('/').next().unwrap_or_default().to_string(),
                    sha1: file.sha1.clone().unwrap_or_default(),
                    ..InstalledMod::default()
                });
            }
        }
        status("Copiando configuraciones...");
        let mut listed: Vec<String> = plan.files.iter().map(|f| f.path.replace('\\', "/")).collect();
        listed.extend(extract_overrides(archive, &plan.override_dirs, &game, &|_| false)?);
        instance.save(paths).map_err(|e| format!("No se pudo guardar la instancia: {e}"))?;
        write_file_list(paths, &instance, listed);
        if !index.mods.is_empty() {
            let _ = save_index(paths, &instance, &index);
        }
        Ok(skipped)
    })();
    match result {
        Ok(skipped) => Ok((name, skipped)),
        Err(e) => {
            let _ = std::fs::remove_dir_all(instance.instance_dir(paths));
            Err(e)
        }
    }
}

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("velin-{}-{name}", std::process::id()))
}

fn fetch_with(client: &HttpClient, file: &PackFile, dest: &Path) -> Result<(), String> {
    let options = DownloadOptions { expected_sha1: file.sha1.clone().filter(|h| !h.is_empty()), expected_size: file.size, ..DownloadOptions::default() };
    let mut last = String::from("sin direcciones");
    for url in &file.urls {
        match download(client, url, dest, &options, &mut |_, _| {}) {
            Ok(()) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("No se pudo bajar {}: {last}", file.path))
}

/// Un modpack ya bajado y leído, listo para instalar o actualizar. El archivo temporal se borra solo.
struct Prepared {
    client: HttpClient,
    archive: PathBuf,
    plan: PackPlan,
    origin: PackOrigin,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.archive);
    }
}

/// Baja la versión elegida de un modpack de Modrinth (o la más nueva estable).
fn prepare_modrinth(project_id: &str, chosen: Option<crate::models::modrinth::ModrinthVersion>, status: &mut dyn FnMut(&str)) -> Result<Prepared, String> {
    let modrinth = Modrinth::new();
    let version = match chosen {
        Some(v) => v,
        None => {
            status("Buscando versiones...");
            let versions = modrinth.api.get_project_versions(project_id, None).map_err(|e| e.to_string())?;
            let newest = versions.iter().position(|v| v.version_type == "release").unwrap_or(0);
            versions.into_iter().nth(newest).ok_or("Este modpack no tiene versiones.")?
        }
    };
    let file = version.files.iter().find(|f| f.primary && f.filename.ends_with(".mrpack")).or_else(|| version.files.iter().find(|f| f.filename.ends_with(".mrpack"))).ok_or("Esta versión del modpack no tiene un archivo .mrpack para instalar.")?;
    let mut prepared = Prepared {
        client: modrinth.client.clone(),
        archive: temp_file("modpack.mrpack"),
        plan: parse_empty(),
        origin: PackOrigin { source: "modrinth".into(), project_id: project_id.to_string(), version_id: version.id.clone(), version_name: version.name.clone() },
    };
    status("Descargando el modpack...");
    ModCatalog::fetch(&modrinth, file, &prepared.archive)?;
    prepared.plan = parse_mrpack_index(&read_zip_text(&prepared.archive, "modrinth.index.json")?)?;
    Ok(prepared)
}

/// Lo mismo para CurseForge: además hay que preguntar la dirección y la carpeta de cada archivo.
fn prepare_curseforge(cf_key: &str, project_id: i32, chosen: Option<crate::models::curseforge::CfFile>, status: &mut dyn FnMut(&str)) -> Result<Prepared, String> {
    let cf = CurseForge::new(cf_key)?;
    let latest = match chosen {
        Some(f) => f,
        None => {
            status("Buscando versiones...");
            let mut files = cf.api.get_files(project_id, None, 0).map_err(|e| e.to_string())?;
            files.sort_by(|a, b| b.file_date.cmp(&a.file_date));
            files.iter().find(|f| f.release_type == 1).or_else(|| files.first()).cloned().ok_or("Este modpack no tiene versiones.")?
        }
    };
    let url = cf.download_url(project_id, &latest).ok_or("El autor no permite bajar este modpack desde fuera de CurseForge.")?;
    let mut prepared = Prepared {
        client: cf.client.clone(),
        archive: temp_file("modpack.zip"),
        plan: parse_empty(),
        origin: PackOrigin { source: "curseforge".into(), project_id: project_id.to_string(), version_id: latest.id.to_string(), version_name: latest.display_name.clone() },
    };
    status("Descargando el modpack...");
    CfCatalog::fetch(&cf, &url, &latest, &prepared.archive)?;
    let (mut plan, ids) = parse_cf_manifest(&read_zip_text(&prepared.archive, "manifest.json")?)?;
    resolve_curseforge_files(&cf, &mut plan, ids, status)?;
    prepared.plan = plan;
    Ok(prepared)
}

/// Pregunta a CurseForge dónde está cada archivo del manifiesto y en qué carpeta va.
fn resolve_curseforge_files(cf: &CurseForge, plan: &mut PackPlan, ids: Vec<(i32, i32)>, status: &mut dyn FnMut(&str)) -> Result<(), String> {
    status("Consultando los archivos del modpack...");
    let (mut by_file, mut class_of) = (std::collections::HashMap::new(), std::collections::HashMap::new());
    for chunk in ids.chunks(200) {
        let file_ids: Vec<i32> = chunk.iter().map(|(_, f)| *f).collect();
        for f in cf.api.get_files_by_ids(&file_ids).map_err(|e| e.to_string())? {
            by_file.insert(f.id, f);
        }
        let mod_ids: Vec<i32> = chunk.iter().map(|(p, _)| *p).collect();
        for m in cf.api.get_mods_by_ids(&mod_ids).map_err(|e| e.to_string())? {
            class_of.insert(m.id, m.class_id);
        }
    }
    for (mod_id, file_id) in ids {
        let Some(f) = by_file.get(&file_id) else { continue };
        let folder = match class_of.get(&mod_id).copied().unwrap_or(6) {
            12 => "resourcepacks",
            6552 => "shaderpacks",
            _ => "mods",
        };
        let url = cf.download_url(mod_id, f);
        plan.files.push(PackFile {
            path: format!("{folder}/{}", Path::new(&f.file_name).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
            urls: url.into_iter().filter(|u| u.starts_with("https://")).collect(),
            sha1: f.hashes.iter().find(|h| h.algo == 1).map(|h| h.value.clone()),
            size: f.file_length.max(0) as u64,
            curseforge: (folder == "mods").then_some((mod_id, file_id)),
        });
    }
    Ok(())
}

fn parse_empty() -> PackPlan {
    PackPlan { mc_version: String::new(), loader: ModLoader::Vanilla, loader_version: None, files: Vec::new(), override_dirs: Vec::new() }
}

fn install_prepared(paths: &Paths, defaults: (i32, &str), title: &str, name: &str, p: &Prepared, status: &mut dyn FnMut(&str)) -> Result<(String, Vec<String>), String> {
    build_instance(paths, if name.trim().is_empty() { title } else { name }, &p.plan, &p.archive, &p.origin, defaults, &mut |f, d| fetch_with(&p.client, f, d), status)
}

/// Instala un modpack de Modrinth como instancia nueva.
pub fn install_modrinth(paths: &Paths, defaults: (i32, &str), project_id: &str, title: &str, name: &str, chosen: Option<crate::models::modrinth::ModrinthVersion>, status: &mut dyn FnMut(&str)) -> Result<(String, Vec<String>), String> {
    let prepared = prepare_modrinth(project_id, chosen, status)?;
    install_prepared(paths, defaults, title, name, &prepared, status)
}

/// Instala un modpack de CurseForge como instancia nueva.
#[allow(clippy::too_many_arguments)]
pub fn install_curseforge(paths: &Paths, defaults: (i32, &str), cf_key: &str, project_id: i32, title: &str, name: &str, chosen: Option<crate::models::curseforge::CfFile>, status: &mut dyn FnMut(&str)) -> Result<(String, Vec<String>), String> {
    let prepared = prepare_curseforge(cf_key, project_id, chosen, status)?;
    install_prepared(paths, defaults, title, name, &prepared, status)
}

/// Pasa la instancia de un modpack a la versión elegida (de donde vino: Modrinth o CurseForge).
pub fn update_to(paths: &Paths, instance: &mut Instance, cf_key: &str, choice: crate::services::mod_browser::VersionChoice, status: &mut dyn FnMut(&str)) -> Result<Vec<String>, String> {
    use crate::services::mod_browser::VersionChoice;
    let prepared = match choice {
        VersionChoice::Modrinth(v) => prepare_modrinth(&instance.modpack_project_id, Some(v), status)?,
        VersionChoice::CurseForge(f) => {
            let id = instance.modpack_project_id.parse::<i32>().map_err(|_| "Número de modpack inválido.".to_string())?;
            prepare_curseforge(cf_key, id, Some(f), status)?
        }
    };
    update_instance(paths, instance, &prepared.plan, &prepared.archive, &prepared.origin, &mut |f, d| fetch_with(&prepared.client, f, d), status)
}

/// Importa un archivo como instancia nueva: un `.mrpack` de Modrinth, un zip de modpack de CurseForge o una instancia exportada por
/// Velin. Devuelve el nombre de la instancia y lo que haya que bajar a mano.
pub fn import_file(paths: &Paths, defaults: (i32, &str), cf_key: &str, file: &Path, status: &mut dyn FnMut(&str)) -> Result<(String, Vec<String>), String> {
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let entries: Vec<String> = {
        let zip = zip::ZipArchive::new(std::fs::File::open(file).map_err(|e| e.to_string())?).map_err(|_| "El archivo no es un .zip ni un .mrpack válido.".to_string())?;
        zip.file_names().map(str::to_string).collect()
    };
    let has = |name: &str| entries.iter().any(|e| e == name);
    let pack_name = |json: &str| serde_json::from_str::<Value>(json.trim_start_matches('\u{feff}')).ok().and_then(|v| v["name"].as_str().map(str::to_string)).filter(|n| !n.trim().is_empty());
    let origin = PackOrigin::default();
    if has("modrinth.index.json") {
        let json = read_zip_text(file, "modrinth.index.json")?;
        let plan = parse_mrpack_index(&json)?;
        let client = HttpClient::default();
        let name = pack_name(&json).unwrap_or(stem);
        build_instance(paths, &name, &plan, file, &origin, defaults, &mut |f, d| fetch_with(&client, f, d), status)
    } else if has("instance.json") {
        import_exported(paths, file, status).map(|name| (name, Vec::new()))
    } else if has("manifest.json") {
        let json = read_zip_text(file, "manifest.json")?;
        let (mut plan, ids) = parse_cf_manifest(&json)?;
        let cf = CurseForge::new(cf_key)?;
        resolve_curseforge_files(&cf, &mut plan, ids, status)?;
        let name = pack_name(&json).unwrap_or(stem);
        build_instance(paths, &name, &plan, file, &origin, defaults, &mut |f, d| fetch_with(&cf.client, f, d), status)
    } else {
        Err("Ese archivo no es un modpack ni una instancia exportada por Velin.".to_string())
    }
}

/// Una instancia exportada: se copia entera a una carpeta nueva (con otro nombre si ya hay una igual).
fn import_exported(paths: &Paths, file: &Path, status: &mut dyn FnMut(&str)) -> Result<String, String> {
    let text = read_zip_text(file, "instance.json")?;
    let mut instance: Instance = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("La instancia exportada está dañada: {e}"))?;
    let wanted = sanitize_name(&instance.name);
    instance.name = unique_name(paths, if wanted.trim().is_empty() { "Importada" } else { wanted.trim() });
    // Un Java elegido en otra PC probablemente no exista acá.
    if !instance.java_path.is_empty() && !Path::new(&instance.java_path).is_file() {
        instance.java_path.clear();
    }
    status("Copiando la instancia...");
    let dir = instance.instance_dir(paths);
    let result = (|| {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            let relative = entry.enclosed_name().ok_or_else(|| format!("El archivo trae una ruta no válida: {}", entry.name()))?;
            let dest = dir.join(relative);
            if entry.is_dir() {
                std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                continue;
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::io::copy(&mut entry, &mut std::fs::File::create(&dest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
        instance.save(paths).map_err(|e| format!("No se pudo guardar la instancia: {e}"))
    })();
    match result {
        Ok(()) => Ok(instance.name),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;
    use std::io::Write;

    #[test]
    fn rutas_seguras() {
        assert!(safe_relative("mods/a.jar").is_some() && safe_relative("config\\x.toml").is_some());
        for bad in ["../x", "/etc/passwd", "C:/x", "a/../../b", ""] {
            assert!(safe_relative(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn lee_mrpack_y_manifest_de_curseforge() {
        let plan = parse_mrpack_index(r#"{"dependencies":{"minecraft":"1.20.1","fabric-loader":"0.15.7"},"files":[
            {"path":"mods/a.jar","hashes":{"sha1":"abc"},"downloads":["https://cdn/a.jar","http://x"],"fileSize":5},
            {"path":"mods/server.jar","env":{"client":"unsupported"},"downloads":["https://cdn/s.jar"]},
            {"path":"../escape.jar","downloads":["https://cdn/e.jar"]}]}"#)
        .unwrap();
        assert_eq!((plan.mc_version.as_str(), plan.loader, plan.loader_version.as_deref(), plan.files.len()), ("1.20.1", ModLoader::Fabric, Some("0.15.7"), 1));
        assert_eq!(plan.files[0].urls, vec!["https://cdn/a.jar"]);
        let (cf, ids) = parse_cf_manifest(r#"{"minecraft":{"version":"1.20.1","modLoaders":[{"id":"forge-47.2.0","primary":true}]},"overrides":"overrides","files":[{"projectID":1,"fileID":2,"required":true},{"projectID":3,"fileID":4,"required":false}]}"#).unwrap();
        assert_eq!((cf.loader, cf.loader_version.as_deref(), ids), (ModLoader::Forge, Some("47.2.0"), vec![(1, 2)]));
    }

    #[test]
    fn importa_una_instancia_exportada_y_un_mrpack() {
        let paths = Paths::new(temp_dir("importar"));
        let original = Instance { name: "Mi mundo".into(), mc_version: "1.21".into(), java_path: "Z:/no/existe/javaw.exe".into(), ..Instance::default() };
        original.ensure_folders(&paths).unwrap();
        original.save(&paths).unwrap();
        std::fs::write(original.game_dir(&paths).join("options.txt"), b"x").unwrap();
        let exported = paths.base_dir().join("exportada.zip");
        crate::services::instances::export_zip(&paths, &original, &exported).unwrap();
        // Como ya hay una con ese nombre, entra con otro.
        let (name, _) = import_file(&paths, (4096, "Steve"), "", &exported, &mut |_| {}).unwrap();
        assert_ne!(name, "Mi mundo");
        let copy = crate::services::instances::load_all(&paths).into_iter().find(|i| i.name == name).unwrap();
        assert!(copy.game_dir(&paths).join("options.txt").is_file());
        assert_eq!((copy.mc_version.as_str(), copy.java_path.as_str()), ("1.21", ""));

        let pack = paths.base_dir().join("cosa.mrpack");
        {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("modrinth.index.json", options).unwrap();
            zip.write_all(br#"{"name":"Pack lindo","dependencies":{"minecraft":"1.20.1","fabric-loader":"0.15.7"},"files":[]}"#).unwrap();
            zip.start_file("overrides/config/b.toml", options).unwrap();
            zip.write_all(b"y=2").unwrap();
            zip.finish().unwrap();
        }
        let (name, _) = import_file(&paths, (4096, "Steve"), "", &pack, &mut |_| {}).unwrap();
        assert_eq!(name, "Pack lindo");
        let loaded = crate::services::instances::load_all(&paths).into_iter().find(|i| i.name == name).unwrap();
        assert!(loaded.game_dir(&paths).join("config/b.toml").is_file() && !can_update(&paths, &loaded));

        let junk = paths.base_dir().join("basura.zip");
        std::fs::write(&junk, b"no es un zip").unwrap();
        assert!(import_file(&paths, (4096, "Steve"), "", &junk, &mut |_| {}).is_err());
    }

    #[test]
    fn arma_la_instancia_con_archivos_y_configuraciones() {
        let paths = Paths::new(temp_dir("modpack"));
        let archive = paths.base_dir().join("pack.zip");
        {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("overrides/config/a.toml", options).unwrap();
            zip.write_all(b"x=1").unwrap();
            zip.start_file("overrides/../fuera.txt", options).unwrap();
            zip.write_all(b"no").unwrap();
            zip.finish().unwrap();
        }
        let plan = PackPlan {
            mc_version: "1.21".into(),
            loader: ModLoader::Fabric,
            loader_version: Some("0.16.0".into()),
            files: vec![
                PackFile { path: "mods/a.jar".into(), urls: vec!["https://x/a.jar".into()], sha1: None, size: 0, curseforge: Some((1, 2)) },
                PackFile { path: "mods/cerrado.jar".into(), urls: vec![], sha1: None, size: 0, curseforge: None },
            ],
            override_dirs: vec!["overrides".into()],
        };
        let origin = PackOrigin { source: "curseforge".into(), project_id: "7".into(), version_id: "8".into(), version_name: "1.0".into() };
        let (name, skipped) = build_instance(&paths, "Mi: pack", &plan, &archive, &origin, (4096, "Steve"), &mut |_, dest| std::fs::write(dest, b"jar").map_err(|e| e.to_string()), &mut |_| {}).unwrap();
        assert_eq!((name.as_str(), skipped), ("Mi_ pack", vec!["cerrado.jar".to_string()]));
        let loaded = crate::services::instances::load_all(&paths);
        assert_eq!((loaded.len(), loaded[0].mc_version.as_str(), loaded[0].modpack_project_id.as_str()), (1, "1.21", "7"));
        let game = loaded[0].game_dir(&paths);
        assert!(game.join("mods/a.jar").exists() && game.join("config/a.toml").exists());
        assert!(!paths.base_dir().join("fuera.txt").exists() && !game.join("../fuera.txt").exists());
        // Actualizar: lo que el pack nuevo ya no trae se aparta; lo del usuario y su configuración quedan.
        let mut instance = loaded[0].clone();
        assert!(can_update(&paths, &instance));
        std::fs::write(game.join("mods/mio.jar"), b"mio").unwrap();
        std::fs::write(game.join("config/a.toml"), b"cambiado").unwrap();
        let newer = PackPlan { files: vec![PackFile { path: "mods/b.jar".into(), urls: vec!["https://x/b.jar".into()], sha1: None, size: 0, curseforge: Some((3, 4)) }], mc_version: "1.21.1".into(), ..plan.clone() };
        let new_origin = PackOrigin { version_id: "9".into(), ..origin.clone() };
        update_instance(&paths, &mut instance, &newer, &archive, &new_origin, &mut |_, dest| std::fs::write(dest, b"b").map_err(|e| e.to_string()), &mut |_| {}).unwrap();
        assert!(game.join("mods/b.jar").exists() && game.join("mods/mio.jar").exists() && !game.join("mods/a.jar").exists());
        assert!(instance.instance_dir(&paths).join("modpack-update-trash/mods/a.jar").exists());
        assert_eq!(std::fs::read(game.join("config/a.toml")).unwrap(), b"cambiado");
        assert_eq!((instance.mc_version.as_str(), instance.modpack_version_id.as_str()), ("1.21.1", "9"));
        // Si falla una descarga, no queda una instancia a medias.
        let err = build_instance(&paths, "Otro", &plan, &archive, &origin, (4096, "Steve"), &mut |_, _| Err("sin red".into()), &mut |_| {}).unwrap_err();
        assert_eq!(err, "sin red");
        assert_eq!(crate::services::instances::load_all(&paths).len(), 1);
    }
}
