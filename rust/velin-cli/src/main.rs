//! `velin-cli`: Velin 2.0 desde la consola. Sirve para probar de punta a punta lo que ya hay en `velin-core` (instancias, cuentas,
//! descargas y el arranque de Minecraft) mientras las pantallas de la interfaz propia no estén listas.
//!
//! Usa la misma carpeta `data/` que la versión en C# (junto al ejecutable, o la que diga la variable `VELIN_BASE_DIR`), así que ve las
//! mismas instancias, cuentas y ajustes.

use std::io::Write;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Instant;

use velin_core::models::{Account, AppSettings, Instance, ModLoader};
use velin_core::services::account_manager::{default_after_adding, AccountManager};
use velin_core::services::cancel::CancelToken;
use velin_core::services::game_launcher::Launcher;
use velin_core::services::http::HttpClient;
use velin_core::services::instances;
use velin_core::services::launch_log;
use velin_core::services::loader_versions::LoaderVersionsApi;
use velin_core::services::microsoft_auth::MicrosoftAuth;
use velin_core::services::minecraft_downloader::{MinecraftDownloader, Reporter};
use velin_core::services::paths::Paths;
use velin_core::services::process_priority::ProcessPriority;
use velin_core::services::settings;
use velin_core::services::time_util;

const HELP: &str = "velin-cli: Velin 2.0 desde la consola

Instancias
  instancias                              Lista las instancias
  versiones [--todas]                     Versiones de Minecraft (--todas incluye snapshots)
  crear <nombre> <version-mc> [loader] [version-del-loader]
                                          loader: vanilla (por defecto), fabric, quilt, forge o neoforge.
                                          Si no se da la versión del loader se usa la más nueva.
  jugar <instancia> [--cuenta <id|nombre>] [--prioridad normal|superior|alta]
                                          Descarga lo que falte y arranca Minecraft. La prioridad (solo Windows) es
                                          la que le da el sistema al juego frente a otros programas; por defecto
                                          normal. Se puede dejar fija con "GamePriority" en settings.json.
  log <instancia> [lineas]                Últimas líneas del log del último lanzamiento (40 por defecto)

Cuentas
  cuentas                                 Lista las cuentas
  cuenta-offline <nombre>                 Agrega una cuenta offline
  cuenta-microsoft                        Inicia sesión con Microsoft (código de dispositivo)
  cuenta-predeterminada <id|nombre>       Elige la cuenta que se usa por defecto
  cuenta-borrar <id|nombre>               Borra una cuenta

Los datos están en la carpeta data/ junto al ejecutable (o en la que indique la variable VELIN_BASE_DIR),
la misma que usa Velin 1.x. Si se ven mal los acentos en la consola, probá con: chcp 65001";

fn main() {
    set_utf8_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(message) = run(&args) {
        eprintln!("Error: {message}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn set_utf8_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleOutputCP(code_page: u32) -> i32;
    }
    // SAFETY: función simple de kernel32 que solo recibe un número.
    unsafe {
        SetConsoleOutputCP(65001);
    }
}

#[cfg(not(windows))]
fn set_utf8_console() {}

fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map(|s| s.as_str()).unwrap_or("ayuda");
    let rest = if args.is_empty() { &args[..] } else { &args[1..] };
    match command {
        "ayuda" | "help" | "-h" | "--help" | "/?" => {
            println!("{HELP}");
            Ok(())
        }
        "instancias" => cmd_instances(),
        "versiones" => cmd_versions(rest),
        "crear" => cmd_create(rest),
        "jugar" => cmd_play(rest),
        "log" => cmd_log(rest),
        "cuentas" => cmd_accounts(),
        "cuenta-offline" => cmd_offline_account(rest),
        "cuenta-microsoft" => cmd_microsoft_account(),
        "cuenta-predeterminada" => cmd_default_account(rest),
        "cuenta-borrar" => cmd_remove_account(rest),
        other => Err(format!("No conozco el comando \"{other}\". Probá con: velin-cli ayuda")),
    }
}

// ───────────────────────────── Piezas puras (con pruebas) ─────────────────────────────

/// La instancia por nombre: primero exacto y, si no, sin importar mayúsculas.
fn find_instance<'a>(list: &'a [Instance], name: &str) -> Option<&'a Instance> {
    let name = name.trim();
    list.iter().find(|i| i.name == name).or_else(|| list.iter().find(|i| i.name.eq_ignore_ascii_case(name)))
}

