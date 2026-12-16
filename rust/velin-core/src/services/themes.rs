use std::fs;
use std::path::Path;

use super::paths::Paths;
use crate::models::ThemeDefinition;

/// Los temas (incluidos los de fábrica, Velin y Flash) son simples archivos `.json`: los de fábrica viven en `Assets\Themes`
/// y cualquiera puede agregar los suyos en `data\themes`.
pub fn load_all(paths: &Paths) -> Vec<ThemeDefinition> {
    let mut result: Vec<ThemeDefinition> = Vec::new();
    load_from(&paths.built_in_themes_dir(), &mut result);
    load_from(&paths.user_themes_dir(), &mut result);
    if result.is_empty() {
        result.push(ThemeDefinition::default()); // red de seguridad
    }
    result
}

fn load_from(dir: &Path, into: &mut Vec<ThemeDefinition>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("json")).unwrap_or(false))
        .collect();
    files.sort();

    for file in files {
        let text = match fs::read_to_string(&file) {
            Ok(t) => t,
            Err(_) => continue,
        };
        // Un archivo de tema inválido se ignora sin romper nada.
        if let Ok(def) = serde_json::from_str::<ThemeDefinition>(text.trim_start_matches('\u{feff}')) {
            if !def.name.trim().is_empty() && !into.iter().any(|t| t.name == def.name) {
                into.push(def);
            }
        }
    }
}

/// El tema con ese nombre; si no está, el primero que tenga "Velin" en el nombre; si tampoco, el primero.
pub fn find_by_name(paths: &Paths, name: &str) -> ThemeDefinition {
    let all = load_all(paths);
    if let Some(t) = all.iter().find(|t| t.name == name) {
        return t.clone();
    }
    if let Some(t) = all.iter().find(|t| t.name.to_lowercase().contains("velin")) {
        return t.clone();
    }
    all[0].clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::theme::parse_hex_color;
    use crate::services::test_util::{repo_assets, temp_dir};

    #[test]
    fn carga_los_temas_reales_del_repo() {
        let paths = Paths::new(temp_dir("themes-reales"));
        let themes_dir = paths.built_in_themes_dir();
        fs::create_dir_all(&themes_dir).unwrap();
        for entry in fs::read_dir(repo_assets().join("Themes")).unwrap() {
            let path = entry.unwrap().path();
            fs::copy(&path, themes_dir.join(path.file_name().unwrap())).unwrap();
        }
        let all = load_all(&paths);
        assert_eq!(all.len(), 5);
        let names: Vec<&str> = all.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"Black & White (oscuro)") && names.contains(&"Flash (arcade)") && names.contains(&"Future (moderno)"));

        // Todos los colores de todos los temas son "#RRGGBB" válidos.
        for t in &all {
            for color in [&t.bg_dark, &t.bg_light, &t.control_bg, &t.control_text, &t.input_bg, &t.input_text, &t.accent,
                &t.button_text_on_accent, &t.title_bar_bg, &t.title_bar_text, &t.progress_bar_color,
                &t.button_gradient_top, &t.button_gradient_bottom] {
                assert!(parse_hex_color(color).is_some(), "{}: color inválido {}", t.name, color);
            }
        }
        // Los temas de B&W no usan la fuente medieval.
        assert!(!all.iter().find(|t| t.name == "Black & White (oscuro)").unwrap().use_medieval_font);
    }

    #[test]
    fn sin_temas_hay_uno_de_seguridad() {
        let paths = Paths::new(temp_dir("themes-vacio"));
        let all = load_all(&paths);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0], ThemeDefinition::default());
    }

    #[test]
    fn los_temas_del_usuario_se_suman_y_los_rotos_se_ignoran() {
        let paths = Paths::new(temp_dir("themes-usuario"));
        fs::create_dir_all(paths.user_themes_dir()).unwrap();
        fs::write(paths.user_themes_dir().join("mio.json"), r##"{"Name":"Mío","Accent":"#FF0000"}"##).unwrap();
        fs::write(paths.user_themes_dir().join("roto.json"), "{ no es json").unwrap();
        fs::write(paths.user_themes_dir().join("sin-nombre.json"), r#"{"Name":"  "}"#).unwrap();
        let all = load_all(&paths);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Mío");
        assert_eq!(all[0].accent, "#FF0000");
        assert_eq!(all[0].bg_dark, "#3B2714"); // lo que falta toma el valor por defecto
    }

    #[test]
    fn busca_por_nombre_y_si_no_esta_usa_el_de_velin() {
        let paths = Paths::new(temp_dir("themes-buscar"));
        fs::create_dir_all(paths.user_themes_dir()).unwrap();
        fs::write(paths.user_themes_dir().join("a.json"), r#"{"Name":"Otro"}"#).unwrap();
        fs::write(paths.user_themes_dir().join("b.json"), r#"{"Name":"Velin (medieval)"}"#).unwrap();
        assert_eq!(find_by_name(&paths, "Otro").name, "Otro");
        assert_eq!(find_by_name(&paths, "No existe").name, "Velin (medieval)");
    }

    #[test]
    fn colores_hexadecimales() {
        assert_eq!(parse_hex_color("#3B2714"), Some([0x3B, 0x27, 0x14]));
        assert_eq!(parse_hex_color(" ffffff "), Some([255, 255, 255]));
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);
        assert_eq!(parse_hex_color(""), None);
    }
}
