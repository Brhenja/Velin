//! "Opciones de lanzamiento" de una instancia: cuenta, Java, tamaño de ventana, entrar directo a un servidor o mundo y argumentos
//! extra. No toca el disco: avisa con `LaunchOptionsEvent`s y quien la maneja aplica los valores.

use crate::screen::TOP;
use velin_core::models::Instance;
use velin_core::services::language::Localization;
use velin_ui::{
    Button, ButtonStyle, Canvas, Checkbox, Control, Dropdown, Form, FormEvent, InputFilter, Key, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const LAUNCH_SIZE: (f32, f32) = (440.0, 516.0 + TOP);

const ID_ACCOUNT: &str = "account";
const ID_RUNTIME: &str = "runtime";
const ID_JAVA: &str = "java";
const ID_BROWSE: &str = "browse";
const ID_DETECTED: &str = "detected";
const ID_WIDTH: &str = "width";
const ID_HEIGHT: &str = "height";
const ID_FULLSCREEN: &str = "fullscreen";
const ID_SERVER: &str = "server";
const ID_WORLD: &str = "world";
const ID_EXTRA: &str = "extra";
const ID_SAVE: &str = "save";
const ID_CANCEL: &str = "cancel";

/// Lo que se eligió, listo para copiar a la instancia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchValues {
    /// "" = la cuenta por defecto.
    pub account_id: String,
    /// "", "graalvm" o "semeru".
    pub java_runtime: String,
    pub java_path: String,
    pub window_width: i32,
    pub window_height: i32,
    pub fullscreen: bool,
    pub join_server: String,
    pub join_world: String,
    pub extra_game_args: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchOptionsEvent {
    DragWindow,
    Minimize,
    Close,
    /// Elegir el archivo de Java con el diálogo de Windows.
    Browse,
    /// Guardar estos valores en la instancia (`instance` es su nombre).
    Save { instance: String, values: LaunchValues },
}

pub struct LaunchOptionsScreen {
    form: Form,
    title: TitleBar,
    instance: String,
    /// Los identificadores de las cuentas del desplegable (la primera opción es "por defecto").
    account_ids: Vec<String>,
    /// Los Java detectados (desde la segunda opción del desplegable).
    detected: Vec<String>,
    graal_ok: bool,
    semeru_ok: bool,
    err_unavailable: String,
    err_java: String,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, LAUNCH_SIZE.0, LAUNCH_SIZE.1)
}

impl LaunchOptionsScreen {
    /// `accounts`: (id, texto); `javas`: (texto, ruta del ejecutable). `graal_ok`/`semeru_ok`: ese Java está instalado y activado.
    pub fn new(theme: UiTheme, loc: &Localization, instance: &Instance, accounts: Vec<(String, String)>, javas: Vec<(String, String)>, graal_ok: bool, semeru_ok: bool) -> LaunchOptionsScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let text_box = |rect: Rect, value: &str| Control::Text(TextBox::new(rect, value));
        form.add_label(r(12.0, 12.0, 416.0, 18.0), &loc.t("lo_account"), false);
        let mut names = vec![loc.t("lo_account_default")];
        names.extend(accounts.iter().map(|(_, label)| label.clone()));
        let selected = accounts.iter().position(|(id, _)| *id == instance.account_id).map_or(0, |i| i + 1);
        form.add(ID_ACCOUNT, Control::Drop(Dropdown::new(r(12.0, 32.0, 416.0, 24.0), names, selected)));

        form.add_label(r(12.0, 64.0, 416.0, 18.0), &loc.t("lo_java_runtime"), false);
        let unavailable = loc.t("lo_rt_unavailable");
        let runtimes = vec![
            loc.t("lo_rt_auto"),
            format!("{}{}", loc.t("lo_rt_graal"), if graal_ok { "" } else { &unavailable }),
            format!("{}{}", loc.t("lo_rt_semeru"), if semeru_ok { "" } else { &unavailable }),
            loc.t("lo_rt_custom"),
        ];
        let runtime = if !instance.java_path.is_empty() { 3 } else if instance.java_runtime == "graalvm" { 1 } else if instance.java_runtime == "semeru" { 2 } else { 0 };
        form.add(ID_RUNTIME, Control::Drop(Dropdown::new(r(12.0, 84.0, 416.0, 24.0), runtimes, runtime)));

