use super::http::{escape_data_string, HttpClient, HttpError};
use crate::models::modrinth::{ModrinthProject, ModrinthSearchResult, ModrinthVersion};

pub const BASE: &str = "https://api.modrinth.com/v2";

/// Los filtros de la búsqueda en el formato de Modrinth: `[["project_type:mod"],["versions:1.21"],["categories:fabric"]]`.
pub fn facets_json(project_type: &str, mc_version: Option<&str>, loader: Option<&str>, category: Option<&str>) -> String {
    let mut facets: Vec<String> = vec![format!("[\"project_type:{}\"]", project_type)];
    if let Some(v) = mc_version.filter(|v| !v.is_empty()) {
        facets.push(format!("[\"versions:{}\"]", v));
    }
    if let Some(l) = loader.filter(|l| !l.is_empty()) {
        facets.push(format!("[\"categories:{}\"]", l));
    }
    if let Some(c) = category.filter(|c| !c.is_empty()) {
        facets.push(format!("[\"categories:{}\"]", c));
    }
    format!("[{}]", facets.join(","))
}

/// Búsqueda paginada (`offset` = posición del primer resultado). `loader` = None no filtra por loader.
#[allow(clippy::too_many_arguments)]
pub fn search_url(
    query: &str,
    project_type: &str,
    mc_version: Option<&str>,
    loader: Option<&str>,
    offset: i32,
    limit: i32,
    sort_index: &str,
    category: Option<&str>,
) -> String {
    format!(
        "{}/search?query={}&limit={}&offset={}&index={}&facets={}",
        BASE,
        escape_data_string(query),
        limit,
        offset.max(0),
        sort_index,
        escape_data_string(&facets_json(project_type, mc_version, loader, category))
    )
}

/// Versiones de un proyecto (las más nuevas primero), opcionalmente solo las de una versión de Minecraft.
pub fn project_versions_url(project_id: &str, mc_version: Option<&str>) -> String {
    let mut url = format!("{}/project/{}/version", BASE, escape_data_string(project_id));
    if let Some(v) = mc_version.filter(|v| !v.is_empty()) {
        url.push_str("?game_versions=");
        url.push_str(&escape_data_string(&format!("[\"{}\"]", v)));
    }
    url
}

/// Versiones de un proyecto para una versión de Minecraft y un loader concretos.
pub fn versions_url(project_id: &str, mc_version: &str, loader: &str) -> String {
    format!(
        "{}/project/{}/version?game_versions={}&loaders={}",
        BASE,
        escape_data_string(project_id),
        escape_data_string(&format!("[\"{}\"]", mc_version)),
        escape_data_string(&format!("[\"{}\"]", loader))
    )
}

#[derive(Clone, Default)]
pub struct ModrinthApi {
    client: HttpClient,
}

impl ModrinthApi {
    pub fn new(client: HttpClient) -> ModrinthApi {
        ModrinthApi { client }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn search_page(
        &self,
        query: &str,
        project_type: &str,
        mc_version: Option<&str>,
        loader: Option<&str>,
        offset: i32,
        limit: i32,
        sort_index: &str,
        category: Option<&str>,
    ) -> Result<ModrinthSearchResult, HttpError> {
        self.client.get_json(&search_url(query, project_type, mc_version, loader, offset, limit, sort_index, category), &[])
    }

    pub fn get_project_versions(&self, project_id: &str, mc_version: Option<&str>) -> Result<Vec<ModrinthVersion>, HttpError> {
        self.client.get_json(&project_versions_url(project_id, mc_version), &[])
    }

    pub fn get_versions(&self, project_id: &str, mc_version: &str, loader: &str) -> Result<Vec<ModrinthVersion>, HttpError> {
        self.client.get_json(&versions_url(project_id, mc_version, loader), &[])
    }

    /// Busca la versión de mod a la que pertenece un archivo, por su hash SHA1. None si Modrinth no lo conoce (404).
    pub fn get_version_by_file_hash(&self, sha1: &str) -> Result<Option<ModrinthVersion>, HttpError> {
        let url = format!("{}/version_file/{}?algorithm=sha1", BASE, escape_data_string(sha1));
        match self.client.get_string_optional(&url, &[])? {
            Some(text) => Ok(Some(super::http::parse_json(&text)?)),
            None => Ok(None),
        }
    }

    pub fn get_version_by_id(&self, version_id: &str) -> Result<Option<ModrinthVersion>, HttpError> {
        let url = format!("{}/version/{}", BASE, escape_data_string(version_id));
        match self.client.get_string_optional(&url, &[])? {
            Some(text) => Ok(Some(super::http::parse_json(&text)?)),
            None => Ok(None),
        }
    }

    /// El título del proyecto; si no se puede obtener devuelve el mismo id.
    pub fn get_project_title(&self, project_id: &str) -> String {
        let url = format!("{}/project/{}", BASE, escape_data_string(project_id));
        match self.client.get_json::<ModrinthProject>(&url, &[]) {
            Ok(p) if !p.title.trim().is_empty() => p.title,
            _ => project_id.to_string(),
        }
    }

    /// JSON crudo (se interpreta en otro módulo): categorías para el filtro y el proyecto completo.
    pub fn get_categories_json(&self) -> Result<String, HttpError> {
        self.client.get_string(&format!("{}/tag/category", BASE), &[])
    }

    pub fn get_project_json(&self, project_id_or_slug: &str) -> Result<String, HttpError> {
        self.client.get_string(&format!("{}/project/{}", BASE, escape_data_string(project_id_or_slug)), &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_filtros_de_la_busqueda() {
        assert_eq!(
            facets_json("mod", Some("1.21.1"), Some("fabric"), None),
            r#"[["project_type:mod"],["versions:1.21.1"],["categories:fabric"]]"#
        );
        assert_eq!(facets_json("shader", None, None, None), r#"[["project_type:shader"]]"#);
        assert_eq!(
            facets_json("mod", Some(""), Some(""), Some("optimization")),
            r#"[["project_type:mod"],["categories:optimization"]]"#
        );
    }

    #[test]
    fn url_de_busqueda() {
        let url = search_url("fabric api", "mod", Some("1.21.1"), Some("fabric"), -5, 30, "downloads", None);
        assert!(url.starts_with("https://api.modrinth.com/v2/search?query=fabric%20api&limit=30&offset=0&index=downloads&facets="), "{url}");
        assert!(url.ends_with("%5B%5B%22project_type%3Amod%22%5D%2C%5B%22versions%3A1.21.1%22%5D%2C%5B%22categories%3Afabric%22%5D%5D"), "{url}");
    }

    #[test]
    fn urls_de_versiones() {
        assert_eq!(project_versions_url("AANobbMI", None), "https://api.modrinth.com/v2/project/AANobbMI/version");
        assert_eq!(
            project_versions_url("AANobbMI", Some("1.21.1")),
            "https://api.modrinth.com/v2/project/AANobbMI/version?game_versions=%5B%221.21.1%22%5D"
        );
        assert_eq!(
            versions_url("sodium", "1.21.1", "fabric"),
            "https://api.modrinth.com/v2/project/sodium/version?game_versions=%5B%221.21.1%22%5D&loaders=%5B%22fabric%22%5D"
        );
    }
}
