//! La ventana de Mods, como la del Velin en C#: a la izquierda se buscan e instalan mods (Modrinth o CurseForge) y a la derecha
//! están los instalados de la instancia, para activarlos, desactivarlos, quitarlos o actualizarlos. No toca el disco ni internet:
//! avisa con `ModsEvent`s y quien la maneja le devuelve datos con `set_rows`, `set_results` y `set_message`.

use crate::content_screen::{kind_labels, KINDS};
use crate::screen::TOP;
use velin_core::models::content::{ContentProject, ContentSource, ContentType};
use velin_core::services::mod_browser::{self, SearchPage, SearchRequest};
use velin_core::services::language::Localization;
use velin_core::services::mod_list_view as view;
use velin_core::services::mods::InstalledRow;
use velin_ui::{
    Button, ButtonStyle, Canvas, Control, Dropdown, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const MODS_SIZE: (f32, f32) = (800.0, 512.0 + TOP);

const ID_FSORT: &str = "fsort";
const ID_FCAT: &str = "fcat";
const ID_FVER: &str = "fver";
const ID_FLOADER: &str = "floader";
const ID_PREV: &str = "prev";
const ID_NEXT: &str = "next";
const ID_VERSION: &str = "version";
const ID_DETAILS: &str = "details";

const ID_TYPE: &str = "type";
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

#[derive(Clone, Debug, PartialEq)]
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
    Search(SearchRequest),
    /// Instalar el último de los que se encuentran.
    Install { source: ContentSource, project_id: String, title: String },
    /// Mostrar las versiones de un mod para elegir una.
    PickVersion(ContentProject),
    Details(ContentProject),
    /// Hay que traer las categorías de esa fuente.
    LoadCategories(ContentSource),
    /// Se eligió otro orden para los instalados (el modo de `mod_list_view`).
    SortChanged(String),
    /// Se eligió otro tipo de contenido en el desplegable (posición en `KINDS`).
    SwitchKind(usize),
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
    page: usize,
    total_pages: usize,
    /// Los identificadores de las categorías del desplegable (la primera, vacía, es "todas").
    category_ids: Vec<String>,
    all_categories: String,
    any_version: String,
    /// Las versiones de Minecraft del filtro (sin la opción "cualquiera").
    mc_versions: Vec<String>,
    pager_template: String,
    message: String,
    sort_mode: String,
    /// El nombre de la instancia cuyos mods se están viendo.
    pub instance: String,
    off_mark: String,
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
        // Filtros: orden, categoría, versión de Minecraft y loader (los de la instancia, pero se pueden cambiar).
        let relevance: Vec<String> = ["filter_sort_relevance", "filter_sort_downloads", "filter_sort_newest", "filter_sort_updated"].iter().map(|k| loc.t(k)).collect();
        form.add(ID_FSORT, Control::Drop(Dropdown::new(r(12.0, 46.0, 98.0, 24.0), relevance, 1)));
        form.add(ID_FCAT, Control::Drop(Dropdown::new(r(114.0, 46.0, 118.0, 24.0), vec![loc.t("filter_all_categories")], 0)));
        form.add(ID_FVER, Control::Drop(Dropdown::new(r(236.0, 46.0, 66.0, 24.0), vec![loc.t("filter_any_version")], 0)));
        let mut loaders = vec![loc.t("filter_any_loader")];
        loaders.extend(["Fabric", "Forge", "Quilt", "NeoForge"].iter().map(|l| l.to_string()));
        form.add(ID_FLOADER, Control::Drop(Dropdown::new(r(306.0, 46.0, 116.0, 24.0), loaders, 0)));

        // Páginas y acciones sobre el resultado elegido.
        form.add(ID_PREV, button(r(12.0, 378.0, 40.0, 24.0), "<"));
        form.add(ID_NEXT, button(r(382.0, 378.0, 40.0, 24.0), ">"));
        form.add(ID_INSTALL, button(r(12.0, 408.0, 180.0, 32.0), &loc.t("btn_install_arrow")));
        form.add(ID_VERSION, button(r(198.0, 408.0, 132.0, 32.0), &loc.t("btn_pick_version")));
        form.add(ID_DETAILS, button(r(336.0, 408.0, 86.0, 32.0), &loc.t("btn_details")));
        form.add(ID_FOLDER, button(r(12.0, 446.0, 410.0, 32.0), &loc.t("btn_open_folder")));

        // Derecha: los instalados.
        form.add(ID_TYPE, Control::Drop(Dropdown::new(r(438.0, 12.0, 340.0, 26.0), kind_labels(loc), 0)));
        let mut filter = TextBox::new(r(438.0, 44.0, 176.0, 24.0), "");
        filter.placeholder = loc.t("installed_filter_hint");
        form.add(ID_FILTER, Control::Text(filter));
        let sorts: Vec<String> = ["sort_mods_az", "sort_mods_recent", "sort_mods_oldest", "sort_mods_enabled", "sort_mods_disabled"].iter().map(|k| loc.t(k)).collect();
        let selected = view::MODES.iter().position(|m| *m == sort_mode).unwrap_or(0);
        form.add(ID_SORT, Control::Drop(Dropdown::new(r(620.0, 44.0, 158.0, 24.0), sorts, selected)));
        let delete_label = loc.t("btn_remove_arrow");
        form.add(ID_DELETE, button(r(438.0, 408.0, 90.0, 32.0), &delete_label));
        form.add(ID_TOGGLE, button(r(534.0, 408.0, 126.0, 32.0), &loc.t("btn_toggle_mod")));
        form.add(ID_ADD, button(r(666.0, 408.0, 112.0, 32.0), &loc.t("btn_add_file")));
        form.add(ID_UPDATES, button(r(438.0, 446.0, 340.0, 32.0), &loc.t("btn_check_updates")));

        let mut screen = ModsScreen {
            form,
            results: ListView::new(r(12.0, 76.0, 410.0, 298.0), Vec::new()),
            installed: ListView::new(r(438.0, 74.0, 340.0, 326.0), Vec::new()),
            title: TitleBar::new(&format!("Mods · {instance}"), MODS_SIZE.0, Some(RgbaImage::velin_icon())),
            rows: Vec::new(),
            shown: Vec::new(),
            hits: Vec::new(),
            page: 0,
            total_pages: 1,
            category_ids: vec![String::new()],
            all_categories: loc.t("filter_all_categories"),
            any_version: loc.t("filter_any_version"),
            mc_versions: Vec::new(),
            pager_template: loc.t("pager_label"),
            message: String::new(),
            sort_mode: sort_mode.to_string(),
            instance: instance.to_string(),
            off_mark: loc.t("mod_off"),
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

    fn source(&self) -> ContentSource {
        if self.form.selected(ID_SOURCE) == Some(1) { ContentSource::CurseForge } else { ContentSource::Modrinth }
    }

    /// El pedido de búsqueda con lo que dicen los controles.
    fn request(&self, page: usize) -> SearchRequest {
        let category = self.form.selected(ID_FCAT).and_then(|i| self.category_ids.get(i)).cloned().unwrap_or_default();
        SearchRequest {
            source: self.source(),
            kind: ContentType::Mod,
            query: self.query(),
            sort: self.form.selected(ID_FSORT).unwrap_or(0),
            category,
            mc_version: self.selected_mc_version(),
            loader: self.form.selected(ID_FLOADER).unwrap_or(0),
            page,
        }
    }

    /// La versión de Minecraft elegida en el filtro ("" = cualquiera).
    fn selected_mc_version(&self) -> String {
        match self.form.selected(ID_FVER) {
            Some(i) if i > 0 => self.mc_versions.get(i - 1).cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Las versiones de Minecraft del desplegable (las de la instancia, o todas las que llegaron). Se queda la que estaba elegida.
    pub fn set_mc_versions(&mut self, versions: Vec<String>, selected: &str) {
        let mut list = versions;
        if !selected.is_empty() && !list.iter().any(|v| v == selected) {
            list.insert(0, selected.to_string());
        }
        let position = list.iter().position(|v| v == selected).map_or(0, |i| i + 1);
        let mut items = vec![self.any_version.clone()];
        items.extend(list.iter().cloned());
        self.mc_versions = list;
        if let Some(d) = self.form.dropdown_mut(ID_FVER) {
            d.items = items;
            d.selected = position;
        }
        self.form.mark(window_rect());
    }

    /// Cambia el filtro inicial (la versión y el loader de la instancia).
    pub fn set_initial_filters(&mut self, request: &SearchRequest) {
        let current = self.mc_versions.clone();
        self.set_mc_versions(current, &request.mc_version);
        if let Some(d) = self.form.dropdown_mut(ID_FLOADER) {
            d.selected = request.loader.min(d.items.len() - 1);
        }
        if let Some(d) = self.form.dropdown_mut(ID_FSORT) {
            d.selected = request.sort.min(d.items.len() - 1);
        }
        self.form.mark(window_rect());
    }

    /// Las categorías de la fuente: (identificador, nombre).
    pub fn set_categories(&mut self, list: Vec<(String, String)>) {
        let mut ids = vec![String::new()];
        let mut names = vec![self.all_categories.clone()];
        for (id, name) in list {
            ids.push(id);
            names.push(name);
        }
        self.category_ids = ids;
        if let Some(d) = self.form.dropdown_mut(ID_FCAT) {
            d.items = names;
            d.selected = 0;
        }
        self.form.mark(window_rect());
    }

    /// El mod elegido en los resultados.
    fn hit(&self) -> Option<&ContentProject> {
        self.results.selected.and_then(|i| self.hits.get(i))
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

    pub fn set_results(&mut self, request_page: usize, page: SearchPage) {
        let mut list = ListView::new(self.results.rect, page.items.iter().map(|h| h.list_card('.')).collect());
        list.row_height = 34.0;
        list.panel_style = true;
        self.results = list;
        self.hits = page.items;
        self.page = request_page;
        self.total_pages = ((page.total.max(0) as usize + mod_browser::PAGE_SIZE as usize - 1) / mod_browser::PAGE_SIZE as usize).max(1);
        self.apply_enabled();
        self.rebuild_labels();
    }

    fn apply_enabled(&mut self) {
        let (busy, has_hit, has_row) = (self.busy, self.results.selected.is_some(), self.installed.selected.is_some());
        self.confirming = false;
        let label = self.delete_label.clone();
        let (page, pages) = (self.page, self.total_pages);
        for (id, on) in [(ID_SEARCH, !busy), (ID_INSTALL, !busy && has_hit), (ID_VERSION, !busy && has_hit), (ID_DETAILS, has_hit), (ID_PREV, !busy && page > 0), (ID_NEXT, !busy && page + 1 < pages), (ID_DELETE, has_row), (ID_TOGGLE, has_row), (ID_ADD, !busy), (ID_UPDATES, !busy)] {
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
        self.message = text.to_string();
        self.rebuild_labels();
    }

    /// Los textos sueltos de la ventana: el título de los instalados, la página y el aviso de abajo.
    fn rebuild_labels(&mut self) {
        self.form.labels_clear();
        if !self.hits.is_empty() {
            let label = self.pager_template.replace("{0}", &(self.page + 1).to_string()).replace("{1}", &self.total_pages.to_string());
            self.form.add_text(r(58.0, 381.0, 318.0, 20.0), &label, 12.0, true, false, false);
        }
        if !self.message.is_empty() {
            let text = self.message.clone();
            self.form.add_text(message_area(), &text, 11.0, false, false, false);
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
                FormEvent::Changed(id) if id == ID_TYPE => {
                    let index = self.form.selected(ID_TYPE).unwrap_or(0).min(KINDS.len() - 1);
                    if index != 0 {
                        out.push(ModsEvent::SwitchKind(index));
                    }
                }
                FormEvent::Changed(id) if id == ID_FILTER => self.refresh_installed(None),
                FormEvent::Changed(id) if id == ID_SORT => {
                    let mode = view::MODES[self.form.selected(ID_SORT).unwrap_or(0).min(view::MODES.len() - 1)];
                    self.sort_mode = mode.to_string();
                    self.refresh_installed(None);
                    out.push(ModsEvent::SortChanged(mode.to_string()));
                }
                // Al cambiar la fuente se piden sus categorías y se vuelve a buscar, como en el C#.
                FormEvent::Changed(id) if id == ID_SOURCE => {
                    if !self.busy {
                        // Las categorías de la otra fuente no sirven: se vacían hasta que lleguen las nuevas.
                        self.set_categories(Vec::new());
                        out.push(ModsEvent::LoadCategories(self.source()));
                        out.push(ModsEvent::Search(self.request(0)));
                    }
                }
                FormEvent::Changed(id) if [ID_FSORT, ID_FCAT, ID_FVER, ID_FLOADER].contains(&id.as_str()) => {
                    if !self.busy {
                        out.push(ModsEvent::Search(self.request(0)));
                    }
                }
                FormEvent::Activated(id) => {
                    let file = self.selected_row().map(|r| r.file_name.clone());
                    match (id.as_str(), file) {
                        (ID_SEARCH, _) => out.push(ModsEvent::Search(self.request(0))),
                        (ID_PREV, _) => out.push(ModsEvent::Search(self.request(self.page.saturating_sub(1)))),
                        (ID_NEXT, _) => out.push(ModsEvent::Search(self.request(self.page + 1))),
                        (ID_VERSION, _) => {
                            if let Some(h) = self.hit() {
                                out.push(ModsEvent::PickVersion(h.clone()));
                            }
                        }
                        (ID_DETAILS, _) => {
                            if let Some(h) = self.hit() {
                                out.push(ModsEvent::Details(h.clone()));
                            }
                        }
                        (ID_INSTALL, _) => {
                            if let Some(h) = self.hit() {
                                out.push(ModsEvent::Install { source: h.source, project_id: h.id.clone(), title: h.title.clone() });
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
        // Un desplegable abierto se lleva la rueda antes que las listas de atrás.
        if self.form.has_open_list() {
            return self.form.wheel(x, y, lines);
        }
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
            Key::Enter if !self.busy && self.form.focus_id() == Some(ID_QUERY) => return vec![ModsEvent::Search(self.request(0))],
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
