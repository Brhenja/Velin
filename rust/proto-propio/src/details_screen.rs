//! La ventana de "Detalles" de un mod: título, autor, descargas, enlaces oficiales y la descripción (en texto, que se desplaza).

use crate::screen::TOP;
use velin_core::models::content::ContentProject;
use velin_core::services::content_text::wrap;
use velin_core::services::language::Localization;
use velin_core::services::project_details::{is_safe_url, ProjectDetails};
use velin_ui::{Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme};

pub const DETAILS_SIZE: (f32, f32) = (720.0, 600.0 + TOP);

/// Cuántas letras entran en un renglón de la descripción.
const WRAP_CHARS: usize = 96;
const ID_CLOSE: &str = "close";
const LINK_PREFIX: &str = "link";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailsEvent {
    DragWindow,
    Minimize,
    Close,
    OpenUrl(String),
}

pub struct DetailsScreen {
    form: Form,
    body: ListView,
    title: TitleBar,
    links: Vec<String>,
    template_by: String,
    template_downloads: String,
    no_description: String,
    error_text: String,
    source_name: &'static str,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, DETAILS_SIZE.0, DETAILS_SIZE.1)
}

impl DetailsScreen {
    pub fn new(theme: UiTheme, loc: &Localization, project: &ContentProject) -> DetailsScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let close = Control::Button(Button::new(r(588.0, 556.0, 120.0, 32.0), &loc.t("btn_close"), ButtonStyle::Normal).with_font_size(13.0));
        form.add(ID_CLOSE, close);
        let mut body = ListView::new(r(12.0, 122.0, 696.0, 426.0), Vec::new());
        body.row_height = 20.0;
        body.panel_style = true;
        let mut screen = DetailsScreen {
            form,
            body,
            title: TitleBar::new(&project.title, DETAILS_SIZE.0, Some(RgbaImage::velin_icon())),
            links: Vec::new(),
            template_by: loc.t("detail_by"),
            template_downloads: loc.t("detail_downloads"),
            no_description: loc.t("detail_no_description"),
            error_text: loc.t("detail_error"),
            source_name: if project.source == velin_core::models::content::ContentSource::CurseForge { "CurseForge" } else { "Modrinth" },
        };
        screen.show_header(&project.title, &loc.t("detail_loading"));
        screen
    }

    fn show_header(&mut self, title: &str, meta: &str) {
        self.form.labels_clear();
        self.form.add_text(r(12.0, 10.0, 696.0, 28.0), title, 15.0, false, true, false);
        self.form.add_text(r(12.0, 42.0, 696.0, 36.0), meta, 12.0, true, false, true);
        self.form.mark(window_rect());
    }

    /// Cuando llegan los datos: el encabezado, los enlaces y la descripción.
    pub fn set_details(&mut self, details: &ProjectDetails, loc: &Localization) {
        let mut parts = Vec::new();
        if !details.author.is_empty() {
            parts.push(self.template_by.replace("{0}", &details.author));
        }
        parts.push(self.template_downloads.replace("{0}", &velin_core::models::content::format_thousands(details.downloads, '.')));
        parts.push(self.source_name.to_string());
        let mut meta = parts.join("  ·  ");
        if !details.summary.is_empty() {
            meta.push('\n');
            meta.push_str(&details.summary);
        }
        self.show_header(&details.title, &meta);
        self.build_links(details, loc);
        let text = if details.body.trim().is_empty() { if details.summary.is_empty() { self.no_description.clone() } else { details.summary.clone() } } else { details.body.clone() };
        let mut list = ListView::new(self.body.rect, wrap(&text, WRAP_CHARS));
        list.row_height = 20.0;
        list.panel_style = true;
        self.body = list;
        self.form.mark(window_rect());
    }

    pub fn set_error(&mut self, message: &str) {
        let error = format!("{} {}", self.error_text, message);
        self.show_header(&self.title_text(), &error);
    }

    fn title_text(&self) -> String {
        self.title.title.clone()
    }

    /// Un botón por enlace oficial (hasta cinco), cada uno del ancho de su texto.
    fn build_links(&mut self, details: &ProjectDetails, loc: &Localization) {
        let _ = loc;
        for i in 0..self.links.len() {
            self.form.remove(&format!("{LINK_PREFIX}{i}"));
        }
        self.links.clear();
        let mut x = 12.0;
        for link in details.links.iter().take(5).filter(|l| is_safe_url(&l.url)) {
            let width = (link.label.chars().count() as f32 * 8.0 + 28.0).max(90.0);
            let id = format!("{LINK_PREFIX}{}", self.links.len());
            self.form.add(&id, Control::Button(Button::new(r(x, 84.0, width, 28.0), &link.label, ButtonStyle::Normal).with_font_size(13.0)));
            self.links.push(link.url.clone());
            x += width + 6.0;
        }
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

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<DetailsEvent> {
        let mut out = Vec::new();
        for event in events {
            if let FormEvent::Activated(id) = event {
                if id == ID_CLOSE {
                    out.push(DetailsEvent::Close);
                } else if let Some(url) = id.strip_prefix(LINK_PREFIX).and_then(|n| n.parse::<usize>().ok()).and_then(|n| self.links.get(n)) {
                    out.push(DetailsEvent::OpenUrl(url.clone()));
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<DetailsEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![DetailsEvent::DragWindow],
            _ => return Vec::new(),
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<DetailsEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![DetailsEvent::Close],
            Some(TitleHit::Minimize) => return vec![DetailsEvent::Minimize],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        let moved = self.body.rect.contains(x, y) && self.body.wheel(lines);
        if moved {
            self.form.mark(self.body.rect.inset(-2.0));
        }
        moved
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<DetailsEvent> {
        if *key == Key::Escape {
            return vec![DetailsEvent::Close];
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.body.draw(canvas, text, fonts, &theme);
            self.title.draw(canvas, text, fonts, &theme);
        });
    }
}
