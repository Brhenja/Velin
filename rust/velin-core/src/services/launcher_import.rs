//! Traer instancias de otros launchers: Prism Launcher / MultiMC / PolyMC, la app de CurseForge y el launcher oficial de Minecraft.
//! Se COPIAN a Velin: los originales no se tocan.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::models::instance::{Instance, ModLoader};
use crate::services::instances::{copy_dir_all, sanitize_name, unique_name};
use crate::services::paths::Paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherKind {
    Prism,
    CurseForge,
    Minecraft,
}

impl LauncherKind {
    pub fn name(self) -> &'static str {
        match self {
            LauncherKind::Prism => "Prism / MultiMC",
            LauncherKind::CurseForge => "CurseForge",
            LauncherKind::Minecraft => "Minecraft",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCandidate {
    pub launcher: LauncherKind,
    pub name: String,
    pub mc_version: String,
    pub loader: ModLoader,
    pub loader_version: Option<String>,
    /// 0 = la RAM por defecto de Velin.
    pub ram_mb: i32,
    /// La carpeta del juego de donde se copia.
    pub source_dir: PathBuf,
}

/// Qué se copia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportOptions {
    pub worlds: bool,
    pub mods: bool,
    pub other: bool,
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.trim_start_matches('\u{feff}').to_string())
}

fn folder_name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

/// Prism a veces guarda la versión de Forge como "1.20.1-47.2.0": Velin usa solo "47.2.0".
fn strip_mc_prefix(version: &str, mc: &str) -> String {
    version.strip_prefix(mc).and_then(|rest| rest.strip_prefix('-')).unwrap_or(version).to_string()
}

/// `instance.cfg` (clave=valor) + `mmc-pack.json` (componentes con `uid` y `version`).
pub fn parse_prism(instance_cfg: &str, mmc_pack: &str, fallback_name: &str, source_dir: PathBuf) -> Option<ImportCandidate> {
    let (mut name, mut ram_mb) = (fallback_name.to_string(), 0);
    for (key, value) in instance_cfg.lines().filter_map(|l| l.split_once('=')) {
        match (key.trim(), value.trim()) {
            ("name", v) if !v.is_empty() => name = v.to_string(),
            ("MaxMemAlloc", v) => ram_mb = v.parse().ok().filter(|mb| *mb >= 512).unwrap_or(ram_mb),
            _ => {}
        }
    }
    let root: Value = serde_json::from_str(mmc_pack.trim_start_matches('\u{feff}')).ok()?;
    let (mut mc, mut loader, mut version) = (String::new(), ModLoader::Vanilla, String::new());
    for component in root["components"].as_array()? {
        let found = match text(component, "uid") {
            "net.minecraft" => {
                mc = text(component, "version").to_string();
                continue;
            }
            "net.fabricmc.fabric-loader" => ModLoader::Fabric,
            "org.quiltmc.quilt-loader" => ModLoader::Quilt,
            "net.minecraftforge" => ModLoader::Forge,
            "net.neoforged" => ModLoader::NeoForge,
            _ => continue,
        };
        loader = found;
        version = text(component, "version").to_string();
    }
    if mc.is_empty() {
        return None;
    }
    let loader_version = (loader != ModLoader::Vanilla && !version.is_empty()).then(|| strip_mc_prefix(&version, &mc));
    Some(ImportCandidate { launcher: LauncherKind::Prism, name, mc_version: mc, loader, loader_version, ram_mb, source_dir })
}

