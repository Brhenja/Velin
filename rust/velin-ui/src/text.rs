use std::collections::HashMap;

use crate::canvas::{Canvas, Rect};
use crate::color::Color;

/// Identifica una fuente cargada en el `TextEngine`.
pub type FontId = usize;

struct Glyph {
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    advance: f32,
    coverage: Vec<u8>,
}

/// Dibuja texto: rasteriza las letras con `fontdue` y las guarda en una caché chica (para no calcular lo mismo en cada cuadro).
pub struct TextEngine {
    fonts: Vec<fontdue::Font>,
    cache: HashMap<(FontId, char, u32), Glyph>,
}

// La caché se vacía si crece de más (por ejemplo con un idioma con miles de caracteres): así la memoria nunca se dispara.
const MAX_CACHED_GLYPHS: usize = 3000;

impl TextEngine {
    pub fn new() -> TextEngine {
        TextEngine { fonts: Vec::new(), cache: HashMap::new() }
    }

    /// Carga una fuente (el contenido de un .ttf / .otf).
    pub fn add_font(&mut self, bytes: Vec<u8>) -> Result<FontId, String> {
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).map_err(|e| e.to_string())?;
        self.fonts.push(font);
        Ok(self.fonts.len() - 1)
    }

    pub fn font_count(&self) -> usize {
        self.fonts.len()
    }

    // Tamaño real en píxeles, cuantizado a 1/8 para que la caché se reutilice.
    fn quantize(px: f32) -> (u32, f32) {
        let key = (px.max(1.0) * 8.0).round() as u32;
        (key, key as f32 / 8.0)
    }

    fn ensure_glyph(&mut self, font: FontId, ch: char, key_px: u32, px: f32) {
        let key = (font, ch, key_px);
        if self.cache.contains_key(&key) {
            return;
        }
        if self.cache.len() >= MAX_CACHED_GLYPHS {
            self.cache.clear();
        }
        let (metrics, coverage) = self.fonts[font].rasterize(ch, px);
        self.cache.insert(
            key,
            Glyph { xmin: metrics.xmin, ymin: metrics.ymin, width: metrics.width, height: metrics.height, advance: metrics.advance_width, coverage },
        );
    }

    /// Alto de una línea de texto, en píxeles reales, para ese tamaño.
    fn line_metrics(&self, font: FontId, px: f32) -> (f32, f32) {
        match self.fonts[font].horizontal_line_metrics(px) {
            Some(m) => (m.ascent, m.new_line_size.max(px)),
            None => (px * 0.8, px * 1.2),
        }
    }

    /// Alto de una línea en unidades lógicas (`scale` = píxeles por unidad lógica).
    pub fn line_height(&self, font: FontId, size: f32, scale: f32) -> f32 {
        let (_, line) = self.line_metrics(font, size * scale);
        line / scale
    }

    /// Cuánto avanza el cursor al escribir ese carácter, en unidades lógicas.
    pub fn advance(&mut self, font: FontId, ch: char, size: f32, scale: f32) -> f32 {
        let (key_px, px) = Self::quantize(size * scale);
        self.ensure_glyph(font, ch, key_px, px);
        self.cache[&(font, ch, key_px)].advance / scale
    }

    /// Ancho del texto en unidades lógicas (el de la línea más ancha si hay saltos de línea).
    pub fn measure(&mut self, font: FontId, text: &str, size: f32, scale: f32) -> f32 {
        let (key_px, px) = Self::quantize(size * scale);
        let mut widest: f32 = 0.0;
        for line in text.split('\n') {
            let mut width = 0.0;
            for ch in line.chars() {
                self.ensure_glyph(font, ch, key_px, px);
                width += self.cache[&(font, ch, key_px)].advance;
            }
            widest = widest.max(width);
        }
        widest / scale
    }

    /// Acorta el texto con "..." para que entre en `max_width` (unidades lógicas).
    pub fn ellipsize(&mut self, font: FontId, text: &str, size: f32, scale: f32, max_width: f32) -> String {
        if self.measure(font, text, size, scale) <= max_width {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut keep = chars.len();
        while keep > 0 {
            keep -= 1;
            let candidate: String = chars[..keep].iter().collect::<String>() + "...";
            if self.measure(font, &candidate, size, scale) <= max_width {
                return candidate;
            }
        }
        "...".to_string()
    }

    /// Dibuja el texto con la esquina de arriba a la izquierda en (x, y) (unidades lógicas). Los '\n' pasan a la línea siguiente.
    pub fn draw(&mut self, canvas: &mut Canvas, font: FontId, text: &str, x: f32, y: f32, size: f32, color: Color) {
        let scale = canvas.scale();
        let (key_px, px) = Self::quantize(size * scale);
        let (ascent, line_height) = self.line_metrics(font, px);

        let mut baseline = y * scale + ascent;
        for line in text.split('\n') {
            let mut pen_x = x * scale;
            for ch in line.chars() {
                self.ensure_glyph(font, ch, key_px, px);
                let glyph = &self.cache[&(font, ch, key_px)];
                if glyph.width > 0 && glyph.height > 0 {
                    let left = pen_x.round() as i32 + glyph.xmin;
                    let top = baseline.round() as i32 - (glyph.height as i32 + glyph.ymin);
                    // Si la letra cae toda fuera del recorte (por ejemplo una fila de la lista que se fue del scroll), ni se recorre.
                    let (clip_x0, clip_y0, clip_x1, clip_y1) = canvas.clip_bounds();
                    let outside = left + glyph.width as i32 <= clip_x0
                        || left >= clip_x1
                        || top + glyph.height as i32 <= clip_y0
                        || top >= clip_y1;
                    for gy in 0..(if outside { 0 } else { glyph.height }) {
                        for gx in 0..glyph.width {
                            let value = glyph.coverage[gy * glyph.width + gx];
                            if value > 0 {
                                canvas.blend_pixel(left + gx as i32, top + gy as i32, color, value as f32 / 255.0);
                            }
                        }
                    }
                }
                pen_x += glyph.advance;
            }
            baseline += line_height;
        }
    }

    /// Texto de una línea centrado en el rectángulo (horizontal y verticalmente).
    pub fn draw_centered(&mut self, canvas: &mut Canvas, font: FontId, text: &str, rect: Rect, size: f32, color: Color) {
        let scale = canvas.scale();
        let width = self.measure(font, text, size, scale);
        let height = self.line_height(font, size, scale);
        let x = rect.x + (rect.w - width) / 2.0;
        let y = rect.y + (rect.h - height) / 2.0;
        self.draw(canvas, font, text, x, y, size, color);
    }
}

