// Sin ventana de consola en la versión release (Windows).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use proto_propio::screen::{Action, MainEvent, MainScreen, MenuAction, Texts, MENU, WINDOW_HEIGHT, WINDOW_WIDTH};
use proto_propio::accounts_screen::{AccountsEvent, AccountsScreen, ACCOUNTS_SIZE};
use proto_propio::launcher_import_screen::{LauncherImportEvent, LauncherImportScreen, LAUNCHER_IMPORT_SIZE};
use proto_propio::info_screen::{InfoEvent, InfoScreen, INFO_SIZE};
use proto_propio::vault_screen::{VaultEvent, VaultScreen, VAULT_SIZE};
use proto_propio::launch_options_screen::{LaunchOptionsEvent, LaunchOptionsScreen, LAUNCH_SIZE};
use proto_propio::mods_screen::{ModsEvent, ModsScreen, MODS_SIZE};
use proto_propio::backups_screen::{BackupsEvent, BackupsScreen, BACKUPS_SIZE};
use proto_propio::content_screen::{ContentEvent, ContentScreen, CONTENT_SIZE};
use proto_propio::details_screen::{DetailsEvent, DetailsScreen, ImageSlot, DETAILS_SIZE};
use proto_propio::version_screen::{VersionEvent, VersionScreen, VERSIONS_SIZE};
use velin_core::services::mod_browser::{self, SearchPage, SearchRequest, VersionChoice};
use velin_core::services::mod_installer::{self, CurseForge, Modrinth, UpdateInfo};
use velin_core::services::launcher_import::{self, ImportCandidate};
use velin_core::services::{app_info, backups, content_installer, modpack_installer, shortcut, update_check, vault};
use velin_core::services::project_details::{self, ProjectDetails};
use velin_core::services::mods;
use proto_propio::dialogs::{DialogEvent, DialogScreen};
use proto_propio::settings_screen::{SettingsEvent, SettingsScreen, SETTINGS_HEIGHT};
use velin_core::services::sound::{self, ClickPlayer};
use velin_core::models::content::{ContentProject, ContentSource, ContentType};
use velin_core::models::{Account, AppSettings, Instance, ThemeDefinition};
use velin_core::services::account_manager::{default_after_adding, AccountManager};
use velin_core::services::cancel::CancelToken;
use velin_core::services::game_launcher::Launcher;
use velin_core::services::http::HttpClient;
use velin_core::services::language::{self, LanguageInfo, Localization};
use velin_core::services::microsoft_auth::{DeviceCodeInfo, MicrosoftAuth, MicrosoftAuthResult};
use velin_core::services::loader_versions::LoaderVersionsApi;
use velin_core::services::minecraft_downloader::{MinecraftDownloader, Reporter};
use velin_core::services::paths::Paths;
use velin_core::services::{file_downloader, font_choices, instance_view, instances, settings, themes, time_util};
use velin_ui::{Canvas, Clipboard, Color, Key, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, UiFonts, UiTheme};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
#[cfg(windows)]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{CursorIcon, Icon, Window, WindowId};
#[cfg(windows)]
use winit::platform::windows::WindowAttributesExtWindows;

/// Colores del tema (los mismos .json que usa la versión en C#) pasados al formato de la interfaz propia.
fn ui_theme(theme: &ThemeDefinition) -> UiTheme {
    let default = UiTheme::default();
    let c = |hex: &str, fallback: Color| Color::from_hex(hex).unwrap_or(fallback);
    UiTheme {
        radius: theme.corner_radius,
        glow: theme.glow,
        bg: c(&theme.bg_dark, default.bg),
        bg_light: c(&theme.bg_light, default.bg_light),
        panel: c(&theme.control_bg, default.panel),
        text: c(&theme.control_text, default.text),
        accent: c(&theme.accent, default.accent),
        accent_text: c(&theme.button_text_on_accent, default.accent_text),
        input_bg: c(&theme.input_bg, default.input_bg),
        input_text: c(&theme.input_text, default.input_text),
        button_top: c(&theme.button_gradient_top, default.button_top),
        button_bottom: c(&theme.button_gradient_bottom, default.button_bottom),
        title_bar_bg: c(&theme.title_bar_bg, default.title_bar_bg),
        title_bar_text: c(&theme.title_bar_text, default.title_bar_text),
        progress: c(&theme.progress_bar_color, default.progress),
    }
}

/// Devuelve la memoria que el proceso no está usando en este momento a Windows (como hace el `MemoryTrimmer` de la versión en C#).
/// El consumo real no cambia: solo se baja el "conjunto de trabajo" que muestra el Administrador de tareas cuando la ventana está quieta.
#[cfg(windows)]
fn trim_memory() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessWorkingSetSize(process: isize, minimum: usize, maximum: usize) -> i32;
    }
    // (SIZE_T)-1 en los dos valores = "sacá de la memoria todo lo que no se esté usando".
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
fn trim_memory() {}

fn load_fonts(paths: &Paths, text: &mut TextEngine) -> UiFonts {
    let assets = paths.base_dir().join("Assets");
    // La fuente principal es la medieval de Velin (viene en Assets, igual que en la versión en C#).
    let medieval = std::fs::read(assets.join("MedievalSharp.ttf")).ok().and_then(|b| text.add_font(b).ok());
    // La fuente "normal" para los textos chicos y las cajas es Open Sans recortada a alfabeto latino y cirílico (45 KB). No se usa una del
    // sistema (Segoe UI): `fontdue` procesa TODAS las letras de la fuente al cargarla y la de Windows hacía subir el arranque a ~25 MB.
    let plain = std::fs::read(assets.join("OpenSans-Latin.ttf")).ok().and_then(|b| text.add_font(b).ok());

    match (medieval, plain) {
        (Some(ui), Some(plain)) => UiFonts { ui, plain },
        (Some(ui), None) => UiFonts { ui, plain: ui },
        (None, Some(plain)) => UiFonts { ui: plain, plain },
        (None, None) => {
            eprintln!("No se encontró ninguna fuente (faltan Assets\\MedievalSharp.ttf y Assets\\OpenSans-Latin.ttf).");
            std::process::exit(1);
        }
    }
}

/// El portapapeles del sistema. Se abre la primera vez que se usa (no gasta nada hasta entonces).
#[derive(Default)]
struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
    tried: bool,
}

impl SystemClipboard {
    fn get(&mut self) -> Option<&mut arboard::Clipboard> {
        if !self.tried {
            self.tried = true;
            self.inner = arboard::Clipboard::new().ok();
        }
        self.inner.as_mut()
    }
}

impl Clipboard for SystemClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.get()?.get_text().ok()
    }

    fn set_text(&mut self, text: &str) {
        if let Some(clipboard) = self.get() {
            let _ = clipboard.set_text(text.to_string());
        }
    }
}

/// Traduce una tecla de winit a las que entiende la interfaz propia.
fn translate_key(event: &KeyEvent, mods: Modifiers) -> Option<Key> {
    use winit::keyboard::{Key as WKey, NamedKey};
    match &event.logical_key {
        WKey::Named(named) => match named {
            NamedKey::ArrowLeft => return Some(Key::Left),
            NamedKey::ArrowRight => return Some(Key::Right),
            NamedKey::ArrowUp => return Some(Key::Up),
            NamedKey::ArrowDown => return Some(Key::Down),
            NamedKey::Home => return Some(Key::Home),
            NamedKey::End => return Some(Key::End),
            NamedKey::Backspace => return Some(Key::Backspace),
            NamedKey::Delete => return Some(Key::Delete),
            NamedKey::Enter => return Some(Key::Enter),
            NamedKey::Escape => return Some(Key::Escape),
            NamedKey::Tab => return Some(Key::Tab),
            _ => {}
        },
        // Ctrl + letra = atajo (Ctrl+A, C, X, V). Ctrl + Alt no lo es: es AltGr, que en un teclado español escribe la @, la barra, etc.
        WKey::Character(s) if mods.is_shortcut() => return Some(Key::Char(s.as_str().to_lowercase())),
        _ => {}
    }
    // Texto ya compuesto por el sistema (acentos, teclas muertas...), sin caracteres de control.
    let text = event.text.as_ref()?;
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    if clean.is_empty() {
        None
    } else {
        Some(Key::Char(clean))
    }
}

const BLINK: Duration = Duration::from_millis(530);
const IDLE_TRIM: Duration = Duration::from_secs(2);

/// Para avisarle a la ventana desde otro hilo (cada hilo se lleva su propia copia).
struct Notifier(Mutex<EventLoopProxy<UserEvent>>);

impl Notifier {
    fn send(&self, event: UserEvent) {
        if let Ok(proxy) = self.0.lock() {
            let _ = proxy.send_event(event);
        }
    }
}

/// Lo que los hilos de fondo (el que prepara y lanza el juego) le cuentan a la ventana.
/// Lo que estaba esperando una copia de seguridad automática.
#[derive(Clone, Debug)]
enum AfterBackup {
    DeleteInstance(String),
    ChangeVersion { instance: String, mc: String, loader: String, loader_version: Option<String> },
    ApplyModUpdates,
    UpdateModpack { instance: String, choice: VersionChoice },
}

enum UserEvent {
    Message(String),
    Percent(f32),
    Warning(String),
    /// El juego arrancó (número de proceso).
    Started(u32),
    /// Algo falló al preparar o arrancar (o se canceló).
    Failed(String),
    /// El juego se cerró.
    Exited { code: i32, log: PathBuf },
    /// Llegó la lista de versiones de Minecraft (id y tipo) para "Nueva instancia".
    Manifest(Result<Vec<(String, String)>, String>),
    /// Llegaron las versiones de un loader para una versión de Minecraft (vacía si no hay o falló).
    LoaderVersions { mc: String, loader: String, versions: Vec<String> },
    /// Microsoft mandó el código para iniciar sesión (o falló al pedirlo).
    DeviceCode(Result<DeviceCodeInfo, String>),
    /// Terminó el inicio de sesión de Microsoft (o se canceló / falló).
    MicrosoftLogin(Result<MicrosoftAuthResult, String>),
    /// Terminó de duplicarse una instancia (nombre de la copia).
    Duplicated(Result<String, String>),
    /// Se cerró el diálogo de elegir sonido (`None` = se canceló).
    SoundChosen(Option<String>),
    /// Llegaron los resultados de la búsqueda de mods.
    ModSearchDone(Result<(usize, SearchPage), String>),
    /// Llegaron las categorías de una fuente.
    ModCategories(Result<Vec<(String, String)>, String>),
    /// Llegaron las versiones de un mod para elegir.
    ModVersions(Result<(ContentProject, Vec<VersionChoice>), String>),
    /// Terminó una copia o una restauración: el aviso para la ventana de copias (o el error).
    BackupResult(Result<String, String>),
    /// Terminó la copia automática de antes de una acción: con éxito sigue la acción, con error se avisa y se cancela.
    BackupGate(Result<(), String>, AfterBackup),
    /// Terminó de crear el acceso directo: dónde quedó o el error.
    ShortcutDone(Result<std::path::PathBuf, String>),
    /// Un aviso de avance para la pantalla principal.
    MainStatus(String),
    /// Terminó de actualizar un modpack: la instancia y lo que hay que bajar a mano.
    ModpackUpdated(String, Result<Vec<String>, String>),
    /// Lo que se encontró en los otros launchers.
    LauncherFound(Vec<ImportCandidate>),
    /// La carpeta elegida para buscar (`None` = se canceló).
    LauncherFolder(Option<String>),
    /// Terminó de importar desde otro launcher: las instancias nuevas y los errores.
    LauncherImported(Vec<String>, Vec<String>),
    /// Respuesta de la búsqueda de versiones nuevas de Velin (`true` = la pidió la persona: se contesta aunque no haya nada).
    UpdateChecked(Result<Option<update_check::NewVersion>, String>, bool),
    /// Se cerró el diálogo de agregar un archivo al Vault.
    VaultAdd(Option<String>),
    /// El tamaño en disco de la instancia de la ventana de información.
    InfoSize(String),
    /// Terminó la copia pedida desde la ventana de información.
    InfoBackup(String),
    /// Se cerró el diálogo de elegir qué importar (`None` = se canceló).
    ImportChosen(Option<String>),
    /// Terminó de importar: la instancia nueva y lo que hay que bajar a mano.
    Imported(Result<(String, Vec<String>), String>),
    /// Se cerró el diálogo de "Guardar como" de la exportación (nombre de la instancia y dónde; `None` = se canceló).
    ExportPath(String, Option<String>),
    /// Terminó de exportar: el aviso o el error.
    ExportDone(Result<String, String>),
    /// Se cerró el diálogo de elegir el Java (`None` = se canceló).
    JavaChosen(Option<String>),
    /// Se abrió la ventana de Mods: busca de una vez.
    ModsOpened,
    /// Llegaron los detalles de un mod.
    ModDetails(Result<ProjectDetails, String>),
    /// Las versiones de Minecraft (finales) para el filtro de Mods.
    ModMcVersions(Vec<String>),
    /// Una imagen de la ventana de detalles (`None` si no se pudo bajar o no se sabe leer).
    DetailImage(ImageSlot, Result<velin_ui::RgbaImage, String>),
    /// Se abrió la ventana de contenido (packs): busca de una vez.
    ContentOpened,
    ContentSearchDone(Result<(usize, SearchPage), String>),
    ContentCategories(Result<Vec<(String, String)>, String>),
    ContentMcVersions(Vec<String>),
    ContentStatus(String),
    /// Terminó de instalar un pack (nombre del archivo o el error).
    ContentInstalled(Result<String, String>),
    /// Terminó de instalar un modpack: el nombre de la instancia nueva y los archivos que hay que bajar a mano.
    ModpackInstalled(Result<(String, Vec<String>), String>),
    /// Un aviso de cómo va la instalación de un mod.
    ModStatus(String),
    /// Terminó la instalación: los títulos de lo que se instaló.
    ModInstalled(Result<Vec<String>, String>),
    /// Un aviso de cómo va la revisión o la actualización de los mods de la ventana de Mods.
    ModsStatus(String),
    /// Terminó de revisar: las actualizaciones que hay.
    ModUpdatesFound(Result<Vec<UpdateInfo>, String>),
    /// Terminó de actualizar (cuántas dependencias nuevas se instalaron, o el error).
    ModUpdatesApplied(Result<usize, String>),
    /// Abrir la ventana de Mods y revisar de una vez.
    StartUpdateCheck,
    /// Se cerró el diálogo de agregar un mod.
    ModChosen(Option<String>),
}

/// El idioma del sistema (por ejemplo "es-AR"), para elegir uno cuando el de `settings.json` no se puede usar.
#[cfg(windows)]
fn system_culture() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultLocaleName(buffer: *mut u16, length: i32) -> i32;
    }
    let mut buffer = [0u16; 85];
    // SAFETY: el búfer tiene el tamaño máximo de un nombre de configuración regional (LOCALE_NAME_MAX_LENGTH = 85).
    let written = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
    if written <= 1 {
        None
    } else {
        Some(String::from_utf16_lossy(&buffer[..(written - 1) as usize]))
    }
}

#[cfg(not(windows))]
fn system_culture() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|name| std::env::var(name).ok()).find_map(|value| language::culture_from_env(&value))
}

/// Suma lo jugado a la instancia (se lee de nuevo del disco para no pisar cambios hechos mientras tanto).
fn record_play_time(paths: &Paths, instance: &Instance, started_unix: i64, seconds: u64) {
    if let Some(mut fresh) = Instance::load(&instance.instance_dir(paths)) {
        fresh.last_played_utc = Some(time_util::unix_to_iso(started_unix));
        fresh.total_play_seconds += seconds as i64;
        let _ = fresh.save(paths);
    }
}

/// Abre una carpeta, un archivo o una dirección web con el programa del sistema que corresponda.
fn open_target(target: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", target]).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(target).spawn();
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let _ = target;
}

/// Abre una carpeta en el explorador de archivos del sistema.
/// El número de ventana de Windows (0 si no hay), para que el diálogo quede encima de ella.
fn window_handle(window: &Window) -> isize {
    #[cfg(windows)]
    {
        if let Ok(handle) = window.window_handle() {
            if let RawWindowHandle::Win32(h) = handle.as_raw() {
                return h.hwnd.get();
            }
        }
    }
    let _ = window;
    0
}

/// El diálogo "Abrir" de Windows. `None` si se canceló.
fn pick_file(owner: isize, filter: &str) -> Option<String> {
    file_dialog(owner, filter, None)
}

/// El diálogo "Guardar como" de Windows, con un nombre ya escrito (la extensión se agrega sola). `None` si se canceló.
fn save_file(owner: isize, filter: &str, default_name: &str) -> Option<String> {
    file_dialog(owner, filter, Some(default_name))
}

#[cfg(windows)]
fn file_dialog(owner: isize, filter: &str, save_as: Option<&str>) -> Option<String> {
    /// `OPENFILENAMEW` de comdlg32.
    #[repr(C)]
    struct OpenFileName {
        size: u32,
        owner: isize,
        instance: isize,
        filter: *const u16,
        custom_filter: *mut u16,
        max_custom_filter: u32,
        filter_index: u32,
        file: *mut u16,
        max_file: u32,
        file_title: *mut u16,
        max_file_title: u32,
        initial_dir: *const u16,
        title: *const u16,
        flags: u32,
        file_offset: u16,
        file_extension: u16,
        default_extension: *const u16,
        custom_data: isize,
        hook: *const std::ffi::c_void,
        template_name: *const u16,
        reserved_ptr: *const std::ffi::c_void,
        reserved: u32,
        flags_ex: u32,
    }
    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(data: *mut OpenFileName) -> i32;
        fn GetSaveFileNameW(data: *mut OpenFileName) -> i32;
    }
    const OFN_OVERWRITEPROMPT: u32 = 0x2;
    const OFN_NOCHANGEDIR: u32 = 0x8;
    const OFN_PATHMUSTEXIST: u32 = 0x800;
    const OFN_FILEMUSTEXIST: u32 = 0x1000;
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut file = vec![0u16; 1024];
    if let Some(name) = save_as {
        for (slot, unit) in file.iter_mut().zip(name.encode_utf16().take(1000)) {
            *slot = unit;
        }
    }
    let extension: Vec<u16> = "zip\0".encode_utf16().collect();
    // SAFETY: todo en cero es válido para esta estructura; los punteros apuntan a búferes que viven durante la llamada.
    let chosen = unsafe {
        let mut data: OpenFileName = std::mem::zeroed();
        data.size = std::mem::size_of::<OpenFileName>() as u32;
        data.owner = owner;
        data.filter = filter.as_ptr();
        data.file = file.as_mut_ptr();
        data.max_file = file.len() as u32;
        if save_as.is_some() {
            data.flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT;
            data.default_extension = extension.as_ptr();
            GetSaveFileNameW(&mut data) != 0
        } else {
            data.flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut data) != 0
        }
    };
    let end = file.iter().position(|&c| c == 0).unwrap_or(0);
    (chosen && end > 0).then(|| String::from_utf16_lossy(&file[..end]))
}

#[cfg(not(windows))]
fn file_dialog(_owner: isize, _filter: &str, _save_as: Option<&str>) -> Option<String> {
    None
}

/// Lo que hace falta para trabajar con la carpeta de la ventana de contenido.
struct ContentCtx {
    dir: Option<std::path::PathBuf>,
    kind: ContentType,
}

/// Lo que hace falta para leer los mods de la instancia de la ventana de Mods.
struct ModsCtx {
    dir: std::path::PathBuf,
    paths: velin_core::services::paths::Paths,
    instance: Instance,
}

impl ModsCtx {
    fn rows(&self) -> Vec<velin_core::services::mods::InstalledRow> {
        mods::installed_rows(&self.dir, &mod_installer::load_index(&self.paths, &self.instance))
    }
}

