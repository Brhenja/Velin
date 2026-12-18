use serde::{Deserialize, Deserializer, Serialize};

/// CurseForge a veces manda `null` en textos: se toma como vacío en vez de fallar toda la lectura.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CfListResponse<T> {
    #[serde(default)]
    pub data: Vec<T>,
    #[serde(default)]
    pub pagination: Option<CfPagination>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CfPagination {
    pub index: i32,
    pub page_size: i32,
    pub result_count: i32,
    pub total_count: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CfItemResponse<T> {
    #[serde(default)]
    pub data: Option<T>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CfMod {
    pub id: i32,
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(deserialize_with = "null_as_default")]
    pub summary: String,
    pub class_id: i32,
    pub download_count: f64,
    pub links: Option<CfLinks>,
    #[serde(deserialize_with = "null_as_default")]
    pub authors: Vec<CfAuthor>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CfLinks {
    #[serde(deserialize_with = "null_as_default")]
    pub website_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CfAuthor {
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CfFile {
    pub id: i32,
    pub mod_id: i32,
    #[serde(deserialize_with = "null_as_default")]
    pub display_name: String,
    #[serde(deserialize_with = "null_as_default")]
    pub file_name: String,
    /// 1 release, 2 beta, 3 alpha.
    pub release_type: i32,
    /// Fecha ISO como texto (no hace falta una librería de fechas).
    #[serde(deserialize_with = "null_as_default")]
    pub file_date: String,
    pub file_length: i64,
    /// null si el autor no permite apps de terceros.
    pub download_url: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub game_versions: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub hashes: Vec<CfHash>,
    #[serde(deserialize_with = "null_as_default")]
    pub dependencies: Vec<CfDependency>,
}

/// relationType: 1 incluida, 2 opcional, 3 OBLIGATORIA, 4 herramienta, 5 incompatible, 6 incluida en el archivo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CfDependency {
    pub mod_id: i32,
    pub relation_type: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CfHash {
    #[serde(deserialize_with = "null_as_default")]
    pub value: String,
    /// 1 = SHA1, 2 = MD5.
    pub algo: i32,
}

impl CfFile {
    /// El SHA1 del archivo, si CurseForge lo informa.
    pub fn sha1(&self) -> Option<&str> {
        self.hashes.iter().find(|h| h.algo == 1).map(|h| h.value.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_una_busqueda_con_paginacion() {
        let json = r#"{"data":[{"id":238222,"name":"Jade","summary":"Muestra info","classId":6,"downloadCount":1.5e8,
            "links":{"websiteUrl":"https://www.curseforge.com/minecraft/mc-mods/jade","wikiUrl":null},
            "authors":[{"name":"Snownee","id":1}]}],
            "pagination":{"index":0,"pageSize":30,"resultCount":1,"totalCount":1234}}"#;
        let r: CfListResponse<CfMod> = serde_json::from_str(json).unwrap();
        assert_eq!(r.data[0].id, 238222);
        assert_eq!(r.data[0].class_id, 6);
        assert_eq!(r.data[0].download_count, 1.5e8);
        assert_eq!(r.data[0].links.as_ref().unwrap().website_url, "https://www.curseforge.com/minecraft/mc-mods/jade");
        assert_eq!(r.data[0].authors[0].name, "Snownee");
        let p = r.pagination.unwrap();
        assert_eq!((p.page_size, p.total_count), (30, 1234));
    }

    #[test]
    fn lee_un_archivo_con_hash_y_dependencias() {
        let json = r#"{"data":[{"id":5,"modId":238222,"displayName":"Jade 1.0","fileName":"jade.jar","releaseType":1,
            "fileDate":"2024-09-01T12:00:00.123Z","fileLength":4096,"downloadUrl":null,
            "gameVersions":["1.21.1","Fabric"],
            "hashes":[{"value":"md5hash","algo":2},{"value":"sha1hash","algo":1}],
            "dependencies":[{"modId":306612,"relationType":3},{"modId":9,"relationType":2}]}]}"#;
        let r: CfListResponse<CfFile> = serde_json::from_str(json).unwrap();
        let f = &r.data[0];
        assert_eq!((f.id, f.mod_id, f.release_type), (5, 238222, 1));
        assert!(f.download_url.is_none());
        assert_eq!(f.sha1(), Some("sha1hash"));
        assert_eq!(f.dependencies[0].relation_type, 3);
        assert!(r.pagination.is_none());
    }

    #[test]
    fn respuesta_de_un_solo_item() {
        let r: CfItemResponse<String> = serde_json::from_str(r#"{"data":"https://edge.forgecdn.net/x.jar"}"#).unwrap();
        assert_eq!(r.data.as_deref(), Some("https://edge.forgecdn.net/x.jar"));
        let vacio: CfItemResponse<String> = serde_json::from_str(r#"{"data":null}"#).unwrap();
        assert!(vacio.data.is_none());
    }

    #[test]
    fn lee_una_busqueda_con_nulls_y_con_el_total() {
        let json = r#"{"data":[{"id":1,"name":"Lithium","summary":null,"classId":6,"downloadCount":1.5e8,"links":{"websiteUrl":null},"authors":[{"name":"jellysquid3"}]},
            {"id":2,"name":null,"authors":null}],
            "pagination":{"index":30,"pageSize":30,"resultCount":2,"totalCount":4321}}"#;
        let parsed: CfListResponse<CfMod> = serde_json::from_str(json).unwrap();
        assert_eq!((parsed.data.len(), parsed.pagination.unwrap().total_count), (2, 4321));
        assert_eq!(parsed.data[0].authors[0].name, "jellysquid3");
        assert_eq!(parsed.data[1].name, "");
    }
}