/// La cuenta por id (entero o el principio, de 4 letras en adelante) o por nombre de usuario.
fn pick_account<'a>(accounts: &'a [Account], text: &str) -> Option<&'a Account> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    accounts
        .iter()
        .find(|a| a.id == text)
        .or_else(|| if text.len() >= 4 { accounts.iter().find(|a| a.id.starts_with(text)) } else { None })
        .or_else(|| accounts.iter().find(|a| a.username.eq_ignore_ascii_case(text)))
}

/// Lo que se pide en `jugar`.
#[derive(Debug, PartialEq, Eq)]
struct PlayArgs {
    instance: String,
    account: Option<String>,
    priority: Option<ProcessPriority>,
}

/// `jugar <instancia> [--cuenta <x>] [--prioridad <p>]`.
fn parse_play_args(args: &[String]) -> Result<PlayArgs, String> {
    let mut instance: Option<String> = None;
    let mut account: Option<String> = None;
    let mut priority: Option<ProcessPriority> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--cuenta" || arg == "--prioridad" {
            i += 1;
            let value = args.get(i).ok_or_else(|| format!("Falta el valor de {arg}."))?;
            if arg == "--cuenta" {
                account = Some(value.clone());
            } else {
                priority = Some(ProcessPriority::parse(value).ok_or_else(|| format!("No conozco la prioridad \"{value}\". Opciones: normal, superior, alta."))?);
            }
        } else if instance.is_none() {
            instance = Some(arg.to_string());
        } else {
            return Err(format!("Sobra el argumento \"{arg}\". Si el nombre de la instancia tiene espacios, ponelo entre comillas."));
        }
        i += 1;
    }
    match instance {
        Some(instance) => Ok(PlayArgs { instance, account, priority }),
        None => Err("Uso: velin-cli jugar <instancia> [--cuenta <id|nombre>] [--prioridad normal|superior|alta]".to_string()),
    }
}

// ───────────────────────────── Comandos ─────────────────────────────

struct Ctx {
    paths: Paths,
    settings: AppSettings,
}

fn context() -> Result<Ctx, String> {
    let paths = Paths::from_env();
    paths.ensure_all().map_err(|e| format!("No se pudieron crear las carpetas de datos en {}: {e}", paths.base_dir().display()))?;
    let settings = settings::load(&paths);
    Ok(Ctx { paths, settings })
}

fn cmd_instances() -> Result<(), String> {
    let ctx = context()?;
    let list = instances::load_all(&ctx.paths);
    if list.is_empty() {
        println!("No hay instancias todavía. Creá una con: velin-cli crear <nombre> <version-mc>");
    }
    for instance in &list {
        println!("{}", instance.list_card().replace('\n', "   "));
    }
    Ok(())
}

fn cmd_versions(args: &[String]) -> Result<(), String> {
    let all = args.iter().any(|a| a == "--todas");
    let ctx = context()?;
    let downloader = MinecraftDownloader::new(HttpClient::from_settings(&ctx.settings), ctx.paths.clone());
    let manifest = downloader.get_manifest()?;
    if let Some(latest) = &manifest.latest {
        println!("Última versión: {}   (último snapshot: {})", latest.release, latest.snapshot);
    }
    for version in manifest.versions.iter().filter(|v| all || v.kind == "release") {
        println!("{}", version.id);
    }
    Ok(())
}

