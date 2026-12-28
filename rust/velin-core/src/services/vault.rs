//! Las operaciones del Vault (la carpeta personal de archivos de Velin): listar, crear carpetas, renombrar, borrar y agregar. Todo queda
//! dentro de la carpeta raíz. También calcula cuánto ocupa una carpeta.

use std::path::{Path, PathBuf};

use crate::services::instances::copy_dir_all;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Lo que hay en la carpeta: primero las carpetas, después los archivos, por nombre.
pub fn list(dir: &Path) -> Vec<Entry> {
    let mut found: Vec<Entry> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let meta = e.metadata().ok();
            let is_dir = meta.as_ref().map_or(false, |m| m.is_dir());
            Entry { name: e.file_name().to_string_lossy().to_string(), is_dir, size: if is_dir { 0 } else { meta.map_or(0, |m| m.len()) } }
        })
        .collect();
    found.sort_by_key(|e| (!e.is_dir, e.name.to_lowercase()));
    found
}

/// Un nombre que sirve en Windows y no sale de la carpeta.
pub fn is_valid_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name != "." && name != ".." && !name.ends_with('.') && !name.chars().any(|c| r#"<>:"/\|?*"#.contains(c) || c.is_control())
}

pub fn new_folder(dir: &Path, name: &str) -> Result<(), String> {
    if !is_valid_name(name) {
        return Err("Ese nombre no es válido.".to_string());
    }
    std::fs::create_dir(dir.join(name.trim())).map_err(|e| format!("No se pudo crear la carpeta: {e}"))
}

pub fn rename(dir: &Path, old: &str, new: &str) -> Result<(), String> {
    if !is_valid_name(old) || !is_valid_name(new) {
        return Err("Ese nombre no es válido.".to_string());
    }
    let (from, to) = (dir.join(old), dir.join(new.trim()));
    // Cambiar solo mayúsculas es el mismo archivo en Windows: se permite.
    if to.exists() && !old.eq_ignore_ascii_case(new.trim()) {
        return Err("Ya hay algo con ese nombre.".to_string());
    }
    std::fs::rename(from, to).map_err(|e| format!("No se pudo renombrar: {e}"))
}

pub fn remove(dir: &Path, name: &str) -> Result<(), String> {
    if !is_valid_name(name) {
        return Err("Ese nombre no es válido.".to_string());
    }
    let path = dir.join(name);
    let result = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
    result.map_err(|e| format!("No se pudo borrar {name}: {e}"))
}

/// Copia un archivo o carpeta adentro de `dir`, con otro nombre ("x (2)") si ya existe.
pub fn add(dir: &Path, source: &Path) -> Result<String, String> {
    let name = source.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("No se puede copiar eso.")?;
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && source.is_file() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let mut target: PathBuf = dir.join(&name);
    for n in 2.. {
        if !target.exists() {
            break;
        }
        target = dir.join(format!("{stem} ({n}){ext}"));
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let result = if source.is_dir() { copy_dir_all(source, &target) } else { std::fs::copy(source, &target).map(|_| ()) };
    result.map_err(|e| format!("No se pudo copiar {name}: {e}"))?;
    Ok(target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
}

/// Cuántos bytes ocupa todo lo que hay adentro (sin seguir enlaces).
pub fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// "512 B", "1.5 MB", "2.10 GB".
pub fn format_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.2} GB", b as f64 / f64::from(1 << 30)),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / f64::from(1 << 20)),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} B"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    #[test]
    fn operaciones_dentro_de_la_carpeta() {
        let root = temp_dir("vault");
        let dir = root.join("v");
        std::fs::write(root.join("a.txt"), b"hola").unwrap();
        assert_eq!(add(&dir, &root.join("a.txt")).unwrap(), "a.txt");
        assert_eq!(add(&dir, &root.join("a.txt")).unwrap(), "a (2).txt");
        new_folder(&dir, "zeta").unwrap();
        assert_eq!(list(&dir).iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["zeta", "a (2).txt", "a.txt"]);
        assert_eq!(dir_size(&dir), 8);
        assert!(rename(&dir, "a.txt", "a (2).txt").is_err());
        rename(&dir, "a.txt", "b.txt").unwrap();
        for bad in ["..", "x/y", "c:", ""] {
            assert!(new_folder(&dir, bad).is_err() && remove(&dir, bad).is_err(), "{bad}");
        }
        remove(&dir, "zeta").unwrap();
        remove(&dir, "b.txt").unwrap();
        assert_eq!(list(&dir).len(), 1);
        assert_eq!((format_size(10).as_str(), format_size(3 << 20).as_str()), ("10 B", "3.0 MB"));
    }
}
