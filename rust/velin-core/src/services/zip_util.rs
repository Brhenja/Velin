use std::fs;
use std::io;
use std::path::Path;

/// Extrae un .zip en una carpeta, pisando lo que ya haya. Los nombres peligrosos (con ".." o rutas absolutas) se saltean.
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("no se pudo abrir {}: {e}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("{} no es un .zip válido: {e}", zip_path.display()))?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let relative = match entry.enclosed_name() {
            Some(p) => p,
            None => continue,
        };
        let target = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = fs::File::create(&target).map_err(|e| format!("{}: {e}", target.display()))?;
        io::copy(&mut entry, &mut out).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::io::{Cursor, Write};

    /// Arma un .zip en memoria con esos archivos (nombre, contenido).
    pub fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in files {
            writer.start_file(*name, options).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::make_zip;
    use super::*;
    use crate::services::test_util::temp_dir;

    #[test]
    fn extrae_archivos_y_carpetas_y_pisa_lo_que_habia() {
        let dir = temp_dir("zip-extraer");
        let zip_path = dir.join("a.zip");
        fs::write(&zip_path, make_zip(&[("uno.txt", b"1"), ("sub/dos.txt", b"22"), ("sub/hondo/tres.txt", b"333")])).unwrap();
        let dest = dir.join("salida");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("uno.txt"), b"viejo").unwrap();

        extract_zip(&zip_path, &dest).unwrap();
        assert_eq!(fs::read(dest.join("uno.txt")).unwrap(), b"1");
        assert_eq!(fs::read(dest.join("sub").join("dos.txt")).unwrap(), b"22");
        assert_eq!(fs::read(dest.join("sub").join("hondo").join("tres.txt")).unwrap(), b"333");
    }

    #[test]
    fn los_nombres_peligrosos_se_saltean() {
        let dir = temp_dir("zip-peligroso");
        let zip_path = dir.join("mal.zip");
        fs::write(&zip_path, make_zip(&[("../escapa.txt", b"x"), ("ok.txt", b"bien")])).unwrap();
        let dest = dir.join("salida");
        extract_zip(&zip_path, &dest).unwrap();
        assert!(!dir.join("escapa.txt").exists());
        assert_eq!(fs::read(dest.join("ok.txt")).unwrap(), b"bien");
    }

    #[test]
    fn un_archivo_que_no_es_zip_da_error() {
        let dir = temp_dir("zip-invalido");
        let path = dir.join("no.zip");
        fs::write(&path, b"esto no es un zip").unwrap();
        assert!(extract_zip(&path, &dir.join("x")).is_err());
        assert!(extract_zip(&dir.join("no-existe.zip"), &dir.join("x")).is_err());
    }
}
