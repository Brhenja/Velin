//! La ventana de Mods, como la del Velin en C#: a la izquierda se buscan e instalan mods (Modrinth o CurseForge) y a la derecha
//! están los instalados de la instancia, para activarlos, desactivarlos, quitarlos o actualizarlos. No toca el disco ni internet:
//! avisa con `ModsEvent`s y quien la maneja le devuelve datos con `set_rows`, `set_results` y `set_message`.

use crate::screen::TOP;
use velin_core::models::content::ContentProject;
use velin_core::services::language::Localization;
use velin_core::services::mod_list_view as view;
use velin_core::services::mods::InstalledRow;
use velin_ui::{
    Button, ButtonStyle, Canvas, Control, Dropdown, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const MODS_SIZE: (f32, f32) = (800.0, 512.0 + TOP);

const ID_SOURCE: &str = "source";
const ID_QUERY: &str = "query";
const ID_SEARCH: &str = "search";
const ID_INSTALL: &str = "install";
const ID_FOLDER: &str = "folder";
const ID_FILTER: &str = "filter";
const ID_SORT: &str = "sort";
const ID_DELETE: &str = "delete";
const ID_TOGGLE: &str = "toggle";
const ID_ADD: &str = "add";
const ID_UPDATES: &str = "updates";

/// De dónde se buscan los mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Modrinth,
    CurseForge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModsEvent {
    DragWindow,
    Minimize,
    Close,
    Toggle(String),
    Delete(String),
    Add,
    OpenFolder,
    CheckUpdates,
    ApplyUpdates,
    Search { source: Source, query: String },
    Install { source: Source, project_id: String, title: String },
    /// Se eligió otro orden para los instalados (el modo de `mod_list_view`).
    SortChanged(String),
}

pub struct ModsScreen {
    form: Form,
    results: ListView,
    installed: ListView,
    title: TitleBar,
    rows: Vec<InstalledRow>,
    /// Qué fila de `rows` muestra cada renglón de la lista (ya filtradas y ordenadas).
    shown: Vec<usize>,
    hits: Vec<ContentProject>,
    sort_mode: String,
    /// El nombre de la instancia cuyos mods se están viendo.
    pub instance: String,
    off_mark: String,
    installed_label: String,
    local_label: String,
    pinned_label: String,
    delete_label: String,
    check_label: String,
    apply_label: String,
    /// El primer clic en Quitar pregunta; el segundo borra.
    confirming: bool,
    updates: usize,
    busy: bool,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, MODS_SIZE.0, MODS_SIZE.1)
}

fn message_area() -> Rect {
    r(12.0, 490.0, 766.0, 20.0)
}

fn source_name(source: &str) -> &'static str {
    if source.eq_ignore_ascii_case("curseforge") { "CurseForge" } else { "Modrinth" }
}

impl ModsScreen {
    pub fn new(theme: UiTheme, loc: &Localization, instance: &str, rows: Vec<InstalledRow>, sort_mode: &str) -> ModsScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        let sort_mode = view::normalize(Some(sort_mode));

        // Izquierda: buscar e instalar.
        form.add(ID_SOURCE, Control::Drop(Dropdown::new(r(12.0, 12.0, 130.0, 26.0), vec!["Modrinth".into(), "CurseForge".into()], 0)));
        form.add(ID_QUERY, Control::Text(TextBox::new(r(148.0, 12.0, 180.0, 26.0), "")));
        form.add(ID_SEARCH, button(r(334.0, 10.0, 88.0, 30.0), &loc.t("btn_search")));
        form.add(ID_INSTALL, button(r(12.0, 408.0, 410.0, 32.0), &loc.t("btn_install_arrow")));
        form.add(ID_FOLDER, button(r(12.0, 446.0, 410.0, 32.0), &loc.t("btn_open_folder")));