/// El diálogo de Windows para elegir una carpeta (con PowerShell, que ya viene con el sistema). `None` si se canceló.
fn pick_folder() -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
                      if ($d.ShowDialog() -eq 'OK') { [Console]::OutputEncoding = [Text.Encoding]::UTF8; Write-Output $d.SelectedPath }";
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            // Sin ventana de consola.
            .creation_flags(0x0800_0000)
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|p| !p.is_empty())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn open_folder(path: &std::path::Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let _ = path;
}

/// Windows: una ventana nueva se muestra antes de tener su primer dibujo y por un instante se ve negra. Para evitarlo se la crea "en capas"
/// con opacidad 0 (invisible, pero ya mostrada y lista para dibujarse); apenas tiene su primer cuadro, `reveal` la hace opaca.
/// En los demás sistemas no hace nada.
#[cfg(windows)]
mod fade {
    use super::*;

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongW(hwnd: isize, index: i32) -> i32;
        fn SetWindowLongW(hwnd: isize, index: i32, value: i32) -> i32;
        fn SetLayeredWindowAttributes(hwnd: isize, color_key: u32, alpha: u8, flags: u32) -> i32;
    }

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_LAYERED: i32 = 0x0008_0000;
    const LWA_ALPHA: u32 = 2;

    fn hwnd_of(window: &Window) -> Option<isize> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }

    pub fn hide_until_drawn(window: &Window) {
        if let Some(hwnd) = hwnd_of(window) {
            // SAFETY: `hwnd` es la ventana que acabamos de crear; son llamadas simples de user32 (sirven igual en Windows de 32 y 64 bits).
            unsafe {
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                SetWindowLongW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED);
                SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
            }
        }
    }

    pub fn set_alpha(window: &Window, alpha: u8) {
        if let Some(hwnd) = hwnd_of(window) {
            // SAFETY: igual que arriba.
            unsafe {
                // Por si algo volvió a escribir el estilo: sin esta marca la opacidad no hace nada.
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                if style & WS_EX_LAYERED == 0 {
                    SetWindowLongW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED);
                }
                SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
            }
        }
    }
}

#[cfg(windows)]
use fade::{hide_until_drawn, set_alpha};

#[cfg(not(windows))]
fn hide_until_drawn(_window: &Window) {}

#[cfg(not(windows))]
fn set_alpha(_window: &Window, _alpha: u8) {}

/// Cuánto tarda una ventana en aparecer, y cada cuánto se dibuja mientras algo se anima.
const APPEAR_MS: f32 = 200.0;
const FRAME: Duration = Duration::from_millis(16);
/// Lo que se redibuja (botones, barra, menús) va a 30 cuadros por segundo: se ve fluido y cuesta la mitad.
const SLOW_FRAME: Duration = Duration::from_millis(32);

/// Muestra una ventana recién dibujada: de a poco, o de golpe sin animaciones.
fn appear(win: &mut Win) {
    if velin_ui::animations_enabled() {
        win.fade = Some(0.0);
    } else {
        set_alpha(&win.window, 255);
    }
}

/// Una ventana del sistema con su superficie de dibujo.
struct Win {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    /// true = el próximo dibujo tiene que ser completo (al crearla, al cambiar de tamaño o de pantalla).
    force_full: bool,
    /// Posición del mouse en unidades lógicas.
    mouse: (f32, f32),
    text_cursor: bool,
    /// Mientras la ventana aparece: cuánto va (0 a 1).
    fade: Option<f32>,
}

/// Lo que toda ventana hija responde igual aunque no lo implemente: sin cajas de texto no hay cursor que parpadee.
/// (Si la pantalla tiene su propio método con ese nombre, es el que se usa.)
trait ChildDefaults {
    fn wants_blink(&self) -> bool {
        false
    }
    fn tick_caret(&mut self) -> bool {
        false
    }
    fn wants_text_cursor(&self, _x: f32, _y: f32) -> bool {
        false
    }
}

impl<T> ChildDefaults for T {}

/// Define las ventanas hijas: el enum con el contenido de cada una, el enum con sus eventos y los métodos que reparten cada
/// llamada a la pantalla que corresponda. Una ventana nueva se agrega con una sola línea.
macro_rules! child_screens {
    ($($variant:ident($screen:ty, $event:ty, |$s:ident| $size:expr)),* $(,)?) => {
        /// El contenido de una ventana hija (Ajustes o una ventanita).
        enum ChildKind {
            $($variant($screen)),*
        }

        enum ChildEvent {
            $($variant($event)),*
        }

        impl ChildKind {
            fn size(&self) -> (f32, f32) {
                match self {
                    $(ChildKind::$variant($s) => $size),*
                }
            }

            fn animating(&self) -> bool {
                match self {
                    $(ChildKind::$variant(s) => s.animating()),*
                }
            }

            fn tick(&mut self, dt: f32) {
                match self {
                    $(ChildKind::$variant(s) => {
                        s.tick(dt);
                    }),*
                }
            }

            fn mark_all(&mut self) {
                match self {
                    $(ChildKind::$variant(s) => s.mark_all()),*
                }
            }

            fn has_damage(&self) -> bool {
                match self {
                    $(ChildKind::$variant(s) => s.has_damage()),*
                }
            }

            fn take_damage(&mut self) -> Option<Rect> {
                match self {
                    $(ChildKind::$variant(s) => s.take_damage()),*
                }
            }

            fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
                match self {
                    $(ChildKind::$variant(s) => s.draw(canvas, text, fonts, region)),*
                }
            }

            fn mouse_move(&mut self, ctx: &mut TextCtx, x: f32, y: f32) {
                match self {
                    $(ChildKind::$variant(s) => s.mouse_move(ctx, x, y)),*
                }
            }

            fn mouse_leave(&mut self, ctx: &mut TextCtx) {
                match self {
                    $(ChildKind::$variant(s) => s.mouse_leave(ctx)),*
                }
            }

            fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now: u64) -> Vec<ChildEvent> {
                match self {
                    $(ChildKind::$variant(s) => s.mouse_down(ctx, x, y, mods, now).into_iter().map(ChildEvent::$variant).collect()),*
                }
            }

            fn mouse_up(&mut self, x: f32, y: f32) -> Vec<ChildEvent> {
                match self {
                    $(ChildKind::$variant(s) => s.mouse_up(x, y).into_iter().map(ChildEvent::$variant).collect()),*
                }
            }

            fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
                match self {
                    $(ChildKind::$variant(s) => s.wheel(x, y, lines)),*
                }
            }

            fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<ChildEvent> {
                match self {
                    $(ChildKind::$variant(s) => s.key(ctx, key, mods).into_iter().map(ChildEvent::$variant).collect()),*
                }
            }

            fn tick_caret(&mut self) -> bool {
                match self {
                    $(ChildKind::$variant(s) => s.tick_caret()),*
                }
            }

            fn wants_blink(&self) -> bool {
                match self {
                    $(ChildKind::$variant(s) => s.wants_blink()),*
                }
            }

            fn wants_text_cursor(&self, x: f32, y: f32) -> bool {
                match self {
                    $(ChildKind::$variant(s) => s.wants_text_cursor(x, y)),*
                }
            }
        }
    };
}

child_screens! {
    Settings(SettingsScreen, SettingsEvent, |_s| (WINDOW_WIDTH, SETTINGS_HEIGHT)),
    Accounts(AccountsScreen, AccountsEvent, |_s| ACCOUNTS_SIZE),
    Mods(ModsScreen, ModsEvent, |_s| MODS_SIZE),
    Versions(VersionScreen, VersionEvent, |_s| VERSIONS_SIZE),
    Content(ContentScreen, ContentEvent, |_s| CONTENT_SIZE),
    Details(DetailsScreen, DetailsEvent, |_s| DETAILS_SIZE),
    LaunchOptions(LaunchOptionsScreen, LaunchOptionsEvent, |_s| LAUNCH_SIZE),
    Backups(BackupsScreen, BackupsEvent, |_s| BACKUPS_SIZE),
    Vault(VaultScreen, VaultEvent, |_s| VAULT_SIZE),
    Info(InfoScreen, InfoEvent, |_s| INFO_SIZE),
    LauncherImport(LauncherImportScreen, LauncherImportEvent, |_s| LAUNCHER_IMPORT_SIZE),
    Dialog(DialogScreen, DialogEvent, |s| s.size()),
}

/// Una ventana hija: aparece encima de la principal, que queda deshabilitada hasta que se cierre.
struct Child {
    win: Win,
    kind: ChildKind,
}

/// Ventanas que hay que abrir apenas se pueda (hace falta el bucle de eventos para crearlas).
enum Pending {
    Settings,
    Accounts,
    /// Importar desde otro launcher.
    LauncherImport,
    Vault,
    /// La información de la instancia con ese nombre.
    Info(String),
    /// Las copias de seguridad de la instancia con ese nombre.
    Backups(String),
    /// Las opciones de lanzamiento de la instancia con ese nombre.
    LaunchOptions(String),
    /// Elegir una versión: el nombre, el texto de ayuda y el texto de cada versión.
    Versions(String, String, Vec<String>),
    /// La ventana de detalles de un mod.
    Details(ContentProject),
    /// Resource packs, shaders o datapacks (con el mundo de partida, si hace falta).
    Content(ContentType, Option<String>),
    Dialog(DialogScreen),
}


/// Dibuja una ventana: solo la zona que cambió si el búfer todavía tiene el dibujo anterior, o todo si no.
fn render(win: &mut Win, damage: Option<Rect>, draw: impl FnOnce(&mut Canvas, Option<Rect>)) {
    let size = win.window.inner_size();
    let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
        return;
    };
    if win.surface.resize(width, height).is_err() {
        return;
    }
    let scale = win.window.scale_factor() as f32;
    let mut buffer = match win.surface.buffer_mut() {
        Ok(b) => b,
        Err(_) => return,
    };
    // Si el búfer todavía tiene el dibujo anterior (age 1), alcanza con redibujar lo que cambió: gasta mucho menos CPU
    // (por ejemplo al scrollear la lista). Si no, o en el primer dibujo, se dibuja todo.
    let region = if buffer.age() == 1 && !win.force_full { damage } else { None };
    win.force_full = false;
    {
        // Se dibuja directo en el búfer de la ventana: no hay ninguna copia extra de la imagen en memoria.
        let mut canvas = Canvas::new(&mut buffer, size.width as usize, size.height as usize, scale);
        draw(&mut canvas, region);
    }
    let damage_rect = region.and_then(|r| {
        let x0 = ((r.x * scale).floor().max(0.0)) as u32;
        let y0 = ((r.y * scale).floor().max(0.0)) as u32;
        let x1 = (((r.x + r.w) * scale).ceil() as u32).min(size.width);
        let y1 = (((r.y + r.h) * scale).ceil() as u32).min(size.height);
        Some(softbuffer::Rect { x: x0, y: y0, width: NonZeroU32::new(x1.checked_sub(x0)?)?, height: NonZeroU32::new(y1.checked_sub(y0)?)? })
    });
    let _ = match damage_rect {
        Some(rect) => buffer.present_with_damage(&[rect]),
        None => buffer.present(),
    };
}