        form.add_label(r(12.0, 116.0, 416.0, 18.0), &loc.t("lo_java"), false);
        form.add(ID_JAVA, text_box(r(12.0, 136.0, 304.0, 24.0), &instance.java_path));
        form.add(ID_BROWSE, Control::Button(Button::new(r(322.0, 135.0, 106.0, 26.0), &loc.t("btn_browse"), ButtonStyle::Normal).with_font_size(13.0)));
        let mut detected_names = vec![loc.t("lo_java_detected")];
        detected_names.extend(javas.iter().map(|(label, _)| label.clone()));
        form.add(ID_DETECTED, Control::Drop(Dropdown::new(r(12.0, 166.0, 416.0, 24.0), detected_names, 0)));

        form.add_label(r(12.0, 198.0, 416.0, 18.0), &loc.t("lo_resolution"), false);
        let digits = |rect: Rect, value: i32| {
            let mut t = TextBox::new(rect, &value.to_string());
            t.filter = InputFilter::Digits;
            t.editor.max_len = Some(4);
            Control::Text(t)
        };
        form.add(ID_WIDTH, digits(r(12.0, 218.0, 90.0, 24.0), instance.window_width.clamp(0, 7680)));
        form.add_label(r(108.0, 221.0, 14.0, 18.0), "×", false);
        form.add(ID_HEIGHT, digits(r(126.0, 218.0, 90.0, 24.0), instance.window_height.clamp(0, 4320)));
        form.add(ID_FULLSCREEN, Control::Check(Checkbox::new(r(12.0, 248.0, 416.0, 24.0), &loc.t("lo_fullscreen"), instance.fullscreen)));

        form.add_label(r(12.0, 280.0, 416.0, 18.0), &loc.t("lo_join_server"), false);
        form.add(ID_SERVER, text_box(r(12.0, 300.0, 416.0, 24.0), &instance.join_server));
        form.add_label(r(12.0, 332.0, 416.0, 18.0), &loc.t("lo_join_world"), false);
        form.add(ID_WORLD, text_box(r(12.0, 352.0, 416.0, 24.0), &instance.join_world));
        form.add_label(r(12.0, 384.0, 416.0, 18.0), &loc.t("lo_extra_args"), false);
        form.add(ID_EXTRA, text_box(r(12.0, 404.0, 416.0, 24.0), &instance.extra_game_args));

