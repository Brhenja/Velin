//! Instalar mods desde Modrinth con sus dependencias obligatorias, y llevar el `mods.json` de la instancia (mismo formato que el C#).

use std::collections::HashSet;
use std::path::Path;

use crate::models::instance::{Instance, ModLoader};
use crate::models::curseforge::CfFile;
use crate::models::modrinth::{InstalledMod, InstalledModsIndex, ModrinthFile, ModrinthVersion};
use crate::services::atomic_file::write_all_text;
use crate::services::curseforge_api::{CurseForgeApi, CurseForgeError};
use crate::services::file_downloader::{download, DownloadOptions};
use crate::services::http::HttpClient;
use crate::services::modrinth_api::ModrinthApi;
use crate::services::paths::Paths;

/// Cuántos niveles de dependencias se siguen como máximo.
const MAX_DEPTH: u32 = 8;

/// De dónde salen los mods (Modrinth; en las pruebas, uno falso).
pub trait ModCatalog {
    fn versions(&self, project_id: &str, mc_version: &str, loader: &str) -> Result<Vec<ModrinthVersion>, String>;
    fn version_by_id(&self, version_id: &str) -> Result<Option<ModrinthVersion>, String>;
    fn title(&self, project_id: &str) -> String;
    fn fetch(&self, file: &ModrinthFile, dest: &Path) -> Result<(), String>;
}

pub struct Modrinth {
    pub api: ModrinthApi,
    pub client: HttpClient,
}

impl Modrinth {
    pub fn new() -> Modrinth {
        let client = HttpClient::default();
        Modrinth { api: ModrinthApi::new(client.clone()), client }
    }
}

impl Default for Modrinth {
    fn default() -> Self {
        Modrinth::new()
    }
}

impl ModCatalog for Modrinth {
    fn versions(&self, project_id: &str, mc_version: &str, loader: &str) -> Result<Vec<ModrinthVersion>, String> {
        self.api.get_versions(project_id, mc_version, loader).map_err(|e| e.to_string())
    }

    fn version_by_id(&self, version_id: &str) -> Result<Option<ModrinthVersion>, String> {
        self.api.get_version_by_id(version_id).map_err(|e| e.to_string())
    }

    fn title(&self, project_id: &str) -> String {
        self.api.get_project_title(project_id)
    }

    fn fetch(&self, file: &ModrinthFile, dest: &Path) -> Result<(), String> {
        let sha1 = file.hashes.as_ref().map(|h| h.sha1.clone()).filter(|h| !h.is_empty());
        let options = DownloadOptions { expected_sha1: sha1, expected_size: file.size.max(0) as u64, ..DownloadOptions::default() };
        download(&self.client, &file.url, dest, &options, &mut |_, _| {}).map_err(|e| e.to_string())
    }
}

/// El nombre del loader para Modrinth; `None` si la instancia no tiene (no admite mods).
pub fn loader_name(loader: ModLoader) -> Option<&'static str> {
    match loader {
        ModLoader::Vanilla => None,
        ModLoader::Fabric => Some("fabric"),
        ModLoader::Forge => Some("forge"),
        ModLoader::Quilt => Some("quilt"),
        ModLoader::NeoForge => Some("neoforge"),
    }
}

