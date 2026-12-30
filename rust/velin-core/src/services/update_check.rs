//! Mirar si salió una versión nueva de Velin en GitHub. Solo avisa y ofrece abrir la página de la descarga (todavía no hay instalador
//! de Velin 2.0, así que no se instala sola).

use serde_json::Value;

use crate::services::app_info;
use crate::services::http::HttpClient;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVersion {
    /// Sin la "v": "2.1.0".
    pub version: String,
    /// La página de esa versión (siempre dentro del repositorio de Velin).
    pub page_url: String,
}

/// ("v2.0.1-beta") -> ([2, 0, 1], es una versión de prueba). `None` si no empieza con números.
fn parse(text: &str) -> Option<([u32; 3], bool)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let (numbers, suffix) = text.split_once('-').map_or((text, false), |(n, _)| (n, true));
    let mut parts = numbers.split('.').map(|p| p.parse::<u32>().ok());
    let major = parts.next()??;
    let minor = parts.next()??;
    Some(([major, minor, parts.next().flatten().unwrap_or(0)], suffix))
}

/// ¿`latest` es más nueva que `current`? Con los mismos números, la final le gana a la de prueba ("2.0.0" > "2.0.0-dev").
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse(latest), parse(current)) {
        (Some((l, l_pre)), Some((c, c_pre))) => l > c || (l == c && c_pre && !l_pre),
        _ => false,
    }
}

/// Lee la respuesta de `releases/latest`; devuelve algo solo si es más nueva que `current`.
pub fn parse_release(json: &str, current: &str) -> Result<Option<NewVersion>, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let tag = root["tag_name"].as_str().ok_or("GitHub no informó ninguna versión.")?;
    if !is_newer(tag, current) {
        return Ok(None);
    }
    let ours = format!("{}/releases/", app_info::REPO_URL);
    let page_url = root["html_url"].as_str().filter(|u| u.starts_with(&ours)).map_or_else(|| format!("{ours}latest"), str::to_string);
    Ok(Some(NewVersion { version: tag.trim_start_matches(['v', 'V']).to_string(), page_url }))
}

/// Pregunta a GitHub (va en un hilo aparte).
pub fn check(client: &HttpClient) -> Result<Option<NewVersion>, String> {
    let repo = app_info::REPO_URL.trim_start_matches("https://github.com/");
    let json = client.get_string(&format!("https://api.github.com/repos/{repo}/releases/latest"), &[("Accept", "application/vnd.github+json")]).map_err(|e| e.to_string())?;
    parse_release(&json, app_info::VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_versiones() {
        assert!(is_newer("v2.0.0", "2.0.0-dev") && is_newer("v2.1", "2.0.9") && is_newer("10.0.0", "9.9.9"));
        for (latest, current) in [("v1.4.0", "2.0.0-dev"), ("v2.0.0", "2.0.0"), ("v2.0.0-beta", "2.0.0"), ("nada", "2.0.0")] {
            assert!(!is_newer(latest, current), "{latest} {current}");
        }
    }

    #[test]
    fn solo_avisa_si_es_mas_nueva_y_con_un_enlace_del_repo() {
        assert_eq!(parse_release(r#"{"tag_name":"v1.4.0"}"#, "2.0.0").unwrap(), None);
        let new = parse_release(r#"{"tag_name":"v2.1.0","html_url":"https://evil.example/x"}"#, "2.0.0").unwrap().unwrap();
        assert_eq!((new.version.as_str(), new.page_url.as_str()), ("2.1.0", "https://github.com/Brhenja/Velin/releases/latest"));
        assert!(parse_release("{}", "2.0.0").is_err());
    }
}
