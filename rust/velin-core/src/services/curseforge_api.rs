use std::fmt;

use super::http::{escape_data_string, parse_json, HttpClient, HttpError};
use crate::models::curseforge::{CfFile, CfItemResponse, CfListResponse, CfMod};

pub const BASE: &str = "https://api.curseforge.com/v1";
/// Minecraft = gameId 432.
pub const GAME_ID: i32 = 432;

/// classId: 6 mods · 4471 modpacks · 12 resource packs · 6552 shaders.
pub const CLASS_MODS: i32 = 6;
pub const CLASS_MODPACKS: i32 = 4471;
pub const CLASS_RESOURCE_PACKS: i32 = 12;
pub const CLASS_SHADERS: i32 = 6552;
pub const CLASS_DATAPACKS: i32 = 6945;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurseForgeError(pub String);

impl fmt::Display for CurseForgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CurseForgeError {}

/// Cada usuario usa su propia key de CurseForge (se carga en Ajustes; se consigue gratis en console.curseforge.com).
pub fn resolve_key(saved_key: Option<&str>) -> String {
    saved_key.unwrap_or("").trim().to_string()
}

/// loaderType: 1 Forge, 4 Fabric, 5 Quilt, 6 NeoForge (0 = cualquiera).
#[allow(clippy::too_many_arguments)]
pub fn search_url(
    class_id: i32,
    query: &str,
    mc_version: Option<&str>,
    loader_type: i32,
    index: i32,
    page_size: i32,
    sort_field: i32,
    category_id: i32,
) -> String {
    let mut url = format!(
        "{}/mods/search?gameId={}&classId={}&searchFilter={}&sortField={}&sortOrder=desc&pageSize={}&index={}",
        BASE,
        GAME_ID,
        class_id,
        escape_data_string(query),
        sort_field,
        page_size,
        index.max(0)
    );
    if category_id > 0 {
        url.push_str(&format!("&categoryId={}", category_id));
    }
    if let Some(v) = mc_version.filter(|v| !v.is_empty()) {
        url.push_str(&format!("&gameVersion={}", escape_data_string(v)));
    }
    if loader_type > 0 {
        url.push_str(&format!("&modLoaderType={}", loader_type));
    }
    url
}

pub fn files_url(mod_id: i32, mc_version: Option<&str>, loader_type: i32) -> String {
    let mut url = format!("{}/mods/{}/files?pageSize=50", BASE, mod_id);
    if let Some(v) = mc_version.filter(|v| !v.is_empty()) {
        url.push_str(&format!("&gameVersion={}", escape_data_string(v)));
    }
    if loader_type > 0 {
        url.push_str(&format!("&modLoaderType={}", loader_type));
    }
    url
}

#[derive(Clone)]
pub struct CurseForgeApi {
    client: HttpClient,
    key: String,
}

impl CurseForgeApi {
    pub fn new(client: HttpClient, api_key: &str) -> CurseForgeApi {
        CurseForgeApi { client, key: api_key.trim().to_string() }
    }

    /// Con la key de los ajustes; si no hay, el error explica cómo conseguirla.
    pub fn from_key(client: HttpClient, saved_key: Option<&str>) -> Result<CurseForgeApi, CurseForgeError> {
        let key = resolve_key(saved_key);
        if key.is_empty() {
            return Err(CurseForgeError(
                "Falta tu API key de CurseForge. Cargala en Ajustes (se consigue gratis en console.curseforge.com).".to_string(),
            ));
        }
        Ok(CurseForgeApi::new(client, &key))
    }

    fn map_error(error: HttpError) -> CurseForgeError {
        match error.status {
            Some(401) | Some(403) => CurseForgeError(format!(
                "CurseForge rechazó la API key o no permite esta descarga ({}).",
                error.status.unwrap_or(0)
            )),
            Some(code) => CurseForgeError(format!("CurseForge respondió con error {}.", code)),
            None => CurseForgeError(error.message),
        }
    }

    fn headers(&self) -> [(&str, &str); 2] {
        [("x-api-key", self.key.as_str()), ("Accept", "application/json")]
    }

    fn get(&self, url: &str) -> Result<String, CurseForgeError> {
        self.client.get_string(url, &self.headers()).map_err(Self::map_error)
    }

    fn post(&self, url: &str, body: &str) -> Result<String, CurseForgeError> {
        self.client.post_json(url, body, &self.headers()).map_err(Self::map_error)
    }

    fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, CurseForgeError> {
        parse_json(text).map_err(|e| CurseForgeError(e.message))
    }

    /// Búsqueda paginada: `index` = posición del primer resultado. Devuelve los mods y el total que informa CurseForge.
    #[allow(clippy::too_many_arguments)]
    pub fn search_page(
        &self,
        class_id: i32,
        query: &str,
        mc_version: Option<&str>,
        loader_type: i32,
        index: i32,
        page_size: i32,
        sort_field: i32,
        category_id: i32,
    ) -> Result<(Vec<CfMod>, i32), CurseForgeError> {
        let url = search_url(class_id, query, mc_version, loader_type, index, page_size, sort_field, category_id);
        let response: CfListResponse<CfMod> = Self::parse(&self.get(&url)?)?;
        let total = response.pagination.as_ref().map(|p| p.total_count).unwrap_or(response.data.len() as i32);
        Ok((response.data, total))
    }

    pub fn get_files(&self, mod_id: i32, mc_version: Option<&str>, loader_type: i32) -> Result<Vec<CfFile>, CurseForgeError> {
        let response: CfListResponse<CfFile> = Self::parse(&self.get(&files_url(mod_id, mc_version, loader_type))?)?;
        Ok(response.data)
    }

