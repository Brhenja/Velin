use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

pub const FALLBACK_CODE: &str = "en";
pub const NAME_KEY: &str = "lang.name";

/// Idiomas cuyo alfabeto cubren las fuentes medievales (MedievalSharp / Cinzel). El resto usa la fuente normal.
static LATIN_SAFE: [&str; 6] = ["es", "en", "pt-BR", "de", "fr", "it"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageInfo {
    pub code: String,
    pub name: String,
}

pub fn needs_system_font(code: &str) -> bool {
    !LATIN_SAFE.iter().any(|c| c.eq_ignore_ascii_case(code))
}

/// Fuentes de Windows que sí tienen los caracteres de coreano, japonés y chino (se usa la primera instalada).
/// Vacío para el resto de los idiomas.
pub fn cjk_font_names(code: &str) -> &'static [&'static str] {
    let two = code.split('-').next().unwrap_or("").to_lowercase();
    match two.as_str() {
        "ko" => &["Malgun Gothic"],
        "ja" => &["Yu Gothic UI", "Meiryo UI", "MS UI Gothic"],
        "zh" => &["Microsoft YaHei UI", "Microsoft JhengHei UI", "SimSun"],
        _ => &[],
    }
}

/// ¿La interfaz propia de Velin 2.0 puede escribir este idioma? Coreano, japonés y chino necesitan una fuente del sistema de varios MB
/// (la que trae Velin no tiene esos caracteres); por ahora no están. El resto (latinos y cirílicos) sí.
pub fn can_render(code: &str) -> bool {
    cjk_font_names(code).is_empty()
}

/// Como `available`, pero sin los idiomas que la interfaz propia todavía no puede escribir (ver `can_render`).
pub fn available_for_ui(built_in: &Path, user: &Path) -> Vec<LanguageInfo> {
    available(built_in, user).into_iter().filter(|l| can_render(&l.code)).collect()
}

/// El idioma que realmente se usa: el pedido si está en la lista y se puede escribir; si no (por ejemplo un `settings.json` de la
/// versión en C# con japonés), el que corresponde según el sistema.
pub fn effective_code(wanted: &str, available_for_ui: &[LanguageInfo], culture_name: Option<&str>) -> String {
    match available_for_ui.iter().find(|l| l.code.eq_ignore_ascii_case(wanted.trim())) {
        Some(l) => l.code.clone(),
        None => detect(culture_name, available_for_ui),
    }
}

/// "es_AR.UTF-8" (el formato de `LANG` en Linux) -> "es-AR". `None` para "C", "POSIX" o vacío.
pub fn culture_from_env(value: &str) -> Option<String> {
    let base = value.trim().split(|c| c == '.' || c == '@').next().unwrap_or("");
    if base.is_empty() || base.eq_ignore_ascii_case("c") || base.eq_ignore_ascii_case("posix") {
        return None;
    }
    Some(base.replace('_', "-"))
}

/// Lista para el selector de idioma: español e inglés primero, después el resto por nombre.
/// `built_in` = Assets\Lang (los que trae Velin) y `user` = data\lang (los del usuario: agregan idiomas o pisan textos).
pub fn available(built_in: &Path, user: &Path) -> Vec<LanguageInfo> {
    let mut found: HashMap<String, LanguageInfo> = HashMap::new();
    for dir in [built_in, user] {
        for file in json_files(dir) {
            let code = match file.file_stem().and_then(|s| s.to_str()) {
                Some(c) => c.to_string(),
                None => continue,
            };
            if code.is_empty() || code.chars().count() > 16 {
                continue;
            }
            let strings = match read_file(&file) {
                Some(s) => s,
                None => continue,
            };
            let name = match strings.get(NAME_KEY) {
                Some(n) if !n.is_empty() => n.clone(),
                _ => code.clone(),
            };
            found.insert(code.to_lowercase(), LanguageInfo { code, name });
        }
    }
    let mut list: Vec<LanguageInfo> = found.into_values().collect();
    list.sort_by(|a, b| {
        rank(&a.code)
            .cmp(&rank(&b.code))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

fn rank(code: &str) -> u8 {
    if code == "es" {
        0
    } else if code == "en" {
        1
    } else {
        2
    }
}

/// Textos de un idioma: los de Assets\Lang y, encima, los de data\lang (si los hay). Vacío si el idioma no existe.
pub fn load_strings(code: &str, built_in: &Path, user: &Path) -> HashMap<String, String> {
    let mut result: HashMap<String, String> = HashMap::new();
    for dir in [built_in, user] {
        let file = dir.join(format!("{code}.json"));
        if !file.is_file() {
            continue;
        }
        if let Some(strings) = read_file(&file) {
            for (k, v) in strings {
                result.insert(k, v);
            }
        }
    }
    result
}

/// Elige un idioma disponible a partir del nombre de la cultura de Windows ("pt-PT" -> pt-BR, "zh-Hans-CN" -> zh-CN, "es-AR" -> es...).
/// Vacío o desconocido: inglés.
pub fn detect(culture_name: Option<&str>, available: &[LanguageInfo]) -> String {
    let pick = |code: &str| -> String {
        if available.iter().any(|a| a.code.eq_ignore_ascii_case(code)) {
            code.to_string()
        } else {
            String::new()
        }
    };

    let name = culture_name.unwrap_or("").trim().to_string();
    let two = name.split(|c| c == '-' || c == '_').next().unwrap_or("").to_lowercase();
    let mut chosen = match two.as_str() {
        "pt" => pick("pt-BR"),
        "zh" => pick("zh-CN"),
        _ => String::new(),
    };
    if chosen.is_empty() && !name.is_empty() {
        chosen = pick(&name);
    }
    if chosen.is_empty() && !two.is_empty() {
        chosen = pick(&two);
    }
    if chosen.is_empty() {
        FALLBACK_CODE.to_string()
    } else {
        chosen
    }
}

fn json_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<std::path::PathBuf> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("json")).unwrap_or(false))
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();
    files
}