pub fn load_index(paths: &Paths, instance: &Instance) -> InstalledModsIndex {
    std::fs::read_to_string(instance.instance_dir(paths).join("mods.json"))
        .ok()
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

pub fn save_index(paths: &Paths, instance: &Instance, index: &InstalledModsIndex) -> Result<(), String> {
    let text = serde_json::to_string_pretty(index).map_err(|e| e.to_string())?;
    write_all_text(&instance.instance_dir(paths).join("mods.json"), &text).map_err(|e| format!("No se pudo guardar mods.json: {e}"))
}

/// Saca del índice el mod de ese archivo (con o sin `.disabled`), por ejemplo después de borrarlo.
pub fn forget(paths: &Paths, instance: &Instance, file_name: &str) {
    let name = file_name.strip_suffix(".disabled").unwrap_or(file_name);
    let mut index = load_index(paths, instance);
    let before = index.mods.len();
    index.mods.retain(|m| !m.filename.eq_ignore_ascii_case(name));
    if index.mods.len() != before {
        let _ = save_index(paths, instance, &index);
    }
}

/// Solo letras y números en minúscula: "Fabric API" y "fabric-api" son el mismo mod.
fn normalize(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn already_installed(index: &InstalledModsIndex, project_id: &str, title: &str) -> bool {
    let norm = normalize(title);
    index.mods.iter().any(|m| (m.source == "modrinth" && m.project_id == project_id) || (!norm.is_empty() && normalize(&m.project_title) == norm))
}

struct Run<'a> {
    catalog: &'a dyn ModCatalog,
    mods_dir: std::path::PathBuf,
    mc_version: String,
    loader: &'static str,
    index: InstalledModsIndex,
    visited: HashSet<String>,
    installed: Vec<String>,
    status: &'a mut dyn FnMut(&str),
    /// Una versión elegida a mano para el mod pedido (queda fijada).
    forced: Option<ModrinthVersion>,
}

impl Run<'_> {
    fn install(&mut self, project_id: &str, title: &str, depth: u32) -> Result<(), String> {
        if depth > MAX_DEPTH || !self.visited.insert(project_id.to_string()) || already_installed(&self.index, project_id, title) {
            return Ok(());
        }
        (self.status)(&format!("Buscando {title}..."));
        let forced = if depth == 0 { self.forced.take() } else { None };
        let pinned = forced.is_some();
        let version = match forced {
            Some(v) => v,
            None => {
                let versions = self.catalog.versions(project_id, &self.mc_version, self.loader)?;
                versions.into_iter().next().ok_or_else(|| format!("{title} no tiene una versión para Minecraft {} con {}.", self.mc_version, self.loader))?
            }
        };
        let file = version
            .files
            .iter()
            .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".jar"))
            .or_else(|| version.files.iter().find(|f| f.filename.to_ascii_lowercase().ends_with(".jar")))
            .ok_or_else(|| format!("{title} no trae un archivo .jar."))?;
        let dest = self.mods_dir.join(&file.filename);
        let disabled = self.mods_dir.join(format!("{}.disabled", file.filename));
        if !dest.exists() && !disabled.exists() {
            (self.status)(&format!("Descargando {title}..."));
            self.catalog.fetch(file, &dest).map_err(|e| format!("No se pudo bajar {title}: {e}"))?;
        }
        self.index.mods.push(InstalledMod {
            project_id: project_id.to_string(),
            project_title: title.to_string(),
            version_id: version.id.clone(),
            filename: file.filename.clone(),
            sha1: file.hashes.as_ref().map(|h| h.sha1.clone()).unwrap_or_default(),
            pinned,
            ..InstalledMod::default()
        });
        self.installed.push(title.to_string());
        self.install_dependencies(&version, depth)
    }

    /// Instala las dependencias obligatorias de esa versión que todavía no estén.
    fn install_dependencies(&mut self, version: &ModrinthVersion, depth: u32) -> Result<(), String> {
        for dep in version.dependencies.iter().filter(|d| d.dependency_type == "required") {
            let dep_project = match (&dep.project_id, &dep.version_id) {
                (Some(p), _) => p.clone(),
                (None, Some(v)) => match self.catalog.version_by_id(v)? {
                    Some(found) => found.project_id,
                    None => continue,
                },
                _ => continue,
            };
            let dep_title = self.catalog.title(&dep_project);
            self.install(&dep_project, &dep_title, depth + 1)?;
        }
        Ok(())
    }
}

/// Instala un mod y sus dependencias obligatorias que falten. Devuelve los títulos de lo que se instaló. Si algo falla a la mitad,
/// lo que ya se bajó queda anotado en `mods.json`.
pub fn install(catalog: &dyn ModCatalog, paths: &Paths, instance: &Instance, project_id: &str, title: &str, status: &mut dyn FnMut(&str)) -> Result<Vec<String>, String> {
    let loader = loader_name(instance.loader).ok_or("Esta instancia no tiene Fabric, Forge, Quilt ni NeoForge: no admite mods.")?;
    let mods_dir = instance.mods_dir(paths);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("No se pudo crear la carpeta de mods: {e}"))?;
    let mut run = Run { catalog, mods_dir, mc_version: instance.mc_version.clone(), loader, index: load_index(paths, instance), visited: HashSet::new(), installed: Vec::new(), status, forced: None };
    let result = run.install(project_id, title, 0);
    let saved = save_index(paths, instance, &run.index);
    result?;
    saved?;
    Ok(run.installed)
}

