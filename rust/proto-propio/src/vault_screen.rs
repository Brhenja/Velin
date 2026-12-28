//! El Vault: una carpeta personal para guardar archivos (mods sueltos, mundos, lo que sea). Se navega con doble clic. No toca el disco:
//! avisa con `VaultEvent`s y quien la maneja le entrega el contenido con `set_entries`.

use crate::screen::TOP;
use velin_core::services::language::Localization;
use velin_core::services::vault::{format_size, Entry};
use velin_ui::{Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme};

pub const VAULT_SIZE: (f32, f32) = (600.0, 440.0 + TOP);

const ID_UP: &str = "up";
const ID_OPEN: &str = "open";
const ID_ADD: &str = "add";
const ID_FOLDER: &str = "folder";
const ID_RENAME: &str = "rename";
const ID_DELETE: &str = "delete";
const ID_EXPLORER: &str = "explorer";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultEvent {
    DragWindow,
    Minimize,
    Close,
    /// Entrar a una carpeta o abrir un archivo.
    Open(String),
    Up,
    Add,
    NewFolder,
    Rename(String),
    Delete(String),
    Explorer,
}

pub struct VaultScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
    entries: Vec<Entry>,
    /// Dónde estamos, desde la raíz (vacío = la raíz).
    pub folder: Vec<String>,
    delete_label: String,
    confirming: bool,
    last_click: Option<(u64, usize)>,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, VAULT_SIZE.0, VAULT_SIZE.1)
}

impl VaultScreen {
    pub fn new(theme: UiTheme, loc: &Localization) -> VaultScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        let delete_label = loc.t("bk_delete");
        form.add(ID_UP, button(r(12.0, 10.0, 40.0, 28.0), "↑"));
        form.add(ID_ADD, button(r(12.0, 398.0, 118.0, 32.0), &loc.t("btn_add_file")));
        form.add(ID_FOLDER, button(r(136.0, 398.0, 112.0, 32.0), &loc.t("btn_new_folder")));
        form.add(ID_RENAME, button(r(254.0, 398.0, 100.0, 32.0), &loc.t("ctx_rename")));
        form.add(ID_DELETE, button(r(360.0, 398.0, 90.0, 32.0), &delete_label));
        form.add(ID_OPEN, button(r(456.0, 398.0, 132.0, 32.0), &loc.t("ctx_open")));
        form.add(ID_EXPLORER, button(r(456.0, 10.0, 132.0, 28.0), "Explorer"));
        let mut screen = VaultScreen {
            form,
            list: ListView::new(r(12.0, 46.0, 576.0, 344.0), Vec::new()),
            title: TitleBar::new(&loc.t("vault_title"), VAULT_SIZE.0, Some(RgbaImage::velin_icon())),
            entries: Vec::new(),
            folder: Vec::new(),
            delete_label,
            confirming: false,
            last_click: None,
        };
        screen.set_entries(Vec::new());
        screen
    }

    fn selected(&self) -> Option<&Entry> {
        self.list.selected.and_then(|i| self.entries.get(i))
    }

    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        let items = entries.iter().map(|e| if e.is_dir { format!("▸ {}", e.name) } else { format!("{}    ({})", e.name, format_size(e.size)) }).collect();
        let mut list = ListView::new(self.list.rect, items);
        list.row_height = 26.0;
        list.panel_style = true;
        self.list = list;
        self.entries = entries;
        self.last_click = None;
        self.apply_enabled();
        let path = if self.folder.is_empty() { "/".to_string() } else { format!("/{}", self.folder.join("/")) };
        self.form.labels_clear();
        self.form.add_text(r(60.0, 16.0, 380.0, 18.0), &path, 12.0, true, false, false);
    }

    pub fn set_message(&mut self, text: &str) {
        self.form.set_note(r(12.0, 432.0, 576.0, 8.0), text, 10.0);
    }

    fn apply_enabled(&mut self) {
        let has = self.list.selected.is_some();
        self.confirming = false;
        let label = self.delete_label.clone();
        if let Some(b) = self.form.button_mut(ID_DELETE) {
            b.label = label;
        }
        for (id, on) in [(ID_UP, !self.folder.is_empty()), (ID_RENAME, has), (ID_DELETE, has), (ID_OPEN, has)] {
            self.form.set_enabled(id, on);
        }
        self.form.mark(window_rect());
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<VaultEvent> {
        let mut out = Vec::new();
        for event in events {
            let FormEvent::Activated(id) = event else { continue };
            let name = self.selected().map(|e| e.name.clone());
            match (id.as_str(), name) {
                (ID_UP, _) => out.push(VaultEvent::Up),
                (ID_ADD, _) => out.push(VaultEvent::Add),
                (ID_FOLDER, _) => out.push(VaultEvent::NewFolder),
                (ID_EXPLORER, _) => out.push(VaultEvent::Explorer),
                (ID_OPEN, Some(n)) => out.push(VaultEvent::Open(n)),
                (ID_RENAME, Some(n)) => out.push(VaultEvent::Rename(n)),
                (ID_DELETE, Some(n)) => {
                    // El primer clic pregunta; el segundo borra.
                    if self.confirming {
                        out.push(VaultEvent::Delete(n));
                    } else {
                        self.confirming = true;
                        let label = format!("{}?", self.delete_label);
                        if let Some(b) = self.form.button_mut(ID_DELETE) {
                            b.label = label;
                        }
                        self.form.mark(window_rect());
                    }
                }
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<VaultEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![VaultEvent::DragWindow],
            _ => return Vec::new(),
        }
        if let Some(row) = self.list.row_at(x, y) {
            let double = self.last_click.map_or(false, |(t, i)| i == row && now_ms.saturating_sub(t) <= 450);
            self.last_click = Some((now_ms, row));
            self.list.selected = Some(row);
            self.apply_enabled();
            if double {
                return self.entries.get(row).map(|e| vec![VaultEvent::Open(e.name.clone())]).unwrap_or_default();
            }
            return Vec::new();
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<VaultEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![VaultEvent::Close],
            Some(TitleHit::Minimize) => return vec![VaultEvent::Minimize],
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

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<VaultEvent> {
        match key {
            Key::Escape => return vec![VaultEvent::Close],
            Key::Enter => return self.selected().map(|e| vec![VaultEvent::Open(e.name.clone())]).unwrap_or_default(),
            Key::Up | Key::Down if !self.entries.is_empty() => {
                let at = self.list.selected.unwrap_or(0);
                let next = if *key == Key::Up { at.saturating_sub(1) } else { (at + 1).min(self.entries.len() - 1) };
                self.list.selected = Some(next);
                self.list.ensure_visible(next);
                self.apply_enabled();
                return Vec::new();
            }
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

crate::form_screen_basics!(VaultScreen);
