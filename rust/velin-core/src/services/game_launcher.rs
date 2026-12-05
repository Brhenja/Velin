//! Lanza Minecraft (port de `GameLauncher.cs`): resuelve el perfil de la versión (vainilla, Fabric, Quilt, Forge o NeoForge), prepara
//! Java, baja lo que falte, arma la línea de comandos y arranca el proceso. Casi todo son funciones puras (fáciles de probar); el
//! orden de las etapas está en `Launcher::prepare`.
//!
//! La cuenta llega ya resuelta como `LaunchSession` (por ahora offline: ver `offline_session`). El login de Microsoft queda para después.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use super::app_info;
use super::args;
use super::cancel::CancelToken;
use super::custom_jar;
use super::file_downloader;
use super::http::HttpClient;
use super::java_args_builder;
use super::java_info::{self, JavaInstall};
use super::java_manager::JavaManager;
use super::launch_log::{self, LaunchLog};
use super::minecraft_downloader::{MinecraftDownloader, Reporter, ResolvedProfile};
use super::paths::Paths;
use super::platform::{maven_name_to_path, rule_allows, Platform};
use super::process_priority::ProcessPriority;
use crate::models::version_manifest::MojangRule;
use crate::models::{AppSettings, Instance, LaunchSession, ModLoader};

// ───────────────────────────── Funciones puras ─────────────────────────────