fn cmd_create(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("Uso: velin-cli crear <nombre> <version-mc> [vanilla|fabric|quilt|forge|neoforge] [version-del-loader]".to_string());
    }
    let name = args[0].trim().to_string();
    if !instances::is_valid_name(&name) {
        return Err(format!("\"{name}\" no sirve como nombre (no puede estar vacío, terminar en punto ni tener / \\ : * ? \" < > |)."));
    }
    let mc_version = args[1].trim().to_string();
    let loader = match args.get(2) {
        Some(text) => ModLoader::from_name(text).ok_or_else(|| format!("No conozco el loader \"{text}\". Opciones: vanilla, fabric, quilt, forge, neoforge."))?,
        None => ModLoader::Vanilla,
    };

    let ctx = context()?;
    if instances::exists(&ctx.paths, &name) {
        return Err(format!("Ya existe una instancia llamada \"{name}\"."));
    }
    let client = HttpClient::from_settings(&ctx.settings);

    let manifest = MinecraftDownloader::new(client.clone(), ctx.paths.clone()).get_manifest()?;
    if !manifest.versions.iter().any(|v| v.id == mc_version) {
        return Err(format!("Minecraft {mc_version} no existe. Mirá las versiones con: velin-cli versiones"));
    }

    let loader_version = if loader == ModLoader::Vanilla {
        None
    } else if let Some(given) = args.get(3) {
        Some(given.trim().to_string())
    } else {
        let api = LoaderVersionsApi::new(client);
        let versions = match loader {
            ModLoader::Fabric => api.fabric(&mc_version)?,
            ModLoader::Quilt => api.quilt(&mc_version)?,
            ModLoader::Forge => api.forge(&mc_version)?,
            _ => api.neoforge(&mc_version)?,
        };
        match versions.first() {
            Some(newest) => Some(newest.clone()),
            None => return Err(format!("No hay versiones de {} para Minecraft {mc_version}.", loader.name())),
        }
    };

    let instance = Instance {
        name: name.clone(),
        mc_version: mc_version.clone(),
        loader,
        loader_version: loader_version.clone(),
        ram_mb: ctx.settings.default_ram_mb,
        username: ctx.settings.default_username.clone(),
        ..Instance::default()
    };
    instance.save(&ctx.paths).map_err(|e| format!("No se pudo guardar la instancia: {e}"))?;
    println!("Instancia \"{name}\" creada: Minecraft {mc_version}, {}{}.", loader.name(), loader_version.map(|v| format!(" {v}")).unwrap_or_default());
    println!("Para jugar: velin-cli jugar \"{name}\"");
    Ok(())
}

fn cmd_accounts() -> Result<(), String> {
    let ctx = context()?;
    let accounts = AccountManager::new(ctx.paths.clone()).load_all();
    if accounts.is_empty() {
        println!("No hay cuentas. Se juega offline con el nombre de la instancia. Para agregar una: cuenta-offline <nombre> o cuenta-microsoft");
    }
    for account in &accounts {
        let mark = if account.id == ctx.settings.default_account_id { "  (predeterminada)" } else { "" };
        println!("{}  {}{}", account.id, account.display(), mark);
    }
    Ok(())
}

/// Decide (con la regla del núcleo) si la cuenta recién agregada pasa a ser la predeterminada, y lo guarda.
fn update_default_account(ctx: &Ctx, manager: &AccountManager, added: &Account) -> Result<(), String> {
    let all = manager.load_all();
    if let Some(id) = default_after_adding(&ctx.settings.default_account_id, &all, added) {
        let mut settings = ctx.settings.clone();
        settings.default_account_id = id;
        settings::save(&ctx.paths, &settings).map_err(|e| format!("No se pudieron guardar los ajustes: {e}"))?;
        println!("Quedó como cuenta predeterminada.");
    }
    Ok(())
}

fn cmd_offline_account(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or_else(|| "Uso: velin-cli cuenta-offline <nombre>".to_string())?;
    let ctx = context()?;
    let manager = AccountManager::new(ctx.paths.clone());
    let account = manager.add_offline(name)?;
    println!("Cuenta offline agregada: {} ({})", account.display(), account.id);
    update_default_account(&ctx, &manager, &account)
}

fn cmd_microsoft_account() -> Result<(), String> {
    let ctx = context()?;
    let auth = MicrosoftAuth::new(HttpClient::from_settings(&ctx.settings), &MicrosoftAuth::resolve_client_id(&ctx.settings.microsoft_client_id));
    let info = auth.start_device_flow()?;
    println!("\nPara iniciar sesión:");
    println!("  1. Abrí  {}", info.verification_uri);
    println!("  2. Escribí el código  {}", info.user_code);
    println!("\n(Se intenta abrir el navegador solo.) Esperando que termines el inicio de sesión...");
    open_in_browser(&info.verification_uri);

    let result = auth.complete_device_flow(&info, &CancelToken::new())?;
    let manager = AccountManager::new(ctx.paths.clone());
    let account = manager.add_or_update_microsoft(&result)?;
    println!("\nListo: {} ({})", account.display(), account.id);
    update_default_account(&ctx, &manager, &account)
}

