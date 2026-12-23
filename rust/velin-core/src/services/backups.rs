//! Copias de seguridad de los mundos (la carpeta `saves`) de una instancia. Se guardan en `data/backups/<instancia>/`, fuera de la
//! carpeta de la instancia, así sobreviven si se la elimina. Se conservan las 5 más recientes por instancia.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::models::Instance;
use crate::services::paths::Paths;
use crate::services::time_util::{civil_from_days, days_from_civil};

/// Cuántas copias se guardan por instancia.
pub const KEEP_PER_INSTANCE: usize = 5;

/// Una copia que existe en el disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupInfo {
    pub path: PathBuf,
    /// Segundos desde 1970 (UTC), leídos del nombre del archivo.
    pub created: i64,
    pub size_bytes: u64,
    /// "manual", "mods", "delete", "version", "prerestore" o vacío.
    pub reason: String,
}

fn safe_name(name: &str) -> String {
    name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect()
}

pub fn backup_dir_for(paths: &Paths, instance: &Instance) -> PathBuf {
    paths.backups_dir().join(safe_name(&instance.name))
}

pub fn saves_dir(paths: &Paths, instance: &Instance) -> PathBuf {
    instance.game_dir(paths).join("saves")
}

pub fn has_worlds(paths: &Paths, instance: &Instance) -> bool {
    std::fs::read_dir(saves_dir(paths, instance)).map_or(false, |mut d| d.next().is_some())
}

/// "20261221-101530-123" para un instante (UTC).
fn stamp(unix_millis: i64) -> String {
    let (secs, millis) = (unix_millis.div_euclid(1000), unix_millis.rem_euclid(1000));
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}-{millis:03}", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// El inverso de `stamp` (a segundos).
fn parse_stamp(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() < 19 || b[8] != b'-' || b[15] != b'-' || !text[..19].chars().enumerate().all(|(i, c)| i == 8 || i == 15 || c.is_ascii_digit()) {
        return None;
    }
    let n = |a: usize, z: usize| text[a..z].parse::<i64>().ok();
    let days = days_from_civil(n(0, 4)?, n(4, 6)? as u32, n(6, 8)? as u32);
    Some(days * 86_400 + n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15)?)
}

fn now_millis() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn add_dir(zip: &mut zip::ZipWriter<std::fs::File>, dir: &Path, prefix: &str, options: zip::write::SimpleFileOptions) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            zip.add_directory(format!("{name}/"), options).map_err(|e| e.to_string())?;
            add_dir(zip, &path, &name, options)?;
        } else if kind.is_file() {
            zip.start_file(&name, options).map_err(|e| e.to_string())?;
            let mut file = std::fs::File::open(&path).map_err(|e| format!("No se pudo leer {name}: {e}"))?;
            std::io::copy(&mut file, zip).map_err(|e| format!("No se pudo copiar {name}: {e}"))?;
        }
    }
    Ok(())
}

/// Guarda una copia de los mundos y devuelve el archivo (`None` si no había mundos). Falla si no se pudo copiar (por ejemplo, con el
/// juego abierto). Se queda con las `KEEP_PER_INSTANCE` más recientes.
pub fn backup_worlds(paths: &Paths, instance: &Instance, reason: &str) -> Result<Option<PathBuf>, String> {
    if !has_worlds(paths, instance) {
        return Ok(None);
    }
    let dir = backup_dir_for(paths, instance);
    std::fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear la carpeta de copias: {e}"))?;
    let reason: String = reason.chars().filter(|c| c.is_alphanumeric()).collect();
    let base = format!("saves-{}-{reason}", stamp(now_millis()));
    let mut file = dir.join(format!("{base}.zip"));
    for n in 2.. {
        if !file.exists() {
            break;
        }
        file = dir.join(format!("{base}-{n}.zip"));
    }
    let result = (|| {
        let out = std::fs::File::create(&file).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(out);
        // Compresión rápida: lo más liviano para una PC justa.
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1));
        add_dir(&mut zip, &saves_dir(paths, instance), "saves", options)?;
        zip.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&file);
        return Err(e);
    }
    prune(&dir);
    Ok(Some(file))
}

/// Las copias de la instancia, de la más nueva a la más vieja.
pub fn list_backups(paths: &Paths, instance: &Instance) -> Vec<BackupInfo> {
    let mut found: Vec<BackupInfo> = std::fs::read_dir(backup_dir_for(paths, instance))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let core = name.strip_prefix("saves-")?.strip_suffix(".zip")?.to_string();
            let created = parse_stamp(&core).unwrap_or(0);
            let reason = core.get(20..).unwrap_or("").split('-').next().unwrap_or("").to_string();
            Some(BackupInfo { path: e.path(), created, size_bytes: e.metadata().map_or(0, |m| m.len()), reason })
        })
        .collect();
    found.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.path.cmp(&a.path)));
    found
}