/// El UUID de una cuenta offline: el mismo que calcula Minecraft (`UUID.nameUUIDFromBytes("OfflinePlayer:<nombre>")`): MD5, versión 3
/// y variante en los bytes 6 y 8, en hexadecimal y sin guiones.
pub fn offline_uuid(username: &str) -> String {
    let md5::Digest(mut hash) = md5::compute(format!("OfflinePlayer:{username}").as_bytes());
    hash[6] = (hash[6] & 0x0f) | 0x30;
    hash[8] = (hash[8] & 0x3f) | 0x80;
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// La sesión de una cuenta offline con ese nombre (sin token real).
pub fn offline_session(username: &str) -> LaunchSession {
    LaunchSession { username: username.to_string(), uuid: offline_uuid(username), access_token: "0".to_string(), user_type: "legacy".to_string() }
}

/// Los números del principio del texto y lo que sigue: "21.1" -> (21, ".1").
fn leading_number(text: &str) -> Option<(u64, &str)> {
    let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let number = text[..digits].parse::<u64>().ok()?;
    Some((number, &text[digits..]))
}

/// "Quick Play" (entrar directo a un mundo o servidor) existe desde Minecraft 1.20.
pub fn supports_quick_play(mc_version: &str) -> bool {
    // "1.20", "1.21.1", "1.20.2-pre1"...
    if let Some(rest) = mc_version.strip_prefix("1.") {
        if let Some((minor, _)) = leading_number(rest) {
            return minor >= 20;
        }
    }
    // Snapshots: "23w14a" (dos dígitos del año, una "w" y más dígitos).
    let bytes = mc_version.as_bytes();
    if bytes.len() >= 4 && bytes[0].is_ascii_digit() && bytes[1].is_ascii_digit() && bytes[2] == b'w' && bytes[3].is_ascii_digit() {
        let year = (bytes[0] - b'0') as u32 * 10 + (bytes[1] - b'0') as u32;
        return year >= 23;
    }
    // Esquema nuevo de versiones (por ejemplo "26.1").
    if let Some((major, rest)) = leading_number(mc_version) {
        if let Some(after) = rest.strip_prefix('.') {
            if after.starts_with(|c: char| c.is_ascii_digit()) {
                return major >= 2;
            }
        }
    }
    // Betas, alphas y versiones desconocidas.
    false
}

/// Reemplaza los `${...}` conocidos de una sola pasada (lo que se inserta no se vuelve a revisar); los desconocidos quedan como están.
pub fn substitute(input: &str, map: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        match after.find('}') {
            Some(end) => {
                let key = &after[..=end];
                match map.iter().find(|(k, _)| *k == key) {
                    Some((_, value)) => out.push_str(value),
                    None => out.push_str(key),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn path_str(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

/// Las carpetas que usa el lanzamiento de una instancia.
#[derive(Debug, Clone)]
pub struct LaunchDirs {
    pub instance_dir: PathBuf,
    pub game_dir: PathBuf,
    pub natives_dir: PathBuf,
    pub versions_dir: PathBuf,
    pub libraries_dir: PathBuf,
    pub assets_dir: PathBuf,
    /// Forge y NeoForge dejan sus librerías en la carpeta de la instancia (las busca primero).
    pub extra_lib_dir: Option<PathBuf>,
}

impl LaunchDirs {
    pub fn new(paths: &Paths, instance: &Instance) -> LaunchDirs {
        let instance_dir = instance.instance_dir(paths);
        let extra_lib_dir = match instance.loader {
            ModLoader::Forge | ModLoader::NeoForge => Some(instance_dir.join("libraries")),
            _ => None,
        };
        LaunchDirs {
            game_dir: instance.game_dir(paths),
            natives_dir: instance.natives_dir(paths),
            versions_dir: instance.versions_dir(paths),
            libraries_dir: paths.libraries_dir(),
            assets_dir: paths.assets_dir(),
            extra_lib_dir,
            instance_dir,
        }
    }
}

/// El classpath: las librerías que existen en disco (primero en la carpeta de la instancia si es Forge / NeoForge, después en la común),
/// sin repetir, y al final el cliente de la versión. Los nativos no van acá: se extraen aparte.
pub fn build_classpath(profile: &ResolvedProfile, dirs: &LaunchDirs, mc_version: &str, platform: &Platform) -> String {
    let mut paths: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let separator = MAIN_SEPARATOR.to_string();

    for lib in &profile.libraries {
        if !rule_allows(lib.rules.as_deref(), platform) || lib.natives.is_some() {
            continue;
        }
        let mut rel = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()).map(|a| a.path.clone()).unwrap_or_default();
        if rel.is_empty() && !lib.name.is_empty() {
            rel = maven_name_to_path(&lib.name);
        }
        if rel.is_empty() {
            continue;
        }
        let rel = rel.replace('/', &separator);

        let mut full: Option<PathBuf> = None;
        if let Some(extra) = &dirs.extra_lib_dir {
            let candidate = extra.join(&rel);
            if candidate.is_file() {
                full = Some(candidate);
            }
        }
        if full.is_none() {
            let candidate = dirs.libraries_dir.join(&rel);
            if candidate.is_file() {
                full = Some(candidate);
            }
        }
        if let Some(path) = full {
            let text = path_str(&path);
            if seen.insert(text.clone()) {
                paths.push(text);
            }
        }
    }

    let client_jar = dirs.versions_dir.join(format!("{mc_version}.jar"));
    if client_jar.is_file() {
        paths.push(path_str(&client_jar));
    }
    paths.join(platform.classpath_separator())
}

/// Los argumentos del juego: los del JSON de la versión (con las variables `${...}` ya reemplazadas) o, en las versiones viejas, la
/// línea `minecraftArguments`. Los elementos con reglas (features como `is_demo_user`) se ignoran a propósito.
pub fn build_game_args(profile: &ResolvedProfile, instance: &Instance, session: &LaunchSession, dirs: &LaunchDirs) -> Vec<String> {
    let game_dir = path_str(&dirs.game_dir);
    let assets_root = path_str(&dirs.assets_dir);
    let map: Vec<(&str, &str)> = vec![
        ("${auth_player_name}", session.username.as_str()),
        ("${version_name}", instance.mc_version.as_str()),
        ("${game_directory}", game_dir.as_str()),
        ("${assets_root}", assets_root.as_str()),
        ("${assets_index_name}", profile.assets.as_str()),
        ("${auth_uuid}", session.uuid.as_str()),
        ("${auth_access_token}", session.access_token.as_str()),
        ("${auth_session}", session.access_token.as_str()),
        ("${user_type}", session.user_type.as_str()),
        ("${version_type}", "Velin"),
        ("${clientid}", "0"),
        ("${auth_xuid}", "0"),
        ("${user_properties}", "{}"),
    ];

    let mut result: Vec<String> = Vec::new();
    let modern = profile.arguments.as_ref().filter(|a| !a.game.is_empty());
    if let Some(arguments) = modern {
        for element in &arguments.game {
            if let Some(text) = element.as_str() {
                result.push(substitute(text, &map));
            }
        }
    } else if let Some(old) = profile.minecraft_arguments.as_deref() {
        for token in old.split_whitespace() {
            result.push(substitute(token, &map));
        }
    }
    result
}

/// Los argumentos de JVM que define el JSON de la versión (vainilla moderna + loader), con las reglas evaluadas para este sistema y las
/// variables `${...}` reemplazadas. Vacío para las versiones viejas, que no los traen.
pub fn build_profile_jvm_args(profile: &ResolvedProfile, dirs: &LaunchDirs, mc_version: &str, classpath: &str, platform: &Platform) -> Vec<String> {
    let jvm = match profile.arguments.as_ref() {
        Some(a) if !a.jvm.is_empty() => &a.jvm,
        _ => return Vec::new(),
    };
    let natives = path_str(&dirs.natives_dir);
    let library_directory = path_str(dirs.extra_lib_dir.as_deref().unwrap_or(&dirs.libraries_dir));
    let map: Vec<(&str, &str)> = vec![
        ("${natives_directory}", natives.as_str()),
        ("${launcher_name}", "Velin"),
        ("${launcher_version}", app_info::VERSION),
        ("${classpath}", classpath),
        ("${classpath_separator}", platform.classpath_separator()),
        ("${library_directory}", library_directory.as_str()),
        ("${version_name}", mc_version),
    ];

    let mut result: Vec<String> = Vec::new();
    for element in jvm {
        if let Some(text) = element.as_str() {
            result.push(substitute(text, &map));
            continue;
        }
        if !element.is_object() {
            continue;
        }
        let rules: Option<Vec<MojangRule>> = match element.get("rules") {
            Some(raw) => match serde_json::from_value::<Vec<MojangRule>>(raw.clone()) {
                Ok(parsed) => Some(parsed),
                Err(_) => continue, // reglas que no se entienden: más seguro no usar el argumento
            },
            None => None,
        };
        if !rule_allows(rules.as_deref(), platform) {
            continue;
        }
        match element.get("value") {
            Some(serde_json::Value::String(text)) => result.push(substitute(text, &map)),
            Some(serde_json::Value::Array(items)) => {
                for item in items {
                    if let Some(text) = item.as_str() {
                        result.push(substitute(text, &map));
                    }
                }
            }
            _ => {}
        }
    }
    result
}

/// Une los argumentos de JVM de Velin con los del perfil. Los perfiles modernos (1.13+, Forge / NeoForge) ya definen `-cp`, `-p`,
/// `--add-opens`...; a los demás se les agregan la carpeta de nativos y el classpath.
pub fn assemble_jvm_args(mut base: Vec<String>, profile_jvm: Vec<String>, natives_dir: &Path, classpath: &str) -> Vec<String> {
    let from_profile = !profile_jvm.is_empty();
    if from_profile {
        base.extend(profile_jvm);
    }
    if !from_profile || !base.iter().any(|a| a.starts_with("-Djava.library.path=")) {
        base.push(format!("-Djava.library.path={}", natives_dir.display()));
    }
    if !from_profile || !base.iter().any(|a| a == "-cp" || a == "-classpath") {
        base.push("-cp".to_string());
        base.push(classpath.to_string());
    }
    base
}

/// El proxy configurado en Velin también lo usa el propio juego (skins, servidores, etc.).
pub fn proxy_jvm_args(settings: &AppSettings) -> Vec<String> {
    let host = settings.proxy_host.trim();
    let mut result = Vec::new();
    if !host.is_empty() && settings.proxy_port > 0 && settings.proxy_port < 65536 {
        for scheme in ["http", "https"] {
            result.push(format!("-D{scheme}.proxyHost={host}"));
            result.push(format!("-D{scheme}.proxyPort={}", settings.proxy_port));
        }
    }
    result
}

/// Opciones por instancia (todas opcionales; vacío = como siempre): ventana, pantalla completa, entrar directo a un servidor o a un
/// mundo, y argumentos extra del juego. Lo que no se puede cumplir se avisa en vez de ignorarse en silencio.
pub fn add_launch_option_args(game_args: &mut Vec<String>, instance: &Instance, warn: &mut dyn FnMut(&str)) {
    if instance.fullscreen {
        game_args.push("--fullscreen".to_string());
    } else if instance.window_width > 0 && instance.window_height > 0 {
        game_args.extend(["--width".to_string(), instance.window_width.to_string(), "--height".to_string(), instance.window_height.to_string()]);
    }

    let quick_play = supports_quick_play(&instance.mc_version);
    let server = instance.join_server.trim();
    let world = instance.join_world.trim();

    if !server.is_empty() {
        if quick_play {
            game_args.extend(["--quickPlayMultiplayer".to_string(), server.to_string()]);
        } else {
            // Versiones anteriores a 1.20: --server <host> --port <puerto>
            let mut host = server;
            let mut port = "25565";
            if let Some(colon) = server.rfind(':') {
                if colon > 0 && colon < server.len() - 1 && server.find(':') == Some(colon) {
                    host = &server[..colon];
                    port = &server[colon + 1..];
                }
            }
            game_args.extend(["--server".to_string(), host.to_string(), "--port".to_string(), port.to_string()]);
        }
    }

    if !world.is_empty() {
        if !quick_play {
            warn("Entrar directo a un mundo sólo funciona en Minecraft 1.20 o más nuevo; se ignora esa opción.");
        } else if !server.is_empty() {
            warn("Se configuró un servidor y un mundo a la vez; Minecraft sólo admite uno, se usa el servidor.");
        } else {
            game_args.extend(["--quickPlaySingleplayer".to_string(), world.to_string()]);
        }
    }

    game_args.extend(args::split(Some(&instance.extra_game_args)));
}

/// Fecha y hora UTC en texto (`2026-12-05 14:03:09 UTC`) a partir de los segundos desde 1970. Sin librerías de fechas.
pub fn format_utc(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs = unix_seconds.rem_euclid(86_400);
    // Días desde 1970-01-01 a año / mes / día (calendario gregoriano).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC", secs / 3600, secs % 3600 / 60, secs % 60)
}

fn utc_now() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    format_utc(seconds)
}

/// `velin-launch.log`, dentro de la carpeta de la instancia.
pub fn log_path_for(paths: &Paths, instance: &Instance) -> PathBuf {
    instance.instance_dir(paths).join("velin-launch.log")
}

fn loader_version_of(instance: &Instance) -> Result<String, String> {
    instance
        .loader_version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string())
        .ok_or_else(|| format!("La instancia \"{}\" usa {} pero no tiene elegida una versión del loader.", instance.name, instance.loader.name()))
}

fn check_cancel(cancel: &CancelToken) -> Result<(), String> {
    if cancel.is_cancelled() {
        Err(file_downloader::CANCELLED.to_string())
    } else {
        Ok(())
    }
}

// ───────────────────────────── Preparar y lanzar ─────────────────────────────

/// Todo lo necesario para arrancar el juego, ya descargado y con los argumentos armados.
#[derive(Debug, Clone)]
pub struct PreparedLaunch {
    pub java_exe: PathBuf,
    pub java: JavaInstall,
    pub jvm_args: Vec<String>,
    pub main_class: String,
    pub game_args: Vec<String>,
    pub game_dir: PathBuf,
    pub log_path: PathBuf,
    /// Avisos del arranque (descargas que fallaron, Java más viejo de lo pedido...). También quedan en el log.
    pub warnings: Vec<String>,
    /// Por ejemplo: `Lanzamiento de "Mundo" (Minecraft 1.21.1, Fabric)`.
    pub description: String,
    /// Prioridad del proceso del juego (solo se aplica en Windows).
    pub priority: ProcessPriority,
}

impl PreparedLaunch {
    /// Los argumentos completos para el ejecutable de Java: JVM + clase principal + juego.
    pub fn command_args(&self) -> Vec<String> {
        let mut all = self.jvm_args.clone();
        all.push(self.main_class.clone());
        all.extend(self.game_args.iter().cloned());
        all
    }

    /// Arranca el proceso y empieza a guardar su salida en el log.
    pub fn start(&self) -> Result<RunningGame, String> {
        let log = LaunchLog::create(&self.log_path).map_err(|e| format!("No se pudo crear el log de lanzamiento ({}): {e}", self.log_path.display()))?;
        let log = Arc::new(log);
        log.line(&format!("[Velin] {} — {}", utc_now(), self.description));
        for warning in &self.warnings {
            log.line(&format!("[Velin] ADVERTENCIA: {}", warning.replace('\n', " ")));
        }
        start_process_with_priority(&self.java_exe, &self.command_args(), &self.game_dir, log, self.priority)
    }
}

/// Descarga lo que falte y arranca Minecraft. Es el camino completo: carpetas → perfil según el loader → Java → cliente y librerías →
/// assets → argumentos → proceso.
pub struct Launcher {
    paths: Paths,
    downloader: MinecraftDownloader,
    java: JavaManager,
    platform: Platform,
}

impl Launcher {
    pub fn new(paths: Paths, settings: &AppSettings) -> Launcher {
        let client = HttpClient::from_settings(settings);
        let downloader = MinecraftDownloader::new(client.clone(), paths.clone());
        let java = JavaManager::new(client, paths.clone());
        Launcher::with_parts(paths, downloader, java)
    }

    /// Con las piezas ya armadas (para probar contra un servidor local).
    pub fn with_parts(paths: Paths, downloader: MinecraftDownloader, java: JavaManager) -> Launcher {
        Launcher { paths, downloader, java, platform: Platform::current() }
    }

    /// Todo menos arrancar el proceso. Los porcentajes se reparten entre etapas: Java 0-15 %, cliente y librerías 15-40 %, assets 40-100 %
    /// (suelen ser, por lejos, lo que más tarda la primera vez).
    pub fn prepare(
        &self,
        instance: &Instance,
        settings: &AppSettings,
        session: &LaunchSession,
        reporter: &Reporter,
        cancel: &CancelToken,
    ) -> Result<PreparedLaunch, String> {
        check_cancel(cancel)?;
        if instance.mc_version.trim().is_empty() {
            return Err(format!("La instancia \"{}\" no tiene versión de Minecraft.", instance.name));
        }
        instance.ensure_folders(&self.paths).map_err(|e| format!("No se pudieron crear las carpetas de la instancia: {e}"))?;
        self.paths.ensure_all().map_err(|e| format!("No se pudieron crear las carpetas de Velin: {e}"))?;
        let dirs = LaunchDirs::new(&self.paths, instance);
        let mc_version = instance.mc_version.as_str();

        // Java propio de la instancia (opcional): se valida antes de descargar nada.
        let custom_java = instance.java_path.trim();
        if !custom_java.is_empty() && !Path::new(custom_java).is_file() {
            return Err(format!("El Java configurado para esta instancia no existe:\n{custom_java}"));
        }

        // Los avisos se muestran Y se guardan para el log.
        let warnings: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let warn = |text: &str| {
            warnings.lock().unwrap_or_else(|e| e.into_inner()).push(text.to_string());
            reporter.warn(text);
        };
        let noop = |_percent: f64| {};
        let overall = reporter.percent;
        let java_percent = move |v: f64| overall(v.clamp(0.0, 1.0) * 0.15);
        let libs_percent = move |v: f64| overall(0.15 + v.clamp(0.0, 1.0) * 0.25);
        let assets_percent = move |v: f64| overall(0.40 + v.clamp(0.0, 1.0) * 0.60);
        let plain = Reporter { message: reporter.message, percent: &noop, warning: &warn };
        let java_reporter = Reporter { message: reporter.message, percent: &java_percent, warning: &warn };
        let libs_reporter = Reporter { message: reporter.message, percent: &libs_percent, warning: &warn };
        let assets_reporter = Reporter { message: reporter.message, percent: &assets_percent, warning: &warn };

        // Perfil según el loader.
        let profile = match instance.loader {
            ModLoader::Vanilla => {
                reporter.msg("Resolviendo versión vanilla...");
                self.downloader.resolve_vanilla(mc_version)?
            }
            ModLoader::Fabric => {
                reporter.msg("Resolviendo perfil de Fabric...");
                self.downloader.resolve_fabric_like(mc_version, &loader_version_of(instance)?, false)?
            }
            ModLoader::Quilt => {
                reporter.msg("Resolviendo perfil de Quilt...");
                self.downloader.resolve_fabric_like(mc_version, &loader_version_of(instance)?, true)?
            }
            ModLoader::Forge => {
                self.downloader.resolve_forge_like(mc_version, &loader_version_of(instance)?, &dirs.instance_dir, false, &self.java, &plain, cancel)?
            }
            ModLoader::NeoForge => {
                self.downloader.resolve_forge_like(mc_version, &loader_version_of(instance)?, &dirs.instance_dir, true, &self.java, &plain, cancel)?
            }
        };
        check_cancel(cancel)?;
        if profile.main_class.trim().is_empty() {
            return Err(format!("El perfil de Minecraft {mc_version} no trae la clase principal del juego."));
        }

        // Java: el elegido a mano o el que baja Velin.
        let java_exe: PathBuf = if !custom_java.is_empty() {
            PathBuf::from(custom_java)
        } else {
            if !instance.java_runtime.trim().is_empty() {
                warn(&format!(
                    "El Java opcional elegido para esta instancia ({}) todavía no está disponible en la versión 2.0. Se usa Temurin automático.",
                    instance.java_runtime.trim()
                ));
            }
            reporter.msg(&format!("Preparando Java {}...", profile.java_major));
            self.java.ensure_java(profile.java_major, &java_reporter, cancel)?
        };

        // Qué JVM es (HotSpot, GraalVM u OpenJ9) decide qué flags de arranque se pueden usar.
        let java = java_info::describe(&java_exe);
        if java.major > 0 && java.major < profile.java_major {
            warn(&format!(
                "Minecraft {mc_version} necesita Java {} o más nuevo, pero el Java elegido es el {}. Puede que el juego no arranque.",
                profile.java_major, java.major
            ));
        }

        // Un .jar de cliente propio reemplaza al de Mojang: se copia a la carpeta de versiones y no se baja el oficial.
        let mut profile = profile;
        let custom_client = instance.custom_jar.trim();
        if !custom_client.is_empty() {
            custom_jar::prepare_client_jar(&dirs.instance_dir.join(custom_client), &dirs.versions_dir.join(format!("{mc_version}.jar")))?;
            profile.client_download = None;
        }

        self.downloader.download_client_and_libraries(&profile, &dirs.versions_dir, mc_version, &dirs.natives_dir, dirs.extra_lib_dir.as_deref(), &libs_reporter, cancel)?;
        self.downloader.download_assets(&profile, &assets_reporter, cancel)?;
        reporter.pct(1.0);
        check_cancel(cancel)?;

        // Argumentos.
        let classpath = build_classpath(&profile, &dirs, mc_version, &self.platform);
        let ram_mb = if instance.ram_mb > 0 { instance.ram_mb } else { settings.default_ram_mb.max(1024) };
        let mut base = java_args_builder::build(ram_mb, java.flavor, settings.use_optimized_flags);
        // Argumentos de JVM globales (Ajustes).
        base.extend(args::split(Some(&settings.global_jvm_args)));
        base.extend(proxy_jvm_args(settings));
        let profile_jvm = build_profile_jvm_args(&profile, &dirs, mc_version, &classpath, &self.platform);
        let jvm_args = assemble_jvm_args(base, profile_jvm, &dirs.natives_dir, &classpath);

        let mut game_args = build_game_args(&profile, instance, session, &dirs);
        add_launch_option_args(&mut game_args, instance, &mut |text: &str| warn(text));

        let collected = warnings.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Ok(PreparedLaunch {
            java_exe,
            java,
            jvm_args,
            main_class: profile.main_class.clone(),
            game_args,
            game_dir: dirs.game_dir.clone(),
            log_path: log_path_for(&self.paths, instance),
            warnings: collected,
            description: format!("Lanzamiento de \"{}\" (Minecraft {}, {})", instance.name, instance.mc_version, instance.loader.name()),
            priority: ProcessPriority::from_setting(&settings.game_priority),
        })
    }

    /// `prepare` y después arranca el proceso.
    pub fn launch(
        &self,
        instance: &Instance,
        settings: &AppSettings,
        session: &LaunchSession,
        reporter: &Reporter,
        cancel: &CancelToken,
    ) -> Result<RunningGame, String> {
        let prepared = self.prepare(instance, settings, session, reporter, cancel)?;
        check_cancel(cancel)?;
        reporter.msg("Iniciando Minecraft...");
        prepared.start()
    }
}

// ───────────────────────────── El proceso ─────────────────────────────

/// Un juego en marcha. La salida del proceso (stdout y stderr) va al log por hilos propios; cuando el proceso termina se espera a que
/// se lea todo y se escribe una sola vez `[Velin] --- El proceso terminó (código N) ---`.
///
/// Si se suelta el `RunningGame` con el juego todavía corriendo, el juego sigue (no se mata) pero la salida deja de guardarse al
/// cerrarse Velin.
pub struct RunningGame {
    child: Child,
    readers: Vec<JoinHandle<()>>,
    log: Arc<LaunchLog>,
    exit_code: Option<i32>,
}

impl RunningGame {
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn log_path(&self) -> &Path {
        self.log.path()
    }

    /// `Ok(None)` si sigue corriendo; `Ok(Some(código))` cuando terminó (también en las llamadas siguientes).
    pub fn try_wait(&mut self) -> std::io::Result<Option<i32>> {
        if let Some(code) = self.exit_code {
            return Ok(Some(code));
        }
        match self.child.try_wait()? {
            Some(status) => Ok(Some(self.finish(status.code().unwrap_or(-1)))),
            None => Ok(None),
        }
    }

    /// Espera a que termine y devuelve el código de salida (-1 si lo cortó una señal).
    pub fn wait(&mut self) -> std::io::Result<i32> {
        if let Some(code) = self.exit_code {
            return Ok(code);
        }
        let status = self.child.wait()?;
        Ok(self.finish(status.code().unwrap_or(-1)))
    }

    /// Corta el proceso. Después hay que llamar a `wait` (o `try_wait`) para cerrar el log.
    pub fn kill(&mut self) -> std::io::Result<()> {
        if self.exit_code.is_some() {
            return Ok(());
        }
        self.child.kill()
    }

    fn finish(&mut self, code: i32) -> i32 {
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
        self.log.line(&format!("[Velin] --- El proceso terminó (código {code}) ---"));
        self.log.close();
        self.exit_code = Some(code);
        code
    }
}

/// Lee la salida línea por línea (los bytes que no son UTF-8 se reemplazan en vez de cortar) y la escribe en el log.
fn pump<R: Read + Send + 'static>(reader: R, log: Arc<LaunchLog>) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut buffer: Vec<u8> = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&buffer);
                    log.line(text.trim_end_matches(|c: char| c == '\n' || c == '\r'));
                }
            }
        }
    })
}

