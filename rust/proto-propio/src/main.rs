// Sin ventana de consola en la versión release (Windows).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use proto_propio::screen::{Action, MainScreen, Texts, WINDOW_HEIGHT, WINDOW_WIDTH};
use velin_core::models::{Instance, ModLoader};
use velin_core::services::language::Localization;
use velin_core::services::paths::Paths;
use velin_core::services::{instances, settings, themes};
use velin_ui::{Canvas, Color, TextEngine, UiFonts, UiTheme};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowButtons, WindowId};

/// Colores del tema (los mismos .json que usa la versión en C#) pasados al formato de la interfaz propia.
fn ui_theme(theme: &velin_core::models::ThemeDefinition) -> UiTheme {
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

/// Una fuente "normal" del sistema para los textos chicos. Se prueban rutas conocidas de Windows y de Linux (no se carga nada más).
fn plain_font_candidates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        let fonts = PathBuf::from(windir).join("Fonts");
        list.push(fonts.join("segoeui.ttf"));
        list.push(fonts.join("arial.ttf"));
    }
    for path in [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ] {
        list.push(PathBuf::from(path));
    }
    list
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

fn load_fonts(paths: &Paths, text: &mut TextEngine, use_system_font: bool) -> UiFonts {
    // La fuente principal es la medieval de Velin (viene en Assets, igual que en la versión en C#).
    let medieval = std::fs::read(paths.base_dir().join("Assets").join("MedievalSharp.ttf")).ok().and_then(|b| text.add_font(b).ok());
    // La fuente del sistema (Segoe UI...) trae miles de letras y `fontdue` las procesa todas al cargarla: es lo más pesado del arranque.
    // Con `--sin-fuente-sistema` no se carga y todo se escribe con la medieval (sirve para medir cuánto pesa).
    let plain = if use_system_font {
        plain_font_candidates().into_iter().find_map(|p| std::fs::read(p).ok().and_then(|b| text.add_font(b).ok()))
    } else {
        None
    };

    match (medieval, plain) {
        (Some(ui), Some(plain)) => UiFonts { ui, plain },
        (Some(ui), None) => UiFonts { ui, plain: ui },
        (None, Some(plain)) => UiFonts { ui: plain, plain },
        (None, None) => {
            eprintln!("No se encontró ninguna fuente (falta Assets\\MedievalSharp.ttf y no hay una fuente del sistema conocida).");
            std::process::exit(1);
        }
    }
}

struct App {
    window: Option<Arc<Window>>,
    // El contexto se guarda mientras viva la superficie (algunas plataformas lo necesitan).
    context: Option<softbuffer::Context<Arc<Window>>>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    screen: MainScreen,
    text: TextEngine,
    fonts: UiFonts,
    /// Posición del mouse en unidades lógicas.
    mouse: (f32, f32),
}

impl App {
    fn new() -> App {
        // Los mismos archivos que usa la versión en C#: data\settings.json, data\instances, Assets\Lang y Assets\Themes.
        let paths = Paths::from_env();
        let app_settings = settings::load(&paths);
        let loc = Localization::load(Some(&app_settings.language), &paths.built_in_lang_dir(), &paths.user_lang_dir());
        let theme = themes::find_by_name(&paths, &app_settings.theme_name);

        let mut list = instances::load_all(&paths);
        let real = !list.is_empty();
        if !real {
            list = sample_instances();
        }

        let mut text = TextEngine::new();
        let use_system_font = !std::env::args().any(|a| a == "--sin-fuente-sistema");
        let fonts = load_fonts(&paths, &mut text, use_system_font);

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

        App {
            window: None,
            context: None,
            surface: None,
            screen: MainScreen::new(&texts, ui_theme(&theme), cards, status),
            text,
            fonts,
            mouse: (0.0, 0.0),
        }
    }

    fn scale(&self) -> f32 {
        self.window.as_ref().map(|w| w.scale_factor() as f32).unwrap_or(1.0)
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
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
        let damage = self.screen.take_damage();
        let mut buffer = match surface.buffer_mut() {
            Ok(b) => b,
            Err(_) => return,
        };
        // Si el búfer todavía tiene el dibujo anterior (age 1), alcanza con redibujar lo que cambió: gasta mucho menos CPU
        // (por ejemplo al scrollear la lista). Si no, se dibuja todo.
        let region = if buffer.age() == 1 { damage } else { None };
        {
            // Se dibuja directo en el búfer de la ventana: no hay ninguna copia extra de la imagen en memoria.
            let mut canvas = Canvas::new(&mut buffer, size.width as usize, size.height as usize, scale);
            self.screen.draw(&mut canvas, &mut self.text, self.fonts, region);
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
}

impl ApplicationHandler for App {
    // Cuando pasaron unos segundos sin hacer nada, se le devuelve a Windows la memoria que no se usa.
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            trim_memory();
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Velin 2.0 · prototipo propio")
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
                // Después de dibujar, si nadie toca nada por 2 segundos, se recorta la memoria.
                event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_secs(2)));
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.request_redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = self.to_logical(position.x, position.y);
                if self.screen.mouse_move(self.mouse.0, self.mouse.1) {
                    self.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if self.screen.mouse_leave() {
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let (x, y) = self.mouse;
                match state {
                    ElementState::Pressed => {
                        if self.screen.mouse_down(x, y) {
                            self.request_redraw();
                        }
                    }
                    ElementState::Released => {
                        let (redraw, action) = self.screen.mouse_up(x, y);
                        if let Some(action) = action {
                            // Es un prototipo: los botones solo dicen en la barra de abajo cuál se apretó.
                            let label = self.screen.label_of(action).to_string();
                            let extra = if action == Action::Play { " (no lanza nada)" } else { "" };
                            self.screen.set_status(format!("Botón: {label}{extra}"));
                        }
                        if redraw {
                            self.request_redraw();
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
                if self.screen.wheel(x, y, lines) {
                    self.request_redraw();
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