fn cmd_default_account(args: &[String]) -> Result<(), String> {
    let text = args.first().ok_or_else(|| "Uso: velin-cli cuenta-predeterminada <id|nombre>".to_string())?;
    let ctx = context()?;
    let accounts = AccountManager::new(ctx.paths.clone()).load_all();
    let account = pick_account(&accounts, text).ok_or_else(|| format!("No hay ninguna cuenta \"{text}\". Mirá las que hay con: velin-cli cuentas"))?;
    let mut settings = ctx.settings.clone();
    settings.default_account_id = account.id.clone();
    settings::save(&ctx.paths, &settings).map_err(|e| format!("No se pudieron guardar los ajustes: {e}"))?;
    println!("Cuenta predeterminada: {}", account.display());
    Ok(())
}

fn cmd_remove_account(args: &[String]) -> Result<(), String> {
    let text = args.first().ok_or_else(|| "Uso: velin-cli cuenta-borrar <id|nombre>".to_string())?;
    let ctx = context()?;
    let manager = AccountManager::new(ctx.paths.clone());
    let accounts = manager.load_all();
    let account = pick_account(&accounts, text).ok_or_else(|| format!("No hay ninguna cuenta \"{text}\"."))?;
    manager.remove(&account.id)?;
    if ctx.settings.default_account_id == account.id {
        let mut settings = ctx.settings.clone();
        settings.default_account_id = String::new();
        settings::save(&ctx.paths, &settings).map_err(|e| format!("No se pudieron guardar los ajustes: {e}"))?;
    }
    println!("Cuenta borrada: {}", account.display());
    Ok(())
}

fn cmd_log(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or_else(|| "Uso: velin-cli log <instancia> [lineas]".to_string())?;
    let lines = args.get(1).and_then(|t| t.parse::<usize>().ok()).unwrap_or(40);
    let ctx = context()?;
    let list = instances::load_all(&ctx.paths);
    let instance = find_instance(&list, name).ok_or_else(|| format!("No existe la instancia \"{name}\"."))?;
    let path = velin_core::services::game_launcher::log_path_for(&ctx.paths, instance);
    let text = launch_log::read_tail(&path, lines);
    if text.is_empty() {
        println!("Todavía no hay log de esta instancia ({}).", path.display());
    } else {
        println!("{text}");
    }
    Ok(())
}

fn cmd_play(args: &[String]) -> Result<(), String> {
    let play = parse_play_args(args)?;
    let (name, account_arg) = (play.instance, play.account);
    let mut ctx = context()?;
    if let Some(priority) = play.priority {
        ctx.settings.game_priority = priority.setting_name().to_string(); // solo para este lanzamiento: no se guarda
    }
    let list = instances::load_all(&ctx.paths);
    let mut instance =
        find_instance(&list, &name).cloned().ok_or_else(|| format!("No existe la instancia \"{name}\". Mirá las que hay con: velin-cli instancias"))?;

    let manager = AccountManager::new(ctx.paths.clone());
    let account = match &account_arg {
        Some(text) => {
            let accounts = manager.load_all();
            Some(pick_account(&accounts, text).cloned().ok_or_else(|| format!("No hay ninguna cuenta \"{text}\". Mirá las que hay con: velin-cli cuentas"))?)
        }
        None => manager.resolve(&instance, &ctx.settings),
    };
    match &account {
        Some(a) => println!("Cuenta: {}", a.display()),
        None => println!("Cuenta: {} (offline, sin cuenta guardada)", instance.username),
    }
    let auth = MicrosoftAuth::new(HttpClient::from_settings(&ctx.settings), &MicrosoftAuth::resolve_client_id(&ctx.settings.microsoft_client_id));
    let session = manager.session_for(account.as_ref(), &instance, &auth, time_util::now_unix())?;

    let launcher = Launcher::new(ctx.paths.clone(), &ctx.settings);
    let last_percent = AtomicI32::new(-1);
    let message = |text: &str| println!("\r{text}                    ");
    let percent = |value: f64| {
        let p = (value * 100.0).round() as i32;
        if last_percent.swap(p, Ordering::SeqCst) != p {
            print!("\r  {p}%   ");
            let _ = std::io::stdout().flush();
        }
    };
    let warning = |text: &str| println!("\r¡Atención! {text}");
    let reporter = Reporter { message: &message, percent: &percent, warning: &warning };

    let started = Instant::now();
    let started_unix = time_util::now_unix();
    let mut game = launcher.launch(&instance, &ctx.settings, &session, &reporter, &CancelToken::new())?;
    println!("\nMinecraft arrancó (proceso {}). Log: {}", game.id(), game.log_path().display());

    let code = game.wait().map_err(|e| format!("No se pudo esperar a que termine el juego: {e}"))?;
    println!("Minecraft terminó (código {code}).");

    instance.last_played_utc = Some(time_util::unix_to_iso(started_unix));
    instance.total_play_seconds += started.elapsed().as_secs() as i64;
    let _ = instance.save(&ctx.paths);

    if code != 0 {
        println!("\n--- Últimas líneas del log ---\n{}", launch_log::read_tail(game.log_path(), 40));
    }
    Ok(())
}

