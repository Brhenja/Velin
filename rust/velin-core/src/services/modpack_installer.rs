//! Instalar un modpack (Modrinth `.mrpack` o zip de CurseForge) como una instancia nueva: con su versión de Minecraft y su loader,
//! los archivos que pide y las carpetas de configuración que trae (`overrides`).

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::models::instance::{Instance, ModLoader};
use crate::models::modrinth::{InstalledMod, InstalledModsIndex};
use crate::services::file_downloader::{download, DownloadOptions};
use crate::services::http::HttpClient;
use crate::services::instances::{sanitize_name, unique_name};
use crate::services::mod_installer::{save_index, CurseForge, Modrinth};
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

/// Copia las carpetas `override_dirs` del zip a la carpeta del juego. Devuelve cuántos archivos copió.
fn extract_overrides(archive: &Path, dirs: &[String], game_dir: &Path) -> Result<usize, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("El modpack está dañado: {e}"))?;
    let mut copied = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let Some(relative) = dirs.iter().find_map(|d| name.strip_prefix(&format!("{d}/"))) else { continue };
        let Some(relative) = safe_relative(relative) else { continue };
        let dest = game_dir.join(relative);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&dest).map_err(|e| format!("No se pudo copiar {name}: {e}"))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("No se pudo copiar {name}: {e}"))?;
        copied += 1;
    }
    Ok(copied)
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
        extract_overrides(archive, &plan.override_dirs, &game)?;
        instance.save(paths).map_err(|e| format!("No se pudo guardar la instancia: {e}"))?;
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

/// Instala un modpack de Modrinth (su versión más nueva) como instancia nueva.
pub fn install_modrinth(paths: &Paths, defaults: (i32, &str), project_id: &str, title: &str, name: &str, chosen: Option<crate::models::modrinth::ModrinthVersion>, status: &mut dyn FnMut(&str)) -> Result<(String, Vec<String>), String> {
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
    let version = &version;
    let file = version.files.iter().find(|f| f.primary && f.filename.ends_with(".mrpack")).or_else(|| version.files.iter().find(|f| f.filename.ends_with(".mrpack"))).ok_or("Esta versión del modpack no tiene un archivo .mrpack para instalar.")?;
    let archive = temp_file("modpack.mrpack");
    status("Descargando el modpack...");
    crate::services::mod_installer::ModCatalog::fetch(&modrinth, file, &archive)?;
    let origin = PackOrigin { source: "modrinth".into(), project_id: project_id.to_string(), version_id: version.id.clone(), version_name: version.name.clone() };
    let result = (|| {
        let plan = parse_mrpack_index(&read_zip_text(&archive, "modrinth.index.json")?)?;
        let client = &modrinth.client;
        build_instance(paths, if name.trim().is_empty() { title } else { name }, &plan, &archive, &origin, defaults, &mut |f, d| fetch_with(client, f, d), status)
    })();
    let _ = std::fs::remove_file(&archive);
    result
}

/// Instala un modpack de CurseForge (su archivo más nuevo) como instancia nueva.
pub fn install_curseforge(paths: &Paths, defaults: (i32, &str), cf_key: &str, project_id: i32, title: &str, name: &str, chosen: Option<crate::models::curseforge::CfFile>, status: &mut dyn FnMut(&str)) -> Result<(String, Vec<String>), String> {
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
    let url = crate::services::mod_installer::CfCatalog::download_url(&cf, project_id, &latest).ok_or("El autor no permite bajar este modpack desde fuera de CurseForge.")?;
    let archive = temp_file("modpack.zip");
    status("Descargando el modpack...");
    crate::services::mod_installer::CfCatalog::fetch(&cf, &url, &latest, &archive)?;
    let origin = PackOrigin { source: "curseforge".into(), project_id: project_id.to_string(), version_id: latest.id.to_string(), version_name: latest.display_name.clone() };
    let result = (|| {
        let (mut plan, ids) = parse_cf_manifest(&read_zip_text(&archive, "manifest.json")?)?;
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
            let url = crate::services::mod_installer::CfCatalog::download_url(&cf, mod_id, f);
            plan.files.push(PackFile {
                path: format!("{folder}/{}", Path::new(&f.file_name).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                urls: url.into_iter().filter(|u| u.starts_with("https://")).collect(),
                sha1: f.hashes.iter().find(|h| h.algo == 1).map(|h| h.value.clone()),
                size: f.file_length.max(0) as u64,
                curseforge: (folder == "mods").then_some((mod_id, file_id)),
            });
        }
        let client = &cf.client;
        build_instance(paths, if name.trim().is_empty() { title } else { name }, &plan, &archive, &origin, defaults, &mut |f, d| fetch_with(client, f, d), status)
    })();
    let _ = std::fs::remove_file(&archive);
    result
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
        // Si falla una descarga, no queda una instancia a medias.
        let err = build_instance(&paths, "Otro", &plan, &archive, &origin, (4096, "Steve"), &mut |_, _| Err("sin red".into()), &mut |_| {}).unwrap_err();
        assert_eq!(err, "sin red");
        assert_eq!(crate::services::instances::load_all(&paths).len(), 1);
    }
}
