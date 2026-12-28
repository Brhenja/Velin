//! "Información" de una instancia: versión, RAM y usuario (se pueden cambiar), carpeta, tamaño y tiempo jugado, y accesos a las
//! opciones de lanzamiento y a las copias. No toca el disco: avisa con `InfoEvent`s.

use crate::screen::TOP;
use velin_core::models::instance::format_play_time;
use velin_core::models::Instance;
use velin_core::services::language::Localization;
use velin_ui::{
    Button, ButtonStyle, Canvas, Control, Form, FormEvent, InputFilter, Key, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const INFO_SIZE: (f32, f32) = (440.0, 440.0 + TOP);

const ID_RAM: &str = "ram";
const ID_USER: &str = "user";
const ID_OPTIONS: &str = "options";
const ID_BACKUP: &str = "backup";
const ID_BACKUPS: &str = "backups";
const ID_SAVE: &str = "save";
const ID_CANCEL: &str = "cancel";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InfoEvent {
    DragWindow,
    Minimize,
    Close,
    Save { instance: String, ram_mb: i32, username: String },
    LaunchOptions(String),
    /// Copiar los mundos ahora.
    BackupNow(String),
    Backups(String),
}

pub struct InfoScreen {
    form: Form,
    title: TitleBar,
    /// El nombre de la instancia.
    pub instance: String,
    size_template: String,
    /// Hasta cuánta RAM conviene darle en esta PC (0 = no se sabe).
    recommended_mb: i32,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, INFO_SIZE.0, INFO_SIZE.1)
}

impl InfoScreen {
    /// `folder`: la carpeta de la instancia; `recommended_mb`: el máximo de RAM que conviene en esta PC.
    pub fn new(theme: UiTheme, loc: &Localization, instance: &Instance, folder: &str, recommended_mb: i32) -> InfoScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let loader = instance.loader_version.as_ref().map_or_else(|| instance.loader.name().to_string(), |v| format!("{} {v}", instance.loader.name()));
        form.add_text(r(12.0, 12.0, 416.0, 18.0), &format!("Minecraft {}  ·  {loader}", instance.mc_version), 13.0, false, true, false);
        form.add_label(r(12.0, 44.0, 200.0, 18.0), &loc.t("lbl_ram"), false);
        let mut ram = TextBox::new(r(12.0, 64.0, 110.0, 24.0), &instance.ram_mb.to_string());
        ram.filter = InputFilter::Digits;
        ram.editor.max_len = Some(6);
        form.add(ID_RAM, Control::Text(ram));
        form.add_label(r(12.0, 124.0, 200.0, 18.0), &loc.t("lbl_username"), false);
        let mut user = TextBox::new(r(12.0, 144.0, 220.0, 24.0), &instance.username);
        user.editor.max_len = Some(16);
        form.add(ID_USER, Control::Text(user));
        form.add_label(r(12.0, 178.0, 416.0, 18.0), &loc.t("info_folder"), false);
        form.add_text(r(12.0, 198.0, 416.0, 32.0), folder, 11.0, true, false, true);
        let mut played = format_play_time(instance.total_play_seconds);
        if played.is_empty() {
            played = "0 min".to_string();
        }
        let last = instance.last_played_utc.as_deref().and_then(|t| t.get(..10)).map_or_else(|| loc.t("info_never"), str::to_string);
        let stats = format!("{}   ·   {}", loc.t("info_played").replace("{0}", &played), loc.t("info_last_played").replace("{0}", &last));
        form.add_text(r(12.0, 258.0, 416.0, 18.0), &stats, 12.0, false, false, false);
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        form.add(ID_OPTIONS, button(r(12.0, 290.0, 416.0, 30.0), &loc.t("btn_launch_options")));
        form.add(ID_BACKUP, button(r(12.0, 328.0, 240.0, 30.0), &loc.t("btn_backup_now")));
        form.add(ID_BACKUPS, button(r(260.0, 328.0, 168.0, 30.0), &loc.t("btn_open_backups")));
        form.add(ID_SAVE, button(r(12.0, 392.0, 110.0, 32.0), &loc.t("btn_save")));
        form.add(ID_CANCEL, button(r(130.0, 392.0, 110.0, 32.0), &loc.t("btn_cancel")));
        let mut screen = InfoScreen {
            form,
            title: TitleBar::new(&loc.t("info_title").replace("{0}", &instance.name), INFO_SIZE.0, Some(RgbaImage::velin_icon())),
            instance: instance.name.clone(),
            size_template: loc.t("info_size"),
            recommended_mb,
        };
        screen.set_size(&loc.t("info_calculating"), false);
        screen.update_ram_hint();
        screen
    }

    fn typed_ram(&self) -> i32 {
        self.form.text_of(ID_RAM).and_then(|t| t.trim().parse().ok()).unwrap_or(0)
    }

    fn update_ram_hint(&mut self) {
        let text = match (self.recommended_mb, self.typed_ram()) {
            (0, _) => String::new(),
            (max, typed) if typed > max => format!("⚠ Más de lo recomendado para esta PC ({max} MB)."),
            (max, _) => format!("En esta PC conviene hasta {max} MB."),
        };
        self.form.set_note(r(12.0, 92.0, 416.0, 28.0), &text, 11.0);
    }

    /// El tamaño en disco, cuando termina de calcularse (`measured`) o el aviso de que se está calculando.
    pub fn set_size(&mut self, value: &str, measured: bool) {
        let text = if measured { self.size_template.replace("{0}", value) } else { value.to_string() };
        self.form.set_label("size", r(12.0, 236.0, 416.0, 18.0), &text);
    }

    fn save_event(&self) -> InfoEvent {
        let user = self.form.text_of(ID_USER).unwrap_or_default().trim().to_string();
        InfoEvent::Save { instance: self.instance.clone(), ram_mb: self.typed_ram().clamp(512, 65536), username: if user.is_empty() { "Player".to_string() } else { user } }
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<InfoEvent> {
        let mut out = Vec::new();
        for event in events {
            match event {
                FormEvent::Changed(id) if id == ID_RAM => self.update_ram_hint(),
                FormEvent::Activated(id) => match id.as_str() {
                    ID_OPTIONS => out.push(InfoEvent::LaunchOptions(self.instance.clone())),
                    ID_BACKUP => out.push(InfoEvent::BackupNow(self.instance.clone())),
                    ID_BACKUPS => out.push(InfoEvent::Backups(self.instance.clone())),
                    ID_SAVE => out.push(self.save_event()),
                    ID_CANCEL => out.push(InfoEvent::Close),
                    _ => {}
                },
                _ => {}
            }
        }
        out
    }

    /// Un aviso al pie (por ejemplo, el resultado de la copia).
    pub fn set_message(&mut self, text: &str) {
        self.form.set_label("message", r(12.0, 366.0, 416.0, 18.0), text);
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<InfoEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![InfoEvent::DragWindow],
            _ => return Vec::new(),
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<InfoEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![InfoEvent::Close],
            Some(TitleHit::Minimize) => return vec![InfoEvent::Minimize],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, _x: f32, _y: f32, _lines: f32) -> bool {
        false
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<InfoEvent> {
        if *key == Key::Escape {
            return vec![InfoEvent::Close];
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

crate::form_screen_basics!(InfoScreen, text);
