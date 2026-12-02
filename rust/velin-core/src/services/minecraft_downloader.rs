use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use super::atomic_file;
use super::cancel::CancelToken;
use super::file_downloader::{self, DownloadOptions};
use super::http::{escape_data_string, parse_json, HttpClient};
use super::java_manager::JavaManager;
use super::loader_versions::{self, FABRIC_META, QUILT_META};
use super::parallel::run_parallel;
use super::paths::Paths;
use super::platform::{maven_name_to_path, rule_allows, Platform};
use super::zip_util;
use crate::models::version_manifest::{
    AssetIndexJson, MojangArguments, MojangAssetIndexRef, MojangDownloadItem, MojangLibrary, MojangVersionJson, VersionManifestRoot,
};

pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const ASSETS_BASE_URL: &str = "https://resources.download.minecraft.net";

pub type DlResult<T> = Result<T, String>;

fn silent_message(_: &str) {}
fn silent_percent(_: f64) {}

/// Por dónde se cuenta cómo va una tarea larga: un mensaje ("Descargando librerías..."), el avance (0.0 a 1.0) y los avisos
/// de cosas que fallaron sin frenar todo. Los tres se pueden llamar desde varios hilos a la vez.
#[derive(Clone, Copy)]
pub struct Reporter<'a> {
    pub message: &'a (dyn Fn(&str) + Sync),
    pub percent: &'a (dyn Fn(f64) + Sync),
    pub warning: &'a (dyn Fn(&str) + Sync),
}

impl Reporter<'static> {
    /// Un informe que no muestra nada.
    pub fn silent() -> Reporter<'static> {
        Reporter { message: &silent_message, percent: &silent_percent, warning: &silent_message }
    }
}

impl<'a> Reporter<'a> {
    pub fn msg(&self, text: &str) {
        (self.message)(text);
    }

    pub fn pct(&self, value: f64) {
        (self.percent)(value.clamp(0.0, 1.0));
    }

    pub fn warn(&self, text: &str) {
        (self.warning)(text);
    }
}

/// Todo lo que hace falta para lanzar una versión, ya combinado (vainilla + Fabric / Quilt / Forge / NeoForge si hay).
#[derive(Debug, Clone)]
pub struct ResolvedProfile {
    pub main_class: String,
    pub libraries: Vec<MojangLibrary>,
    pub arguments: Option<MojangArguments>,
    pub minecraft_arguments: Option<String>,
    pub asset_index: Option<MojangAssetIndexRef>,
    pub assets: String,
    pub client_download: Option<MojangDownloadItem>,
    pub java_major: i32,
}

impl Default for ResolvedProfile {
    fn default() -> Self {
        ResolvedProfile {
            main_class: String::new(),
            libraries: Vec::new(),
            arguments: None,
            minecraft_arguments: None,
            asset_index: None,
            assets: "legacy".to_string(),
            client_download: None,
            java_major: 8,
        }
    }
}

fn check_cancel(cancel: &CancelToken) -> DlResult<()> {
    if cancel.is_cancelled() {
        Err(file_downloader::CANCELLED.to_string())
    } else {
        Ok(())
    }
}

/// Un JSON con "inheritsFrom" (Forge, NeoForge, Fabric) SUMA sus argumentos a los de vainilla: primero van los del padre y después los
/// del hijo. Si el hijo pisara al padre se perderían --username, --gameDir, etc.
pub fn merge_arguments(parent: Option<MojangArguments>, child: Option<MojangArguments>) -> Option<MojangArguments> {
    match (parent, child) {
        (None, None) => None,
        (Some(p), None) => Some(p),
        (None, Some(c)) => Some(c),
        (Some(p), Some(c)) => Some(MojangArguments {
            game: p.game.into_iter().chain(c.game).collect(),
            jvm: p.jvm.into_iter().chain(c.jvm).collect(),
        }),
    }
}

/// Fabric y Quilt: sus librerías van primero y después las de vainilla; todo lo demás (argumentos, assets...) es de vainilla.
pub fn combine_fabric_like(profile: MojangVersionJson, vanilla: ResolvedProfile) -> ResolvedProfile {
    let mut libraries = profile.libraries;
    libraries.extend(vanilla.libraries);
    ResolvedProfile {
        main_class: profile.main_class,
        libraries,
        arguments: vanilla.arguments,
        minecraft_arguments: vanilla.minecraft_arguments,
        asset_index: vanilla.asset_index,
        assets: vanilla.assets,
        client_download: vanilla.client_download,
        java_major: vanilla.java_major,
    }
}

/// Forge y NeoForge: igual, pero los argumentos se suman y la clase principal es la del loader (si trae).
pub fn combine_forge_like(forge: MojangVersionJson, base: ResolvedProfile) -> ResolvedProfile {
    let mut libraries = forge.libraries;
    libraries.extend(base.libraries);
    ResolvedProfile {
        main_class: if forge.main_class.is_empty() { base.main_class } else { forge.main_class },
        libraries,
        arguments: merge_arguments(base.arguments, forge.arguments),
        minecraft_arguments: forge.minecraft_arguments.or(base.minecraft_arguments),
        asset_index: base.asset_index,
        assets: base.assets,
        client_download: base.client_download,
        java_major: base.java_major,
    }
}

/// (dirección, nombre del archivo, versión normalizada) del instalador de Forge o NeoForge.
pub fn forge_installer(mc_version: &str, loader_version: &str, neoforge: bool) -> (String, String, String) {
    if neoforge {
        let version = loader_versions::normalize_neoforge_version(mc_version, loader_version);
        if loader_versions::is_legacy_neoforge(mc_version, &version) {
            // NeoForge 1.20.1: esquema viejo (artefacto "forge" dentro de net/neoforged).
            let url = format!("https://maven.neoforged.net/releases/net/neoforged/forge/{version}/forge-{version}-installer.jar");
            (url, format!("neoforge-forge-{version}-installer.jar"), version)
        } else {
            let url = format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{version}/neoforge-{version}-installer.jar");
            (url, format!("neoforge-{version}-installer.jar"), version)
        }
    } else {
        let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc_version}-{loader_version}/forge-{mc_version}-{loader_version}-installer.jar");
        (url, format!("forge-{mc_version}-{loader_version}-installer.jar"), loader_version.to_string())
    }
}

