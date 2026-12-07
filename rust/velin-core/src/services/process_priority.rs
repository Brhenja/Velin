//! Prioridad con la que Windows le da CPU al proceso de Minecraft. Se elige al lanzarlo (no cambia nada del resto del sistema).
//!
//! Ojo: subirla no hace que el juego "ande más rápido" por sí sola; solo sirve cuando hay OTROS programas compitiendo por el procesador
//! (navegador, antivirus...). "Alta" puede dejar sin CPU al sonido, al escritorio y a todo lo demás, así que el valor por defecto es
//! `Normal` y no se ofrece "tiempo real". En Linux y macOS por ahora no se aplica (subir la prioridad ahí pide permisos de administrador).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProcessPriority {
    #[default]
    Normal,
    /// "Superior a lo normal": la opción moderada.
    AboveNormal,
    High,
}

impl ProcessPriority {
    /// Lee el texto de `settings.json` (`GamePriority`) o de la consola: `normal`, `above` / `superior`, `high` / `alta`.
    /// `None` si no se entiende.
    pub fn parse(text: &str) -> Option<ProcessPriority> {
        match text.trim().to_lowercase().as_str() {
            "" | "normal" => Some(ProcessPriority::Normal),
            "above" | "abovenormal" | "above_normal" | "superior" | "superior-a-lo-normal" => Some(ProcessPriority::AboveNormal),
            "high" | "alta" => Some(ProcessPriority::High),
            _ => None,
        }
    }

    /// Como `parse`, pero lo que no se entiende es `Normal` (un `settings.json` mal escrito no puede romper el arranque).
    pub fn from_setting(text: &str) -> ProcessPriority {
        ProcessPriority::parse(text).unwrap_or_default()
    }

    /// El texto que se guarda en `settings.json`.
    pub fn setting_name(self) -> &'static str {
        match self {
            ProcessPriority::Normal => "normal",
            ProcessPriority::AboveNormal => "above",
            ProcessPriority::High => "high",
        }
    }

    /// La bandera de `CreateProcess` que corresponde. `Normal` también pide su clase a propósito: si no se pidiera ninguna, el juego
    /// heredaría la prioridad de quien lo lanza (que podría estar baja).
    pub fn windows_flag(self) -> u32 {
        match self {
            ProcessPriority::Normal => 0x0000_0020, // NORMAL_PRIORITY_CLASS
            ProcessPriority::AboveNormal => 0x0000_8000, // ABOVE_NORMAL_PRIORITY_CLASS
            ProcessPriority::High => 0x0000_0080,        // HIGH_PRIORITY_CLASS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_entienden_los_nombres_en_castellano_e_ingles() {
        for (text, expected) in [
            ("", ProcessPriority::Normal),
            ("normal", ProcessPriority::Normal),
            ("  NORMAL ", ProcessPriority::Normal),
            ("above", ProcessPriority::AboveNormal),
            ("AboveNormal", ProcessPriority::AboveNormal),
            ("superior", ProcessPriority::AboveNormal),
            ("high", ProcessPriority::High),
            ("alta", ProcessPriority::High),
        ] {
            assert_eq!(ProcessPriority::parse(text), Some(expected), "{text:?}");
        }
        assert_eq!(ProcessPriority::parse("realtime"), None); // tiempo real no existe a propósito
        assert_eq!(ProcessPriority::parse("tiempo real"), None);
        assert_eq!(ProcessPriority::from_setting("realtime"), ProcessPriority::Normal);
        assert_eq!(ProcessPriority::default(), ProcessPriority::Normal);
    }

    #[test]
    fn el_nombre_que_se_guarda_vuelve_a_leerse_y_las_banderas_son_las_de_windows() {
        for p in [ProcessPriority::Normal, ProcessPriority::AboveNormal, ProcessPriority::High] {
            assert_eq!(ProcessPriority::parse(p.setting_name()), Some(p));
        }
        assert_eq!(ProcessPriority::Normal.windows_flag(), 0x20);
        assert_eq!(ProcessPriority::AboveNormal.windows_flag(), 0x8000);
        assert_eq!(ProcessPriority::High.windows_flag(), 0x80);
    }
}
