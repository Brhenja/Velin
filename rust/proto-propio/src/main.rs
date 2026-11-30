// Sin ventana de consola en la versión release (Windows).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use proto_propio::screen::{Action, MainScreen, Texts, WINDOW_HEIGHT, WINDOW_WIDTH};
use proto_propio::settings_screen::{SettingsScreen, ID_CANCEL, ID_SAVE};
use velin_core::models::{AppSettings, Instance, ModLoader, ThemeDefinition};
use velin_core::services::language::{self, LanguageInfo, Localization};
use velin_core::services::paths::Paths;
use velin_core::services::{instances, settings, themes};
use velin_ui::{Canvas, Clipboard, Color, FormEvent, Key, Modifiers, TextCtx, TextEngine, UiFonts, UiTheme};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{CursorIcon, Window, WindowButtons, WindowId};

/// Colores del tema (los mismos .json que usa la versión en C#) pasados al formato de la interfaz propia.
fn ui_theme(theme: &ThemeDefinition) -> UiTheme {
    let default = UiTheme::default();
    let c = |hex: &str, fallback: Color| Color::from_hex(hex).unwrap_or(fallback);
    UiTheme {
        bg: c(&theme.bg_dark, default.bg),
        panel: c(&theme.control_bg, default.panel),
        text: c(&theme.control_text, default.text),
        accent: c(&theme.accent, default.accent),
        accent_text: c(&theme.button_text_on_accent, default.accent_text),
        input_bg: c(&theme.input_bg, default.input_bg),
        input_text: c(&theme.input_text, default.input_text),
        button_top: c(&theme.button_gradient_top, default.button_top),
        button_bottom: c(&theme.button_gradient_bottom, default.button_bottom),
    }
}