/// El archivo que indica que esa versión del loader ya se instaló bien en la instancia (así no se corre el instalador de nuevo).
pub fn forge_marker(instance_dir: &Path, mc_version: &str, loader_version: &str, neoforge: bool) -> PathBuf {
    let kind = if neoforge { "neoforge-" } else { "forge-" };
    instance_dir.join(format!(".velin-loader-{kind}{mc_version}-{loader_version}"))
}

/// Busca el perfil (JSON) que dejó el instalador. Si hay varios (cambió la versión del loader), gana el que lleva la versión pedida
/// en el nombre de su carpeta.
pub fn find_installed_profile(instance_dir: &Path, mc_version: &str, loader_version: &str) -> Option<PathBuf> {
    let versions = instance_dir.join("versions");
    let mut dirs: Vec<PathBuf> = fs::read_dir(&versions).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    let vanilla_json = format!("{mc_version}.json").to_lowercase();
    // "1.20.1-47.1.106" -> la carpeta que deja el instalador se llama "1.20.1-forge-47.1.106".
    let key = loader_version.strip_prefix(&format!("{mc_version}-")).unwrap_or(loader_version).to_lowercase();

    let mut candidates: Vec<(bool, PathBuf)> = Vec::new();
    for dir in dirs {
        let name = dir.file_name()?.to_string_lossy().to_string();
        let json = dir.join(format!("{name}.json"));
        if !json.is_file() || format!("{name}.json").to_lowercase() == vanilla_json {
            continue;
        }
        candidates.push((name.to_lowercase().contains(&key), json));
    }
    candidates.sort_by_key(|(matches, _)| !*matches);
    candidates.into_iter().next().map(|(_, path)| path)
}

fn truncate(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        return "(vacío)".to_string();
    }
    if t.chars().count() > 600 {
        format!("{}...", t.chars().take(600).collect::<String>())
    } else {
        t.to_string()
    }
}

fn format_failures(what: &str, names: &[String]) -> String {
    let mut list: Vec<String> = names.to_vec();
    list.sort();
    list.dedup();
    let shown = list.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    let more = if list.len() > 5 { format!(" y {} más", list.len() - 5) } else { String::new() };
    format!(
        "No se pudieron descargar {} {} tras varios intentos: {}{}.\nEl juego podría no iniciar o fallar durante la partida.",
        list.len(),
        what,
        shown,
        more
    )
}

// Corre el instalador de Forge / NeoForge. Se puede cancelar: mientras corre, se mira cada 200 ms si hay que matarlo.
fn run_installer(java: &Path, installer: &Path, instance_dir: &Path, cwd: &Path, cancel: &CancelToken) -> DlResult<(i32, String, String)> {
    let mut command = Command::new(java);
    command.arg("-jar").arg(installer).arg("--installClient").arg(instance_dir).current_dir(cwd).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // sin ventana de consola
    }
    let mut child = command.spawn().map_err(|e| format!("No se pudo ejecutar Java ({}): {e}", java.display()))?;

    // Se lee la salida en otros hilos para que el instalador no se trabe si llena el buffer.
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(s) = stdout.as_mut() {
            let _ = s.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).to_string()
    });
    let err_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(s) = stderr.as_mut() {
            let _ = s.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).to_string()
    });

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if cancel.is_cancelled() {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(file_downloader::CANCELLED.to_string());
                }
                thread::sleep(Duration::from_millis(200));
            }
            Err(e) => return Err(format!("Error esperando al instalador: {e}")),
        }
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    Ok((status.code().unwrap_or(-1), out, err))
}

/// Baja Minecraft: la lista de versiones, el cliente, las librerías, los nativos y los assets. Todo se verifica (tamaño y SHA1) y se
/// reintenta; lo que no se pueda bajar se avisa al final en vez de ignorarse en silencio.
#[derive(Clone)]
pub struct MinecraftDownloader {
    client: HttpClient,
    paths: Paths,
    platform: Platform,
    manifest_url: String,
    assets_base_url: String,
    lib_workers: usize,
    asset_workers: usize,
}

impl MinecraftDownloader {
    pub fn new(client: HttpClient, paths: Paths) -> MinecraftDownloader {
        MinecraftDownloader {
            client,
            paths,
            platform: Platform::current(),
            manifest_url: MANIFEST_URL.to_string(),
            assets_base_url: ASSETS_BASE_URL.to_string(),
            lib_workers: 8,
            // Son miles de archivos chicos: lo que más pesa es la espera de cada uno, así que se bajan muchos a la vez.
            asset_workers: 16,
        }
    }

    /// Para probar con un servidor local.
    pub fn with_urls(mut self, manifest_url: &str, assets_base_url: &str) -> MinecraftDownloader {
        self.manifest_url = manifest_url.to_string();
        self.assets_base_url = assets_base_url.trim_end_matches('/').to_string();
        self
    }

    pub fn with_platform(mut self, platform: Platform) -> MinecraftDownloader {
        self.platform = platform;
        self
    }

    pub fn get_manifest(&self) -> DlResult<VersionManifestRoot> {
        let text = self
            .client
            .get_string(&self.manifest_url, &[])
            .map_err(|e| format!("No se pudo leer la lista de versiones de Mojang: {e}"))?;
        parse_json(&text).map_err(|e| e.to_string())
    }

    /// El JSON de una versión (se guarda en la caché: la segunda vez no necesita internet).
    pub fn get_version_json(&self, mc_version: &str) -> DlResult<MojangVersionJson> {
        let cache = self.paths.cache_dir().join(format!("{mc_version}.json"));
        if let Ok(text) = fs::read_to_string(&cache) {
            if let Ok(parsed) = serde_json::from_str::<MojangVersionJson>(text.trim_start_matches('\u{feff}')) {
                return Ok(parsed);
            }
        }
        let manifest = self.get_manifest()?;
        let entry = manifest
            .versions
            .iter()
            .find(|v| v.id == mc_version)
            .ok_or_else(|| format!("La versión {mc_version} no está en el manifest de Mojang."))?;
        let text = self.client.get_string(&entry.url, &[]).map_err(|e| format!("No se pudo leer la versión {mc_version}: {e}"))?;
        let parsed: MojangVersionJson = parse_json(&text).map_err(|e| e.to_string())?;
        let _ = atomic_file::write_all_text(&cache, &text);
        Ok(parsed)
    }