/// Arranca un proceso con su salida redirigida al log. Escribe en el log el comando (con el accessToken oculto) y el separador de salida.
pub fn start_process(exe: &Path, args: &[String], work_dir: &Path, log: Arc<LaunchLog>) -> Result<RunningGame, String> {
    start_process_with_priority(exe, args, work_dir, log, ProcessPriority::Normal)
}

/// Igual, con la prioridad que se pida para el proceso (en Windows; en los demás sistemas se ignora).
pub fn start_process_with_priority(exe: &Path, args: &[String], work_dir: &Path, log: Arc<LaunchLog>, priority: ProcessPriority) -> Result<RunningGame, String> {
    log.line("[Velin] Comando:");
    log.line(&launch_log::format_command(&exe.to_string_lossy(), args));
    log.line("[Velin] --- Salida del proceso ---");

    let mut command = Command::new(exe);
    command.args(args).current_dir(work_dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW (sin ventana de consola si se usa java.exe en vez de javaw.exe) + la clase de prioridad pedida.
        command.creation_flags(0x0800_0000 | priority.windows_flag());
    }
    #[cfg(not(windows))]
    let _ = priority;

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            log.line(&format!("[Velin] No se pudo iniciar el proceso: {e}"));
            log.close();
            return Err(format!("No se pudo iniciar Java ({}): {e}", exe.display()));
        }
    };
    let mut readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        readers.push(pump(out, log.clone()));
    }
    if let Some(err) = child.stderr.take() {
        readers.push(pump(err, log.clone()));
    }
    Ok(RunningGame { child, readers, log, exit_code: None })
}

