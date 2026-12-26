use std::fs;
use std::path::Path;

use super::paths::Paths;
use crate::models::instance::ModLoader;
use crate::models::Instance;

/// Todas las instancias de `data\instances` (las carpetas con un `instance.json` válido), ordenadas por nombre.
pub fn load_all(paths: &Paths) -> Vec<Instance> {
    let _ = paths.ensure_all();
    let mut result: Vec<Instance> = Vec::new();
    if let Ok(entries) = fs::read_dir(paths.instances_dir()) {
        for entry in entries.filter_map(|e| e.ok()) {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            if let Some(instance) = Instance::load(&dir) {
                result.push(instance);
            }
        }
    }
    result.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
    result
}

/// Borra la carpeta de una instancia con todo lo que tiene adentro (mundos, mods...). Solo borra carpetas que estén dentro de
/// `data\instances` y nunca esa carpeta en sí.
pub fn delete(paths: &Paths, instance: &Instance) -> Result<(), String> {
    let dir = instance.instance_dir(paths);
    let root = paths.instances_dir();
    let name_ok = !instance.name.trim().is_empty() && !instance.name.contains(['/', '\\']) && instance.name != "." && instance.name != "..";
    if !name_ok || dir.parent() != Some(root.as_path()) {
        return Err(format!("No se borra \"{}\": no es una carpeta de instancia válida.", instance.name));
    }
    if !dir.exists() {
        return Ok(());
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("No se pudo borrar la instancia \"{}\": {e}", instance.name))
}

/// Copia una carpeta entera (con subcarpetas). Los vínculos simbólicos se saltean.
pub(crate) fn copy_dir_all(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Revisa que `name` sirva como nombre nuevo de instancia: válido y que no exista ya otra con ese nombre.
fn check_new_name(paths: &Paths, name: &str) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Escribí un nombre.".to_string());
    }
    if !is_valid_name(&name) {
        return Err("Ese nombre no es válido para una carpeta de Windows.".to_string());
    }
    if exists(paths, &name) {
        return Err("Ya existe una instancia con ese nombre.".to_string());
    }
    Ok(name)
}

/// Exporta la instancia a un .zip (sin nativos ni el log): se puede volver a importar en otra PC. Falla si no se pudo escribir.
pub fn export_zip(paths: &Paths, instance: &Instance, zip_path: &std::path::Path) -> Result<(), String> {
    let root = instance.instance_dir(paths);
    let result = (|| {
        let _ = std::fs::remove_file(zip_path);
        let mut zip = zip::ZipWriter::new(std::fs::File::create(zip_path).map_err(|e| e.to_string())?);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1));
        add_to_zip(&mut zip, &root, "", options)?;
        zip.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(zip_path);
    }
    result
}

fn add_to_zip(zip: &mut zip::ZipWriter<std::fs::File>, dir: &std::path::Path, prefix: &str, options: zip::write::SimpleFileOptions) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let file_name = entry.file_name().to_string_lossy().to_string();
        // Lo que se vuelve a generar solo: los nativos y el log del último lanzamiento.
        if prefix.is_empty() && (file_name.eq_ignore_ascii_case("natives") || file_name.eq_ignore_ascii_case("velin-launch.log")) {
            continue;
        }
        let name = if prefix.is_empty() { file_name } else { format!("{prefix}/{file_name}") };
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            zip.add_directory(format!("{name}/"), options).map_err(|e| e.to_string())?;
            add_to_zip(zip, &entry.path(), &name, options)?;
        } else if kind.is_file() {
            zip.start_file(&name, options).map_err(|e| e.to_string())?;
            let mut file = std::fs::File::open(entry.path()).map_err(|e| format!("No se pudo leer {name}: {e}"))?;
            std::io::copy(&mut file, zip).map_err(|e| format!("No se pudo copiar {name}: {e}"))?;
        }
    }
    Ok(())
}

