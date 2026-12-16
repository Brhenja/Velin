use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `data\settings.json`. Los nombres de las claves son los de C# (PascalCase), y las que no existen se ignoran
/// (por ejemplo las de la música de fondo, que se sacó en la 1.4.0).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub language: String,
    pub default_username: String,
    #[serde(rename = "DefaultRamMB")]
    pub default_ram_mb: i32,
    pub theme_name: String,
    /// Fuente de texto de la interfaz. Vacío = la predeterminada. "Medieval" = la propia de Velin.
    pub ui_font: String,
    /// Estilo de la ventana principal: "new" o "legacy".
    pub ui_style: String,
    pub use_windows_file_manager: bool,
    pub proxy_host: String,
    pub proxy_port: i32,
    pub click_sound_enabled: bool,
    pub backup_worlds_enabled: bool,
    pub show_splash: bool,
    /// Orden de la lista de instancias: "name", "lastPlayed" o "playTime".
    pub instance_sort: String,
    /// Orden de la lista de mods instalados: az, recent, oldest, enabled, disabled.
    pub mods_sort: String,
    pub curse_forge_api_key: String,
    pub microsoft_client_id: String,
    pub default_account_id: String,
    pub keep_launcher_open: bool,
    pub group_filter: String,

    // --- Novedades 1.1.0 ---
    pub graal_vm_enabled: bool,
    pub semeru_enabled: bool,
    pub use_optimized_flags: bool,
    pub global_jvm_args: String,
    /// Prioridad del proceso del juego: "normal" (por defecto), "above" o "high". Solo la usa Velin 2.0 (en Windows).
    pub game_priority: String,
    /// Sonido del clic: "" = el que trae Velin; si no, la ruta de un .wav elegido por el usuario. Solo lo usa Velin 2.0.
    pub click_sound_path: String,
    /// Volumen del clic, de 0 a 100. Solo lo usa Velin 2.0.
    pub click_volume: i32,
    /// Animaciones suaves de la interfaz (fundidos, cambios de color). Solo lo usa Velin 2.0.
    pub animations: bool,
    pub default_content_source: String,

    // --- Novedades 1.2.0 ---
    pub check_updates_on_start: bool,
    /// Fecha ISO tal como la guarda C# (por ejemplo "0001-01-01T00:00:00"). Se conserva como texto: así no hace falta una librería de fechas.
    pub last_update_check_utc: String,
    pub skipped_update_version: String,
    pub confirm_delete: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            language: "es".into(),
            default_username: "Player".into(),
            default_ram_mb: 2048,
            theme_name: "Velin (medieval)".into(),
            ui_font: String::new(),
            ui_style: "new".into(),
            use_windows_file_manager: false,
            proxy_host: String::new(),
            proxy_port: 0,
            click_sound_enabled: true,
            backup_worlds_enabled: false,
            show_splash: true,
            instance_sort: "name".into(),
            mods_sort: "az".into(),
            curse_forge_api_key: String::new(),
            microsoft_client_id: String::new(),
            default_account_id: String::new(),
            game_priority: "normal".into(),
            click_sound_path: String::new(),
            click_volume: 80,
            animations: true,
            keep_launcher_open: false,
            group_filter: String::new(),
            graal_vm_enabled: false,
            semeru_enabled: false,
            use_optimized_flags: true,
            global_jvm_args: String::new(),
            default_content_source: "modrinth".into(),
            check_updates_on_start: true,
            last_update_check_utc: "0001-01-01T00:00:00".into(),
            skipped_update_version: String::new(),
            confirm_delete: true,
        }
    }
}

