//! Busca y describe las instalaciones de Java del equipo (port de `JavaScanner.cs`). Sirve para elegir una en las opciones de
//! lanzamiento y, sobre todo, para saber QUÉ JVM es (HotSpot, GraalVM u OpenJ9): de eso depende qué flags de arranque se pueden usar.
//! No toca el registro de Windows: busca en las carpetas de siempre (Program Files, `data\java`, `JAVA_HOME`, `/usr/lib/jvm`...).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::paths::Paths;
use super::platform::{Os, Platform};

/// Familia de la JVM: decide qué flags son válidos (OpenJ9 no entiende los de G1/HotSpot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavaFlavor {
    HotSpot,
    GraalVm,
    OpenJ9,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaInstall {
    /// `...\bin\javaw.exe` (o `java.exe`, `java`).
    pub exe_path: PathBuf,
    /// "21.0.4" / "1.8.0_402" (o "?" si no se pudo saber).
    pub version: String,
    /// 8, 17, 21... (0 = no se sabe).
    pub major: i32,
    pub flavor: JavaFlavor,
    /// "Temurin", "GraalVM", "Semeru (OpenJ9)", "Oracle"... (vacío si no se sabe).
    pub vendor: String,
}

impl JavaInstall {
    /// El texto que se muestra en las listas: `Java 21.0.4 · Temurin  —  C:\...\javaw.exe`.
    pub fn label(&self) -> String {
        if self.vendor.is_empty() {
            format!("Java {}  —  {}", self.version, self.exe_path.display())
        } else {
            format!("Java {} · {}  —  {}", self.version, self.vendor, self.exe_path.display())
        }
    }
}

/// Los nombres de ejecutable que se prueban, en orden.
const EXE_NAMES: [&str; 4] = ["javaw.exe", "java.exe", "javaw", "java"];

/// Una carpeta "home" de Java tiene `bin/javaw.exe` (o `java.exe`, `java`) y normalmente un archivo `release`.
pub fn from_home(home: &Path) -> Option<JavaInstall> {
    let bin = home.join("bin");
    let exe = EXE_NAMES.iter().map(|name| bin.join(name)).find(|p| p.is_file())?;

    let release = fs::read_to_string(home.join("release")).unwrap_or_default();
    let mut version = release_field(&release, "JAVA_VERSION");
    if version.is_empty() {
        let folder = home.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        version = version_from_folder_name(&folder).unwrap_or_else(|| "?".to_string());
    }
    let major = parse_major(&version);
    let (flavor, vendor) = classify(&release, home);
    Some(JavaInstall { exe_path: exe, version, major, flavor, vendor })
}

/// Describe un `java` / `javaw` cualquiera (para elegir los flags correctos según su JVM). Si no se puede saber qué es, devuelve
/// una instalación genérica HotSpot de versión "?" y `major` 0.
pub fn describe(exe_path: &Path) -> JavaInstall {
    if let Some(home) = exe_path.parent().and_then(|bin| bin.parent()) {
        if let Some(found) = from_home(home) {
            return found;
        }
    }
    JavaInstall { exe_path: exe_path.to_path_buf(), version: "?".to_string(), major: 0, flavor: JavaFlavor::HotSpot, vendor: String::new() }
}

/// Lee un campo del archivo `release` (`KEY="valor"`). Se leen LÍNEAS que empiezan con la clave y luego `=`, para no confundir
/// `IMPLEMENTOR` con `IMPLEMENTOR_VERSION`.
pub fn release_field(release: &str, key: &str) -> String {
    for line in release.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if let Some(rest) = line.strip_prefix(key) {
            if let Some(value) = rest.strip_prefix('=') {
                return value.trim().trim_matches('"').to_string();
            }
        }
    }
    String::new()
}

/// Detecta si es OpenJ9 (Semeru), GraalVM, Temurin u otra JVM HotSpot mirando el archivo `release` y la ruta.
fn classify(release: &str, home: &Path) -> (JavaFlavor, String) {
    let implementor = release_field(release, "IMPLEMENTOR");
    let implementor_version = release_field(release, "IMPLEMENTOR_VERSION");
    let variant = release_field(release, "JVM_VARIANT");
    let hint = format!("{} {} {} {}", implementor, implementor_version, variant, home.to_string_lossy()).to_lowercase();

    if hint.contains("openj9") || hint.contains("semeru") || release.contains("J9VM") {
        (JavaFlavor::OpenJ9, "Semeru (OpenJ9)".to_string())
    } else if hint.contains("graal") {
        (JavaFlavor::GraalVm, "GraalVM".to_string())
    } else if hint.contains("temurin") || hint.contains("adoptium") {
        (JavaFlavor::HotSpot, "Temurin".to_string())
    } else if !implementor.is_empty() {
        (JavaFlavor::HotSpot, implementor.replace(" Corporation", "").replace(", Inc.", "").trim().to_string())
    } else {
        (JavaFlavor::HotSpot, String::new())
    }
}