        // Derecha: los instalados.
        form.add_text(r(438.0, 14.0, 340.0, 20.0), &loc.t("lbl_installed_mods"), 13.0, false, false, false);
        let mut filter = TextBox::new(r(438.0, 40.0, 176.0, 24.0), "");
        filter.placeholder = loc.t("installed_filter_hint");
        form.add(ID_FILTER, Control::Text(filter));
        let sorts: Vec<String> = ["sort_mods_az", "sort_mods_recent", "sort_mods_oldest", "sort_mods_enabled", "sort_mods_disabled"].iter().map(|k| loc.t(k)).collect();
        let selected = view::MODES.iter().position(|m| *m == sort_mode).unwrap_or(0);
        form.add(ID_SORT, Control::Drop(Dropdown::new(r(620.0, 40.0, 158.0, 24.0), sorts, selected)));
        let delete_label = loc.t("btn_remove_arrow");
        form.add(ID_DELETE, button(r(438.0, 408.0, 90.0, 32.0), &delete_label));
        form.add(ID_TOGGLE, button(r(534.0, 408.0, 126.0, 32.0), &loc.t("btn_toggle_mod")));
        form.add(ID_ADD, button(r(666.0, 408.0, 112.0, 32.0), &loc.t("btn_add_file")));
        form.add(ID_UPDATES, button(r(438.0, 446.0, 340.0, 32.0), &loc.t("btn_check_updates")));