/// Lee el JSON tolerando comas finales y comentarios; ignora los valores que no sean texto.
fn read_file(path: &Path) -> Option<HashMap<String, String>> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => serde_json::from_str(&relax_json(text)).ok()?,
    };
    let object = value.as_object()?;
    let mut map = HashMap::new();
    for (key, val) in object {
        if let Some(s) = val.as_str() {
            map.insert(key.clone(), s.to_string());
        }
    }
    Some(map)
}

/// Saca los comentarios (`//` y `/* */`) y las comas finales, para poder leer con un lector de JSON estricto.
fn relax_json(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Textos de la interfaz. Salen de los JSON de Assets\Lang (y data\lang); si a un idioma le falta un texto se usa el inglés,
/// y si tampoco está se muestra la clave.
#[derive(Debug, Clone)]
pub struct Localization {
    lang: String,
    current: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

impl Localization {
    pub fn load(code: Option<&str>, built_in: &Path, user: &Path) -> Localization {
        let wanted = code.map(|c| c.trim()).filter(|c| !c.is_empty()).unwrap_or("es").to_string();
        let fallback = load_strings(FALLBACK_CODE, built_in, user);

        let mut chosen = wanted.clone();
        let mut strings = if chosen == FALLBACK_CODE { fallback.clone() } else { load_strings(&chosen, built_in, user) };
        if strings.is_empty() && chosen != FALLBACK_CODE {
            // Idioma que no existe (por ejemplo se borró su archivo): se vuelve a español, o a inglés si tampoco está.
            chosen = "es".to_string();
            strings = load_strings("es", built_in, user);
            if strings.is_empty() {
                chosen = FALLBACK_CODE.to_string();
                strings = fallback.clone();
            }
        }
        Localization { lang: chosen, current: strings, fallback }
    }

    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// Alfabetos que las fuentes medievales no cubren (ruso, chino, japonés, coreano, turco, polaco...).
    pub fn uses_system_font(&self) -> bool {
        needs_system_font(&self.lang)
    }

    pub fn t(&self, key: &str) -> String {
        if let Some(v) = self.current.get(key) {
            return v.clone();
        }
        if let Some(v) = self.fallback.get(key) {
            return v.clone();
        }
        key.to_string()
    }

    /// Como `t`, reemplazando {0}, {1}... por los argumentos.
    pub fn tf(&self, key: &str, args: &[&str]) -> String {
        let mut text = self.t(key);
        for (i, arg) in args.iter().enumerate() {
            text = text.replace(&format!("{{{}}}", i), arg);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::{repo_assets, temp_dir};

    fn fixture() -> (std::path::PathBuf, std::path::PathBuf) {
        let root = temp_dir("langs");
        let built = root.join("built");
        let user = root.join("user");
        fs::create_dir_all(&built).unwrap();
        fs::create_dir_all(&user).unwrap();
        fs::write(built.join("es.json"), r#"{"lang.name":"Español","a":"uno","b":"dos"}"#).unwrap();
        fs::write(built.join("en.json"), r#"{"lang.name":"English","a":"one","b":"two"}"#).unwrap();
        fs::write(built.join("pt-BR.json"), r#"{"lang.name":"Português (Brasil)","a":"um", /* comentario */ "n":5,}"#).unwrap();
        fs::write(built.join("roto.json"), "{ esto no es json").unwrap();
        fs::write(user.join("xx.json"), r#"{"lang.name":"Klingon","a":"Qa"}"#).unwrap();
        fs::write(user.join("en.json"), r#"{"a":"ONE"}"#).unwrap();
        (built, user)
    }

    #[test]
    fn espanol_e_ingles_primero_y_se_ignoran_los_rotos() {
        let (built, user) = fixture();
        let langs = available(&built, &user);
        let codes: Vec<&str> = langs.iter().map(|l| l.code.as_str()).collect();
        assert_eq!(codes, vec!["es", "en", "xx", "pt-BR"]);
        assert_eq!(langs.iter().find(|l| l.code == "pt-BR").unwrap().name, "Português (Brasil)");
        assert_eq!(langs.iter().find(|l| l.code == "xx").unwrap().name, "Klingon");
    }

    #[test]
    fn data_lang_pisa_solo_los_textos_que_define() {
        let (built, user) = fixture();
        let en = load_strings("en", &built, &user);
        assert_eq!(en["a"], "ONE");
        assert_eq!(en["b"], "two");
    }

    #[test]
    fn tolera_comas_finales_y_comentarios_e_ignora_lo_que_no_es_texto() {
        let (built, user) = fixture();
        let pt = load_strings("pt-BR", &built, &user);
        assert_eq!(pt["a"], "um");
        assert!(!pt.contains_key("n"));
        assert!(load_strings("zz", &built, &user).is_empty());
    }

    #[test]
    fn fuente_normal_para_los_alfabetos_que_las_medievales_no_cubren() {
        assert!(!needs_system_font("es") && !needs_system_font("pt-BR") && !needs_system_font("en"));
        assert!(needs_system_font("ru") && needs_system_font("ja") && needs_system_font("pl") && needs_system_font("xx"));
    }

    #[test]
    fn fuente_propia_para_coreano_japones_y_chino() {
        assert_eq!(cjk_font_names("ko")[0], "Malgun Gothic");
        assert_eq!(cjk_font_names("ja")[0], "Yu Gothic UI");
        assert_eq!(cjk_font_names("zh-CN")[0], "Microsoft YaHei UI");
        assert!(cjk_font_names("es").is_empty() && cjk_font_names("ru").is_empty() && cjk_font_names("pt-BR").is_empty());
    }

    #[test]
    fn detecta_el_idioma_por_la_cultura() {
        let all: Vec<LanguageInfo> = ["es", "en", "pt-BR", "zh-CN", "de", "fr", "ko", "ja"]
            .iter()
            .map(|c| LanguageInfo { code: c.to_string(), name: c.to_string() })
            .collect();
        assert_eq!(detect(Some("es-AR"), &all), "es");
        assert_eq!(detect(Some("pt-PT"), &all), "pt-BR");
        assert_eq!(detect(Some("zh-Hans-CN"), &all), "zh-CN");
        assert_eq!(detect(Some("ko-KR"), &all), "ko");
        assert_eq!(detect(Some("de-AT"), &all), "de");
        assert_eq!(detect(Some("ja"), &all), "ja");
        assert_eq!(detect(Some(""), &all), "en");
        assert_eq!(detect(None, &all), "en");
        assert_eq!(detect(Some("xx-YY"), &all), "en");
        assert_eq!(detect(Some("fr_CA"), &all), "fr");
    }

    #[test]
    fn localization_cae_al_ingles_y_despues_a_la_clave() {
        let (built, user) = fixture();
        let loc = Localization::load(Some("pt-BR"), &built, &user);
        assert_eq!(loc.lang(), "pt-BR");
        assert_eq!(loc.t("a"), "um");
        assert_eq!(loc.t("b"), "two"); // falta en pt-BR: sale el inglés
        assert_eq!(loc.t("no-existe"), "no-existe");

        // Un idioma que no existe vuelve a español.
        let loc = Localization::load(Some("zz"), &built, &user);
        assert_eq!(loc.lang(), "es");
        assert_eq!(loc.t("a"), "uno");
    }

    #[test]
    fn localization_reemplaza_los_marcadores() {
        let root = temp_dir("loc-fmt");
        fs::write(root.join("es.json"), r#"{"saludo":"Hola {0}, tenés {1} mensajes"}"#).unwrap();
        let loc = Localization::load(Some("es"), &root, &root.join("no-user"));
        assert_eq!(loc.tf("saludo", &["Ana", "3"]), "Hola Ana, tenés 3 mensajes");
    }

    fn placeholders(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        let mut found = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '{' {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                if j > i + 1 && j < chars.len() && chars[j] == '}' {
                    found.push(chars[i..=j].iter().collect::<String>());
                    i = j;
                }
            }
            i += 1;
        }
        found.sort();
        found
    }

    /// Los 13 idiomas reales del repo tienen las mismas claves, los mismos {n} y los mismos saltos de línea que es.json.
    #[test]
    fn la_lista_de_la_interfaz_propia_no_tiene_los_idiomas_que_no_puede_escribir() {
        let built_in = repo_assets().join("Lang");
        let todos = available(&built_in, &temp_dir("lang-vacio"));
        let codigos = |lista: &[LanguageInfo]| lista.iter().map(|l| l.code.clone()).collect::<Vec<_>>();
        let todos_codigos = codigos(&todos);
        assert!(["ja", "ko", "zh-CN"].iter().all(|c| todos_codigos.iter().any(|t| t == c)), "{todos_codigos:?}");

        let ui = available_for_ui(&built_in, &temp_dir("lang-vacio2"));
        let ui_codigos = codigos(&ui);
        for fuera in ["ja", "ko", "zh-CN"] {
            assert!(!ui_codigos.iter().any(|c| c == fuera), "{fuera} no se puede escribir todavía");
        }
        for dentro in ["es", "en", "pt-BR", "de", "fr", "it", "pl", "tr", "ru", "uk"] {
            assert!(ui_codigos.iter().any(|c| c == dentro), "{dentro}");
        }
        assert_eq!(ui.len(), todos.len() - 3);
        // Español e inglés siguen primero.
        assert_eq!(&ui_codigos[..2], &["es".to_string(), "en".to_string()]);

        assert!(can_render("es") && can_render("ru") && can_render("pt-BR"));
        assert!(!can_render("ja") && !can_render("ko") && !can_render("zh-CN") && !can_render("zh"));
    }

    #[test]
    fn el_idioma_efectivo_cae_a_uno_que_se_puede_escribir() {
        let ui = available_for_ui(&repo_assets().join("Lang"), &temp_dir("lang-vacio3"));
        assert_eq!(effective_code("de", &ui, None), "de");
        assert_eq!(effective_code(" DE ", &ui, None), "de");
        // Un settings.json de la versión en C# con japonés: se usa el del sistema (acá, inglés) en vez de mostrar cuadraditos.
        let fallback = effective_code("ja", &ui, Some("en-US"));
        assert_eq!(fallback, "en");
        assert_eq!(effective_code("ja", &ui, Some("es-AR")), "es");
        assert!(can_render(&effective_code("ko", &ui, None)));
        assert!(can_render(&effective_code("", &ui, None)));
    }

    #[test]
    fn la_cultura_se_lee_del_formato_de_linux() {
        assert_eq!(culture_from_env("es_AR.UTF-8").as_deref(), Some("es-AR"));
        assert_eq!(culture_from_env("en_US").as_deref(), Some("en-US"));
        assert_eq!(culture_from_env("pt_BR.UTF-8@euro").as_deref(), Some("pt-BR"));
        assert_eq!(culture_from_env("de").as_deref(), Some("de"));
        assert_eq!(culture_from_env("C"), None);
        assert_eq!(culture_from_env("POSIX"), None);
        assert_eq!(culture_from_env("  "), None);
    }

    #[test]
    fn los_idiomas_reales_son_consistentes() {
        let dir = repo_assets().join("Lang");
        let es = read_file(&dir.join("es.json")).expect("es.json");
        assert!(es.len() > 100);
        let mut checked = 0;
        for file in json_files(&dir) {
            let name = file.file_name().unwrap().to_string_lossy().to_string();
            let strings = read_file(&file).unwrap_or_else(|| panic!("{name} no se puede leer"));
            for key in es.keys() {
                assert!(strings.contains_key(key), "{name}: falta la clave {key}");
            }
            for key in strings.keys() {
                assert!(es.contains_key(key), "{name}: sobra la clave {key}");
            }
            for (key, base) in &es {
                let text = &strings[key];
                assert!(!text.trim().is_empty(), "{name}: {key} está vacío");
                assert_eq!(placeholders(base), placeholders(text), "{name}: {key} cambia los marcadores");
                assert_eq!(base.matches('\n').count(), text.matches('\n').count(), "{name}: {key} cambia los saltos de línea");
            }
            checked += 1;
        }
        assert_eq!(checked, 13, "tienen que ser 13 idiomas");
    }
}
