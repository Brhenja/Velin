use std::fs;

use super::paths::Paths;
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
}