    pub fn resolve_vanilla(&self, mc_version: &str) -> DlResult<ResolvedProfile> {
        let v = self.get_version_json(mc_version)?;
        Ok(ResolvedProfile {
            main_class: v.main_class,
            libraries: v.libraries,
            arguments: v.arguments,
            minecraft_arguments: v.minecraft_arguments,
            asset_index: v.asset_index,
            assets: v.assets.unwrap_or_else(|| "legacy".to_string()),
            client_download: v.downloads.and_then(|d| d.client),
            java_major: v.java_version.map(|j| j.major_version).unwrap_or(8),
        })
    }

    pub fn resolve_fabric_like(&self, mc_version: &str, loader_version: &str, quilt: bool) -> DlResult<ResolvedProfile> {
        let meta = if quilt { QUILT_META } else { FABRIC_META };
        let url = format!("{}/versions/loader/{}/{}/profile/json", meta, escape_data_string(mc_version), escape_data_string(loader_version));
        let text = self.client.get_string(&url, &[]).map_err(|e| format!("No se pudo leer el perfil de {}: {e}", if quilt { "Quilt" } else { "Fabric" }))?;
        let profile: MojangVersionJson = parse_json(&text).map_err(|e| e.to_string())?;
        let vanilla = self.resolve_vanilla(mc_version)?;
        Ok(combine_fabric_like(profile, vanilla))
    }

