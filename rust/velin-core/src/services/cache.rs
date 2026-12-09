//! La carpeta de caché (`data/cache`: imágenes y otras cosas que se pueden volver a bajar): cuánto ocupa y cómo vaciarla.
//! Es lo que usan "Tamaño de la caché" y "Vaciar caché" de Ajustes > Red y datos.

use std::fs;
use std::path::Path;

/// Cuántos bytes ocupan todos los archivos de la carpeta y sus subcarpetas (0 si no existe).
pub fn size_bytes(dir: &Path) -> u64 {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return 0,
    };
    let mut total = 0u64;
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => total += size_bytes(&path),
            Ok(t) if t.is_file() => total += entry.metadata().map(|m| m.len()).unwrap_or(0),
            _ => {}
        }
    }
    total
}

/// Borra todo lo que hay adentro (la carpeta en sí queda). Lo que no se pueda borrar se saltea. Devuelve cuántos archivos se borraron.
pub fn clear(dir: &Path) -> usize {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return 0,
    };
    let mut removed = 0;
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => {
                removed += clear(&path);
                let _ = fs::remove_dir(&path);
            }
            Ok(_) => {
                if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
            Err(_) => {}
        }
    }
    removed
}

/// "12.3" (megabytes con un decimal), como lo muestra el C#.
pub fn megabytes_text(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_048_576.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    #[test]
    fn mide_y_vacia_con_subcarpetas() {
        let dir = temp_dir("cache");
        assert_eq!(size_bytes(&dir), 0);
        assert_eq!(size_bytes(&dir.join("no-existe")), 0);
        fs::write(dir.join("a.png"), vec![0u8; 1000]).unwrap();
        fs::create_dir_all(dir.join("sub").join("mas")).unwrap();
        fs::write(dir.join("sub").join("b.png"), vec![0u8; 500]).unwrap();
        fs::write(dir.join("sub").join("mas").join("c.png"), vec![0u8; 24]).unwrap();
        assert_eq!(size_bytes(&dir), 1524);
        assert_eq!(clear(&dir), 3);
        assert_eq!(size_bytes(&dir), 0);
        assert!(dir.exists(), "la carpeta de la caché queda");
        assert!(!dir.join("sub").exists());
        assert_eq!(clear(&dir.join("no-existe")), 0);
    }

    #[test]
    fn el_texto_de_megabytes() {
        assert_eq!(megabytes_text(0), "0.0");
        assert_eq!(megabytes_text(1_048_576), "1.0");
        assert_eq!(megabytes_text(12_900_000), "12.3");
    }
}