impl AppSettings {
    /// Lee un `settings.json` campo por campo y sin quejarse: lo que falta, tiene otro tipo (por ejemplo un `null` donde va un texto)
    /// o no se entiende toma el valor por defecto, y el resto se conserva. Las claves se buscan sin importar mayúsculas.
    /// Solo da error si el texto ni siquiera es un objeto JSON.
    pub fn from_json_lenient(text: &str) -> Result<AppSettings, String> {
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let object = value.as_object().ok_or_else(|| "el archivo no es un objeto JSON".to_string())?;
        let fields: HashMap<String, &Value> = object.iter().map(|(k, v)| (k.to_lowercase(), v)).collect();

        let mut s = AppSettings::default();
        let text = |key: &str, target: &mut String| {
            if let Some(Value::String(v)) = fields.get(&key.to_lowercase()) {
                *target = v.clone();
            }
        };
        let flag = |key: &str, target: &mut bool| {
            if let Some(Value::Bool(v)) = fields.get(&key.to_lowercase()) {
                *target = *v;
            }
        };
        let number = |key: &str, target: &mut i32| {
            if let Some(Value::Number(n)) = fields.get(&key.to_lowercase()) {
                if let Some(v) = n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)) {
                    *target = v.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                }
            }
        };

        text("Language", &mut s.language);
        text("DefaultUsername", &mut s.default_username);
        number("DefaultRamMB", &mut s.default_ram_mb);
        text("ThemeName", &mut s.theme_name);
        text("UiFont", &mut s.ui_font);
        text("UiStyle", &mut s.ui_style);
        flag("UseWindowsFileManager", &mut s.use_windows_file_manager);
        text("ProxyHost", &mut s.proxy_host);
        number("ProxyPort", &mut s.proxy_port);
        flag("ClickSoundEnabled", &mut s.click_sound_enabled);
        flag("BackupWorldsEnabled", &mut s.backup_worlds_enabled);
        flag("ShowSplash", &mut s.show_splash);
        text("InstanceSort", &mut s.instance_sort);
        text("ModsSort", &mut s.mods_sort);
        text("CurseForgeApiKey", &mut s.curse_forge_api_key);
        text("MicrosoftClientId", &mut s.microsoft_client_id);
        text("DefaultAccountId", &mut s.default_account_id);
        flag("KeepLauncherOpen", &mut s.keep_launcher_open);
        text("GroupFilter", &mut s.group_filter);
        flag("GraalVmEnabled", &mut s.graal_vm_enabled);
        flag("SemeruEnabled", &mut s.semeru_enabled);
        flag("UseOptimizedFlags", &mut s.use_optimized_flags);
        text("GlobalJvmArgs", &mut s.global_jvm_args);
        text("GamePriority", &mut s.game_priority);
        text("ClickSoundPath", &mut s.click_sound_path);
        number("ClickVolume", &mut s.click_volume);
        flag("Animations", &mut s.animations);
        text("DefaultContentSource", &mut s.default_content_source);
        flag("CheckUpdatesOnStart", &mut s.check_updates_on_start);
        text("LastUpdateCheckUtc", &mut s.last_update_check_utc);
        text("SkippedUpdateVersion", &mut s.skipped_update_version);
        flag("ConfirmDelete", &mut s.confirm_delete);
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_lectura_tolerante_da_lo_mismo_que_la_estricta_con_un_archivo_valido() {
        let mut original = AppSettings::default();
        original.language = "en".into();
        original.default_ram_mb = 4096;
        original.proxy_port = 8080;
        original.show_splash = false;
        original.curse_forge_api_key = "abc".into();
        let json = serde_json::to_string_pretty(&original).unwrap();
        assert_eq!(AppSettings::from_json_lenient(&json).unwrap(), original);
        assert_eq!(serde_json::from_str::<AppSettings>(&json).unwrap(), original);
    }

    #[test]
    fn un_campo_con_el_tipo_equivocado_o_null_no_tira_abajo_todo_el_archivo() {
        let json = r#"{
          "Language": "en",
          "DefaultUsername": null,
          "DefaultRamMB": "mucha",
          "ThemeName": "Flash (arcade)",
          "ShowSplash": "no",
          "ProxyPort": 3128.0,
          "ConfirmDelete": false
        }"#;
        // La lectura estricta se rinde...
        assert!(serde_json::from_str::<AppSettings>(json).is_err());
        // ...y la tolerante se queda con lo que sí entiende.
        let s = AppSettings::from_json_lenient(json).unwrap();
        assert_eq!(s.language, "en");
        assert_eq!(s.theme_name, "Flash (arcade)");
        assert_eq!(s.proxy_port, 3128);
        assert!(!s.confirm_delete);
        // Lo que no se entendió queda con el valor por defecto.
        assert_eq!(s.default_username, "Player");
        assert_eq!(s.default_ram_mb, 2048);
        assert!(s.show_splash);
    }

    #[test]
    fn las_claves_se_buscan_sin_importar_mayusculas_y_se_ignoran_las_desconocidas() {
        let json = "\u{feff}{ \"language\": \"pt-BR\", \"DEFAULTRAMMB\": 3072, \"MusicEnabled\": true, \"algoNuevo\": [1, 2] }";
        let s = AppSettings::from_json_lenient(json).unwrap();
        assert_eq!(s.language, "pt-BR");
        assert_eq!(s.default_ram_mb, 3072);
    }

    #[test]
    fn lo_que_no_es_un_objeto_json_es_un_error() {
        assert!(AppSettings::from_json_lenient("[1, 2, 3]").is_err());
        assert!(AppSettings::from_json_lenient("{ esto no es json").is_err());
        assert!(AppSettings::from_json_lenient("").is_err());
    }
}