// ───────── CurseForge ─────────

/// De dónde salen los mods de CurseForge (la API de verdad, o una falsa en las pruebas).
pub trait CfCatalog {
    fn files(&self, mod_id: i32, mc_version: &str, loader_type: i32) -> Result<Vec<CfFile>, String>;
    fn title(&self, mod_id: i32) -> String;
    /// La dirección de descarga; `None` si el autor no deja bajarlo desde fuera de CurseForge.
    fn download_url(&self, mod_id: i32, file: &CfFile) -> Option<String>;
    fn fetch(&self, url: &str, file: &CfFile, dest: &Path) -> Result<(), String>;
}

pub struct CurseForge {
    pub api: CurseForgeApi,
    pub client: HttpClient,
}

impl CurseForge {
    /// Con la clave de Ajustes; si falta, explica cómo conseguirla.
    pub fn new(api_key: &str) -> Result<CurseForge, String> {
        let client = HttpClient::default();
        let api = CurseForgeApi::from_key(client.clone(), Some(api_key)).map_err(|CurseForgeError(e)| e)?;
        Ok(CurseForge { api, client })
    }
}

impl CfCatalog for CurseForge {
    fn files(&self, mod_id: i32, mc_version: &str, loader_type: i32) -> Result<Vec<CfFile>, String> {
        self.api.get_files(mod_id, Some(mc_version), loader_type).map_err(|e| e.to_string())
    }

    fn title(&self, mod_id: i32) -> String {
        self.api.get_mods_by_ids(&[mod_id]).ok().and_then(|m| m.into_iter().next()).map(|m| m.name).unwrap_or_else(|| mod_id.to_string())
    }

    fn download_url(&self, mod_id: i32, file: &CfFile) -> Option<String> {
        file.download_url.clone().filter(|u| !u.trim().is_empty()).or_else(|| self.api.get_download_url(mod_id, file.id))
    }

    fn fetch(&self, url: &str, file: &CfFile, dest: &Path) -> Result<(), String> {
        // algo 1 = SHA1.
        let sha1 = file.hashes.iter().find(|h| h.algo == 1).map(|h| h.value.clone()).filter(|h| !h.is_empty());
        let options = DownloadOptions { expected_sha1: sha1, expected_size: file.file_length.max(0) as u64, ..DownloadOptions::default() };
        download(&self.client, url, dest, &options, &mut |_, _| {}).map_err(|e| e.to_string())
    }
}

/// loaderType de CurseForge: 1 Forge, 4 Fabric, 5 Quilt, 6 NeoForge.
pub fn cf_loader_type(loader: ModLoader) -> Option<i32> {
    match loader {
        ModLoader::Vanilla => None,
        ModLoader::Forge => Some(1),
        ModLoader::Fabric => Some(4),
        ModLoader::Quilt => Some(5),
        ModLoader::NeoForge => Some(6),
    }
}

const CF_REQUIRED: i32 = 3;

/// El archivo más nuevo de las versiones estables (si no hay, el más nuevo de cualquiera).
fn best_cf_file(mut files: Vec<CfFile>) -> Option<CfFile> {
    files.retain(|f| f.file_name.to_ascii_lowercase().ends_with(".jar"));
    files.sort_by(|a, b| b.file_date.cmp(&a.file_date));
    let stable = files.iter().position(|f| f.release_type == 1);
    files.into_iter().nth(stable.unwrap_or(0))
}

struct CfRun<'a> {
    catalog: &'a dyn CfCatalog,
    mods_dir: std::path::PathBuf,
    mc_version: String,
    loader_type: i32,
    index: InstalledModsIndex,
    visited: HashSet<i32>,
    installed: Vec<String>,
    status: &'a mut dyn FnMut(&str),
    forced: Option<CfFile>,
}

