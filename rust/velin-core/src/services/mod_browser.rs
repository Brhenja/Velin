//! Buscar mods en Modrinth o CurseForge con los filtros de la ventana de Mods (orden, categoría, versión, loader y página), y listar
//! las versiones de un mod para elegir una. Sin pantallas: la ventana pasa los datos y recibe los resultados.

use crate::models::content::{ContentProject, ContentSource, ContentType};
use crate::models::curseforge::CfFile;
use crate::models::instance::Instance;
use crate::models::modrinth::ModrinthVersion;
use crate::services::curseforge_api::{CLASS_DATAPACKS, CLASS_MODPACKS, CLASS_MODS, CLASS_RESOURCE_PACKS, CLASS_SHADERS};
use crate::services::mod_installer::{cf_loader_type, loader_name, CurseForge, Modrinth};

/// Cuántos resultados trae cada página.
pub const PAGE_SIZE: i32 = 30;

/// Los modos de orden, en el orden del desplegable.
pub const SORTS: [&str; 4] = ["relevance", "downloads", "newest", "updated"];

/// Los loaders del filtro: 0 es "cualquiera".
pub const LOADERS: [&str; 5] = ["", "fabric", "forge", "quilt", "neoforge"];

#[derive(Debug, Clone, PartialEq)]
pub struct SearchRequest {
    pub source: ContentSource,
    /// Qué se busca: mods, resource packs, shaders, datapacks o modpacks.
    pub kind: ContentType,
    pub query: String,
    /// Posición en `SORTS`.
    pub sort: usize,
    /// El identificador de la categoría ("" = todas).
    pub category: String,
    /// "" = cualquier versión de Minecraft.
    pub mc_version: String,
    /// Posición en `LOADERS`.
    pub loader: usize,
    pub page: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SearchPage {
    pub items: Vec<ContentProject>,
    pub total: i64,
}

/// Un pedido sin instancia (para los modpacks): los más descargados, de cualquier versión.
pub fn default_request_any(source: ContentSource, kind: ContentType) -> SearchRequest {
    SearchRequest { source, kind, query: String::new(), sort: 1, category: String::new(), mc_version: String::new(), loader: 0, page: 0 }
}

/// El filtro inicial de una instancia: su versión de Minecraft y su loader.
pub fn default_request(source: ContentSource, instance: &Instance) -> SearchRequest {
    let loader = loader_name(instance.loader).and_then(|l| LOADERS.iter().position(|x| *x == l)).unwrap_or(0);
    SearchRequest { source, kind: ContentType::Mod, query: String::new(), sort: 1, category: String::new(), mc_version: instance.mc_version.clone(), loader, page: 0 }
}

pub fn search(request: &SearchRequest, cf_key: &str) -> Result<SearchPage, String> {
    let offset = (request.page as i32) * PAGE_SIZE;
    let version = Some(request.mc_version.trim()).filter(|v| !v.is_empty());
    match request.source {
        ContentSource::Modrinth => {
            let loader = Some(LOADERS[request.loader.min(4)]).filter(|l| !l.is_empty() && request.kind == ContentType::Mod);
            let category = Some(request.category.as_str()).filter(|c| !c.is_empty());
            let sort = SORTS[request.sort.min(3)];
            let found = Modrinth::new().api.search_page(&request.query, modrinth_type(request.kind), version, loader, offset, PAGE_SIZE, sort, category).map_err(|e| format!("No se pudo buscar: {e}"))?;
            let items = found
                .hits
                .into_iter()
                .map(|h| ContentProject {
                    source: ContentSource::Modrinth,
                    url: format!("https://modrinth.com/mod/{}", if h.slug.is_empty() { &h.project_id } else { &h.slug }),
                    id: h.project_id,
                    title: h.title,
                    author: h.author,
                    description: h.description,
                    downloads: h.downloads,
                })
                .collect();
            Ok(SearchPage { items, total: i64::from(found.total_hits) })
        }
        ContentSource::CurseForge => {
            let cf = CurseForge::new(cf_key)?;
            let loader = match LOADERS[request.loader.min(4)] {
                _ if request.kind != ContentType::Mod => 0,
                "forge" => 1,
                "fabric" => 4,
                "quilt" => 5,
                "neoforge" => 6,
                _ => 0,
            };
            // Orden de CurseForge: 1 destacados, 6 descargas, 11 más nuevos, 3 actualizados.
            let sort = [1, 6, 11, 3][request.sort.min(3)];
            let category = request.category.parse::<i32>().unwrap_or(0);
            let (mods, total) = cf.api.search_page(curseforge_class(request.kind), &request.query, version, loader, offset, PAGE_SIZE, sort, category).map_err(|e| format!("No se pudo buscar: {e}"))?;
            let items: Vec<ContentProject> = mods
                .into_iter()
                .map(|m| ContentProject {
                    source: ContentSource::CurseForge,
                    id: m.id.to_string(),
                    title: m.name,
                    author: m.authors.first().map(|a| a.name.clone()).unwrap_or_default(),
                    description: m.summary,
                    downloads: m.download_count as i64,
                    url: m.links.map(|l| l.website_url).unwrap_or_default(),
                })
                .collect();
            Ok(SearchPage { total: corrected_total(i64::from(total), offset, &items), items })
        }
    }
}

/// El tipo de proyecto en Modrinth.
pub fn modrinth_type(kind: ContentType) -> &'static str {
    match kind {
        ContentType::Mod => "mod",
        ContentType::ModPack => "modpack",
        ContentType::ResourcePack => "resourcepack",
        ContentType::Shader => "shader",
        ContentType::DataPack => "datapack",
    }
}

