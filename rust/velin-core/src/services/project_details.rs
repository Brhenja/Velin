//! Los detalles de un mod: lo que muestra la ventana de "Detalles" (igual para Modrinth y CurseForge).

use crate::models::content::{ContentProject, ContentSource};
use crate::services::content_text::{html_to_text, markdown_to_text};
use crate::services::mod_installer::{CurseForge, Modrinth};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectLink {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectDetails {
    pub title: String,
    pub author: String,
    pub summary: String,
    /// La descripción larga, ya en texto simple.
    pub body: String,
    pub downloads: i64,
    pub links: Vec<ProjectLink>,
    /// El ícono: la dirección principal y otra de respaldo (Modrinth sirve el original en PNG).
    pub icon: Vec<String>,
    /// La galería: cada imagen con su dirección principal y la de respaldo.
    pub gallery: Vec<Vec<String>>,
}

/// Solo se aceptan enlaces http(s): nada de file:// ni otros esquemas raros que vengan de una descripción ajena.
pub fn is_safe_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn add_link(details: &mut ProjectDetails, label: &str, url: &str) {
    if is_safe_url(url) {
        details.links.push(ProjectLink { label: label.to_string(), url: url.to_string() });
    }
}

pub fn parse_modrinth(json: &str, fallback_author: &str) -> Result<ProjectDetails, String> {
    let r: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut d = ProjectDetails {
        title: text(&r, "title"),
        author: fallback_author.to_string(),
        summary: text(&r, "description"),
        body: markdown_to_text(&text(&r, "body")),
        downloads: r["downloads"].as_i64().unwrap_or(0),
        links: Vec::new(),
        ..ProjectDetails::default()
    };
    d.icon = ["icon_url", "raw_icon_url"].iter().map(|k| text(&r, k)).filter(|u| is_safe_url(u)).collect();
    d.gallery = r["gallery"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| ["url", "raw_url"].iter().map(|k| text(g, k)).filter(|u| is_safe_url(u)).collect::<Vec<String>>())
        .filter(|urls| !urls.is_empty())
        .collect();
    let slug = text(&r, "slug");
    if !slug.is_empty() {
        let kind = Some(text(&r, "project_type")).filter(|t| !t.is_empty()).unwrap_or_else(|| "mod".to_string());
        add_link(&mut d, "Modrinth", &format!("https://modrinth.com/{kind}/{slug}"));
    }
    add_link(&mut d, "Código fuente", &text(&r, "source_url"));
    add_link(&mut d, "Wiki", &text(&r, "wiki_url"));
    add_link(&mut d, "Reportar problemas", &text(&r, "issues_url"));
    add_link(&mut d, "Discord", &text(&r, "discord_url"));
    Ok(d)
}

pub fn parse_curseforge(mod_json: &str, description_json: &str, fallback_author: &str) -> Result<ProjectDetails, String> {
    let root: Value = serde_json::from_str(mod_json).map_err(|e| e.to_string())?;
    let m = if root["data"].is_object() { &root["data"] } else { &root };
    let mut d = ProjectDetails {
        title: text(m, "name"),
        author: fallback_author.to_string(),
        summary: text(m, "summary"),
        downloads: m["downloadCount"].as_f64().unwrap_or(0.0) as i64,
        ..ProjectDetails::default()
    };
    if d.author.is_empty() {
        d.author = m["authors"].as_array().and_then(|a| a.first()).map(|a| text(a, "name")).unwrap_or_default();
    }
    d.icon = ["thumbnailUrl", "url"].iter().map(|k| text(&m["logo"], k)).filter(|u| is_safe_url(u)).collect();
    d.gallery = m["screenshots"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| ["url", "thumbnailUrl"].iter().map(|k| text(g, k)).filter(|u| is_safe_url(u)).collect::<Vec<String>>())
        .filter(|urls| !urls.is_empty())
        .collect();
    let links = &m["links"];
    add_link(&mut d, "CurseForge", &text(links, "websiteUrl"));
    add_link(&mut d, "Código fuente", &text(links, "sourceUrl"));
    add_link(&mut d, "Wiki", &text(links, "wikiUrl"));
    add_link(&mut d, "Reportar problemas", &text(links, "issuesUrl"));
    if let Ok(desc) = serde_json::from_str::<Value>(description_json) {
        d.body = html_to_text(desc["data"].as_str().unwrap_or_default());
    }
    Ok(d)
}

/// Pide los detalles a internet (va en un hilo aparte).
pub fn fetch(project: &ContentProject, cf_key: &str) -> Result<ProjectDetails, String> {
    match project.source {
        ContentSource::Modrinth => {
            let json = Modrinth::new().api.get_project_json(&project.id).map_err(|e| e.to_string())?;
            parse_modrinth(&json, &project.author)
        }
        ContentSource::CurseForge => {
            let cf = CurseForge::new(cf_key)?;
            let id = project.id.parse::<i32>().map_err(|_| "Número de mod inválido.".to_string())?;
            let json = cf.api.get_mod_json(id).map_err(|e| e.to_string())?;
            // Sin descripción larga se usa el resumen.
            let description = cf.api.get_mod_description_json(id).unwrap_or_default();
            parse_curseforge(&json, &description, &project.author)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_los_detalles_de_modrinth_y_filtra_enlaces_raros() {
        let json = r##"{"title":"Sodium","description":"Rápido","body":"# Hola\n**mod**","downloads":42,"slug":"sodium","project_type":"mod","source_url":"https://github.com/x","icon_url":"https://cdn/a.webp","raw_icon_url":"https://cdn/a.png","gallery":[{"url":"https://cdn/g.webp","raw_url":"https://cdn/g.png"}],"wiki_url":"file:///etc/passwd","issues_url":null}"##;
        let d = parse_modrinth(json, "jelly").unwrap();
        assert_eq!((d.title.as_str(), d.author.as_str(), d.downloads), ("Sodium", "jelly", 42));
        assert!(d.body.starts_with("Hola"));
        assert_eq!((d.icon.len(), d.gallery.len(), d.icon[0].as_str()), (2, 1, "https://cdn/a.webp"));
        assert_eq!(d.links.iter().map(|l| l.label.as_str()).collect::<Vec<_>>(), vec!["Modrinth", "Código fuente"]);
    }

    #[test]
    fn lee_los_detalles_de_curseforge() {
        let m = r#"{"data":{"name":"Jade","summary":"Info","downloadCount":1.5e8,"authors":[{"name":"Snownee"}],"links":{"websiteUrl":"https://www.curseforge.com/x","wikiUrl":null}}}"#;
        let d = parse_curseforge(m, r#"{"data":"<p>Hola &amp; chau</p>"}"#, "").unwrap();
        assert_eq!((d.author.as_str(), d.downloads, d.body.trim()), ("Snownee", 150_000_000, "Hola & chau"));
        assert_eq!(d.links.len(), 1);
    }
}
