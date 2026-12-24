//! Accesos directos de Windows (.lnk) que abren Velin y juegan una instancia: `Velin.exe --jugar "Nombre"`.

use std::path::{Path, PathBuf};

pub const PLAY_ARGUMENT: &str = "--jugar";

/// Lee `--jugar "Nombre"` (o `--play`) de los argumentos del programa. `None` si no está.
pub fn parse_play_argument(args: &[String]) -> Option<String> {
    args.windows(2).find(|w| w[0].eq_ignore_ascii_case(PLAY_ARGUMENT) || w[0].eq_ignore_ascii_case("--play")).map(|w| w[1].trim().to_string()).filter(|n| !n.is_empty())
}

/// Los argumentos que lleva el acceso directo (el nombre va entre comillas).
pub fn build_arguments(instance_name: &str) -> String {
    format!("{PLAY_ARGUMENT} \"{}\"", instance_name.replace('"', ""))
}

/// Un nombre de archivo válido en Windows para el acceso directo.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c) && !c.is_control()).collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim().to_string();
    if cleaned.is_empty() { "Velin".to_string() } else { cleaned }
}

/// Dónde se crea el acceso directo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    Desktop,
    StartMenu,
}

/// Crea `<escritorio o menú Inicio>\<instancia>.lnk` y devuelve su ruta. En Windows usa el objeto `WScript.Shell` que trae el sistema
/// (a través de PowerShell, que también trae): no hace falta ninguna librería. Los datos viajan en variables de entorno, así un nombre
/// raro no se mete en el comando, y las carpetas se piden al sistema (siguen funcionando si el Escritorio está en OneDrive).
pub fn create(instance_name: &str, place: Where, exe: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = "$d = [Environment]::GetFolderPath($env:VELIN_WHERE); New-Item -ItemType Directory -Force -Path $d | Out-Null; \
                      $p = Join-Path $d ($env:VELIN_NAME + '.lnk'); $s = New-Object -ComObject WScript.Shell; $l = $s.CreateShortcut($p); \
                      $l.TargetPath = $env:VELIN_EXE; $l.Arguments = $env:VELIN_ARGS; $l.WorkingDirectory = $env:VELIN_DIR; \
                      $l.IconLocation = $env:VELIN_EXE + ',0'; $l.Description = $env:VELIN_DESC; $l.Save(); Write-Output $p";
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
            .env("VELIN_WHERE", if place == Where::Desktop { "DesktopDirectory" } else { "Programs" })
            .env("VELIN_NAME", safe_file_name(instance_name))
            .env("VELIN_EXE", exe)
            .env("VELIN_ARGS", build_arguments(instance_name))
            .env("VELIN_DIR", exe.parent().unwrap_or(Path::new("")))
            .env("VELIN_DESC", format!("Velin: {instance_name}"))
            // Sin ventana de consola.
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("No se pudo usar PowerShell: {e}"))?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if output.status.success() && !path.is_empty() {
            Ok(PathBuf::from(path))
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (instance_name, place, exe);
        Err("Los accesos directos .lnk solo existen en Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn lee_el_argumento_de_jugar() {
        assert_eq!(parse_play_argument(&args(&["velin.exe", "--jugar", "Mi mundo"])).as_deref(), Some("Mi mundo"));
        assert_eq!(parse_play_argument(&args(&["velin.exe", "--PLAY", " X "])).as_deref(), Some("X"));
        assert_eq!(parse_play_argument(&args(&["velin.exe", "--jugar"])), None);
        assert_eq!(parse_play_argument(&args(&["velin.exe", "--jugar", "  "])), None);
        assert_eq!(parse_play_argument(&args(&["velin.exe"])), None);
    }

    #[test]
    fn argumentos_y_nombre_de_archivo() {
        assert_eq!(build_arguments("A \"B\""), "--jugar \"A B\"");
        assert_eq!(safe_file_name("Mi: mundo?."), "Mi mundo");
        assert_eq!(safe_file_name("???"), "Velin");
    }
}
