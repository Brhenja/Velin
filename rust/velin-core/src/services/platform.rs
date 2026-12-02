use crate::models::version_manifest::MojangRule;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    MacOs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X64,
    X86,
    Arm64,
}

/// El sistema donde corre Velin. Mojang decide qué librerías y qué nativos hacen falta según esto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    pub arch: Arch,
}

impl Platform {
    pub fn current() -> Platform {
        let os = if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        };
        let arch = if cfg!(target_arch = "aarch64") {
            Arch::Arm64
        } else if cfg!(target_arch = "x86") {
            Arch::X86
        } else {
            Arch::X64
        };
        Platform { os, arch }
    }

    /// El nombre que usa Mojang en sus reglas.
    pub fn mojang_os_name(&self) -> &'static str {
        match self.os {
            Os::Windows => "windows",
            Os::Linux => "linux",
            Os::MacOs => "osx",
        }
    }

    pub fn adoptium_os(&self) -> &'static str {
        match self.os {
            Os::Windows => "windows",
            Os::Linux => "linux",
            Os::MacOs => "mac",
        }
    }

    pub fn adoptium_arch(&self) -> &'static str {
        match self.arch {
            Arch::X64 => "x64",
            Arch::X86 => "x32",
            Arch::Arm64 => "aarch64",
        }
    }

    /// El ejecutable de Java para el juego (en Windows sin consola).
    pub fn game_java_name(&self) -> &'static str {
        match self.os {
            Os::Windows => "javaw.exe",
            _ => "java",
        }
    }

    /// El ejecutable de Java con consola (para los instaladores).
    pub fn console_java_name(&self) -> &'static str {
        match self.os {
            Os::Windows => "java.exe",
            _ => "java",
        }
    }

    /// El separador del classpath.
    pub fn classpath_separator(&self) -> &'static str {
        match self.os {
            Os::Windows => ";",
            _ => ":",
        }
    }

    fn arch_matches(&self, rule_arch: &str) -> bool {
        match self.arch {
            Arch::X64 => matches!(rule_arch, "x64" | "amd64" | "x86_64"),
            Arch::Arm64 => matches!(rule_arch, "arm64" | "aarch64"),
            Arch::X86 => rule_arch == "x86",
        }
    }
}

/// Las reglas de Mojang: sin reglas se permite; con reglas, gana la última que coincide con este sistema. Las versiones modernas traen
/// nativos para varias arquitecturas con una regla de arquitectura: solo cuentan las sin arquitectura o la de este sistema.
pub fn rule_allows(rules: Option<&[MojangRule]>, platform: &Platform) -> bool {
    let rules = match rules {
        Some(r) if !r.is_empty() => r,
        _ => return true,
    };
    let mut allowed = false;
    for rule in rules {
        let (os_matches, arch_matches) = match &rule.os {
            None => (true, true),
            Some(os) => {
                let name_ok = os.name.as_deref().map(|n| n.is_empty() || n == platform.mojang_os_name()).unwrap_or(true);
                let arch_ok = os.arch.as_deref().map(|a| a.is_empty() || platform.arch_matches(a)).unwrap_or(true);
                (name_ok, arch_ok)
            }
        };
        if os_matches && arch_matches {
            allowed = rule.action == "allow";
        }
    }
    allowed
}

/// "group:artifact:version[:clasificador]" -> "group/con/barras/artifact/version/artifact-version[-clasificador].jar"
pub fn maven_name_to_path(maven_name: &str) -> String {
    let parts: Vec<&str> = maven_name.split(':').collect();
    if parts.len() < 3 {
        return maven_name.to_string();
    }
    let group = parts[0].replace('.', "/");
    let classifier = if parts.len() > 3 { format!("-{}", parts[3]) } else { String::new() };
    format!("{group}/{a}/{v}/{a}-{v}{classifier}.jar", a = parts[1], v = parts[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::version_manifest::MojangOsRule;

    const WINDOWS: Platform = Platform { os: Os::Windows, arch: Arch::X64 };
    const LINUX: Platform = Platform { os: Os::Linux, arch: Arch::X64 };
    const MAC: Platform = Platform { os: Os::MacOs, arch: Arch::Arm64 };

    fn rule(action: &str, os: Option<&str>, arch: Option<&str>) -> MojangRule {
        MojangRule {
            action: action.to_string(),
            os: if os.is_none() && arch.is_none() { None } else { Some(MojangOsRule { name: os.map(|s| s.to_string()), arch: arch.map(|s| s.to_string()) }) },
        }
    }

    #[test]
    fn sin_reglas_se_permite() {
        assert!(rule_allows(None, &WINDOWS));
        assert!(rule_allows(Some(&[]), &WINDOWS));
    }

    #[test]
    fn gana_la_ultima_regla_que_coincide() {
        // "Permitido en todos menos en macOS": la clásica de las librerías.
        let rules = [rule("allow", None, None), rule("disallow", Some("osx"), None)];
        assert!(rule_allows(Some(&rules), &WINDOWS));
        assert!(rule_allows(Some(&rules), &LINUX));
        assert!(!rule_allows(Some(&rules), &MAC));
        // Solo en Windows.
        let solo_windows = [rule("allow", Some("windows"), None)];
        assert!(rule_allows(Some(&solo_windows), &WINDOWS));
        assert!(!rule_allows(Some(&solo_windows), &LINUX));
        // Ninguna regla coincide: no se permite.
        let solo_mac = [rule("allow", Some("osx"), None)];
        assert!(!rule_allows(Some(&solo_mac), &WINDOWS));
    }

    #[test]
    fn las_reglas_de_arquitectura() {
        let x86 = [rule("allow", Some("windows"), Some("x86"))];
        assert!(!rule_allows(Some(&x86), &WINDOWS)); // los nativos de 32 bits no cuentan en 64
        let x64 = [rule("allow", Some("windows"), Some("x64"))];
        assert!(rule_allows(Some(&x64), &WINDOWS));
        let arm = [rule("allow", Some("osx"), Some("arm64"))];
        assert!(rule_allows(Some(&arm), &MAC));
        assert!(!rule_allows(Some(&arm), &LINUX));
    }

    #[test]
    fn rutas_de_maven() {
        assert_eq!(maven_name_to_path("net.fabricmc:fabric-loader:0.16.0"), "net/fabricmc/fabric-loader/0.16.0/fabric-loader-0.16.0.jar");
        assert_eq!(maven_name_to_path("org.lwjgl:lwjgl:3.3.3:natives-windows"), "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar");
        assert_eq!(maven_name_to_path("raro"), "raro");
    }

    #[test]
    fn nombres_por_sistema() {
        assert_eq!((WINDOWS.game_java_name(), WINDOWS.console_java_name(), WINDOWS.classpath_separator()), ("javaw.exe", "java.exe", ";"));
        assert_eq!((LINUX.game_java_name(), LINUX.console_java_name(), LINUX.classpath_separator()), ("java", "java", ":"));
        assert_eq!((WINDOWS.adoptium_os(), WINDOWS.adoptium_arch(), MAC.adoptium_os(), MAC.adoptium_arch()), ("windows", "x64", "mac", "aarch64"));
        let _ = Platform::current();
    }
}
