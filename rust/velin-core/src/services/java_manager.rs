use std::fs;
use std::path::{Path, PathBuf};

use super::cancel::CancelToken;
use super::file_downloader::{self, DownloadOptions};
use super::http::HttpClient;
use super::minecraft_downloader::Reporter;
use super::paths::Paths;
use super::platform::{Os, Platform};
use super::zip_util;

pub const ADOPTIUM_BASE: &str = "https://api.adoptium.net";

/// La descarga de la última versión estable de un JRE de Temurin para ese sistema.
pub fn adoptium_url(base: &str, major: i32, platform: &Platform) -> String {
    format!(
        "{}/v3/binary/latest/{}/ga/{}/{}/jre/hotspot/normal/eclipse",
        base.trim_end_matches('/'),
        major,
        platform.adoptium_os(),
        platform.adoptium_arch()
    )
}

/// Busca el ejecutable de Java del juego dentro de una carpeta (el JRE trae una subcarpeta con el nombre de la versión).
pub fn find_java(dir: &Path, platform: &Platform) -> Option<PathBuf> {
    let name = platform.game_java_name();
    let entries = fs::read_dir(dir).ok()?;
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    // Primero los archivos de esta carpeta; después se baja a las subcarpetas.
    for p in &paths {
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some(name) {
            // En Linux hay que asegurarse de que sea el de "bin" (no un archivo cualquiera llamado java).
            if platform.os == Os::Windows || p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()) == Some("bin") {
                return Some(p.clone());
            }
        }
    }
    for p in &paths {
        if p.is_dir() {
            if let Some(found) = find_java(p, platform) {
                return Some(found);
            }
        }
    }
    None
}

/// Descarga y guarda los Java que necesita Velin (uno por versión mayor: 8, 17, 21...) dentro de `data\java`.
#[derive(Clone)]
pub struct JavaManager {
    client: HttpClient,
    paths: Paths,
    platform: Platform,
    adoptium_base: String,
}

impl JavaManager {
    pub fn new(client: HttpClient, paths: Paths) -> JavaManager {
        JavaManager { client, paths, platform: Platform::current(), adoptium_base: ADOPTIUM_BASE.to_string() }
    }

    pub fn with_platform(mut self, platform: Platform) -> JavaManager {
        self.platform = platform;
        self
    }

    pub fn with_adoptium_base(mut self, base: &str) -> JavaManager {
        self.adoptium_base = base.to_string();
        self
    }

    pub fn platform(&self) -> Platform {
        self.platform
    }

    fn dir_for(&self, major: i32) -> PathBuf {
        self.paths.java_dir().join(major.to_string())
    }

    /// El Java ya descargado para esa versión mayor, si hay.
    pub fn java_exe_for(&self, major: i32) -> Option<PathBuf> {
        find_java(&self.dir_for(major), &self.platform)
    }

