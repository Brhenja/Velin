use serde::{Deserialize, Serialize};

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