    /// Para los archivos cuyo `downloadUrl` viene vacío: solo funciona si el autor permite la descarga. None si no.
    pub fn get_download_url(&self, mod_id: i32, file_id: i32) -> Option<String> {
        let text = self.get(&format!("{}/mods/{}/files/{}/download-url", BASE, mod_id, file_id)).ok()?;
        let response: CfItemResponse<String> = Self::parse(&text).ok()?;
        response.data.filter(|u| !u.trim().is_empty())
    }

    pub fn get_files_by_ids(&self, file_ids: &[i32]) -> Result<Vec<CfFile>, CurseForgeError> {
        let body = serde_json::json!({ "fileIds": file_ids }).to_string();
        let response: CfListResponse<CfFile> = Self::parse(&self.post(&format!("{}/mods/files", BASE), &body)?)?;
        Ok(response.data)
    }

    pub fn get_mods_by_ids(&self, mod_ids: &[i32]) -> Result<Vec<CfMod>, CurseForgeError> {
        let body = serde_json::json!({ "modIds": mod_ids, "filterPcOnly": true }).to_string();
        let response: CfListResponse<CfMod> = Self::parse(&self.post(&format!("{}/mods", BASE), &body)?)?;
        Ok(response.data)
    }

    /// JSON crudo (se interpreta en otro módulo): categorías, el mod completo y su descripción en HTML.
    pub fn get_categories_json(&self, class_id: i32) -> Result<String, CurseForgeError> {
        self.get(&format!("{}/categories?gameId={}&classId={}", BASE, GAME_ID, class_id))
    }

    pub fn get_mod_json(&self, mod_id: i32) -> Result<String, CurseForgeError> {
        self.get(&format!("{}/mods/{}", BASE, mod_id))
    }

    pub fn get_mod_description_json(&self, mod_id: i32) -> Result<String, CurseForgeError> {
        self.get(&format!("{}/mods/{}/description", BASE, mod_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::start_server;

    #[test]
    fn la_key_se_recorta_y_sin_key_hay_un_error_claro() {
        assert_eq!(resolve_key(Some("  abc  ")), "abc");
        assert_eq!(resolve_key(None), "");
        let error = CurseForgeApi::from_key(HttpClient::new(), Some("   ")).err().unwrap();
        assert!(error.0.contains("Falta tu API key de CurseForge"), "{}", error.0);
        assert!(CurseForgeApi::from_key(HttpClient::new(), Some("k")).is_ok());
    }

    #[test]
    fn url_de_busqueda() {
        let url = search_url(CLASS_MODS, "jade mod", Some("1.21.1"), 4, 60, 30, 2, 0);
        assert_eq!(
            url,
            "https://api.curseforge.com/v1/mods/search?gameId=432&classId=6&searchFilter=jade%20mod&sortField=2&sortOrder=desc&pageSize=30&index=60&gameVersion=1.21.1&modLoaderType=4"
        );
        let url = search_url(CLASS_SHADERS, "", None, 0, -1, 30, 1, 77);
        assert_eq!(
            url,
            "https://api.curseforge.com/v1/mods/search?gameId=432&classId=6552&searchFilter=&sortField=1&sortOrder=desc&pageSize=30&index=0&categoryId=77"
        );
    }

    #[test]
    fn url_de_archivos() {
        assert_eq!(files_url(238222, None, 0), "https://api.curseforge.com/v1/mods/238222/files?pageSize=50");
        assert_eq!(
            files_url(238222, Some("1.21.1"), 4),
            "https://api.curseforge.com/v1/mods/238222/files?pageSize=50&gameVersion=1.21.1&modLoaderType=4"
        );
    }

    #[test]
    fn traduce_los_errores_de_curseforge() {
        let prohibido = CurseForgeApi::map_error(HttpError { status: Some(403), message: String::new() });
        assert!(prohibido.0.contains("rechazó la API key") && prohibido.0.contains("403"), "{}", prohibido.0);
        let otro = CurseForgeApi::map_error(HttpError { status: Some(500), message: String::new() });
        assert_eq!(otro.0, "CurseForge respondió con error 500.");
        let sin_red = CurseForgeApi::map_error(HttpError::other("sin conexión"));
        assert_eq!(sin_red.0, "sin conexión");
    }

    #[test]
    fn busca_y_lee_la_respuesta_contra_un_servidor_local() {
        // El servidor de prueba no valida la URL: sirve para comprobar que la respuesta se interpreta bien.
        let json = br#"{"data":[{"id":1,"name":"Jade","classId":6,"downloadCount":10.0}],"pagination":{"index":0,"pageSize":30,"resultCount":1,"totalCount":777}}"#;
        let base = start_server(vec![(200, json.to_vec()), (403, Vec::new())]);
        let api = CurseForgeApi::new(HttpClient::new(), "clave");

        let text = api.client.get_string(&format!("{base}/x"), &api.headers()).unwrap();
        let parsed: CfListResponse<CfMod> = CurseForgeApi::parse(&text).unwrap();
        assert_eq!(parsed.data[0].name, "Jade");
        assert_eq!(parsed.pagination.unwrap().total_count, 777);

        let error = api.client.get_string(&format!("{base}/y"), &api.headers()).map_err(CurseForgeApi::map_error).unwrap_err();
        assert!(error.0.contains("rechazó"), "{}", error.0);
    }
}