/// El primer número de versión que aparezca en el nombre de una carpeta: "jdk-21.0.4+7" -> "21.0.4", "jre1.8.0_402" -> "1.8.0_402".
pub fn version_from_folder_name(name: &str) -> Option<String> {
    let chars: Vec<char> = name.chars().collect();
    let start = chars.iter().position(|c| c.is_ascii_digit())?;
    let mut end = start;
    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
    }
    // Grupos ".<números>".
    while end + 1 < chars.len() && chars[end] == '.' && chars[end + 1].is_ascii_digit() {
        end += 1;
        while end < chars.len() && chars[end].is_ascii_digit() {
            end += 1;
        }
    }
    // Sufijo opcional "_<números>" (las 1.8.0_402).
    if end + 1 < chars.len() && chars[end] == '_' && chars[end + 1].is_ascii_digit() {
        end += 1;
        while end < chars.len() && chars[end].is_ascii_digit() {
            end += 1;
        }
    }
    Some(chars[start..end].iter().collect())
}

/// "1.8.0_402" -> 8, "21.0.4" -> 21, "17" -> 17, "?" -> 0.
pub fn parse_major(version: &str) -> i32 {
    fn leading_number(text: &str) -> Option<(i32, &str)> {
        let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        let number = text[..digits].parse::<i32>().ok()?;
        Some((number, &text[digits..]))
    }
    let (first, rest) = match leading_number(version.trim()) {
        Some(parts) => parts,
        None => return 0,
    };
    if first == 1 {
        if let Some(after_dot) = rest.strip_prefix('.') {
            if let Some((second, _)) = leading_number(after_dot) {
                return second;
            }
        }
    }
    first
}

/// Busca hasta 3 niveles de carpetas dentro de cada raíz: `raíz/jdk-21/bin/javaw.exe`, `raíz/21/jdk-21/bin/javaw.exe`...
/// Cada instalación aparece una sola vez (por su ejecutable). Las carpetas sin permiso se ignoran.
pub fn scan(roots: &[PathBuf]) -> Vec<JavaInstall> {
    let mut found: BTreeMap<String, JavaInstall> = BTreeMap::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let mut dirs = Vec::new();
        collect_dirs(root, 3, &mut dirs);
        for dir in dirs {
            if let Some(install) = from_home(&dir) {
                found.insert(exe_key(&install.exe_path), install);
            }
        }
    }
    let mut list: Vec<JavaInstall> = found.into_values().collect();
    sort_installs(&mut list);
    list
}

/// Más nueva primero; a igual versión, por ruta.
fn sort_installs(list: &mut [JavaInstall]) {
    list.sort_by(|a, b| {
        b.major
            .cmp(&a.major)
            .then_with(|| a.exe_path.to_string_lossy().to_lowercase().cmp(&b.exe_path.to_string_lossy().to_lowercase()))
    });
}

/// En Windows las rutas no distinguen mayúsculas: "C:\Java" y "c:\java" son la misma instalación.
fn exe_key(path: &Path) -> String {
    let text = path.to_string_lossy().to_string();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

fn collect_dirs(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    out.push(dir.to_path_buf());
    if depth == 0 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let mut children: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    children.sort();
    for child in children {
        collect_dirs(&child, depth - 1, out);
    }
}

/// Las carpetas donde suele haber Javas instalados (sin contar `JAVA_HOME`, que se suma aparte).
pub fn system_roots(paths: &Paths, platform: &Platform) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    match platform.os {
        Os::Windows => {
            const VENDORS: [&str; 13] = [
                "Java",
                "Eclipse Adoptium",
                "Eclipse Foundation",
                "Microsoft",
                "Zulu",
                "Amazon Corretto",
                "BellSoft",
                "Semeru",
                "AdoptOpenJDK",
                "GraalVM",
                "Oracle",
                "IBM",
                "IBM Semeru",
            ];
            let mut program_files: Vec<PathBuf> = Vec::new();
            for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
                if let Some(dir) = std::env::var_os(var) {
                    let dir = PathBuf::from(dir);
                    if !dir.as_os_str().is_empty() && !program_files.contains(&dir) {
                        program_files.push(dir);
                    }
                }
            }
            for pf in &program_files {
                for vendor in VENDORS {
                    roots.push(pf.join(vendor));
                }
            }
        }
        Os::Linux => {
            for dir in ["/usr/lib/jvm", "/usr/lib64/jvm", "/usr/java", "/opt/java"] {
                roots.push(PathBuf::from(dir));
            }
        }
        Os::MacOs => {
            roots.push(PathBuf::from("/Library/Java/JavaVirtualMachines"));
        }
    }
    // Los Java que descarga Velin.
    roots.push(paths.java_dir());
    roots
}