/// Si no hay instancias reales en `data\instances` se muestran 20 de ejemplo, para poder medir una lista con contenido.
fn sample_instances() -> Vec<Instance> {
    (1..=20)
        .map(|n| {
            let mut i = Instance::default();
            i.name = format!("Instancia de ejemplo {n}");
            i.mc_version = if n % 2 == 0 { "1.21.1".into() } else { "1.20.1".into() };
            i.loader = if n % 3 == 0 { ModLoader::NeoForge } else { ModLoader::Fabric };
            i.total_play_seconds = n * 1500;
            i
        })
        .collect()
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

struct App {
    window: Option<Arc<Window>>,
    // El contexto se guarda mientras viva la superficie (algunas plataformas lo necesitan).
    context: Option<softbuffer::Context<Arc<Window>>>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    paths: Paths,
    app_settings: AppSettings,
    loc: Localization,
    languages: Vec<LanguageInfo>,
    themes: Vec<ThemeDefinition>,
    ui_theme: UiTheme,
    screen: MainScreen,
    settings_screen: Option<SettingsScreen>,
    text: TextEngine,
    fonts: UiFonts,
    clipboard: SystemClipboard,
    mods: Modifiers,
    start: Instant,
    /// El título de la ventana: dice cómo salió la lectura de settings.json (útil para ver si el archivo se leyó bien).
    title: String,
    /// Posición del mouse en unidades lógicas.
    mouse: (f32, f32),
    text_cursor: bool,
    /// true = el próximo dibujo tiene que ser completo (por ejemplo al cambiar de pantalla).
    force_full: bool,
}

impl App {
    fn new() -> App {
        // Los mismos archivos que usa la versión en C#: data\settings.json, data\instances, Assets\Lang y Assets\Themes.
        let paths = Paths::from_env();
        let (app_settings, settings_source) = settings::load_report(&paths);
        let loc = Localization::load(Some(&app_settings.language), &paths.built_in_lang_dir(), &paths.user_lang_dir());
        let languages = language::available(&paths.built_in_lang_dir(), &paths.user_lang_dir());
        let theme_list = themes::load_all(&paths);
        let theme = themes::find_by_name(&paths, &app_settings.theme_name);
        let ui_theme = ui_theme(&theme);

        let mut list = instances::load_all(&paths);
        let real = !list.is_empty();
        if !real {
            list = sample_instances();
        }

        let mut text = TextEngine::new();
        let fonts = load_fonts(&paths, &mut text);

        let texts = Texts {
            play: loc.t("btn_play"),
            mods: loc.t("ic_mods"),
            modpacks: loc.t("ic_modpacks"),
            content: loc.t("btn_content"),
            open_folder: loc.t("btn_open_folder"),
            vault: loc.t("btn_vault"),
            settings: loc.t("btn_settings"),
            accounts: loc.t("btn_accounts"),
        };
        let cards: Vec<String> = list.iter().map(|i| i.list_card()).collect();
        let origin = if real { "leídas de data\\instances" } else { "de ejemplo" };
        let status = format!("Prototipo propio · tema: {} · idioma: {} · {} instancias ({})", theme.name, loc.lang(), list.len(), origin);
        let title = format!("Velin 2.0 · prototipo propio · {}", settings_source.describe());

        App {
            window: None,
            context: None,
            surface: None,
            paths,
            app_settings,
            loc,
            languages,
            themes: theme_list,
            ui_theme: ui_theme.clone(),
            screen: MainScreen::new(&texts, ui_theme, cards, status),
            settings_screen: None,
            text,
            fonts,
            clipboard: SystemClipboard::default(),
            mods: Modifiers::NONE,
            start: Instant::now(),
            title,
            mouse: (0.0, 0.0),
            text_cursor: false,
            force_full: true,
        }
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
        match &self.settings_screen {
            Some(s) => s.form.has_damage(),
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
        let damage = match self.settings_screen.as_mut() {
            Some(s) => s.form.take_damage(),
            None => self.screen.take_damage(),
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
            match self.settings_screen.as_ref() {
                Some(s) => s.form.draw(&mut canvas, &mut self.text, self.fonts, region),
                None => self.screen.draw(&mut canvas, &mut self.text, self.fonts, region),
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

    fn open_settings(&mut self) {
        let screen = SettingsScreen::new(&self.app_settings, &self.loc, self.languages.clone(), &self.themes, self.ui_theme.clone());
        self.settings_screen = Some(screen);
        self.force_full = true;
        self.request_redraw();
    }

    fn close_settings(&mut self) {
        self.settings_screen = None;
        self.force_full = true;
        if self.text_cursor {
            self.text_cursor = false;
            if let Some(w) = &self.window {
                w.set_cursor(CursorIcon::Default);
            }
        }
        self.request_redraw();
    }

    /// Reacciona a lo que pasó en el formulario de Ajustes.
    fn handle_form_events(&mut self, events: Vec<FormEvent>) {
        for event in events {
            if let FormEvent::Activated(id) = event {
                if id == ID_SAVE {
                    let new_settings = match self.settings_screen.as_ref() {
                        Some(s) => s.collect(&self.app_settings),
                        None => return,
                    };
                    let message = match settings::save(&self.paths, &new_settings) {
                        Ok(()) => {
                            self.app_settings = new_settings;
                            self.loc.t("settings_saved")
                        }
                        Err(e) => format!("No se pudo guardar: {e}"),
                    };
                    self.close_settings();
                    self.screen.set_status(message);
                    self.request_redraw();
                    return;
                }
                if id == ID_CANCEL {
                    self.close_settings();
                    return;
                }
            }
        }
    }

    fn on_key(&mut self, key: Key) {
        let scale = self.scale();
        if let Some(s) = self.settings_screen.as_mut() {
            // Escape cierra la lista abierta y, si no hay ninguna, la ventana de Ajustes.
            if key == Key::Escape && !s.form.has_open_list() {
                self.close_settings();
                return;
            }
            let events = {
                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                s.form.key(&mut ctx, &key, self.mods)
            };
            self.handle_form_events(events);
            self.redraw_if_damaged();
        }
    }
}

impl ApplicationHandler for App {
    // Cuando pasa el tiempo programado: hace parpadear el cursor de una caja de texto o, si nadie toca nada, devuelve la memoria.
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            let blinking = self.settings_screen.as_mut().map(|s| s.form.tick_caret()).unwrap_or(false);
            if blinking {
                self.request_redraw();
            } else {
                trim_memory();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(LogicalSize::new(WINDOW_WIDTH as f64, WINDOW_HEIGHT as f64))
            .with_resizable(false)
            .with_enabled_buttons(WindowButtons::CLOSE | WindowButtons::MINIMIZE);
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
                let blinking = self.settings_screen.as_ref().map(|s| s.form.wants_blink()).unwrap_or(false);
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
                if let Some(s) = self.settings_screen.as_mut() {
                    {
                        let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                        s.form.mouse_move(&mut ctx, x, y);
                    }
                    // El cursor del mouse cambia a una "I" sobre las cajas de texto.
                    let want_text = s.form.wants_text_cursor(x, y);
                    if want_text != self.text_cursor {
                        self.text_cursor = want_text;
                        if let Some(w) = &self.window {
                            w.set_cursor(if want_text { CursorIcon::Text } else { CursorIcon::Default });
                        }
                    }
                } else if self.screen.mouse_move(x, y) {
                    self.request_redraw();
                }
                self.redraw_if_damaged();
            }
            WindowEvent::CursorLeft { .. } => {
                if self.settings_screen.is_none() && self.screen.mouse_leave() {
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let (x, y) = self.mouse;
                let scale = self.scale();
                let now = self.now_ms();
                if self.settings_screen.is_some() {
                    let events = {
                        let mods = self.mods;
                        let s = self.settings_screen.as_mut().expect("hay una pantalla de Ajustes");
                        match state {
                            ElementState::Pressed => {
                                let mut ctx = TextCtx { text: &mut self.text, fonts: self.fonts, scale, clipboard: &mut self.clipboard };
                                s.form.mouse_down(&mut ctx, x, y, mods, now)
                            }
                            ElementState::Released => s.form.mouse_up(x, y),
                        }
                    };
                    self.handle_form_events(events);
                    self.redraw_if_damaged();
                } else {
                    match state {
                        ElementState::Pressed => {
                            if self.screen.mouse_down(x, y) {
                                self.request_redraw();
                            }
                        }
                        ElementState::Released => {
                            let (redraw, action) = self.screen.mouse_up(x, y);
                            match action {
                                Some(Action::Settings) => self.open_settings(),
                                Some(action) => {
                                    // Es un prototipo: los demás botones solo dicen en la barra de abajo cuál se apretó.
                                    let label = self.screen.label_of(action).to_string();
                                    let extra = if action == Action::Play { " (no lanza nada)" } else { "" };
                                    self.screen.set_status(format!("Botón: {label}{extra}"));
                                }
                                None => {}
                            }
                            if redraw || self.screen.has_damage() {
                                self.request_redraw();
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                let (x, y) = self.mouse;
                match self.settings_screen.as_mut() {
                    Some(s) => {
                        s.form.wheel(x, y, lines);
                        self.redraw_if_damaged();
                    }
                    None => {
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
    let event_loop = EventLoop::new().expect("no se pudo iniciar el bucle de eventos");
    // Wait: no hace nada (ni gasta CPU) mientras no pase algo; solo se dibuja cuando hay un cambio.
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App::new();
    event_loop.run_app(&mut app).expect("error en el bucle de eventos");
}
