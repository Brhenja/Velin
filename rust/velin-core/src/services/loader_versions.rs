use serde_json::Value;

use super::http::{escape_data_string, HttpClient, HttpError};
use super::version_compare::sort_versions_desc;

pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
pub const QUILT_META: &str = "https://meta.quiltmc.org/v3";
pub const FORGE_PROMOTIONS_URL: &str = "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
pub const NEOFORGE_METADATA_URL: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
pub const NEOFORGE_LEGACY_METADATA_URL: &str = "https://maven.neoforged.net/releases/net/neoforged/forge/maven-metadata.xml";

// NeoForge para 1.20.1 se publicó con el esquema viejo (artefacto "net/neoforged/forge", versión "1.20.1-47.1.x").
// Desde 1.20.2 usa "net/neoforged/neoforge" con versiones "20.2.x", "21.1.x"...
pub const LEGACY_NEOFORGE_MC: &str = "1.20.1";

pub fn is_legacy_neoforge(mc_version: &str, loader_version: &str) -> bool {
    mc_version == LEGACY_NEOFORGE_MC || loader_version.starts_with(&format!("{LEGACY_NEOFORGE_MC}-"))
}

/// Los modpacks de CurseForge guardan "47.1.106" a secas; Velin usa "1.20.1-47.1.106" para 1.20.1.
pub fn normalize_neoforge_version(mc_version: &str, loader_version: &str) -> String {
    if mc_version == LEGACY_NEOFORGE_MC && !loader_version.starts_with(&format!("{LEGACY_NEOFORGE_MC}-")) {
        format!("{LEGACY_NEOFORGE_MC}-{loader_version}")
    } else {
        loader_version.to_string()
    }
}

pub fn fabric_versions_url(mc_version: &str) -> String {
    format!("{}/versions/loader/{}", FABRIC_META, escape_data_string(mc_version))
}

pub fn quilt_versions_url(mc_version: &str) -> String {
    format!("{}/versions/loader/{}", QUILT_META, escape_data_string(mc_version))
}

/// La lista de Fabric y de Quilt: `[{"loader": {"version": "0.16.0"}, ...}, ...]` (la más nueva primero, como la manda el servidor).
pub fn parse_fabric_like_versions(json: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let items = value.as_array().ok_or_else(|| "la respuesta no es una lista".to_string())?;
    Ok(items.iter().filter_map(|item| item["loader"]["version"].as_str().map(|v| v.to_string())).collect())
}

/// Forge publica una lista de "promociones" ("1.20.1-latest": "47.3.0", "1.20.1-recommended": "47.2.0"...). Para esa versión de
/// Minecraft se juntan sin repetir y de la más nueva a la más vieja.
pub fn parse_forge_versions(json: &str, mc_version: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let promos = value["promos"].as_object().ok_or_else(|| "falta la lista de promociones".to_string())?;
    let prefix = format!("{mc_version}-");
    let mut versions: Vec<String> = Vec::new();
    for (name, version) in promos {
        if name.starts_with(&prefix) {
            if let Some(v) = version.as_str() {
                if !versions.iter().any(|x| x == v) {
                    versions.push(v.to_string());
                }
            }
        }
    }
    sort_versions_desc(&mut versions);
    Ok(versions)
}

/// Todas las `<version>...</version>` de un maven-metadata.xml (sin una librería de XML: el formato es siempre el mismo).
pub fn parse_maven_versions(xml: &str) -> Vec<String> {
    let mut versions = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + "<version>".len()..];
        match after.find("</version>") {
            Some(end) => {
                versions.push(after[..end].trim().to_string());
                rest = &after[end + "</version>".len()..];
            }
            None => break,
        }
    }
    versions
}

/// Las versiones de NeoForge para esa versión de Minecraft, de la más nueva a la más vieja. Las estables van primero; las beta y
/// alpha solo si no hay ninguna estable.
pub fn neoforge_versions_from_xml(xml: &str, mc_version: &str) -> Vec<String> {
    let all = parse_maven_versions(xml);
    let mut picked: Vec<String> = if mc_version == LEGACY_NEOFORGE_MC {
        let prefix = format!("{LEGACY_NEOFORGE_MC}-");
        let legacy: Vec<String> = all.into_iter().filter(|v| v.starts_with(&prefix)).collect();
        let stable: Vec<String> = legacy.iter().filter(|v| !v[prefix.len()..].contains('-')).cloned().collect();
        if stable.is_empty() {
            legacy
        } else {
            stable
        }
    } else {
        // NeoForge versiona tipo "21.1.100" para Minecraft "1.21.1". Para "1.21" (sin parche) son las "21.0.x": sin ese ".0" se
        // mezclarían las versiones de todos los demás 1.21.x.
        let suffix = mc_version.strip_prefix("1.").unwrap_or(mc_version);
        let suffix = if suffix.contains('.') { suffix.to_string() } else { format!("{suffix}.0") };
        let prefix = format!("{suffix}.");
        let matching: Vec<String> = all.into_iter().filter(|v| v.starts_with(&prefix)).collect();
        let stable: Vec<String> = matching.iter().filter(|v| !v.contains('-')).cloned().collect();
        if stable.is_empty() {
            matching
        } else {
            stable
        }
    };
    sort_versions_desc(&mut picked);
    picked
}

/// Pide a las páginas de cada loader qué versiones hay para una versión de Minecraft.
#[derive(Clone, Default)]
pub struct LoaderVersionsApi {
    client: HttpClient,
}

impl LoaderVersionsApi {
    pub fn new(client: HttpClient) -> LoaderVersionsApi {
        LoaderVersionsApi { client }
    }

    fn describe(error: HttpError) -> String {
        error.to_string()
    }