        let mut screen = ModsScreen {
            form,
            results: ListView::new(r(12.0, 48.0, 410.0, 352.0), Vec::new()),
            installed: ListView::new(r(438.0, 70.0, 340.0, 330.0), Vec::new()),
            title: TitleBar::new(&format!("Mods · {instance}"), MODS_SIZE.0, Some(RgbaImage::velin_icon())),
            rows: Vec::new(),
            shown: Vec::new(),
            hits: Vec::new(),
            sort_mode: sort_mode.to_string(),
            instance: instance.to_string(),
            off_mark: loc.t("mod_off"),
            installed_label: loc.t("lbl_installed_mods"),
            local_label: loc.t("local_mod"),
            pinned_label: loc.t("mod_pinned"),
            delete_label,
            check_label: loc.t("btn_check_updates"),
            apply_label: loc.t("update_now_q"),
            confirming: false,
            updates: 0,
            busy: false,
        };
        screen.set_rows(rows, None);
        screen.apply_enabled();
        screen
    }

    fn selected_row(&self) -> Option<&InstalledRow> {
        self.installed.selected.and_then(|i| self.shown.get(i)).and_then(|&r| self.rows.get(r))
    }

    fn source(&self) -> Source {
        if self.form.selected(ID_SOURCE) == Some(1) { Source::CurseForge } else { Source::Modrinth }
    }

    fn card(&self, row: &InstalledRow) -> String {
        let name = if row.enabled { row.name.clone() } else { format!("{} {}", self.off_mark, row.name) };
        let origin = if row.source.is_empty() { format!("({})", self.local_label) } else { source_name(&row.source).to_string() };
        let pinned = if row.pinned { format!(" · {}", self.pinned_label) } else { String::new() };
        format!("{name}\n{} · {origin}{pinned}", row.file_name)
    }

    /// Cambia los mods mostrados. `keep` es el archivo que tiene que quedar elegido.
    pub fn set_rows(&mut self, rows: Vec<InstalledRow>, keep: Option<&str>) {
        self.rows = rows;
        self.refresh_installed(keep);
    }

    /// Aplica el buscador y el orden a la lista de instalados.
    fn refresh_installed(&mut self, keep: Option<&str>) {
        let query = self.form.text_of(ID_FILTER).unwrap_or_default();
        let wanted: Vec<usize> = (0..self.rows.len()).filter(|&i| view::matches(Some(&query), &[&self.rows[i].name, &self.rows[i].file_name])).collect();
        let rows = &self.rows;
        let sorted = view::sort(wanted, Some(&self.sort_mode), |&i| rows[i].name.clone(), |&i| rows[i].date, |&i| !rows[i].enabled);
        let keep_file = keep.map(str::to_string).or_else(|| self.selected_row().filter(|_| keep.is_none() && false).map(|r| r.file_name.clone()));
        let scroll = self.installed.scroll;
        let mut list = ListView::new(self.installed.rect, sorted.iter().map(|&i| self.card(&self.rows[i])).collect());
        list.row_height = 34.0;
        list.panel_style = true;
        list.selected = keep_file.and_then(|k| sorted.iter().position(|&i| self.rows[i].file_name == k));
        list.scroll = scroll.min((sorted.len() as f32 * 34.0 - list.rect.h).max(0.0));
        self.installed = list;
        self.shown = sorted;
        self.apply_enabled();
    }

    pub fn set_results(&mut self, hits: Vec<ContentProject>) {
        let mut list = ListView::new(self.results.rect, hits.iter().map(|h| h.list_card('.')).collect());
        list.row_height = 34.0;
        list.panel_style = true;
        self.results = list;
        self.hits = hits;
        self.apply_enabled();
    }

    fn apply_enabled(&mut self) {
        let (busy, has_hit, has_row) = (self.busy, self.results.selected.is_some(), self.installed.selected.is_some());
        self.confirming = false;
        let label = self.delete_label.clone();
        for (id, on) in [(ID_SEARCH, !busy), (ID_INSTALL, !busy && has_hit), (ID_DELETE, has_row), (ID_TOGGLE, has_row), (ID_ADD, !busy), (ID_UPDATES, !busy)] {
            if let Some(b) = self.form.button_mut(id) {
                b.enabled = on;
                if id == ID_DELETE {
                    b.label = label.clone();
                }
            }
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

    /// Mientras busca o instala no se puede pedir otra cosa.
    pub fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        self.apply_enabled();
    }

    pub fn set_message(&mut self, text: &str) {
        self.form.labels_clear();
        let title = self.installed_label.clone();
        self.form.add_text(r(438.0, 14.0, 340.0, 20.0), &title, 13.0, false, false, false);
        if !text.is_empty() {
            self.form.add_text(message_area(), text, 11.0, false, false, false);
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

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<ModsEvent> {
        let mut out = Vec::new();
        for event in events {
            match event {
                FormEvent::Changed(id) if id == ID_FILTER => self.refresh_installed(None),
                FormEvent::Changed(id) if id == ID_SORT => {
                    let mode = view::MODES[self.form.selected(ID_SORT).unwrap_or(0).min(view::MODES.len() - 1)];
                    self.sort_mode = mode.to_string();
                    self.refresh_installed(None);
                    out.push(ModsEvent::SortChanged(mode.to_string()));
                }
                // Al cambiar la fuente se vuelve a buscar, como en el C#.
                FormEvent::Changed(id) if id == ID_SOURCE => {
                    if !self.busy {
                        out.push(ModsEvent::Search { source: self.source(), query: self.query() });
                    }
                }
                FormEvent::Activated(id) => {
                    let file = self.selected_row().map(|r| r.file_name.clone());
                    match (id.as_str(), file) {
                        (ID_SEARCH, _) => out.push(ModsEvent::Search { source: self.source(), query: self.query() }),
                        (ID_INSTALL, _) => {
                            if let Some(h) = self.results.selected.and_then(|i| self.hits.get(i)) {
                                out.push(ModsEvent::Install { source: self.source(), project_id: h.id.clone(), title: h.title.clone() });
                            }
                        }
                        (ID_TOGGLE, Some(file)) => out.push(ModsEvent::Toggle(file)),
                        (ID_DELETE, Some(file)) => {
                            if self.confirming {
                                out.push(ModsEvent::Delete(file));
                            } else {
                                self.confirming = true;
                                let label = format!("{}?", self.delete_label.trim_end_matches('?'));
                                if let Some(b) = self.form.button_mut(ID_DELETE) {
                                    b.label = label;
                                }
                                self.form.mark(window_rect());
                            }
                        }
                        (ID_ADD, _) => out.push(ModsEvent::Add),
                        (ID_FOLDER, _) => out.push(ModsEvent::OpenFolder),
                        (ID_UPDATES, _) => out.push(if self.updates > 0 { ModsEvent::ApplyUpdates } else { ModsEvent::CheckUpdates }),
                        _ => {}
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<ModsEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![ModsEvent::DragWindow],
            _ => return Vec::new(),
        }
        // Con una lista desplegada, el clic es para ella.
        if !self.form.has_open_list() {
            if let Some(row) = self.results.row_at(x, y) {
                self.results.selected = Some(row);
                self.apply_enabled();
                return Vec::new();
            }
            if let Some(row) = self.installed.row_at(x, y) {
                self.installed.selected = Some(row);
                self.apply_enabled();
                return Vec::new();
            }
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
        for list in [&mut self.results, &mut self.installed] {
            if list.rect.contains(x, y) && list.wheel(lines) {
                let zone = list.rect.inset(-2.0);
                self.form.mark(zone);
                return true;
            }
        }
        false
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<ModsEvent> {
        match key {
            Key::Escape if !self.form.has_open_list() => return vec![ModsEvent::Close],
            Key::Enter if !self.busy && self.form.focus_id() == Some(ID_QUERY) => return vec![ModsEvent::Search { source: self.source(), query: self.query() }],
            _ => {}
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.results.draw(canvas, text, fonts, &theme);
            self.installed.draw(canvas, text, fonts, &theme);
            self.title.draw(canvas, text, fonts, &theme);
        });
    }
}
