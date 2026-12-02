use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use sha1::{Digest, Sha1};

use super::cancel::CancelToken;
use super::http::HttpClient;
use super::ids::new_guid_n;

/// Descarga de archivos con verificación: baja a un archivo temporal `.part`, comprueba tamaño y SHA1 (si se conocen),
/// reintenta si algo sale mal y solo entonces lo mueve a su lugar. Un corte de internet nunca deja un archivo a medias
/// haciéndose pasar por bueno.
#[derive(Debug, Clone)]
pub struct DownloadOptions {
    pub expected_sha1: Option<String>,
    /// 0 = no se conoce.
    pub expected_size: u64,
    pub attempts: u32,
    /// Espera entre intentos: `retry_delay_ms * número de intento`.
    pub retry_delay_ms: u64,
    /// Para poder cancelar desde otro hilo. Una descarga cancelada no se reintenta.
    pub cancel: Option<CancelToken>,
}

/// El mensaje de error de una descarga cancelada.
pub const CANCELLED: &str = "cancelado";

impl DownloadOptions {
    fn cancelled(&self) -> bool {
        self.cancel.as_ref().map(|c| c.is_cancelled()).unwrap_or(false)
    }
}

impl Default for DownloadOptions {
    fn default() -> Self {
        DownloadOptions { expected_sha1: None, expected_size: 0, attempts: 3, retry_delay_ms: 500, cancel: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadError {
    pub url: String,
    pub message: String,
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "No se pudo descargar {}: {}", self.url, self.message)
    }
}

impl std::error::Error for DownloadError {}

/// Baja `url` a `dest`. `progress(bytes_descargados, total_si_se_conoce)` se llama a medida que llegan los datos.
pub fn download(
    client: &HttpClient,
    url: &str,
    dest: &Path,
    options: &DownloadOptions,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), DownloadError> {
    let fail = |message: String| DownloadError { url: url.to_string(), message };

    if let Some(dir) = dest.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir).map_err(|e| fail(e.to_string()))?;
        }
    }

    let attempts = options.attempts.max(1);
    let mut last = String::new();
    for attempt in 1..=attempts {
        // Nombre temporal único: si dos descargas apuntan al mismo destino, no se pisan.
        let mut tmp_name = dest.as_os_str().to_os_string();
        tmp_name.push(format!(".{}.part", new_guid_n()));
        let tmp = PathBuf::from(tmp_name);

        match try_once(client, url, &tmp, options, progress) {
            Ok(()) => match fs::rename(&tmp, dest) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last = e.to_string();
                    let _ = fs::remove_file(&tmp);
                }
            },
            Err(message) => {
                last = message;
                let _ = fs::remove_file(&tmp);
            }
        }
        if options.cancelled() {
            last = CANCELLED.to_string();
            break;
        }
        if attempt < attempts {
            thread::sleep(Duration::from_millis(options.retry_delay_ms * attempt as u64));
        }
    }
    Err(fail(last))
}

fn try_once(
    client: &HttpClient,
    url: &str,
    tmp: &Path,
    options: &DownloadOptions,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    if options.cancelled() {
        return Err(CANCELLED.to_string());
    }
    let (mut reader, total) = client.get_reader(url).map_err(|e| e.to_string())?;
    let mut file = fs::File::create(tmp).map_err(|e| e.to_string())?;
    let mut hasher = Sha1::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut written: u64 = 0;

    loop {
        if options.cancelled() {
            return Err(CANCELLED.to_string());
        }
        let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read]).map_err(|e| e.to_string())?;
        hasher.update(&buffer[..read]);
        written += read as u64;
        progress(written, total);
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if options.expected_size > 0 && written != options.expected_size {
        return Err(format!("tamaño incorrecto (esperado {}, recibido {})", options.expected_size, written));
    }
    if let Some(expected) = &options.expected_sha1 {
        if !expected.is_empty() {
            let actual = hex_upper(hasher.finalize().as_slice());
            if !actual.eq_ignore_ascii_case(expected) {
                return Err("el archivo descargado no coincide con su hash SHA1".to_string());
            }
        }
    }
    Ok(())
}

/// true si el archivo existe y, cuando el tamaño esperado se conoce, mide lo que debería.
pub fn is_valid_existing(path: &Path, expected_size: u64) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (expected_size == 0 || meta.len() == expected_size),
        Err(_) => false,
    }
}

fn hex_upper(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02X}", b)).collect()
}

/// SHA1 en mayúsculas (igual que `Convert.ToHexString` en C#).
pub fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hex_upper(hasher.finalize().as_slice())
}