    /// Instala Forge o NeoForge en la instancia corriendo su instalador oficial con Java 21. Devuelve el JSON del perfil que deja.
    pub fn install_forge_like(
        &self,
        mc_version: &str,
        loader_version: &str,
        instance_dir: &Path,
        neoforge: bool,
        java: &JavaManager,
        reporter: &Reporter,
        cancel: &CancelToken,
    ) -> DlResult<PathBuf> {
        let (url, installer_name, version) = forge_installer(mc_version, loader_version, neoforge);
        let nice_name = if neoforge { "NeoForge" } else { "Forge" };

        // Si esta versión del loader ya se instaló bien en la instancia, no hace falta correr el instalador de nuevo.
        let marker = forge_marker(instance_dir, mc_version, &version, neoforge);
        if marker.exists() {
            if let Some(existing) = find_installed_profile(instance_dir, mc_version, &version) {
                return Ok(existing);
            }
        }

        let installer_path = self.paths.cache_dir().join(&installer_name);
        if !installer_path.exists() {
            reporter.msg(&format!("Descargando instalador de {nice_name}..."));
            let options = DownloadOptions { cancel: Some(cancel.clone()), ..DownloadOptions::default() };
            file_downloader::download(&self.client, &url, &installer_path, &options, &mut |_, _| {}).map_err(|e| e.to_string())?;
        }
        check_cancel(cancel)?;

        let java_exe = java.ensure_java(21, reporter, cancel)?;
        // El instalador se corre con la consola de Java (java.exe), no con la que usa el juego (javaw.exe).
        let console_java = if java_exe.file_name().and_then(|n| n.to_str()) == Some(java.platform().game_java_name()) {
            java_exe.with_file_name(java.platform().console_java_name())
        } else {
            java_exe
        };

        fs::create_dir_all(instance_dir).map_err(|e| e.to_string())?;
        // Algunos instaladores de Forge solo se comportan bien si el destino "parece" una carpeta de Minecraft válida.
        let profiles_file = instance_dir.join("launcher_profiles.json");
        if !profiles_file.exists() {
            let _ = fs::write(&profiles_file, "{\"profiles\":{}}");
        }

        reporter.msg("Ejecutando instalador (puede tardar varios minutos)...");
        let (code, stdout, stderr) = run_installer(&console_java, &installer_path, instance_dir, &self.paths.cache_dir(), cancel)?;

        let versions_folder = instance_dir.join("versions");
        if !versions_folder.is_dir() {
            return Err(format!(
                "El instalador no generó la carpeta 'versions'. Código de salida: {code}.\nSalida del instalador: {}\nErrores: {}",
                truncate(&stdout),
                truncate(&stderr)
            ));
        }
        let candidate = find_installed_profile(instance_dir, mc_version, &version);
        match candidate {
            Some(path) => {
                let _ = fs::write(&marker, "ok");
                Ok(path)
            }
            None => {
                let found: Vec<String> = fs::read_dir(&versions_folder)
                    .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect())
                    .unwrap_or_default();
                Err(format!(
                    "No se encontró el perfil generado por el instalador de {nice_name}.\nCarpetas encontradas en 'versions': [{}]\nCódigo de salida del instalador: {code}\nSalida: {}\nErrores: {}",
                    found.join(", "),
                    truncate(&stdout),
                    truncate(&stderr)
                ))
            }
        }
    }

    pub fn resolve_forge_like(
        &self,
        mc_version: &str,
        loader_version: &str,
        instance_dir: &Path,
        neoforge: bool,
        java: &JavaManager,
        reporter: &Reporter,
        cancel: &CancelToken,
    ) -> DlResult<ResolvedProfile> {
        let json_path = self.install_forge_like(mc_version, loader_version, instance_dir, neoforge, java, reporter, cancel)?;
        let text = fs::read_to_string(&json_path).map_err(|e| format!("No se pudo leer {}: {e}", json_path.display()))?;
        let forge: MojangVersionJson = parse_json(&text).map_err(|e| e.to_string())?;
        let base_version = forge.inherits_from.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| mc_version.to_string());
        let base = self.resolve_vanilla(&base_version)?;
        Ok(combine_forge_like(forge, base))
    }

    // Una librería: la baja si hace falta y, si tiene nativos para este sistema, los baja y los extrae.
    fn process_library(
        &self,
        lib: &MojangLibrary,
        extra_lib_dir: Option<&Path>,
        natives_dir: &Path,
        cancel: &CancelToken,
        claimed: &Mutex<HashSet<String>>,
        failures: &Mutex<Vec<String>>,
    ) {
        if !rule_allows(lib.rules.as_deref(), &self.platform) || cancel.is_cancelled() {
            return;
        }
        let artifact = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()).filter(|a| !a.path.is_empty());
        let rel_path: String = match artifact {
            Some(a) => a.path.clone(),
            None if !lib.name.is_empty() => maven_name_to_path(&lib.name),
            None => String::new(),
        };

        // Si el instalador de Forge / NeoForge ya la dejó en su propia carpeta de libraries, no hace falta bajarla de nuevo.
        let already_in_extra = match extra_lib_dir {
            Some(dir) if !rel_path.is_empty() => dir.join(&rel_path).exists(),
            _ => false,
        };

        if !already_in_extra {
            let mut target: Option<(String, PathBuf, Option<String>, u64)> = None;
            if let Some(a) = artifact {
                target = Some((a.url.clone(), self.paths.libraries_dir().join(&a.path), Some(a.sha1.clone()), a.size.max(0) as u64));
            } else if let Some(base) = lib.url.as_deref().filter(|u| !u.is_empty()) {
                if !rel_path.is_empty() {
                    target = Some((format!("{}/{}", base.trim_end_matches('/'), rel_path), self.paths.libraries_dir().join(&rel_path), None, 0));
                }
            }
            // Sin dirección (por ejemplo las que genera el instalador de Forge) no hay nada que bajar.
            if let Some((url, dest, sha1, size)) = target {
                let key = dest.to_string_lossy().to_lowercase();
                let first_time = !url.is_empty() && claimed.lock().unwrap().insert(key);
                if first_time && !file_downloader::is_valid_existing(&dest, size) {
                    let options = DownloadOptions {
                        expected_sha1: sha1.filter(|s| !s.is_empty()),
                        expected_size: size,
                        cancel: Some(cancel.clone()),
                        ..DownloadOptions::default()
                    };
                    if file_downloader::download(&self.client, &url, &dest, &options, &mut |_, _| {}).is_err() && !cancel.is_cancelled() {
                        failures.lock().unwrap().push(lib.name.clone());
                    }
                }
            }
        }

        // Nativos de este sistema (por ejemplo "natives-windows"): se bajan a la caché y se extraen en la carpeta de nativos.
        if let (Some(natives), Some(downloads)) = (&lib.natives, &lib.downloads) {
            if let (Some(classifier), Some(classifiers)) = (natives.get(self.platform.mojang_os_name()), &downloads.classifiers) {
                let key = classifier.replace("${arch}", "64");
                if let Some(native) = classifiers.get(&key) {
                    if !native.url.is_empty() {
                        let file_name = Path::new(&native.path).file_name().map(|n| n.to_os_string()).unwrap_or_else(|| "native.jar".into());
                        let tmp = self.paths.cache_dir().join(file_name);
                        let mut ready = true;
                        if !file_downloader::is_valid_existing(&tmp, native.size.max(0) as u64) {
                            let options = DownloadOptions {
                                expected_sha1: Some(native.sha1.clone()).filter(|s| !s.is_empty()),
                                expected_size: native.size.max(0) as u64,
                                cancel: Some(cancel.clone()),
                                ..DownloadOptions::default()
                            };
                            if file_downloader::download(&self.client, &native.url, &tmp, &options, &mut |_, _| {}).is_err() {
                                if !cancel.is_cancelled() {
                                    failures.lock().unwrap().push(format!("{} (nativos)", lib.name));
                                }
                                ready = false;
                            }
                        }
                        // Varios zips de nativos comparten archivos tipo META-INF: si chocan al extraer, no es grave.
                        if ready {
                            let _ = zip_util::extract_zip(&tmp, natives_dir);
                        }
                    }
                }
            }
        }
    }

    /// Baja el cliente de Mojang y las librerías (con sus nativos). El cliente, que es lo más grande, se baja al mismo tiempo que las
    /// librerías en vez de esperar a que terminen.
    pub fn download_client_and_libraries(
        &self,
        profile: &ResolvedProfile,
        versions_dir: &Path,
        mc_version: &str,
        natives_dir: &Path,
        extra_lib_dir: Option<&Path>,
        reporter: &Reporter,
        cancel: &CancelToken,
    ) -> DlResult<()> {
        check_cancel(cancel)?;
        fs::create_dir_all(versions_dir).map_err(|e| e.to_string())?;
        fs::create_dir_all(natives_dir).map_err(|e| e.to_string())?;

        let client_jar = versions_dir.join(format!("{mc_version}.jar"));
        // Si el jar ya existe pero quedó incompleto (tamaño distinto al que informa Mojang), se baja de nuevo.
        if let Some(info) = &profile.client_download {
            if info.size > 0 {
                if let Ok(meta) = fs::metadata(&client_jar) {
                    if meta.len() != info.size as u64 {
                        let _ = fs::remove_file(&client_jar);
                    }
                }
            }
        }
        let client_to_download = if client_jar.exists() { None } else { profile.client_download.clone() };
        reporter.msg(if client_to_download.is_some() { "Descargando cliente y librerías..." } else { "Descargando librerías..." });
        reporter.pct(0.1);

        let total = profile.libraries.len();
        let done = AtomicUsize::new(0);
        let failures: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let claimed: Mutex<HashSet<String>> = Mutex::new(HashSet::new());

        let client_outcome: Option<DlResult<()>> = thread::scope(|scope| {
            let client_handle = client_to_download.as_ref().map(|info| {
                let client_jar = &client_jar;
                scope.spawn(move || {
                    let options = DownloadOptions {
                        expected_sha1: Some(info.sha1.clone()).filter(|s| !s.is_empty()),
                        expected_size: info.size.max(0) as u64,
                        cancel: Some(cancel.clone()),
                        ..DownloadOptions::default()
                    };
                    file_downloader::download(&self.client, &info.url, client_jar, &options, &mut |_, _| {}).map_err(|e| e.to_string())
                })
            });

            run_parallel(profile.libraries.iter().collect::<Vec<&MojangLibrary>>(), self.lib_workers, |lib| {
                self.process_library(lib, extra_lib_dir, natives_dir, cancel, &claimed, &failures);
                let finished = done.fetch_add(1, Ordering::SeqCst) + 1;
                if total > 0 {
                    reporter.pct(0.1 + 0.9 * finished as f64 / total as f64);
                }
            });

            client_handle.map(|h| h.join().unwrap_or_else(|_| Err("el hilo del cliente se cortó".to_string())))
        });

        if let Some(Err(e)) = client_outcome {
            return Err(e);
        }
        check_cancel(cancel)?;
        reporter.pct(1.0);
        let names = failures.into_inner().unwrap_or_default();
        if !names.is_empty() {
            reporter.warn(&format_failures("librería(s)", &names));
        }
        Ok(())
    }

    /// Baja los assets (sonidos, texturas de idioma...) que pide el índice. Solo los que faltan o quedaron cortados.
    pub fn download_assets(&self, profile: &ResolvedProfile, reporter: &Reporter, cancel: &CancelToken) -> DlResult<()> {
        check_cancel(cancel)?;
        let index_ref = match &profile.asset_index {
            Some(r) => r,
            None => {
                reporter.pct(1.0);
                return Ok(());
            }
        };

        let index_dir = self.paths.assets_dir().join("indexes");
        fs::create_dir_all(&index_dir).map_err(|e| e.to_string())?;
        let index_file = index_dir.join(format!("{}.json", index_ref.id));
        let json = match fs::read_to_string(&index_file) {
            Ok(text) => text,
            Err(_) => {
                let text = self.client.get_string(&index_ref.url, &[]).map_err(|e| format!("No se pudo leer el índice de assets: {e}"))?;
                let _ = atomic_file::write_all_text(&index_file, &text);
                text
            }
        };
        let index: AssetIndexJson = parse_json(&json).map_err(|e| e.to_string())?;
        let objects_dir = self.paths.assets_dir().join("objects");

        // Varios nombres de archivo pueden apuntar al mismo contenido: se agrupa por hash. Faltan los que no existen o los que
        // quedaron con un tamaño distinto al del índice (descarga cortada).
        let mut unique: HashMap<String, i64> = HashMap::new();
        for object in index.objects.values() {
            if object.hash.len() >= 2 {
                unique.entry(object.hash.clone()).or_insert(object.size);
            }
        }
        let mut pending: Vec<(String, u64)> = unique
            .into_iter()
            .filter(|(hash, size)| !file_downloader::is_valid_existing(&objects_dir.join(&hash[0..2]).join(hash), (*size).max(0) as u64))
            .map(|(hash, size)| (hash, size.max(0) as u64))
            .collect();
        pending.sort();

        let total = pending.len();
        if total == 0 {
            reporter.pct(1.0);
            return Ok(());
        }

        let done = AtomicUsize::new(0);
        let failed = AtomicUsize::new(0);
        run_parallel(pending, self.asset_workers, |(hash, size)| {
            if cancel.is_cancelled() {
                return;
            }
            let sub = &hash[0..2];
            let dest = objects_dir.join(sub).join(&hash);
            let url = format!("{}/{}/{}", self.assets_base_url, sub, hash);
            let options = DownloadOptions { expected_sha1: Some(hash.clone()), expected_size: size, cancel: Some(cancel.clone()), ..DownloadOptions::default() };
            if file_downloader::download(&self.client, &url, &dest, &options, &mut |_, _| {}).is_err() && !cancel.is_cancelled() {
                failed.fetch_add(1, Ordering::SeqCst);
            }
            let finished = done.fetch_add(1, Ordering::SeqCst) + 1;
            if finished % 20 == 0 {
                reporter.msg(&format!("Descargando assets ({finished}/{total})..."));
            }
            reporter.pct(finished as f64 / total as f64);
        });

        check_cancel(cancel)?;
        reporter.pct(1.0);
        let failed = failed.load(Ordering::SeqCst);
        if failed > 0 {
            reporter.warn(&format!(
                "No se pudieron descargar {failed} de {total} recursos del juego (sonidos/texturas) tras varios intentos.\nMinecraft puede arrancar igual, pero con algunos recursos faltantes."
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::version_manifest::{MojangArtifact, MojangLibraryDownloads, MojangOsRule, MojangRule};
    use crate::services::file_downloader::sha1_hex;
    use crate::services::platform::{Arch, Os};
    use crate::services::test_util::{start_router, temp_dir};
    use crate::services::zip_util::test_support::make_zip;

    const WINDOWS: Platform = Platform { os: Os::Windows, arch: Arch::X64 };

    fn lower_sha1(bytes: &[u8]) -> String {
        sha1_hex(bytes).to_lowercase()
    }

    fn downloader(paths: &Paths, base: &str) -> MinecraftDownloader {
        MinecraftDownloader::new(HttpClient::new(), paths.clone())
            .with_platform(WINDOWS)
            .with_urls(&format!("{base}/manifest.json"), base)
    }

    // Un reporte que guarda los avisos para poder revisarlos.
    fn with_warnings<R>(f: impl FnOnce(&Reporter) -> R) -> (R, Vec<String>) {
        let warnings: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let warn = |s: &str| warnings.lock().unwrap().push(s.to_string());
        let reporter = Reporter { message: &silent_message, percent: &silent_percent, warning: &warn };
        let result = f(&reporter);
        let collected = warnings.lock().unwrap().clone();
        (result, collected)
    }

    fn artifact(path: &str, url: &str, bytes: &[u8]) -> MojangArtifact {
        MojangArtifact { path: path.to_string(), url: url.to_string(), sha1: lower_sha1(bytes), size: bytes.len() as i64 }
    }

    fn lib_with_artifact(name: &str, artifact: MojangArtifact) -> MojangLibrary {
        MojangLibrary { name: name.to_string(), downloads: Some(MojangLibraryDownloads { artifact: Some(artifact), classifiers: None }), ..MojangLibrary::default() }
    }

    #[test]
    fn el_json_de_una_version_se_baja_y_queda_en_la_cache() {
        let version_json = r#"{"id":"1.21.1","mainClass":"net.minecraft.client.main.Main","assets":"17","javaVersion":{"majorVersion":21},
            "downloads":{"client":{"url":"http://x/client.jar","sha1":"aa","size":5}},"libraries":[{"name":"a:b:1"}],"assetIndex":{"id":"17","url":"http://x/17.json"}}"#;
        let base = start_router(|base| {
            let manifest = format!(
                r#"{{"latest":{{"release":"1.21.1","snapshot":"x"}},"versions":[{{"id":"1.21.1","type":"release","url":"{base}/v/1.21.1.json"}}]}}"#
            );
            vec![("/manifest.json".to_string(), 200, manifest.into_bytes()), ("/v/1.21.1.json".to_string(), 200, version_json.as_bytes().to_vec())]
        });
        let paths = Paths::new(temp_dir("mc-version-json"));
        let dl = downloader(&paths, &base);

        let profile = dl.resolve_vanilla("1.21.1").unwrap();
        assert_eq!(profile.main_class, "net.minecraft.client.main.Main");
        assert_eq!(profile.java_major, 21);
        assert_eq!(profile.assets, "17");
        assert_eq!(profile.libraries.len(), 1);
        assert_eq!(profile.client_download.as_ref().unwrap().size, 5);
        assert!(paths.cache_dir().join("1.21.1.json").is_file());

        // Con la caché, la segunda vez no necesita internet.
        let sin_red = MinecraftDownloader::new(HttpClient::new(), paths.clone()).with_urls("http://127.0.0.1:1/x", "http://127.0.0.1:1");
        assert!(sin_red.get_version_json("1.21.1").is_ok());
        // Una versión que no existe da un error claro.
        let error = dl.get_version_json("9.9.9").unwrap_err();
        assert!(error.contains("9.9.9"), "{error}");
    }

    #[test]
    fn baja_el_cliente_las_librerias_y_extrae_los_nativos() {
        let a = b"jar-a".to_vec();
        let b = b"jar-b-maven".to_vec();
        let client = b"cliente-de-minecraft".to_vec();
        let native_zip = make_zip(&[("lwjgl.dll", b"dll"), ("META-INF/MANIFEST.MF", b"m")]);
        let base = start_router(|_| {
            vec![
                ("/libs/a.jar".to_string(), 200, a.clone()),
                ("/maven/com/b/b/1.0/b-1.0.jar".to_string(), 200, b.clone()),
                ("/natives/lwjgl-natives-windows.jar".to_string(), 200, native_zip.clone()),
                ("/client.jar".to_string(), 200, client.clone()),
            ]
        });
        let paths = Paths::new(temp_dir("mc-librerias"));
        let dl = downloader(&paths, &base);

        let solo_mac = MojangLibrary {
            name: "solo:mac:1".to_string(),
            rules: Some(vec![MojangRule { action: "allow".to_string(), os: Some(MojangOsRule { name: Some("osx".to_string()), arch: None }) }]),
            downloads: Some(MojangLibraryDownloads { artifact: Some(artifact("solo/mac/1/mac-1.jar", &format!("{base}/no-existe.jar"), b"x")), classifiers: None }),
            ..MojangLibrary::default()
        };
        let mut classifiers = HashMap::new();
        classifiers.insert("natives-windows".to_string(), artifact("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar", &format!("{base}/natives/lwjgl-natives-windows.jar"), &native_zip));
        let with_natives = MojangLibrary {
            name: "org.lwjgl:lwjgl:3.3.3".to_string(),
            natives: Some(HashMap::from([("windows".to_string(), "natives-windows".to_string())])),
            downloads: Some(MojangLibraryDownloads { artifact: None, classifiers: Some(classifiers) }),
            ..MojangLibrary::default()
        };
        let profile = ResolvedProfile {
            libraries: vec![
                lib_with_artifact("com.a:a:1.0", artifact("com/a/a/1.0/a-1.0.jar", &format!("{base}/libs/a.jar"), &a)),
                // Estilo Fabric: solo el nombre (coordenadas de maven) y el repositorio.
                MojangLibrary { name: "com.b:b:1.0".to_string(), url: Some(format!("{base}/maven/")), ..MojangLibrary::default() },
                solo_mac,
                with_natives,
            ],
            client_download: Some(MojangDownloadItem { url: format!("{base}/client.jar"), sha1: lower_sha1(&client), size: client.len() as i64 }),
            ..ResolvedProfile::default()
        };

        let versions_dir = paths.instances_dir().join("mundo").join("versions");
        let natives_dir = paths.instances_dir().join("mundo").join("natives");
        let (result, warnings) = with_warnings(|r| dl.download_client_and_libraries(&profile, &versions_dir, "1.21.1", &natives_dir, None, r, &CancelToken::new()));
        result.unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");

        assert_eq!(fs::read(versions_dir.join("1.21.1.jar")).unwrap(), client);
        assert_eq!(fs::read(paths.libraries_dir().join("com/a/a/1.0/a-1.0.jar")).unwrap(), a);
        assert_eq!(fs::read(paths.libraries_dir().join("com/b/b/1.0/b-1.0.jar")).unwrap(), b);
        assert!(!paths.libraries_dir().join("solo/mac/1/mac-1.jar").exists(), "una librería de macOS no se baja en Windows");
        assert_eq!(fs::read(natives_dir.join("lwjgl.dll")).unwrap(), b"dll");

        // Segunda vez: todo está, no hay avisos ni errores.
        let (again, warnings) = with_warnings(|r| dl.download_client_and_libraries(&profile, &versions_dir, "1.21.1", &natives_dir, None, r, &CancelToken::new()));
        again.unwrap();
        assert!(warnings.is_empty());
    }

    #[test]
    fn lo_que_no_se_pudo_bajar_se_avisa_sin_frenar_todo() {
        let a = b"jar-a".to_vec();
        let base = start_router(|_| vec![("/libs/a.jar".to_string(), 200, a.clone())]);
        let paths = Paths::new(temp_dir("mc-librerias-fallan"));
        let dl = downloader(&paths, &base);
        let profile = ResolvedProfile {
            libraries: vec![
                lib_with_artifact("com.a:a:1.0", artifact("com/a/a/1.0/a-1.0.jar", &format!("{base}/libs/a.jar"), &a)),
                lib_with_artifact("com.rota:rota:1.0", artifact("com/rota/rota/1.0/rota-1.0.jar", &format!("{base}/no-esta.jar"), b"x")),
            ],
            ..ResolvedProfile::default()
        };
        let dir = paths.instances_dir().join("m");
        let (result, warnings) = with_warnings(|r| dl.download_client_and_libraries(&profile, &dir.join("v"), "1.21.1", &dir.join("n"), None, r, &CancelToken::new()));
        result.unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("1 librería(s)") && warnings[0].contains("com.rota:rota:1.0"), "{}", warnings[0]);
        assert!(paths.libraries_dir().join("com/a/a/1.0/a-1.0.jar").exists());
    }

    #[test]
    fn las_librerias_que_ya_dejo_forge_no_se_bajan_de_nuevo() {
        let base = start_router(|_| Vec::new()); // todo daría 404
        let paths = Paths::new(temp_dir("mc-librerias-extra"));
        let dl = downloader(&paths, &base);
        let extra = paths.instances_dir().join("m").join("libraries");
        fs::create_dir_all(extra.join("com/a/a/1.0")).unwrap();
        fs::write(extra.join("com/a/a/1.0/a-1.0.jar"), b"del instalador").unwrap();
        let profile = ResolvedProfile {
            libraries: vec![lib_with_artifact("com.a:a:1.0", artifact("com/a/a/1.0/a-1.0.jar", &format!("{base}/nada.jar"), b"otro"))],
            ..ResolvedProfile::default()
        };
        let dir = paths.instances_dir().join("m");
        let (result, warnings) = with_warnings(|r| dl.download_client_and_libraries(&profile, &dir.join("v"), "1.21.1", &dir.join("n"), Some(&extra), r, &CancelToken::new()));
        result.unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!paths.libraries_dir().join("com/a/a/1.0/a-1.0.jar").exists());
    }

    #[test]
    fn cancelar_corta_la_descarga() {
        let paths = Paths::new(temp_dir("mc-cancelar"));
        let dl = downloader(&paths, "http://127.0.0.1:1");
        let cancel = CancelToken::new();
        cancel.cancel();
        let dir = paths.instances_dir().join("m");
        let result = dl.download_client_and_libraries(&ResolvedProfile::default(), &dir.join("v"), "1.21.1", &dir.join("n"), None, &Reporter::silent(), &cancel);
        assert_eq!(result.unwrap_err(), file_downloader::CANCELLED);
        let result = dl.download_assets(&ResolvedProfile::default(), &Reporter::silent(), &cancel);
        assert_eq!(result.unwrap_err(), file_downloader::CANCELLED);
    }

    #[test]
    fn baja_los_assets_sin_repetir_el_mismo_contenido() {
        let sonido = b"sonido".to_vec();
        let textura = b"textura-de-idioma".to_vec();
        let (h1, h2) = (lower_sha1(&sonido), lower_sha1(&textura));
        let index = format!(
            r#"{{"objects":{{"minecraft/sounds/a.ogg":{{"hash":"{h1}","size":{s1}}},"minecraft/sounds/copia.ogg":{{"hash":"{h1}","size":{s1}}},"lang/es_ar.json":{{"hash":"{h2}","size":{s2}}}}}}}"#,
            s1 = sonido.len(),
            s2 = textura.len()
        );
        let (p1, p2) = (format!("/{}/{}", &h1[0..2], h1), format!("/{}/{}", &h2[0..2], h2));
        let base = start_router(|_| {
            vec![("/index17.json".to_string(), 200, index.clone().into_bytes()), (p1.clone(), 200, sonido.clone()), (p2.clone(), 200, textura.clone())]
        });
        let paths = Paths::new(temp_dir("mc-assets"));
        let dl = downloader(&paths, &base);
        let profile = ResolvedProfile { asset_index: Some(MojangAssetIndexRef { id: "17".to_string(), url: format!("{base}/index17.json") }), ..ResolvedProfile::default() };

        let (result, warnings) = with_warnings(|r| dl.download_assets(&profile, r, &CancelToken::new()));
        result.unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let objects = paths.assets_dir().join("objects");
        assert_eq!(fs::read(objects.join(&h1[0..2]).join(&h1)).unwrap(), sonido);
        assert_eq!(fs::read(objects.join(&h2[0..2]).join(&h2)).unwrap(), textura);
        assert!(paths.assets_dir().join("indexes").join("17.json").is_file());

        // Ahora sin servidor: todo está, no baja nada.
        let sin_red = MinecraftDownloader::new(HttpClient::new(), paths.clone()).with_urls("http://127.0.0.1:1/m", "http://127.0.0.1:1");
        let (result, warnings) = with_warnings(|r| sin_red.download_assets(&profile, r, &CancelToken::new()));
        result.unwrap();
        assert!(warnings.is_empty());

        // Un asset cortado (tamaño distinto) se vuelve a bajar.
        fs::write(objects.join(&h1[0..2]).join(&h1), b"cortado").unwrap();
        let (result, _) = with_warnings(|r| dl.download_assets(&profile, r, &CancelToken::new()));
        result.unwrap();
        assert_eq!(fs::read(objects.join(&h1[0..2]).join(&h1)).unwrap(), sonido);
    }

    #[test]
    fn los_assets_que_fallan_se_cuentan_en_un_aviso() {
        let hash = lower_sha1(b"no-esta");
        let index = format!(r#"{{"objects":{{"x.ogg":{{"hash":"{hash}","size":7}}}}}}"#);
        let base = start_router(|_| vec![("/index.json".to_string(), 200, index.clone().into_bytes())]);
        let paths = Paths::new(temp_dir("mc-assets-fallan"));
        let dl = downloader(&paths, &base);
        let profile = ResolvedProfile { asset_index: Some(MojangAssetIndexRef { id: "x".to_string(), url: format!("{base}/index.json") }), ..ResolvedProfile::default() };
        let (result, warnings) = with_warnings(|r| dl.download_assets(&profile, r, &CancelToken::new()));
        result.unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("1 de 1"), "{}", warnings[0]);
        // Sin índice de assets: no hace nada.
        let (result, warnings) = with_warnings(|r| dl.download_assets(&ResolvedProfile::default(), r, &CancelToken::new()));
        result.unwrap();
        assert!(warnings.is_empty());
    }

    fn lib(name: &str) -> MojangLibrary {
        MojangLibrary { name: name.to_string(), ..MojangLibrary::default() }
    }

    #[test]
    fn combina_el_perfil_de_fabric_con_el_de_vainilla() {
        let vanilla = ResolvedProfile {
            main_class: "net.minecraft.client.main.Main".to_string(),
            libraries: vec![lib("vanilla:uno:1"), lib("vanilla:dos:1")],
            arguments: Some(MojangArguments { game: vec![serde_json::json!("--username")], jvm: Vec::new() }),
            assets: "17".to_string(),
            java_major: 21,
            ..ResolvedProfile::default()
        };
        let fabric = MojangVersionJson {
            main_class: "net.fabricmc.loader.impl.launch.knot.KnotClient".to_string(),
            libraries: vec![lib("net.fabricmc:fabric-loader:0.16.0")],
            arguments: Some(MojangArguments { game: vec![serde_json::json!("--fabric")], jvm: Vec::new() }),
            ..MojangVersionJson::default()
        };
        let merged = combine_fabric_like(fabric, vanilla);
        assert_eq!(merged.main_class, "net.fabricmc.loader.impl.launch.knot.KnotClient");
        let names: Vec<&str> = merged.libraries.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, vec!["net.fabricmc:fabric-loader:0.16.0", "vanilla:uno:1", "vanilla:dos:1"]);
        // Los argumentos de Fabric no se usan (igual que en la versión en C#): quedan los de vainilla.
        assert_eq!(merged.arguments.unwrap().game, vec![serde_json::json!("--username")]);
        assert_eq!((merged.assets.as_str(), merged.java_major), ("17", 21));
    }

    #[test]
    fn combina_el_perfil_de_forge_sumando_los_argumentos() {
        let base = ResolvedProfile {
            main_class: "net.minecraft.client.main.Main".to_string(),
            libraries: vec![lib("vanilla:uno:1")],
            arguments: Some(MojangArguments { game: vec![serde_json::json!("--username")], jvm: vec![serde_json::json!("-Xss1M")] }),
            minecraft_arguments: Some("viejo".to_string()),
            ..ResolvedProfile::default()
        };
        let forge = MojangVersionJson {
            main_class: String::new(),
            libraries: vec![lib("forge:loader:47")],
            arguments: Some(MojangArguments { game: vec![serde_json::json!("--launchTarget")], jvm: vec![serde_json::json!("-DforgeX")] }),
            ..MojangVersionJson::default()
        };
        let merged = combine_forge_like(forge, base.clone());
        assert_eq!(merged.main_class, "net.minecraft.client.main.Main"); // Forge no trajo la suya: queda la de vainilla
        assert_eq!(merged.libraries.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["forge:loader:47", "vanilla:uno:1"]);
        let args = merged.arguments.unwrap();
        assert_eq!(args.game, vec![serde_json::json!("--username"), serde_json::json!("--launchTarget")]); // primero los del padre
        assert_eq!(args.jvm, vec![serde_json::json!("-Xss1M"), serde_json::json!("-DforgeX")]);
        assert_eq!(merged.minecraft_arguments.as_deref(), Some("viejo"));

        let con_clase = MojangVersionJson { main_class: "cpw.mods.bootstraplauncher.BootstrapLauncher".to_string(), ..MojangVersionJson::default() };
        assert_eq!(combine_forge_like(con_clase, base).main_class, "cpw.mods.bootstraplauncher.BootstrapLauncher");
        assert!(merge_arguments(None, None).is_none());
    }

    #[test]
    fn direcciones_de_los_instaladores() {
        let (url, name, version) = forge_installer("1.20.1", "47.3.0", false);
        assert_eq!(url, "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-installer.jar");
        assert_eq!((name.as_str(), version.as_str()), ("forge-1.20.1-47.3.0-installer.jar", "47.3.0"));

        let (url, name, version) = forge_installer("1.21.1", "21.1.100", true);
        assert_eq!(url, "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.100/neoforge-21.1.100-installer.jar");
        assert_eq!((name.as_str(), version.as_str()), ("neoforge-21.1.100-installer.jar", "21.1.100"));

        // NeoForge para 1.20.1: esquema viejo, y la versión se normaliza ("47.1.106" -> "1.20.1-47.1.106").
        let (url, name, version) = forge_installer("1.20.1", "47.1.106", true);
        assert_eq!(url, "https://maven.neoforged.net/releases/net/neoforged/forge/1.20.1-47.1.106/forge-1.20.1-47.1.106-installer.jar");
        assert_eq!((name.as_str(), version.as_str()), ("neoforge-forge-1.20.1-47.1.106-installer.jar", "1.20.1-47.1.106"));

        let marker = forge_marker(Path::new("inst"), "1.21.1", "21.1.100", true);
        assert_eq!(marker, Path::new("inst").join(".velin-loader-neoforge-1.21.1-21.1.100"));
    }

    #[test]
    fn encuentra_el_perfil_que_dejo_el_instalador() {
        let dir = temp_dir("mc-perfil-forge");
        assert_eq!(find_installed_profile(&dir, "1.20.1", "47.1.106"), None); // no hay carpeta versions
        for name in ["1.20.1", "1.20.1-forge-47.2.0", "1.20.1-forge-47.1.106"] {
            let folder = dir.join("versions").join(name);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(format!("{name}.json")), "{}").unwrap();
        }
        // Una carpeta sin su .json no cuenta.
        fs::create_dir_all(dir.join("versions").join("1.20.1-forge-vacia")).unwrap();

        // Gana la carpeta que lleva la versión pedida; el JSON de vainilla ("1.20.1.json") no es el del loader.
        let found = find_installed_profile(&dir, "1.20.1", "1.20.1-47.1.106").unwrap();
        assert!(found.ends_with("1.20.1-forge-47.1.106.json"), "{}", found.display());
        let found = find_installed_profile(&dir, "1.20.1", "47.2.0").unwrap();
        assert!(found.ends_with("1.20.1-forge-47.2.0.json"));
        // Una versión que no está: se usa la primera que haya (menos la de vainilla).
        assert!(find_installed_profile(&dir, "1.20.1", "99.9.9").is_some());
    }

    #[test]
    fn corta_los_textos_largos_y_formatea_los_fallos() {
        assert_eq!(truncate("   "), "(vacío)");
        assert_eq!(truncate("corto"), "corto");
        assert_eq!(truncate(&"x".repeat(700)).chars().count(), 603);
        let names: Vec<String> = ["g", "f", "e", "d", "c", "b", "a", "a"].iter().map(|s| s.to_string()).collect();
        let text = format_failures("librería(s)", &names);
        assert!(text.starts_with("No se pudieron descargar 7 librería(s) tras varios intentos: a, b, c, d, e y 2 más."), "{text}");
    }
}