impl Default for TextEngine {
    fn default() -> Self {
        TextEngine::new()
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::{FontId, TextEngine};
    use std::path::PathBuf;

    /// La fuente medieval real del repo (se comparte con la versión en C#).
    pub fn font_bytes() -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("Velin").join("Assets").join("MedievalSharp.ttf");
        std::fs::read(path).expect("falta Velin/Assets/MedievalSharp.ttf")
    }

    pub fn engine() -> (TextEngine, FontId) {
        let mut e = TextEngine::new();
        let id = e.add_font(font_bytes()).unwrap();
        (e, id)
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{engine, font_bytes};
    use super::*;

    /// La fuente "normal" de la versión en Rust (Open Sans recortada): carga y trae acentos, eñes, polaco, turco y cirílico.
    #[test]
    fn la_fuente_normal_recortada_carga_y_tiene_los_acentos() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("assets").join("OpenSans-Latin.ttf");
        let bytes = std::fs::read(&path).expect("falta rust/assets/OpenSans-Latin.ttf");
        assert!(bytes.len() < 100_000, "la fuente recortada pesa {} bytes", bytes.len());
        let mut e = TextEngine::new();
        let f = e.add_font(bytes).unwrap();
        for texto in ["Ñandú, camión, ¿qué?", "Zażółć gęślą", "Işık ğüş", "Привіт, світе", "Jugar · Mods…"] {
            assert!(e.measure(f, texto, 12.0, 1.0) > 20.0, "{texto}");
        }
    }