/// Abre una dirección en el navegador (si no se puede, no pasa nada: el usuario la tiene escrita en pantalla).
fn open_in_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let _ = url;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn instance(name: &str) -> Instance {
        Instance { name: name.to_string(), ..Instance::default() }
    }

    fn account(id: &str, username: &str) -> Account {
        Account { id: id.to_string(), username: username.to_string(), ..Account::default() }
    }

    #[test]
    fn la_instancia_se_busca_exacta_o_sin_mayusculas() {
        let list = vec![instance("Mundo"), instance("mundo"), instance("Otra")];
        assert_eq!(find_instance(&list, "mundo").unwrap().name, "mundo"); // el exacto gana
        assert_eq!(find_instance(&list, " Mundo ").unwrap().name, "Mundo");
        assert_eq!(find_instance(&list, "OTRA").unwrap().name, "Otra");
        assert!(find_instance(&list, "nada").is_none());
        assert!(find_instance(&[], "x").is_none());
    }

    #[test]
    fn la_cuenta_se_busca_por_id_completo_prefijo_o_nombre() {
        let accounts = vec![account("abcdef123456", "Notch"), account("abc999", "Otra"), account("ff00ff00", "Jeb")];
        assert_eq!(pick_account(&accounts, "abcdef123456").unwrap().username, "Notch");
        assert_eq!(pick_account(&accounts, "abcdef").unwrap().username, "Notch");
        assert_eq!(pick_account(&accounts, "ff00").unwrap().username, "Jeb");
        assert_eq!(pick_account(&accounts, "abc999").unwrap().username, "Otra");
        assert_eq!(pick_account(&accounts, "jeb").unwrap().username, "Jeb");
        assert!(pick_account(&accounts, "abc").is_none()); // un prefijo de menos de 4 letras no alcanza
        assert!(pick_account(&accounts, "").is_none());
        assert!(pick_account(&accounts, "nadie").is_none());
    }

    #[test]
    fn los_argumentos_de_jugar() {
        let solo = |name: &str| PlayArgs { instance: name.to_string(), account: None, priority: None };
        assert_eq!(parse_play_args(&strings(&["Mundo"])), Ok(solo("Mundo")));
        assert_eq!(
            parse_play_args(&strings(&["Mundo", "--cuenta", "Notch"])),
            Ok(PlayArgs { instance: "Mundo".to_string(), account: Some("Notch".to_string()), priority: None })
        );
        assert_eq!(
            parse_play_args(&strings(&["--prioridad", "alta", "--cuenta", "Notch", "Mundo"])),
            Ok(PlayArgs { instance: "Mundo".to_string(), account: Some("Notch".to_string()), priority: Some(ProcessPriority::High) })
        );
        assert_eq!(parse_play_args(&strings(&["Mundo", "--prioridad", "superior"])).unwrap().priority, Some(ProcessPriority::AboveNormal));
        assert!(parse_play_args(&[]).unwrap_err().contains("Uso:"));
        assert!(parse_play_args(&strings(&["--cuenta", "x"])).unwrap_err().contains("Uso:"));
        assert!(parse_play_args(&strings(&["Mundo", "--cuenta"])).unwrap_err().contains("Falta el valor de --cuenta"));
        assert!(parse_play_args(&strings(&["Mundo", "--prioridad"])).unwrap_err().contains("Falta el valor de --prioridad"));
        assert!(parse_play_args(&strings(&["Mundo", "--prioridad", "tiempo-real"])).unwrap_err().contains("No conozco la prioridad"));
        assert!(parse_play_args(&strings(&["Mi", "mundo"])).unwrap_err().contains("comillas"));
    }

    #[test]
    fn un_comando_desconocido_dice_como_pedir_ayuda() {
        assert!(run(&strings(&["bailar"])).unwrap_err().contains("velin-cli ayuda"));
        assert!(run(&strings(&["ayuda"])).is_ok());
        assert!(run(&[]).is_ok());
    }
}