    pub fn fabric(&self, mc_version: &str) -> Result<Vec<String>, String> {
        let text = self.client.get_string(&fabric_versions_url(mc_version), &[]).map_err(Self::describe)?;
        parse_fabric_like_versions(&text)
    }

    pub fn quilt(&self, mc_version: &str) -> Result<Vec<String>, String> {
        let text = self.client.get_string(&quilt_versions_url(mc_version), &[]).map_err(Self::describe)?;
        parse_fabric_like_versions(&text)
    }

    pub fn forge(&self, mc_version: &str) -> Result<Vec<String>, String> {
        let text = self.client.get_string(FORGE_PROMOTIONS_URL, &[]).map_err(Self::describe)?;
        parse_forge_versions(&text, mc_version)
    }

    pub fn neoforge(&self, mc_version: &str) -> Result<Vec<String>, String> {
        let url = if mc_version == LEGACY_NEOFORGE_MC { NEOFORGE_LEGACY_METADATA_URL } else { NEOFORGE_METADATA_URL };
        let text = self.client.get_string(url, &[]).map_err(Self::describe)?;
        Ok(neoforge_versions_from_xml(&text, mc_version))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAVEN_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<metadata>
  <groupId>net.neoforged</groupId>
  <artifactId>neoforge</artifactId>
  <versioning>
    <latest>21.1.100</latest>
    <versions>
      <version>20.6.5</version>
      <version>21.0.1-beta</version>
      <version>21.1.9</version>
      <version>21.1.100</version>
      <version>21.1.99</version>
      <version>21.1.101-beta</version>
      <version>21.4.3</version>
    </versions>
  </versioning>
</metadata>"#;

    #[test]
    fn urls_de_fabric_y_quilt() {
        assert_eq!(fabric_versions_url("1.21.1"), "https://meta.fabricmc.net/v2/versions/loader/1.21.1");
        assert_eq!(quilt_versions_url("1.21.1"), "https://meta.quiltmc.org/v3/versions/loader/1.21.1");
    }

    #[test]
    fn lee_las_versiones_de_fabric() {
        let json = r#"[{"loader":{"version":"0.16.5","stable":true},"intermediary":{"version":"1.21.1"}},{"loader":{"version":"0.16.4"}},{"sinLoader":1}]"#;
        assert_eq!(parse_fabric_like_versions(json).unwrap(), vec!["0.16.5", "0.16.4"]);
        assert!(parse_fabric_like_versions("{}").is_err());
        assert!(parse_fabric_like_versions("no es json").is_err());
    }

    #[test]
    fn lee_las_promociones_de_forge() {
        let json = r#"{"homepage":"x","promos":{
            "1.20.1-latest":"47.3.0","1.20.1-recommended":"47.2.0","1.20.4-latest":"49.0.1",
            "1.20.1-47.3.0":"47.3.0","1.20.10-latest":"9.9.9"}}"#;
        // "1.20.10-" no es "1.20.1-": no se mezclan.
        assert_eq!(parse_forge_versions(json, "1.20.1").unwrap(), vec!["47.3.0", "47.2.0"]);
        assert!(parse_forge_versions(json, "1.7.10").unwrap().is_empty());
        assert!(parse_forge_versions("{}", "1.20.1").is_err());
    }

    #[test]
    fn lee_el_xml_de_maven() {
        let v = parse_maven_versions(MAVEN_XML);
        assert_eq!(v.len(), 7);
        assert_eq!(v[0], "20.6.5");
        assert!(parse_maven_versions("<metadata></metadata>").is_empty());
        assert!(parse_maven_versions("<version>sin cierre").is_empty());
    }

    #[test]
    fn neoforge_moderno_estables_primero_y_ordenadas() {
        // Para Minecraft 1.21.1 las versiones son "21.1.x": las estables van primero y de la más nueva a la más vieja.
        assert_eq!(neoforge_versions_from_xml(MAVEN_XML, "1.21.1"), vec!["21.1.100", "21.1.99", "21.1.9"]);
        assert_eq!(neoforge_versions_from_xml(MAVEN_XML, "1.21.4"), vec!["21.4.3"]);
        // Sin estables, se usan las beta.
        assert_eq!(neoforge_versions_from_xml(MAVEN_XML, "1.21"), vec!["21.0.1-beta"]);
        assert!(neoforge_versions_from_xml(MAVEN_XML, "1.19.4").is_empty());
    }

    #[test]
    fn neoforge_de_1_20_1_usa_el_esquema_viejo() {
        let xml = "<version>1.20.1-47.1.5</version><version>1.20.1-47.1.106</version><version>1.20.1-47.1.200-beta</version><version>1.20.2-48.0.1</version>";
        assert_eq!(neoforge_versions_from_xml(xml, "1.20.1"), vec!["1.20.1-47.1.106", "1.20.1-47.1.5"]);
        // Solo betas: se usan.
        assert_eq!(neoforge_versions_from_xml("<version>1.20.1-47.1.200-beta</version>", "1.20.1"), vec!["1.20.1-47.1.200-beta"]);

        assert!(is_legacy_neoforge("1.20.1", "47.1.106"));
        assert!(is_legacy_neoforge("1.20.2", "1.20.1-47.1.106"));
        assert!(!is_legacy_neoforge("1.21.1", "21.1.100"));
        assert_eq!(normalize_neoforge_version("1.20.1", "47.1.106"), "1.20.1-47.1.106");
        assert_eq!(normalize_neoforge_version("1.20.1", "1.20.1-47.1.106"), "1.20.1-47.1.106");
        assert_eq!(normalize_neoforge_version("1.21.1", "21.1.100"), "21.1.100");
    }
}
