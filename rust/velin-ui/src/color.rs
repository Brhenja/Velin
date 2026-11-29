/// Un color RGBA de 8 bits por canal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }

    /// "#RRGGBB" o "#RRGGBBAA" (con o sin el numeral). None si no es un color válido.
    pub fn from_hex(text: &str) -> Option<Color> {
        let hex = text.trim().trim_start_matches('#');
        if !hex.is_ascii() || (hex.len() != 6 && hex.len() != 8) {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        let a = if hex.len() == 8 { u8::from_str_radix(&hex[6..8], 16).ok()? } else { 255 };
        Some(Color { r, g, b, a })
    }

    pub fn with_alpha(self, a: u8) -> Color {
        Color { a, ..self }
    }

    /// Mezcla con blanco: 0.0 = igual, 1.0 = blanco.
    pub fn brighter(self, amount: f32) -> Color {
        self.mix(Color::rgb(255, 255, 255), amount)
    }

    /// Mezcla con negro: 0.0 = igual, 1.0 = negro.
    pub fn darker(self, amount: f32) -> Color {
        self.mix(Color::rgb(0, 0, 0), amount)
    }

    /// Mezcla con otro color: t = 0.0 es este color, t = 1.0 es `other`. El alfa se queda con el de este color.
    pub fn mix(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| -> u8 { (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8 };
        Color { r: lerp(self.r, other.r), g: lerp(self.g, other.g), b: lerp(self.b, other.b), a: self.a }
    }

    /// Formato del búfer de la ventana: 0x00RRGGBB.
    pub fn to_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }
}

/// Pinta `src` encima del píxel `dst` (0x00RRGGBB). `coverage` (0.0 a 1.0) se multiplica por el alfa del color: sirve para los bordes suaves.
pub fn blend(dst: u32, src: Color, coverage: f32) -> u32 {
    let alpha = ((src.a as f32 / 255.0) * coverage).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return dst;
    }
    if alpha >= 0.999 {
        return src.to_u32();
    }
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let r = (dr + (src.r as f32 - dr) * alpha).round() as u32;
    let g = (dg + (src.g as f32 - dg) * alpha).round() as u32;
    let b = (db + (src.b as f32 - db) * alpha).round() as u32;
    (r << 16) | (g << 8) | b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_colores_hexadecimales() {
        assert_eq!(Color::from_hex("#3B2714"), Some(Color::rgb(0x3B, 0x27, 0x14)));
        assert_eq!(Color::from_hex(" ffffff "), Some(Color::rgb(255, 255, 255)));
        assert_eq!(Color::from_hex("#00000018"), Some(Color::rgba(0, 0, 0, 0x18)));
        assert_eq!(Color::from_hex("#12345"), None);
        assert_eq!(Color::from_hex("#GGGGGG"), None);
        assert_eq!(Color::from_hex(""), None);
    }

    #[test]
    fn aclara_oscurece_y_mezcla() {
        let c = Color::rgb(100, 100, 100);
        assert_eq!(c.brighter(0.0), c);
        assert_eq!(c.brighter(1.0), Color::rgb(255, 255, 255));
        assert_eq!(c.darker(1.0), Color::rgb(0, 0, 0));
        assert_eq!(c.darker(0.5), Color::rgb(50, 50, 50));
        assert_eq!(Color::rgb(0, 0, 0).mix(Color::rgb(200, 100, 50), 0.5), Color::rgb(100, 50, 25));
    }

    #[test]
    fn formato_del_bufer() {
        assert_eq!(Color::rgb(1, 2, 3).to_u32(), 0x010203);
        assert_eq!(Color::rgba(1, 2, 3, 99).to_u32(), 0x010203);
    }

    #[test]
    fn mezcla_de_pixeles() {
        let fondo = 0x000000;
        let blanco = Color::rgb(255, 255, 255);
        assert_eq!(blend(fondo, blanco, 1.0), 0xFFFFFF);
        assert_eq!(blend(fondo, blanco, 0.0), fondo);
        assert_eq!(blend(fondo, blanco, 0.5), 0x808080);
        assert_eq!(blend(fondo, blanco.with_alpha(0), 1.0), fondo);
        assert_eq!(blend(0xFF0000, Color::rgba(0, 0, 255, 128), 1.0), 0x7F0080);
    }
}
