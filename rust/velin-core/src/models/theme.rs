use serde::{Deserialize, Serialize};

/// Un tema completo. Mismo formato que los `.json` de `Assets\Themes` (y de `data\themes`) de la versión en C#.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ThemeDefinition {
    pub name: String,
    pub bg_dark: String,
    pub bg_light: String,
    pub control_bg: String,
    pub control_text: String,
    pub input_bg: String,
    pub input_text: String,
    pub accent: String,
    pub button_text_on_accent: String,
    pub title_bar_bg: String,
    pub title_bar_text: String,
    pub progress_bar_color: String,
    pub button_gradient_top: String,
    pub button_gradient_bottom: String,
    pub use_medieval_font: bool,
    /// Redondeo de botones y menús (solo lo usa Velin 2.0; el C# lo ignora).
    pub corner_radius: u8,
    /// Brillo del color de acento en botones y barra, y botones algo transparentes (solo Velin 2.0).
    pub glow: bool,
}

impl Default for ThemeDefinition {
    fn default() -> Self {
        ThemeDefinition {
            name: "Velin".into(),
            bg_dark: "#3B2714".into(),
            bg_light: "#6B4423".into(),
            control_bg: "#5A3D22".into(),
            control_text: "#F0E1C0".into(),
            input_bg: "#E8D9B5".into(),
            input_text: "#3D2914".into(),
            accent: "#B98A4F".into(),
            button_text_on_accent: "#2A1A0D".into(),
            title_bar_bg: "#2A1A0D".into(),
            title_bar_text: "#F0E1C0".into(),
            progress_bar_color: "#C8A165".into(),
            button_gradient_top: "#7D5128".into(),
            button_gradient_bottom: "#5A3D22".into(),
            use_medieval_font: true,
            corner_radius: 0,
            glow: false,
        }
    }
}

/// Convierte "#RRGGBB" (o "RRGGBB") en sus tres componentes. None si no es un color válido.
pub fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}