impl CfRun<'_> {
    fn install(&mut self, mod_id: i32, title: &str, depth: u32) -> Result<(), String> {
        let key = mod_id.to_string();
        let present = self.index.mods.iter().any(|m| (m.source == "curseforge" && m.project_id == key) || (!title.is_empty() && normalize(&m.project_title) == normalize(title)));
        if depth > MAX_DEPTH || !self.visited.insert(mod_id) || present {
            return Ok(());
        }
        (self.status)(&format!("Buscando {title}..."));
        let forced = if depth == 0 { self.forced.take() } else { None };
        let pinned = forced.is_some();
        let file = match forced {
            Some(f) => f,
            None => {
                let files = self.catalog.files(mod_id, &self.mc_version, self.loader_type)?;
                best_cf_file(files).ok_or_else(|| format!("{title} no tiene una versión para Minecraft {} con ese loader.", self.mc_version))?
            }
        };
        let dest = self.mods_dir.join(&file.file_name);
        let disabled = self.mods_dir.join(format!("{}.disabled", file.file_name));
        if !dest.exists() && !disabled.exists() {
            let url = self.catalog.download_url(mod_id, &file).ok_or_else(|| format!("El autor de {title} no permite bajarlo desde fuera de CurseForge: instalalo desde su página."))?;
            (self.status)(&format!("Descargando {title}..."));
            self.catalog.fetch(&url, &file, &dest).map_err(|e| format!("No se pudo bajar {title}: {e}"))?;
        }
        self.index.mods.push(InstalledMod {
            source: "curseforge".into(),
            project_id: key,
            project_title: title.to_string(),
            version_id: file.id.to_string(),
            filename: file.file_name.clone(),
            sha1: file.hashes.iter().find(|h| h.algo == 1).map(|h| h.value.clone()).unwrap_or_default(),
            pinned,
            ..InstalledMod::default()
        });
        self.installed.push(title.to_string());
        for dep in file.dependencies.iter().filter(|d| d.relation_type == CF_REQUIRED) {
            let dep_title = self.catalog.title(dep.mod_id);
            self.install(dep.mod_id, &dep_title, depth + 1)?;
        }
        Ok(())
    }
}

/// Instala un mod de CurseForge y sus dependencias obligatorias que falten.
pub fn install_curseforge(catalog: &dyn CfCatalog, paths: &Paths, instance: &Instance, mod_id: i32, title: &str, status: &mut dyn FnMut(&str)) -> Result<Vec<String>, String> {
    let loader_type = cf_loader_type(instance.loader).ok_or("Esta instancia no tiene Fabric, Forge, Quilt ni NeoForge: no admite mods.")?;
    let mods_dir = instance.mods_dir(paths);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("No se pudo crear la carpeta de mods: {e}"))?;
    let mut run = CfRun { catalog, mods_dir, mc_version: instance.mc_version.clone(), loader_type, index: load_index(paths, instance), visited: HashSet::new(), installed: Vec::new(), status, forced: None };
    let result = run.install(mod_id, title, 0);
    let saved = save_index(paths, instance, &run.index);
    result?;
    saved?;
    Ok(run.installed)
}

/// Quita del disco y del índice la versión que hubiera instalada de ese proyecto (para cambiarla por otra elegida).
fn remove_installed(paths: &Paths, instance: &Instance, source: &str, project_id: &str) {
    let mut index = load_index(paths, instance);
    let dir = instance.mods_dir(paths);
    for m in index.mods.iter().filter(|m| m.source == source && m.project_id == project_id) {
        let _ = std::fs::remove_file(dir.join(&m.filename));
        let _ = std::fs::remove_file(dir.join(format!("{}.disabled", m.filename)));
    }
    index.mods.retain(|m| !(m.source == source && m.project_id == project_id));
    let _ = save_index(paths, instance, &index);
}

/// Instala una versión concreta de Modrinth (reemplaza la que hubiera) y la fija: las actualizaciones no la cambian.
pub fn install_modrinth_version(catalog: &dyn ModCatalog, paths: &Paths, instance: &Instance, version: ModrinthVersion, title: &str, status: &mut dyn FnMut(&str)) -> Result<Vec<String>, String> {
    let loader = loader_name(instance.loader).ok_or("Esta instancia no admite mods.")?;
    let mods_dir = instance.mods_dir(paths);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("No se pudo crear la carpeta de mods: {e}"))?;
    let project_id = version.project_id.clone();
    remove_installed(paths, instance, "modrinth", &project_id);
    let mut run = Run { catalog, mods_dir, mc_version: instance.mc_version.clone(), loader, index: load_index(paths, instance), visited: HashSet::new(), installed: Vec::new(), status, forced: Some(version) };
    let result = run.install(&project_id, title, 0);
    let saved = save_index(paths, instance, &run.index);
    result?;
    saved?;
    Ok(run.installed)
}

