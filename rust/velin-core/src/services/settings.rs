use std::fs;
use std::io;

use super::atomic_file;
use super::paths::Paths;
use crate::models::AppSettings;

/// false la primera vez que se abre Velin (todavía no existe `settings.json`): se muestra el asistente de primer inicio.
pub fn exists(paths: &Paths) -> bool {
    paths.settings_file().exists()
}

/// Cómo salió la lectura de `settings.json` (para poder mostrarlo en pantalla cuando algo no anda).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadSource {
    /// No existe: valores por defecto.
    Missing,
    /// Se leyó sin problemas.
    Ok,
    /// Se leyó, pero algún campo no se entendió (el texto explica cuál fue el problema) y quedó con su valor por defecto.
    Lenient(String),
    /// No se pudo leer: valores por defecto (el texto explica por qué).
    Unreadable(String),
}

impl LoadSource {
    /// Un texto corto para mostrar.
    pub fn describe(&self) -> String {
        match self {
            LoadSource::Missing => "no existe settings.json: valores por defecto".to_string(),
            LoadSource::Ok => "settings.json leído".to_string(),
            LoadSource::Lenient(why) => format!("settings.json leído con avisos: {why}"),
            LoadSource::Unreadable(why) => format!("settings.json ilegible: {why}"),
        }
    }
}

/// Lee `settings.json` y cuenta cómo salió. Si algún campo no se entiende (por ejemplo un `null` donde va un texto), se conserva
/// todo lo demás en vez de tirar el archivo entero. Las claves desconocidas se ignoran.
pub fn load_report(paths: &Paths) -> (AppSettings, LoadSource) {
    let _ = paths.ensure_all();
    let text = match fs::read_to_string(paths.settings_file()) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (AppSettings::default(), LoadSource::Missing),
        Err(e) => return (AppSettings::default(), LoadSource::Unreadable(e.to_string())),
    };
    match serde_json::from_str::<AppSettings>(text.trim_start_matches('\u{feff}')) {
        Ok(settings) => (settings, LoadSource::Ok),
        Err(strict_error) => match AppSettings::from_json_lenient(&text) {
            Ok(settings) => (settings, LoadSource::Lenient(strict_error.to_string())),
            Err(why) => (AppSettings::default(), LoadSource::Unreadable(why)),
        },
    }
}

pub fn load(paths: &Paths) -> AppSettings {
    load_report(paths).0
}

pub fn save(paths: &Paths, settings: &AppSettings) -> io::Result<()> {
    paths.ensure_all()?;
    let json = serde_json::to_string_pretty(settings).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    atomic_file::write_all_text(&paths.settings_file(), &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    #[test]
    fn sin_archivo_son_los_valores_por_defecto() {
        let paths = Paths::new(temp_dir("settings-vacio"));
        assert!(!exists(&paths));
        let s = load(&paths);
        assert_eq!(s, AppSettings::default());
        assert_eq!(s.ui_style, "new");
        assert_eq!(s.mods_sort, "az");
        assert_eq!(s.default_ram_mb, 2048);
    }

    #[test]
    fn guardar_y_leer_de_vuelta() {
        let paths = Paths::new(temp_dir("settings-ida-vuelta"));
        let mut s = AppSettings::default();
        s.language = "en".into();
        s.ui_font = "Medieval".into();
        s.ui_style = "legacy".into();
        s.default_ram_mb = 4096;
        s.use_windows_file_manager = true;
        save(&paths, &s).unwrap();
        assert!(exists(&paths));
        assert_eq!(load(&paths), s);
    }

    #[test]
    fn usa_las_mismas_claves_que_c_sharp() {
        let paths = Paths::new(temp_dir("settings-claves"));
        save(&paths, &AppSettings::default()).unwrap();
        let text = fs::read_to_string(paths.settings_file()).unwrap();
        for key in ["\"Language\"", "\"DefaultRamMB\"", "\"ThemeName\"", "\"UiStyle\"", "\"UseWindowsFileManager\"", "\"CurseForgeApiKey\"", "\"LastUpdateCheckUtc\""] {
            assert!(text.contains(key), "falta la clave {key}");
        }
    }

    #[test]
    fn lee_un_settings_de_la_version_en_c_sharp_con_claves_viejas() {
        let paths = Paths::new(temp_dir("settings-viejo"));
        paths.ensure_all().unwrap();
        // Lo que escribe .NET: con BOM, claves de la música (ya no existen) y una fecha con fracción.
        let json = "\u{feff}{\n  \"Language\": \"pt-BR\",\n  \"MusicEnabled\": true,\n  \"MusicVolume\": 40,\n  \"DefaultRamMB\": 3072,\n  \"LastUpdateCheckUtc\": \"2026-11-27T12:00:00.1234567Z\",\n  \"ShowSplash\": false\n}";
        fs::write(paths.settings_file(), json).unwrap();
        let s = load(&paths);
        assert_eq!(s.language, "pt-BR");
        assert_eq!(s.default_ram_mb, 3072);
        assert!(!s.show_splash);
        assert_eq!(s.last_update_check_utc, "2026-11-27T12:00:00.1234567Z");
        assert_eq!(s.ui_style, "new"); // lo que falta toma el valor por defecto
    }

    #[test]
    fn un_archivo_roto_vuelve_a_los_valores_por_defecto() {
        let paths = Paths::new(temp_dir("settings-roto"));
        paths.ensure_all().unwrap();
        fs::write(paths.settings_file(), "{ esto no es json").unwrap();
        assert_eq!(load(&paths), AppSettings::default());
        assert!(matches!(load_report(&paths).1, LoadSource::Unreadable(_)));
    }

    #[test]
    fn el_informe_dice_si_falta_si_se_leyo_bien_o_con_avisos() {
        let paths = Paths::new(temp_dir("settings-informe"));
        assert_eq!(load_report(&paths).1, LoadSource::Missing);

        save(&paths, &AppSettings::default()).unwrap();
        assert_eq!(load_report(&paths).1, LoadSource::Ok);

        // Un campo con el tipo equivocado: se conserva el resto y se avisa.
        fs::write(paths.settings_file(), r#"{ "Language": "en", "DefaultUsername": null, "ShowSplash": false }"#).unwrap();
        let (s, source) = load_report(&paths);
        assert!(matches!(source, LoadSource::Lenient(_)), "{source:?}");
        assert_eq!(s.language, "en");
        assert!(!s.show_splash);
        assert_eq!(s.default_username, "Player");
        assert!(source.describe().contains("con avisos"));
    }
}