/// `minecraftinstance.json`: `name`, `gameVersion` y `baseModLoader.name` ("forge-47.2.0", "fabric-0.14.21-1.19.2"...).
pub fn parse_curseforge(json: &str, fallback_name: &str, source_dir: PathBuf) -> Option<ImportCandidate> {
    let root: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let mc = text(&root, "gameVersion").to_string();
    if mc.is_empty() {
        return None;
    }
    let name = Some(text(&root, "name")).filter(|n| !n.is_empty()).unwrap_or(fallback_name).to_string();
    let (mut loader, mut loader_version) = (ModLoader::Vanilla, None);
    if let Some((kind, version)) = text(&root["baseModLoader"], "name").split_once('-') {
        if let Some(found) = ModLoader::from_name(kind).filter(|l| *l != ModLoader::Vanilla) {
            // "0.14.21-1.19.2" -> "0.14.21"
            let version = version.strip_suffix(&format!("-{mc}")).unwrap_or(version);
            loader = found;
            loader_version = Some(strip_mc_prefix(version, &mc));
        }
    }
    Some(ImportCandidate { launcher: LauncherKind::CurseForge, name, mc_version: mc, loader, loader_version, ram_mb: 0, source_dir })
}

fn is_plain_version(id: &str) -> bool {
    let release = {
        let parts: Vec<&str> = id.split('.').collect();
        (2..=3).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let b = id.as_bytes();
    let snapshot = b.len() == 6 && b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2] == b'w' && b[3].is_ascii_digit() && b[4].is_ascii_digit() && b[5].is_ascii_lowercase();
    release || snapshot
}

/// El `lastVersionId` de un perfil oficial: "1.20.1", "fabric-loader-0.15.7-1.20.1", "1.20.1-forge-47.2.0"... `None` si no tiene una
/// versión fija ("latest-release") o no se entiende.
pub fn parse_version_id(id: &str) -> Option<(String, ModLoader, Option<String>)> {
    let id = id.trim();
    let starts_with_digit = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
    for (prefix, loader) in [("fabric-loader-", ModLoader::Fabric), ("quilt-loader-", ModLoader::Quilt)] {
        if let Some(rest) = id.strip_prefix(prefix) {
            let (version, mc) = rest.rsplit_once('-')?;
            return starts_with_digit(mc).then(|| (mc.to_string(), loader, Some(version.to_string())));
        }
    }
    if let Some((mc, rest)) = id.split_once("-forge") {
        let version = rest.strip_prefix('-').unwrap_or(rest);
        return (starts_with_digit(mc) && !version.is_empty()).then(|| (mc.to_string(), ModLoader::Forge, Some(strip_mc_prefix(version, mc))));
    }
    if let Some(version) = id.strip_prefix("neoforge-") {
        let mut parts = version.split('.');
        let major: u32 = parts.next()?.parse().ok()?;
        let minor: u32 = parts.next()?.parse().ok()?;
        parts.next()?;
        // 20.4.x -> 1.20.4; 21.0.x -> 1.21
        let mc = match (major, minor) {
            (47, _) => "1.20.1".to_string(),
            (_, 0) => format!("1.{major}"),
            _ => format!("1.{major}.{minor}"),
        };
        return Some((mc, ModLoader::NeoForge, Some(version.to_string())));
    }
    is_plain_version(id).then(|| (id.to_string(), ModLoader::Vanilla, None))
}

/// Los perfiles de `launcher_profiles.json`.
pub fn parse_official(json: &str, mc_dir: &Path) -> Vec<ImportCandidate> {
    let Ok(root) = serde_json::from_str::<Value>(json.trim_start_matches('\u{feff}')) else { return Vec::new() };
    let Some(profiles) = root["profiles"].as_object() else { return Vec::new() };
    profiles
        .values()
        .filter_map(|p| {
            let id = text(p, "lastVersionId");
            let (mc_version, loader, loader_version) = parse_version_id(id)?;
            let name = Some(text(p, "name")).filter(|n| !n.is_empty()).unwrap_or(id).to_string();
            let game_dir = Some(PathBuf::from(text(p, "gameDir"))).filter(|d| !d.as_os_str().is_empty() && d.is_dir());
            Some(ImportCandidate { launcher: LauncherKind::Minecraft, name, mc_version, loader, loader_version, ram_mb: 0, source_dir: game_dir.unwrap_or_else(|| mc_dir.to_path_buf()) })
        })
        .collect()
}

