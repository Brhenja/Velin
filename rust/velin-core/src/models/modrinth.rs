use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModrinthSearchResult {
    pub hits: Vec<ModrinthSearchHit>,
    pub total_hits: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModrinthSearchHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModrinthVersion {
    pub id: String,
    pub name: String,
    pub version_number: String,
    /// "release", "beta" o "alpha".
    pub version_type: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub files: Vec<ModrinthFile>,
    pub date_published: String,
    pub project_id: String,
    pub dependencies: Vec<ModrinthDependency>,
}

/// Dependencia de una versión. `dependency_type`: required, optional, incompatible, embedded.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModrinthDependency {
    pub version_id: Option<String>,
    pub project_id: Option<String>,
    pub dependency_type: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModrinthProject {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    pub hashes: Option<ModrinthHashes>,
    pub size: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModrinthHashes {
    pub sha1: String,
    pub sha512: String,
}

/// `mods.json` de cada instancia (mismo formato que en C#, claves en PascalCase).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct InstalledModsIndex {
    pub mods: Vec<InstalledMod>,
    /// Hashes SHA1 de .jar locales que Modrinth ya dijo no conocer, para no volver a preguntar.
    pub unidentified_sha1: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct InstalledMod {
    /// "modrinth" (por defecto, también para los índices viejos) o "curseforge".
    pub source: String,
    pub project_id: String,
    pub project_title: String,
    pub version_id: String,
    pub filename: String,
    pub sha1: String,
    /// Versión elegida a mano (por ejemplo una más vieja): "Revisar actualizaciones" no la toca.
    pub pinned: bool,
}

impl Default for InstalledMod {
    fn default() -> Self {
        InstalledMod {
            source: "modrinth".into(),
            project_id: String::new(),
            project_title: String::new(),
            version_id: String::new(),
            filename: String::new(),
            sha1: String::new(),
            pinned: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_una_version_de_modrinth() {
        let json = r#"{
          "id": "AANobbMI", "name": "Sodium 0.6.0", "version_number": "mc1.21-0.6.0",
          "game_versions": ["1.21", "1.21.1"], "loaders": ["fabric", "quilt"],
          "date_published": "2024-09-01T12:00:00.123456Z", "project_id": "AANobbMI0",
          "downloads": 5, "featured": false,
          "files": [ { "url": "https://cdn.modrinth.com/data/x/sodium.jar", "filename": "sodium.jar", "primary": true,
                       "hashes": { "sha1": "abc", "sha512": "def" }, "size": 1000 } ],
          "dependencies": [ { "version_id": null, "project_id": "P7dR8mSH", "dependency_type": "required" },
                             { "version_id": "v1", "project_id": null, "dependency_type": "optional" } ]
        }"#;
        let v: ModrinthVersion = serde_json::from_str(json).unwrap();
        assert_eq!(v.version_number, "mc1.21-0.6.0");
        assert_eq!(v.game_versions, vec!["1.21", "1.21.1"]);
        assert!(v.files[0].primary);
        assert_eq!(v.files[0].hashes.as_ref().unwrap().sha1, "abc");
        assert_eq!(v.dependencies.len(), 2);
        assert!(v.dependencies[0].version_id.is_none());
        assert_eq!(v.dependencies[0].project_id.as_deref(), Some("P7dR8mSH"));
        assert_eq!(v.dependencies[1].dependency_type, "optional");
    }

    #[test]
    fn lee_una_busqueda() {
        let json = r#"{"hits":[{"project_id":"a","slug":"s","title":"T","description":"D","author":"Au","downloads":1234567,"icon_url":"x"}],"offset":0,"limit":30,"total_hits":95}"#;
        let r: ModrinthSearchResult = serde_json::from_str(json).unwrap();
        assert_eq!(r.total_hits, 95);
        assert_eq!(r.hits[0].downloads, 1_234_567);
        assert_eq!(r.hits[0].author, "Au");
    }

    #[test]
    fn el_indice_de_mods_es_compatible_con_c_sharp() {
        // Lo que escribe .NET: sin la clave Source ni Pinned (índices viejos).
        let json = r#"{"Mods":[{"ProjectId":"A","ProjectTitle":"Sodium","VersionId":"1","Filename":"a.jar","Sha1":"x"}],"UnidentifiedSha1":["h1"]}"#;
        let idx: InstalledModsIndex = serde_json::from_str(json).unwrap();
        assert_eq!(idx.mods[0].source, "modrinth");
        assert!(!idx.mods[0].pinned);
        assert_eq!(idx.unidentified_sha1, vec!["h1"]);

        let mut m = InstalledMod::default();
        m.project_id = "B".into();
        m.pinned = true;
        let out = serde_json::to_string(&InstalledModsIndex { mods: vec![m], unidentified_sha1: vec![] }).unwrap();
        assert!(out.contains("\"Pinned\":true") && out.contains("\"ProjectId\":\"B\"") && out.contains("\"UnidentifiedSha1\":[]"), "{out}");
    }
}
