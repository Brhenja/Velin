//! La ventana para buscar mods en Modrinth e instalarlos en una instancia. No habla con internet: avisa con `SearchEvent`s.

use crate::screen::TOP;
use velin_core::models::modrinth::ModrinthSearchHit;
use velin_core::services::language::Localization;
use velin_ui::{
    Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const SEARCH_SIZE: (f32, f32) = (520.0, 420.0 + TOP);

const ID_QUERY: &str = "query";
const ID_SEARCH: &str = "search";
const ID_INSTALL: &str = "install";
const ID_CLOSE: &str = "close";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchEvent {
    DragWindow,
    Minimize,
    Close,
    Search(String),
    Install { project_id: String, title: String },
}

pub struct ModSearchScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
    hits: Vec<ModrinthSearchHit>,
    /// La instancia donde se instala lo que se elija.
    pub instance: String,
    downloads_template: String,
    busy: bool,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, SEARCH_SIZE.0, SEARCH_SIZE.1)
}

fn message_area() -> Rect {
    r(12.0, 376.0, 496.0, 36.0)
}

/// 1234 -> "1.2 k", 2500000 -> "2.5 M".
fn short_count(n: i64) -> String {
    match n {
        1_000_000.. => format!("{:.1} M", n as f64 / 1_000_000.0),
        1_000.. => format!("{:.1} k", n as f64 / 1_000.0),
        _ => n.to_string(),
    }
}

impl ModSearchScreen {
    pub fn new(theme: UiTheme, loc: &Localization, instance: &str) -> ModSearchScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let mut query = TextBox::new(r(12.0, 12.0, 340.0, 28.0), "");
        query.placeholder = "Modrinth".to_string();
        form.add(ID_QUERY, Control::Text(query));
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        form.add(ID_SEARCH, button(r(360.0, 10.0, 148.0, 32.0), &loc.t("btn_search")));
        form.add(ID_INSTALL, button(r(12.0, 334.0, 280.0, 34.0), &loc.t("btn_install_arrow")));
        form.add(ID_CLOSE, button(r(398.0, 334.0, 110.0, 34.0), &loc.t("btn_close")));
        let mut screen = ModSearchScreen {
            form,
            list: ListView::new(r(12.0, 50.0, 496.0, 274.0), Vec::new()),
            title: TitleBar::new(&format!("Modrinth · {instance}"), SEARCH_SIZE.0, Some(RgbaImage::velin_icon())),
            hits: Vec::new(),
            instance: instance.to_string(),
            downloads_template: loc.t("detail_downloads"),
            busy: false,
        };
        screen.form.set_focus_id(ID_QUERY);
        screen.apply_enabled();
        screen
    }

    fn selected(&self) -> Option<&ModrinthSearchHit> {
        self.list.selected.and_then(|i| self.hits.get(i))
    }

    pub fn set_results(&mut self, hits: Vec<ModrinthSearchHit>) {
        let items = hits
            .iter()
            .map(|h| format!("{}  ·  {}  ·  {}", h.title, h.author, self.downloads_template.replace("{0}", &short_count(h.downloads))))
            .collect();
        let mut list = ListView::new(self.list.rect, items);
        list.row_height = 28.0;
        list.panel_style = true;
        self.list = list;
        self.hits = hits;
        self.apply_enabled();
    }

    /// Mientras busca o instala no se puede pedir otra cosa.
    pub fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        self.apply_enabled();
    }

    fn apply_enabled(&mut self) {
        let (busy, has) = (self.busy, self.list.selected.is_some());
        for (id, on) in [(ID_SEARCH, !busy), (ID_INSTALL, !busy && has)] {
            if let Some(b) = self.form.button_mut(id) {
                b.enabled = on;
            }
        }
        self.form.mark(window_rect());
    }

    pub fn set_message(&mut self, text: &str) {
        self.form.labels_clear();
        if !text.is_empty() {
            self.form.add_text(message_area(), text, 11.0, false, false, true);
        }
        self.form.mark(window_rect());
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

    pub fn wants_blink(&self) -> bool {
        self.form.wants_blink()
    }

    pub fn tick_caret(&mut self) -> bool {
        self.form.tick_caret()
    }

    pub fn wants_text_cursor(&self, x: f32, y: f32) -> bool {
        self.form.wants_text_cursor(x, y)
    }

    fn query(&self) -> String {
        self.form.text_of(ID_QUERY).unwrap_or_default().trim().to_string()
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<SearchEvent> {
        let mut out = Vec::new();
        for event in events {
            let FormEvent::Activated(id) = event else { continue };
            match id.as_str() {
                ID_SEARCH => out.push(SearchEvent::Search(self.query())),
                ID_INSTALL => {
                    if let Some(h) = self.selected() {
                        out.push(SearchEvent::Install { project_id: h.project_id.clone(), title: h.title.clone() });
                    }
                }
                ID_CLOSE => out.push(SearchEvent::Close),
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<SearchEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![SearchEvent::DragWindow],
            _ => return Vec::new(),
        }
        if let Some(row) = self.list.row_at(x, y) {
            if self.list.selected != Some(row) {
                self.list.selected = Some(row);
                self.apply_enabled();
            }
            return Vec::new();
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<SearchEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![SearchEvent::Close],
            Some(TitleHit::Minimize) => return vec![SearchEvent::Minimize],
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

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<SearchEvent> {
        match key {
            Key::Escape => return vec![SearchEvent::Close],
            Key::Enter if !self.busy && self.form.focus_id() == Some(ID_QUERY) => return vec![SearchEvent::Search(self.query())],
            _ => {}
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

#[cfg(test)]
mod tests {
    use super::short_count;

    #[test]
    fn cuenta_corta() {
        assert_eq!((short_count(999).as_str(), short_count(1234).as_str(), short_count(2_500_000).as_str()), ("999", "1.2 k", "2.5 M"));
    }
}
