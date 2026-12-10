// Sin ventana de consola en la versión release (Windows).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use proto_propio::screen::{Action, MainEvent, MainScreen, Texts, WINDOW_HEIGHT, WINDOW_WIDTH};
use proto_propio::dialogs::{DialogEvent, DialogScreen};
use proto_propio::settings_screen::{SettingsEvent, SettingsScreen, SETTINGS_HEIGHT};
use velin_core::models::{AppSettings, Instance, ThemeDefinition};
use velin_core::services::account_manager::AccountManager;
use velin_core::services::cancel::CancelToken;
use velin_core::services::game_launcher::Launcher;
use velin_core::services::http::HttpClient;
use velin_core::services::language::{self, LanguageInfo, Localization};
use velin_core::services::microsoft_auth::MicrosoftAuth;
use velin_core::services::loader_versions::LoaderVersionsApi;
use velin_core::services::minecraft_downloader::{MinecraftDownloader, Reporter};
use velin_core::services::paths::Paths;
use velin_core::services::{font_choices, instance_view, instances, settings, themes, time_util};
use velin_ui::{Canvas, Clipboard, Color, Key, Modifiers, RgbaImage, TextCtx, TextEngine, UiFonts, UiTheme};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{CursorIcon, Icon, Window, WindowId};

/// Colores del tema (los mismos .json que usa la versión en C#) pasados al formato de la interfaz propia.
fn ui_theme(theme: &ThemeDefinition) -> UiTheme {
    let default = UiTheme::default();
    let c = |hex: &str, fallback: Color| Color::from_hex(hex).unwrap_or(fallback);
    UiTheme {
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

/// Lo que los hilos de fondo (el que prepara y lanza el juego) le cuentan a la ventana.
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

struct App {
    window: Option<Arc<Window>>,
    // El contexto se guarda mientras viva la superficie (algunas plataformas lo necesitan).
    context: Option<softbuffer::Context<Arc<Window>>>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    proxy: EventLoopProxy<UserEvent>,
    paths: Paths,
    app_settings: AppSettings,
    loc: Localization,
    languages: Vec<LanguageInfo>,
    themes: Vec<ThemeDefinition>,
    ui_theme: UiTheme,
    screen: MainScreen,
    settings_screen: Option<SettingsScreen>,
    /// Una ventanita encima de todo (Nueva instancia, confirmaciones).
    dialog: Option<DialogScreen>,
    text: TextEngine,
    fonts: UiFonts,
    clipboard: SystemClipboard,
    mods: Modifiers,
    start: Instant,
    /// Posición del mouse en unidades lógicas.
    mouse: (f32, f32),
    text_cursor: bool,
    /// true = el próximo dibujo tiene que ser completo (por ejemplo al cambiar de pantalla).
    force_full: bool,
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

        let screen = App::build_main_screen(&loc, &ui_theme, &app_settings);

        let mut app = App {
            window: None,
            context: None,
            surface: None,
            proxy,
            paths,
            app_settings,
            loc,
            languages,
            themes: theme_list,
            ui_theme,
            screen,
            settings_screen: None,
            dialog: None,
            text,
            fonts,
            clipboard: SystemClipboard::default(),
            mods: Modifiers::NONE,
            start: Instant::now(),
            mouse: (0.0, 0.0),
            text_cursor: false,
            force_full: true,
            all_instances: Vec::new(),
            view: Vec::new(),
            cancel: None,
            cancel_requested: false,
            playing: false,
            close_requested: false,
        };
        let group = app.app_settings.group_filter.clone();
        app.reload_instances(None, Some(group));
        app
    }

    /// Los textos de la ventana principal en el idioma elegido.
    fn make_texts(loc: &Localization) -> Texts {
        Texts {
            play: loc.t("btn_play"),
            mods: loc.t("ic_mods"),
            modpacks: loc.t("ic_modpacks"),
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
        MainScreen::new(
            &App::make_texts(loc),
            theme.clone(),
            &loc.t("main_title"),
            Some(RgbaImage::velin_icon()),
            Vec::new(),
            instance_view::sort_index(&settings.instance_sort),
            vec![loc.t("group_all")],
            0,
            font_choices::is_new_style(Some(settings.ui_style.as_str())),
        )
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
        self.force_full = true;
    }

    fn scale(&self) -> f32 {
        self.window.as_ref().map(|w| w.scale_factor() as f32).unwrap_or(1.0)
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn has_damage(&self) -> bool {
        if let Some(d) = &self.dialog {
            return d.has_damage();
        }
        match &self.settings_screen {
            Some(s) => s.has_damage(),
            None => self.screen.has_damage(),
        }
    }

    fn redraw_if_damaged(&self) {
        if self.has_damage() || self.force_full {
            self.request_redraw();
        }
    }

    fn redraw(&mut self) {
        let (Some(window), Some(surface)) = (self.window.as_ref(), self.surface.as_mut()) else {
            return;
        };
        let size = window.inner_size();
        let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if surface.resize(width, height).is_err() {
            return;
        }
        let scale = window.scale_factor() as f32;
        let damage = match (self.dialog.as_mut(), self.settings_screen.as_mut()) {
            (Some(d), _) => d.take_damage(),
            (None, Some(s)) => s.take_damage(),
            (None, None) => self.screen.take_damage(),
        };
        let mut buffer = match surface.buffer_mut() {
            Ok(b) => b,
            Err(_) => return,
        };
        // Si el búfer todavía tiene el dibujo anterior (age 1), alcanza con redibujar lo que cambió: gasta mucho menos CPU
        // (por ejemplo al scrollear la lista). Si no, o al cambiar de pantalla, se dibuja todo.
        let region = if buffer.age() == 1 && !self.force_full { damage } else { None };
        self.force_full = false;
        {
            // Se dibuja directo en el búfer de la ventana: no hay ninguna copia extra de la imagen en memoria.
            let mut canvas = Canvas::new(&mut buffer, size.width as usize, size.height as usize, scale);
            match (self.dialog.as_ref(), self.settings_screen.as_ref()) {
                (Some(d), _) => d.draw(&mut canvas, &mut self.text, self.fonts, region),
                (None, Some(s)) => s.draw(&mut canvas, &mut self.text, self.fonts, region),
                (None, None) => self.screen.draw(&mut canvas, &mut self.text, self.fonts, region),
            }
        }
        let damage_rect = region.and_then(|r| {
            let x0 = ((r.x * scale).floor().max(0.0)) as u32;
            let y0 = ((r.y * scale).floor().max(0.0)) as u32;
            let x1 = (((r.x + r.w) * scale).ceil() as u32).min(size.width);
            let y1 = (((r.y + r.h) * scale).ceil() as u32).min(size.height);
            Some(softbuffer::Rect {
                x: x0,
                y: y0,
                width: NonZeroU32::new(x1.checked_sub(x0)?)?,
                height: NonZeroU32::new(y1.checked_sub(y0)?)?,
            })
        });
        let _ = match damage_rect {
            Some(rect) => buffer.present_with_damage(&[rect]),
            None => buffer.present(),
        };
    }

    fn to_logical(&self, x: f64, y: f64) -> (f32, f32) {
        let scale = self.scale();
        (x as f32 / scale, y as f32 / scale)
    }

    // ───────── Instancias ─────────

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
            self.screen.set_status("No hay instancias todavía. Creá una con: velin-cli crear <nombre> <version-mc>");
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

    // ───────── Lanzar el juego ─────────

    fn start_launch(&mut self) {
        let Some(instance) = self.selected_instance().cloned() else {
            return;
        };
        if self.screen.is_busy() {
            return;
        }
        let cancel = CancelToken::new();
        self.cancel = Some(cancel.clone());
        self.cancel_requested = false;
        self.screen.set_busy(true);
        self.screen.set_progress(Some(0.0));
        self.screen.set_status(self.loc.t("status_launching"));

        let proxy = Mutex::new(self.proxy.clone());
        let paths = self.paths.clone();
        let settings = self.app_settings.clone();
        std::thread::spawn(move || {
            let send = |event: UserEvent| {
                if let Ok(p) = proxy.lock() {
                    let _ = p.send_event(event);
                }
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
            UserEvent::Manifest(result) => {
                let events = self.dialog.as_mut().map(|d| d.set_manifest(result)).unwrap_or_default();
                self.handle_dialog_events(events);
            }
            UserEvent::LoaderVersions { mc, loader, versions } => {
                let events = self.dialog.as_mut().map(|d| d.set_loader_versions(&mc, &loader, versions)).unwrap_or_default();
                self.handle_dialog_events(events);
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
                    if let Some(w) = &self.window {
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
                if let Some(w) = &self.window {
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
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                }
                MainEvent::Minimize => {
                    if let Some(w) = &self.window {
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
                MainEvent::Action(Action::Settings) => self.open_settings(),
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
                        Action::Accounts => "Las cuentas en pantalla todavía no están. Por ahora: velin-cli cuenta-microsoft o cuenta-offline <nombre>",
                        _ => "Esa parte todavía no está en Velin 2.0.",
                    };
                    self.screen.set_status(hint);
                }
            }
        }
    }

    // ───────── Ajustes ─────────

    /// Cambia el alto de la ventana (Ajustes es más alta que la ventana principal).
    fn resize_window(&mut self, width: f32, height: f32) {
        if let Some(w) = &self.window {
            let _ = w.request_inner_size(LogicalSize::new(width as f64, height as f64));
        }
        self.force_full = true;
    }

    fn build_settings_screen(&self, settings: &AppSettings, loc: &Localization) -> SettingsScreen {
        SettingsScreen::new(settings, loc, self.languages.clone(), &self.themes, self.ui_theme.clone(), &self.paths)
    }

    fn open_settings(&mut self) {
        let screen = self.build_settings_screen(&self.app_settings.clone(), &self.loc);
        self.settings_screen = Some(screen);
        self.resize_window(WINDOW_WIDTH, SETTINGS_HEIGHT);
        self.request_redraw();
    }

    fn close_settings(&mut self) {
        self.settings_screen = None;
        self.resize_window(WINDOW_WIDTH, WINDOW_HEIGHT);
        if self.text_cursor {
            self.text_cursor = false;
            if let Some(w) = &self.window {
                w.set_cursor(CursorIcon::Default);
            }
        }
        self.request_redraw();
    }

    /// Reacciona a lo que pasó en la pantalla de Ajustes.
    fn handle_settings_events(&mut self, events: Vec<SettingsEvent>) {
        for event in events {
            match event {
                SettingsEvent::DragWindow => {
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                }
                SettingsEvent::Minimize => {
                    if let Some(w) = &self.window {
                        w.set_minimized(true);
                    }
                }
                SettingsEvent::Close => {
                    self.close_settings();
                    return;
                }
                SettingsEvent::OpenUrl(url) => open_target(&url),
                SettingsEvent::OpenDataFolder => open_target(&self.paths.data_dir().to_string_lossy()),
                // Elegir otro tema lo muestra en el acto (si no se guarda, al cerrar vuelve el de antes).
                SettingsEvent::ThemeChanged => {
                    let name = self.settings_screen.as_ref().and_then(|s| s.selected_theme_name());
                    if let Some(name) = name {
                        let preview = self.theme_named(&name);
                        if let Some(s) = self.settings_screen.as_mut() {
                            s.set_theme(preview);
                        }
                    }
                }
                // Lo mismo con el idioma: la pantalla se arma de nuevo en el idioma elegido, con todo lo que ya se había cambiado.
                SettingsEvent::LanguageChanged => {
                    let Some(old) = self.settings_screen.as_ref() else { return };
                    let Some(code) = old.selected_language() else { return };
                    let snapshot = old.snapshot(&self.app_settings);
                    let section = old.section();
                    let theme = old.selected_theme_name().map(|n| self.theme_named(&n));
                    let loc = Localization::load(Some(&code), &self.paths.built_in_lang_dir(), &self.paths.user_lang_dir());
                    let mut screen = self.build_settings_screen(&snapshot, &loc);
                    if let Some(theme) = theme {
                        screen.set_theme(theme);
                    }
                    screen.select_section(section);
                    screen.mark_all();
                    self.settings_screen = Some(screen);
                    self.force_full = true;
                }
                SettingsEvent::Save => self.save_settings(),
            }
        }
    }

    /// Guarda los ajustes y los aplica en el acto: idioma, tema y estilo de la ventana (nueva o legacy), sin reiniciar.
    fn save_settings(&mut self) {
        let base = self.app_settings.clone();
        let collected = match self.settings_screen.as_mut() {
            Some(s) => s.collect(&base),
            None => return,
        };
        let new_settings = match collected {
            Ok(s) => s,
            Err(message) => {
                // Algo está mal escrito (por ejemplo el proxy): se queda en Ajustes y lo dice.
                if let Some(s) = self.settings_screen.as_mut() {
                    s.set_message(&message);
                }
                return;
            }
        };
        let saved = settings::save(&self.paths, &new_settings);
        let message = match saved {
            Ok(()) => {
                self.app_settings = new_settings;
                let code = language::effective_code(&self.app_settings.language, &self.languages, system_culture().as_deref());
                self.loc = Localization::load(Some(&code), &self.paths.built_in_lang_dir(), &self.paths.user_lang_dir());
                self.ui_theme = self.theme_named(&self.app_settings.theme_name.clone());
                self.settings_screen = None;
                self.resize_window(WINDOW_WIDTH, WINDOW_HEIGHT);
                self.rebuild_screen();
                self.loc.t("settings_saved")
            }
            Err(e) => {
                if let Some(s) = self.settings_screen.as_mut() {
                    s.set_message(&format!("No se pudo guardar: {e}"));
                }
                return;
            }
        };
        self.close_settings();
        self.screen.set_status(message);
        self.request_redraw();
    }

    // ───────── Ventanitas (Nueva instancia, confirmaciones) ─────────

    fn open_dialog(&mut self, dialog: DialogScreen) {
        let (w, h) = dialog.size();
        self.dialog = Some(dialog);
        self.resize_window(w, h);
        self.request_redraw();
    }

    fn close_dialog(&mut self) {
        if self.dialog.take().is_none() {
            return;
        }
        // Se vuelve al tamaño de la pantalla que está debajo (Ajustes es más alta que la principal).
        if self.settings_screen.is_some() {
            self.resize_window(WINDOW_WIDTH, SETTINGS_HEIGHT);
        } else {
            self.resize_window(WINDOW_WIDTH, WINDOW_HEIGHT);
        }
        if self.text_cursor {
            self.text_cursor = false;
            if let Some(w) = &self.window {
                w.set_cursor(CursorIcon::Default);
            }
        }
        self.request_redraw();
    }

    fn open_new_instance(&mut self) {
        let dialog = DialogScreen::new_instance(self.ui_theme.clone(), &self.loc, &self.paths, self.app_settings.default_ram_mb, &self.app_settings.default_username);
        self.open_dialog(dialog);
        // La lista de versiones sale de internet: se pide en otro hilo.
        let proxy = Mutex::new(self.proxy.clone());
        let client = HttpClient::from_settings(&self.app_settings);
        let paths = self.paths.clone();
        std::thread::spawn(move || {
            let result = MinecraftDownloader::new(client, paths)
                .get_manifest()
                .map(|manifest| manifest.versions.iter().map(|v| (v.id.clone(), v.kind.clone())).collect::<Vec<_>>());
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Manifest(result));
            }
        });
    }

    fn fetch_loader_versions(&self, mc: String, loader: String) {
        let proxy = Mutex::new(self.proxy.clone());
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
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::LoaderVersions { mc, loader, versions });
            }
        });
    }

    /// Pregunta si se elimina la instancia elegida (o la elimina de una si la confirmación está apagada en Ajustes).
    fn ask_delete_instance(&mut self) {
        let Some(instance) = self.selected_instance().cloned() else {
            return;
        };
        // Todavía no existe la copia de seguridad previa: si está activada, es más seguro no borrar.
        if self.app_settings.backup_worlds_enabled {
            self.screen.set_status("Las copias de seguridad antes de eliminar todavía no están en Velin 2.0: desactivalas en Ajustes para eliminar desde acá.");
            return;
        }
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
        match instances::delete(&self.paths, &instance) {
            Ok(()) => {
                self.reload_instances(None, None);
                self.screen.set_status("");
            }
            Err(e) => self.screen.set_status(e),
        }
    }

    fn handle_dialog_events(&mut self, events: Vec<DialogEvent>) {
        for event in events {
            match event {
                DialogEvent::DragWindow => {
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                }
                DialogEvent::Minimize => {
                    if let Some(w) = &self.window {
                        w.set_minimized(true);
                    }
                }
                DialogEvent::Close => {
                    self.close_dialog();
                    return;
                }
                DialogEvent::NeedLoaderVersions { mc, loader } => self.fetch_loader_versions(mc, loader),
                DialogEvent::Created(name) => {
                    self.close_dialog();
                    self.reload_instances(Some(name), None);
                    self.screen.set_status("");
                    return;
                }
                DialogEvent::Confirmed(tag) => {
                    self.close_dialog();
                    if let Some(name) = tag.strip_prefix("delete:") {
                        self.delete_instance(name);
                    }
                    return;
                }
            }
        }
    }

    fn on_key(&mut self, key: Key) {
        let scale = self.scale();
        let mods = self.mods;
        if self.dialog.is_some() {
            let events = {
                let d = self.dialog.as_mut().expect("hay una ventanita");
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                d.key(&mut ctx, &key, mods)
            };
            self.handle_dialog_events(events);
        } else if self.settings_screen.is_some() {
            let events = {
                let s = self.settings_screen.as_mut().expect("hay una pantalla de Ajustes");
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                s.key(&mut ctx, &key, mods)
            };
            self.handle_settings_events(events);
        } else {
            let events = {
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                self.screen.key(&mut ctx, &key, mods)
            };
            self.handle_main_events(events);
        }
        self.redraw_if_damaged();
    }
}

