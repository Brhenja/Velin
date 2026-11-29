use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Lista de versiones de Minecraft (`version_manifest_v2.json` de Mojang).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VersionManifestRoot {
    pub latest: Option<LatestVersions>,
    pub versions: Vec<VersionManifestEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LatestVersions {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VersionManifestEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
}

/// El JSON de una versión (también el de Fabric / Quilt / Forge, que se combina con el de Mojang vía `inheritsFrom`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MojangVersionJson {
    pub id: String,
    pub main_class: String,
    pub inherits_from: Option<String>,
    pub minecraft_arguments: Option<String>,
    pub arguments: Option<MojangArguments>,
    pub downloads: Option<MojangDownloads>,
    pub libraries: Vec<MojangLibrary>,
    pub asset_index: Option<MojangAssetIndexRef>,
    pub assets: Option<String>,
    pub java_version: Option<MojangJavaVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MojangJavaVersion {
    pub major_version: i32,
}

impl Default for MojangJavaVersion {
    fn default() -> Self {
        MojangJavaVersion { major_version: 8 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangDownloads {
    pub client: Option<MojangDownloadItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangDownloadItem {
    pub url: String,
    pub sha1: String,
    pub size: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangAssetIndexRef {
    pub id: String,
    pub url: String,
}

/// Los argumentos nuevos mezclan textos y objetos con reglas, así que se guardan como JSON crudo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangArguments {
    pub game: Vec<Value>,
    pub jvm: Vec<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangLibrary {
    pub name: String,
    pub downloads: Option<MojangLibraryDownloads>,
    pub rules: Option<Vec<MojangRule>>,
    pub natives: Option<HashMap<String, String>>,
    /// Estilo Fabric / Quilt: solo `name` (coordenadas maven) + `url` (repositorio base), sin `downloads`.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangLibraryDownloads {
    pub artifact: Option<MojangArtifact>,
    pub classifiers: Option<HashMap<String, MojangArtifact>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangArtifact {
    pub path: String,
    pub url: String,
    pub sha1: String,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangRule {
    pub action: String,
    pub os: Option<MojangOsRule>,
}

impl Default for MojangRule {
    fn default() -> Self {
        MojangRule { action: "allow".into(), os: None }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MojangOsRule {
    pub name: Option<String>,
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetIndexJson {
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetObject {
    pub hash: String,
    pub size: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION_JSON: &str = r#"{
      "id": "1.21.1",
      "mainClass": "net.minecraft.client.main.Main",
      "assets": "17",
      "assetIndex": { "id": "17", "url": "https://piston-meta.mojang.com/v1/packages/abc/17.json", "sha1": "ignorado" },
      "downloads": { "client": { "url": "https://piston-data.mojang.com/v1/objects/c/client.jar", "sha1": "ca1", "size": 26000000 } },
      "javaVersion": { "component": "java-runtime-delta", "majorVersion": 21 },
      "arguments": {
        "game": [ "--username", "${auth_player_name}", { "rules": [ { "action": "allow", "features": { "is_demo_user": true } } ], "value": "--demo" } ],
        "jvm": [ "-Djava.library.path=${natives_directory}" ]
      },
      "libraries": [
        { "name": "com.mojang:blocklist:1.0.10",
          "downloads": { "artifact": { "path": "com/mojang/blocklist/1.0.10/blocklist-1.0.10.jar", "url": "https://libraries.minecraft.net/x.jar", "sha1": "aa", "size": 1234 } } },
        { "name": "org.lwjgl:lwjgl:3.3.3",
          "rules": [ { "action": "allow" }, { "action": "disallow", "os": { "name": "osx" } } ],
          "natives": { "windows": "natives-windows" },
          "downloads": { "classifiers": { "natives-windows": { "path": "p", "url": "u", "sha1": "s", "size": 5 } } } },
        { "name": "net.fabricmc:fabric-loader:0.16.0", "url": "https://maven.fabricmc.net/" }
      ]
    }"#;

    #[test]
    fn lee_el_json_de_una_version_de_mojang() {
        let v: MojangVersionJson = serde_json::from_str(VERSION_JSON).unwrap();
        assert_eq!(v.id, "1.21.1");
        assert_eq!(v.main_class, "net.minecraft.client.main.Main");
        assert_eq!(v.assets.as_deref(), Some("17"));
        assert_eq!(v.asset_index.as_ref().unwrap().id, "17");
        assert_eq!(v.downloads.as_ref().unwrap().client.as_ref().unwrap().size, 26_000_000);
        assert_eq!(v.java_version.as_ref().unwrap().major_version, 21);
        assert!(v.inherits_from.is_none() && v.minecraft_arguments.is_none());

        let args = v.arguments.as_ref().unwrap();
        assert_eq!(args.game.len(), 3);
        assert!(args.game[2].is_object()); // un argumento con reglas queda como objeto
        assert_eq!(args.jvm.len(), 1);

        assert_eq!(v.libraries.len(), 3);
        let artifact = v.libraries[0].downloads.as_ref().unwrap().artifact.as_ref().unwrap();
        assert_eq!(artifact.path, "com/mojang/blocklist/1.0.10/blocklist-1.0.10.jar");
        let lwjgl = &v.libraries[1];
        assert_eq!(lwjgl.rules.as_ref().unwrap().len(), 2);
        assert_eq!(lwjgl.rules.as_ref().unwrap()[1].os.as_ref().unwrap().name.as_deref(), Some("osx"));
        assert_eq!(lwjgl.natives.as_ref().unwrap()["windows"], "natives-windows");
        assert!(v.libraries[2].downloads.is_none());
        assert_eq!(v.libraries[2].url.as_deref(), Some("https://maven.fabricmc.net/"));
    }

    #[test]
    fn valores_por_defecto() {
        assert_eq!(MojangJavaVersion::default().major_version, 8);
        assert_eq!(MojangRule::default().action, "allow");
        let rule: MojangRule = serde_json::from_str(r#"{"os":{"name":"windows"}}"#).unwrap();
        assert_eq!(rule.action, "allow");
        let v: MojangVersionJson = serde_json::from_str("{}").unwrap();
        assert!(v.libraries.is_empty() && v.id.is_empty());
    }

    #[test]
    fn lee_la_lista_de_versiones() {
        let json = r#"{"latest":{"release":"1.21.1","snapshot":"24w40a"},"versions":[{"id":"1.21.1","type":"release","url":"https://x/1.json","time":"2024"},{"id":"24w40a","type":"snapshot","url":"https://x/2.json"}]}"#;
        let m: VersionManifestRoot = serde_json::from_str(json).unwrap();
        assert_eq!(m.latest.as_ref().unwrap().release, "1.21.1");
        assert_eq!(m.versions.len(), 2);
        assert_eq!(m.versions[1].kind, "snapshot");
    }

    #[test]
    fn lee_el_indice_de_assets() {
        let json = r#"{"objects":{"icons/icon_16x16.png":{"hash":"bdf48ef6b5d0d23bbb02e17d04865216179f510a","size":3665}}}"#;
        let a: AssetIndexJson = serde_json::from_str(json).unwrap();
        assert_eq!(a.objects["icons/icon_16x16.png"].size, 3665);
    }
}