/// Instala un archivo concreto de CurseForge (reemplaza el que hubiera) y lo fija.
pub fn install_curseforge_file(catalog: &dyn CfCatalog, paths: &Paths, instance: &Instance, file: CfFile, title: &str, status: &mut dyn FnMut(&str)) -> Result<Vec<String>, String> {
    let loader_type = cf_loader_type(instance.loader).ok_or("Esta instancia no admite mods.")?;
    let mods_dir = instance.mods_dir(paths);
    std::fs::create_dir_all(&mods_dir).map_err(|e| format!("No se pudo crear la carpeta de mods: {e}"))?;
    let mod_id = file.mod_id;
    remove_installed(paths, instance, "curseforge", &mod_id.to_string());
    let mut run = CfRun { catalog, mods_dir, mc_version: instance.mc_version.clone(), loader_type, index: load_index(paths, instance), visited: HashSet::new(), installed: Vec::new(), status, forced: Some(file) };
    let result = run.install(mod_id, title, 0);
    let saved = save_index(paths, instance, &run.index);
    result?;
    saved?;
    Ok(run.installed)
}

/// Un mod instalado que tiene una versión más nueva.
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub project_id: String,
    pub title: String,
    pub old_filename: String,
    pub version: ModrinthVersion,
}

fn pick_jar(version: &ModrinthVersion) -> Option<&ModrinthFile> {
    version
        .files
        .iter()
        .find(|f| f.primary && f.filename.to_ascii_lowercase().ends_with(".jar"))
        .or_else(|| version.files.iter().find(|f| f.filename.to_ascii_lowercase().ends_with(".jar")))
}

/// Mira cada mod de Modrinth del índice (menos los fijados) y devuelve los que tienen una versión nueva.
pub fn check_updates(catalog: &dyn ModCatalog, paths: &Paths, instance: &Instance, status: &mut dyn FnMut(&str)) -> Result<Vec<UpdateInfo>, String> {
    let loader = loader_name(instance.loader).ok_or("Esta instancia no tiene Fabric, Forge, Quilt ni NeoForge: no admite mods.")?;
    let index = load_index(paths, instance);
    let candidates: Vec<&InstalledMod> = index.mods.iter().filter(|m| m.source == "modrinth" && !m.pinned && !m.project_id.is_empty()).collect();
    let (mut found, mut failed, mut last_error) = (Vec::new(), 0, String::new());
    for m in &candidates {
        status(&format!("Revisando {}...", m.project_title));
        match catalog.versions(&m.project_id, &instance.mc_version, loader) {
            Ok(versions) => {
                if let Some(latest) = versions.into_iter().next().filter(|v| v.id != m.version_id && pick_jar(v).is_some()) {
                    found.push(UpdateInfo { project_id: m.project_id.clone(), title: m.project_title.clone(), old_filename: m.filename.clone(), version: latest });
                }
            }
            Err(e) => {
                failed += 1;
                last_error = e;
            }
        }
    }
    if !candidates.is_empty() && failed == candidates.len() {
        return Err(format!("No se pudo revisar: {last_error}"));
    }
    Ok(found)
}

