//! La ventana de Mods: los instalados en la instancia, para activarlos, desactivarlos, borrarlos o agregar un `.jar`. No toca el
//! disco: avisa con `ModsEvent`s y quien la maneja le devuelve la lista con `set_mods`.

use crate::screen::TOP;
use velin_core::services::language::Localization;
use velin_core::services::mods::ModFile;
use velin_ui::{
    Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const MODS_SIZE: (f32, f32) = (480.0, 470.0 + TOP);

const ID_TOGGLE: &str = "toggle";
const ID_DELETE: &str = "delete";
const ID_ADD: &str = "add";
const ID_FOLDER: &str = "folder";
const ID_CLOSE: &str = "close";
const ID_BROWSE: &str = "browse";
const ID_UPDATES: &str = "updates";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModsEvent {
    DragWindow,
    Minimize,
    Close,
    Toggle(String),
    Delete(String),
    Add,
    OpenFolder,
    /// Abrir la búsqueda en Modrinth.
    Browse,
    /// Mirar si hay versiones nuevas de los mods.
    CheckUpdates,
    /// Instalar las versiones nuevas que se encontraron.
    ApplyUpdates,
}

pub struct ModsScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
    mods: Vec<ModFile>,
    /// El nombre de la instancia cuyos mods se están viendo.
    pub instance: String,
    off_mark: String,
    delete_label: String,
    /// El primer clic en Eliminar pregunta; el segundo borra.
    confirming: bool,
    /// Cuántas actualizaciones se encontraron (0 = todavía no se buscó o no hay).
    updates: usize,
    check_label: String,
    apply_label: String,
    busy: bool,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, MODS_SIZE.0, MODS_SIZE.1)
}

fn message_area() -> Rect {
    r(12.0, 430.0, 336.0, 34.0)
}

impl ModsScreen {
    pub fn new(theme: UiTheme, loc: &Localization, instance: &str, mods: Vec<ModFile>) -> ModsScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        let delete_label = loc.t("btn_remove_java");
        form.add(ID_TOGGLE, button(r(12.0, 316.0, 150.0, 32.0), &loc.t("btn_toggle_mod")));
        form.add(ID_DELETE, button(r(168.0, 316.0, 120.0, 32.0), &delete_label));
        form.add(ID_ADD, button(r(294.0, 316.0, 174.0, 32.0), &loc.t("btn_add_file")));
        form.add(ID_FOLDER, button(r(12.0, 354.0, 222.0, 32.0), &loc.t("btn_open_folder")));
        form.add(ID_BROWSE, button(r(240.0, 354.0, 228.0, 32.0), "Modrinth..."));
        form.add(ID_UPDATES, button(r(12.0, 392.0, 300.0, 32.0), &loc.t("btn_check_updates")));
        form.add(ID_CLOSE, button(r(358.0, 432.0, 110.0, 30.0), &loc.t("btn_close")));
        let title = format!("Mods · {instance}");
        let mut screen = ModsScreen {
            form,
            list: ListView::new(r(12.0, 12.0, 456.0, 294.0), Vec::new()),
            title: TitleBar::new(&title, MODS_SIZE.0, Some(RgbaImage::velin_icon())),
            mods: Vec::new(),
            instance: instance.to_string(),
            off_mark: loc.t("mod_off"),
            delete_label,
            confirming: false,
            updates: 0,
            check_label: loc.t("btn_check_updates"),
            apply_label: loc.t("update_now_q"),
            busy: false,
        };
        screen.set_mods(mods, None);
        screen
    }

    fn selected(&self) -> Option<&ModFile> {
        self.list.selected.and_then(|i| self.mods.get(i))
    }

    /// Cambia la lista. `keep` es el archivo que tiene que quedar elegido.
    pub fn set_mods(&mut self, mods: Vec<ModFile>, keep: Option<&str>) {
        let scroll = self.list.scroll;
        let items = mods.iter().map(|m| if m.enabled { m.name().to_string() } else { format!("{} {}", self.off_mark, m.name()) }).collect();
        let mut list = ListView::new(self.list.rect, items);
        list.row_height = 28.0;
        list.panel_style = true;
        list.selected = keep.and_then(|k| mods.iter().position(|m| m.file_name == k));
        list.scroll = scroll.min((mods.len() as f32 * 28.0 - list.rect.h).max(0.0));
        self.list = list;
        self.mods = mods;
        self.apply_enabled();
    }

    fn apply_enabled(&mut self) {
        let has = self.list.selected.is_some();
        self.confirming = false;
        for id in [ID_TOGGLE, ID_DELETE] {
            if let Some(b) = self.form.button_mut(id) {
                b.enabled = has;
            }
        }
        let label = self.delete_label.clone();
        if let Some(b) = self.form.button_mut(ID_DELETE) {
            b.label = label;
        }
        self.form.mark(window_rect());
    }

    /// Después de buscar: con novedades el botón pasa a instalarlas.
    pub fn set_updates(&mut self, count: usize) {
        self.updates = count;
        let label = if count > 0 { self.apply_label.clone() } else { self.check_label.clone() };
        if let Some(b) = self.form.button_mut(ID_UPDATES) {
            b.label = label;
        }
        self.form.mark(window_rect());
    }

    /// Mientras busca o instala, el botón de actualizaciones queda apagado.
    pub fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        if let Some(b) = self.form.button_mut(ID_UPDATES) {
            b.enabled = !busy;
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

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<ModsEvent> {
        let mut out = Vec::new();
        for event in events {
            let FormEvent::Activated(id) = event else { continue };
            let file = self.selected().map(|m| m.file_name.clone());
            match (id.as_str(), file) {
                (ID_TOGGLE, Some(file)) => out.push(ModsEvent::Toggle(file)),
                (ID_DELETE, Some(file)) => {
                    if self.confirming {
                        out.push(ModsEvent::Delete(file));
                    } else {
                        self.confirming = true;
                        let label = format!("{}?", self.delete_label);
                        if let Some(b) = self.form.button_mut(ID_DELETE) {
                            b.label = label;
                        }
                        self.form.mark(window_rect());
                    }
                }
                (ID_ADD, _) => out.push(ModsEvent::Add),
                (ID_FOLDER, _) => out.push(ModsEvent::OpenFolder),
                (ID_BROWSE, _) => out.push(ModsEvent::Browse),
                (ID_UPDATES, _) => out.push(if self.updates > 0 { ModsEvent::ApplyUpdates } else { ModsEvent::CheckUpdates }),
                (ID_CLOSE, _) => out.push(ModsEvent::Close),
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<ModsEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![ModsEvent::DragWindow],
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

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<ModsEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![ModsEvent::Close],
            Some(TitleHit::Minimize) => return vec![ModsEvent::Minimize],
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

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<ModsEvent> {
        if *key == Key::Escape {
            return vec![ModsEvent::Close];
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