struct App {
    /// La ventana principal (se crea cuando el sistema lo permite).
    main: Option<Win>,
    /// Ventanas hijas, de la más vieja a la más nueva (la última es la de arriba).
    children: Vec<Child>,
    pending: Vec<Pending>,
    // El contexto se guarda mientras vivan las superficies (algunas plataformas lo necesitan).
    context: Option<softbuffer::Context<Arc<Window>>>,
    proxy: EventLoopProxy<UserEvent>,
    paths: Paths,
    app_settings: AppSettings,
    loc: Localization,
    languages: Vec<LanguageInfo>,
    themes: Vec<ThemeDefinition>,
    ui_theme: UiTheme,
    screen: MainScreen,
    text: TextEngine,
    fonts: UiFonts,
    clipboard: SystemClipboard,
    mods: Modifiers,
    start: Instant,
    /// Todas las instancias del disco y cuáles se muestran (posiciones dentro de `all_instances`), ya ordenadas y filtradas.
    all_instances: Vec<Instance>,
    view: Vec<usize>,
    /// Se está preparando o arrancando el juego: con esto se puede cancelar.
    cancel: Option<CancelToken>,
    cancel_requested: bool,
    /// Hay un Minecraft en marcha (lanzado por esta ventana).
    playing: bool,
    /// Se apretó la X de la barra de título de la ventana principal.
    close_requested: bool,
    /// Para cortar el inicio de sesión de Microsoft que está esperando (si lo hay).
    login_cancel: Option<CancelToken>,
    /// Se está duplicando una instancia en otro hilo.
    copying: bool,
    click: ClickPlayer,
    /// El diálogo de elegir sonido está abierto.
    choosing_sound: bool,
    /// Cuándo toca el próximo cuadro y cuándo fue el anterior (solo mientras algo se anima).
    frame: Option<(Instant, Instant)>,
    /// Se está instalando un mod en otro hilo.
    installing: bool,
    /// Las actualizaciones de mods que se encontraron y todavía no se instalaron.
    found_updates: Vec<UpdateInfo>,
    /// Una instancia para jugar apenas abra Velin (viene de `--jugar "Nombre"`, el argumento de los accesos directos).
    auto_play: Option<String>,
    /// La copia automática ya se hizo: la acción que la esperaba puede seguir.
    backup_cleared: bool,
    /// El mod y las versiones que se están mostrando en la ventana de "Elegir versión".
    version_target: Option<(ContentProject, Vec<VersionChoice>)>,
    /// La ventana de versiones es de un modpack (y no de un mod).
    version_for_pack: bool,
    /// La ventana de versiones es para actualizar el modpack de esta instancia.
    version_update: Option<String>,
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>) -> App {
        // Los mismos archivos que usa la versión en C#: data\settings.json, data\instances, Assets\Lang y Assets\Themes.
        let paths = Paths::from_env();
        let _ = paths.ensure_all();
        let app_settings = settings::load(&paths);
        // Los idiomas que la interfaz propia puede escribir (coreano, japonés y chino todavía no: necesitan una fuente del sistema).
        let languages = language::available_for_ui(&paths.built_in_lang_dir(), &paths.user_lang_dir());
        let language_code = language::effective_code(&app_settings.language, &languages, system_culture().as_deref());
        let loc = Localization::load(Some(&language_code), &paths.built_in_lang_dir(), &paths.user_lang_dir());
        let theme_list = themes::load_all(&paths);
        let theme = themes::find_by_name(&paths, &app_settings.theme_name);
        let ui_theme = ui_theme(&theme);

        let mut text = TextEngine::new();
        let fonts = load_fonts(&paths, &mut text);

        let click = ClickPlayer::new();
        click.set(&app_settings.click_sound_path, app_settings.click_volume);
        velin_ui::set_animations(app_settings.animations);
        let screen = App::build_main_screen(&loc, &ui_theme, &app_settings);

        let mut app = App {
            main: None,
            children: Vec::new(),
            pending: Vec::new(),
            context: None,
            proxy,
            paths,
            app_settings,
            loc,
            languages,
            themes: theme_list,
            ui_theme,
            screen,
            text,
            fonts,
            clipboard: SystemClipboard::default(),
            mods: Modifiers::NONE,
            start: Instant::now(),
            all_instances: Vec::new(),
            view: Vec::new(),
            cancel: None,
            cancel_requested: false,
            playing: false,
            close_requested: false,
            login_cancel: None,
            copying: false,
            click,
            choosing_sound: false,
            frame: None,
            installing: false,
            found_updates: Vec::new(),
            backup_cleared: false,
            auto_play: shortcut::parse_play_argument(&std::env::args().collect::<Vec<_>>()),
            version_target: None,
            version_for_pack: false,
            version_update: None,
        };
        let group = app.app_settings.group_filter.clone();
        app.reload_instances(None, Some(group));
        app
    }

    /// Los textos de la ventana principal en el idioma elegido.
    fn make_texts(loc: &Localization) -> Texts {
        Texts {
            play: loc.t("btn_play"),
            content: loc.t("btn_content"),
            open_folder: loc.t("btn_open_folder"),
            vault: loc.t("btn_vault"),
            settings: loc.t("btn_settings"),
            accounts: loc.t("btn_accounts"),
            cancel: loc.t("btn_cancel"),
            new_instance: loc.t("btn_new_instance"),
            import: loc.t("btn_import"),
            check_updates: loc.t("btn_check_updates"),
            delete: loc.t("btn_delete"),
            info: loc.t("btn_info"),
            sorts: [loc.t("sort_name"), loc.t("sort_last"), loc.t("sort_time")],
        }
    }

    /// La ventana principal con el estilo (Velin New o Legacy), el tema y el idioma de los ajustes.
    fn build_main_screen(loc: &Localization, theme: &UiTheme, settings: &AppSettings) -> MainScreen {
        let mut screen = MainScreen::new(
            &App::make_texts(loc),
            theme.clone(),
            &loc.t("main_title"),
            Some(RgbaImage::velin_icon()),
            Vec::new(),
            instance_view::sort_index(&settings.instance_sort),
            vec![loc.t("group_all")],
            0,
            font_choices::is_new_style(Some(settings.ui_style.as_str())),
        );
        screen.set_import_labels(loc.t("imp_menu_file"), loc.t("imp_menu_launcher"));
        screen.set_menu_labels(MENU.iter().map(|(entry, _)| entry.map(|(_, key)| loc.t(key)).unwrap_or_default()).collect());
        screen
    }

    /// El tema con ese nombre (sin importar mayúsculas), o el de Velin si no existe.
    fn theme_named(&self, name: &str) -> UiTheme {
        let found = self.themes.iter().find(|t| t.name.eq_ignore_ascii_case(name.trim()));
        match found {
            Some(t) => ui_theme(t),
            None => ui_theme(&themes::find_by_name(&self.paths, name)),
        }
    }

    /// Arma de nuevo la ventana principal con los ajustes actuales (estilo, tema, idioma) sin perder la instancia elegida, el estado
    /// ni el "lanzando...". Es lo que hace que un cambio en Ajustes se vea de una, sin reiniciar.
    fn rebuild_screen(&mut self) {
        let keep = self.selected_instance().map(|i| i.name.clone());
        let status = self.screen.status().to_string();
        let busy = self.screen.is_busy();
        self.screen = App::build_main_screen(&self.loc, &self.ui_theme, &self.app_settings);
        self.reload_instances(keep, None);
        if busy {
            self.screen.set_busy(true);
            self.screen.set_progress(Some(0.0));
        }
        self.screen.set_status(status);
        self.mark_main_full();
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// Vuelve a leer las instancias del disco y rearma la lista (orden y grupo de los ajustes). `keep` = nombre de la que debe quedar
    /// elegida; `group` = el grupo a mostrar (vacío = todos).
    fn reload_instances(&mut self, keep: Option<String>, group: Option<String>) {
        self.all_instances = instances::load_all(&self.paths);
        let group = group.unwrap_or_else(|| self.app_settings.group_filter.clone());
        let groups = instance_view::group_names(&self.all_instances);
        let group_index = groups.iter().position(|g| g.eq_ignore_ascii_case(group.trim())).map(|i| i + 1).unwrap_or(0);
        let shown_group = if group_index > 0 { groups[group_index - 1].clone() } else { String::new() };
        let sort = instance_view::sort_index(&self.app_settings.instance_sort);
        self.view = instance_view::view(&self.all_instances, sort, &shown_group);

        let mut names = vec![self.loc.t("group_all")];
        names.extend(groups);
        self.screen.set_groups(names, group_index);
        let cards: Vec<String> = self.view.iter().map(|&i| self.all_instances[i].list_card()).collect();
        let selected = keep.and_then(|name| self.view.iter().position(|&i| self.all_instances[i].name == name));
        self.screen.set_cards(cards, selected);
        self.update_account_label();
        if self.all_instances.is_empty() && !self.screen.is_busy() {
            self.screen.set_status("No hay instancias todavía. Creá una con el botón \"+\" o \"Nueva instancia\".");
        }
    }

    fn selected_instance(&self) -> Option<&Instance> {
        let row = self.screen.selected()?;
        self.view.get(row).and_then(|&i| self.all_instances.get(i))
    }

    /// "Cuenta: ..." debajo de la lista, según la instancia elegida.
    fn update_account_label(&mut self) {
        let label = match self.selected_instance() {
            Some(instance) => {
                let manager = AccountManager::new(self.paths.clone());
                let who = match manager.resolve(instance, &self.app_settings) {
                    Some(account) => account.display(),
                    None => format!("{} (offline)", instance.username),
                };
                self.loc.tf("lbl_account_current", &[who.as_str()])
            }
            None => String::new(),
        };
        self.screen.set_account_label(label);
    }

    fn start_launch(&mut self) {
        let Some(instance) = self.selected_instance().cloned() else {
            return;
        };
        if self.screen.is_busy() || self.copying {
            return;
        }
        let cancel = CancelToken::new();
        self.cancel = Some(cancel.clone());
        self.cancel_requested = false;
        self.screen.set_busy(true);
        self.screen.set_progress(Some(0.0));
        self.screen.set_status(self.loc.t("status_launching"));

        let proxy = self.notifier();
        let paths = self.paths.clone();
        let settings = self.app_settings.clone();
        std::thread::spawn(move || {
            let send = |event: UserEvent| {
                proxy.send(event);
            };
            let manager = AccountManager::new(paths.clone());
            let auth = MicrosoftAuth::new(HttpClient::from_settings(&settings), &MicrosoftAuth::resolve_client_id(&settings.microsoft_client_id));
            let session = match manager.session_for_instance(&instance, &settings, &auth) {
                Ok(s) => s,
                Err(e) => {
                    send(UserEvent::Failed(e));
                    return;
                }
            };
            let launcher = Launcher::new(paths.clone(), &settings);
            let last_percent = AtomicI32::new(-1);
            let message = |text: &str| send(UserEvent::Message(text.to_string()));
            // Se avisa solo cuando el avance cambia en serio (cada 0,5 %): miles de archivos no tienen que generar miles de dibujos.
            let percent = |value: f64| {
                let step = (value.clamp(0.0, 1.0) * 200.0) as i32;
                if last_percent.swap(step, Ordering::SeqCst) != step {
                    send(UserEvent::Percent(value as f32));
                }
            };
            let warning = |text: &str| send(UserEvent::Warning(text.to_string()));
            let reporter = Reporter { message: &message, percent: &percent, warning: &warning };

            let started = Instant::now();
            let started_unix = time_util::now_unix();
            match launcher.launch(&instance, &settings, &session, &reporter, &cancel) {
                Ok(mut game) => {
                    send(UserEvent::Started(game.id()));
                    let code = game.wait().unwrap_or(-1);
                    record_play_time(&paths, &instance, started_unix, started.elapsed().as_secs());
                    send(UserEvent::Exited { code, log: game.log_path().to_path_buf() });
                }
                Err(e) => send(UserEvent::Failed(e)),
            }
        });
    }

    fn on_user_event(&mut self, event: UserEvent) {
        match event {
            UserEvent::SoundChosen(path) => {
                self.choosing_sound = false;
                if let Some(path) = path {
                    let result = sound::import_sound(&self.paths.data_dir().join("sounds"), std::path::Path::new(&path));
                    if let Some(s) = self.settings_mut() {
                        match result {
                            Ok(saved) => {
                                s.set_sound_path(&saved.to_string_lossy());
                                s.refresh_saved();
                                s.set_message("");
                                self.apply_sound();
                            }
                            Err(e) => s.set_message(&e),
                        }
                    }
                }
            }
            UserEvent::StartUpdateCheck => self.handle_mods_event_any(ModsEvent::CheckUpdates),
            UserEvent::ModsStatus(text) => {
                if let Some((_, s)) = self.mods_window() {
                    s.set_message(&text);
                }
            }
            UserEvent::ModUpdatesFound(result) => {
                self.installing = false;
                let (all_ok, updated) = (self.loc.t("all_mods_updated"), self.loc.t("updates_available"));
                let error = self.loc.t("error_updates");
                match result {
                    Ok(list) => {
                        let message = if list.is_empty() { all_ok } else { format!("{updated} {}", list.iter().map(|u| u.title.as_str()).collect::<Vec<_>>().join(", ")) };
                        let count = list.len();
                        self.found_updates = list;
                        if let Some((_, s)) = self.mods_window() {
                            s.set_busy(false);
                            s.set_updates(count);
                            s.set_message(&message);
                        }
                    }
                    Err(e) => {
                        if let Some((_, s)) = self.mods_window() {
                            s.set_busy(false);
                            s.set_message(&format!("{error} {e}"));
                        }
                    }
                }
            }
            UserEvent::ModUpdatesApplied(result) => {
                self.installing = false;
                let (done, error) = (self.loc.t("mods_updated"), self.loc.t("error_updates"));
                let deps_text = self.loc.t("mods_updated_deps");
                if let Some((ctx, s)) = self.mods_window() {
                    s.set_busy(false);
                    s.set_rows(ctx.rows(), None);
                    match result {
                        Ok(0) => s.set_message(&done),
                        Ok(deps) => s.set_message(&deps_text.replace("{0}", &deps.to_string())),
                        Err(e) => s.set_message(&format!("{error} {e}")),
                    }
                    s.set_updates(0);
                }
                self.found_updates.clear();
            }
            UserEvent::ModDetails(result) => {
                let theme_loc = self.loc.clone();
                let mut requests = Vec::new();
                let found = self.children.iter_mut().find_map(|c| if let ChildKind::Details(d) = &mut c.kind { Some(d) } else { None });
                match found {
                    Some(d) => match &result {
                        Ok(details) => {
                            requests = d.set_details(details, &theme_loc);
                        }
                        Err(e) => d.set_error(e),
                    },
                    // La ventana todavía no se creó (se crea al terminar esta tanda de eventos): se vuelve a avisar.
                    None if self.pending.iter().any(|p| matches!(p, Pending::Details(_))) => {
                        let _ = self.proxy.send_event(UserEvent::ModDetails(result));
                    }
                    None => {}
                }
                for request in requests {
                    if let DetailsEvent::LoadImage(slot, urls) = request {
                        self.spawn_image(slot, urls);
                    }
                }
            }
            UserEvent::BackupResult(result) => {
                let instance = self.children.iter().find_map(|c| if let ChildKind::Backups(s) = &c.kind { Some(s.instance.clone()) } else { None });
                let found = instance.and_then(|n| self.all_instances.iter().find(|i| i.name == n).cloned());
                let list = found.map(|i| backups::list_backups(&self.paths, &i));
                if let Some(s) = self.children.iter_mut().find_map(|c| if let ChildKind::Backups(s) = &mut c.kind { Some(s) } else { None }) {
                    s.set_busy(false);
                    if let Some(list) = list {
                        s.set_backups(list);
                    }
                    s.set_message(&result.unwrap_or_else(|e| e));
                }
            }
            UserEvent::BackupGate(result, next) => match result {
                Ok(()) => {
                    self.backup_cleared = true;
                    match next {
                        AfterBackup::DeleteInstance(name) => self.delete_instance(&name),
                        AfterBackup::ChangeVersion { instance, mc, loader, loader_version } => self.apply_version_change(instance, mc, loader, loader_version),
                        AfterBackup::ApplyModUpdates => self.handle_mods_event_any(ModsEvent::ApplyUpdates),
                        AfterBackup::UpdateModpack { instance, choice } => self.update_modpack(instance, choice),
                    }
                    self.backup_cleared = false;
                }
                // Sin copia no se sigue: borrar o cambiar de versión con los mundos sin respaldar sería arriesgado.
                Err(e) => {
                    let text = self.loc.t("backup_failed_continue").replace("{0}", &e).replace("\n\n¿Continuar de todas formas?", "");
                    self.screen.set_status(text);
                    if let Some((_, s)) = self.mods_window() {
                        s.set_busy(false);
                    }
                }
            },
            UserEvent::ExportPath(name, path) => {
                let (Some(path), Some(instance)) = (path, self.all_instances.iter().find(|i| i.name == name).cloned()) else {
                    self.choosing_sound = false;
                    return;
                };
                self.choosing_sound = false;
                self.copying = true;
                self.screen.set_status(self.loc.t("status_exporting"));
                let (paths, proxy) = (self.paths.clone(), self.notifier());
                std::thread::spawn(move || {
                    let result = instances::export_zip(&paths, &instance, std::path::Path::new(&path)).map(|()| path);
                    proxy.send(UserEvent::ExportDone(result));
                });
            }
            UserEvent::ShortcutDone(result) => {
                let text = match result {
                    Ok(path) => self.loc.t("shortcut_done").replace("{0}", &path.display().to_string()),
                    Err(e) => self.loc.t("shortcut_error").replace("{0}", &e),
                };
                self.screen.set_status(text);
            }
            UserEvent::MainStatus(text) => self.screen.set_status(text),
            UserEvent::ModpackUpdated(name, result) => {
                self.copying = false;
                let text = match result {
                    Ok(skipped) if skipped.is_empty() => format!("Modpack de «{name}» actualizado. Lo que ya no está quedó en modpack-update-trash."),
                    Ok(skipped) => format!("Modpack actualizado. Hay que bajar a mano desde CurseForge: {}.", skipped.iter().take(3).cloned().collect::<Vec<_>>().join(", ")),
                    Err(e) => e,
                };
                self.reload_instances(Some(name), None);
                self.screen.set_status(text);
            }
            UserEvent::LauncherFound(found) => {
                if let Some(s) = self.launcher_import_window() {
                    s.add_candidates(found);
                }
            }
            UserEvent::LauncherFolder(folder) => {
                self.choosing_sound = false;
                if let Some(folder) = folder {
                    let proxy = self.notifier();
                    std::thread::spawn(move || proxy.send(UserEvent::LauncherFound(launcher_import::scan_folder(std::path::Path::new(&folder)))));
                }
            }
            UserEvent::LauncherImported(done, errors) => {
                self.copying = false;
                let mut text = if done.is_empty() { String::new() } else { self.loc.t("import_done").replace("{0}", &done.join(", ")) };
                if let Some(first) = errors.first() {
                    text = format!("{text} {first}").trim().to_string();
                }
                if let Some(last) = done.last() {
                    self.reload_instances(Some(last.clone()), None);
                }
                self.screen.set_status(text);
            }
            UserEvent::UpdateChecked(result, asked) => match result {
                Ok(Some(new)) => {
                    if asked {
                        if let Some(s) = self.settings_mut() {
                            s.set_message("");
                        }
                    }
                    let message = format!("{}\n{}", self.loc.t("upd_available").replace("{0}", &new.version), self.loc.t("upd_current").replace("{0}", app_info::VERSION));
                    let dialog = DialogScreen::confirm(self.ui_theme.clone(), &self.loc.t("upd_title"), &message, &self.loc.t("upd_open_page"), &self.loc.t("upd_later"), &format!("open_url:{}", new.page_url));
                    self.open_dialog(dialog);
                }
                // Al arrancar, sin novedades o sin internet no se molesta.
                Ok(None) if asked => {
                    let text = self.loc.t("upd_up_to_date").replace("{0}", app_info::VERSION);
                    if let Some(s) = self.settings_mut() {
                        s.set_message(&text);
                    }
                }
                Err(e) if asked => {
                    let text = self.loc.t("upd_check_failed").replace("{0}", &e);
                    if let Some(s) = self.settings_mut() {
                        s.set_message(&text);
                    }
                }
                _ => {}
            },
            UserEvent::VaultAdd(path) => {
                self.choosing_sound = false;
                if let Some(path) = path {
                    self.vault_change(|dir| vault::add(dir, std::path::Path::new(&path)).map(|_| ()));
                }
            }
            UserEvent::InfoSize(size) => {
                if let Some(s) = self.info_window() {
                    s.set_size(&size, true);
                }
            }
            UserEvent::InfoBackup(text) => {
                if let Some(s) = self.info_window() {
                    s.set_message(&text);
                }
            }
            UserEvent::ImportChosen(path) => {
                self.choosing_sound = false;
                let Some(path) = path else { return };
                self.copying = true;
                self.screen.set_status(self.loc.t("status_importing"));
                let defaults = (self.app_settings.default_ram_mb, self.app_settings.default_username.clone());
                let (paths, key, proxy) = (self.paths.clone(), self.app_settings.curse_forge_api_key.clone(), self.notifier());
                std::thread::spawn(move || {
                    let file = std::path::PathBuf::from(path);
                    let result = modpack_installer::import_file(&paths, (defaults.0, &defaults.1), &key, &file, &mut |t| proxy.send(UserEvent::MainStatus(t.to_string())));
                    proxy.send(UserEvent::Imported(result));
                });
            }
            UserEvent::Imported(result) => {
                self.copying = false;
                match result {
                    Ok((name, skipped)) => {
                        let mut text = self.loc.t("import_done").replace("{0}", &name);
                        if !skipped.is_empty() {
                            text = format!("{text} Hay que bajar a mano desde CurseForge: {}.", skipped.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
                        }
                        self.reload_instances(Some(name), None);
                        self.screen.set_status(text);
                    }
                    Err(e) => {
                        let text = format!("{} {e}", self.loc.t("error_operation"));
                        self.screen.set_status(text);
                    }
                }
            }
            UserEvent::ExportDone(result) => {
                self.copying = false;
                let text = match result {
                    Ok(path) => self.loc.t("export_done").replace("{0}", &path),
                    Err(e) => format!("{} {e}", self.loc.t("error_operation")),
                };
                self.screen.set_status(text);
            }
            UserEvent::JavaChosen(path) => {
                self.choosing_sound = false;
                if let (Some(path), Some(s)) = (path, self.children.iter_mut().find_map(|c| if let ChildKind::LaunchOptions(s) = &mut c.kind { Some(s) } else { None })) {
                    s.set_java_path(&path);
                }
            }
            UserEvent::DetailImage(slot, image) => {
                if let Some(d) = self.children.iter_mut().find_map(|c| if let ChildKind::Details(d) = &mut c.kind { Some(d) } else { None }) {
                    d.set_image(slot, image);
                }
            }
            UserEvent::ContentOpened => {
                let Some((_, instance, kind)) = self.content_info() else { return };
                let mut request = match (&instance, kind) {
                    (Some(i), k) if k != ContentType::ModPack => mod_browser::default_request(ContentSource::Modrinth, i),
                    // Un modpack trae su propia versión de Minecraft: no se filtra por la de la instancia elegida.
                    _ => mod_browser::default_request_any(ContentSource::Modrinth, kind),
                };
                request.kind = kind;
                request.loader = 0;
                let (client, proxy) = (HttpClient::from_settings(&self.app_settings), self.notifier());
                let paths = self.paths.clone();
                std::thread::spawn(move || {
                    if let Ok(manifest) = MinecraftDownloader::new(client, paths).get_manifest() {
                        let releases = manifest.versions.iter().filter(|v| v.kind == "release").map(|v| v.id.clone()).collect();
                        proxy.send(UserEvent::ContentMcVersions(releases));
                    }
                });
                self.handle_content_event_any(ContentEvent::LoadCategories(ContentSource::Modrinth));
                self.handle_content_event_any(ContentEvent::Search(request));
            }
            UserEvent::ContentMcVersions(list) => {
                let current = self.content_info().filter(|(_, _, k)| *k != ContentType::ModPack).and_then(|(_, i, _)| i).map(|i| i.mc_version).unwrap_or_default();
                if let Some((_, s)) = self.content_window() {
                    s.set_mc_versions(list, &current);
                }
            }
            UserEvent::ContentCategories(result) => {
                if let Some((_, s)) = self.content_window() {
                    match result {
                        Ok(list) => s.set_categories(list),
                        Err(e) => {
                            s.set_categories(Vec::new());
                            s.set_message(&e);
                        }
                    }
                }
            }
            UserEvent::ContentSearchDone(result) => {
                let results_text = self.loc.t("results_count");
                if let Some((_, s)) = self.content_window() {
                    s.set_busy(false);
                    match result {
                        Ok((page, found)) if found.items.is_empty() => {
                            s.set_results(page, found);
                            s.set_message("No se encontró nada para esa búsqueda.");
                        }
                        Ok((page, found)) => {
                            let total = found.total;
                            s.set_results(page, found);
                            s.set_message(&results_text.replace("{0}", &total.to_string()));
                        }
                        Err(e) => s.set_message(&e),
                    }
                }
            }
            UserEvent::ModpackInstalled(result) => {
                self.installing = false;
                let message = match &result {
                    Ok((name, skipped)) if skipped.is_empty() => format!("Instancia creada: {name}. La primera vez que la juegues se descarga el juego."),
                    Ok((name, skipped)) => format!("Instancia creada: {name}. {} archivo(s) hay que bajarlos a mano desde CurseForge: {}.", skipped.len(), skipped.iter().take(3).cloned().collect::<Vec<_>>().join(", ")),
                    Err(e) => e.clone(),
                };
                if let Some((_, s)) = self.content_window() {
                    s.set_busy(false);
                    s.set_message(&message);
                }
                if let Ok((name, _)) = result {
                    self.reload_instances(Some(name), None);
                }
            }
            UserEvent::ContentStatus(text) => {
                if let Some((_, s)) = self.content_window() {
                    s.set_message(&text);
                }
            }
            UserEvent::ContentInstalled(result) => {
                self.installing = false;
                if let Some((ctx, s)) = self.content_window() {
                    s.set_busy(false);
                    if let Some(dir) = &ctx.dir {
                        s.set_installed(content_installer::installed(dir));
                    }
                    match &result {
                        Ok(name) => s.set_message(&format!("Instalado: {name}.")),
                        Err(e) => s.set_message(e),
                    }
                }
            }
            UserEvent::ModMcVersions(list) => {
                let current = self.mods_instance().map(|i| i.mc_version).unwrap_or_default();
                if let Some((_, s)) = self.mods_window() {
                    s.set_mc_versions(list, &current);
                }
            }
            UserEvent::ModsOpened => {
                let client = HttpClient::from_settings(&self.app_settings);
                let (paths, proxy) = (self.paths.clone(), self.notifier());
                std::thread::spawn(move || {
                    if let Ok(manifest) = MinecraftDownloader::new(client, paths).get_manifest() {
                        let releases = manifest.versions.iter().filter(|v| v.kind == "release").map(|v| v.id.clone()).collect();
                        proxy.send(UserEvent::ModMcVersions(releases));
                    }
                });
                let Some(instance) = self.mods_instance() else { return };
                let request = mod_browser::default_request(ContentSource::Modrinth, &instance);
                if let Some((_, s)) = self.mods_window() {
                    s.set_initial_filters(&request);
                }
                self.handle_mods_event_any(ModsEvent::LoadCategories(ContentSource::Modrinth));
                self.handle_mods_event_any(ModsEvent::Search(request));
            }
            UserEvent::ModCategories(result) => {
                if let Some((_, s)) = self.mods_window() {
                    match result {
                        Ok(list) => s.set_categories(list),
                        // Sin categorías (por ejemplo, sin clave de CurseForge) no se dejan las de la otra fuente.
                        Err(e) => {
                            s.set_categories(Vec::new());
                            s.set_message(&e);
                        }
                    }
                }
            }
            UserEvent::ModVersions(result) => {
                match result {
                    Ok((project, choices)) if !choices.is_empty() => {
                        let hint = if self.version_for_pack {
                            self.loc.t("mp_version")
                        } else {
                            self.loc.t("pick_version_hint").replace("{0}", &self.mods_instance().map(|i| i.mc_version).unwrap_or_default())
                        };
                        let labels = choices.iter().map(VersionChoice::label).collect();
                        self.version_target = Some((project.clone(), choices));
                        self.pending.push(Pending::Versions(project.title, hint, labels));
                    }
                    Ok(_) => {
                        let text = self.loc.t("pick_version_none").replace("{0}", &self.mods_instance().map(|i| i.mc_version).unwrap_or_default());
                        self.picker_message(&text);
                    }
                    Err(e) => self.picker_message(&e),
                }
            }
            UserEvent::ModSearchDone(result) => {
                let results_text = self.loc.t("results_count");
                if let Some((_, s)) = self.mods_window() {
                    s.set_busy(false);
                    match result {
                        Ok((page, found)) if found.items.is_empty() => {
                            s.set_results(page, found);
                            s.set_message("No se encontró nada para esa búsqueda.");
                        }
                        Ok((page, found)) => {
                            let total = found.total;
                            s.set_results(page, found);
                            s.set_message(&results_text.replace("{0}", &total.to_string()));
                        }
                        Err(e) => s.set_message(&e),
                    }
                }
            }
            UserEvent::ModStatus(text) => {
                if let Some((_, s)) = self.mods_window() {
                    s.set_message(&text);
                }
            }
            UserEvent::ModInstalled(result) => {
                self.installing = false;
                if let Some((ctx, s)) = self.mods_window() {
                    s.set_busy(false);
                    s.set_rows(ctx.rows(), None);
                    match &result {
                        Ok(done) if done.is_empty() => s.set_message("Ese mod ya estaba instalado."),
                        Ok(done) => s.set_message(&format!("Instalado: {}.", done.join(", "))),
                        Err(e) => s.set_message(e),
                    }
                }
            }
            UserEvent::ModChosen(path) => {
                self.choosing_sound = false;
                if let Some(path) = path {
                    if let Some((ctx, s)) = self.mods_window() {
                        match mods::add(&ctx.dir, std::path::Path::new(&path)) {
                            Ok(name) => {
                                s.set_rows(ctx.rows(), Some(&name));
                                s.set_message("");
                            }
                            Err(e) => s.set_message(&e),
                        }
                    }
                }
            }
            UserEvent::Duplicated(result) => {
                self.copying = false;
                match result {
                    Ok(name) => {
                        self.reload_instances(Some(name), None);
                        self.screen.set_status("");
                    }
                    Err(e) => self.screen.set_status(e),
                }
            }
            UserEvent::Manifest(result) => {
                let id = self.new_instance_window();
                let events = self.dialog_mut().map(|d| d.set_manifest(result)).unwrap_or_default();
                if let Some(id) = id {
                    self.handle_dialog_events(id, events);
                }
            }
            UserEvent::LoaderVersions { mc, loader, versions } => {
                let id = self.new_instance_window();
                let events = self.dialog_mut().map(|d| d.set_loader_versions(&mc, &loader, versions)).unwrap_or_default();
                if let Some(id) = id {
                    self.handle_dialog_events(id, events);
                }
            }
            UserEvent::DeviceCode(Ok(info)) => {
                let dialog = DialogScreen::device_code(
                    self.ui_theme.clone(),
                    &self.loc.t("dc_title"),
                    &self.loc.t("dc_intro"),
                    &info.verification_uri,
                    &info.user_code,
                    &self.loc.t("dc_waiting"),
                    &self.loc.t("btn_open_page"),
                    &self.loc.t("btn_cancel"),
                );
                self.open_dialog(dialog);
                // Como en el C#: se abre la página de Microsoft sola.
                open_target(&info.verification_uri);
            }
            UserEvent::DeviceCode(Err(error)) => {
                self.login_cancel = None;
                self.accounts_message(&error);
            }
            UserEvent::MicrosoftLogin(result) => {
                self.login_cancel = None;
                let device_windows: Vec<WindowId> = self.children.iter().filter(|c| matches!(&c.kind, ChildKind::Dialog(d) if d.is_device_code())).map(|c| c.win.window.id()).collect();
                for id in device_windows {
                    self.close_child(id);
                }
                match result {
                    Ok(auth_result) => {
                        let manager = AccountManager::new(self.paths.clone());
                        match manager.add_or_update_microsoft(&auth_result) {
                            Ok(account) => {
                                self.make_default_if_better(&manager, &account);
                                self.refresh_accounts();
                                let message = self.loc.tf("acc_added", &[account.username.as_str()]);
                                self.accounts_message(&message);
                            }
                            Err(e) => self.accounts_message(&e),
                        }
                    }
                    Err(e) => {
                        // Cerrar la ventana del código cancela a propósito: eso no es un error.
                        if e != file_downloader::CANCELLED {
                            self.accounts_message(&e);
                        }
                    }
                }
            }
            UserEvent::Message(text) => self.screen.set_status(text),
            UserEvent::Percent(value) => self.screen.set_progress(Some(value)),
            UserEvent::Warning(text) => self.screen.set_status(format!("¡Atención! {text}")),
            UserEvent::Started(_pid) => {
                self.cancel = None;
                self.playing = true;
                self.screen.set_busy(false);
                self.screen.set_progress(None);
                self.screen.set_status(self.loc.t("status_launching"));
                // Con "mantener abierto" apagado, el launcher se esconde mientras se juega y vuelve al cerrar el juego.
                if !self.app_settings.keep_launcher_open {
                    if let Some(w) = self.main_window() {
                        w.set_minimized(true);
                    }
                }
            }
            UserEvent::Failed(error) => {
                self.cancel = None;
                self.screen.set_busy(false);
                self.screen.set_progress(None);
                let text = if self.cancel_requested { self.loc.t("status_cancelled") } else { format!("{} {error}", self.loc.t("error_launch")) };
                self.screen.set_status(text);
            }
            UserEvent::Exited { code, log } => {
                self.playing = false;
                if let Some(w) = self.main_window() {
                    w.set_minimized(false);
                }
                let keep = self.selected_instance().map(|i| i.name.clone());
                self.reload_instances(keep, None);
                let text = if code == 0 {
                    String::new()
                } else {
                    let code_text = code.to_string();
                    format!("{} {}", self.loc.tf("crash_message", &[code_text.as_str()]).trim_end_matches(':'), log.display())
                };
                self.screen.set_status(text);
            }
        }
        self.redraw_if_damaged();
    }

    fn handle_main_events(&mut self, events: Vec<MainEvent>) {
        for event in events {
            match event {
                MainEvent::DragWindow => {
                    if let Some(w) = self.main_window() {
                        let _ = w.drag_window();
                    }
                }
                MainEvent::Minimize => {
                    if let Some(w) = self.main_window() {
                        w.set_minimized(true);
                    }
                }
                MainEvent::Close => self.close_requested = true,
                MainEvent::SelectionChanged(_) => self.update_account_label(),
                MainEvent::PlayRequested | MainEvent::Action(Action::Play) => self.start_launch(),
                MainEvent::SortChanged(index) => {
                    self.app_settings.instance_sort = instance_view::sort_mode(index).to_string();
                    let _ = settings::save(&self.paths, &self.app_settings);
                    let keep = self.selected_instance().map(|i| i.name.clone());
                    self.reload_instances(keep, None);
                }
                MainEvent::GroupChanged(index) => {
                    let groups = instance_view::group_names(&self.all_instances);
                    let name = if index > 0 { groups.get(index - 1).cloned().unwrap_or_default() } else { String::new() };
                    self.app_settings.group_filter = name.clone();
                    let _ = settings::save(&self.paths, &self.app_settings);
                    let keep = self.selected_instance().map(|i| i.name.clone());
                    self.reload_instances(keep, Some(name));
                }
                MainEvent::Menu(action) => self.on_menu(action),
                MainEvent::Action(Action::Settings) => self.open_settings(),
                MainEvent::Action(Action::Accounts) => self.open_accounts(),
                MainEvent::Action(Action::Import) => self.ask_import_file(),
                MainEvent::Action(Action::Vault) => {
                    if self.app_settings.use_windows_file_manager {
                        let dir = self.paths.vault_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        open_folder(&dir);
                    } else if !self.pending.iter().any(|p| matches!(p, Pending::Vault)) && !self.children.iter().any(|c| matches!(c.kind, ChildKind::Vault(_))) {
                        self.pending.push(Pending::Vault);
                    }
                }
                MainEvent::Action(Action::Info) => self.open_info(),
                MainEvent::Action(Action::ImportLauncher) => {
                    let open = self.pending.iter().any(|p| matches!(p, Pending::LauncherImport)) || self.children.iter().any(|c| matches!(c.kind, ChildKind::LauncherImport(_)));
                    if !open {
                        self.pending.push(Pending::LauncherImport);
                    }
                }
                MainEvent::Action(Action::Content) => {
                    let already = self.pending.iter().any(|p| matches!(p, Pending::Content(..))) || self.children.iter().any(|c| matches!(c.kind, ChildKind::Mods(_) | ChildKind::Content(_)));
                    if already {
                        return;
                    }
                    // Sin instancia elegida solo se pueden buscar modpacks (que crean una).
                    if self.selected_instance().is_none() {
                        self.pending.push(Pending::Content(ContentType::ModPack, None));
                        return;
                    }
                    if !self.pending.iter().any(|p| matches!(p, Pending::Content(ContentType::Mod, _))) {
                        self.pending.push(Pending::Content(ContentType::Mod, None));
                    }
                }
                MainEvent::Action(Action::Add) => self.open_new_instance(),
                MainEvent::Action(Action::Remove) => self.ask_delete_instance(),
                MainEvent::Action(Action::Cancel) => {
                    if let Some(cancel) = &self.cancel {
                        cancel.cancel();
                        self.cancel_requested = true;
                        self.screen.set_status(self.loc.t("status_cancelling"));
                    }
                }
                MainEvent::Action(Action::OpenFolder) => {
                    if let Some(instance) = self.selected_instance() {
                        open_folder(&instance.instance_dir(&self.paths));
                    }
                }
                MainEvent::Action(action) => {
                    // Esto todavía no está en la 2.0: se dice claro en vez de no hacer nada.
                    let hint = match action {
                        _ => "Esa parte todavía no está en Velin 2.0.",
                    };
                    self.screen.set_status(hint);
                }
            }
        }
    }

    fn build_settings_screen(&self, settings: &AppSettings, loc: &Localization) -> SettingsScreen {
        SettingsScreen::new(settings, loc, self.languages.clone(), &self.themes, self.ui_theme.clone(), &self.paths)
    }

    fn open_new_instance(&mut self) {
        let dialog = DialogScreen::new_instance(self.ui_theme.clone(), &self.loc, &self.paths, self.app_settings.default_ram_mb, &self.app_settings.default_username);
        self.open_dialog(dialog);
        self.request_manifest();
    }

    /// "Cambiar versión / loader": el mismo diálogo que "Nueva instancia", con lo actual de la instancia ya elegido.
    fn open_change_version(&mut self, instance: &Instance) {
        if self.new_instance_window().is_some() {
            return;
        }
        let dialog = DialogScreen::change_version(self.ui_theme.clone(), &self.loc, &self.paths, instance);
        self.open_dialog(dialog);
        self.request_manifest();
    }

    /// La lista de versiones de Minecraft sale de internet: se pide en otro hilo.
    fn request_manifest(&self) {
        let proxy = self.notifier();
        let client = HttpClient::from_settings(&self.app_settings);
        let paths = self.paths.clone();
        std::thread::spawn(move || {
            let result = MinecraftDownloader::new(client, paths)
                .get_manifest()
                .map(|manifest| manifest.versions.iter().map(|v| (v.id.clone(), v.kind.clone())).collect::<Vec<_>>());
            proxy.send(UserEvent::Manifest(result));
        });
    }

    fn fetch_loader_versions(&self, mc: String, loader: String) {
        let proxy = self.notifier();
        let api = LoaderVersionsApi::new(HttpClient::from_settings(&self.app_settings));
        std::thread::spawn(move || {
            let result = match loader.as_str() {
                "Fabric" => api.fabric(&mc),
                "Quilt" => api.quilt(&mc),
                "Forge" => api.forge(&mc),
                _ => api.neoforge(&mc),
            };
            // Si falla se cuenta como "no hay versiones" (igual que la versión en C#).
            let versions = result.unwrap_or_default();
            proxy.send(UserEvent::LoaderVersions { mc, loader, versions });
        });
    }

    /// Pregunta si se elimina la instancia elegida (o la elimina de una si la confirmación está apagada en Ajustes).
    fn ask_delete_instance(&mut self) {
        if self.copying {
            return;
        }
        let Some(instance) = self.selected_instance().cloned() else {
            return;
        };
        if !self.app_settings.confirm_delete {
            self.delete_instance(&instance.name);
            return;
        }
        let message = self.loc.tf("confirm_delete", &[instance.name.as_str()]);
        let dialog = DialogScreen::confirm(self.ui_theme.clone(), "Velin", &message, &self.loc.t("ctx_delete"), &self.loc.t("btn_cancel"), &format!("delete:{}", instance.name));
        self.open_dialog(dialog);
    }

    fn delete_instance(&mut self, name: &str) {
        let Some(instance) = self.all_instances.iter().find(|i| i.name == name).cloned() else {
            return;
        };
        // Los mundos se copian antes de borrar (las copias quedan fuera de la instancia, en data/backups).
        if !self.backup_gate(&instance, "delete", AfterBackup::DeleteInstance(name.to_string())) {
            return;
        }
        match instances::delete(&self.paths, &instance) {
            Ok(()) => {
                self.reload_instances(None, None);
                self.screen.set_status("");
            }
            Err(e) => self.screen.set_status(e),
        }
    }

    // ───────── Menú del clic derecho ─────────

    fn on_menu(&mut self, action: MenuAction) {
        let Some(instance) = self.selected_instance().cloned() else {
            return;
        };
        let changes_folder = matches!(action, MenuAction::Duplicate | MenuAction::Rename | MenuAction::Delete | MenuAction::ChangeVersion | MenuAction::UpdateModpack);
        if changes_folder && (self.playing || self.copying) {
            self.screen.set_status("Esperá a que se cierre el juego o termine la copia.");
            return;
        }
        match action {
            MenuAction::Delete => self.ask_delete_instance(),
            MenuAction::ViewLog => {
                let log = instance.instance_dir(&self.paths).join("velin-launch.log");
                if log.is_file() {
                    // Con el Bloc de notas: no depende de qué programa abra los ".log" ni de los símbolos del nombre.
                    #[cfg(windows)]
                    let _ = std::process::Command::new("notepad").arg(&log).spawn();
                    #[cfg(not(windows))]
                    open_target(&log.to_string_lossy());
                } else {
                    self.screen.set_status("Esta instancia todavía no tiene log: se crea al jugar.");
                }
            }
            MenuAction::CheckModUpdates => {
                if !self.pending.iter().any(|p| matches!(p, Pending::Content(ContentType::Mod, _))) && !self.children.iter().any(|c| matches!(c.kind, ChildKind::Mods(_))) {
                    self.pending.push(Pending::Content(ContentType::Mod, None));
                }
                let _ = self.proxy.send_event(UserEvent::StartUpdateCheck);
            }
            MenuAction::Rename => self.ask_instance_text("rename", "ctx_rename", &instance.name, &instance.name),
            MenuAction::Duplicate => self.ask_instance_text("duplicate", "ctx_duplicate", &instance.name, &format!("{} (2)", instance.name)),
            MenuAction::LaunchOptions => {
                if !self.pending.iter().any(|p| matches!(p, Pending::LaunchOptions(_))) && !self.children.iter().any(|c| matches!(c.kind, ChildKind::LaunchOptions(_))) {
                    self.pending.push(Pending::LaunchOptions(instance.name.clone()));
                }
            }
            MenuAction::ChangeVersion => self.open_change_version(&instance),
            MenuAction::Information => self.open_info(),
            MenuAction::UpdateModpack => {
                if !modpack_installer::can_update(&self.paths, &instance) {
                    let text = self.loc.t("mpu_not_available");
                    self.screen.set_status(text);
                    return;
                }
                let source = if instance.modpack_source.eq_ignore_ascii_case("curseforge") { ContentSource::CurseForge } else { ContentSource::Modrinth };
                self.version_for_pack = true;
                self.version_update = Some(instance.name.clone());
                self.screen.set_status("Buscando versiones...");
                let project = ContentProject { source, id: instance.modpack_project_id.clone(), title: instance.name.clone(), author: String::new(), description: String::new(), downloads: 0, url: String::new() };
                let (key, proxy) = (self.app_settings.curse_forge_api_key.clone(), self.notifier());
                std::thread::spawn(move || {
                    let result = mod_browser::pack_versions(project.source, &project.id, &key).map(|v| (project, v));
                    proxy.send(UserEvent::ModVersions(result));
                });
            }
            MenuAction::Export => {
                if !self.choosing_sound {
                    self.choosing_sound = true;
                    let (name, proxy) = (instance.name.clone(), self.notifier());
                    std::thread::spawn(move || {
                        let path = save_file(0, &format!("{}\0*.zip\0\0", "Instancia de Velin (*.zip)"), &format!("{name}.zip"));
                        proxy.send(UserEvent::ExportPath(name, path));
                    });
                }
            }
            MenuAction::Shortcut => {
                let message = format!("¿Dónde querés el acceso directo de «{}»?", instance.name);
                let dialog = DialogScreen::choice(self.ui_theme.clone(), &self.loc.t("shortcut_where_title"), &message, "Escritorio", "Menú Inicio", &self.loc.t("btn_cancel"), &format!("shortcut:{}", instance.name));
                self.open_dialog(dialog);
            }
            MenuAction::Backups => {
                if !self.pending.iter().any(|p| matches!(p, Pending::Backups(_))) && !self.children.iter().any(|c| matches!(c.kind, ChildKind::Backups(_))) {
                    self.pending.push(Pending::Backups(instance.name.clone()));
                }
            }
            MenuAction::MoveToGroup => self.ask_instance_text("group", "ctx_group", &instance.name, &instance.group),
        }
    }

    fn ask_instance_text(&mut self, what: &str, key: &str, name: &str, initial: &str) {
        let label = self.loc.t(key).trim_end_matches('.').to_string();
        let message = format!("{label}: {name}");
        let accept = if what == "duplicate" { label.clone() } else { self.loc.t("btn_save") };
        let dialog = DialogScreen::prompt(self.ui_theme.clone(), "Velin", &message, initial, &accept, &self.loc.t("btn_cancel"), &format!("{what}:{name}"));
        self.open_dialog(dialog);
    }

    fn apply_instance_prompt(&mut self, what: &str, name: &str, value: &str) {
        let Some(mut instance) = self.all_instances.iter().find(|i| i.name == name).cloned() else {
            return;
        };
        match what {
            "rename" => match instances::rename(&self.paths, &instance, value) {
                Ok(renamed) => {
                    self.reload_instances(Some(renamed.name), None);
                    self.screen.set_status("");
                }
                Err(e) => self.screen.set_status(e),
            },
            "group" => {
                instance.group = value.trim().to_string();
                match instance.save(&self.paths) {
                    Ok(()) => self.reload_instances(Some(instance.name.clone()), None),
                    Err(e) => self.screen.set_status(format!("No se pudo guardar: {e}")),
                }
            }
            "duplicate" => {
                // Copiar mundos y mods puede tardar: va en otro hilo.
                self.copying = true;
                self.screen.set_status("Duplicando la instancia...");
                let (paths, value) = (self.paths.clone(), value.to_string());
                let proxy = self.notifier();
                std::thread::spawn(move || {
                    let result = instances::duplicate(&paths, &instance, &value).map(|copy| copy.name);
                    proxy.send(UserEvent::Duplicated(result));
                });
            }
            _ => {}
        }
    }

    // ───────── Ventanas ─────────

    fn main_window(&self) -> Option<&Arc<Window>> {
        self.main.as_ref().map(|m| &m.window)
    }

    fn mark_main_full(&mut self) {
        if let Some(m) = self.main.as_mut() {
            m.force_full = true;
        }
    }

    /// La ventana de "Nueva instancia" (si está abierta).
    fn new_instance_window(&self) -> Option<WindowId> {
        self.children.iter().find(|c| matches!(&c.kind, ChildKind::Dialog(d) if d.is_new_instance())).map(|c| c.win.window.id())
    }

    /// La ventanita de "Nueva instancia" (a ella van las respuestas de internet).
    fn dialog_mut(&mut self) -> Option<&mut DialogScreen> {
        self.children.iter_mut().find_map(|c| match &mut c.kind {
            ChildKind::Dialog(d) if d.is_new_instance() => Some(d),
            _ => None,
        })
    }

    fn settings_mut(&mut self) -> Option<&mut SettingsScreen> {
        self.children.iter_mut().find_map(|c| match &mut c.kind {
            ChildKind::Settings(s) => Some(s),
            _ => None,
        })
    }

    /// Pide un redibujo de todas las ventanas que tienen algo para redibujar.
    fn redraw_if_damaged(&self) {
        if let Some(m) = &self.main {
            if m.force_full || self.screen.has_damage() {
                m.window.request_redraw();
            }
        }
        for c in &self.children {
            if c.win.force_full || c.kind.has_damage() {
                c.win.window.request_redraw();
            }
        }
    }

    /// Crea una ventana sin bordes (la barra de título la dibuja Velin) con su superficie de dibujo.
    fn make_win(&self, event_loop: &ActiveEventLoop, attributes: winit::window::WindowAttributes) -> Option<Win> {
        let window = match event_loop.create_window(attributes.with_visible(false)) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("No se pudo crear la ventana: {e}");
                return None;
            }
        };
        // Se muestra, pero sin que se vea nada hasta que tenga su primer dibujo (ver `reveal`).
        hide_until_drawn(&window);
        window.set_visible(true);
        // winit reescribe el estilo de la ventana al mostrarla y le saca la transparencia: se vuelve a poner.
        hide_until_drawn(&window);
        let context = self.context.as_ref()?;
        let surface = match softbuffer::Surface::new(context, window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("No se pudo crear la superficie de dibujo: {e}");
                return None;
            }
        };
        // Para escribir con métodos de entrada (por ejemplo japonés o chino) y recibir el texto ya compuesto.
        window.set_ime_allowed(true);
        window.request_redraw();
        Some(Win { window, surface, force_full: true, mouse: (0.0, 0.0), text_cursor: false, fade: None })
    }

    /// Abre las ventanas hijas que quedaron pedidas.
    fn flush_pending(&mut self, event_loop: &ActiveEventLoop) {
        if self.main.is_none() {
            return;
        }
        while !self.pending.is_empty() {
            let pending = self.pending.remove(0);
            let (kind, title) = match pending {
                Pending::Settings => (ChildKind::Settings(self.build_settings_screen(&self.app_settings.clone(), &self.loc)), self.loc.t("settings_title")),
                Pending::Accounts => {
                    let (accounts, default_id) = self.accounts_data();
                    (ChildKind::Accounts(AccountsScreen::new(self.ui_theme.clone(), &self.loc, accounts, &default_id)), self.loc.t("acc_title"))
                }
                Pending::Versions(project, hint, labels) => {
                    let title = project.clone();
                    (ChildKind::Versions(VersionScreen::new(self.ui_theme.clone(), &self.loc, &project, &hint, labels)), title)
                }
                Pending::Content(kind, world) => {
                    let Some(built) = self.build_content_child(kind, world.as_deref()) else { continue };
                    built
                }
                Pending::LauncherImport => {
                    let mut screen = LauncherImportScreen::new(self.ui_theme.clone(), &self.loc);
                    screen.set_message("Buscando instancias...");
                    // Recorrer las carpetas puede tardar: va en otro hilo.
                    let proxy = self.notifier();
                    std::thread::spawn(move || proxy.send(UserEvent::LauncherFound(launcher_import::detect_all())));
                    (ChildKind::LauncherImport(screen), self.loc.t("imp_title"))
                }
                Pending::Vault => {
                    let mut screen = VaultScreen::new(self.ui_theme.clone(), &self.loc);
                    let root = self.paths.vault_dir();
                    let _ = std::fs::create_dir_all(&root);
                    screen.set_entries(vault::list(&root));
                    (ChildKind::Vault(screen), self.loc.t("vault_title"))
                }
                Pending::Info(name) => {
                    let Some(instance) = self.all_instances.iter().find(|i| i.name == name).cloned() else { continue };
                    let folder = instance.instance_dir(&self.paths);
                    let recommended = velin_core::services::system_info::memory().map_or(0, velin_core::services::system_info::recommended_max_ram_mb);
                    let screen = InfoScreen::new(self.ui_theme.clone(), &self.loc, &instance, &folder.display().to_string(), recommended);
                    // Sumar el tamaño de todos los archivos puede tardar: va en otro hilo.
                    let proxy = self.notifier();
                    std::thread::spawn(move || proxy.send(UserEvent::InfoSize(vault::format_size(vault::dir_size(&folder)))));
                    (ChildKind::Info(screen), self.loc.t("info_title").replace("{0}", &name))
                }
                Pending::Backups(name) => {
                    let Some(instance) = self.all_instances.iter().find(|i| i.name == name).cloned() else { continue };
                    let screen = BackupsScreen::new(self.ui_theme.clone(), &self.loc, &name, backups::list_backups(&self.paths, &instance));
                    (ChildKind::Backups(screen), self.loc.t("bk_title").replace("{0}", &name))
                }
                Pending::LaunchOptions(name) => {
                    let Some(instance) = self.all_instances.iter().find(|i| i.name == name).cloned() else { continue };
                    let accounts = AccountManager::new(self.paths.clone()).load_all().into_iter().map(|a| (a.id.clone(), a.display())).collect();
                    let javas = velin_core::services::java_info::scan_system(&self.paths).into_iter().map(|j| (j.label(), j.exe_path.to_string_lossy().to_string())).collect();
                    // Graal y Semeru todavía no se instalan desde Velin 2.0: no hay ninguno disponible.
                    let screen = LaunchOptionsScreen::new(self.ui_theme.clone(), &self.loc, &instance, accounts, javas, false, false);
                    (ChildKind::LaunchOptions(screen), self.loc.t("lo_title").replace("{0}", &name))
                }
                Pending::Details(project) => {
                    let title = project.title.clone();
                    (ChildKind::Details(DetailsScreen::new(self.ui_theme.clone(), &self.loc, &project)), title)
                }
                Pending::Dialog(d) => (ChildKind::Dialog(d), "Velin".to_string()),
            };
            self.open_child(event_loop, kind, &title);
        }
    }

    /// Abre una ventana hija centrada sobre la principal. La principal sigue usable: se pueden tener abiertas varias a la vez.
    fn open_child(&mut self, event_loop: &ActiveEventLoop, kind: ChildKind, title: &str) {
        let (w, h) = kind.size();
        let Some(main) = self.main.as_ref() else { return };
        let mut attributes = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(w as f64, h as f64))
            .with_resizable(false)
            .with_decorations(false)
            .with_window_icon(Icon::from_rgba(RgbaImage::velin_icon().rgba, 64, 64).ok());
        // Centrada sobre la ventana principal (en píxeles reales).
        if let Ok(position) = main.window.outer_position() {
            let size = main.window.outer_size();
            let scale = main.window.scale_factor();
            let x = position.x + ((size.width as f64 - w as f64 * scale) / 2.0) as i32;
            let y = position.y + ((size.height as f64 - h as f64 * scale) / 2.0) as i32;
            attributes = attributes.with_position(PhysicalPosition::new(x, y));
        }
        // En Windows la principal es la "dueña": la hija queda siempre arriba de ella y no aparece en la barra de tareas.
        #[cfg(windows)]
        {
            if let Ok(handle) = main.window.window_handle() {
                if let RawWindowHandle::Win32(h) = handle.as_raw() {
                    attributes = attributes.with_owner_window(h.hwnd.get());
                }
            }
        }
        let Some(mut win) = self.make_win(event_loop, attributes) else { return };
        {
            // El primer cuadro se dibuja ya mismo, antes de que la ventana se vea.
            let App { text, fonts, .. } = &mut *self;
            render(&mut win, None, |canvas, region| kind.draw(canvas, text, *fonts, region));
        }
        appear(&mut win);
        win.window.focus_window();
        self.children.push(Child { win, kind });
    }

    /// Si ya hay una ventana hija de ese tipo, le da el foco y devuelve `true` (así no se abren dos iguales).
    fn focus_existing(&self, same_kind: impl Fn(&ChildKind) -> bool) -> bool {
        match self.children.iter().find(|c| same_kind(&c.kind)) {
            Some(c) => {
                c.win.window.focus_window();
                true
            }
            None => false,
        }
    }

    fn drag_child(&self, id: WindowId) {
        if let Some(c) = self.children.iter().find(|c| c.win.window.id() == id) {
            let _ = c.win.window.drag_window();
        }
    }

    fn minimize_all(&self) {
        if let Some(w) = self.main_window() {
            w.set_minimized(true);
        }
    }

    /// Cierra una ventana hija y le devuelve el foco a la que quedó abajo.
    fn close_child(&mut self, id: WindowId) {
        let Some(index) = self.children.iter().position(|c| c.win.window.id() == id) else { return };
        // Si era el código de Microsoft, se corta el inicio de sesión que estaba esperando.
        if let ChildKind::Dialog(d) = &self.children[index].kind {
            if d.is_device_code() {
                if let Some(token) = self.login_cancel.take() {
                    token.cancel();
                }
            }
        }
        self.children.remove(index);
        match self.children.last() {
            Some(c) => c.win.window.focus_window(),
            None => {
                if let Some(m) = &self.main {
                    m.window.focus_window();
                }
            }
        }
        self.mark_main_full();
        self.redraw_if_damaged();
    }

    // ───────── Ajustes ─────────

    fn open_settings(&mut self) {
        if self.focus_existing(|k| matches!(k, ChildKind::Settings(_))) || self.pending.iter().any(|p| matches!(p, Pending::Settings)) {
            return;
        }
        self.pending.push(Pending::Settings);
    }

    /// Reacciona a lo que pasó en la ventana de Ajustes.
    fn handle_settings_events(&mut self, id: WindowId, events: Vec<SettingsEvent>) {
        for event in events {
            match event {
                SettingsEvent::SoundChanged => self.apply_sound(),
                SettingsEvent::ChooseSound => {
                    if !self.choosing_sound {
                        self.choosing_sound = true;
                        let owner = self.children.iter().find(|c| c.win.window.id() == id).map_or(0, |c| window_handle(&c.win.window));
                        let proxy = self.notifier();
                        // En otro hilo: el diálogo de Windows frena todo hasta que se cierra.
                        std::thread::spawn(move || {
                            let path = pick_file(owner, "WAV (*.wav)\0*.wav\0\0");
                            proxy.send(UserEvent::SoundChosen(path));
                        });
                    }
                }
                SettingsEvent::CheckUpdates => {
                    let text = self.loc.t("upd_title");
                    if let Some(s) = self.settings_mut() {
                        s.set_message(&format!("{text}..."));
                    }
                    self.check_updates(true);
                }
                SettingsEvent::DragWindow => self.drag_child(id),
                SettingsEvent::Minimize => self.minimize_all(),
                SettingsEvent::Close => {
                    // Lo último que se escribió se guarda al cerrar.
                    if self.autosave(true) {
                        self.close_child(id);
                    }
                    return;
                }
                SettingsEvent::OpenUrl(url) => open_target(&url),
                SettingsEvent::OpenDataFolder => open_target(&self.paths.data_dir().to_string_lossy()),
                // Elegir otro tema lo muestra en el acto (si no se guarda, al cerrar vuelve el de antes).
                SettingsEvent::ThemeChanged => {
                    let name = self.settings_mut().and_then(|s| s.selected_theme_name());
                    if let Some(name) = name {
                        let preview = self.theme_named(&name);
                        if let Some(s) = self.settings_mut() {
                            s.set_theme(preview);
                        }
                    }
                }
                // Lo mismo con el idioma: la pantalla se arma de nuevo en el idioma elegido, con todo lo que ya se había cambiado.
                SettingsEvent::LanguageChanged => {
                    let base = self.app_settings.clone();
                    let (code, snapshot, section, theme_name) = {
                        let Some(old) = self.settings_mut() else { return };
                        let Some(code) = old.selected_language() else { return };
                        (code, old.snapshot(&base), old.section(), old.selected_theme_name())
                    };
                    let theme = theme_name.map(|n| self.theme_named(&n));
                    let loc = Localization::load(Some(&code), &self.paths.built_in_lang_dir(), &self.paths.user_lang_dir());
                    let mut screen = self.build_settings_screen(&snapshot, &loc);
                    if let Some(theme) = theme {
                        screen.set_theme(theme);
                    }
                    screen.select_section(section);
                    screen.mark_all();
                    if let Some(child) = self.children.iter_mut().find(|c| matches!(c.kind, ChildKind::Settings(_))) {
                        child.kind = ChildKind::Settings(screen);
                        child.win.force_full = true;
                    }
                }
            }
        }
    }

    /// Guarda los ajustes y los aplica en el acto: idioma, tema y estilo de la ventana (nueva o legacy), sin reiniciar.
    /// Aplica y guarda lo que se cambió en Ajustes. Si algo está mal escrito (el proxy) no guarda nada: con `report`, además
    /// lleva a esa sección y lo dice. Devuelve false en ese caso.
    fn autosave(&mut self, report: bool) -> bool {
        let base = self.app_settings.clone();
        let Some(s) = self.settings_mut() else { return true };
        let collected = if report { s.collect(&base) } else { s.try_collect(&base) };
        let new_settings = match collected {
            Ok(new_settings) => new_settings,
            Err(message) => {
                if report {
                    s.set_message(&message);
                }
                return false;
            }
        };
        if new_settings == base {
            return true;
        }
        if let Err(e) = settings::save(&self.paths, &new_settings) {
            if let Some(s) = self.settings_mut() {
                s.set_message(&format!("No se pudo guardar: {e}"));
            }
            return false;
        }
        self.app_settings = new_settings;
        velin_ui::set_animations(self.app_settings.animations);
        self.click.set(&self.app_settings.click_sound_path, self.app_settings.click_volume);
        let code = language::effective_code(&self.app_settings.language, &self.languages, system_culture().as_deref());
        self.loc = Localization::load(Some(&code), &self.paths.built_in_lang_dir(), &self.paths.user_lang_dir());
        self.ui_theme = self.theme_named(&self.app_settings.theme_name.clone());
        self.rebuild_screen();
        self.redraw_if_damaged();
        true
    }

    // ───────── Cuentas ─────────

    fn open_accounts(&mut self) {
        if self.focus_existing(|k| matches!(k, ChildKind::Accounts(_))) || self.pending.iter().any(|p| matches!(p, Pending::Accounts)) {
            return;
        }
        self.pending.push(Pending::Accounts);
    }

    fn accounts_data(&self) -> (Vec<Account>, String) {
        (AccountManager::new(self.paths.clone()).load_all(), self.app_settings.default_account_id.clone())
    }

    /// Vuelve a leer las cuentas del disco y actualiza la ventana de Cuentas (si está abierta) y el "Cuenta: ..." de la principal.
    fn refresh_accounts(&mut self) {
        let (accounts, default_id) = self.accounts_data();
        for c in &mut self.children {
            if let ChildKind::Accounts(a) = &mut c.kind {
                a.set_accounts(accounts.clone(), &default_id);
            }
        }
        self.update_account_label();
    }

    fn accounts_message(&mut self, text: &str) {
        for c in &mut self.children {
            if let ChildKind::Accounts(a) = &mut c.kind {
                a.set_message(text);
            }
        }
    }

    /// Si la cuenta recién agregada conviene como predeterminada (ver `default_after_adding`), la deja así y lo guarda.
    fn make_default_if_better(&mut self, manager: &AccountManager, account: &Account) {
        let all = manager.load_all();
        if let Some(id) = default_after_adding(&self.app_settings.default_account_id, &all, account) {
            self.app_settings.default_account_id = id;
            let _ = settings::save(&self.paths, &self.app_settings);
        }
    }

    fn handle_accounts_events(&mut self, id: WindowId, events: Vec<AccountsEvent>) {
        for event in events {
            match event {
                AccountsEvent::DragWindow => self.drag_child(id),
                AccountsEvent::Minimize => self.minimize_all(),
                AccountsEvent::Close => {
                    self.close_child(id);
                    return;
                }
                AccountsEvent::AddOffline => {
                    self.accounts_message("");
                    let dialog = DialogScreen::prompt(
                        self.ui_theme.clone(),
                        &self.loc.t("acc_add_offline"),
                        &self.loc.t("acc_offline_prompt"),
                        "",
                        &self.loc.t("btn_ok"),
                        &self.loc.t("btn_cancel"),
                        "offline_name",
                    );
                    self.open_dialog(dialog);
                }
                AccountsEvent::AddMicrosoft => self.start_microsoft_login(),
                AccountsEvent::Remove(account_id) => {
                    let manager = AccountManager::new(self.paths.clone());
                    if let Some(account) = manager.get(&account_id) {
                        let message = self.loc.tf("acc_confirm_remove", &[account.display().as_str()]);
                        let dialog = DialogScreen::confirm(self.ui_theme.clone(), &self.loc.t("acc_title"), &message, &self.loc.t("acc_remove"), &self.loc.t("btn_cancel"), &format!("remove_account:{account_id}"));
                        self.open_dialog(dialog);
                    }
                }
                AccountsEvent::MakeDefault(account_id) => {
                    self.app_settings.default_account_id = account_id;
                    let _ = settings::save(&self.paths, &self.app_settings);
                    self.refresh_accounts();
                }
            }
        }
    }

    /// Agrega una cuenta offline (3 a 16 letras, números o guion bajo, como el C#).
    fn add_offline_account(&mut self, name: &str) {
        let valid = (3..=16).contains(&name.chars().count()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            let message = self.loc.t("acc_invalid_name");
            self.accounts_message(&message);
            return;
        }
        let manager = AccountManager::new(self.paths.clone());
        match manager.add_offline(name) {
            Ok(account) => {
                self.make_default_if_better(&manager, &account);
                self.refresh_accounts();
                let message = self.loc.tf("acc_added", &[account.username.as_str()]);
                self.accounts_message(&message);
            }
            Err(e) => self.accounts_message(&e),
        }
    }

    fn remove_account(&mut self, account_id: &str) {
        let manager = AccountManager::new(self.paths.clone());
        if let Err(e) = manager.remove(account_id) {
            self.accounts_message(&e);
            return;
        }
        if self.app_settings.default_account_id == account_id {
            self.app_settings.default_account_id = String::new();
            let _ = settings::save(&self.paths, &self.app_settings);
        }
        self.refresh_accounts();
    }

    /// Pide el código a Microsoft en otro hilo y espera (en ese mismo hilo) a que el usuario inicie sesión en el navegador.
    fn start_microsoft_login(&mut self) {
        if self.login_cancel.is_some() {
            return;
        }
        self.accounts_message("");
        let cancel = CancelToken::new();
        self.login_cancel = Some(cancel.clone());
        let proxy = self.notifier();
        let auth = MicrosoftAuth::new(HttpClient::from_settings(&self.app_settings), &MicrosoftAuth::resolve_client_id(&self.app_settings.microsoft_client_id));
        std::thread::spawn(move || {
            let send = |event: UserEvent| {
                proxy.send(event);
            };
            match auth.start_device_flow() {
                Ok(info) => {
                    send(UserEvent::DeviceCode(Ok(info.clone())));
                    let result = auth.complete_device_flow(&info, &cancel);
                    send(UserEvent::MicrosoftLogin(result));
                }
                Err(e) => send(UserEvent::DeviceCode(Err(e))),
            }
        });
    }

    // ───────── Mods ─────────

    /// La ventana de Mods abierta y la carpeta de mods que muestra.
    fn mods_window(&mut self) -> Option<(ModsCtx, &mut ModsScreen)> {
        let screen = self.children.iter_mut().find_map(|c| if let ChildKind::Mods(s) = &mut c.kind { Some(s) } else { None })?;
        let instance = self.all_instances.iter().find(|i| i.name == screen.instance)?.clone();
        let ctx = ModsCtx { dir: instance.mods_dir(&self.paths), paths: self.paths.clone(), instance };
        Some((ctx, screen))
    }

    fn mods_instance(&self) -> Option<Instance> {
        let name = self.children.iter().find_map(|c| if let ChildKind::Mods(s) = &c.kind { Some(s.instance.clone()) } else { None })?;
        self.all_instances.iter().find(|i| i.name == name).cloned()
    }

    /// Busca en Modrinth o CurseForge, en otro hilo, mods para la ventana de Mods.
    fn start_mod_search(&mut self, request: SearchRequest) {
        let key = self.app_settings.curse_forge_api_key.clone();
        if let Some((_, s)) = self.mods_window() {
            s.set_busy(true);
            s.set_message("Buscando...");
        }
        let proxy = self.notifier();
        std::thread::spawn(move || {
            let result = mod_browser::search(&request, &key).map(|page| (request.page, page));
            proxy.send(UserEvent::ModSearchDone(result));
        });
    }

    fn start_load_categories(&mut self, source: ContentSource) {
        let key = self.app_settings.curse_forge_api_key.clone();
        let proxy = self.notifier();
        std::thread::spawn(move || {
            let result = mod_browser::categories(source, ContentType::Mod, &key);
            proxy.send(UserEvent::ModCategories(result));
        });
    }

    /// Trae las versiones del mod para elegir una.
    fn start_pick_version(&mut self, project: ContentProject) {
        let Some(instance) = self.mods_instance() else { return };
        let key = self.app_settings.curse_forge_api_key.clone();
        self.version_for_pack = false;
        self.version_update = None;
        if let Some((_, s)) = self.mods_window() {
            s.set_busy(true);
            s.set_message("Buscando versiones...");
        }
        let proxy = self.notifier();
        std::thread::spawn(move || {
            let result = mod_browser::versions(project.source, &project.id, &instance, &key).map(|v| (project, v));
            proxy.send(UserEvent::ModVersions(result));
        });
    }

    /// Baja y decodifica una imagen (la primera dirección que ande) en otro hilo.
    fn spawn_image(&mut self, slot: ImageSlot, urls: Vec<String>) {
        let (client, proxy) = (HttpClient::from_settings(&self.app_settings), self.notifier());
        std::thread::spawn(move || {
            // Igual que en el C#: primero la dirección principal y, si no anda, la de respaldo. 8 MB de tope y 900 píxeles de lado.
            let mut reasons = Vec::new();
            let mut found = None;
            for url in urls.iter().filter(|u| velin_core::services::project_details::is_safe_url(u)) {
                match client.get_bytes(url, 8 * 1024 * 1024) {
                    Ok(bytes) => match velin_ui::RgbaImage::try_decode(&bytes, 900) {
                        Ok(image) => {
                            found = Some(image);
                            break;
                        }
                        Err(e) => reasons.push(e),
                    },
                    Err(e) => reasons.push(format!("descarga: {e}")),
                }
            }
            let image = found.ok_or_else(|| reasons.join("; "));
            proxy.send(UserEvent::DetailImage(slot, image));
        });
    }

    // ───────── Contenido (resource packs, shaders y datapacks) ─────────

    /// La ventana de contenido abierta, con su instancia y su tipo.
    fn content_info(&self) -> Option<(String, Option<Instance>, ContentType)> {
        let (name, kind) = self.children.iter().find_map(|c| if let ChildKind::Content(s) = &c.kind { Some((s.instance.clone(), s.kind)) } else { None })?;
        let instance = self.all_instances.iter().find(|i| i.name == name).cloned();
        Some((name, instance, kind))
    }

    fn content_window(&mut self) -> Option<(ContentCtx, &mut ContentScreen)> {
        let (_, instance, kind) = self.content_info()?;
        if instance.is_none() && kind != ContentType::ModPack {
            return None;
        }
        let screen = self.children.iter_mut().find_map(|c| if let ChildKind::Content(s) = &mut c.kind { Some(s) } else { None })?;
        let dir = instance.as_ref().and_then(|i| content_installer::content_dir(&self.paths, i, kind, screen.world().as_deref()));
        Some((ContentCtx { dir, kind }, screen))
    }

    fn handle_content_event_any(&mut self, event: ContentEvent) {
        if let Some(id) = self.children.iter().find(|c| matches!(c.kind, ChildKind::Content(_))).map(|c| c.win.window.id()) {
            self.handle_content_event(id, event);
        }
    }

    fn handle_content_event(&mut self, id: WindowId, event: ContentEvent) {
        match event {
            ContentEvent::DragWindow => self.drag_child(id),
            ContentEvent::Minimize => self.minimize_all(),
            ContentEvent::Close => self.close_child(id),
            ContentEvent::Search(request) => {
                let key = self.app_settings.curse_forge_api_key.clone();
                if let Some((_, s)) = self.content_window() {
                    s.set_busy(true);
                    s.set_message("Buscando...");
                }
                let proxy = self.notifier();
                std::thread::spawn(move || {
                    let result = mod_browser::search(&request, &key).map(|page| (request.page, page));
                    proxy.send(UserEvent::ContentSearchDone(result));
                });
            }
            ContentEvent::LoadCategories(source) => {
                let Some((_, _, kind)) = self.content_info() else { return };
                let key = self.app_settings.curse_forge_api_key.clone();
                let proxy = self.notifier();
                std::thread::spawn(move || {
                    let result = mod_browser::categories(source, kind, &key);
                    proxy.send(UserEvent::ContentCategories(result));
                });
            }
            ContentEvent::SwitchKind(index) => self.switch_content_kind(id, index),
            ContentEvent::PickVersion(project) => {
                let key = self.app_settings.curse_forge_api_key.clone();
                self.version_for_pack = true;
                self.version_update = None;
                if let Some((_, s)) = self.content_window() {
                    s.set_busy(true);
                    s.set_message("Buscando versiones...");
                }
                let proxy = self.notifier();
                std::thread::spawn(move || {
                    let result = mod_browser::pack_versions(project.source, &project.id, &key).map(|v| (project, v));
                    proxy.send(UserEvent::ModVersions(result));
                });
            }
            ContentEvent::Details(project) => self.show_details(project),
            ContentEvent::Install { source, project_id, title, name } => {
                if self.installing {
                    return;
                }
                let no_worlds = self.loc.t("cb_no_worlds");
                let defaults = (self.app_settings.default_ram_mb, self.app_settings.default_username.clone());
                let mc_version = self.content_info().and_then(|(_, i, _)| i).map(|i| i.mc_version).unwrap_or_default();
                let Some((ctx, s)) = self.content_window() else { return };
                if ctx.kind == ContentType::ModPack {
                    s.set_busy(true);
                    let (paths, key, proxy) = (self.paths.clone(), self.app_settings.curse_forge_api_key.clone(), self.notifier());
                    self.installing = true;
                    std::thread::spawn(move || {
                        let send = |event: UserEvent| {
                            proxy.send(event);
                        };
                        let mut status = |t: &str| send(UserEvent::ContentStatus(t.to_string()));
                        let result = match source {
                            ContentSource::Modrinth => modpack_installer::install_modrinth(&paths, (defaults.0, &defaults.1), &project_id, &title, &name, None, &mut status),
                            ContentSource::CurseForge => match project_id.parse::<i32>() {
                                Ok(id) => modpack_installer::install_curseforge(&paths, (defaults.0, &defaults.1), &key, id, &title, &name, None, &mut status),
                                Err(_) => Err("Número de proyecto inválido.".to_string()),
                            },
                        };
                        send(UserEvent::ModpackInstalled(result));
                    });
                    return;
                }
                let Some(dir) = ctx.dir.clone() else {
                    s.set_message(&no_worlds);
                    return;
                };
                s.set_busy(true);
                let (mc, key, proxy) = (mc_version, self.app_settings.curse_forge_api_key.clone(), self.notifier());
                self.installing = true;
                std::thread::spawn(move || {
                    let send = |event: UserEvent| {
                        proxy.send(event);
                    };
                    let result = content_installer::install(source, &project_id, &dir, &mc, &key, &mut |t| send(UserEvent::ContentStatus(t.to_string())));
                    send(UserEvent::ContentInstalled(result));
                });
            }
            ContentEvent::Remove(name) => {
                if let Some((ctx, s)) = self.content_window() {
                    if let Some(dir) = &ctx.dir {
                        match content_installer::remove(dir, &name) {
                            Ok(()) => {
                                s.set_installed(content_installer::installed(dir));
                                s.set_message("");
                            }
                            Err(e) => s.set_message(&e),
                        }
                    }
                }
            }
            ContentEvent::OpenFolder => {
                if let Some((ctx, _)) = self.content_window() {
                    if let Some(dir) = ctx.dir {
                        let _ = std::fs::create_dir_all(&dir);
                        open_folder(&dir);
                    }
                }
            }
            ContentEvent::WorldChanged(_) => {
                if let Some((ctx, s)) = self.content_window() {
                    s.set_installed(ctx.dir.as_deref().map(content_installer::installed).unwrap_or_default());
                }
            }
        }
    }

    /// Abre la ventana de detalles de un mod y pide los datos en otro hilo.
    fn show_details(&mut self, project: ContentProject) {
        let key = self.app_settings.curse_forge_api_key.clone();
        let proxy = self.notifier();
        self.pending.push(Pending::Details(project.clone()));
        std::thread::spawn(move || {
            let result = project_details::fetch(&project, &key);
            proxy.send(UserEvent::ModDetails(result));
        });
    }

    /// Instala el mod elegido (con sus dependencias) en otro hilo.
    fn start_mod_install(&mut self, source: ContentSource, project_id: String, title: String) {
        let Some(instance) = self.mods_instance() else { return };
        if self.installing {
            return;
        }
        self.installing = true;
        if let Some((_, s)) = self.mods_window() {
            s.set_busy(true);
        }
        let (paths, key, proxy) = (self.paths.clone(), self.app_settings.curse_forge_api_key.clone(), self.notifier());
        std::thread::spawn(move || {
            let send = |event: UserEvent| {
                proxy.send(event);
            };
            let mut status = |s: &str| send(UserEvent::ModStatus(s.to_string()));
            let result = match source {
                ContentSource::Modrinth => mod_installer::install(&Modrinth::new(), &paths, &instance, &project_id, &title, &mut status),
                ContentSource::CurseForge => match (CurseForge::new(&key), project_id.parse::<i32>()) {
                    (Ok(cf), Ok(id)) => mod_installer::install_curseforge(&cf, &paths, &instance, id, &title, &mut status),
                    (Err(e), _) => Err(e),
                    (_, Err(_)) => Err("Ese mod no tiene un número válido en CurseForge.".to_string()),
                },
            };
            send(UserEvent::ModInstalled(result));
        });
    }

    /// Un aviso en la ventana que pidió la lista de versiones (Mods o Contenido), y la deja usable de nuevo.
    fn picker_message(&mut self, text: &str) {
        if self.version_update.is_some() {
            self.screen.set_status(text);
        } else if self.version_for_pack {
            if let Some((_, s)) = self.content_window() {
                s.set_busy(false);
                s.set_message(text);
            }
        } else if let Some((_, s)) = self.mods_window() {
            s.set_busy(false);
            s.set_message(text);
        }
    }

    fn handle_version_event(&mut self, id: WindowId, event: VersionEvent) {
        match event {
            VersionEvent::DragWindow => self.drag_child(id),
            VersionEvent::Minimize => self.minimize_all(),
            VersionEvent::Close => {
                self.version_target = None;
                self.close_child(id);
                self.picker_message("");
                self.version_update = None;
            }
            VersionEvent::Install(index) => {
                let Some((project, choices)) = self.version_target.take() else { return };
                if let Some(name) = self.version_update.take() {
                    self.version_for_pack = false;
                    self.close_child(id);
                    if let Some(choice) = choices.into_iter().nth(index) {
                        self.update_modpack(name, choice);
                    }
                    return;
                }
                if self.version_for_pack {
                    self.install_pack_version(id, project, choices.into_iter().nth(index));
                    return;
                }
                let (Some(choice), Some(instance)) = (choices.into_iter().nth(index), self.mods_instance()) else { return };
                self.close_child(id);
                if self.installing {
                    return;
                }
                self.installing = true;
                if let Some((_, s)) = self.mods_window() {
                    s.set_busy(true);
                }
                let (paths, key, proxy) = (self.paths.clone(), self.app_settings.curse_forge_api_key.clone(), self.notifier());
                std::thread::spawn(move || {
                    let send = |event: UserEvent| {
                        proxy.send(event);
                    };
                    let mut status = |s: &str| send(UserEvent::ModStatus(s.to_string()));
                    let result = match choice {
                        VersionChoice::Modrinth(v) => mod_installer::install_modrinth_version(&Modrinth::new(), &paths, &instance, v, &project.title, &mut status),
                        VersionChoice::CurseForge(f) => match CurseForge::new(&key) {
                            Ok(cf) => mod_installer::install_curseforge_file(&cf, &paths, &instance, f, &project.title, &mut status),
                            Err(e) => Err(e),
                        },
                    };
                    send(UserEvent::ModInstalled(result));
                });
            }
        }
    }

    /// El desplegable de tipos: se cierra esta ventana y se abre la del tipo elegido (Mods, packs o modpacks).
    /// La ventana de Mods o de Contenido para ese tipo (con su título), o `None` si hace falta una instancia y no hay.
    /// Pide la primera búsqueda con un evento: apenas la ventana existe, se llena sola.
    fn build_content_child(&self, kind: ContentType, world: Option<&str>) -> Option<(ChildKind, String)> {
        // Los modpacks no necesitan instancia: crean una nueva.
        let instance = self.selected_instance().cloned();
        if instance.is_none() && kind != ContentType::ModPack {
            return None;
        }
        if kind == ContentType::Mod {
            let instance = instance?;
            let rows = mods::installed_rows(&instance.mods_dir(&self.paths), &mod_installer::load_index(&self.paths, &instance));
            let _ = self.proxy.send_event(UserEvent::ModsOpened);
            let screen = ModsScreen::new(self.ui_theme.clone(), &self.loc, &instance.name, rows, &self.app_settings.mods_sort);
            return Some((ChildKind::Mods(screen), format!("Mods · {}", instance.name)));
        }
        let worlds = instance.as_ref().map(|i| content_installer::worlds(&self.paths, i)).unwrap_or_default();
        let name = instance.as_ref().map(|i| i.name.clone()).unwrap_or_default();
        // Un modpack trae su propia versión de Minecraft: no se filtra por la de la instancia.
        let mc = instance.as_ref().filter(|_| kind != ContentType::ModPack).map(|i| i.mc_version.clone()).unwrap_or_default();
        let title = format!("{} · {}", proto_propio::content_screen::kind_name(&self.loc, kind), name);
        let mut screen = ContentScreen::new(self.ui_theme.clone(), &self.loc, &name, &mc, kind, worlds, world);
        if let Some(dir) = instance.as_ref().and_then(|i| content_installer::content_dir(&self.paths, i, kind, screen.world().as_deref())) {
            screen.set_installed(content_installer::installed(&dir));
        }
        let _ = self.proxy.send_event(UserEvent::ContentOpened);
        Some((ChildKind::Content(screen), title))
    }

    fn switch_content_kind(&mut self, id: WindowId, index: usize) {
        let kind = proto_propio::content_screen::KINDS.get(index).copied().unwrap_or(ContentType::Mod);
        if kind != ContentType::ModPack && self.selected_instance().is_none() {
            // Sin instancia no hay dónde poner mods ni packs: la ventana se queda y vuelve el desplegable a su lugar.
            let text = self.loc.t("msg_select_instance");
            if let Some((_, s)) = self.content_window() {
                s.reset_kind_dropdown();
                s.set_message(&text);
            }
            return;
        }
        // Se cambia el contenido de la misma ventana (sin cerrarla ni moverla): las dos miden lo mismo.
        let Some((new_kind, title)) = self.build_content_child(kind, None) else { return };
        if let Some(child) = self.children.iter_mut().find(|c| c.win.window.id() == id) {
            child.kind = new_kind;
            child.win.window.set_title(&title);
            child.win.force_full = true;
            child.kind.mark_all();
            child.win.window.request_redraw();
        }
    }

    /// Si hay que hacer una copia de los mundos antes de seguir, la empieza en otro hilo y devuelve `false` (la acción sigue sola cuando
    /// termina bien). Con la copia desactivada, sin mundos o ya hecha, devuelve `true`.
    fn backup_gate(&mut self, instance: &Instance, reason: &'static str, next: AfterBackup) -> bool {
        if std::mem::take(&mut self.backup_cleared) {
            return true;
        }
        if !self.app_settings.backup_worlds_enabled || !backups::has_worlds(&self.paths, instance) {
            return true;
        }
        self.screen.set_status(self.loc.t("status_backup"));
        let (paths, instance, proxy) = (self.paths.clone(), instance.clone(), self.notifier());
        std::thread::spawn(move || {
            let result = backups::backup_worlds(&paths, &instance, reason).map(|_| ());
            proxy.send(UserEvent::BackupGate(result, next));
        });
        false
    }

    fn handle_backups_event(&mut self, id: WindowId, event: BackupsEvent) {
        let instance = self.children.iter().find_map(|c| if let ChildKind::Backups(s) = &c.kind { Some(s.instance.clone()) } else { None }).and_then(|n| self.all_instances.iter().find(|i| i.name == n).cloned());
        match event {
            BackupsEvent::DragWindow => self.drag_child(id),
            BackupsEvent::Minimize => self.minimize_all(),
            BackupsEvent::Close => self.close_child(id),
            BackupsEvent::OpenFolder => {
                if let Some(instance) = &instance {
                    let dir = backups::backup_dir_for(&self.paths, instance);
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir);
                }
            }
            BackupsEvent::Create => {
                let Some(instance) = instance else { return };
                if !backups::has_worlds(&self.paths, &instance) {
                    let text = self.loc.t("bk_no_worlds");
                    if let Some(s) = self.children.iter_mut().find_map(|c| if let ChildKind::Backups(s) = &mut c.kind { Some(s) } else { None }) {
                        s.set_message(&text);
                    }
                    return;
                }
                self.start_backup_job("Haciendo copia de seguridad de los mundos...", move |paths| {
                    backups::backup_worlds(paths, &instance, "manual").map(|file| file.map_or_else(String::new, |f| format!("{}", f.display())))
                });
            }
            BackupsEvent::Restore(path) => {
                let when = backups::list_backups(&self.paths, &instance.unwrap_or_default()).iter().find(|b| b.path == path).map(|b| proto_propio::backups_screen::format_when(b.created)).unwrap_or_default();
                let message = self.loc.t("bk_confirm_restore").replace("{0}", &when);
                let dialog = DialogScreen::confirm(self.ui_theme.clone(), "Velin", &message, &self.loc.t("bk_restore"), &self.loc.t("btn_cancel"), &format!("restore_backup:{}", path.display()));
                self.open_dialog(dialog);
            }
            BackupsEvent::Delete(path) => {
                let dialog = DialogScreen::confirm(self.ui_theme.clone(), "Velin", &self.loc.t("bk_confirm_delete"), &self.loc.t("bk_delete"), &self.loc.t("btn_cancel"), &format!("delete_backup:{}", path.display()));
                self.open_dialog(dialog);
            }
        }
    }

    /// Un trabajo con los mundos en otro hilo (copiar o restaurar): la ventana de copias queda ocupada hasta que avisa.
    fn start_backup_job(&mut self, working_text: &str, job: impl FnOnce(&velin_core::services::paths::Paths) -> Result<String, String> + Send + 'static) {
        if let Some(s) = self.children.iter_mut().find_map(|c| if let ChildKind::Backups(s) = &mut c.kind { Some(s) } else { None }) {
            s.set_busy(true);
            s.set_message(working_text);
        }
        let (paths, proxy) = (self.paths.clone(), self.notifier());
        std::thread::spawn(move || {
            proxy.send(UserEvent::BackupResult(job(&paths)));
        });
    }

    fn handle_launch_options_event(&mut self, id: WindowId, event: LaunchOptionsEvent) {
        match event {
            LaunchOptionsEvent::DragWindow => self.drag_child(id),
            LaunchOptionsEvent::Minimize => self.minimize_all(),
            LaunchOptionsEvent::Close => self.close_child(id),
            LaunchOptionsEvent::Browse => {
                if !self.choosing_sound {
                    self.choosing_sound = true;
                    let owner = self.children.iter().find(|c| c.win.window.id() == id).map_or(0, |c| window_handle(&c.win.window));
                    let proxy = self.notifier();
                    std::thread::spawn(move || {
                        proxy.send(UserEvent::JavaChosen(pick_file(owner, "Java (java.exe; javaw.exe)\0java.exe;javaw.exe\0Todos\0*.*\0\0")));
                    });
                }
            }
            LaunchOptionsEvent::Save { instance, values } => {
                let Some(mut item) = self.all_instances.iter().find(|i| i.name == instance).cloned() else { return };
                item.account_id = values.account_id;
                item.java_runtime = values.java_runtime;
                item.java_path = values.java_path;
                item.window_width = values.window_width;
                item.window_height = values.window_height;
                item.fullscreen = values.fullscreen;
                item.join_server = values.join_server;
                item.join_world = values.join_world;
                item.extra_game_args = values.extra_game_args;
                match item.save(&self.paths) {
                    Ok(()) => {
                        self.close_child(id);
                        self.reload_instances(Some(instance), None);
                    }
                    Err(e) => {
                        if let Some(s) = self.children.iter_mut().find_map(|c| if let ChildKind::LaunchOptions(s) = &mut c.kind { Some(s) } else { None }) {
                            s.set_message(&format!("No se pudo guardar: {e}"));
                        }
                    }
                }
            }
        }
    }

    /// Cambia la versión de Minecraft o el loader de una instancia (antes, copia de los mundos si está activada).
    fn apply_version_change(&mut self, instance: String, mc: String, loader: String, loader_version: Option<String>) {
        let Some(mut item) = self.all_instances.iter().find(|i| i.name == instance).cloned() else { return };
        if !self.backup_gate(&item, "version", AfterBackup::ChangeVersion { instance: instance.clone(), mc: mc.clone(), loader: loader.clone(), loader_version: loader_version.clone() }) {
            return;
        }
        let loader = velin_core::models::instance::ModLoader::from_name(&loader).unwrap_or(velin_core::models::instance::ModLoader::Vanilla);
        match instances::change_version(&self.paths, &mut item, &mc, loader, loader_version.as_deref()) {
            Ok(()) => {
                self.reload_instances(Some(instance), None);
                let done = self.loc.t("cv_done").replace("{0}", &mc).replace("{1}", item.loader.name());
                self.screen.set_status(done);
            }
            Err(e) => self.screen.set_status(e),
        }
    }

    fn open_info(&mut self) {
        let Some(name) = self.selected_instance().map(|i| i.name.clone()) else { return };
        if !self.pending.iter().any(|p| matches!(p, Pending::Info(_))) && !self.children.iter().any(|c| matches!(c.kind, ChildKind::Info(_))) {
            self.pending.push(Pending::Info(name));
        }
    }

    fn info_window(&mut self) -> Option<&mut InfoScreen> {
        self.children.iter_mut().find_map(|c| if let ChildKind::Info(s) = &mut c.kind { Some(s) } else { None })
    }

    fn handle_info_event(&mut self, id: WindowId, event: InfoEvent) {
        match event {
            InfoEvent::DragWindow => self.drag_child(id),
            InfoEvent::Minimize => self.minimize_all(),
            InfoEvent::Close => self.close_child(id),
            InfoEvent::Save { instance, ram_mb, username } => {
                let Some(mut item) = self.all_instances.iter().find(|i| i.name == instance).cloned() else { return };
                item.ram_mb = ram_mb;
                item.username = username;
                match item.save(&self.paths) {
                    Ok(()) => {
                        self.close_child(id);
                        self.reload_instances(Some(instance), None);
                    }
                    Err(e) => {
                        if let Some(s) = self.info_window() {
                            s.set_message(&format!("No se pudo guardar: {e}"));
                        }
                    }
                }
            }
            InfoEvent::LaunchOptions(name) => self.pending.push(Pending::LaunchOptions(name)),
            InfoEvent::Backups(name) => self.pending.push(Pending::Backups(name)),
            InfoEvent::BackupNow(name) => {
                let Some(instance) = self.all_instances.iter().find(|i| i.name == name).cloned() else { return };
                if let Some(s) = self.info_window() {
                    s.set_message("Haciendo copia de seguridad de los mundos...");
                }
                let (paths, proxy) = (self.paths.clone(), self.notifier());
                let (done, none, failed) = (self.loc.t("backup_done"), self.loc.t("backup_no_worlds"), self.loc.t("error_operation"));
                std::thread::spawn(move || {
                    let text = match backups::backup_worlds(&paths, &instance, "manual") {
                        Ok(Some(file)) => done.replace("{0}", &file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                        Ok(None) => none,
                        Err(e) => format!("{failed} {e}"),
                    };
                    proxy.send(UserEvent::InfoBackup(text.replace('\n', " ")));
                });
            }
        }
    }

    /// Dónde está parada la ventana del Vault.
    fn vault_dir(&self) -> Option<std::path::PathBuf> {
        let folder = self.children.iter().find_map(|c| if let ChildKind::Vault(s) = &c.kind { Some(&s.folder) } else { None })?;
        Some(folder.iter().fold(self.paths.vault_dir(), |dir, part| dir.join(part)))
    }

    /// Hace un cambio en la carpeta del Vault, vuelve a listarla y muestra el error si hubo.
    fn vault_change(&mut self, change: impl FnOnce(&std::path::Path) -> Result<(), String>) {
        let Some(dir) = self.vault_dir() else { return };
        let result = change(&dir);
        if let Some(s) = self.children.iter_mut().find_map(|c| if let ChildKind::Vault(s) = &mut c.kind { Some(s) } else { None }) {
            s.set_entries(vault::list(&dir));
            s.set_message(&result.err().unwrap_or_default());
        }
    }

    fn handle_vault_event(&mut self, id: WindowId, event: VaultEvent) {
        let Some(dir) = self.vault_dir() else { return };
        match event {
            VaultEvent::DragWindow => self.drag_child(id),
            VaultEvent::Minimize => self.minimize_all(),
            VaultEvent::Close => self.close_child(id),
            VaultEvent::Explorer => open_folder(&dir),
            VaultEvent::Up => {
                if let Some(s) = self.children.iter_mut().find_map(|c| if let ChildKind::Vault(s) = &mut c.kind { Some(s) } else { None }) {
                    s.folder.pop();
                }
                self.vault_change(|_| Ok(()));
            }
            VaultEvent::Open(name) => {
                let path = dir.join(&name);
                if path.is_dir() {
                    if let Some(s) = self.children.iter_mut().find_map(|c| if let ChildKind::Vault(s) = &mut c.kind { Some(s) } else { None }) {
                        s.folder.push(name);
                    }
                    self.vault_change(|_| Ok(()));
                } else {
                    open_target(&path.to_string_lossy());
                }
            }
            VaultEvent::Delete(name) => self.vault_change(|dir| vault::remove(dir, &name)),
            VaultEvent::NewFolder => {
                let label = self.loc.t("btn_new_folder");
                let dialog = DialogScreen::prompt(self.ui_theme.clone(), "Vault", &label, &self.loc.t("new_folder_default"), &self.loc.t("btn_save"), &self.loc.t("btn_cancel"), "vault_new");
                self.open_dialog(dialog);
            }
            VaultEvent::Rename(name) => {
                let label = self.loc.t("ctx_rename");
                let dialog = DialogScreen::prompt(self.ui_theme.clone(), "Vault", &label, &name, &self.loc.t("btn_save"), &self.loc.t("btn_cancel"), &format!("vault_rename:{name}"));
                self.open_dialog(dialog);
            }
            VaultEvent::Add => {
                if !self.choosing_sound {
                    self.choosing_sound = true;
                    let proxy = self.notifier();
                    std::thread::spawn(move || proxy.send(UserEvent::VaultAdd(pick_file(0, "Todos los archivos\0*.*\0\0"))));
                }
            }
        }
    }

    fn check_updates(&self, asked: bool) {
        let (client, proxy) = (HttpClient::from_settings(&self.app_settings), self.notifier());
        std::thread::spawn(move || proxy.send(UserEvent::UpdateChecked(update_check::check(&client), asked)));
    }

    fn launcher_import_window(&mut self) -> Option<&mut LauncherImportScreen> {
        self.children.iter_mut().find_map(|c| if let ChildKind::LauncherImport(s) = &mut c.kind { Some(s) } else { None })
    }

    /// Copia las instancias elegidas de otros launchers (los originales no se tocan).
    fn import_from_launcher(&mut self, chosen: Vec<ImportCandidate>, options: launcher_import::ImportOptions) {
        if self.copying {
            self.screen.set_status("Esperá a que termine la copia anterior.");
            return;
        }
        self.copying = true;
        let defaults = (self.app_settings.default_ram_mb, self.app_settings.default_username.clone());
        let (paths, proxy) = (self.paths.clone(), self.notifier());
        std::thread::spawn(move || {
            let (mut done, mut errors) = (Vec::new(), Vec::new());
            for candidate in &chosen {
                proxy.send(UserEvent::MainStatus(format!("Copiando archivos de {}...", candidate.name)));
                match launcher_import::import(&paths, candidate, options, (defaults.0, &defaults.1)) {
                    Ok(name) => done.push(name),
                    Err(e) => errors.push(e),
                }
            }
            proxy.send(UserEvent::LauncherImported(done, errors));
        });
    }

    /// "Importar": elegir un .zip o un .mrpack con el diálogo de Windows (en otro hilo, para no frenar la ventana).
    fn ask_import_file(&mut self) {
        if self.choosing_sound || self.copying {
            return;
        }
        self.choosing_sound = true;
        let proxy = self.notifier();
        std::thread::spawn(move || {
            proxy.send(UserEvent::ImportChosen(pick_file(0, "Instancias y modpacks (*.zip;*.mrpack)\0*.zip;*.mrpack\0\0")));
        });
    }

    /// Actualiza el modpack de una instancia a la versión elegida (antes, copia de los mundos si está activada).
    fn update_modpack(&mut self, name: String, choice: VersionChoice) {
        let Some(mut instance) = self.all_instances.iter().find(|i| i.name == name).cloned() else { return };
        if self.playing || self.copying {
            self.screen.set_status("Esperá a que se cierre el juego o termine la copia.");
            return;
        }
        if !self.backup_gate(&instance, "modpack", AfterBackup::UpdateModpack { instance: name.clone(), choice: choice.clone() }) {
            return;
        }
        // Mientras tanto no se puede jugar ni tocar la carpeta.
        self.copying = true;
        self.screen.set_status("Actualizando el modpack...");
        let (paths, key, proxy) = (self.paths.clone(), self.app_settings.curse_forge_api_key.clone(), self.notifier());
        std::thread::spawn(move || {
            let result = modpack_installer::update_to(&paths, &mut instance, &key, choice, &mut |t| proxy.send(UserEvent::MainStatus(t.to_string())));
            proxy.send(UserEvent::ModpackUpdated(name, result));
        });
    }

    /// Instala la versión de modpack elegida como instancia nueva.
    fn install_pack_version(&mut self, id: WindowId, project: ContentProject, choice: Option<VersionChoice>) {
        self.version_for_pack = false;
        self.close_child(id);
        let Some(choice) = choice else { return };
        if self.installing {
            return;
        }
        let defaults = (self.app_settings.default_ram_mb, self.app_settings.default_username.clone());
        let Some((_, s)) = self.content_window() else { return };
        let name = s.pack_name();
        s.set_busy(true);
        self.installing = true;
        let (paths, key, proxy) = (self.paths.clone(), self.app_settings.curse_forge_api_key.clone(), self.notifier());
        std::thread::spawn(move || {
            let send = |event: UserEvent| {
                proxy.send(event);
            };
            let mut status = |t: &str| send(UserEvent::ContentStatus(t.to_string()));
            let result = match choice {
                VersionChoice::Modrinth(v) => modpack_installer::install_modrinth(&paths, (defaults.0, &defaults.1), &project.id, &project.title, &name, Some(v), &mut status),
                VersionChoice::CurseForge(f) => match project.id.parse::<i32>() {
                    Ok(id) => modpack_installer::install_curseforge(&paths, (defaults.0, &defaults.1), &key, id, &project.title, &name, Some(f), &mut status),
                    Err(_) => Err("Número de proyecto inválido.".to_string()),
                },
            };
            send(UserEvent::ModpackInstalled(result));
        });
    }

    /// Manda un evento a la propia ventana (para seguir en el próximo ciclo).
    fn proxy_send(&self, event: UserEvent) {
        let _ = self.proxy.send_event(event);
    }

    fn notifier(&self) -> Notifier {
        Notifier(Mutex::new(self.proxy.clone()))
    }

    /// Un evento de la ventana de Mods que no depende de cuál ventana lo mandó.
    fn handle_mods_event_any(&mut self, event: ModsEvent) {
        if let Some(id) = self.children.iter().find(|c| matches!(c.kind, ChildKind::Mods(_))).map(|c| c.win.window.id()) {
            self.handle_mods_event(id, event);
        } else if self.pending.iter().any(|p| matches!(p, Pending::Content(ContentType::Mod, _))) {
            // La ventana todavía no se creó (se crea al terminar esta tanda de eventos): se vuelve a pedir.
            let _ = self.proxy.send_event(UserEvent::StartUpdateCheck);
        }
    }

    fn handle_mods_event(&mut self, id: WindowId, event: ModsEvent) {
        match event {
            ModsEvent::CheckUpdates => {
                let Some(instance) = self.mods_instance() else { return };
                if self.installing {
                    return;
                }
                self.installing = true;
                let checking = self.loc.t("status_checking_updates");
                if let Some((_, s)) = self.mods_window() {
                    s.set_busy(true);
                    s.set_message(&checking);
                }
                let (paths, proxy) = (self.paths.clone(), self.notifier());
                std::thread::spawn(move || {
                    let send = |event: UserEvent| {
                        proxy.send(event);
                    };
                    let result = mod_installer::check_updates(&Modrinth::new(), &paths, &instance, &mut |s| send(UserEvent::ModsStatus(s.to_string())));
                    send(UserEvent::ModUpdatesFound(result));
                });
            }
            ModsEvent::ApplyUpdates => {
                let Some(instance) = self.mods_instance() else { return };
                if self.installing || self.found_updates.is_empty() {
                    return;
                }
                if !self.backup_gate(&instance, "mods", AfterBackup::ApplyModUpdates) {
                    if let Some((_, s)) = self.mods_window() {
                        s.set_busy(true);
                    }
                    return;
                }
                self.installing = true;
                if let Some((_, s)) = self.mods_window() {
                    s.set_busy(true);
                }
                let (paths, updates, proxy) = (self.paths.clone(), std::mem::take(&mut self.found_updates), self.notifier());
                std::thread::spawn(move || {
                    let send = |event: UserEvent| {
                        proxy.send(event);
                    };
                    let catalog = Modrinth::new();
                    let (mut extra, mut failure) = (0, None);
                    for update in &updates {
                        match mod_installer::apply_update(&catalog, &paths, &instance, update, &mut |s| send(UserEvent::ModsStatus(s.to_string()))) {
                            Ok(done) => extra += done.len().saturating_sub(1),
                            Err(e) => failure = Some(format!("{}: {e}", update.title)),
                        }
                    }
                    send(UserEvent::ModUpdatesApplied(match failure {
                        Some(e) => Err(e),
                        None => Ok(extra),
                    }));
                });
            }
            ModsEvent::DragWindow => self.drag_child(id),
            ModsEvent::Minimize => self.minimize_all(),
            ModsEvent::Close => self.close_child(id),
            ModsEvent::Toggle(file) => {
                let busy = self.playing;
                if let Some((ctx, s)) = self.mods_window() {
                    match mods::toggle(&ctx.dir, &file) {
                        Ok(new_name) => {
                            s.set_rows(ctx.rows(), Some(new_name.strip_suffix(".disabled").unwrap_or(&new_name)));
                            s.set_message(if busy { "El cambio se nota la próxima vez que abras el juego." } else { "" });
                        }
                        Err(e) => s.set_message(&e),
                    }
                }
            }
            ModsEvent::SwitchKind(index) => self.switch_content_kind(id, index),
            ModsEvent::SortChanged(mode) => {
                self.app_settings.mods_sort = mode;
                let _ = settings::save(&self.paths, &self.app_settings);
            }
            ModsEvent::Search(request) => self.start_mod_search(request),
            ModsEvent::LoadCategories(source) => self.start_load_categories(source),
            ModsEvent::PickVersion(project) => self.start_pick_version(project),
            ModsEvent::Details(project) => self.show_details(project),
            ModsEvent::Install { source, project_id, title } => self.start_mod_install(source, project_id, title),
            ModsEvent::Delete(file) => {
                let (instance, paths) = (self.mods_instance(), self.paths.clone());
                if let Some((ctx, s)) = self.mods_window() {
                    match mods::remove(&ctx.dir, &file) {
                        Ok(()) => {
                            if let Some(instance) = &instance {
                                mod_installer::forget(&paths, instance, &file);
                            }
                            s.set_rows(ctx.rows(), None);
                            s.set_message("");
                        }
                        Err(e) => s.set_message(&e),
                    }
                }
            }
            ModsEvent::OpenFolder => {
                if let Some((ctx, _)) = self.mods_window() {
                    let _ = std::fs::create_dir_all(&ctx.dir);
                    open_folder(&ctx.dir);
                }
            }
            ModsEvent::Add => {
                if !self.choosing_sound {
                    self.choosing_sound = true;
                    let owner = self.children.iter().find(|c| c.win.window.id() == id).map_or(0, |c| window_handle(&c.win.window));
                    let proxy = self.notifier();
                    std::thread::spawn(move || {
                        let path = pick_file(owner, "Mods (*.jar)\0*.jar\0\0");
                        proxy.send(UserEvent::ModChosen(path));
                    });
                }
            }
        }
    }

    // ───────── Ventanitas (Nueva instancia, confirmaciones, pedidos de texto) ─────────

    fn open_dialog(&mut self, dialog: DialogScreen) {
        if dialog.is_new_instance() && (self.focus_existing(|k| matches!(k, ChildKind::Dialog(d) if d.is_new_instance())) || self.pending.iter().any(|p| matches!(p, Pending::Dialog(d) if d.is_new_instance()))) {
            return;
        }
        self.pending.push(Pending::Dialog(dialog));
    }

    fn handle_dialog_events(&mut self, id: WindowId, events: Vec<DialogEvent>) {
        for event in events {
            match event {
                DialogEvent::DragWindow => self.drag_child(id),
                DialogEvent::Minimize => self.minimize_all(),
                DialogEvent::Close => {
                    self.close_child(id);
                    return;
                }
                DialogEvent::OpenUrl(url) => open_target(&url),
                DialogEvent::NeedLoaderVersions { mc, loader } => self.fetch_loader_versions(mc, loader),
                DialogEvent::VersionChosen { instance, mc, loader, loader_version } => {
                    self.close_child(id);
                    self.apply_version_change(instance, mc, loader, loader_version);
                    return;
                }
                DialogEvent::Created(name) => {
                    self.close_child(id);
                    self.reload_instances(Some(name), None);
                    self.screen.set_status("");
                    return;
                }
                DialogEvent::Prompted { tag, value } => {
                    self.close_child(id);
                    if tag == "offline_name" {
                        self.add_offline_account(&value);
                    } else if tag == "vault_new" {
                        self.vault_change(|dir| vault::new_folder(dir, &value));
                    } else if let Some(old) = tag.strip_prefix("vault_rename:") {
                        self.vault_change(|dir| vault::rename(dir, old, &value));
                    } else if let Some((what, name)) = tag.split_once(':') {
                        self.apply_instance_prompt(what, name, &value);
                    }
                    return;
                }
                DialogEvent::Confirmed(tag) => {
                    self.close_child(id);
                    if let Some((name, place)) = tag.strip_prefix("shortcut:").and_then(|t| t.rsplit_once(':')) {
                        let place = if place == "1" { shortcut::Where::Desktop } else { shortcut::Where::StartMenu };
                        // PowerShell tarda un par de segundos en arrancar: va en otro hilo para que la ventana no se trabe.
                        let (name, proxy) = (name.to_string(), self.notifier());
                        self.screen.set_status("Creando el acceso directo...");
                        std::thread::spawn(move || {
                            let result = std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| shortcut::create(&name, place, &exe));
                            proxy.send(UserEvent::ShortcutDone(result));
                        });
                    } else if let Some(path) = tag.strip_prefix("restore_backup:") {
                        let path = std::path::PathBuf::from(path);
                        let instance = self.children.iter().find_map(|c| if let ChildKind::Backups(s) = &c.kind { Some(s.instance.clone()) } else { None }).and_then(|n| self.all_instances.iter().find(|i| i.name == n).cloned());
                        if let Some(instance) = instance {
                            let restored = self.loc.t("bk_restored");
                            self.start_backup_job(&self.loc.t("bk_restoring"), move |paths| backups::restore(paths, &instance, &path).map(|()| restored));
                        }
                    } else if let Some(path) = tag.strip_prefix("delete_backup:") {
                        let _ = backups::delete(std::path::Path::new(path));
                        self.proxy_send(UserEvent::BackupResult(Ok(String::new())));
                    } else if let Some(name) = tag.strip_prefix("delete:") {
                        self.delete_instance(name);
                    } else if let Some(account_id) = tag.strip_prefix("remove_account:") {
                        self.remove_account(account_id);
                    } else if let Some(url) = tag.strip_prefix("open_url:").filter(|u| u.starts_with("https://")) {
                        open_target(url);
                    }
                    return;
                }
            }
        }
    }

    fn handle_child_events(&mut self, id: WindowId, events: Vec<ChildEvent>) {
        for event in events {
            match event {
                ChildEvent::Settings(e) => self.handle_settings_events(id, vec![e]),
                ChildEvent::Accounts(e) => self.handle_accounts_events(id, vec![e]),
                ChildEvent::Mods(e) => self.handle_mods_event(id, e),
                ChildEvent::Versions(e) => self.handle_version_event(id, e),
                ChildEvent::Content(e) => self.handle_content_event(id, e),
                ChildEvent::LaunchOptions(e) => self.handle_launch_options_event(id, e),
                ChildEvent::Backups(e) => self.handle_backups_event(id, e),
                ChildEvent::Vault(e) => self.handle_vault_event(id, e),
                ChildEvent::Info(e) => self.handle_info_event(id, e),
                ChildEvent::LauncherImport(e) => match e {
                    LauncherImportEvent::DragWindow => self.drag_child(id),
                    LauncherImportEvent::Minimize => self.minimize_all(),
                    LauncherImportEvent::Close => self.close_child(id),
                    LauncherImportEvent::Browse => {
                        if !self.choosing_sound {
                            self.choosing_sound = true;
                            let proxy = self.notifier();
                            std::thread::spawn(move || proxy.send(UserEvent::LauncherFolder(pick_folder())));
                        }
                    }
                    LauncherImportEvent::Import(chosen, options) => {
                        self.close_child(id);
                        self.import_from_launcher(chosen, options);
                    }
                },
                ChildEvent::Details(e) => match e {
                    DetailsEvent::LoadImage(slot, urls) => self.spawn_image(slot, urls),
                    DetailsEvent::DragWindow => self.drag_child(id),
                    DetailsEvent::Minimize => self.minimize_all(),
                    DetailsEvent::Close => self.close_child(id),
                    DetailsEvent::OpenUrl(url) => {
                        if velin_core::services::project_details::is_safe_url(&url) {
                            open_target(&url);
                        }
                    }
                },
                ChildEvent::Dialog(e) => self.handle_dialog_events(id, vec![e]),
            }
        }
    }

    // ───────── Animaciones ─────────

    fn animating(&self) -> bool {
        self.screen.animating()
            || self.main.as_ref().map_or(false, |m| m.fade.is_some())
            || self.children.iter().any(|c| c.win.fade.is_some() || c.kind.animating())
    }

    /// Avanza todo `dt` milisegundos y pide redibujar lo que cambió.
    fn tick_animations(&mut self, dt: f32) {
        let step = |win: &mut Win| {
            if let Some(t) = win.fade {
                let t = (t + dt / APPEAR_MS).min(1.0);
                set_alpha(&win.window, (t * 255.0) as u8);
                win.fade = (t < 1.0).then_some(t);
            }
        };
        if let Some(m) = self.main.as_mut() {
            step(m);
        }
        for c in &mut self.children {
            step(&mut c.win);
            if c.kind.animating() {
                c.kind.tick(dt);
                c.win.window.request_redraw();
            }
        }
        self.screen.tick(dt);
        self.redraw_if_damaged();
    }

    /// Se llama después de cada tanda de eventos: dibuja el cuadro que toque y programa el siguiente.
    fn run_frames(&mut self, event_loop: &ActiveEventLoop) {
        if self.frame.is_none() && !self.animating() {
            return;
        }
        let now = Instant::now();
        // La aparición de una ventana no redibuja nada: puede ir más seguido.
        let appearing = self.main.as_ref().map_or(false, |m| m.fade.is_some()) || self.children.iter().any(|c| c.win.fade.is_some());
        let step = if appearing { FRAME } else { SLOW_FRAME };
        let (mut due, last) = self.frame.unwrap_or((now + step, now));
        let mut previous = last;
        if now >= due {
            // Con tope: si un cuadro tarda (una netbook dibujando la ventana entera), la animación no se saltea.
            self.tick_animations((now.duration_since(last).as_secs_f32() * 1000.0).min(40.0));
            previous = now;
            due = now + step;
        }
        if self.animating() {
            self.frame = Some((due, previous));
            event_loop.set_control_flow(ControlFlow::WaitUntil(due));
        } else {
            self.frame = None;
            event_loop.set_control_flow(ControlFlow::WaitUntil(now + IDLE_TRIM));
        }
    }

    // ───────── Teclado y dibujo ─────────

    fn on_key(&mut self, id: WindowId, key: Key) {
        let mods = self.mods;
        if let Some(i) = self.children.iter().position(|c| c.win.window.id() == id) {
            let scale = self.children[i].win.window.scale_factor() as f32;
            let events = {
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                self.children[i].kind.key(&mut ctx, &key, mods)
            };
            self.handle_child_events(id, events);
            // Mientras se escribe no se guarda letra por letra: con Enter, con un clic o al cerrar.
            if key == Key::Enter {
                self.autosave(false);
            }
        } else {
            let scale = self.main.as_ref().map(|m| m.window.scale_factor() as f32).unwrap_or(1.0);
            let events = {
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                self.screen.key(&mut ctx, &key, mods)
            };
            self.handle_main_events(events);
        }
        self.redraw_if_damaged();
    }

    fn redraw_window(&mut self, id: WindowId) {
        if self.main.as_ref().map_or(false, |m| m.window.id() == id) {
            let damage = self.screen.take_damage();
            let App { main, text, fonts, screen, .. } = self;
            if let Some(win) = main.as_mut() {
                render(win, damage, |canvas, region| screen.draw(canvas, text, *fonts, region));
            }
        } else if let Some(i) = self.children.iter().position(|c| c.win.window.id() == id) {
            let App { children, text, fonts, .. } = self;
            let child = &mut children[i];
            let damage = child.kind.take_damage();
            let (win, kind) = (&mut child.win, &child.kind);
            render(win, damage, |canvas, region| kind.draw(canvas, text, *fonts, region));
        }
    }

    /// El mouse se movió dentro de una ventana (posición en píxeles reales).
    fn on_cursor_moved(&mut self, id: WindowId, px: f64, py: f64) {
        if let Some(i) = self.children.iter().position(|c| c.win.window.id() == id) {
            let scale = self.children[i].win.window.scale_factor() as f32;
            let (x, y) = (px as f32 / scale, py as f32 / scale);
            let child = &mut self.children[i];
            child.win.mouse = (x, y);
            {
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                child.kind.mouse_move(&mut ctx, x, y);
            }
            // El cursor del mouse cambia a una "I" sobre las cajas de texto.
            let want_text = child.kind.wants_text_cursor(x, y);
            if want_text != child.win.text_cursor {
                child.win.text_cursor = want_text;
                child.win.window.set_cursor(if want_text { CursorIcon::Text } else { CursorIcon::Default });
            }
        } else if self.main.as_ref().map_or(false, |m| m.window.id() == id) {
            let scale = self.main.as_ref().map(|m| m.window.scale_factor() as f32).unwrap_or(1.0);
            let (x, y) = (px as f32 / scale, py as f32 / scale);
            if let Some(m) = self.main.as_mut() {
                m.mouse = (x, y);
            }
            let events = {
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                self.screen.mouse_move(&mut ctx, x, y)
            };
            self.handle_main_events(events);
        }
        self.redraw_if_damaged();
    }

    fn on_cursor_left(&mut self, id: WindowId) {
        if let Some(i) = self.children.iter().position(|c| c.win.window.id() == id) {
            let scale = self.children[i].win.window.scale_factor() as f32;
            let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
            self.children[i].kind.mouse_leave(&mut ctx);
        } else if self.main.as_ref().map_or(false, |m| m.window.id() == id) {
            let scale = self.main.as_ref().map(|m| m.window.scale_factor() as f32).unwrap_or(1.0);
            let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
            self.screen.mouse_leave(&mut ctx);
        }
        self.redraw_if_damaged();
    }

    fn on_mouse_button(&mut self, id: WindowId, state: ElementState) {
        let now = self.now_ms();
        let mods = self.mods;
        // Suena al tocar en cualquier lado.
        if state == ElementState::Pressed {
            self.play_click();
        }
        if let Some(i) = self.children.iter().position(|c| c.win.window.id() == id) {
            let scale = self.children[i].win.window.scale_factor() as f32;
            let (x, y) = self.children[i].win.mouse;
            let events = match state {
                ElementState::Pressed => {
                    let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                    self.children[i].kind.mouse_down(&mut ctx, x, y, mods, now)
                }
                ElementState::Released => self.children[i].kind.mouse_up(x, y),
            };
            self.handle_child_events(id, events);
            if state == ElementState::Released {
                self.autosave(false);
            }
        } else if self.main.as_ref().map_or(false, |m| m.window.id() == id) {
            let scale = self.main.as_ref().map(|m| m.window.scale_factor() as f32).unwrap_or(1.0);
            let (x, y) = self.main.as_ref().map(|m| m.mouse).unwrap_or((0.0, 0.0));
            let events = match state {
                ElementState::Pressed => {
                    let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                    self.screen.mouse_down(&mut ctx, x, y, mods, now)
                }
                ElementState::Released => self.screen.mouse_up(x, y),
            };
            self.handle_main_events(events);
        }
        self.redraw_if_damaged();
    }

    /// Aplica y guarda el sonido elegido en Ajustes, y lo hace sonar.
    fn apply_sound(&mut self) {
        let Some((enabled, path, volume)) = self.settings_mut().map(|s| s.sound_choice()) else {
            return;
        };
        let changed = path != self.app_settings.click_sound_path || volume != self.app_settings.click_volume;
        // Si solo se tocó la casilla, el clic ya sonó al apretar.
        let audible = changed || (enabled && !self.app_settings.click_sound_enabled);
        self.app_settings.click_sound_enabled = enabled;
        self.app_settings.click_sound_path = path;
        self.app_settings.click_volume = volume;
        if let Err(e) = settings::save(&self.paths, &self.app_settings) {
            if let Some(s) = self.settings_mut() {
                s.set_message(&e.to_string());
            }
        }
        self.click.set(&self.app_settings.click_sound_path, volume);
        if audible {
            self.play_click();
        }
    }

    fn play_click(&self) {
        if self.app_settings.click_sound_enabled {
            self.click.play();
        }
    }

    fn on_wheel(&mut self, id: WindowId, lines: f32) {
        if let Some(i) = self.children.iter().position(|c| c.win.window.id() == id) {
            let (x, y) = self.children[i].win.mouse;
            self.children[i].kind.wheel(x, y, lines);
        } else if self.main.as_ref().map_or(false, |m| m.window.id() == id) {
            let (x, y) = self.main.as_ref().map(|m| m.mouse).unwrap_or((0.0, 0.0));
            self.screen.wheel(x, y, lines);
        }
        self.redraw_if_damaged();
    }
}