    /// El Java de esa versión mayor: el que ya está o, si no, lo descarga (un JRE de Temurin) y lo extrae.
    pub fn ensure_java(&self, major: i32, reporter: &Reporter, cancel: &CancelToken) -> Result<PathBuf, String> {
        if let Some(existing) = self.java_exe_for(major) {
            return Ok(existing);
        }
        if self.platform.os != Os::Windows {
            // Los JRE de Linux y macOS vienen en .tar.gz (hace falta un descompresor más). Todavía no está.
            return Err(format!(
                "Falta Java {major} y la descarga automática todavía solo está lista para Windows. Instalá Java {major} en el sistema y elegilo en Ajustes."
            ));
        }

        let target = self.dir_for(major);
        let zip_path = PathBuf::from(format!("{}.download.zip", target.display()));
        let tmp_dir = PathBuf::from(format!("{}.extracting", target.display()));
        let cleanup = || {
            let _ = fs::remove_file(&zip_path);
            let _ = fs::remove_dir_all(&tmp_dir);
        };
        cleanup();

        reporter.msg(&format!("Descargando Java {major}..."));
        let url = adoptium_url(&self.adoptium_base, major, &self.platform);
        let options = DownloadOptions { cancel: Some(cancel.clone()), ..DownloadOptions::default() };
        let result = file_downloader::download(&self.client, &url, &zip_path, &options, &mut |done, total| {
            if let Some(total) = total {
                if total > 0 {
                    reporter.pct(0.9 * done as f64 / total as f64);
                }
            }
        });
        if let Err(e) = result {
            cleanup();
            return Err(e.to_string());
        }

        reporter.msg(&format!("Extrayendo Java {major}..."));
        if let Err(e) = zip_util::extract_zip(&zip_path, &tmp_dir) {
            cleanup();
            return Err(format!("No se pudo extraer Java {major}: {e}"));
        }
        // Se reemplaza la carpeta de golpe: nunca queda un Java a medio extraer haciéndose pasar por bueno.
        let _ = fs::remove_dir_all(&target);
        if let Err(e) = fs::rename(&tmp_dir, &target) {
            cleanup();
            return Err(format!("No se pudo guardar Java {major}: {e}"));
        }
        cleanup();
        reporter.pct(1.0);

        self.java_exe_for(major).ok_or_else(|| format!("Se descargó Java {major} pero no se encontró {} adentro.", self.platform.game_java_name()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::platform::Arch;
    use crate::services::test_util::{start_router, temp_dir};
    use crate::services::zip_util::test_support::make_zip;

    const WINDOWS: Platform = Platform { os: Os::Windows, arch: Arch::X64 };
    const LINUX: Platform = Platform { os: Os::Linux, arch: Arch::X64 };

    #[test]
    fn la_url_de_adoptium() {
        assert_eq!(
            adoptium_url("https://api.adoptium.net/", 21, &WINDOWS),
            "https://api.adoptium.net/v3/binary/latest/21/ga/windows/x64/jre/hotspot/normal/eclipse"
        );
        assert!(adoptium_url(ADOPTIUM_BASE, 17, &LINUX).contains("/17/ga/linux/x64/"));
    }

    #[test]
    fn encuentra_java_en_subcarpetas() {
        let dir = temp_dir("java-buscar");
        assert_eq!(find_java(&dir, &WINDOWS), None);
        let bin = dir.join("jdk-21.0.5+11-jre").join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("javaw.exe"), b"x").unwrap();
        fs::write(bin.join("java.exe"), b"x").unwrap();
        assert_eq!(find_java(&dir, &WINDOWS), Some(bin.join("javaw.exe")));
        // En Linux tiene que estar dentro de "bin".
        let dir = temp_dir("java-buscar-linux");
        fs::create_dir_all(dir.join("jre").join("lib")).unwrap();
        fs::write(dir.join("jre").join("lib").join("java"), b"x").unwrap();
        assert_eq!(find_java(&dir, &LINUX), None);
        fs::create_dir_all(dir.join("jre").join("bin")).unwrap();
        fs::write(dir.join("jre").join("bin").join("java"), b"x").unwrap();
        assert_eq!(find_java(&dir, &LINUX), Some(dir.join("jre").join("bin").join("java")));
    }

    #[test]
    fn descarga_extrae_y_la_segunda_vez_no_vuelve_a_bajar() {
        let zip = make_zip(&[("jdk-21.0.5+11-jre/bin/javaw.exe", b"exe"), ("jdk-21.0.5+11-jre/release", b"JAVA_VERSION=21")]);
        let base = start_router(|_| vec![("/v3/binary/latest/21/ga/windows/x64/jre/hotspot/normal/eclipse".to_string(), 200, zip.clone())]);
        let paths = Paths::new(temp_dir("java-descarga"));
        let manager = JavaManager::new(HttpClient::new(), paths.clone()).with_platform(WINDOWS).with_adoptium_base(&base);
        assert_eq!(manager.java_exe_for(21), None);

        let exe = manager.ensure_java(21, &Reporter::silent(), &CancelToken::new()).unwrap();
        assert!(exe.ends_with("javaw.exe") && exe.exists());
        assert!(exe.starts_with(paths.java_dir().join("21")));
        // No quedan restos de la descarga.
        assert!(!paths.java_dir().join("21.download.zip").exists());
        assert!(!paths.java_dir().join("21.extracting").exists());

        // Con el servidor inalcanzable, igual lo encuentra.
        let sin_red = JavaManager::new(HttpClient::new(), paths).with_platform(WINDOWS).with_adoptium_base("http://127.0.0.1:1");
        assert_eq!(sin_red.ensure_java(21, &Reporter::silent(), &CancelToken::new()).unwrap(), exe);
    }

    #[test]
    fn si_la_descarga_falla_no_queda_nada_a_medias() {
        let base = start_router(|_| Vec::new()); // todo da 404
        let paths = Paths::new(temp_dir("java-falla"));
        let manager = JavaManager::new(HttpClient::new(), paths.clone()).with_platform(WINDOWS).with_adoptium_base(&base);
        let error = manager.ensure_java(17, &Reporter::silent(), &CancelToken::new()).unwrap_err();
        assert!(error.contains("No se pudo descargar"), "{error}");
        assert!(!paths.java_dir().join("17").exists());
        assert!(!paths.java_dir().join("17.download.zip").exists());
    }

    #[test]
    fn en_linux_todavia_no_descarga_y_lo_dice() {
        let paths = Paths::new(temp_dir("java-linux"));
        let manager = JavaManager::new(HttpClient::new(), paths).with_platform(LINUX);
        let error = manager.ensure_java(21, &Reporter::silent(), &CancelToken::new()).unwrap_err();
        assert!(error.contains("Windows") && error.contains("21"), "{error}");
    }
}
