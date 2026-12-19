//! La ventana de Resource packs, Shaders y Datapacks de una instancia: buscar en Modrinth o CurseForge, instalar, ver lo instalado
//! y quitarlo. Igual que la de Mods; en los datapacks se elige además el mundo. No toca el disco ni internet: avisa con `ContentEvent`s.

use crate::screen::TOP;
use velin_core::models::content::{ContentProject, ContentSource, ContentType};
use velin_core::services::language::Localization;
use velin_core::services::mod_browser::{self, SearchPage, SearchRequest};
use velin_ui::{
    Button, ButtonStyle, Canvas, Control, Dropdown, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const CONTENT_SIZE: (f32, f32) = (800.0, 486.0 + TOP);

const ID_TYPE: &str = "type";
const ID_NAME: &str = "name";
const ID_SOURCE: &str = "source";
const ID_QUERY: &str = "query";
const ID_SEARCH: &str = "search";
const ID_FSORT: &str = "fsort";
const ID_FCAT: &str = "fcat";
const ID_FVER: &str = "fver";
const ID_PREV: &str = "prev";
const ID_NEXT: &str = "next";
const ID_INSTALL: &str = "install";
const ID_DETAILS: &str = "details";
const ID_VERSION: &str = "version";
const ID_WORLD: &str = "world";
const ID_REMOVE: &str = "remove";
const ID_FOLDER: &str = "folder";

#[derive(Clone, Debug, PartialEq)]
pub enum ContentEvent {
    DragWindow,
    Minimize,
    Close,
    Search(SearchRequest),
    LoadCategories(ContentSource),
    /// `name` es el nombre de la instancia nueva (solo modpacks).
    Install { source: ContentSource, project_id: String, title: String, name: String },
    Details(ContentProject),
    Remove(String),
    OpenFolder,
    /// Se eligió otro tipo de contenido en el desplegable (posición en `KINDS`).
    SwitchKind(usize),
    /// Elegir una versión concreta del modpack.
    PickVersion(ContentProject),
    /// Se eligió otro mundo (solo datapacks).
    WorldChanged(String),
}

pub struct ContentScreen {
    form: Form,
    results: ListView,
    installed: ListView,
    title: TitleBar,
    hits: Vec<ContentProject>,
    names: Vec<String>,
    page: usize,
    total_pages: usize,
    category_ids: Vec<String>,
    all_categories: String,
    any_version: String,
    mc_versions: Vec<String>,
    pager_template: String,
    message: String,
    remove_label: String,
    worlds: Vec<String>,
    confirming: bool,
    busy: bool,
    pub kind: ContentType,
    pack_note: String,
    pack_name_label: String,
    /// El nombre de la instancia.
    pub instance: String,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, CONTENT_SIZE.0, CONTENT_SIZE.1)
}

fn message_area() -> Rect {
    r(12.0, 452.0, 766.0, 20.0)
}

/// Los tipos de contenido, en el orden del desplegable de la ventana.
pub const KINDS: [ContentType; 5] = [ContentType::Mod, ContentType::ResourcePack, ContentType::Shader, ContentType::DataPack, ContentType::ModPack];

/// Los textos del desplegable de tipos.
pub fn kind_labels(loc: &Localization) -> Vec<String> {
    ["ic_mods", "ic_resourcepacks", "ic_shaders", "ic_datapacks", "ic_modpacks"].iter().map(|k| loc.t(k)).collect()
}

/// El nombre del tipo, en el idioma elegido.
pub fn kind_name(loc: &Localization, kind: ContentType) -> String {
    loc.t(match kind {
        ContentType::Shader => "kind_shader",
        ContentType::DataPack => "kind_datapack",
        ContentType::ModPack => "ic_modpacks",
        ContentType::Mod => "ic_mods",
        ContentType::ResourcePack => "kind_resourcepack",
    })
}