/// La clase (classId) en CurseForge.
pub fn curseforge_class(kind: ContentType) -> i32 {
    match kind {
        ContentType::Mod => CLASS_MODS,
        ContentType::ModPack => CLASS_MODPACKS,
        ContentType::ResourcePack => CLASS_RESOURCE_PACKS,
        ContentType::Shader => CLASS_SHADERS,
        ContentType::DataPack => CLASS_DATAPACKS,
    }
}

/// Cuántas páginas hay para ese total de resultados (CurseForge no deja pasar de los primeros 10.000).
pub fn total_pages(total: i64) -> usize {
    let reachable = total.clamp(0, 10_000) as usize;
    reachable.div_ceil(PAGE_SIZE as usize).max(1)
}

/// CurseForge solo deja pedir hasta el resultado 10000; y si no informa bien el total, una página llena hace pensar que hay otra.
fn corrected_total(reported: i64, offset: i32, items: &[ContentProject]) -> i64 {
    let seen = i64::from(offset) + items.len() as i64;
    let mut total = reported.max(seen);
    if reported <= seen && items.len() == PAGE_SIZE as usize {
        total = seen + 1;
    }
    total.min(9_990)
}

/// Las categorías de mods de la fuente: (identificador, nombre para mostrar).
pub fn categories(source: ContentSource, kind: ContentType, cf_key: &str) -> Result<Vec<(String, String)>, String> {
    match source {
        ContentSource::Modrinth => {
            let text = Modrinth::new().api.get_categories_json().map_err(|e| e.to_string())?;
            let list: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let mut found: Vec<(String, String)> = list
                .iter()
                .filter(|c| c["project_type"] == modrinth_type(kind) && c["header"] == "categories")
                .filter_map(|c| c["name"].as_str())
                .map(|slug| (slug.to_string(), prettify(slug)))
                .collect();
            found.sort_by(|a, b| a.1.cmp(&b.1));
            Ok(found)
        }
        ContentSource::CurseForge => {
            let cf = CurseForge::new(cf_key)?;
            let class = curseforge_class(kind);
            let text = cf.api.get_categories_json(class).map_err(|e| e.to_string())?;
            let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let mut found: Vec<(String, String)> = value["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| c["classId"] == class && c["parentCategoryId"] == class && c["isClass"] != true)
                .filter_map(|c| Some((c["id"].as_i64()?.to_string(), c["name"].as_str()?.to_string())))
                .collect();
            found.sort_by(|a, b| a.1.cmp(&b.1));
            Ok(found)
        }
    }
}

/// "worldgen" -> "Worldgen", "game-mechanics" -> "Game mechanics".
fn prettify(slug: &str) -> String {
    let text = slug.replace('-', " ");
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// Una versión de un mod para elegir.
#[derive(Debug, Clone)]
pub enum VersionChoice {
    Modrinth(ModrinthVersion),
    CurseForge(CfFile),
}

impl VersionChoice {
    /// "1.2.3 · 1.21.1 · fabric · 2024-05-01".
    pub fn label(&self) -> String {
        match self {
            VersionChoice::Modrinth(v) => {
                let name = if v.version_number.is_empty() { &v.name } else { &v.version_number };
                format!("{name}  ·  {}  ·  {}  ·  {}", v.game_versions.first().map_or("", |g| g.as_str()), v.loaders.join("/"), v.date_published.get(..10).unwrap_or(""))
            }
            VersionChoice::CurseForge(f) => format!("{}  ·  {}  ·  {}", f.display_name, f.game_versions.iter().find(|g| g.starts_with(|c: char| c.is_ascii_digit())).map_or("", |g| g.as_str()), f.file_date.get(..10).unwrap_or("")),
        }
    }
}

/// Las versiones de un modpack (todas: cada una trae su propia versión de Minecraft), las más nuevas primero.
pub fn pack_versions(source: ContentSource, project_id: &str, cf_key: &str) -> Result<Vec<VersionChoice>, String> {
    match source {
        ContentSource::Modrinth => {
            let found = Modrinth::new().api.get_project_versions(project_id, None).map_err(|e| e.to_string())?;
            Ok(found.into_iter().filter(|v| v.files.iter().any(|f| f.filename.ends_with(".mrpack"))).map(VersionChoice::Modrinth).collect())
        }
        ContentSource::CurseForge => {
            let id = project_id.parse::<i32>().map_err(|_| "Número de modpack inválido.".to_string())?;
            let mut files = CurseForge::new(cf_key)?.api.get_files(id, None, 0).map_err(|e| e.to_string())?;
            files.sort_by(|a, b| b.file_date.cmp(&a.file_date));
            Ok(files.into_iter().map(VersionChoice::CurseForge).collect())
        }
    }
}

/// Las versiones del mod para la versión de Minecraft y el loader de la instancia (las más nuevas primero).
pub fn versions(source: ContentSource, project_id: &str, instance: &Instance, cf_key: &str) -> Result<Vec<VersionChoice>, String> {
    match source {
        ContentSource::Modrinth => {
            let loader = loader_name(instance.loader).ok_or("Esta instancia no admite mods.")?;
            let found = Modrinth::new().api.get_versions(project_id, &instance.mc_version, loader).map_err(|e| e.to_string())?;
            Ok(found.into_iter().map(VersionChoice::Modrinth).collect())
        }
        ContentSource::CurseForge => {
            let loader = cf_loader_type(instance.loader).ok_or("Esta instancia no admite mods.")?;
            let id = project_id.parse::<i32>().map_err(|_| "Número de mod inválido.".to_string())?;
            let mut files = CurseForge::new(cf_key)?.api.get_files(id, Some(&instance.mc_version), loader).map_err(|e| e.to_string())?;
            files.retain(|f| f.file_name.to_ascii_lowercase().ends_with(".jar"));
            files.sort_by(|a, b| b.file_date.cmp(&a.file_date));
            Ok(files.into_iter().map(VersionChoice::CurseForge).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::instance::ModLoader;

    #[test]
    fn el_total_de_curseforge_se_corrige() {
        let page = |n: usize| (0..n).map(|i| ContentProject { source: ContentSource::CurseForge, id: i.to_string(), title: String::new(), author: String::new(), description: String::new(), downloads: 0, url: String::new() }).collect::<Vec<_>>();
        assert_eq!(corrected_total(500, 0, &page(30)), 500);
        // No informó el total pero la página vino llena: hay otra.
        assert_eq!(corrected_total(0, 0, &page(30)), 31);
        assert_eq!(corrected_total(0, 30, &page(12)), 42);
        assert_eq!(corrected_total(2_000_000, 0, &page(30)), 9_990);
    }

    #[test]
    fn paginas_de_resultados() {
        assert_eq!((total_pages(0), total_pages(30), total_pages(31), total_pages(95)), (1, 1, 2, 4));
        assert_eq!(total_pages(50_000), 334);
    }

    #[test]
    fn el_filtro_inicial_sale_de_la_instancia() {
        let instance = Instance { mc_version: "1.21.1".into(), loader: ModLoader::NeoForge, ..Instance::default() };
        let r = default_request(ContentSource::Modrinth, &instance);
        assert_eq!((r.mc_version.as_str(), LOADERS[r.loader], r.page), ("1.21.1", "neoforge", 0));
        assert_eq!(prettify("game-mechanics"), "Game mechanics");
    }
}