impl ApplicationHandler<UserEvent> for App {
    // Cuando pasa el tiempo programado: hace parpadear el cursor de una caja de texto o, si nadie toca nada, devuelve la memoria.
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            let blinking = match (self.dialog.as_mut(), self.settings_screen.as_mut()) {
                (Some(d), _) => d.tick_caret(),
                (None, Some(s)) => s.tick_caret(),
                _ => false,
            };
            if blinking {
                self.request_redraw();
            } else {
                trim_memory();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        self.on_user_event(event);
        if self.close_requested {
            event_loop.exit();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // Ventana sin bordes ni barra de Windows: la barra de título la dibuja Velin (igual que en la versión en C#).
        let icon = Icon::from_rgba(RgbaImage::velin_icon().rgba, 64, 64).ok();
        let attributes = Window::default_attributes()
            .with_title("Velin")
            .with_inner_size(LogicalSize::new(WINDOW_WIDTH as f64, WINDOW_HEIGHT as f64))
            .with_resizable(false)
            .with_decorations(false)
            .with_window_icon(icon);
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("No se pudo crear la ventana: {e}");
                event_loop.exit();
                return;
            }
        };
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
        window.request_redraw();
        self.window = Some(window);
        self.context = Some(context);
        self.surface = Some(surface);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                self.redraw();
                // Después de dibujar: si hay una caja de texto con el foco, el cursor parpadea; si no, y nadie toca nada por
                // 2 segundos, se recorta la memoria.
                let blinking = match (self.dialog.as_ref(), self.settings_screen.as_ref()) {
                    (Some(d), _) => d.wants_blink(),
                    (None, Some(s)) => s.wants_blink(),
                    _ => false,
                };
                let delay = if blinking { BLINK } else { IDLE_TRIM };
                event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + delay));
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.force_full = true;
                self.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => {
                let state = m.state();
                self.mods = Modifiers { shift: state.shift_key(), ctrl: state.control_key(), alt: state.alt_key() };
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if let Some(key) = translate_key(&event, self.mods) {
                        self.on_key(key);
                    }
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.on_key(Key::Char(text));
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = self.to_logical(position.x, position.y);
                let (x, y) = self.mouse;
                let scale = self.scale();
                if let Some(d) = self.dialog.as_mut() {
                    {
                        let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                        d.mouse_move(&mut ctx, x, y);
                    }
                    let want_text = d.wants_text_cursor(x, y);
                    if want_text != self.text_cursor {
                        self.text_cursor = want_text;
                        if let Some(w) = &self.window {
                            w.set_cursor(if want_text { CursorIcon::Text } else { CursorIcon::Default });
                        }
                    }
                } else if let Some(s) = self.settings_screen.as_mut() {
                    {
                        let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                        s.mouse_move(&mut ctx, x, y);
                    }
                    // El cursor del mouse cambia a una "I" sobre las cajas de texto.
                    let want_text = s.wants_text_cursor(x, y);
                    if want_text != self.text_cursor {
                        self.text_cursor = want_text;
                        if let Some(w) = &self.window {
                            w.set_cursor(if want_text { CursorIcon::Text } else { CursorIcon::Default });
                        }
                    }
                } else {
                    let events = {
                        let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                        self.screen.mouse_move(&mut ctx, x, y)
                    };
                    self.handle_main_events(events);
                }
                self.redraw_if_damaged();
            }
            WindowEvent::CursorLeft { .. } => {
                let scale = self.scale();
                if let Some(d) = self.dialog.as_mut() {
                    let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                    d.mouse_leave(&mut ctx);
                } else if let Some(s) = self.settings_screen.as_mut() {
                    let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                    s.mouse_leave(&mut ctx);
                } else {
                    let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                    self.screen.mouse_leave(&mut ctx);
                }
                self.redraw_if_damaged();
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let (x, y) = self.mouse;
                let scale = self.scale();
                let now = self.now_ms();
                let mods = self.mods;
                if self.dialog.is_some() {
                    let events = {
                        let d = self.dialog.as_mut().expect("hay una ventanita");
                        match state {
                            ElementState::Pressed => {
                                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                                d.mouse_down(&mut ctx, x, y, mods, now)
                            }
                            ElementState::Released => d.mouse_up(x, y),
                        }
                    };
                    self.handle_dialog_events(events);
                    self.redraw_if_damaged();
                } else if self.settings_screen.is_some() {
                    let events = {
                        let s = self.settings_screen.as_mut().expect("hay una pantalla de Ajustes");
                        match state {
                            ElementState::Pressed => {
                                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                                s.mouse_down(&mut ctx, x, y, mods, now)
                            }
                            ElementState::Released => s.mouse_up(x, y),
                        }
                    };
                    self.handle_settings_events(events);
                    self.redraw_if_damaged();
                } else {
                    let events = match state {
                        ElementState::Pressed => {
                            let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                            self.screen.mouse_down(&mut ctx, x, y, mods, now)
                        }
                        ElementState::Released => self.screen.mouse_up(x, y),
                    };
                    self.handle_main_events(events);
                    if self.close_requested {
                        event_loop.exit();
                        return;
                    }
                    self.redraw_if_damaged();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                let (x, y) = self.mouse;
                match (self.dialog.as_mut(), self.settings_screen.as_mut()) {
                    (Some(d), _) => {
                        d.wheel(x, y, lines);
                        self.redraw_if_damaged();
                    }
                    (None, Some(s)) => {
                        s.wheel(x, y, lines);
                        self.redraw_if_damaged();
                    }
                    (None, None) => {
                        if self.screen.wheel(x, y, lines) {
                            self.request_redraw();
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("no se pudo iniciar el bucle de eventos");
    // Wait: no hace nada (ni gasta CPU) mientras no pase algo; solo se dibuja cuando hay un cambio.
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App::new(event_loop.create_proxy());
    event_loop.run_app(&mut app).expect("error en el bucle de eventos");
}