impl ContentScreen {
    pub fn new(theme: UiTheme, loc: &Localization, instance: &str, mc_version: &str, kind: ContentType, worlds: Vec<String>, initial_world: Option<&str>) -> ContentScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        let is_data = kind == ContentType::DataPack;
        let is_pack_kind = kind == ContentType::ModPack;
        let sources = if is_data { vec!["Modrinth".to_string()] } else { vec!["Modrinth".to_string(), "CurseForge".to_string()] };
        form.add(ID_SOURCE, Control::Drop(Dropdown::new(r(12.0, 12.0, 130.0, 26.0), sources, 0)));
        form.add(ID_QUERY, Control::Text(TextBox::new(r(148.0, 12.0, 180.0, 26.0), "")));
        form.add(ID_SEARCH, button(r(334.0, 10.0, 88.0, 30.0), &loc.t("btn_search")));
        let sorts: Vec<String> = ["filter_sort_relevance", "filter_sort_downloads", "filter_sort_newest", "filter_sort_updated"].iter().map(|k| loc.t(k)).collect();
        form.add(ID_FSORT, Control::Drop(Dropdown::new(r(12.0, 46.0, 110.0, 24.0), sorts, 1)));
        form.add(ID_FCAT, Control::Drop(Dropdown::new(r(126.0, 46.0, 170.0, 24.0), vec![loc.t("filter_all_categories")], 0)));
        form.add(ID_FVER, Control::Drop(Dropdown::new(r(300.0, 46.0, 122.0, 24.0), if mc_version.is_empty() { vec![loc.t("filter_any_version")] } else { vec![loc.t("filter_any_version"), mc_version.to_string()] }, usize::from(!mc_version.is_empty()))));
        form.add(ID_PREV, button(r(12.0, 378.0, 40.0, 24.0), "<"));
        form.add(ID_NEXT, button(r(382.0, 378.0, 40.0, 24.0), ">"));
        if kind == ContentType::ModPack {
            form.add(ID_INSTALL, button(r(12.0, 408.0, 190.0, 32.0), &loc.t("mp_install")));
            form.add(ID_VERSION, button(r(206.0, 408.0, 120.0, 32.0), &loc.t("btn_pick_version")));
            form.add(ID_DETAILS, button(r(330.0, 408.0, 92.0, 32.0), &loc.t("btn_details")));
        } else {
            form.add(ID_INSTALL, button(r(12.0, 408.0, 200.0, 32.0), &loc.t("btn_install_arrow")));
            form.add(ID_DETAILS, button(r(218.0, 408.0, 204.0, 32.0), &loc.t("btn_details")));
        }
        let remove_label = loc.t("btn_remove_arrow");
        let is_pack = kind == ContentType::ModPack;
        form.add(ID_TYPE, Control::Drop(Dropdown::new(r(438.0, 12.0, 340.0, 26.0), kind_labels(loc), KINDS.iter().position(|k| *k == kind).unwrap_or(0))));
        if is_pack {
            // Los modpacks no tienen "instalados": a la derecha se ve el elegido y el nombre de la instancia que se va a crear.
            form.add(ID_NAME, Control::Text(TextBox::new(r(438.0, 70.0, 340.0, 26.0), "")));
        } else {
            form.add(ID_REMOVE, button(r(438.0, 408.0, 110.0, 32.0), &remove_label));
            form.add(ID_FOLDER, button(r(556.0, 408.0, 222.0, 32.0), &loc.t("cb_open_folder")));
        }
        let start = initial_world.and_then(|w| worlds.iter().position(|x| x == w)).unwrap_or(0);
        if is_data {
            form.add(ID_WORLD, Control::Drop(Dropdown::new(r(438.0, 44.0, 340.0, 26.0), worlds.clone(), start)));
        }
        let title = if is_pack_kind { loc.t("mp_title") } else { loc.t("cb_title").replace("{0}", &kind_name(loc, kind)).replace("{1}", instance).replace("{2}", mc_version) };
        let mut screen = ContentScreen {
            form,
            results: ListView::new(r(12.0, 76.0, 410.0, 298.0), Vec::new()),
            installed: ListView::new(if is_data { r(438.0, 76.0, 340.0, 324.0) } else { r(438.0, 44.0, 340.0, 356.0) }, Vec::new()),
            title: TitleBar::new(&title, CONTENT_SIZE.0, Some(RgbaImage::velin_icon())),
            hits: Vec::new(),
            names: Vec::new(),
            page: 0,
            total_pages: 1,
            category_ids: vec![String::new()],
            all_categories: loc.t("filter_all_categories"),
            any_version: loc.t("filter_any_version"),
            mc_versions: if mc_version.is_empty() { Vec::new() } else { vec![mc_version.to_string()] },
            pager_template: loc.t("pager_label"),
            message: String::new(),
            remove_label,
            worlds,
            confirming: false,
            busy: false,
            kind,
            pack_note: loc.t("mp_note"),
            pack_name_label: loc.t("lbl_name"),
            instance: instance.to_string(),
        };
        screen.set_installed(Vec::new());
        screen.rebuild_labels();
        screen
    }

    fn source(&self) -> ContentSource {
        if self.form.selected(ID_SOURCE) == Some(1) { ContentSource::CurseForge } else { ContentSource::Modrinth }
    }

    fn query(&self) -> String {
        self.form.text_of(ID_QUERY).unwrap_or_default().trim().to_string()
    }

    fn selected_mc_version(&self) -> String {
        match self.form.selected(ID_FVER) {
            Some(i) if i > 0 => self.mc_versions.get(i - 1).cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// El nombre escrito para la instancia nueva (solo modpacks).
    pub fn pack_name(&self) -> String {
        self.form.text_of(ID_NAME).unwrap_or_default().trim().to_string()
    }

    /// Vuelve el desplegable de tipos al de esta ventana (cuando no se puede cambiar).
    pub fn reset_kind_dropdown(&mut self) {
        let index = KINDS.iter().position(|k| *k == self.kind).unwrap_or(0);
        if let Some(d) = self.form.dropdown_mut(ID_TYPE) {
            d.selected = index;
        }
        self.form.mark(window_rect());
    }

    /// El mundo elegido (solo datapacks).
    pub fn world(&self) -> Option<String> {
        self.form.selected(ID_WORLD).and_then(|i| self.worlds.get(i)).cloned()
    }

    pub fn request(&self, page: usize) -> SearchRequest {
        let category = self.form.selected(ID_FCAT).and_then(|i| self.category_ids.get(i)).cloned().unwrap_or_default();
        SearchRequest {
            source: self.source(),
            kind: self.kind,
            query: self.query(),
            sort: self.form.selected(ID_FSORT).unwrap_or(1),
            category,
            mc_version: self.selected_mc_version(),
            loader: 0,
            page,
        }
    }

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

    /// Lo instalado en la carpeta (nombres de archivos y carpetas).
    pub fn set_installed(&mut self, names: Vec<String>) {
        let mut list = ListView::new(self.installed.rect, names.clone());
        list.row_height = 34.0;
        list.panel_style = true;
        self.installed = list;
        self.names = names;
        self.apply_enabled();
    }

    fn hit(&self) -> Option<&ContentProject> {
        self.results.selected.and_then(|i| self.hits.get(i))
    }

    fn apply_enabled(&mut self) {
        let (busy, has_hit, has_row) = (self.busy, self.results.selected.is_some(), self.installed.selected.is_some());
        let (page, pages) = (self.page, self.total_pages);
        let can_install = self.kind != ContentType::DataPack || !self.worlds.is_empty();
        self.confirming = false;
        let label = self.remove_label.clone();
        for (id, on) in [(ID_SEARCH, !busy), (ID_INSTALL, !busy && has_hit && can_install), (ID_DETAILS, has_hit), (ID_VERSION, !busy && has_hit), (ID_PREV, !busy && page > 0), (ID_NEXT, !busy && page + 1 < pages), (ID_REMOVE, has_row)] {
            if let Some(b) = self.form.button_mut(id) {
                b.enabled = on;
                if id == ID_REMOVE {
                    b.label = label.clone();
                }
            }
        }
        self.form.mark(window_rect());
    }

    pub fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        self.apply_enabled();
    }

    pub fn set_message(&mut self, text: &str) {
        self.message = text.to_string();
        self.rebuild_labels();
    }

    fn rebuild_labels(&mut self) {
        self.form.labels_clear();
        if self.kind == ContentType::ModPack {
            let name_label = self.pack_name_label.clone();
            self.form.add_text(r(438.0, 48.0, 340.0, 20.0), &name_label, 12.0, true, false, false);
            let about = match self.hit() {
                Some(h) => format!("{}\n{}\n\n{}", h.title, h.author, h.description),
                None => self.pack_note.clone(),
            };
            self.form.add_text(r(438.0, 106.0, 340.0, 290.0), &about, 12.0, false, false, true);
        }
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

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<ContentEvent> {
        let mut out = Vec::new();
        for event in events {
            match event {
                FormEvent::Changed(id) if id == ID_SOURCE => {
                    if !self.busy {
                        self.set_categories(Vec::new());
                        out.push(ContentEvent::LoadCategories(self.source()));
                        out.push(ContentEvent::Search(self.request(0)));
                    }
                }
                FormEvent::Changed(id) if [ID_FSORT, ID_FCAT, ID_FVER].contains(&id.as_str()) => {
                    if !self.busy {
                        out.push(ContentEvent::Search(self.request(0)));
                    }
                }
                FormEvent::Changed(id) if id == ID_TYPE => {
                    let index = self.form.selected(ID_TYPE).unwrap_or(0).min(KINDS.len() - 1);
                    if KINDS[index] != self.kind {
                        out.push(ContentEvent::SwitchKind(index));
                    }
                }
                FormEvent::Changed(id) if id == ID_WORLD => out.extend(self.world().map(ContentEvent::WorldChanged)),
                FormEvent::Activated(id) => match id.as_str() {
                    ID_SEARCH => out.push(ContentEvent::Search(self.request(0))),
                    ID_PREV => out.push(ContentEvent::Search(self.request(self.page.saturating_sub(1)))),
                    ID_NEXT => out.push(ContentEvent::Search(self.request(self.page + 1))),
                    ID_INSTALL => {
                        if let Some(h) = self.hit() {
                            let name = self.form.text_of(ID_NAME).unwrap_or_default().trim().to_string();
                            out.push(ContentEvent::Install { source: h.source, project_id: h.id.clone(), title: h.title.clone(), name });
                        }
                    }
                    ID_DETAILS => out.extend(self.hit().cloned().map(ContentEvent::Details)),
                    ID_VERSION => out.extend(self.hit().cloned().map(ContentEvent::PickVersion)),
                    ID_FOLDER => out.push(ContentEvent::OpenFolder),
                    ID_REMOVE => {
                        if let Some(name) = self.installed.selected.and_then(|i| self.names.get(i)).cloned() {
                            if self.confirming {
                                out.push(ContentEvent::Remove(name));
                            } else {
                                self.confirming = true;
                                let label = format!("{}?", self.remove_label.trim_end_matches('?'));
                                if let Some(b) = self.form.button_mut(ID_REMOVE) {
                                    b.label = label;
                                }
                                self.form.mark(window_rect());
                            }
                        }
                    }
                    _ => {}
                },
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<ContentEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![ContentEvent::DragWindow],
            _ => return Vec::new(),
        }
        if !self.form.has_open_list() {
            if let Some(row) = self.results.row_at(x, y) {
                self.results.selected = Some(row);
                self.apply_enabled();
                if self.kind == ContentType::ModPack {
                    if let Some(title) = self.hit().map(|h| h.title.clone()) {
                        self.form.set_text(ID_NAME, &title);
                    }
                    self.rebuild_labels();
                }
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

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<ContentEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![ContentEvent::Close],
            Some(TitleHit::Minimize) => return vec![ContentEvent::Minimize],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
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

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<ContentEvent> {
        match key {
            Key::Escape if !self.form.has_open_list() => return vec![ContentEvent::Close],
            Key::Enter if !self.busy && self.form.focus_id() == Some(ID_QUERY) => return vec![ContentEvent::Search(self.request(0))],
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
