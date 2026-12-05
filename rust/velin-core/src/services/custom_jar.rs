//! Instancias con un `.jar` de cliente propio (port de `CustomJar.cs`): se crea una carpeta en `data/instances`, se mete el `.jar`
//! adentro y Velin lo reconoce como una versión personalizada (por ejemplo, un Minecraft modificado).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// El primer `.jar` que haya directamente en la carpeta (por orden alfabético; no busca en subcarpetas).
pub fn find_jar_in(dir: &Path) -> Option<PathBuf> {
    let mut jars: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().map_or(false, |e| e.eq_ignore_ascii_case("jar")))
        .collect();
    jars.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
    jars.into_iter().next()
}

/// Los clientes modernos (1.14+) traen `version.json` con el id de la versión. Los viejos no: ahí devuelve `None` y se le pregunta
/// al usuario cuál es la versión base.
pub fn try_read_version(jar_path: &Path) -> Option<String> {
    let file = fs::File::open(jar_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut entry = archive.by_name("version.json").ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    let json: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let id = json.get("id")?.as_str()?.trim();
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

/// Dos fechas "iguales" para el sistema de archivos: algunos (FAT) guardan la hora con 2 segundos de resolución.
fn same_time(a: SystemTime, b: SystemTime) -> bool {
    let diff = match a.duration_since(b) {
        Ok(d) => d,
        Err(e) => e.duration(),
    };
    diff < Duration::from_secs(2)
}

/// Copia el `.jar` propio como cliente de la instancia (`versions/<version>.jar`) solo si hace falta: si falta o cambió (tamaño o
/// fecha). Devuelve `true` si copió.
pub fn prepare_client_jar(custom_jar_path: &Path, client_jar_path: &Path) -> Result<bool, String> {
    let source = fs::metadata(custom_jar_path).map_err(|_| format!("No se encontró el .jar propio de la instancia: {}", custom_jar_path.display()))?;
    let source_time = source.modified().ok();

    if let Ok(dest) = fs::metadata(client_jar_path) {
        let same_date = match (source_time, dest.modified().ok()) {
            (Some(a), Some(b)) => same_time(a, b),
            _ => false,
        };
        if dest.len() == source.len() && same_date {
            return Ok(false);
        }
    }

    if let Some(parent) = client_jar_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear {}: {e}", parent.display()))?;
    }
    fs::copy(custom_jar_path, client_jar_path).map_err(|e| format!("No se pudo copiar el .jar propio a {}: {e}", client_jar_path.display()))?;
    // Se le deja la fecha del original para reconocerlo la próxima vez. Si no se puede, el peor caso es copiarlo de nuevo.
    if let Some(time) = source_time {
        if let Ok(file) = fs::OpenOptions::new().write(true).open(client_jar_path) {
            let _ = file.set_modified(time);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;
    use crate::services::zip_util::test_support::make_zip;

    #[test]
    fn encuentra_el_primer_jar_por_nombre_sin_mirar_subcarpetas() {
        let dir = temp_dir("jar-buscar");
        assert_eq!(find_jar_in(&dir), None);
        assert_eq!(find_jar_in(&dir.join("no-existe")), None);
        fs::write(dir.join("notas.txt"), b"x").unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub").join("0-adentro.jar"), b"x").unwrap();
        assert_eq!(find_jar_in(&dir), None, "no busca en subcarpetas");
        fs::write(dir.join("b-cliente.jar"), b"x").unwrap();
        fs::write(dir.join("A-otro.JAR"), b"x").unwrap();
        assert_eq!(find_jar_in(&dir).unwrap().file_name().unwrap(), "A-otro.JAR");
    }

    #[test]
    fn lee_la_version_del_jar_si_la_trae() {
        let dir = temp_dir("jar-version");
        let moderno = dir.join("moderno.jar");
        fs::write(&moderno, make_zip(&[("version.json", br#"{"id": " 1.21.1 ","name":"x"}"#), ("net/minecraft/Main.class", b"c")])).unwrap();
        assert_eq!(try_read_version(&moderno).as_deref(), Some("1.21.1"));

        let con_bom = dir.join("bom.jar");
        let mut json = vec![0xEF, 0xBB, 0xBF];
        json.extend_from_slice(br#"{"id":"1.20.4"}"#);
        fs::write(&con_bom, make_zip(&[("version.json", &json[..])])).unwrap();
        assert_eq!(try_read_version(&con_bom).as_deref(), Some("1.20.4"));

        let viejo = dir.join("viejo.jar");
        fs::write(&viejo, make_zip(&[("net/minecraft/Main.class", b"c")])).unwrap();
        assert_eq!(try_read_version(&viejo), None);

        let sin_id = dir.join("sin-id.jar");
        fs::write(&sin_id, make_zip(&[("version.json", br#"{"id":"  "}"#)])).unwrap();
        assert_eq!(try_read_version(&sin_id), None);
        let roto = dir.join("roto.jar");
        fs::write(&roto, make_zip(&[("version.json", b"no es json")])).unwrap();
        assert_eq!(try_read_version(&roto), None);

        let no_zip = dir.join("no-zip.jar");
        fs::write(&no_zip, b"esto no es un zip").unwrap();
        assert_eq!(try_read_version(&no_zip), None);
        assert_eq!(try_read_version(&dir.join("no-existe.jar")), None);
    }

    #[test]
    fn copia_el_cliente_solo_si_falta_o_cambio() {
        let dir = temp_dir("jar-copiar");
        let custom = dir.join("mi-cliente.jar");
        let client = dir.join("versions").join("1.21.1.jar");
        fs::write(&custom, b"cliente-propio-v1").unwrap();

        assert_eq!(prepare_client_jar(&custom, &client), Ok(true));
        assert_eq!(fs::read(&client).unwrap(), b"cliente-propio-v1");
        // Sin cambios: no vuelve a copiar.
        assert_eq!(prepare_client_jar(&custom, &client), Ok(false));

        // Cambió el tamaño: copia.
        fs::write(&custom, b"cliente-propio-v2-mas-largo").unwrap();
        assert_eq!(prepare_client_jar(&custom, &client), Ok(true));
        assert_eq!(fs::read(&client).unwrap(), b"cliente-propio-v2-mas-largo");
        assert_eq!(prepare_client_jar(&custom, &client), Ok(false));

        // Mismo tamaño pero otra fecha: copia.
        fs::write(&custom, b"CLIENTE-PROPIO-V2-MAS-LARGO").unwrap();
        let viejo = SystemTime::now() - Duration::from_secs(3600);
        fs::OpenOptions::new().write(true).open(&custom).unwrap().set_modified(viejo).unwrap();
        assert_eq!(prepare_client_jar(&custom, &client), Ok(true));
        assert_eq!(fs::read(&client).unwrap(), b"CLIENTE-PROPIO-V2-MAS-LARGO");
    }

    #[test]
    fn sin_el_jar_propio_hay_un_error_claro() {
        let dir = temp_dir("jar-falta");
        let error = prepare_client_jar(&dir.join("no-esta.jar"), &dir.join("v.jar")).unwrap_err();
        assert!(error.contains("No se encontró el .jar propio"), "{error}");
        assert!(!dir.join("v.jar").exists());
    }
}
