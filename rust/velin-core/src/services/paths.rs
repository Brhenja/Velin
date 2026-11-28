use std::fs;
use std::io;
use std::path::PathBuf;

/// Todas las rutas de datos cuelgan de la carpeta donde vive el .exe (carpeta `data` al lado), igual que en la versión en C#.
/// Es un valor (no un estado global) para poder probarlo con carpetas temporales.
#[derive(Debug, Clone)]
pub struct Paths {
    base: PathBuf,
}

impl Paths {
    pub fn new(base: impl Into<PathBuf>) -> Paths {
        Paths { base: base.into() }
    }

    /// La carpeta del ejecutable, o la de la variable de entorno `VELIN_BASE_DIR` si existe (útil para probar).
    pub fn from_env() -> Paths {
        if let Some(dir) = std::env::var_os("VELIN_BASE_DIR") {
            return Paths::new(dir);
        }
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        Paths::new(exe_dir)
    }

    pub fn base_dir(&self) -> PathBuf {
        self.base.clone()
    }

    pub fn data_dir(&self) -> PathBuf {
        self.base.join("data")
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.data_dir().join("instances")
    }

    pub fn java_dir(&self) -> PathBuf {
        self.data_dir().join("java")
    }

    pub fn libraries_dir(&self) -> PathBuf {
        self.data_dir().join("libraries")
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.data_dir().join("assets")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.data_dir().join("cache")
    }

    pub fn vault_dir(&self) -> PathBuf {
        self.data_dir().join("vault")
    }

    pub fn skins_dir(&self) -> PathBuf {
        self.data_dir().join("skins")
    }

    pub fn user_themes_dir(&self) -> PathBuf {
        self.data_dir().join("themes")
    }

    /// Backups de mundos: fuera de la carpeta de la instancia, así sobreviven si se la elimina.
    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir().join("backups")
    }

    pub fn built_in_themes_dir(&self) -> PathBuf {
        self.base.join("Assets").join("Themes")
    }

    pub fn built_in_lang_dir(&self) -> PathBuf {
        self.base.join("Assets").join("Lang")
    }

    pub fn user_lang_dir(&self) -> PathBuf {
        self.data_dir().join("lang")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data_dir().join("settings.json")
    }

    pub fn ensure_all(&self) -> io::Result<()> {
        for dir in [
            self.data_dir(),
            self.instances_dir(),
            self.java_dir(),
            self.libraries_dir(),
            self.assets_dir(),
            self.cache_dir(),
            self.vault_dir(),
            self.user_themes_dir(),
            self.backups_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}
