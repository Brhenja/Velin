use super::instance::ModLoader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentSource {
    Modrinth,
    CurseForge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentType {
    Mod,
    ModPack,
    ResourcePack,
    Shader,
    DataPack,
}

/// Un proyecto (mod, modpack, pack...) de Modrinth o CurseForge, con el mismo formato para las dos fuentes.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentProject {
    pub source: ContentSource,
    pub id: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub downloads: i64,
    /// La página del proyecto en la web.
    pub url: String,
}

impl ContentProject {
    /// "Título\nAutor · 1.234.567" (con el separador de miles que se pase: "." en español, "," en inglés).
    pub fn list_card(&self, thousands_sep: char) -> String {
        format!("{}\n{} · {}", self.title, self.author, format_thousands(self.downloads, thousands_sep))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContentDependency {
    pub project_id: String,
    pub version_id: Option<String>,
}

/// Una versión descargable de un proyecto (un archivo), también igual para las dos fuentes.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentVersion {
    pub source: ContentSource,
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub file_name: String,
    /// En CurseForge puede venir vacío (se pide aparte).
    pub url: Option<String>,
    pub sha1: Option<String>,
    pub size: i64,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    /// Fecha ISO como texto.
    pub date: String,
    /// 1 release, 2 beta, 3 alpha.
    pub release_type: i32,
    /// Solo las OBLIGATORIAS.
    pub dependencies: Vec<ContentDependency>,
}

impl ContentVersion {
    pub fn new(source: ContentSource) -> ContentVersion {
        ContentVersion {
            source,
            id: String::new(),
            project_id: String::new(),
            name: String::new(),
            file_name: String::new(),
            url: None,
            sha1: None,
            size: 0,
            game_versions: Vec::new(),
            loaders: Vec::new(),
            date: String::new(),
            release_type: 1,
            dependencies: Vec::new(),
        }
    }

    /// "Nombre · MC 1.21/1.21.1 · fabric/quilt".
    pub fn display(&self) -> String {
        let mc: Vec<&str> = self
            .game_versions
            .iter()
            .filter(|g| g.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
            .take(2)
            .map(|g| g.as_str())
            .collect();
        let mut text = self.name.clone();
        if !mc.is_empty() {
            text.push_str(" · MC ");
            text.push_str(&mc.join("/"));
        }
        if !self.loaders.is_empty() {
            let loaders: Vec<&str> = self.loaders.iter().take(2).map(|l| l.as_str()).collect();
            text.push_str(" · ");
            text.push_str(&loaders.join("/"));
        }
        text
    }
}

/// Una página de resultados de búsqueda (las dos fuentes se recorren por páginas).
#[derive(Debug, Clone, PartialEq)]
pub struct ContentPage {
    pub items: Vec<ContentProject>,
    /// Desde 0.
    pub page: i32,
    pub page_size: i32,
    /// Total de resultados que informa la fuente.
    pub total: i32,
}

impl ContentPage {
    /// CurseForge no deja pasar de los primeros 10.000 resultados (index + pageSize <= 10000).
    pub const MAX_REACHABLE: i32 = 10000;

    pub fn new() -> ContentPage {
        ContentPage { items: Vec::new(), page: 0, page_size: 30, total: 0 }
    }

    pub fn total_pages(&self) -> i32 {
        if self.page_size <= 0 {
            return 1;
        }
        let reachable = self.total.min(Self::MAX_REACHABLE);
        ((reachable + self.page_size - 1) / self.page_size).max(1)
    }

    pub fn has_previous(&self) -> bool {
        self.page > 0
    }

    pub fn has_next(&self) -> bool {
        self.page + 1 < self.total_pages()
    }
}

impl Default for ContentPage {
    fn default() -> Self {
        ContentPage::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContentSort {
    #[default]
    Relevance,
    Downloads,
    Newest,
    Updated,
}

/// Filtros del buscador. None = "cualquiera".
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ContentFilter {
    pub sort: ContentSort,
    /// Modrinth: nombre de la categoría; CurseForge: id numérico.
    pub category_id: Option<String>,
    pub mc_version: Option<String>,
    pub loader: Option<ModLoader>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContentCategory {
    pub id: String,
    pub name: String,
}

/// 1234567 -> "1.234.567" (o con la coma, según el idioma). Los negativos conservan el signo.
pub fn format_thousands(value: i64, sep: char) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(ch);
    }
    if value < 0 {
        out.insert(0, '-');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separador_de_miles() {
        assert_eq!(format_thousands(0, '.'), "0");
        assert_eq!(format_thousands(999, '.'), "999");
        assert_eq!(format_thousands(1000, '.'), "1.000");
        assert_eq!(format_thousands(1234567, ','), "1,234,567");
        assert_eq!(format_thousands(-1234567, '.'), "-1.234.567");
    }

    #[test]
    fn paginas_de_resultados() {
        let mut p = ContentPage::new();
        p.total = 95;
        assert_eq!(p.total_pages(), 4);
        assert!(!p.has_previous() && p.has_next());
        p.page = 3;
        assert!(p.has_previous() && !p.has_next());

        p.total = 0;
        assert_eq!(p.total_pages(), 1);
        p.total = 50_000; // CurseForge no deja pasar de 10.000
        assert_eq!(p.total_pages(), 334);
        p.page_size = 0;
        assert_eq!(p.total_pages(), 1);
    }

    #[test]
    fn texto_de_una_version_y_de_un_proyecto() {
        let mut v = ContentVersion::new(ContentSource::Modrinth);
        v.name = "Sodium 0.6".into();
        v.game_versions = vec!["1.21".into(), "1.21.1".into(), "1.21.2".into(), "snapshot".into()];
        v.loaders = vec!["fabric".into(), "quilt".into(), "forge".into()];
        assert_eq!(v.display(), "Sodium 0.6 · MC 1.21/1.21.1 · fabric/quilt");
        let mut solo = ContentVersion::new(ContentSource::CurseForge);
        solo.name = "Jade".into();
        solo.game_versions = vec!["Fabric".into()]; // no empieza con número: no se muestra
        assert_eq!(solo.display(), "Jade");

        let p = ContentProject { source: ContentSource::Modrinth, id: "a".into(), title: "Sodium".into(), author: "jelly".into(), description: String::new(), downloads: 1234567, url: String::new() };
        assert_eq!(p.list_card('.'), "Sodium\njelly · 1.234.567");
    }
}
