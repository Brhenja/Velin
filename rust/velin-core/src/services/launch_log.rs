//! Log de depuración de un lanzamiento (port de `LaunchLog.cs`): el comando completo (con el accessToken oculto) y toda la salida del
//! proceso de Minecraft. Se sobrescribe en cada lanzamiento. Si el juego se cierra con un error, de ahí sale el diagnóstico.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Lo máximo que se lee del final del archivo para armar la "cola" (1 MB): un log enorme no se carga entero.
const MAX_TAIL_BYTES: u64 = 1_048_576;

pub struct LaunchLog {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl LaunchLog {
    /// Crea (o pisa) el archivo del log y su carpeta.
    pub fn create(path: &Path) -> std::io::Result<LaunchLog> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = File::create(path)?;
        Ok(LaunchLog { path: path.to_path_buf(), file: Mutex::new(Some(file)) })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Agrega una línea. El log nunca debe romper el lanzamiento: los errores de escritura se ignoran.
    pub fn line(&self, text: &str) {
        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = guard.as_mut() {
            // En Windows se usa \r\n: el Bloc de notas de XP / 7 no entiende los saltos de línea solos.
            let end = if cfg!(windows) { "\r\n" } else { "\n" };
            let _ = file.write_all(format!("{text}{end}").as_bytes());
            let _ = file.flush();
        }
    }

    /// Cierra el archivo (las líneas que lleguen después se descartan).
    pub fn close(&self) {
        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
}

/// Las últimas `lines` líneas del log (se puede leer aunque el juego todavía lo esté escribiendo). Si no se puede leer, devuelve "".
pub fn read_tail(path: &Path, lines: usize) -> String {
    read_tail_inner(path, lines).unwrap_or_default()
}

fn read_tail_inner(path: &Path, lines: usize) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(MAX_TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).to_string();
    // Si se empezó a leer a mitad del archivo, la primera línea está cortada: se descarta.
    let text = if start > 0 {
        match text.find('\n') {
            Some(i) => text[i + 1..].to_string(),
            None => String::new(),
        }
    } else {
        text
    };
    let all: Vec<&str> = text.lines().collect();
    let skip = all.len().saturating_sub(lines);
    Some(all[skip..].join("\n"))
}

/// Arma el comando como texto, reemplazando el valor que sigue a `--accessToken` por `***`.
pub fn format_command(exe: &str, args: &[String]) -> String {
    let mut parts = vec![quote(exe)];
    let mut previous: Option<&str> = None;
    for arg in args {
        let hide = previous.map_or(false, |p| p.eq_ignore_ascii_case("--accessToken"));
        parts.push(quote(if hide { "***" } else { arg.as_str() }));
        previous = Some(arg.as_str());
    }
    parts.join(" ")
}

fn quote(text: &str) -> String {
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        format!("\"{text}\"")
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn el_comando_oculta_el_token_y_pone_comillas_donde_hace_falta() {
        let command = format_command("C:\\Program Files\\Java\\bin\\javaw.exe", &args(&["-Xmx2G", "--accessToken", "secreto-123", "--gameDir", "C:\\mi carpeta", "--vacio", ""]));
        assert_eq!(command, "\"C:\\Program Files\\Java\\bin\\javaw.exe\" -Xmx2G --accessToken *** --gameDir \"C:\\mi carpeta\" --vacio \"\"");
        assert!(!command.contains("secreto"));
        // Sin importar mayúsculas.
        assert!(!format_command("java", &args(&["--ACCESSTOKEN", "abc"])).contains("abc"));
        // Un token al final sin valor no rompe.
        assert_eq!(format_command("java", &args(&["--accessToken"])), "java --accessToken");
    }

    #[test]
    fn escribe_lineas_y_se_lee_la_cola() {
        let dir = temp_dir("log-cola");
        let path = dir.join("sub").join("velin-launch.log");
        let log = LaunchLog::create(&path).unwrap();
        for i in 1..=10 {
            log.line(&format!("línea {i} con acentos ñ"));
        }
        assert_eq!(read_tail(&path, 3), "línea 8 con acentos ñ\nlínea 9 con acentos ñ\nlínea 10 con acentos ñ");
        assert_eq!(read_tail(&path, 100).lines().count(), 10);
        assert_eq!(read_tail(&path, 0), "");

        // Después de cerrar, lo que llegue se descarta.
        log.close();
        log.line("tarde");
        assert!(!read_tail(&path, 100).contains("tarde"));
        assert_eq!(log.path(), path.as_path());

        // Crear de nuevo pisa el contenido anterior.
        let again = LaunchLog::create(&path).unwrap();
        again.line("nuevo");
        assert_eq!(read_tail(&path, 10), "nuevo");
    }

    #[test]
    fn leer_un_log_que_no_existe_da_texto_vacio() {
        assert_eq!(read_tail(&temp_dir("log-nada").join("no-existe.log"), 5), "");
    }

    #[test]
    fn un_log_enorme_solo_se_lee_por_el_final() {
        let dir = temp_dir("log-enorme");
        let path = dir.join("grande.log");
        let mut text = String::new();
        for i in 0..60_000 {
            text.push_str(&format!("esta es la línea número {i}\n"));
        }
        assert!(text.len() as u64 > MAX_TAIL_BYTES);
        fs::write(&path, &text).unwrap();
        let tail = read_tail(&path, 2);
        assert_eq!(tail, "esta es la línea número 59998\nesta es la línea número 59999");
    }

    #[test]
    fn varios_hilos_escriben_sin_mezclar_las_lineas() {
        let dir = temp_dir("log-hilos");
        let path = dir.join("hilos.log");
        let log = std::sync::Arc::new(LaunchLog::create(&path).unwrap());
        let handles: Vec<_> = (0..4)
            .map(|t| {
                let log = log.clone();
                std::thread::spawn(move || {
                    for i in 0..50 {
                        log.line(&format!("hilo {t} linea {i} {}", "x".repeat(40)));
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let text = read_tail(&path, 1000);
        assert_eq!(text.lines().count(), 200);
        assert!(text.lines().all(|l| l.starts_with("hilo ") && l.ends_with(&"x".repeat(40))), "hay líneas mezcladas");
    }
}