        form.add(ID_SAVE, Control::Button(Button::new(r(12.0, 470.0, 110.0, 32.0), &loc.t("btn_save"), ButtonStyle::Normal).with_font_size(13.0)));
        form.add(ID_CANCEL, Control::Button(Button::new(r(130.0, 470.0, 110.0, 32.0), &loc.t("btn_cancel"), ButtonStyle::Normal).with_font_size(13.0)));
        let title = loc.t("lo_title").replace("{0}", &instance.name);
        let mut screen = LaunchOptionsScreen {
            form,
            title: TitleBar::new(&title, LAUNCH_SIZE.0, Some(RgbaImage::velin_icon())),
            instance: instance.name.clone(),
            account_ids: accounts.into_iter().map(|(id, _)| id).collect(),
            detected: javas.into_iter().map(|(_, exe)| exe).collect(),
            graal_ok,
            semeru_ok,
            err_unavailable: loc.t("lo_rt_pick_unavailable"),
            err_java: loc.t("lo_java"),
        };
        screen.update_size_controls();
        screen
    }

    /// Con pantalla completa, el tamaño de ventana no se usa.
    fn update_size_controls(&mut self) {
        let full = self.form.checked(ID_FULLSCREEN).unwrap_or(false);
        for id in [ID_WIDTH, ID_HEIGHT] {
            self.form.set_enabled(id, !full);
        }
    }

    /// El Java elegido con el diálogo de archivos.
    pub fn set_java_path(&mut self, path: &str) {
        self.form.set_text(ID_JAVA, path);
        self.form.set_selected(ID_RUNTIME, 3);
        self.form.mark(window_rect());
    }

    pub fn set_message(&mut self, text: &str) {
        self.form.set_note(r(12.0, 436.0, 416.0, 30.0), text, 11.0);
    }

    fn collect(&mut self) -> Result<LaunchValues, String> {
        let runtime = self.form.selected(ID_RUNTIME).unwrap_or(0);
        let java = if runtime == 3 { self.form.text_of(ID_JAVA).unwrap_or_default().trim().to_string() } else { String::new() };
        if (runtime == 1 && !self.graal_ok) || (runtime == 2 && !self.semeru_ok) {
            return Err(self.err_unavailable.clone());
        }
        if !java.is_empty() && !std::path::Path::new(&java).is_file() {
            return Err(format!("{}\n{java}", self.err_java));
        }
        let number = |s: &Self, id: &str, max: i32| s.form.text_of(id).and_then(|t| t.trim().parse::<i32>().ok()).unwrap_or(0).clamp(0, max);
        let account_id = self.form.selected(ID_ACCOUNT).filter(|i| *i > 0).and_then(|i| self.account_ids.get(i - 1)).cloned().unwrap_or_default();
        let text = |s: &Self, id: &str| s.form.text_of(id).unwrap_or_default().trim().to_string();
        Ok(LaunchValues {
            account_id,
            java_runtime: match runtime {
                1 => "graalvm",
                2 => "semeru",
                _ => "",
            }
            .to_string(),
            java_path: java,
            window_width: number(self, ID_WIDTH, 7680),
            window_height: number(self, ID_HEIGHT, 4320),
            fullscreen: self.form.checked(ID_FULLSCREEN).unwrap_or(false),
            join_server: text(self, ID_SERVER),
            join_world: text(self, ID_WORLD),
            extra_game_args: text(self, ID_EXTRA),
        })
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<LaunchOptionsEvent> {
        let mut out = Vec::new();
        for event in events {
            match event {
                FormEvent::Changed(id) if id == ID_FULLSCREEN => self.update_size_controls(),
                // Escribir una ruta pasa a "personalizado"; elegir otra opción de Java borra la ruta.
                FormEvent::Changed(id) if id == ID_JAVA => {
                    if !self.form.text_of(ID_JAVA).unwrap_or_default().trim().is_empty() && self.form.selected(ID_RUNTIME) != Some(3) {
                        self.form.set_selected(ID_RUNTIME, 3);
                    }
                }
                FormEvent::Changed(id) if id == ID_RUNTIME => {
                    if self.form.selected(ID_RUNTIME) != Some(3) && !self.form.text_of(ID_JAVA).unwrap_or_default().is_empty() {
                        self.form.set_text(ID_JAVA, "");
                    }
                }
                FormEvent::Changed(id) if id == ID_DETECTED => {
                    if let Some(exe) = self.form.selected(ID_DETECTED).filter(|i| *i > 0).and_then(|i| self.detected.get(i - 1)).cloned() {
                        self.set_java_path(&exe);
                    }
                }
                FormEvent::Activated(id) => match id.as_str() {
                    ID_BROWSE => out.push(LaunchOptionsEvent::Browse),
                    ID_CANCEL => out.push(LaunchOptionsEvent::Close),
                    ID_SAVE => match self.collect() {
                        Ok(values) => out.push(LaunchOptionsEvent::Save { instance: self.instance.clone(), values }),
                        Err(message) => self.set_message(&message),
                    },
                    _ => {}
                },
                _ => {}
            }
        }
        out
    }

    pub fn mouse_move(&mut self, ctx: &mut TextCtx, x: f32, y: f32) {
        if self.title.mouse_move(x, y) {
            let rect = self.title.rect();
            self.form.mark(rect);
        }
        self.form.mouse_move(ctx, x, y);
    }

    pub fn mouse_leave(&mut self, ctx: &mut TextCtx) {
        self.mouse_move(ctx, -1.0, -1.0);
    }

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<LaunchOptionsEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![LaunchOptionsEvent::DragWindow],
            _ => return Vec::new(),
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<LaunchOptionsEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![LaunchOptionsEvent::Close],
            Some(TitleHit::Minimize) => return vec![LaunchOptionsEvent::Minimize],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        self.form.has_open_list() && self.form.wheel(x, y, lines)
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<LaunchOptionsEvent> {
        if *key == Key::Escape && !self.form.has_open_list() {
            return vec![LaunchOptionsEvent::Close];
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.title.draw(canvas, text, fonts, &theme);
        });
    }
}

