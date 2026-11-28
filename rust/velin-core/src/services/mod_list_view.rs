use std::cmp::Ordering;

/// Filtro y orden de la lista de mods instalados (sin pantallas, para poder probarlo).
pub const AZ: &str = "az";
pub const RECENT: &str = "recent";
pub const OLDEST: &str = "oldest";
pub const ENABLED_FIRST: &str = "enabled";
pub const DISABLED_FIRST: &str = "disabled";

/// Mismo orden que el desplegable de la ventana de mods.
pub static MODES: [&str; 5] = [AZ, RECENT, OLDEST, ENABLED_FIRST, DISABLED_FIRST];

pub fn normalize(mode: Option<&str>) -> &'static str {
    let trimmed = mode.unwrap_or("").trim();
    MODES.iter().copied().find(|m| m.eq_ignore_ascii_case(trimmed)).unwrap_or(AZ)
}

fn fold_char(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'é' | 'è' | 'ë' | 'ê' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'í' | 'ì' | 'ï' | 'î' | 'ī' | 'į' | 'ı' => 'i',
        'ł' | 'ĺ' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ø' | 'ō' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'š' | 'ş' => 's',
        'ť' | 'ţ' => 't',
        'ú' | 'ù' | 'ü' | 'û' | 'ū' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// Minúsculas y sin tildes (para comparar sin importar mayúsculas ni acentos).
fn fold(text: &str) -> String {
    text.chars().flat_map(|c| c.to_lowercase()).map(fold_char).collect()
}

/// Cada palabra de la búsqueda tiene que aparecer en alguno de los textos (sin importar mayúsculas ni tildes).
pub fn matches(query: Option<&str>, texts: &[&str]) -> bool {
    let words: Vec<String> = query.unwrap_or("").split_whitespace().map(fold).collect();
    if words.is_empty() {
        return true;
    }
    let folded: Vec<String> = texts.iter().map(|t| fold(t)).collect();
    words.iter().all(|w| folded.iter().any(|t| t.contains(w.as_str())))
}

fn compare_names(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

/// Ordena según el modo. `date` es cualquier número que crezca con el tiempo (por ejemplo, segundos desde 1970).
pub fn sort<T>(
    items: Vec<T>,
    mode: Option<&str>,
    name: impl Fn(&T) -> String,
    date: impl Fn(&T) -> i64,
    disabled: impl Fn(&T) -> bool,
) -> Vec<T> {
    let mut items = items;
    let mode = normalize(mode);
    if mode == RECENT {
        items.sort_by(|a, b| date(b).cmp(&date(a)).then_with(|| compare_names(&name(a), &name(b))));
    } else if mode == OLDEST {
        items.sort_by(|a, b| date(a).cmp(&date(b)).then_with(|| compare_names(&name(a), &name(b))));
    } else if mode == ENABLED_FIRST {
        items.sort_by(|a, b| disabled(a).cmp(&disabled(b)).then_with(|| compare_names(&name(a), &name(b))));
    } else if mode == DISABLED_FIRST {
        items.sort_by(|a, b| disabled(b).cmp(&disabled(a)).then_with(|| compare_names(&name(a), &name(b))));
    } else {
        items.sort_by(|a, b| compare_names(&name(a), &name(b)));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modos_validos_y_predeterminado() {
        assert_eq!(normalize(None), "az");
        assert_eq!(normalize(Some("RECENT")), "recent");
        assert_eq!(normalize(Some(" oldest ")), "oldest");
        assert_eq!(normalize(Some("otra")), "az");
        assert_eq!(MODES.len(), 5);
    }

    #[test]
    fn busqueda_vacia_muestra_todo() {
        assert!(matches(Some(""), &["Sodium"]) && matches(None, &["Sodium"]) && matches(Some("  "), &["Sodium"]));
    }

    #[test]
    fn busca_sin_importar_mayusculas_con_varias_palabras_en_nombre_o_archivo() {
        assert!(matches(Some("SODIUM"), &["Sodium", "sodium-fabric.jar"]));
        assert!(matches(Some("fabric sod"), &["Sodium", "sodium-fabric.jar"]));
        assert!(!matches(Some("lithium"), &["Sodium", "sodium-fabric.jar"]));
    }

    #[test]
    fn ignora_las_tildes() {
        assert!(matches(Some("cafe"), &["Café Mod"]));
        assert!(matches(Some("Café"), &["cafe-mod.jar"]));
    }

    fn mods() -> Vec<(&'static str, i64, bool)> {
        vec![("Sodium", 10, false), ("Lithium", 50, true), ("Iris", 20, false), ("Fabric API", 50, true)]
    }

    fn order(mode: &str) -> Vec<&'static str> {
        sort(mods(), Some(mode), |m| m.0.to_string(), |m| m.1, |m| m.2).into_iter().map(|m| m.0).collect()
    }

    #[test]
    fn los_cinco_ordenes() {
        assert_eq!(order("az"), vec!["Fabric API", "Iris", "Lithium", "Sodium"]);
        assert_eq!(order("recent"), vec!["Fabric API", "Lithium", "Iris", "Sodium"]);
        assert_eq!(order("oldest"), vec!["Sodium", "Iris", "Fabric API", "Lithium"]);
        assert_eq!(order("enabled"), vec!["Iris", "Sodium", "Fabric API", "Lithium"]);
        assert_eq!(order("disabled"), vec!["Fabric API", "Lithium", "Iris", "Sodium"]);
    }
}
