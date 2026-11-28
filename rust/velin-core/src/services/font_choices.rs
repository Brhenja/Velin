/// Fuentes de texto que se pueden elegir en Ajustes. Lista corta y segura: las ventanas tienen tamaño fijo, así que se
/// evitan las muy anchas (Verdana, Georgia).
pub static SAFE: [&str; 7] = ["Segoe UI", "Calibri", "Arial", "Tahoma", "Trebuchet MS", "Cambria", "Consolas"];

/// Opción especial: la fuente medieval propia de Velin, aunque el tema no la use.
pub const MEDIEVAL: &str = "Medieval";

/// Devuelve el nombre canónico (de la lista o "Medieval"), o "" (la predeterminada) si no es una de las permitidas.
pub fn normalize(name: Option<&str>) -> String {
    let trimmed = name.unwrap_or("").trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.eq_ignore_ascii_case(MEDIEVAL) {
        return MEDIEVAL.to_string();
    }
    SAFE.iter()
        .find(|f| f.eq_ignore_ascii_case(trimmed))
        .map(|f| f.to_string())
        .unwrap_or_default()
}

/// Estilos de la ventana principal.
pub const UI_STYLE_LEGACY: &str = "legacy";
pub const UI_STYLE_NEW: &str = "new";

/// Lo desconocido es el estilo nuevo.
pub fn normalize_ui_style(value: Option<&str>) -> &'static str {
    if value.map(|v| v.trim().eq_ignore_ascii_case(UI_STYLE_LEGACY)).unwrap_or(false) {
        UI_STYLE_LEGACY
    } else {
        UI_STYLE_NEW
    }
}

pub fn is_new_style(value: Option<&str>) -> bool {
    normalize_ui_style(value) == UI_STYLE_NEW
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vacio_o_nulo_es_la_predeterminada() {
        assert_eq!(normalize(None), "");
        assert_eq!(normalize(Some("")), "");
        assert_eq!(normalize(Some("   ")), "");
    }

    #[test]
    fn acepta_las_seguras_con_nombre_canonico() {
        assert_eq!(normalize(Some("segoe ui")), "Segoe UI");
        assert_eq!(normalize(Some("  Calibri ")), "Calibri");
        assert_eq!(normalize(Some("CONSOLAS")), "Consolas");
    }

    #[test]
    fn acepta_la_opcion_medieval() {
        assert_eq!(normalize(Some("medieval")), "Medieval");
        assert_eq!(normalize(Some(" MEDIEVAL ")), MEDIEVAL);
    }

    #[test]
    fn descarta_lo_que_no_esta_en_la_lista() {
        assert_eq!(normalize(Some("Verdana")), "");
        assert_eq!(normalize(Some("Comic Sans MS")), "");
        assert_eq!(normalize(Some("MedievalSharp")), "");
    }

    #[test]
    fn la_lista_segura_no_tiene_repetidas_ni_las_muy_anchas() {
        assert_eq!(SAFE.len(), 7);
        assert!(!SAFE.contains(&"Verdana") && !SAFE.contains(&"Georgia"));
    }

    #[test]
    fn estilo_de_interfaz() {
        assert_eq!(normalize_ui_style(None), "new");
        assert_eq!(normalize_ui_style(Some("")), "new");
        assert_eq!(normalize_ui_style(Some("otra cosa")), "new");
        assert_eq!(normalize_ui_style(Some(" LEGACY ")), "legacy");
        assert!(is_new_style(None) && is_new_style(Some("new")) && !is_new_style(Some("legacy")));
    }
}