crate::form_screen_basics!(LaunchOptionsScreen, text);

#[cfg(test)]
mod tests {
    use super::*;
    use velin_ui::MemoryClipboard;

    fn fixture() -> (Localization, TextEngine, UiFonts, MemoryClipboard) {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets");
        let lang = Localization::load(Some("es"), &assets.join("Lang"), &assets.join("Lang"));
        let mut text = TextEngine::new();
        let id = text.add_font(std::fs::read(assets.join("MedievalSharp.ttf")).unwrap()).unwrap();
        (lang, text, UiFonts { ui: id, plain: id }, MemoryClipboard::default())
    }

    fn screen(loc: &Localization, instance: &Instance) -> LaunchOptionsScreen {
        LaunchOptionsScreen::new(UiTheme::default(), loc, instance, vec![("a1".into(), "Alex".into()), ("a2".into(), "Steve".into())], vec![("Java 21".into(), "C:/j21/javaw.exe".into())], false, false)
    }

    #[test]
    fn guarda_lo_elegido_y_valida_el_java() {
        let (loc, mut text, fonts, mut clip) = fixture();
        let instance = Instance { name: "i".into(), account_id: "a2".into(), window_width: 1280, window_height: 720, join_server: "play.x.net".into(), ..Instance::default() };
        let mut s = screen(&loc, &instance);
        let mut ctx = TextCtx { text: &mut text, fonts, scale: 1.0, clipboard: &mut clip };
        let click = |s: &mut LaunchOptionsScreen, ctx: &mut TextCtx, x: f32, y: f32| {
            let mut events = s.mouse_down(ctx, x, y, Modifiers::NONE, 1000);
            events.extend(s.mouse_up(x, y));
            events
        };
        // Lo de la instancia queda cargado.
        let saved = click(&mut s, &mut ctx, 60.0, 470.0 + TOP + 16.0);
        let LaunchOptionsEvent::Save { instance: name, values } = &saved[0] else { panic!("{saved:?}") };
        assert_eq!((name.as_str(), values.account_id.as_str(), values.window_width, values.join_server.as_str(), values.java_runtime.as_str()), ("i", "a2", 1280, "play.x.net", ""));
        // Un Java que no existe no se guarda.
        s.set_java_path("C:/no/existe/javaw.exe");
        assert!(click(&mut s, &mut ctx, 60.0, 470.0 + TOP + 16.0).is_empty());
        // Elegir GraalVM (no instalado) tampoco.
        s.form.set_text(ID_JAVA, "");
        s.form.set_selected(ID_RUNTIME, 1);
        assert!(click(&mut s, &mut ctx, 60.0, 470.0 + TOP + 16.0).is_empty());
        // Cancelar y Escape cierran.
        assert_eq!(click(&mut s, &mut ctx, 180.0, 470.0 + TOP + 16.0), vec![LaunchOptionsEvent::Close]);
        assert_eq!(s.key(&mut ctx, &Key::Escape, Modifiers::NONE), vec![LaunchOptionsEvent::Close]);
    }
}
