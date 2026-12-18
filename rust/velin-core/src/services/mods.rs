//! Los mods instalados de una instancia. Desactivar un mod es renombrarlo a `.jar.disabled` (igual que la versión en C#).

use std::path::Path;

const DISABLED: &str = ".disabled";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModFile {
    /// El nombre real en el disco.
    pub file_name: String,
    pub enabled: bool,
}

impl ModFile {
    /// El nombre sin `.disabled`.
    pub fn name(&self) -> &str {
        if self.enabled { &self.file_name } else { &self.file_name[..self.file_name.len() - DISABLED.len()] }
    }
}

/// Los `.jar` y `.jar.disabled` de la carpeta, por nombre.
pub fn list(dir: &Path) -> Vec<ModFile> {
    let mut found: Vec<ModFile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let file_name = e.file_name().to_string_lossy().to_string();
            let lower = file_name.to_ascii_lowercase();
            if lower.ends_with(".jar") {
                Some(ModFile { file_name, enabled: true })
            } else if lower.ends_with(".jar.disabled") {
                Some(ModFile { file_name, enabled: false })
            } else {
                None
            }
        })
        .collect();
    found.sort_by_key(|m| m.name().to_lowercase());
    found
}

/// Un mod de la lista de instalados: el archivo más lo que el índice sabe de él.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRow {
    pub file_name: String,
    pub enabled: bool,
    /// El título del proyecto, o el nombre del archivo si se agregó a mano.
    pub name: String,
    /// "modrinth", "curseforge" o vacío si se agregó a mano.
    pub source: String,
    pub pinned: bool,
    /// Segundos desde 1970 de cuando llegó el archivo (para ordenar por reciente).
    pub date: i64,
}

fn file_seconds(path: &Path) -> i64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.created().or_else(|_| m.modified()).ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Los mods de la carpeta junto con lo que dice el índice (`mods.json`) de cada uno.
pub fn installed_rows(dir: &Path, index: &crate::models::modrinth::InstalledModsIndex) -> Vec<InstalledRow> {
    list(dir)
        .into_iter()
        .map(|m| {
            let known = index.mods.iter().find(|i| i.filename.eq_ignore_ascii_case(m.name()));
            InstalledRow {
                date: file_seconds(&dir.join(&m.file_name)),
                name: known.filter(|k| !k.project_title.is_empty()).map_or_else(|| m.name().to_string(), |k| k.project_title.clone()),
                source: known.map(|k| k.source.clone()).unwrap_or_default(),
                pinned: known.map_or(false, |k| k.pinned),
                enabled: m.enabled,
                file_name: m.file_name,
            }
        })
        .collect()
}

/// Activa o desactiva un mod. No pisa otro archivo que ya se llame así.
pub fn toggle(dir: &Path, file_name: &str) -> Result<String, String> {
    let item = list(dir).into_iter().find(|m| m.file_name == file_name).ok_or("Ese mod ya no está en la carpeta.")?;
    let new_name = if item.enabled { format!("{file_name}{DISABLED}") } else { item.name().to_string() };
    let target = dir.join(&new_name);
    if target.exists() {
        return Err(format!("Ya hay un archivo llamado {new_name}."));
    }
    std::fs::rename(dir.join(file_name), target).map_err(|e| format!("No se pudo cambiar el mod (¿está abierto el juego?): {e}"))?;
    Ok(new_name)
}

pub fn remove(dir: &Path, file_name: &str) -> Result<(), String> {
    std::fs::remove_file(dir.join(file_name)).map_err(|e| format!("No se pudo borrar el mod: {e}"))
}

/// Copia un `.jar` a la carpeta de mods.
pub fn add(dir: &Path, source: &Path) -> Result<String, String> {
    let name = source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if !name.to_ascii_lowercase().ends_with(".jar") {
        return Err("Solo se pueden agregar archivos .jar.".to_string());
    }
    if dir.join(&name).exists() || dir.join(format!("{name}{DISABLED}")).exists() {
        return Err(format!("{name} ya está instalado."));
    }
    std::fs::create_dir_all(dir).and_then(|_| std::fs::copy(source, dir.join(&name))).map_err(|e| format!("No se pudo agregar el mod: {e}"))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    #[test]
    fn agrega_desactiva_y_borra() {
        let base = temp_dir("mods");
        let source = base.join("sodio.jar");
        std::fs::write(&source, b"x").unwrap();
        let dir = base.join("mods");
        assert!(list(&dir).is_empty());
        assert_eq!(add(&dir, &source).unwrap(), "sodio.jar");
        assert!(add(&dir, &source).is_err());
        let off = toggle(&dir, "sodio.jar").unwrap();
        assert_eq!(off, "sodio.jar.disabled");
        assert_eq!(list(&dir), vec![ModFile { file_name: off.clone(), enabled: false }]);
        assert_eq!(list(&dir)[0].name(), "sodio.jar");
        assert!(add(&dir, &source).is_err());
        assert_eq!(toggle(&dir, &off).unwrap(), "sodio.jar");
        let rows = installed_rows(&dir, &Default::default());
        assert_eq!((rows.len(), rows[0].name.as_str(), rows[0].source.as_str()), (1, "sodio.jar", ""));
        remove(&dir, "sodio.jar").unwrap();
        assert!(list(&dir).is_empty());
    }
}
