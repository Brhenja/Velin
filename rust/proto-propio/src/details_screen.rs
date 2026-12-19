//! La ventana de "Detalles" de un mod: título, autor, descargas, enlaces oficiales y la descripción (en texto, que se desplaza).

use crate::screen::TOP;
use velin_core::models::content::ContentProject;
use velin_core::services::content_text::wrap;
use velin_core::services::language::Localization;
use velin_core::services::project_details::{is_safe_url, ProjectDetails};
use velin_ui::{RgbaImage as Img, Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme};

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
    /// Hay que bajar una imagen: de qué lugar es y sus direcciones (la principal y las de respaldo).
    LoadImage(ImageSlot, Vec<String>),
}

/// En qué está una imagen de la galería.
enum Pic {
    Loading,
    Ready(Img),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSlot {
    Icon,
    Gallery(usize),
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
    icon: Option<Img>,
    gallery_urls: Vec<Vec<String>>,
    /// Por imagen de la galería: `None` = todavía no se pidió.
    gallery_images: Vec<Option<Pic>>,
    shown: usize,
    loading_text: String,
    header_title: String,
    header_meta: String,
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
            icon: None,
            gallery_urls: Vec::new(),
            gallery_images: Vec::new(),
            shown: 0,
            loading_text: loc.t("detail_loading"),
            header_title: String::new(),
            header_meta: String::new(),
            source_name: if project.source == velin_core::models::content::ContentSource::CurseForge { "CurseForge" } else { "Modrinth" },
        };
        screen.show_header(&project.title, &loc.t("detail_loading"));
        screen
    }

    fn show_header(&mut self, title: &str, meta: &str) {
        self.header_title = title.to_string();
        self.header_meta = meta.to_string();
        self.form.labels_clear();
        self.form.add_text(r(84.0, 10.0, 624.0, 28.0), title, 15.0, false, true, false);
        self.form.add_text(r(84.0, 40.0, 624.0, 40.0), meta, 12.0, true, false, true);
        if !self.gallery_urls.is_empty() {
            let counter = format!("{} / {}", self.shown + 1, self.gallery_urls.len());
            self.form.add_text(r(300.0, 302.0, 120.0, 18.0), &counter, 11.0, true, false, false);
        }
        self.form.mark(window_rect());
    }

    /// Cuando llegan los datos: el encabezado, los enlaces y la descripción.
    pub fn set_details(&mut self, details: &ProjectDetails, loc: &Localization) -> Vec<DetailsEvent> {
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
        self.gallery_urls = details.gallery.clone();
        self.gallery_images = (0..self.gallery_urls.len()).map(|_| None).collect();
        self.shown = 0;
        self.layout_gallery();
        let mut list = ListView::new(self.body.rect, wrap(&text, WRAP_CHARS));
        list.row_height = 20.0;
        list.panel_style = true;
        self.body = list;
        self.show_header(&details.title, &meta);
        let mut events = Vec::new();
        if !details.icon.is_empty() {
            events.push(DetailsEvent::LoadImage(ImageSlot::Icon, details.icon.clone()));
        }
        events.extend(self.request_gallery(0));
        events
    }

    /// Con galería, el cuerpo baja y aparecen las flechas; sin ella, el cuerpo ocupa todo.
    fn layout_gallery(&mut self) {
        self.form.remove("prev");
        self.form.remove("next");
        let body = if self.gallery_urls.is_empty() {
            r(12.0, 122.0, 696.0, 426.0)
        } else {
            let nav = |label: &str, x: f32| Control::Button(Button::new(r(x, 200.0, 34.0, 44.0), label, ButtonStyle::Normal).with_font_size(16.0));
            self.form.add("prev", nav("<", 16.0));
            self.form.add("next", nav(">", 670.0));
            r(12.0, 330.0, 696.0, 218.0)
        };
        self.body = ListView::new(body, Vec::new());
    }

    fn gallery_rect(&self) -> Rect {
        r(12.0, 122.0, 696.0, 200.0)
    }

    /// Pide la imagen de la galería si todavía no se pidió.
    fn request_gallery(&mut self, index: usize) -> Option<DetailsEvent> {
        let slot = self.gallery_images.get_mut(index)?;
        if slot.is_some() {
            return None;
        }
        *slot = Some(Pic::Loading);
        Some(DetailsEvent::LoadImage(ImageSlot::Gallery(index), self.gallery_urls[index].clone()))
    }

    /// Llegó (o falló) una imagen.
    pub fn set_image(&mut self, slot: ImageSlot, image: Result<Img, String>) {
        match slot {
            ImageSlot::Icon => self.icon = image.ok(),
            ImageSlot::Gallery(i) => {
                if let Some(entry) = self.gallery_images.get_mut(i) {
                    *entry = Some(match image {
                        Ok(img) => Pic::Ready(img),
                        Err(reason) => Pic::Failed(reason),
                    });
                }
            }
        }
        self.form.mark(window_rect());
    }

    fn step_gallery(&mut self, forward: bool) -> Vec<DetailsEvent> {
        let n = self.gallery_urls.len();
        if n == 0 {
            return Vec::new();
        }
        self.shown = if forward { (self.shown + 1) % n } else { (self.shown + n - 1) % n };
        let title = self.title.title.clone();
        let _ = title;
        let events = self.request_gallery(self.shown).into_iter().collect();
        self.form.mark(window_rect());
        events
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

    /// El "2 / 5" de la galería.
    fn refresh_counter(&mut self) {
        // Los textos sueltos se rehacen enteros: el encabezado es lo único además del contador.
        let (title, meta) = (self.header_title.clone(), self.header_meta.clone());
        self.show_header(&title, &meta);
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
                } else if id == "prev" || id == "next" {
                    out.extend(self.step_gallery(id == "next"));
                    self.refresh_counter();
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
            if let Some(icon) = &self.icon {
                canvas.draw_image(icon, r(12.0, 10.0, 64.0, 64.0));
            }
            if !self.gallery_urls.is_empty() {
                let area = self.gallery_rect();
                canvas.fill_rect(area, theme.panel);
                match self.gallery_images.get(self.shown) {
                    Some(Some(Pic::Ready(image))) => {
                        // Entera y sin deformarse, centrada.
                        let scale = (area.w / image.width as f32).min(area.h / image.height as f32);
                        let (w, h) = (image.width as f32 * scale, image.height as f32 * scale);
                        canvas.draw_image(image, Rect::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h));
                    }
                    Some(Some(Pic::Failed(reason))) => {
                        let line = text.ellipsize(fonts.plain, &format!("No se pudo cargar esta imagen: {reason}"), 12.0, canvas.scale(), area.w - 24.0);
                        text.draw(canvas, fonts.plain, &line, area.x + 12.0, area.y + 12.0, 12.0, theme.text);
                    }
                    Some(None) | None => {}
                    Some(Some(Pic::Loading)) => {
                        let at = Rect::new(area.x + 12.0, area.y + 12.0, 300.0, 20.0);
                        text.draw(canvas, fonts.plain, &self.loading_text, at.x, at.y, 12.0, theme.text);
                    }
                }
            }
            self.body.draw(canvas, text, fonts, &theme);
            self.title.draw(canvas, text, fonts, &theme);
        });
    }
}
