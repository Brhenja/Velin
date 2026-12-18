//! La ventanita de "Elegir versión...": las versiones de un mod para la instancia. La que se elige se instala y queda fijada.

use crate::screen::TOP;
use velin_core::services::language::Localization;
use velin_ui::{Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme};

pub const VERSIONS_SIZE: (f32, f32) = (560.0, 380.0 + TOP);

const ID_INSTALL: &str = "install";
const ID_CLOSE: &str = "close";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersionEvent {
    DragWindow,
    Minimize,
    Close,
    /// Instalar la versión de esa posición.
    Install(usize),
}

pub struct VersionScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, VERSIONS_SIZE.0, VERSIONS_SIZE.1)
}

impl VersionScreen {
    pub fn new(theme: UiTheme, loc: &Localization, project: &str, mc_version: &str, labels: Vec<String>) -> VersionScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        form.add_text(r(12.0, 10.0, 536.0, 36.0), &loc.t("pick_version_hint").replace("{0}", mc_version), 11.0, true, false, true);
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        form.add(ID_INSTALL, button(r(12.0, 334.0, 200.0, 32.0), &loc.t("btn_install_arrow")));
        form.add(ID_CLOSE, button(r(438.0, 334.0, 110.0, 32.0), &loc.t("btn_close")));
        let mut list = ListView::new(r(12.0, 50.0, 536.0, 274.0), labels);
        list.row_height = 28.0;
        list.panel_style = true;
        list.selected = Some(0);
        let title = loc.t("pick_version_title").replace("{0}", project);
        let mut screen = VersionScreen { form, list, title: TitleBar::new(&title, VERSIONS_SIZE.0, Some(RgbaImage::velin_icon())) };
        screen.form.mark(window_rect());
        screen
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

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<VersionEvent> {
        let mut out = Vec::new();
        for event in events {
            if let FormEvent::Activated(id) = event {
                match id.as_str() {
                    ID_INSTALL => out.extend(self.list.selected.map(VersionEvent::Install)),
                    ID_CLOSE => out.push(VersionEvent::Close),
                    _ => {}
                }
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<VersionEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![VersionEvent::DragWindow],
            _ => return Vec::new(),
        }
        if let Some(row) = self.list.row_at(x, y) {
            self.list.selected = Some(row);
            self.form.mark(self.list.rect.inset(-2.0));
            return Vec::new();
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<VersionEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![VersionEvent::Close],
            Some(TitleHit::Minimize) => return vec![VersionEvent::Minimize],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        let moved = self.list.rect.contains(x, y) && self.list.wheel(lines);
        if moved {
            self.form.mark(self.list.rect.inset(-2.0));
        }
        moved
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<VersionEvent> {
        if *key == Key::Escape {
            return vec![VersionEvent::Close];
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.list.draw(canvas, text, fonts, &theme);
            self.title.draw(canvas, text, fonts, &theme);
        });
    }
}