    #[test]
    fn rechaza_una_fuente_invalida() {
        let mut e = TextEngine::new();
        assert!(e.add_font(vec![1, 2, 3]).is_err());
        assert_eq!(e.font_count(), 0);
    }

    #[test]
    fn mide_el_texto() {
        let (mut e, f) = engine();
        let corto = e.measure(f, "Hola", 14.0, 1.0);
        let largo = e.measure(f, "Hola, mundo de Velin", 14.0, 1.0);
        assert!(corto > 10.0, "{corto}");
        assert!(largo > corto * 2.0, "{largo} vs {corto}");
        assert_eq!(e.measure(f, "", 14.0, 1.0), 0.0);
        // Con varias líneas se toma la más ancha.
        let dos = e.measure(f, "Hola\nHola, mundo de Velin", 14.0, 1.0);
        assert!((dos - largo).abs() < 0.01, "{dos} vs {largo}");
        // A doble escala el ancho lógico es el mismo.
        let doble = e.measure(f, "Hola", 14.0, 2.0);
        assert!((doble - corto).abs() < corto * 0.1, "{doble} vs {corto}");
        assert!(e.line_height(f, 14.0, 1.0) >= 14.0);
    }

    #[test]
    fn dibuja_letras_dentro_de_su_zona() {
        let (mut e, f) = engine();
        let fondo = Color::rgb(0, 0, 0);
        let mut b = vec![fondo.to_u32(); 200 * 60];
        let mut c = Canvas::new(&mut b, 200, 60, 1.0);
        e.draw(&mut c, f, "Hola", 10.0, 10.0, 20.0, Color::rgb(255, 255, 255));

        let mut cambiados = 0;
        let mut fuera = 0;
        for y in 0..60 {
            for x in 0..200 {
                if c.pixel(x, y) != fondo.to_u32() {
                    cambiados += 1;
                    if y < 8 || y > 45 || x < 8 || x > 120 {
                        fuera += 1;
                    }
                }
            }
        }
        assert!(cambiados > 50, "se pintaron {cambiados} píxeles");
        assert_eq!(fuera, 0, "hay píxeles fuera de la zona del texto");
    }

    #[test]
    fn el_texto_centrado_queda_en_el_medio() {
        let (mut e, f) = engine();
        let fondo = Color::rgb(0, 0, 0);
        let mut b = vec![fondo.to_u32(); 200 * 60];
        let mut c = Canvas::new(&mut b, 200, 60, 1.0);
        e.draw_centered(&mut c, f, "Jugar", Rect::new(0.0, 0.0, 200.0, 60.0), 20.0, Color::rgb(255, 255, 255));

        let (mut min_x, mut max_x) = (i32::MAX, i32::MIN);
        for y in 0..60 {
            for x in 0..200 {
                if c.pixel(x, y) != fondo.to_u32() {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        assert!(max_x > min_x, "no se dibujó nada");
        let centro = (min_x + max_x) as f32 / 2.0;
        assert!((centro - 100.0).abs() < 8.0, "el centro del texto está en {centro}");
    }

    #[test]
    fn acorta_con_puntos_suspensivos() {
        let (mut e, f) = engine();
        let texto = "Un nombre de instancia demasiado largo para entrar";
        let completo = e.measure(f, texto, 14.0, 1.0);
        assert_eq!(e.ellipsize(f, texto, 14.0, 1.0, completo + 1.0), texto);

        let corto = e.ellipsize(f, texto, 14.0, 1.0, 100.0);
        assert!(corto.ends_with("..."), "{corto}");
        assert!(corto.chars().count() < texto.chars().count());
        assert!(e.measure(f, &corto, 14.0, 1.0) <= 100.0);
        assert_eq!(e.ellipsize(f, texto, 14.0, 1.0, 0.5), "...");
    }
}