/// Restaura los mundos desde una copia. Antes guarda una copia de lo actual (motivo "prerestore") y extrae a una carpeta temporal:
/// si algo falla, los mundos actuales quedan como estaban.
pub fn restore(paths: &Paths, instance: &Instance, zip_path: &Path) -> Result<(), String> {
    if !zip_path.is_file() {
        return Err("No se encontró la copia.".to_string());
    }
    backup_worlds(paths, instance, "prerestore")?;
    let saves = saves_dir(paths, instance);
    let tag = stamp(now_millis()).replace('-', "");
    let (temp, old) = (saves.with_extension(format!("restoring-{tag}")), saves.with_extension(format!("old-{tag}")));
    let result = (|| {
        std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(std::fs::File::open(zip_path).map_err(|e| e.to_string())?).map_err(|e| format!("La copia está dañada: {e}"))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            // Protección contra rutas maliciosas dentro del .zip (zip slip).
            let relative = entry.enclosed_name().ok_or_else(|| format!("La copia contiene una ruta no válida: {}", entry.name()))?;
            let dest = temp.join(relative);
            if entry.is_dir() {
                std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                continue;
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::io::copy(&mut entry, &mut std::fs::File::create(&dest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
        // Las copias llevan la carpeta "saves" adentro: si al extraer hay una sola carpeta "saves", el contenido real es esa.
        let inner = temp.join("saves");
        let only_saves = inner.is_dir() && std::fs::read_dir(&temp).map_or(false, |d| d.count() == 1);
        let source = if only_saves { inner } else { temp.clone() };
        if saves.exists() {
            std::fs::rename(&saves, &old).map_err(|e| format!("No se pudo apartar los mundos actuales (¿está abierto el juego?): {e}"))?;
        }
        std::fs::rename(&source, &saves).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_dir_all(&temp);
    match result {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&old);
            Ok(())
        }
        Err(e) => {
            // Si ya habíamos apartado los mundos actuales y falló el cambio, se devuelven.
            if !saves.exists() && old.exists() {
                let _ = std::fs::rename(&old, &saves);
            }
            Err(e)
        }
    }
}

pub fn delete(path: &Path) -> Result<(), String> {
    if path.is_file() { std::fs::remove_file(path).map_err(|e| format!("No se pudo borrar la copia: {e}")) } else { Ok(()) }
}

fn prune(dir: &Path) {
    // El nombre empieza con la fecha y la hora, así que ordenarlo por nombre es ordenarlo por antigüedad.
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("saves-") && e.file_name().to_string_lossy().ends_with(".zip"))
        .map(|e| e.path())
        .collect();
    names.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    for old in names.into_iter().skip(KEEP_PER_INSTANCE) {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    fn setup(name: &str) -> (Paths, Instance) {
        let paths = Paths::new(temp_dir(name));
        let instance = Instance { name: "Mi mundo".into(), ..Instance::default() };
        let world = saves_dir(&paths, &instance).join("Mundo1");
        std::fs::create_dir_all(world.join("region")).unwrap();
        std::fs::write(world.join("level.dat"), b"nivel").unwrap();
        std::fs::write(world.join("region").join("r.0.0.mca"), b"region").unwrap();
        (paths, instance)
    }

    #[test]
    fn el_nombre_de_la_carpeta_de_copias_no_tiene_simbolos_prohibidos() {
        assert_eq!(safe_name("Mi: mundo?"), "Mi_ mundo_");
    }

    #[test]
    fn la_fecha_del_nombre_ida_y_vuelta() {
        let t = 1_766_312_130_123; // 2025-12-21 10:15:30.123 UTC
        let s = stamp(t);
        assert_eq!(s, "20251221-101530-123");
        assert_eq!(parse_stamp(&s), Some(t / 1000));
        assert_eq!(parse_stamp("nada"), None);
    }

    #[test]
    fn sin_mundos_no_hay_copia_y_con_mundos_se_guarda_lista_y_restaura() {
        let paths = Paths::new(temp_dir("backups-vacio"));
        let empty = Instance { name: "i".into(), ..Instance::default() };
        assert_eq!(backup_worlds(&paths, &empty, "manual").unwrap(), None);

        let (paths, instance) = setup("backups");
        let file = backup_worlds(&paths, &instance, "manual").unwrap().unwrap();
        assert!(file.starts_with(paths.backups_dir().join("Mi mundo")));
        let listed = list_backups(&paths, &instance);
        assert_eq!((listed.len(), listed[0].reason.as_str()), (1, "manual"));
        assert!(listed[0].size_bytes > 0 && listed[0].created > 1_700_000_000);

        // Se rompe el mundo y se restaura: vuelve lo copiado y queda una copia de lo roto ("prerestore").
        let level = saves_dir(&paths, &instance).join("Mundo1").join("level.dat");
        std::fs::write(&level, b"roto").unwrap();
        std::fs::write(saves_dir(&paths, &instance).join("Mundo1").join("nuevo.txt"), b"x").unwrap();
        restore(&paths, &instance, &file).unwrap();
        assert_eq!(std::fs::read(&level).unwrap(), b"nivel");
        assert!(!saves_dir(&paths, &instance).join("Mundo1").join("nuevo.txt").exists());
        assert!(!saves_dir(&paths, &instance).join("saves").exists());
        assert!(list_backups(&paths, &instance).iter().any(|b| b.reason == "prerestore"));
        delete(&file).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn se_conservan_solo_las_mas_recientes() {
        let (paths, instance) = setup("backups-poda");
        for _ in 0..(KEEP_PER_INSTANCE + 3) {
            backup_worlds(&paths, &instance, "mods").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert_eq!(list_backups(&paths, &instance).len(), KEEP_PER_INSTANCE);
    }

    #[test]
    fn una_copia_con_rutas_peligrosas_no_se_restaura() {
        let (paths, instance) = setup("backups-malo");
        let dir = backup_dir_for(&paths, &instance);
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("saves-20250101-000000-000-manual.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
        zip.start_file("../fuera.txt", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"no").unwrap();
        zip.finish().unwrap();
        assert!(restore(&paths, &instance, &bad).unwrap_err().contains("no válida"));
        // Los mundos de ahora siguen donde estaban.
        assert!(saves_dir(&paths, &instance).join("Mundo1").join("level.dat").exists());
    }
}