fn prism_instance(dir: &Path) -> Option<ImportCandidate> {
    let cfg = read(&dir.join("instance.cfg"))?;
    let pack = read(&dir.join("mmc-pack.json"))?;
    let game = [dir.join("minecraft"), dir.join(".minecraft")].into_iter().find(|d| d.is_dir())?;
    parse_prism(&cfg, &pack, &folder_name(dir), game)
}

fn curseforge_instance(dir: &Path) -> Option<ImportCandidate> {
    // En CurseForge el juego vive directamente en la carpeta de la instancia.
    parse_curseforge(&read(&dir.join("minecraftinstance.json"))?, &folder_name(dir), dir.to_path_buf())
}

/// Una carpeta puede ser: una `.minecraft` oficial, la de instancias de Prism o CurseForge, o la de una sola instancia.
pub fn scan_folder(folder: &Path) -> Vec<ImportCandidate> {
    if let Some(profiles) = read(&folder.join("launcher_profiles.json")) {
        return parse_official(&profiles, folder);
    }
    let mut dirs = vec![folder.to_path_buf()];
    dirs.extend(std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    dirs.iter().filter_map(|d| prism_instance(d).or_else(|| curseforge_instance(d))).collect()
}

/// Busca en los lugares habituales de Windows.
pub fn detect_all() -> Vec<ImportCandidate> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut folders = Vec::new();
    if let Some(appdata) = var("APPDATA") {
        folders.extend([appdata.join("PrismLauncher").join("instances"), appdata.join("PolyMC").join("instances"), appdata.join(".minecraft")]);
    }
    if let Some(home) = var("USERPROFILE") {
        folders.push(home.join("curseforge").join("minecraft").join("Instances"));
    }
    folders.iter().filter(|f| f.is_dir()).flat_map(|f| scan_folder(f)).collect()
}

/// ¿Se copia esta entrada de la carpeta del juego con las opciones elegidas?
pub fn should_copy(name: &str, official: bool, options: ImportOptions) -> bool {
    let name = name.to_ascii_lowercase();
    let is_in = |list: &[&str]| list.contains(&name.as_str());
    // Se regeneran solas o no sirven en Velin.
    if is_in(&["logs", "crash-reports", "natives", ".cache", ".mixin.out", "webcache2", "saves-backup"]) {
        return false;
    }
    if name == "saves" {
        return options.worlds;
    }
    if is_in(&["mods", "config", "defaultconfigs", "kubejs", "scripts", "patchouli_books", "journeymap", "bluemap"]) {
        return options.mods;
    }
    // La .minecraft oficial tiene de todo (versiones, librerías...): solo se trae lo del jugador.
    if official && !is_in(&["resourcepacks", "shaderpacks", "options.txt", "optionsof.txt", "optionsshaders.txt", "servers.dat", "screenshots"]) {
        return false;
    }
    if name.starts_with("minecraftinstance") || name.ends_with(".log") {
        return false;
    }
    options.other
}