pub fn sha1_file(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_upper(hasher.finalize().as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::{start_server, temp_dir};

    fn quick() -> DownloadOptions {
        DownloadOptions { retry_delay_ms: 1, ..DownloadOptions::default() }
    }

    fn part_files(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().ends_with(".part")).count()
    }

    #[test]
    fn sha1_de_valores_conocidos() {
        assert_eq!(sha1_hex(b"abc"), "A9993E364706816ABA3E25717850C26C9CD0D89D");
        assert_eq!(sha1_hex(b""), "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709");
        let dir = temp_dir("sha1-archivo");
        let file = dir.join("a.txt");
        fs::write(&file, b"abc").unwrap();
        assert_eq!(sha1_file(&file).unwrap(), "A9993E364706816ABA3E25717850C26C9CD0D89D");
    }

    #[test]
    fn baja_verifica_y_deja_el_archivo() {
        let body = b"contenido de prueba de velin".to_vec();
        let base = start_server(vec![(200, body.clone())]);
        let dir = temp_dir("descarga-ok");
        let dest = dir.join("sub").join("archivo.bin");
        let options = DownloadOptions { expected_sha1: Some(sha1_hex(&body).to_lowercase()), expected_size: body.len() as u64, ..quick() };

        let mut last = (0u64, None);
        download(&HttpClient::new(), &format!("{base}/f"), &dest, &options, &mut |done, total| last = (done, total)).unwrap();

        assert_eq!(fs::read(&dest).unwrap(), body);
        assert_eq!(last, (body.len() as u64, Some(body.len() as u64)));
        assert_eq!(part_files(dest.parent().unwrap()), 0);
        assert!(is_valid_existing(&dest, body.len() as u64));
        assert!(!is_valid_existing(&dest, 1));
        assert!(!is_valid_existing(&dir.join("no-existe"), 0));
    }

    #[test]
    fn reintenta_si_el_servidor_falla() {
        let body = b"datos".to_vec();
        let base = start_server(vec![(500, Vec::new()), (500, Vec::new()), (200, body.clone())]);
        let dir = temp_dir("descarga-reintento");
        let dest = dir.join("a.bin");
        download(&HttpClient::new(), &format!("{base}/f"), &dest, &quick(), &mut |_, _| {}).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body);
    }

    #[test]
    fn se_rinde_despues_de_los_intentos() {
        let base = start_server(vec![(500, Vec::new())]);
        let dir = temp_dir("descarga-falla");
        let dest = dir.join("a.bin");
        let error = download(&HttpClient::new(), &format!("{base}/f"), &dest, &quick(), &mut |_, _| {}).unwrap_err();
        assert!(error.to_string().starts_with("No se pudo descargar "), "{error}");
        assert!(!dest.exists());
        assert_eq!(part_files(&dir), 0);
    }

    #[test]
    fn una_descarga_cancelada_no_se_reintenta_ni_deja_archivos() {
        let base = start_server(vec![(200, b"datos".to_vec())]);
        let dir = temp_dir("descarga-cancelada");
        let dest = dir.join("a.bin");
        let token = CancelToken::new();
        token.cancel();
        let options = DownloadOptions { cancel: Some(token), attempts: 5, retry_delay_ms: 1000, ..DownloadOptions::default() };
        let started = std::time::Instant::now();
        let error = download(&HttpClient::new(), &format!("{base}/f"), &dest, &options, &mut |_, _| {}).unwrap_err();
        assert_eq!(error.message, CANCELLED);
        assert!(started.elapsed() < Duration::from_millis(900), "esperó entre intentos aunque estaba cancelada");
        assert!(!dest.exists());
        assert_eq!(part_files(&dir), 0);
    }

    #[test]
    fn rechaza_un_hash_o_un_tamano_incorrecto() {
        let body = b"algo".to_vec();
        let base = start_server(vec![(200, body.clone())]);
        let dir = temp_dir("descarga-invalida");

        let dest = dir.join("hash.bin");
        let options = DownloadOptions { expected_sha1: Some("0000000000000000000000000000000000000000".into()), attempts: 2, ..quick() };
        let error = download(&HttpClient::new(), &format!("{base}/f"), &dest, &options, &mut |_, _| {}).unwrap_err();
        assert!(error.message.contains("SHA1"), "{error}");
        assert!(!dest.exists());

        let dest = dir.join("tamano.bin");
        let options = DownloadOptions { expected_size: 999, attempts: 1, ..quick() };
        let error = download(&HttpClient::new(), &format!("{base}/f"), &dest, &options, &mut |_, _| {}).unwrap_err();
        assert!(error.message.contains("tamaño incorrecto"), "{error}");
        assert!(!dest.exists());
        assert_eq!(part_files(&dir), 0);
    }
}
