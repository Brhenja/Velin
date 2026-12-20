//! La parte de la izquierda de las ventanas de Mods y de Contenido, que es la misma: resultados de la búsqueda, páginas y los
//! desplegables de categoría y de versión de Minecraft. Los controles viven en el `Form` de cada pantalla; acá está lo que se recuerda.

use velin_core::models::content::ContentProject;
use velin_core::services::language::Localization;
use velin_core::services::mod_browser::{self, SearchPage};
use velin_ui::{Form, ListView, Rect};

pub struct SearchPane {
    pub results: ListView,
    pub hits: Vec<ContentProject>,
    pub page: usize,
    pub total_pages: usize,
    /// Los identificadores de las categorías del desplegable (la primera, vacía, es "todas").
    pub category_ids: Vec<String>,
    all_categories: String,
    any_version: String,
    /// Las versiones de Minecraft del filtro (sin la opción "cualquiera").
    pub mc_versions: Vec<String>,
    pager_template: String,
}

impl SearchPane {
    pub fn new(loc: &Localization, results: Rect, mc_versions: Vec<String>) -> SearchPane {
        SearchPane {
            results: ListView::new(results, Vec::new()),
            hits: Vec::new(),
            page: 0,
            total_pages: 1,
            category_ids: vec![String::new()],
            all_categories: loc.t("filter_all_categories"),
            any_version: loc.t("filter_any_version"),
            mc_versions,
            pager_template: loc.t("pager_label"),
        }
    }

    /// El mod o pack elegido en los resultados.
    pub fn hit(&self) -> Option<&ContentProject> {
        self.results.selected.and_then(|i| self.hits.get(i))
    }

    pub fn set_results(&mut self, request_page: usize, page: SearchPage) {
        let mut list = ListView::new(self.results.rect, page.items.iter().map(|h| h.list_card('.')).collect());
        list.row_height = 34.0;
        list.panel_style = true;
        self.results = list;
        self.hits = page.items;
        self.page = request_page;
        self.total_pages = mod_browser::total_pages(page.total);
    }

    /// "Página 2 de 5" (nada si todavía no hay resultados).
    pub fn pager_label(&self) -> Option<String> {
        (!self.hits.is_empty()).then(|| self.pager_template.replace("{0}", &(self.page + 1).to_string()).replace("{1}", &self.total_pages.to_string()))
    }

    pub fn has_previous(&self) -> bool {
        self.page > 0
    }

    pub fn has_next(&self) -> bool {
        self.page + 1 < self.total_pages
    }

    /// La versión de Minecraft elegida en el filtro ("" = cualquiera).
    pub fn selected_mc_version(&self, form: &Form, id: &str) -> String {
        match form.selected(id) {
            Some(i) if i > 0 => self.mc_versions.get(i - 1).cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Las versiones del desplegable. Si `selected` no está en la lista, se agrega; esa queda elegida.
    pub fn set_mc_versions(&mut self, form: &mut Form, id: &str, versions: Vec<String>, selected: &str, window: Rect) {
        let mut list = versions;
        if !selected.is_empty() && !list.iter().any(|v| v == selected) {
            list.insert(0, selected.to_string());
        }
        let position = list.iter().position(|v| v == selected).map_or(0, |i| i + 1);
        let mut items = vec![self.any_version.clone()];
        items.extend(list.iter().cloned());
        self.mc_versions = list;
        if let Some(d) = form.dropdown_mut(id) {
            d.items = items;
            d.selected = position;
        }
        form.mark(window);
    }

    /// Las categorías de la fuente: (identificador, nombre). Queda elegida "todas".
    pub fn set_categories(&mut self, form: &mut Form, id: &str, list: Vec<(String, String)>, window: Rect) {
        let mut ids = vec![String::new()];
        let mut names = vec![self.all_categories.clone()];
        for (key, name) in list {
            ids.push(key);
            names.push(name);
        }
        self.category_ids = ids;
        if let Some(d) = form.dropdown_mut(id) {
            d.items = names;
            d.selected = 0;
        }
        form.mark(window);
    }

    /// El identificador de la categoría elegida ("" = todas).
    pub fn category(&self, form: &Form, id: &str) -> String {
        form.selected(id).and_then(|i| self.category_ids.get(i)).cloned().unwrap_or_default()
    }
}