/// Cambia la versión de Minecraft y/o el loader de una instancia, conservando mundos, mods y configuración. Borra lo que dependía de
/// la versión anterior (nativos, archivos de versión, librerías del loader y sus marcas): se baja de nuevo la próxima vez que se juegue.
pub fn change_version(paths: &Paths, instance: &mut Instance, mc_version: &str, loader: ModLoader, loader_version: Option<&str>) -> Result<(), String> {
    let new_loader_version = if loader == ModLoader::Vanilla { None } else { loader_version.map(str::to_string) };
    let mc_changed = !instance.mc_version.eq_ignore_ascii_case(mc_version);
    let loader_changed = instance.loader != loader || !instance.loader_version.clone().unwrap_or_default().eq_ignore_ascii_case(new_loader_version.as_deref().unwrap_or(""));
    if !mc_changed && !loader_changed {
        return Ok(());
    }
    let dir = instance.instance_dir(paths);
    // Nativos: se vuelven a extraer en el próximo lanzamiento.
    let _ = clear_dir(&instance.natives_dir(paths));
    // Archivos de versión: si cambió Minecraft se borra todo (incluido el .jar del cliente viejo); si solo cambió el loader, se
    // conserva el .jar y se borran los perfiles del loader anterior.
    if let Ok(entries) = std::fs::read_dir(instance.versions_dir(paths)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else if mc_changed {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    // Librerías propias del loader (Forge/NeoForge) y marcas de "ya instalado".
    let _ = std::fs::remove_dir_all(dir.join("libraries"));
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(".velin-loader-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    instance.mc_version = mc_version.to_string();
    instance.loader = loader;
    instance.loader_version = new_loader_version;
    instance.save(paths).map_err(|e| format!("No se pudo guardar la instancia: {e}"))
}

/// Vacía una carpeta sin borrarla.
fn clear_dir(dir: &std::path::Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    Ok(())
}

/// Le cambia el nombre a una instancia (se renombra su carpeta). Devuelve la instancia con el nombre nuevo.
pub fn rename(paths: &Paths, instance: &Instance, new_name: &str) -> Result<Instance, String> {
    let new_name = new_name.trim().to_string();
    // Solo cambiar mayúsculas (por ejemplo "mundo" -> "Mundo") es válido aunque Windows diga que "ya existe".
    if new_name == instance.name {
        return Ok(instance.clone());
    }
    let only_case = new_name.eq_ignore_ascii_case(&instance.name);
    let new_name = if only_case && is_valid_name(&new_name) { new_name } else { check_new_name(paths, &new_name)? };
    let from = instance.instance_dir(paths);
    let to = paths.instances_dir().join(&new_name);
    fs::rename(&from, &to).map_err(|e| format!("No se pudo renombrar la instancia: {e}"))?;
    let mut renamed = Instance::load(&to).unwrap_or_else(|| instance.clone());
    renamed.name = new_name;
    renamed.save(paths).map_err(|e| format!("No se pudo guardar la instancia: {e}"))?;
    Ok(renamed)
}

/// Hace una copia completa de la instancia (mods, mundos, opciones) con otro nombre. La copia arranca sin horas jugadas.
pub fn duplicate(paths: &Paths, instance: &Instance, new_name: &str) -> Result<Instance, String> {
    let new_name = check_new_name(paths, new_name)?;
    let to = paths.instances_dir().join(&new_name);
    if let Err(e) = copy_dir_all(&instance.instance_dir(paths), &to) {
        let _ = fs::remove_dir_all(&to); // no se deja una copia a medias
        return Err(format!("No se pudo duplicar la instancia: {e}"));
    }
    let mut copy = Instance::load(&to).unwrap_or_else(|| instance.clone());
    copy.name = new_name;
    copy.total_play_seconds = 0;
    copy.last_played_utc = None;
    copy.save(paths).map_err(|e| format!("No se pudo guardar la copia: {e}"))?;
    Ok(copy)
}

pub fn exists(paths: &Paths, name: &str) -> bool {
    paths.instances_dir().join(name).is_dir()
}

fn is_invalid_file_char(c: char) -> bool {
    (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Un nombre sirve si no está vacío, no tiene espacios en los bordes, no termina en punto y no tiene caracteres que Windows no permite.
pub fn is_valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.trim() == name && !name.ends_with('.') && !name.chars().any(is_invalid_file_char)
}

/// Si "Mi mundo" ya existe devuelve "Mi mundo (2)", "Mi mundo (3)", etc.
pub fn unique_name(paths: &Paths, base_name: &str) -> String {
    let mut name = base_name.to_string();
    let mut n = 2;
    while exists(paths, &name) {
        name = format!("{} ({})", base_name, n);
        n += 1;
    }
    name
}

/// Convierte un texto cualquiera en un nombre de carpeta válido (máximo 60 caracteres).
pub fn sanitize_name(name: &str) -> String {
    let replaced: String = name.chars().map(|c| if is_invalid_file_char(c) { '_' } else { c }).collect();
    let mut result = replaced.trim().trim_end_matches('.').to_string();
    if result.chars().count() > 60 {
        result = result.chars().take(60).collect::<String>().trim_end().to_string();
    }
    if result.is_empty() {
        "Instancia".to_string()
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModLoader;
    use crate::services::test_util::temp_dir;

    #[test]
    fn nombres_validos() {
        assert!(is_valid_name("Mi mundo"));
        assert!(!is_valid_name("") && !is_valid_name("   ") && !is_valid_name(" x") && !is_valid_name("x ") && !is_valid_name("x."));
        assert!(!is_valid_name("a:b") && !is_valid_name("a/b") && !is_valid_name("a*b") && !is_valid_name("a?b"));
    }

    #[test]
    fn sanitiza_nombres() {
        assert_eq!(sanitize_name("a:b/c"), "a_b_c");
        assert_eq!(sanitize_name("  "), "Instancia");
        assert_eq!(sanitize_name("nombre."), "nombre");
        assert_eq!(sanitize_name(&"x".repeat(100)).chars().count(), 60);
    }

    #[test]
    fn guarda_lista_y_ordena_las_instancias() {
        let paths = Paths::new(temp_dir("instancias"));
        for (name, ver, loader) in [("zeta", "1.20.1", ModLoader::Fabric), ("Alfa", "1.21.1", ModLoader::NeoForge), ("beta", "", ModLoader::Vanilla)] {
            let mut i = Instance::default();
            i.name = name.to_string();
            i.mc_version = ver.to_string();
            i.loader = loader;
            i.total_play_seconds = 3 * 3600 + 5 * 60;
            i.save(&paths).unwrap();
        }
        // Una carpeta sin instance.json no es una instancia.
        fs::create_dir_all(paths.instances_dir().join("vacia")).unwrap();

        let all = load_all(&paths);
        let names: Vec<&str> = all.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Alfa", "beta", "zeta"]);
        assert_eq!(all[0].loader, ModLoader::NeoForge);
        assert_eq!(all[2].mc_version, "1.20.1");
        assert!(paths.instances_dir().join("Alfa").join("minecraft").join("mods").is_dir());
    }

    #[test]
    fn nombre_unico() {
        let paths = Paths::new(temp_dir("nombre-unico"));
        assert_eq!(unique_name(&paths, "Mi mundo"), "Mi mundo");
        fs::create_dir_all(paths.instances_dir().join("Mi mundo")).unwrap();
        assert_eq!(unique_name(&paths, "Mi mundo"), "Mi mundo (2)");
        fs::create_dir_all(paths.instances_dir().join("Mi mundo (2)")).unwrap();
        assert_eq!(unique_name(&paths, "Mi mundo"), "Mi mundo (3)");
    }

    #[test]
    fn el_loader_se_guarda_como_numero_igual_que_en_c_sharp() {
        let mut i = Instance::default();
        i.name = "x".into();
        i.loader = ModLoader::Forge;
        let json = serde_json::to_string(&i).unwrap();
        assert!(json.contains("\"Loader\":2"), "{json}");
        assert!(json.contains("\"RamMB\":2048"), "{json}");
        assert!(json.contains("\"LoaderVersion\":null"), "{json}");

        // Lee lo que escribe .NET: número, o incluso el nombre si alguien lo editó a mano; lo desconocido es Vanilla.
        let a: Instance = serde_json::from_str(r#"{"Name":"a","Loader":4}"#).unwrap();
        let b: Instance = serde_json::from_str(r#"{"Name":"b","Loader":"Fabric"}"#).unwrap();
        let c: Instance = serde_json::from_str(r#"{"Name":"c","Loader":99}"#).unwrap();
        assert_eq!((a.loader, b.loader, c.loader), (ModLoader::NeoForge, ModLoader::Fabric, ModLoader::Vanilla));
        assert_eq!(a.ram_mb, 2048); // lo que falta toma el valor por defecto
    }

    #[test]
    fn tarjeta_de_la_lista_y_tiempo_jugado() {
        assert_eq!(crate::models::instance::format_play_time(30), "");
        assert_eq!(crate::models::instance::format_play_time(35 * 60), "35 min");
        assert_eq!(crate::models::instance::format_play_time(2 * 3600 + 5 * 60), "2 h 5 min");

        let mut i = Instance::default();
        i.name = "Survival".into();
        i.mc_version = "1.21.1".into();
        i.loader = ModLoader::Fabric;
        i.total_play_seconds = 2 * 3600 + 5 * 60;
        i.group = "Amigos".into();
        assert_eq!(i.list_card(), "Survival\n1.21.1 · Fabric · 2 h 5 min · [Amigos]");
        i.mc_version.clear();
        i.custom_jar = "client.jar".into();
        i.total_play_seconds = 0;
        i.group.clear();
        assert_eq!(i.list_card(), "Survival\n? · Fabric · jar propio");
    }

    #[test]
    fn borra_la_instancia_con_todo_adentro_y_nada_mas() {
        let paths = Paths::new(crate::services::test_util::temp_dir("instancia-borrar"));
        let a = Instance { name: "Mundo A".to_string(), mc_version: "1.21.1".to_string(), ..Instance::default() };
        let b = Instance { name: "Mundo B".to_string(), mc_version: "1.21.1".to_string(), ..Instance::default() };
        a.save(&paths).unwrap();
        b.save(&paths).unwrap();
        fs::create_dir_all(a.instance_dir(&paths).join(".minecraft").join("saves").join("w1")).unwrap();
        fs::write(a.instance_dir(&paths).join(".minecraft").join("saves").join("w1").join("level.dat"), b"x").unwrap();
        assert_eq!(load_all(&paths).len(), 2);
        delete(&paths, &a).unwrap();
        assert!(!exists(&paths, "Mundo A"));
        assert!(exists(&paths, "Mundo B"), "la otra instancia no se toca");
        // Borrar una que ya no está no es un error.
        delete(&paths, &a).unwrap();
        // Nombres peligrosos: no se borra nada.
        for name in ["", "  ", "..", ".", "../otra", "a/b", "a\\b"] {
            let bad = Instance { name: name.to_string(), ..Instance::default() };
            assert!(delete(&paths, &bad).is_err(), "{name:?}");
        }
        assert!(paths.instances_dir().exists());
        assert!(exists(&paths, "Mundo B"));
    }

    #[test]
    fn renombra_la_carpeta_y_el_nombre() {
        let paths = Paths::new(crate::services::test_util::temp_dir("instancia-renombrar"));
        let a = Instance { name: "Viejo".to_string(), mc_version: "1.21.1".to_string(), ram_mb: 3072, ..Instance::default() };
        a.save(&paths).unwrap();
        fs::create_dir_all(a.instance_dir(&paths).join(".minecraft").join("mods")).unwrap();
        fs::write(a.instance_dir(&paths).join(".minecraft").join("mods").join("m.jar"), b"x").unwrap();
        Instance { name: "Otra".to_string(), ..Instance::default() }.save(&paths).unwrap();

        let b = rename(&paths, &a, "  Nuevo  ").unwrap();
        assert_eq!((b.name.as_str(), b.mc_version.as_str(), b.ram_mb), ("Nuevo", "1.21.1", 3072));
        assert!(!exists(&paths, "Viejo") && exists(&paths, "Nuevo"));
        assert!(b.instance_dir(&paths).join(".minecraft").join("mods").join("m.jar").exists(), "lo de adentro viaja con la carpeta");
        assert_eq!(load_all(&paths).iter().filter(|i| i.name == "Nuevo").count(), 1);
        // Mismo nombre: no hace nada. Nombre ocupado o inválido: error y no se mueve nada.
        assert_eq!(rename(&paths, &b, "Nuevo").unwrap().name, "Nuevo");
        assert!(rename(&paths, &b, "Otra").is_err());
        assert!(rename(&paths, &b, "a/b").is_err());
        assert!(rename(&paths, &b, "   ").is_err());
        assert!(exists(&paths, "Nuevo"));
        // Cambiar solo las mayúsculas se puede.
        assert_eq!(rename(&paths, &b, "NUEVO").unwrap().name, "NUEVO");
    }

    #[test]
    fn duplica_todo_y_la_copia_arranca_sin_horas_jugadas() {
        let paths = Paths::new(crate::services::test_util::temp_dir("instancia-duplicar"));
        let a = Instance {
            name: "Original".to_string(),
            mc_version: "1.20.1".to_string(),
            total_play_seconds: 7200,
            last_played_utc: Some("2026-12-01T10:00:00Z".to_string()),
            ..Instance::default()
        };
        a.save(&paths).unwrap();
        let world = a.instance_dir(&paths).join(".minecraft").join("saves").join("w1");
        fs::create_dir_all(&world).unwrap();
        fs::write(world.join("level.dat"), b"datos").unwrap();

        let copy = duplicate(&paths, &a, "Copia").unwrap();
        assert_eq!((copy.name.as_str(), copy.mc_version.as_str(), copy.total_play_seconds, copy.last_played_utc.clone()), ("Copia", "1.20.1", 0, None));
        assert_eq!(fs::read(copy.instance_dir(&paths).join(".minecraft").join("saves").join("w1").join("level.dat")).unwrap(), b"datos");
        // El original no cambió.
        let original = load_all(&paths).into_iter().find(|i| i.name == "Original").unwrap();
        assert_eq!((original.total_play_seconds, original.last_played_utc.as_deref()), (7200, Some("2026-12-01T10:00:00Z")));
        assert!(duplicate(&paths, &a, "Copia").is_err(), "ya existe");
        assert!(duplicate(&paths, &a, "x/y").is_err());
        assert!(duplicate(&paths, &a, "").is_err());
        assert_eq!(load_all(&paths).len(), 2);
    }

    #[test]
    fn cambiar_la_version_limpia_lo_que_depende_de_ella_y_conserva_el_resto() {
        let paths = Paths::new(temp_dir("cambiar-version"));
        let mut instance = Instance { name: "i".into(), mc_version: "1.20.1".into(), loader: ModLoader::Forge, loader_version: Some("47.2.0".into()), ..Instance::default() };
        instance.ensure_folders(&paths).unwrap();
        let dir = instance.instance_dir(&paths);
        std::fs::write(instance.natives_dir(&paths).join("a.dll"), b"x").unwrap();
        std::fs::write(instance.versions_dir(&paths).join("1.20.1.jar"), b"x").unwrap();
        std::fs::create_dir_all(instance.versions_dir(&paths).join("forge-47.2.0")).unwrap();
        std::fs::create_dir_all(dir.join("libraries")).unwrap();
        std::fs::write(dir.join(".velin-loader-forge"), b"x").unwrap();
        std::fs::write(instance.game_dir(&paths).join("saves").join("mundo.txt"), b"m").unwrap();
        instance.save(&paths).unwrap();
        // Solo cambia el loader: el .jar del cliente se conserva.
        change_version(&paths, &mut instance, "1.20.1", ModLoader::Fabric, Some("0.15.7")).unwrap();
        assert_eq!((instance.loader, instance.loader_version.as_deref()), (ModLoader::Fabric, Some("0.15.7")));
        assert!(instance.versions_dir(&paths).join("1.20.1.jar").exists() && !instance.versions_dir(&paths).join("forge-47.2.0").exists());
        assert!(!dir.join("libraries").exists() && !dir.join(".velin-loader-forge").exists() && !instance.natives_dir(&paths).join("a.dll").exists());
        // Cambia Minecraft: se borra todo lo de versiones, pero los mundos quedan.
        change_version(&paths, &mut instance, "1.21", ModLoader::Vanilla, Some("ignorado")).unwrap();
        assert_eq!((instance.mc_version.as_str(), instance.loader_version.clone()), ("1.21", None));
        assert!(!instance.versions_dir(&paths).join("1.20.1.jar").exists());
        assert!(instance.game_dir(&paths).join("saves").join("mundo.txt").exists());
        assert_eq!(instances_loaded(&paths), "1.21");
    }

    #[test]
    fn exportar_lleva_todo_menos_nativos_y_log() {
        let paths = Paths::new(temp_dir("exportar"));
        let instance = Instance { name: "i".into(), mc_version: "1.21".into(), ..Instance::default() };
        instance.ensure_folders(&paths).unwrap();
        instance.save(&paths).unwrap();
        std::fs::write(instance.game_dir(&paths).join("options.txt"), b"x").unwrap();
        std::fs::write(instance.natives_dir(&paths).join("a.dll"), b"x").unwrap();
        std::fs::write(instance.instance_dir(&paths).join("velin-launch.log"), b"x").unwrap();
        let zip_path = paths.base_dir().join("i.zip");
        export_zip(&paths, &instance, &zip_path).unwrap();
        let zip = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        let names: Vec<String> = zip.file_names().map(str::to_string).collect();
        assert!(names.iter().any(|n| n == "instance.json"), "{names:?}");
        assert!(names.iter().any(|n| n.ends_with("options.txt")));
        assert!(!names.iter().any(|n| n.starts_with("natives") || n == "velin-launch.log"));
    }

    fn instances_loaded(paths: &Paths) -> String {
        load_all(paths).remove(0).mc_version
    }
}
