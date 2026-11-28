use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

use crate::services::atomic_file;
use crate::services::paths::Paths;

/// Loader de mods. En `instance.json` se guarda como número (0 = Vanilla ... 4 = NeoForge), igual que en C#.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModLoader {
    #[default]
    Vanilla,
    Fabric,
    Forge,
    Quilt,
    NeoForge,
}

impl ModLoader {
    pub fn as_index(self) -> u8 {
        match self {
            ModLoader::Vanilla => 0,
            ModLoader::Fabric => 1,
            ModLoader::Forge => 2,
            ModLoader::Quilt => 3,
            ModLoader::NeoForge => 4,
        }
    }

    /// Un número desconocido se toma como Vanilla.
    pub fn from_index(index: i64) -> ModLoader {
        match index {
            1 => ModLoader::Fabric,
            2 => ModLoader::Forge,
            3 => ModLoader::Quilt,
            4 => ModLoader::NeoForge,
            _ => ModLoader::Vanilla,
        }
    }

    /// El nombre que muestra C# (`Loader.ToString()`).
    pub fn name(self) -> &'static str {
        match self {
            ModLoader::Vanilla => "Vanilla",
            ModLoader::Fabric => "Fabric",
            ModLoader::Forge => "Forge",
            ModLoader::Quilt => "Quilt",
            ModLoader::NeoForge => "NeoForge",
        }
    }

    pub fn from_name(name: &str) -> Option<ModLoader> {
        [ModLoader::Vanilla, ModLoader::Fabric, ModLoader::Forge, ModLoader::Quilt, ModLoader::NeoForge]
            .into_iter()
            .find(|l| l.name().eq_ignore_ascii_case(name.trim()))
    }
}

impl Serialize for ModLoader {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(self.as_index())
    }
}

struct ModLoaderVisitor;

impl<'de> Visitor<'de> for ModLoaderVisitor {
    type Value = ModLoader;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("un número (0 a 4) o el nombre de un loader")
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<ModLoader, E> {
        Ok(ModLoader::from_index(value as i64))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<ModLoader, E> {
        Ok(ModLoader::from_index(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<ModLoader, E> {
        Ok(ModLoader::from_name(value).unwrap_or_default())
    }
}

impl<'de> Deserialize<'de> for ModLoader {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<ModLoader, D::Error> {
        deserializer.deserialize_any(ModLoaderVisitor)
    }
}

/// `data\instances\<nombre>\instance.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Instance {
    pub name: String,
    pub mc_version: String,
    pub loader: ModLoader,
    pub loader_version: Option<String>,
    /// Nombre de un .jar propio dentro de la carpeta de la instancia ("" = el cliente oficial de Mojang).
    pub custom_jar: String,
    #[serde(rename = "RamMB")]
    pub ram_mb: i32,
    pub username: String,

    /// Cuenta con la que se juega ("" = la cuenta por defecto).
    pub account_id: String,
    /// Grupo para ordenar la lista ("" = sin grupo).
    pub group: String,

    // Estadísticas de uso. La fecha es el texto ISO de C# (o null).
    pub last_played_utc: Option<String>,
    pub total_play_seconds: i64,

    // De dónde vino el modpack, si se instaló desde Velin.
    pub modpack_source: String,
    pub modpack_project_id: String,
    pub modpack_version_id: String,
    pub modpack_version_name: String,

    // Opciones de lanzamiento por instancia (vacío / 0 / false = comportamiento de siempre).
    pub java_runtime: String,
    pub java_path: String,
    pub extra_game_args: String,
    pub window_width: i32,
    pub window_height: i32,
    pub fullscreen: bool,
    pub join_server: String,
    pub join_world: String,
}

impl Default for Instance {
    fn default() -> Self {
        Instance {
            name: String::new(),
            mc_version: String::new(),
            loader: ModLoader::Vanilla,
            loader_version: None,
            custom_jar: String::new(),
            ram_mb: 2048,
            username: "Player".into(),
            account_id: String::new(),
            group: String::new(),
            last_played_utc: None,
            total_play_seconds: 0,
            modpack_source: String::new(),
            modpack_project_id: String::new(),
            modpack_version_id: String::new(),
            modpack_version_name: String::new(),
            java_runtime: String::new(),
            java_path: String::new(),
            extra_game_args: String::new(),
            window_width: 0,
            window_height: 0,
            fullscreen: false,
            join_server: String::new(),
            join_world: String::new(),
        }
    }
}

impl Instance {
    pub fn instance_dir(&self, paths: &Paths) -> PathBuf {
        paths.instances_dir().join(&self.name)
    }

    pub fn game_dir(&self, paths: &Paths) -> PathBuf {
        self.instance_dir(paths).join("minecraft")
    }

    pub fn mods_dir(&self, paths: &Paths) -> PathBuf {
        self.game_dir(paths).join("mods")
    }

    pub fn versions_dir(&self, paths: &Paths) -> PathBuf {
        self.instance_dir(paths).join("versions")
    }

    pub fn natives_dir(&self, paths: &Paths) -> PathBuf {
        self.instance_dir(paths).join("natives")
    }

    pub fn config_file(&self, paths: &Paths) -> PathBuf {
        self.instance_dir(paths).join("instance.json")
    }

    pub fn ensure_folders(&self, paths: &Paths) -> io::Result<()> {
        fs::create_dir_all(self.game_dir(paths))?;
        fs::create_dir_all(self.mods_dir(paths))?;
        fs::create_dir_all(self.versions_dir(paths))?;
        fs::create_dir_all(self.natives_dir(paths))?;
        fs::create_dir_all(self.game_dir(paths).join("saves"))?;
        Ok(())
    }

    pub fn save(&self, paths: &Paths) -> io::Result<()> {
        self.ensure_folders(paths)?;
        let json = serde_json::to_string_pretty(self).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        atomic_file::write_all_text(&self.config_file(paths), &json)
    }

    /// Lee `instance.json` de una carpeta de instancia. None si no existe o está roto.
    pub fn load(dir: &Path) -> Option<Instance> {
        let file = dir.join("instance.json");
        let text = fs::read_to_string(file).ok()?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
    }

    /// Texto de dos líneas para la lista principal: nombre y, abajo, versión · loader · tiempo jugado.
    pub fn list_card(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.push(if self.mc_version.is_empty() { "?".to_string() } else { self.mc_version.clone() });
        parts.push(self.loader.name().to_string());
        if !self.custom_jar.is_empty() {
            parts.push("jar propio".to_string());
        }
        let play = format_play_time(self.total_play_seconds);
        if !play.is_empty() {
            parts.push(play);
        }
        if !self.group.is_empty() {
            parts.push(format!("[{}]", self.group));
        }
        format!("{}\n{}", self.name, parts.join(" · "))
    }
}

/// "2 h 5 min" / "35 min" / "" si es menos de un minuto.
pub fn format_play_time(seconds: i64) -> String {
    if seconds < 60 {
        return String::new();
    }
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        format!("{} h {} min", hours, minutes)
    } else {
        format!("{} min", minutes)
    }
}
