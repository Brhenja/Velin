//! Resource packs, shaders y datapacks de una instancia: dónde viven, cuáles hay, quitarlos e instalar uno desde Modrinth o CurseForge.
//! Los datapacks van dentro de un mundo (`saves/<mundo>/datapacks`).

use std::path::{Path, PathBuf};

use crate::models::content::{ContentSource, ContentType};
use crate::models::instance::Instance;
use crate::services::mod_installer::{CurseForge, ModCatalog, Modrinth};
use crate::services::paths::Paths;

/// La carpeta donde va ese tipo de contenido. Los datapacks necesitan el nombre del mundo.
pub fn content_dir(paths: &Paths, instance: &Instance, kind: ContentType, world: Option<&str>) -> Option<PathBuf> {
    let game = instance.game_dir(paths);
    match kind {
        ContentType::ResourcePack => Some(game.join("resourcepacks")),
        ContentType::Shader => Some(game.join("shaderpacks")),
        ContentType::DataPack => world.filter(|w| !w.is_empty() && !w.contains(['/', '\\'])).map(|w| game.join("saves").join(w).join("datapacks")),
        _ => None,
    }
}

/// Los mundos de la instancia (las carpetas de `saves`).
pub fn worlds(paths: &Paths, instance: &Instance) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(instance.game_dir(paths).join("saves"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    found.sort_by_key(|w| w.to_lowercase());
    found
}

/// Lo que hay instalado: archivos y carpetas, por nombre.
pub fn installed(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.'))
        .collect();
    found.sort_by_key(|n| n.to_lowercase());
    found
}

/// Quita un pack (archivo o carpeta) de esa carpeta. Rechaza nombres que salgan de ella.
pub fn remove(dir: &Path, name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains(['/', '\\']) || name == ".." {
        return Err("Nombre inválido.".to_string());
    }
    let path = dir.join(name);
    let result = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
    result.map_err(|e| format!("No se pudo quitar {name}: {e}"))
}

/// Solo el nombre de archivo: lo que venga de internet no puede elegir otra carpeta.
fn safe_name(name: &str) -> Option<String> {
    Path::new(name).file_name().map(|n| n.to_string_lossy().to_string()).filter(|n| !n.is_empty() && !n.starts_with('.'))
}

/// Instala la versión más nueva para la versión de Minecraft de la instancia. Devuelve el nombre del archivo.
pub fn install(source: ContentSource, project_id: &str, dest_dir: &Path, mc_version: &str, cf_key: &str, status: &mut dyn FnMut(&str)) -> Result<String, String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("No se pudo crear la carpeta: {e}"))?;
    match source {
        ContentSource::Modrinth => {
            let modrinth = Modrinth::new();
            status("Buscando versiones...");
            let versions = modrinth.api.get_project_versions(project_id, Some(mc_version)).map_err(|e| e.to_string())?;
            let version = versions.into_iter().next().ok_or_else(|| format!("No hay una versión para Minecraft {mc_version}."))?;
            let file = version.files.iter().find(|f| f.primary).or_else(|| version.files.first()).ok_or("Esa versión no trae archivos.")?;
            let name = safe_name(&file.filename).ok_or("El archivo tiene un nombre inválido.")?;
            let dest = dest_dir.join(&name);
            if dest.exists() {
                return Err(format!("{name} ya está instalado."));
            }
            status(&format!("Descargando {name}..."));
            modrinth.fetch(file, &dest)?;
            Ok(name)
        }
        ContentSource::CurseForge => {
            let cf = CurseForge::new(cf_key)?;
            let id = project_id.parse::<i32>().map_err(|_| "Número de proyecto inválido.".to_string())?;
            status("Buscando versiones...");
            let mut files = cf.api.get_files(id, Some(mc_version), 0).map_err(|e| e.to_string())?;
            files.sort_by(|a, b| b.file_date.cmp(&a.file_date));
            let file = files.into_iter().next().ok_or_else(|| format!("No hay una versión para Minecraft {mc_version}."))?;
            let name = safe_name(&file.file_name).ok_or("El archivo tiene un nombre inválido.")?;
            let dest = dest_dir.join(&name);
            if dest.exists() {
                return Err(format!("{name} ya está instalado."));
            }
            let url = crate::services::mod_installer::CfCatalog::download_url(&cf, id, &file).ok_or("El autor no permite bajarlo desde fuera de CurseForge: instalalo desde su página.")?;
            status(&format!("Descargando {name}..."));
            crate::services::mod_installer::CfCatalog::fetch(&cf, &url, &file, &dest)?;
            Ok(name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    #[test]
    fn carpetas_listado_y_borrado_seguro() {
        let paths = Paths::new(temp_dir("contenido"));
        let instance = Instance { name: "i".into(), ..Instance::default() };
        let game = instance.game_dir(&paths);
        assert_eq!(content_dir(&paths, &instance, ContentType::ResourcePack, None), Some(game.join("resourcepacks")));
        assert_eq!(content_dir(&paths, &instance, ContentType::DataPack, None), None);
        assert_eq!(content_dir(&paths, &instance, ContentType::DataPack, Some("../x")), None);
        std::fs::create_dir_all(game.join("saves").join("Mundo")).unwrap();
        assert_eq!(worlds(&paths, &instance), vec!["Mundo"]);
        let dir = content_dir(&paths, &instance, ContentType::DataPack, Some("Mundo")).unwrap();
        std::fs::create_dir_all(dir.join("carpeta")).unwrap();
        std::fs::write(dir.join("a.zip"), b"x").unwrap();
        assert_eq!(installed(&dir), vec!["a.zip", "carpeta"]);
        assert!(remove(&dir, "../a.zip").is_err());
        remove(&dir, "carpeta").unwrap();
        remove(&dir, "a.zip").unwrap();
        assert!(installed(&dir).is_empty());
        assert_eq!(safe_name("../../evil.zip").as_deref(), Some("evil.zip"));
    }
}