// ───────────────────────────── Pruebas ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::version_manifest::{MojangArguments, MojangArtifact, MojangLibrary, MojangLibraryDownloads, MojangOsRule};
    use crate::services::platform::{Arch, Os};
    use crate::services::test_util::{start_router, temp_dir};
    use serde_json::json;
    use std::collections::HashMap;
    use std::fs;
    use std::time::Duration;

    const WINDOWS: Platform = Platform { os: Os::Windows, arch: Arch::X64 };
    const LINUX: Platform = Platform { os: Os::Linux, arch: Arch::X64 };

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn instance(mc_version: &str) -> Instance {
        Instance { name: "Mundo".to_string(), mc_version: mc_version.to_string(), username: "Notch".to_string(), ..Instance::default() }
    }

    // ── UUID, versiones, variables ──

    #[test]
    fn el_uuid_offline_es_el_de_minecraft() {
        // Los mismos valores que da `UUID.nameUUIDFromBytes(("OfflinePlayer:" + nombre).getBytes(UTF_8))` en Java.
        assert_eq!(offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
        assert_eq!(offline_uuid("Player"), "a01e3843e5213998958af459800e4d11");
        assert_eq!(offline_uuid("Jose Pérez"), "b42f50dafe6d336cabe8ef41827b9f77");
        assert_eq!(offline_uuid("ñandú"), "02737426985d37edbc018468cfd2f4bf");
        // Versión 3 y variante RFC 4122.
        let uuid = offline_uuid("cualquiera");
        assert_eq!(uuid.len(), 32);
        assert_eq!(&uuid[12..13], "3");
        assert!(matches!(&uuid[16..17], "8" | "9" | "a" | "b"));
        let session = offline_session("Notch");
        assert_eq!((session.username.as_str(), session.uuid.as_str(), session.access_token.as_str(), session.user_type.as_str()), ("Notch", "b50ad385829d3141a2167e7d7539ba7f", "0", "legacy"));
    }

    #[test]
    fn quick_play_existe_desde_la_1_20() {
        for v in ["1.20", "1.20.1", "1.21.1", "1.21", "1.20.2-pre1", "23w14a", "24w05b", "99w01a", "26.1", "26.1.1", "2.0"] {
            assert!(supports_quick_play(v), "{v}");
        }
        for v in ["1.19.4", "1.19", "1.8.9", "1.0", "1.12.2", "22w46a", "20w14infinite", "b1.7.3", "a1.2.6", "rd-132211", "", "1.", "1.x", "abc", "23x14a", "1"] {
            assert!(!supports_quick_play(v), "{v}");
        }
    }

    #[test]
    fn las_variables_se_reemplazan_de_una_sola_pasada() {
        let map = [("${a}", "uno"), ("${b}", "${a}")];
        assert_eq!(substitute("x-${a}-${b}-y", &map), "x-uno-${a}-y"); // lo insertado no se vuelve a revisar
        assert_eq!(substitute("${desconocida} ${a}", &map), "${desconocida} uno");
        assert_eq!(substitute("sin variables", &map), "sin variables");
        assert_eq!(substitute("cierre ${a sin cerrar", &map), "cierre ${a sin cerrar");
        assert_eq!(substitute("$ { ${a}", &map), "$ { uno");
        assert_eq!(substitute("", &map), "");
    }

    #[test]
    fn la_fecha_en_utc() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00:00 UTC"); // año bisiesto
        assert_eq!(format_utc(1_700_000_000), "2023-11-14 22:13:20 UTC");
        assert_eq!(format_utc(1_709_164_799), "2024-02-28 23:59:59 UTC");
        assert_eq!(format_utc(1_709_164_800), "2024-02-29 00:00:00 UTC");
        assert_eq!(format_utc(-1), "1969-12-31 23:59:59 UTC");
        assert!(utc_now().ends_with(" UTC"));
    }

    // ── Classpath ──

    fn lib(name: &str, path: Option<&str>) -> MojangLibrary {
        let downloads = path.map(|p| MojangLibraryDownloads { artifact: Some(MojangArtifact { path: p.to_string(), ..MojangArtifact::default() }), classifiers: None });
        MojangLibrary { name: name.to_string(), downloads, ..MojangLibrary::default() }
    }

    fn touch(base: &Path, rel: &str) -> PathBuf {
        let path = base.join(rel.replace('/', &MAIN_SEPARATOR.to_string()));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"jar").unwrap();
        path
    }

    #[test]
    fn el_classpath_une_las_librerias_que_existen_sin_repetir_y_termina_con_el_cliente() {
        let paths = Paths::new(temp_dir("cp-basico"));
        let inst = instance("1.21.1");
        let dirs = LaunchDirs::new(&paths, &inst);
        let a = touch(&dirs.libraries_dir, "com/a/a/1.0/a-1.0.jar");
        let b = touch(&dirs.libraries_dir, "com/b/b/2.0/b-2.0.jar"); // se encuentra por el nombre de maven
        let client = touch(&dirs.versions_dir, "1.21.1.jar");

        let solo_mac = MojangLibrary {
            rules: Some(vec![MojangRule { action: "allow".to_string(), os: Some(MojangOsRule { name: Some("osx".to_string()), arch: None }) }]),
            ..lib("solo:mac:1", Some("solo/mac/1/mac-1.jar"))
        };
        touch(&dirs.libraries_dir, "solo/mac/1/mac-1.jar");
        let con_nativos = MojangLibrary { natives: Some(HashMap::from([("windows".to_string(), "natives-windows".to_string())])), ..lib("org.lwjgl:lwjgl:3.3.3", Some("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar")) };
        touch(&dirs.libraries_dir, "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar");

        let profile = ResolvedProfile {
            libraries: vec![
                lib("com.a:a:1.0", Some("com/a/a/1.0/a-1.0.jar")),
                lib("com.a:a:1.0", Some("com/a/a/1.0/a-1.0.jar")), // repetida
                lib("com.b:b:2.0", None),
                lib("com.falta:falta:1.0", Some("com/falta/falta/1.0/falta-1.0.jar")), // no existe en disco
                lib("", None),
                solo_mac,
                con_nativos,
            ],
            ..ResolvedProfile::default()
        };
        let classpath = build_classpath(&profile, &dirs, "1.21.1", &WINDOWS);
        let expected = [a.clone(), b.clone(), client.clone()].iter().map(|p| path_str(p)).collect::<Vec<_>>().join(";");
        assert_eq!(classpath, expected);
        // En Linux el separador es ":" y la librería de macOS tampoco entra.
        assert_eq!(build_classpath(&profile, &dirs, "1.21.1", &LINUX), expected.replace(';', ":"));

        // Sin cliente en disco, no se agrega.
        fs::remove_file(&client).unwrap();
        assert!(!build_classpath(&profile, &dirs, "1.21.1", &WINDOWS).contains("1.21.1.jar"));
    }

    #[test]
    fn forge_busca_primero_en_las_librerias_de_la_instancia() {
        let paths = Paths::new(temp_dir("cp-forge"));
        let mut inst = instance("1.20.1");
        inst.loader = ModLoader::Forge;
        let dirs = LaunchDirs::new(&paths, &inst);
        let extra = dirs.extra_lib_dir.clone().expect("Forge tiene carpeta de librerías propia");
        assert_eq!(extra, inst.instance_dir(&paths).join("libraries"));
        let en_instancia = touch(&extra, "net/forge/f/1/f-1.jar");
        touch(&dirs.libraries_dir, "net/forge/f/1/f-1.jar"); // la común queda en segundo lugar
        let solo_comun = touch(&dirs.libraries_dir, "com/x/x/1/x-1.jar");
        let profile = ResolvedProfile { libraries: vec![lib("net.forge:f:1", Some("net/forge/f/1/f-1.jar")), lib("com.x:x:1", Some("com/x/x/1/x-1.jar"))], ..ResolvedProfile::default() };
        let classpath = build_classpath(&profile, &dirs, "1.20.1", &LINUX);
        assert_eq!(classpath, format!("{}:{}", path_str(&en_instancia), path_str(&solo_comun)));

        // Vainilla y Fabric no tienen carpeta propia.
        assert!(LaunchDirs::new(&paths, &instance("1.21.1")).extra_lib_dir.is_none());
        inst.loader = ModLoader::NeoForge;
        assert!(LaunchDirs::new(&paths, &inst).extra_lib_dir.is_some());
        inst.loader = ModLoader::Fabric;
        assert!(LaunchDirs::new(&paths, &inst).extra_lib_dir.is_none());
    }

    // ── Argumentos del juego y de la JVM ──

    fn modern_profile() -> ResolvedProfile {
        let arguments: MojangArguments = serde_json::from_value(json!({
            "game": [
                "--username", "${auth_player_name}", "--version", "${version_name}", "--gameDir", "${game_directory}",
                "--assetsDir", "${assets_root}", "--assetIndex", "${assets_index_name}", "--uuid", "${auth_uuid}",
                "--accessToken", "${auth_access_token}", "--userType", "${user_type}", "--versionType", "${version_type}",
                {"rules": [{"action": "allow", "features": {"is_demo_user": true}}], "value": "--demo"},
                {"rules": [{"action": "allow", "features": {"has_custom_resolution": true}}], "value": ["--width", "${resolution_width}"]}
            ],
            "jvm": [
                {"rules": [{"action": "allow", "os": {"name": "osx"}}], "value": ["-XstartOnFirstThread"]},
                {"rules": [{"action": "allow", "os": {"name": "windows"}}], "value": "-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump"},
                {"rules": [{"action": "allow", "os": {"name": "linux"}}], "value": ["-Xss1M", "-Dlinux=${version_name}"]},
                "-Djava.library.path=${natives_directory}",
                "-Dminecraft.launcher.brand=${launcher_name}",
                "-Dminecraft.launcher.version=${launcher_version}",
                "-cp", "${classpath}"
            ]
        }))
        .unwrap();
        ResolvedProfile { arguments: Some(arguments), assets: "17".to_string(), main_class: "net.minecraft.client.main.Main".to_string(), ..ResolvedProfile::default() }
    }

    #[test]
    fn los_argumentos_del_juego_reemplazan_las_variables_e_ignoran_los_elementos_con_reglas() {
        let paths = Paths::new(temp_dir("args-juego"));
        let inst = instance("1.21.1");
        let dirs = LaunchDirs::new(&paths, &inst);
        let session = LaunchSession { username: "Notch".to_string(), uuid: "abc123".to_string(), access_token: "token-secreto".to_string(), user_type: "msa".to_string() };
        let args = build_game_args(&modern_profile(), &inst, &session, &dirs);
        assert_eq!(
            args,
            vec![
                "--username", "Notch", "--version", "1.21.1", "--gameDir", &path_str(&dirs.game_dir), "--assetsDir", &path_str(&dirs.assets_dir), "--assetIndex", "17",
                "--uuid", "abc123", "--accessToken", "token-secreto", "--userType", "msa", "--versionType", "Velin"
            ]
        );
    }

    #[test]
    fn las_versiones_viejas_usan_la_linea_minecraft_arguments() {
        let paths = Paths::new(temp_dir("args-viejo"));
        let inst = instance("1.12.2");
        let dirs = LaunchDirs::new(&paths, &inst);
        let profile = ResolvedProfile {
            minecraft_arguments: Some("--username ${auth_player_name}  --session ${auth_session} --uuid ${auth_uuid} --userProperties ${user_properties} --userType ${user_type}".to_string()),
            ..ResolvedProfile::default()
        };
        let mut session = offline_session("Jose Pérez");
        session.access_token = "0".to_string();
        let args = build_game_args(&profile, &inst, &session, &dirs);
        // El nombre con espacio sigue siendo UN argumento y no quedan argumentos vacíos por el doble espacio.
        assert_eq!(args, vec!["--username", "Jose Pérez", "--session", "0", "--uuid", &session.uuid, "--userProperties", "{}", "--userType", "legacy"]);
        // Sin nada de ninguno de los dos estilos.
        assert!(build_game_args(&ResolvedProfile::default(), &inst, &session, &dirs).is_empty());
    }

    #[test]
    fn los_argumentos_de_jvm_del_perfil_evaluan_las_reglas_del_sistema() {
        let paths = Paths::new(temp_dir("args-jvm"));
        let inst = instance("1.21.1");
        let dirs = LaunchDirs::new(&paths, &inst);
        let natives = path_str(&dirs.natives_dir);
        let windows = build_profile_jvm_args(&modern_profile(), &dirs, "1.21.1", "C:\\cp.jar", &WINDOWS);
        assert_eq!(
            windows,
            vec![
                "-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump".to_string(),
                format!("-Djava.library.path={natives}"),
                "-Dminecraft.launcher.brand=Velin".to_string(),
                format!("-Dminecraft.launcher.version={}", app_info::VERSION),
                "-cp".to_string(),
                "C:\\cp.jar".to_string()
            ]
        );
        let linux = build_profile_jvm_args(&modern_profile(), &dirs, "1.21.1", "/cp.jar", &LINUX);
        assert_eq!(&linux[..2], &["-Xss1M".to_string(), "-Dlinux=1.21.1".to_string()]);
        assert!(!linux.iter().any(|a| a.contains("HeapDump") || a == "-XstartOnFirstThread"));
        // Sin argumentos de JVM en el perfil (versiones viejas) no hay nada.
        assert!(build_profile_jvm_args(&ResolvedProfile::default(), &dirs, "1.12.2", "x", &WINDOWS).is_empty());
    }

    #[test]
    fn forge_usa_su_carpeta_de_librerias_y_el_separador_del_sistema() {
        let paths = Paths::new(temp_dir("args-jvm-forge"));
        let mut inst = instance("1.20.1");
        inst.loader = ModLoader::Forge;
        let dirs = LaunchDirs::new(&paths, &inst);
        let arguments: MojangArguments = serde_json::from_value(json!({
            "jvm": ["-p", "${library_directory}/cpw/bsl.jar${classpath_separator}${library_directory}/x.jar", "--add-modules", "ALL-MODULE-PATH",
                    {"value": "-Dsin.reglas=1"}, {"rules": "esto no es una lista", "value": "-Droto=1"}, 5]
        }))
        .unwrap();
        let profile = ResolvedProfile { arguments: Some(arguments), ..ResolvedProfile::default() };
        let extra = path_str(dirs.extra_lib_dir.as_ref().unwrap());
        let args = build_profile_jvm_args(&profile, &dirs, "1.20.1", "cp", &LINUX);
        assert_eq!(args, vec!["-p".to_string(), format!("{extra}/cpw/bsl.jar:{extra}/x.jar"), "--add-modules".to_string(), "ALL-MODULE-PATH".to_string(), "-Dsin.reglas=1".to_string()]);
    }

    #[test]
    fn el_ensamblado_agrega_nativos_y_classpath_solo_si_el_perfil_no_los_trae() {
        let natives = Path::new("/n");
        // Perfil moderno completo: no se duplica nada.
        let completo = assemble_jvm_args(strings(&["-Xmx1G"]), strings(&["-Djava.library.path=/otro", "-cp", "/c.jar"]), natives, "/cp");
        assert_eq!(completo, strings(&["-Xmx1G", "-Djava.library.path=/otro", "-cp", "/c.jar"]));
        // Perfil moderno sin -cp ni nativos (Forge define -p pero no -cp): se agregan.
        let parcial = assemble_jvm_args(strings(&["-Xmx1G"]), strings(&["-p", "x"]), natives, "/cp");
        assert_eq!(parcial, strings(&["-Xmx1G", "-p", "x", "-Djava.library.path=/n", "-cp", "/cp"]));
        // También se reconoce -classpath.
        let largo = assemble_jvm_args(Vec::new(), strings(&["-classpath", "/c.jar"]), natives, "/cp");
        assert_eq!(largo, strings(&["-classpath", "/c.jar", "-Djava.library.path=/n"]));
        // Versiones viejas (sin argumentos de perfil): siempre se agregan.
        let viejo = assemble_jvm_args(strings(&["-Xmx1G"]), Vec::new(), natives, "/cp");
        assert_eq!(viejo, strings(&["-Xmx1G", "-Djava.library.path=/n", "-cp", "/cp"]));
    }

    #[test]
    fn el_proxy_se_pasa_al_juego_solo_si_es_valido() {
        let mut settings = AppSettings::default();
        assert!(proxy_jvm_args(&settings).is_empty());
        settings.proxy_host = "  proxy.local ".to_string();
        settings.proxy_port = 8080;
        assert_eq!(
            proxy_jvm_args(&settings),
            strings(&["-Dhttp.proxyHost=proxy.local", "-Dhttp.proxyPort=8080", "-Dhttps.proxyHost=proxy.local", "-Dhttps.proxyPort=8080"])
        );
        settings.proxy_port = 70000;
        assert!(proxy_jvm_args(&settings).is_empty());
        settings.proxy_port = 0;
        assert!(proxy_jvm_args(&settings).is_empty());
    }

    // ── Opciones de lanzamiento ──

    fn options(inst: &Instance) -> (Vec<String>, Vec<String>) {
        let mut args = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        add_launch_option_args(&mut args, inst, &mut |text: &str| warnings.push(text.to_string()));
        (args, warnings)
    }

    #[test]
    fn ventana_y_pantalla_completa() {
        let mut inst = instance("1.21.1");
        assert_eq!(options(&inst), (Vec::new(), Vec::new()));
        inst.window_width = 854;
        inst.window_height = 480;
        assert_eq!(options(&inst).0, strings(&["--width", "854", "--height", "480"]));
        inst.window_height = 0; // la mitad no alcanza
        assert!(options(&inst).0.is_empty());
        inst.window_height = 480;
        inst.fullscreen = true; // pantalla completa gana
        assert_eq!(options(&inst).0, strings(&["--fullscreen"]));
    }

    #[test]
    fn entrar_directo_a_un_servidor() {
        let mut inst = instance("1.21.1");
        inst.join_server = " mc.ejemplo.com:25566 ".to_string();
        assert_eq!(options(&inst).0, strings(&["--quickPlayMultiplayer", "mc.ejemplo.com:25566"]));

        inst.mc_version = "1.19.4".to_string();
        assert_eq!(options(&inst).0, strings(&["--server", "mc.ejemplo.com", "--port", "25566"]));
        inst.join_server = "mc.ejemplo.com".to_string();
        assert_eq!(options(&inst).0, strings(&["--server", "mc.ejemplo.com", "--port", "25565"]));
        inst.join_server = "mc.ejemplo.com:".to_string(); // dos puntos sin puerto: se toma todo como el nombre
        assert_eq!(options(&inst).0, strings(&["--server", "mc.ejemplo.com:", "--port", "25565"]));
        inst.join_server = "a:b:c".to_string(); // IPv6 y parecidos: no se parte
        assert_eq!(options(&inst).0, strings(&["--server", "a:b:c", "--port", "25565"]));
    }

    #[test]
    fn entrar_directo_a_un_mundo_y_sus_avisos() {
        let mut inst = instance("1.21.1");
        inst.join_world = "Mi mundo".to_string();
        assert_eq!(options(&inst), (strings(&["--quickPlaySingleplayer", "Mi mundo"]), Vec::new()));

        inst.join_server = "mc.ejemplo.com".to_string();
        let (args, warnings) = options(&inst);
        assert_eq!(args, strings(&["--quickPlayMultiplayer", "mc.ejemplo.com"]));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("un servidor y un mundo"), "{warnings:?}");

        inst.join_server.clear();
        inst.mc_version = "1.19.4".to_string();
        let (args, warnings) = options(&inst);
        assert!(args.is_empty());
        assert!(warnings[0].contains("1.20 o más nuevo"), "{warnings:?}");
    }

    #[test]
    fn los_argumentos_extra_van_al_final_y_respetan_las_comillas() {
        let mut inst = instance("1.21.1");
        inst.fullscreen = true;
        inst.extra_game_args = "--foo \"a b\" --bar".to_string();
        assert_eq!(options(&inst).0, strings(&["--fullscreen", "--foo", "a b", "--bar"]));
    }

    // ── El camino completo, contra un servidor local ──

    struct Fixture {
        paths: Paths,
        launcher: Launcher,
        client: Vec<u8>,
        lib: Vec<u8>,
        fake_java: PathBuf,
    }

    fn fixture(tag: &str) -> Fixture {
        let client = b"cliente-de-minecraft".to_vec();
        let lib = b"jar-de-la-libreria".to_vec();
        let base = start_router(|base| {
            let manifest = json!({"latest": {"release": "1.21.1", "snapshot": "1.21.1"}, "versions": [{"id": "1.21.1", "type": "release", "url": format!("{base}/v/1.21.1.json")}]});
            let version = json!({
                "id": "1.21.1",
                "mainClass": "net.minecraft.client.main.Main",
                "assets": "17",
                "javaVersion": {"majorVersion": 21},
                "downloads": {"client": {"url": format!("{base}/client.jar"), "sha1": file_downloader::sha1_hex(b"cliente-de-minecraft").to_lowercase(), "size": 20}},
                "libraries": [{"name": "com.a:a:1.0", "downloads": {"artifact": {"path": "com/a/a/1.0/a-1.0.jar", "url": format!("{base}/libs/a.jar"), "sha1": file_downloader::sha1_hex(b"jar-de-la-libreria").to_lowercase(), "size": 18}}}],
                "assetIndex": {"id": "17", "url": format!("{base}/17.json")},
                "arguments": {
                    "game": ["--username", "${auth_player_name}", "--version", "${version_name}", "--gameDir", "${game_directory}", "--accessToken", "${auth_access_token}",
                             {"rules": [{"action": "allow", "features": {"is_demo_user": true}}], "value": "--demo"}],
                    "jvm": ["-Djava.library.path=${natives_directory}", "-Dminecraft.launcher.brand=${launcher_name}", "-cp", "${classpath}"]
                }
            });
            vec![
                ("/manifest.json".to_string(), 200, manifest.to_string().into_bytes()),
                ("/v/1.21.1.json".to_string(), 200, version.to_string().into_bytes()),
                ("/17.json".to_string(), 200, br#"{"objects":{}}"#.to_vec()),
                ("/client.jar".to_string(), 200, b"cliente-de-minecraft".to_vec()),
                ("/libs/a.jar".to_string(), 200, b"jar-de-la-libreria".to_vec()),
            ]
        });
        let paths = Paths::new(temp_dir(tag));
        let http = HttpClient::new();
        let downloader = MinecraftDownloader::new(http.clone(), paths.clone()).with_urls(&format!("{base}/manifest.json"), &base);
        let launcher = Launcher::with_parts(paths.clone(), downloader, JavaManager::new(http, paths.clone()));
        // Un "Java" de mentira (solo tiene que existir: no se ejecuta en estas pruebas).
        let fake_java = paths.base_dir().join("fakejdk").join("bin").join("java");
        fs::create_dir_all(fake_java.parent().unwrap()).unwrap();
        fs::write(&fake_java, b"no es java").unwrap();
        Fixture { paths, launcher, client, lib, fake_java }
    }

    fn test_settings() -> AppSettings {
        let mut settings = AppSettings::default();
        settings.use_optimized_flags = false;
        settings.global_jvm_args = "-Dglobal=1".to_string();
        settings
    }

    #[test]
    fn prepara_una_instancia_vainilla_de_punta_a_punta() {
        let fx = fixture("launch-vainilla");
        let mut inst = instance("1.21.1");
        inst.ram_mb = 3072;
        inst.java_path = path_str(&fx.fake_java);
        inst.window_width = 854;
        inst.window_height = 480;
        let session = offline_session("Notch");

        let progress: Mutex<Vec<f64>> = Mutex::new(Vec::new());
        let on_percent = |v: f64| progress.lock().unwrap().push(v);
        let silent = Reporter::silent();
        let reporter = Reporter { message: silent.message, percent: &on_percent, warning: silent.warning };
        let prepared = fx.launcher.prepare(&inst, &test_settings(), &session, &reporter, &CancelToken::new()).unwrap();

        let dirs = LaunchDirs::new(&fx.paths, &inst);
        assert_eq!(prepared.java_exe, fx.fake_java);
        assert_eq!(prepared.main_class, "net.minecraft.client.main.Main");
        assert!(prepared.warnings.is_empty(), "{:?}", prepared.warnings);
        assert_eq!(prepared.game_dir, dirs.game_dir);
        assert_eq!(prepared.log_path, dirs.instance_dir.join("velin-launch.log"));
        assert_eq!(prepared.description, "Lanzamiento de \"Mundo\" (Minecraft 1.21.1, Vanilla)");

        // Descargó el cliente y la librería.
        assert_eq!(fs::read(dirs.versions_dir.join("1.21.1.jar")).unwrap(), fx.client);
        let lib_path = dirs.libraries_dir.join("com").join("a").join("a").join("1.0").join("a-1.0.jar");
        assert_eq!(fs::read(&lib_path).unwrap(), fx.lib);

        // JVM: memoria sin optimizar, argumentos globales, los del perfil y UN solo -cp con la librería y el cliente.
        let sep = WINDOWS_OR_LINUX_SEP;
        assert_eq!(&prepared.jvm_args[..3], &strings(&["-Xms512M", "-Xmx3072M", "-Dfile.encoding=UTF-8"])[..]);
        assert!(prepared.jvm_args.contains(&"-Dglobal=1".to_string()));
        assert!(prepared.jvm_args.contains(&format!("-Djava.library.path={}", path_str(&dirs.natives_dir))));
        assert!(prepared.jvm_args.contains(&"-Dminecraft.launcher.brand=Velin".to_string()));
        assert_eq!(prepared.jvm_args.iter().filter(|a| *a == "-cp").count(), 1);
        let cp_index = prepared.jvm_args.iter().position(|a| a == "-cp").unwrap();
        assert_eq!(prepared.jvm_args[cp_index + 1], format!("{}{}{}", path_str(&lib_path), sep, path_str(&dirs.versions_dir.join("1.21.1.jar"))));

        // Juego: variables reemplazadas, la cuenta offline, la ventana y sin el --demo.
        assert_eq!(
            prepared.game_args,
            vec![
                "--username".to_string(), "Notch".to_string(), "--version".to_string(), "1.21.1".to_string(), "--gameDir".to_string(), path_str(&dirs.game_dir),
                "--accessToken".to_string(), "0".to_string(), "--width".to_string(), "854".to_string(), "--height".to_string(), "480".to_string()
            ]
        );
        // La línea completa: JVM, clase principal y juego.
        let all = prepared.command_args();
        assert_eq!(all.len(), prepared.jvm_args.len() + 1 + prepared.game_args.len());
        assert_eq!(all[prepared.jvm_args.len()], "net.minecraft.client.main.Main");

        // El avance va de menos a más y termina en 1.
        let seen = progress.lock().unwrap().clone();
        assert!(!seen.is_empty() && (seen.last().copied().unwrap() - 1.0).abs() < 1e-9, "{seen:?}");
        assert!(seen.iter().all(|p| (0.0..=1.0).contains(p)), "{seen:?}");

        // La segunda vez no hay nada que bajar y da lo mismo.
        let again = fx.launcher.prepare(&inst, &test_settings(), &session, &Reporter::silent(), &CancelToken::new()).unwrap();
        assert_eq!(again.command_args(), prepared.command_args());
    }

    #[cfg(windows)]
    const WINDOWS_OR_LINUX_SEP: &str = ";";
    #[cfg(not(windows))]
    const WINDOWS_OR_LINUX_SEP: &str = ":";

    #[test]
    fn con_un_jar_propio_no_se_baja_el_cliente_de_mojang() {
        let fx = fixture("launch-jar-propio");
        let mut inst = instance("1.21.1");
        inst.java_path = path_str(&fx.fake_java);
        inst.custom_jar = "mi-cliente.jar".to_string();
        fs::create_dir_all(inst.instance_dir(&fx.paths)).unwrap();
        fs::write(inst.instance_dir(&fx.paths).join("mi-cliente.jar"), b"mi-propio-cliente").unwrap();

        let prepared = fx.launcher.prepare(&inst, &test_settings(), &offline_session("Notch"), &Reporter::silent(), &CancelToken::new()).unwrap();
        let client_jar = inst.versions_dir(&fx.paths).join("1.21.1.jar");
        assert_eq!(fs::read(&client_jar).unwrap(), b"mi-propio-cliente", "el cliente de Mojang (20 bytes) no debe pisar al propio");
        let cp = prepared.jvm_args.iter().position(|a| a == "-cp").map(|i| prepared.jvm_args[i + 1].clone()).unwrap();
        assert!(cp.ends_with(&path_str(&client_jar)), "{cp}");

        // Si falta el .jar propio, el error es claro.
        fs::remove_file(inst.instance_dir(&fx.paths).join("mi-cliente.jar")).unwrap();
        let error = fx.launcher.prepare(&inst, &test_settings(), &offline_session("Notch"), &Reporter::silent(), &CancelToken::new()).unwrap_err();
        assert!(error.contains("No se encontró el .jar propio"), "{error}");
    }

    #[test]
    fn los_avisos_se_juntan_y_se_reenvian() {
        let fx = fixture("launch-avisos");
        let mut inst = instance("1.21.1");
        inst.join_world = "Mundo".to_string();
        // Un Java viejo de mentira para el aviso de versión: la carpeta se llama jdk-8 (Minecraft 1.21.1 pide Java 21).
        let viejo = fx.paths.base_dir().join("jdk-8").join("bin").join("java");
        fs::create_dir_all(viejo.parent().unwrap()).unwrap();
        fs::write(&viejo, b"x").unwrap();
        inst.java_path = path_str(&viejo);
        inst.java_runtime = "GraalVM".to_string();
        inst.join_server = "mc.ejemplo.com".to_string();

        let seen: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let on_warning = |text: &str| seen.lock().unwrap().push(text.to_string());
        let silent = Reporter::silent();
        let reporter = Reporter { message: silent.message, percent: silent.percent, warning: &on_warning };
        let prepared = fx.launcher.prepare(&inst, &test_settings(), &offline_session("Notch"), &reporter, &CancelToken::new()).unwrap();

        // Con Java propio elegido a mano no se menciona el opcional; sí el Java 8 para Minecraft 21 y el servidor + mundo.
        assert_eq!(prepared.warnings.len(), 2, "{:?}", prepared.warnings);
        assert!(prepared.warnings[0].contains("necesita Java 21") && prepared.warnings[0].contains("es el 8"), "{:?}", prepared.warnings);
        assert!(prepared.warnings[1].contains("un servidor y un mundo"), "{:?}", prepared.warnings);
        assert_eq!(*seen.lock().unwrap(), prepared.warnings);
    }

    #[test]
    fn los_errores_de_configuracion_son_claros_y_no_descargan_nada() {
        let fx = fixture("launch-errores");
        let session = offline_session("Notch");
        let run = |inst: &Instance| fx.launcher.prepare(inst, &test_settings(), &session, &Reporter::silent(), &CancelToken::new()).unwrap_err();

        let mut inst = instance("1.21.1");
        inst.loader = ModLoader::Fabric;
        inst.loader_version = None;
        inst.java_path = path_str(&fx.fake_java);
        let error = run(&inst);
        assert!(error.contains("usa Fabric") && error.contains("no tiene elegida una versión del loader"), "{error}");
        inst.loader = ModLoader::NeoForge;
        inst.loader_version = Some("   ".to_string());
        assert!(run(&inst).contains("usa NeoForge"));

        let mut sin_java = instance("1.21.1");
        sin_java.java_path = path_str(&fx.paths.base_dir().join("no-existe").join("java"));
        assert!(run(&sin_java).contains("El Java configurado para esta instancia no existe"));

        assert!(run(&instance("  ")).contains("no tiene versión de Minecraft"));

        // Cancelado de entrada.
        let cancel = CancelToken::new();
        cancel.cancel();
        let mut ok = instance("1.21.1");
        ok.java_path = path_str(&fx.fake_java);
        let cancelled = fx.launcher.prepare(&ok, &test_settings(), &session, &Reporter::silent(), &cancel).unwrap_err();
        assert_eq!(cancelled, file_downloader::CANCELLED);
        assert!(!fx.paths.libraries_dir().join("com").exists(), "cancelado: no debe haber bajado nada");
    }

    // ── El proceso (se lanza el propio binario de pruebas: funciona igual en Windows y Linux) ──

    fn read_log(log: &Path) -> String {
        launch_log::read_tail(log, 100_000)
    }

    #[test]
    fn un_proceso_que_termina_deja_su_salida_y_su_codigo_en_el_log() {
        let dir = temp_dir("proc-ok");
        let log_path = dir.join("velin-launch.log");
        let log = Arc::new(LaunchLog::create(&log_path).unwrap());
        log.line("[Velin] encabezado de prueba");
        let exe = std::env::current_exe().unwrap();
        // `--list` hace que el binario de pruebas imprima la lista de pruebas por stdout y termine con código 0.
        let mut game = start_process(&exe, &strings(&["--list"]), &dir, log).unwrap();
        assert!(game.id() > 0);
        assert_eq!(game.log_path(), log_path.as_path());
        assert_eq!(game.wait().unwrap(), 0);
        assert_eq!(game.wait().unwrap(), 0, "esperar de nuevo da el mismo código");
        assert_eq!(game.try_wait().unwrap(), Some(0));

        let text = read_log(&log_path);
        assert!(text.starts_with("[Velin] encabezado de prueba\n[Velin] Comando:\n"), "{text}");
        assert!(text.contains("[Velin] --- Salida del proceso ---"));
        assert!(text.contains("services::game_launcher::tests::un_proceso_que_termina_deja_su_salida_y_su_codigo_en_el_log: test"), "la salida del proceso debe estar en el log");
        assert_eq!(text.matches("--- El proceso terminó").count(), 1, "se escribe una sola vez");
        assert!(text.trim_end().ends_with("[Velin] --- El proceso terminó (código 0) ---"), "{text}");
    }

    #[test]
    fn un_codigo_de_salida_distinto_de_cero_queda_registrado() {
        let dir = temp_dir("proc-error");
        let log_path = dir.join("e.log");
        let log = Arc::new(LaunchLog::create(&log_path).unwrap());
        let mut game = start_process(&std::env::current_exe().unwrap(), &strings(&["--opcion-que-no-existe"]), &dir, log).unwrap();
        let code = game.wait().unwrap();
        assert_ne!(code, 0);
        assert!(read_log(&log_path).contains(&format!("(código {code})")));
    }

    /// No es una prueba de verdad: es el "proceso largo" que lanza `se_puede_cortar_un_proceso_en_marcha`. Está ignorada para que
    /// `cargo test` normal no se quede dormido.
    #[test]
    #[ignore]
    fn proceso_dormido_para_la_prueba_de_kill() {
        thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn se_puede_cortar_un_proceso_en_marcha() {
        let dir = temp_dir("proc-kill");
        let log_path = dir.join("k.log");
        let log = Arc::new(LaunchLog::create(&log_path).unwrap());
        let exe = std::env::current_exe().unwrap();
        let args = strings(&["--ignored", "--exact", "services::game_launcher::tests::proceso_dormido_para_la_prueba_de_kill", "--nocapture"]);
        let mut game = start_process(&exe, &args, &dir, log).unwrap();
        thread::sleep(Duration::from_millis(400));
        assert_eq!(game.try_wait().unwrap(), None, "debería seguir corriendo");
        game.kill().unwrap();
        let started = std::time::Instant::now();
        let code = game.wait().unwrap();
        assert!(started.elapsed() < Duration::from_secs(30), "kill debería cortar enseguida");
        assert_ne!(code, 0);
        assert!(read_log(&log_path).contains("--- El proceso terminó (código"));
        // Cortar de nuevo un proceso que ya terminó no falla.
        game.kill().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn en_windows_el_juego_arranca_con_la_prioridad_pedida() {
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetPriorityClass(process: *mut std::ffi::c_void) -> u32;
        }
        let exe = std::env::current_exe().unwrap();
        let args = strings(&["--ignored", "--exact", "services::game_launcher::tests::proceso_dormido_para_la_prueba_de_kill", "--nocapture"]);
        for (priority, expected) in [(ProcessPriority::Normal, 0x20u32), (ProcessPriority::AboveNormal, 0x8000), (ProcessPriority::High, 0x80)] {
            let dir = temp_dir("proc-prioridad");
            let log = Arc::new(LaunchLog::create(&dir.join("p.log")).unwrap());
            let mut game = start_process_with_priority(&exe, &args, &dir, log, priority).unwrap();
            // SAFETY: el handle es del proceso hijo, que sigue vivo (duerme hasta que se lo corta).
            let class = unsafe { GetPriorityClass(game.child.as_raw_handle()) };
            game.kill().unwrap();
            game.wait().unwrap();
            assert_eq!(class, expected, "{priority:?}");
        }
    }

    #[test]
    fn la_prioridad_sale_de_los_ajustes() {
        let fx = fixture("launch-prioridad");
        let mut inst = instance("1.21.1");
        inst.java_path = path_str(&fx.fake_java);
        let mut settings = test_settings();
        let prepare = |s: &AppSettings| fx.launcher.prepare(&inst, s, &offline_session("Notch"), &Reporter::silent(), &CancelToken::new()).unwrap().priority;
        assert_eq!(prepare(&settings), ProcessPriority::Normal);
        settings.game_priority = "above".to_string();
        assert_eq!(prepare(&settings), ProcessPriority::AboveNormal);
        settings.game_priority = "high".to_string();
        assert_eq!(prepare(&settings), ProcessPriority::High);
        settings.game_priority = "cualquier-cosa".to_string();
        assert_eq!(prepare(&settings), ProcessPriority::Normal);
    }

    #[test]
    fn si_no_se_puede_iniciar_el_proceso_hay_un_error_y_queda_en_el_log() {
        let dir = temp_dir("proc-falla");
        let log_path = dir.join("f.log");
        let log = Arc::new(LaunchLog::create(&log_path).unwrap());
        let falso = dir.join("no-existe").join("java");
        let error = match start_process(&falso, &strings(&["-version"]), &dir, log) {
            Ok(_) => panic!("no debería haber arrancado"),
            Err(e) => e,
        };
        assert!(error.contains("No se pudo iniciar Java"), "{error}");
        assert!(read_log(&log_path).contains("[Velin] No se pudo iniciar el proceso"));
    }

    #[test]
    fn el_lanzamiento_preparado_escribe_encabezado_avisos_y_comando_en_el_log() {
        let dir = temp_dir("proc-prepared");
        let prepared = PreparedLaunch {
            java_exe: std::env::current_exe().unwrap(),
            java: java_info::describe(&std::env::current_exe().unwrap()),
            jvm_args: strings(&["--list"]),
            main_class: String::new(),
            game_args: Vec::new(),
            game_dir: dir.clone(),
            log_path: dir.join("sub").join("velin-launch.log"),
            warnings: vec!["algo falló\ncon dos líneas".to_string()],
            description: "Lanzamiento de \"Prueba\" (Minecraft 1.21.1, Vanilla)".to_string(),
            priority: ProcessPriority::Normal,
        };
        // main_class vacío: igual se agrega como argumento; el binario de pruebas lo toma como un filtro y no corre nada. Lo que importa es el log.
        let mut game = prepared.start().unwrap();
        game.wait().unwrap();
        let text = read_log(&prepared.log_path);
        let mut lines = text.lines();
        let first = lines.next().unwrap();
        assert!(first.starts_with("[Velin] 20") && first.ends_with("UTC — Lanzamiento de \"Prueba\" (Minecraft 1.21.1, Vanilla)"), "{first}");
        assert_eq!(lines.next().unwrap(), "[Velin] ADVERTENCIA: algo falló con dos líneas");
        assert_eq!(lines.next().unwrap(), "[Velin] Comando:");
    }
}