/// Crea una instancia de Velin copiando lo elegido. `defaults` es (RAM, usuario). Si algo falla no queda a medias.
pub fn import(paths: &Paths, candidate: &ImportCandidate, options: ImportOptions, defaults: (i32, &str)) -> Result<String, String> {
    if !candidate.source_dir.is_dir() {
        return Err(format!("No se encontró la carpeta del juego: {}", candidate.source_dir.display()));
    }
    let wanted = sanitize_name(&candidate.name);
    let name = unique_name(paths, if wanted.trim().is_empty() { "Importada" } else { wanted.trim() });
    let instance = Instance {
        name: name.clone(),
        mc_version: candidate.mc_version.clone(),
        loader: candidate.loader,
        loader_version: candidate.loader_version.clone(),
        ram_mb: if candidate.ram_mb > 0 { candidate.ram_mb } else { defaults.0 },
        username: defaults.1.to_string(),
        ..Instance::default()
    };
    let result = (|| {
        instance.ensure_folders(paths)?;
        let game = instance.game_dir(paths);
        let official = candidate.launcher == LauncherKind::Minecraft;
        for entry in std::fs::read_dir(&candidate.source_dir)?.flatten() {
            let file_name = entry.file_name();
            if !should_copy(&file_name.to_string_lossy(), official, options) {
                continue;
            }
            if entry.path().is_dir() {
                copy_dir_all(&entry.path(), &game.join(&file_name))?;
            } else {
                std::fs::copy(entry.path(), game.join(&file_name))?;
            }
        }
        instance.save(paths)
    })();
    match result {
        Ok(()) => Ok(name),
        Err(e) => {
            let _ = std::fs::remove_dir_all(instance.instance_dir(paths));
            Err(format!("No se pudo importar «{}»: {e}", candidate.name))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    #[test]
    fn lee_prism_y_curseforge() {
        let pack = r#"{"components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"net.minecraftforge","version":"1.20.1-47.2.0"}]}"#;
        let c = parse_prism("[General]\nname=Mi pack\r\nMaxMemAlloc=6144\n", pack, "carpeta", PathBuf::new()).unwrap();
        assert_eq!((c.name.as_str(), c.mc_version.as_str(), c.loader, c.loader_version.as_deref(), c.ram_mb), ("Mi pack", "1.20.1", ModLoader::Forge, Some("47.2.0"), 6144));
        let c = parse_curseforge(r#"{"gameVersion":"1.19.2","baseModLoader":{"name":"fabric-0.14.21-1.19.2"}}"#, "carpeta", PathBuf::new()).unwrap();
        assert_eq!((c.name.as_str(), c.loader, c.loader_version.as_deref()), ("carpeta", ModLoader::Fabric, Some("0.14.21")));
        assert!(parse_curseforge("{}", "x", PathBuf::new()).is_none());
    }

    #[test]
    fn entiende_los_identificadores_de_version() {
        let p = |s: &str| parse_version_id(s);
        assert_eq!(p("1.20.1"), Some(("1.20.1".into(), ModLoader::Vanilla, None)));
        assert_eq!(p("24w14a"), Some(("24w14a".into(), ModLoader::Vanilla, None)));
        assert_eq!(p("fabric-loader-0.15.7-1.20.1"), Some(("1.20.1".into(), ModLoader::Fabric, Some("0.15.7".into()))));
        assert_eq!(p("1.20.1-forge-47.2.0"), Some(("1.20.1".into(), ModLoader::Forge, Some("47.2.0".into()))));
        assert_eq!(p("1.12.2-forge1.12.2-14.23.5.2860").map(|x| x.1), Some(ModLoader::Forge));
        assert_eq!(p("neoforge-20.4.200").map(|x| x.0), Some("1.20.4".into()));
        assert_eq!(p("neoforge-21.0.14-beta").map(|x| x.0), Some("1.21".into()));
        for other in ["latest-release", "OptiFine_1.20", ""] {
            assert_eq!(p(other), None, "{other}");
        }
    }

    #[test]
    fn detecta_e_importa_respetando_las_opciones() {
        let root = temp_dir("otro-launcher");
        let dir = root.join("instances").join("A");
        for sub in ["minecraft/saves/M", "minecraft/mods", "minecraft/logs", "minecraft/resourcepacks"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join("instance.cfg"), "name=Traida\n").unwrap();
        std::fs::write(dir.join("mmc-pack.json"), r#"{"components":[{"uid":"net.minecraft","version":"1.21"}]}"#).unwrap();
        std::fs::write(dir.join("minecraft/mods/a.jar"), "x").unwrap();
        let found = scan_folder(&root.join("instances"));
        assert_eq!(found.len(), 1);
        let paths = Paths::new(root.join("velin"));
        let name = import(&paths, &found[0], ImportOptions { worlds: false, mods: true, other: true }, (4096, "Steve")).unwrap();
        let instance = crate::services::instances::load_all(&paths).remove(0);
        assert_eq!((instance.name.as_str(), instance.ram_mb), (name.as_str(), 4096));
        let game = instance.game_dir(&paths);
        assert!(game.join("mods/a.jar").is_file() && game.join("resourcepacks").is_dir());
        assert!(!game.join("saves/M").exists() && !game.join("logs").exists());
    }
}