/// Todos los Javas que se encuentran en este equipo (para elegir uno en las opciones de lanzamiento).
pub fn scan_system(paths: &Paths) -> Vec<JavaInstall> {
    let roots = system_roots(paths, &Platform::current());
    let mut list = scan(&roots);
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        let home = PathBuf::from(home);
        if !home.as_os_str().is_empty() {
            if let Some(install) = from_home(&home) {
                if !list.iter().any(|j| exe_key(&j.exe_path) == exe_key(&install.exe_path)) {
                    list.push(install);
                    sort_installs(&mut list);
                }
            }
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    /// Arma `<base>/<nombre>/bin/<exe>` (y `release` si se da) y devuelve la carpeta "home".
    fn fake_java(base: &Path, name: &str, exe: &str, release: Option<&str>) -> PathBuf {
        let home = base.join(name);
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::write(home.join("bin").join(exe), b"x").unwrap();
        if let Some(text) = release {
            fs::write(home.join("release"), text).unwrap();
        }
        home
    }

    #[test]
    fn la_version_mayor_se_saca_de_los_dos_esquemas() {
        assert_eq!(parse_major("1.8.0_402"), 8);
        assert_eq!(parse_major("21.0.4"), 21);
        assert_eq!(parse_major("17"), 17);
        assert_eq!(parse_major("1.7"), 7);
        assert_eq!(parse_major("11.0.22+7"), 11);
        assert_eq!(parse_major("1"), 1);
        assert_eq!(parse_major("1.x"), 1);
        assert_eq!(parse_major("?"), 0);
        assert_eq!(parse_major(""), 0);
    }

    #[test]
    fn la_version_se_adivina_por_el_nombre_de_la_carpeta() {
        assert_eq!(version_from_folder_name("jdk-21.0.4+7").as_deref(), Some("21.0.4"));
        assert_eq!(version_from_folder_name("jre1.8.0_402").as_deref(), Some("1.8.0_402"));
        assert_eq!(version_from_folder_name("temurin-17-jre").as_deref(), Some("17"));
        assert_eq!(version_from_folder_name("21").as_deref(), Some("21"));
        assert_eq!(version_from_folder_name("jdk-21."), Some("21".to_string()));
        assert_eq!(version_from_folder_name("sin-numeros"), None);
    }

    #[test]
    fn los_campos_del_release_se_leen_por_linea_y_sin_mezclar_claves() {
        let release = "IMPLEMENTOR_VERSION=\"Temurin-21.0.4+7\"\nIMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_VERSION=\"21.0.4\"\nJVM_VARIANT=Hotspot\n";
        assert_eq!(release_field(release, "IMPLEMENTOR"), "Eclipse Adoptium");
        assert_eq!(release_field(release, "IMPLEMENTOR_VERSION"), "Temurin-21.0.4+7");
        assert_eq!(release_field(release, "JAVA_VERSION"), "21.0.4");
        assert_eq!(release_field(release, "JVM_VARIANT"), "Hotspot");
        assert_eq!(release_field(release, "NO_EXISTE"), "");
        // Con saltos de línea de Windows.
        assert_eq!(release_field("JAVA_VERSION=\"17.0.1\"\r\nOTRA=\"x\"\r\n", "JAVA_VERSION"), "17.0.1");
    }

    #[test]
    fn reconoce_temurin_con_su_version() {
        let base = temp_dir("java-temurin");
        let release = "IMPLEMENTOR=\"Eclipse Adoptium\"\nIMPLEMENTOR_VERSION=\"Temurin-21.0.4+7\"\nJAVA_VERSION=\"21.0.4\"\n";
        let home = fake_java(&base, "jdk-21", "javaw.exe", Some(release));
        let install = from_home(&home).unwrap();
        assert_eq!((install.version.as_str(), install.major, install.flavor, install.vendor.as_str()), ("21.0.4", 21, JavaFlavor::HotSpot, "Temurin"));
        assert!(install.exe_path.ends_with(Path::new("bin").join("javaw.exe")));
        assert!(install.label().starts_with("Java 21.0.4 · Temurin  —  "));
    }

    #[test]
    fn reconoce_openj9_graalvm_y_otros_fabricantes() {
        let base = temp_dir("java-sabores");
        let semeru = fake_java(&base, "semeru-17", "java", Some("IMPLEMENTOR=\"IBM Corporation\"\nJAVA_VERSION=\"17.0.9\"\nJVM_VARIANT=\"Openj9\"\n"));
        let j9 = from_home(&semeru).unwrap();
        assert_eq!((j9.flavor, j9.vendor.as_str(), j9.major), (JavaFlavor::OpenJ9, "Semeru (OpenJ9)", 17));
        // Sin pistas en los campos pero con J9VM en el release.
        let raro = fake_java(&base, "otro-17", "java", Some("JAVA_VERSION=\"17.0.9\"\nSOURCE=\"J9VM:abc\"\n"));
        assert_eq!(from_home(&raro).unwrap().flavor, JavaFlavor::OpenJ9);

        let graal = fake_java(&base, "g1", "java", Some("IMPLEMENTOR=\"GraalVM Community\"\nJAVA_VERSION=\"21.0.2\"\n"));
        let g = from_home(&graal).unwrap();
        assert_eq!((g.flavor, g.vendor.as_str()), (JavaFlavor::GraalVm, "GraalVM"));

        let oracle = fake_java(&base, "o1", "java", Some("IMPLEMENTOR=\"Oracle Corporation\"\nJAVA_VERSION=\"1.8.0_402\"\n"));
        let o = from_home(&oracle).unwrap();
        assert_eq!((o.flavor, o.vendor.as_str(), o.major, o.version.as_str()), (JavaFlavor::HotSpot, "Oracle", 8, "1.8.0_402"));

        let sin_nada = fake_java(&base, "jdk-11.0.2", "java.exe", None);
        let s = from_home(&sin_nada).unwrap();
        assert_eq!((s.version.as_str(), s.major, s.flavor, s.vendor.as_str()), ("11.0.2", 11, JavaFlavor::HotSpot, ""));
        assert!(s.label().starts_with("Java 11.0.2  —  "));
    }

    #[test]
    fn una_carpeta_sin_ejecutable_no_es_un_java_y_describe_no_falla() {
        let base = temp_dir("java-nada");
        fs::create_dir_all(base.join("vacia").join("bin")).unwrap();
        assert!(from_home(&base.join("vacia")).is_none());
        assert!(from_home(&base.join("no-existe")).is_none());

        let suelto = base.join("suelto").join("java");
        let d = describe(&suelto);
        assert_eq!((d.version.as_str(), d.major, d.flavor), ("?", 0, JavaFlavor::HotSpot));
        assert_eq!(d.exe_path, suelto);

        let home = fake_java(&base, "jdk-17", "javaw.exe", Some("JAVA_VERSION=\"17.0.1\"\n"));
        let real = describe(&home.join("bin").join("javaw.exe"));
        assert_eq!(real.major, 17);
    }

    #[test]
    fn el_escaneo_busca_hasta_tres_niveles_sin_repetir_y_ordena_de_mas_nueva_a_mas_vieja() {
        let base = temp_dir("java-scan");
        let raiz = base.join("raiz");
        fake_java(&raiz, "jdk-17", "java", Some("JAVA_VERSION=\"17.0.1\"\n"));
        fake_java(&raiz.join("21"), "jdk-21", "java", Some("JAVA_VERSION=\"21.0.4\"\n"));
        // La raíz es el nivel 0: acá (raiz/a/b/jdk-8) está en el 3, el último que se mira.
        fake_java(&raiz.join("a").join("b"), "jdk-8", "java", Some("JAVA_VERSION=\"1.8.0_402\"\n"));
        // Un nivel más adentro: no se llega.
        fake_java(&raiz.join("a").join("b").join("c"), "jdk-25", "java", Some("JAVA_VERSION=\"25\"\n"));
        // La misma raíz dos veces y una que no existe: no duplica ni falla.
        let list = scan(&[raiz.clone(), raiz.clone(), base.join("no-existe")]);
        let versiones: Vec<i32> = list.iter().map(|j| j.major).collect();
        assert_eq!(versiones, vec![21, 17, 8], "{list:?}");
    }

    #[test]
    fn las_raices_del_sistema_incluyen_los_java_de_velin() {
        let paths = Paths::new(temp_dir("java-raices"));
        for os in [Os::Windows, Os::Linux, Os::MacOs] {
            let roots = system_roots(&paths, &Platform { os, arch: crate::services::platform::Arch::X64 });
            assert!(roots.contains(&paths.java_dir()), "{os:?}");
        }
        let linux = system_roots(&paths, &Platform { os: Os::Linux, arch: crate::services::platform::Arch::X64 });
        assert!(linux.contains(&PathBuf::from("/usr/lib/jvm")));
        // No revienta en este equipo, haya Java o no.
        let _ = scan_system(&paths);
    }
}
