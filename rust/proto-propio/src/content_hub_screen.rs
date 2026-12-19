//! "Contenido" de una instancia: elegir si abrir los resource packs, los shaders o los datapacks.

use crate::screen::TOP;
use velin_core::models::content::ContentType;
use velin_core::services::language::Localization;
use velin_ui::{Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme};

pub const HUB_SIZE: (f32, f32) = (360.0, 250.0 + TOP);

const KINDS: [(&str, ContentType, &str); 3] = [("rp", ContentType::ResourcePack, "ic_resourcepacks"), ("sh", ContentType::Shader, "ic_shaders"), ("dp", ContentType::DataPack, "ic_datapacks")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubEvent {
    DragWindow,
    Minimize,
    Close,
    Open(ContentTypeKey),
}

/// `ContentType` no se puede comparar de forma sencilla en eventos: se pasa su posición.
pub type ContentTypeKey = usize;

pub fn kind_at(index: usize) -> ContentType {
    KINDS.get(index).map_or(ContentType::ResourcePack, |k| k.1)
}

pub struct ContentHubScreen {
    form: Form,
    title: TitleBar,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, HUB_SIZE.0, HUB_SIZE.1)
}

impl ContentHubScreen {
    pub fn new(theme: UiTheme, loc: &Localization, instance: &str) -> ContentHubScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        for (i, (id, _, key)) in KINDS.iter().enumerate() {
            form.add(id, Control::Button(Button::new(r(30.0, 20.0 + i as f32 * 54.0, 300.0, 44.0), &loc.t(key), ButtonStyle::Normal).with_font_size(14.0)));
        }
        let title = loc.t("ic_title").replace("{0}", instance);
        ContentHubScreen { form, title: TitleBar::new(&title, HUB_SIZE.0, Some(RgbaImage::velin_icon())) }
    }

    pub fn set_theme(&mut self, theme: UiTheme) {
        self.form.theme = theme;
        self.form.mark_all(window_rect());
    }

    pub fn has_damage(&self) -> bool {
        self.form.has_damage()
    }

    pub fn take_damage(&mut self) -> Option<Rect> {
        self.form.take_damage()
    }

    pub fn mark_all(&mut self) {
        self.form.mark_all(window_rect());
    }

    pub fn animating(&self) -> bool {
        self.form.animating()
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.form.tick(dt)
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<HubEvent> {
        events
            .into_iter()
            .filter_map(|e| match e {
                FormEvent::Activated(id) => KINDS.iter().position(|k| k.0 == id).map(HubEvent::Open),
                _ => None,
            })
            .collect()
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<HubEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![HubEvent::DragWindow],
            _ => return Vec::new(),
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<HubEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![HubEvent::Close],
            Some(TitleHit::Minimize) => return vec![HubEvent::Minimize],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, _x: f32, _y: f32, _lines: f32) -> bool {
        false
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<HubEvent> {
        if *key == Key::Escape {
            return vec![HubEvent::Close];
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