impl ApplicationHandler<UserEvent> for App {
    // Cuando pasa el tiempo programado: hace parpadear el cursor de una caja de texto o, si nadie toca nada, devuelve la memoria.
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        // Mientras hay una animación, esos despertares son los cuadros: los atiende `run_frames`.
        if self.frame.is_some() {
            return;
        }
        if let StartCause::ResumeTimeReached { .. } = cause {
            let mut blinking = false;
            for c in &mut self.children {
                blinking |= c.kind.tick_caret();
            }
            if blinking {
                self.redraw_if_damaged();
                for c in &self.children {
                    c.win.window.request_redraw();
                }
            } else {
                trim_memory();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        self.on_user_event(event);
        self.flush_pending(event_loop);
        if self.close_requested {
            event_loop.exit();
        }
    }

    // Después de cada tanda de eventos: se abren las ventanas hijas que se hayan pedido.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.flush_pending(event_loop);
        if self.close_requested {
            event_loop.exit();
        }
        self.run_frames(event_loop);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.main.is_some() {
            return;
        }
        // Ventana sin bordes ni barra de Windows: la barra de título la dibuja Velin (igual que en la versión en C#).
        let icon = Icon::from_rgba(RgbaImage::velin_icon().rgba, 64, 64).ok();
        let attributes = Window::default_attributes()
            .with_title("Velin")
            .with_inner_size(LogicalSize::new(WINDOW_WIDTH as f64, WINDOW_HEIGHT as f64))
            .with_resizable(false)
            .with_decorations(false)
            .with_visible(false)
            .with_window_icon(icon);
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("No se pudo crear la ventana: {e}");
                event_loop.exit();
                return;
            }
        };
        // Se muestra, pero sin que se vea nada hasta que tenga su primer dibujo (así no hay un destello negro al abrir).
        hide_until_drawn(&window);
        window.set_visible(true);
        // winit reescribe el estilo de la ventana al mostrarla y le saca la transparencia: se vuelve a poner.
        hide_until_drawn(&window);
        let context = match softbuffer::Context::new(window.clone()) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("No se pudo preparar la pantalla: {e}");
                event_loop.exit();
                return;
            }
        };
        let surface = match softbuffer::Surface::new(&context, window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("No se pudo crear la superficie de dibujo: {e}");
                event_loop.exit();
                return;
            }
        };
        // Para escribir con métodos de entrada (por ejemplo japonés o chino) y recibir el texto ya compuesto.
        window.set_ime_allowed(true);
        let mut win = Win { window, surface, force_full: true, mouse: (0.0, 0.0), text_cursor: false, fade: None };
        {
            let App { screen, text, fonts, .. } = &mut *self;
            render(&mut win, None, |canvas, region| screen.draw(canvas, text, *fonts, region));
        }
        appear(&mut win);
        win.window.request_redraw();
        self.main = Some(win);
        self.context = Some(context);
        if self.app_settings.check_updates_on_start {
            self.check_updates(false);
        }
        // Abierto desde un acceso directo: elige esa instancia y la juega.
        if let Some(name) = self.auto_play.take() {
            if self.all_instances.iter().any(|i| i.name == name) {
                self.reload_instances(Some(name), None);
                self.start_launch();
            } else {
                self.screen.set_status(format!("No se encontró la instancia «{name}»."));
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let is_main = self.main.as_ref().map_or(false, |m| m.window.id() == id);
        match event {
            WindowEvent::CloseRequested => {
                if is_main {
                    event_loop.exit();
                } else {
                    self.autosave(false);
                    self.close_child(id);
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw_window(id);
                // Después de dibujar: si hay una caja de texto con el foco, el cursor parpadea; si no, y nadie toca nada por
                // 2 segundos, se recorta la memoria.
                let blinking = self.children.iter().any(|c| c.kind.wants_blink());
                let delay = if blinking { BLINK } else { IDLE_TRIM };
                event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + delay));
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if is_main {
                    self.mark_main_full();
                } else if let Some(c) = self.children.iter_mut().find(|c| c.win.window.id() == id) {
                    c.win.force_full = true;
                }
                if let Some(m) = self.main.as_ref().filter(|m| m.window.id() == id) {
                    m.window.request_redraw();
                }
                if let Some(c) = self.children.iter().find(|c| c.win.window.id() == id) {
                    c.win.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                let state = m.state();
                self.mods = Modifiers { shift: state.shift_key(), ctrl: state.control_key(), alt: state.alt_key() };
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if let Some(key) = translate_key(&event, self.mods) {
                        self.on_key(id, key);
                    }
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => self.on_key(id, Key::Char(text)),
            WindowEvent::CursorMoved { position, .. } => self.on_cursor_moved(id, position.x, position.y),
            WindowEvent::CursorLeft { .. } => self.on_cursor_left(id),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.on_mouse_button(id, state);
                if self.close_requested {
                    event_loop.exit();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } if is_main => {
                self.play_click();
                let (x, y) = self.main.as_ref().map(|m| m.mouse).unwrap_or((0.0, 0.0));
                let events = self.screen.right_down(x, y);
                self.handle_main_events(events);
                self.redraw_if_damaged();
            }
            WindowEvent::Focused(false) if is_main => {
                self.screen.close_menu();
                self.redraw_if_damaged();
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => self.play_click(),
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.on_wheel(id, lines);
            }
            _ => {}
        }
        self.flush_pending(event_loop);
    }
}

fn main() {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("no se pudo iniciar el bucle de eventos");
    // Wait: no hace nada (ni gasta CPU) mientras no pase algo; solo se dibuja cuando hay un cambio.
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App::new(event_loop.create_proxy());
    event_loop.run_app(&mut app).expect("error en el bucle de eventos");
}
