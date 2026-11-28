use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::ids::new_guid_n;

/// Escritura "todo o nada": se escribe a un archivo temporal y recién después reemplaza al definitivo.
/// Así un corte de luz o un cierre a la mitad no deja `settings.json` / `instance.json` truncados.
pub fn write_all_text(path: &Path, content: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)?;
        }
    }
    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(format!(".{}.tmp", &new_guid_n()[..8]));
    let tmp = PathBuf::from(tmp_name);

    let result = fs::write(&tmp, content).and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