/// Pasa un mod a su versión nueva: baja el archivo, borra el viejo (si estaba desactivado, el nuevo también queda así) y anota el cambio.
/// Devuelve los títulos de lo que se tocó (el mod y las dependencias nuevas que pidiera).
pub fn apply_update(catalog: &dyn ModCatalog, paths: &Paths, instance: &Instance, update: &UpdateInfo, status: &mut dyn FnMut(&str)) -> Result<Vec<String>, String> {
    let loader = loader_name(instance.loader).ok_or("Esta instancia no admite mods.")?;
    let mods_dir = instance.mods_dir(paths);
    let file = pick_jar(&update.version).ok_or_else(|| format!("{} no trae un archivo .jar.", update.title))?;
    let old = mods_dir.join(&update.old_filename);
    let old_disabled = mods_dir.join(format!("{}.disabled", update.old_filename));
    let was_disabled = !old.exists() && old_disabled.exists();
    let new_name = if was_disabled { format!("{}.disabled", file.filename) } else { file.filename.clone() };
    status(&format!("Actualizando {}...", update.title));
    catalog.fetch(file, &mods_dir.join(&new_name)).map_err(|e| format!("No se pudo bajar {}: {e}", update.title))?;
    for stale in [&old, &old_disabled] {
        if stale.exists() && stale.file_name().map(|n| n.to_string_lossy() != new_name).unwrap_or(true) {
            let _ = std::fs::remove_file(stale);
        }
    }
    let mut run = Run { catalog, mods_dir, mc_version: instance.mc_version.clone(), loader, index: load_index(paths, instance), visited: HashSet::new(), installed: vec![update.title.clone()], status, forced: None };
    run.visited.insert(update.project_id.clone());
    if let Some(entry) = run.index.mods.iter_mut().find(|m| m.project_id == update.project_id && m.source == "modrinth") {
        entry.version_id = update.version.id.clone();
        entry.filename = file.filename.clone();
        entry.sha1 = file.hashes.as_ref().map(|h| h.sha1.clone()).unwrap_or_default();
    }
    let result = run.install_dependencies(&update.version, 0);
    let saved = save_index(paths, instance, &run.index);
    result?;
    saved?;
    Ok(run.installed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::modrinth::ModrinthDependency;
    use crate::services::test_util::temp_dir;
    use std::cell::RefCell;

    struct Fake {
        fetched: RefCell<Vec<String>>,
        /// Si no está vacío, la versión más nueva de Sodium.
        newer: RefCell<String>,
    }

    fn version(id: &str, project: &str, deps: Vec<ModrinthDependency>) -> ModrinthVersion {
        ModrinthVersion {
            id: id.into(),
            project_id: project.into(),
            files: vec![ModrinthFile { url: "u".into(), filename: format!("{project}.jar"), primary: true, hashes: None, size: 1 }],
            dependencies: deps,
            ..ModrinthVersion::default()
        }
    }

    impl ModCatalog for Fake {
        fn versions(&self, project: &str, _: &str, _: &str) -> Result<Vec<ModrinthVersion>, String> {
            match project {
                "sodium" if !self.newer.borrow().is_empty() => {
                    let mut v = version(&self.newer.borrow(), "sodium", vec![]);
                    v.files[0].filename = "sodium-2.jar".into();
                    Ok(vec![v])
                }
                "sodium" => Ok(vec![version("v1", "sodium", vec![ModrinthDependency { project_id: Some("fabric-api".into()), version_id: None, dependency_type: "required".into() }, ModrinthDependency { project_id: Some("extra".into()), version_id: None, dependency_type: "optional".into() }])]),
                "fabric-api" => Ok(vec![version("v2", "fabric-api", vec![])]),
                _ => Ok(vec![]),
            }
        }
        fn version_by_id(&self, _: &str) -> Result<Option<ModrinthVersion>, String> {
            Ok(None)
        }
        fn title(&self, project: &str) -> String {
            if project == "fabric-api" { "Fabric API".into() } else { project.into() }
        }
        fn fetch(&self, file: &ModrinthFile, dest: &Path) -> Result<(), String> {
            self.fetched.borrow_mut().push(file.filename.clone());
            std::fs::write(dest, b"jar").map_err(|e| e.to_string())
        }
    }

    struct FakeCf {
        fetched: RefCell<Vec<String>>,
    }

    impl CfCatalog for FakeCf {
        fn files(&self, mod_id: i32, _: &str, _: i32) -> Result<Vec<CfFile>, String> {
            let file = |id: i32, name: &str, deps: Vec<crate::models::curseforge::CfDependency>| CfFile { id, file_name: name.into(), release_type: 1, file_date: "2024-01-01".into(), download_url: Some("u".into()), dependencies: deps, ..CfFile::default() };
            Ok(match mod_id {
                10 => vec![file(1, "lithium.jar", vec![crate::models::curseforge::CfDependency { mod_id: 20, relation_type: 3 }, crate::models::curseforge::CfDependency { mod_id: 30, relation_type: 2 }])],
                20 => vec![file(2, "dep.jar", vec![])],
                _ => vec![],
            })
        }
        fn title(&self, mod_id: i32) -> String {
            if mod_id == 20 { "Dep".into() } else { mod_id.to_string() }
        }
        fn download_url(&self, _: i32, file: &CfFile) -> Option<String> {
            file.download_url.clone()
        }
        fn fetch(&self, _: &str, file: &CfFile, dest: &Path) -> Result<(), String> {
            self.fetched.borrow_mut().push(file.file_name.clone());
            std::fs::write(dest, b"jar").map_err(|e| e.to_string())
        }
    }

    #[test]
    fn instala_con_dependencias_obligatorias_y_no_repite() {
        let paths = Paths::new(temp_dir("instalador"));
        let instance = Instance { name: "i".into(), mc_version: "1.21".into(), loader: ModLoader::Fabric, ..Instance::default() };
        let fake = Fake { fetched: RefCell::new(Vec::new()), newer: RefCell::new(String::new()) };
        let done = install(&fake, &paths, &instance, "sodium", "Sodium", &mut |_| {}).unwrap();
        assert_eq!(done, vec!["Sodium", "Fabric API"]);
        assert_eq!(*fake.fetched.borrow(), vec!["sodium.jar", "fabric-api.jar"]);
        assert_eq!(load_index(&paths, &instance).mods.len(), 2);
        // Otra vez: ya está, no baja nada.
        assert!(install(&fake, &paths, &instance, "sodium", "Sodium", &mut |_| {}).unwrap().is_empty());
        assert_eq!(fake.fetched.borrow().len(), 2);
        // Borrar el archivo lo saca del índice.
        forget(&paths, &instance, "fabric-api.jar.disabled");
        assert_eq!(load_index(&paths, &instance).mods.len(), 1);
        // Sale una versión nueva: se detecta, se aplica y el archivo viejo desaparece.
        *fake.newer.borrow_mut() = "v9".into();
        let updates = check_updates(&fake, &paths, &instance, &mut |_| {}).unwrap();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].old_filename, "sodium.jar");
        std::fs::rename(instance.mods_dir(&paths).join("sodium.jar"), instance.mods_dir(&paths).join("sodium.jar.disabled")).unwrap();
        apply_update(&fake, &paths, &instance, &updates[0], &mut |_| {}).unwrap();
        let dir = instance.mods_dir(&paths);
        assert!(dir.join("sodium-2.jar.disabled").exists() && !dir.join("sodium.jar.disabled").exists());
        assert!(check_updates(&fake, &paths, &instance, &mut |_| {}).unwrap().is_empty());
        // Un mod fijado no se actualiza.
        let mut index = load_index(&paths, &instance);
        index.mods[0].pinned = true;
        index.mods[0].version_id = "viejo".into();
        save_index(&paths, &instance, &index).unwrap();
        assert!(check_updates(&fake, &paths, &instance, &mut |_| {}).unwrap().is_empty());
        // CurseForge: instala con su dependencia y no repite.
        let cf = FakeCf { fetched: RefCell::new(Vec::new()) };
        let instance_cf = Instance { name: "cf".into(), ..instance.clone() };
        let done = install_curseforge(&cf, &paths, &instance_cf, 10, "Lithium", &mut |_| {}).unwrap();
        assert_eq!(done, vec!["Lithium", "Dep"]);
        assert_eq!(load_index(&paths, &instance_cf).mods[0].source, "curseforge");
        assert!(install_curseforge(&cf, &paths, &instance_cf, 10, "Lithium", &mut |_| {}).unwrap().is_empty());
        assert_eq!(*cf.fetched.borrow(), vec!["lithium.jar", "dep.jar"]);
        // Sin versión compatible, se explica.
        assert!(install(&fake, &paths, &instance, "nada", "Nada", &mut |_| {}).unwrap_err().contains("no tiene una versión"));
        // Sin loader no se instala.
        let vanilla = Instance { loader: ModLoader::Vanilla, ..instance };
        assert!(install(&fake, &paths, &vanilla, "sodium", "Sodium", &mut |_| {}).is_err());
    }
}
