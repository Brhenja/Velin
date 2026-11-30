use crate::canvas::{Canvas, Rect};
use crate::color::Color;
use crate::text::{FontId, TextEngine};

/// Las dos fuentes de la interfaz: la principal (la medieval, o la que se elija) y una "normal" para textos chicos.
#[derive(Clone, Copy, Debug)]
pub struct UiFonts {
    pub ui: FontId,
    pub plain: FontId,
}

/// Los colores de un tema (los mismos campos que los .json de `Assets\Themes`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiTheme {
    pub bg: Color,
    pub panel: Color,
    pub text: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub input_bg: Color,
    pub input_text: Color,
    pub button_top: Color,
    pub button_bottom: Color,
}

impl Default for UiTheme {
    /// El tema "Velin (medieval)".
    fn default() -> Self {
        UiTheme {
            bg: Color::rgb(0x3B, 0x27, 0x14),
            panel: Color::rgb(0x5A, 0x3D, 0x22),
            text: Color::rgb(0xF0, 0xE1, 0xC0),
            accent: Color::rgb(0xB9, 0x8A, 0x4F),
            accent_text: Color::rgb(0x2A, 0x1A, 0x0D),
            input_bg: Color::rgb(0xE8, 0xD9, 0xB5),
            input_text: Color::rgb(0x3D, 0x29, 0x14),
            button_top: Color::rgb(0x7D, 0x51, 0x28),
            button_bottom: Color::rgb(0x5A, 0x3D, 0x22),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    /// El botón principal (Jugar): con el color de acento.
    Primary,
    Normal,
}

#[derive(Clone, Debug)]
pub struct Button {
    pub rect: Rect,
    pub label: String,
    pub style: ButtonStyle,
    pub enabled: bool,
    pub hovered: bool,
    pub pressed: bool,
}

impl Button {
    pub fn new(rect: Rect, label: &str, style: ButtonStyle) -> Button {
        Button { rect, label: label.to_string(), style, enabled: true, hovered: false, pressed: false }
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme, size: f32) {
        let (mut top, mut bottom, mut fg) = match self.style {
            ButtonStyle::Primary => (theme.accent.brighter(0.12), theme.accent.darker(0.10), theme.accent_text),
            ButtonStyle::Normal => (theme.button_top, theme.button_bottom, theme.text),
        };
        if !self.enabled {
            top = top.mix(theme.bg, 0.55);
            bottom = bottom.mix(theme.bg, 0.55);
            fg = fg.mix(theme.bg, 0.55);
        } else if self.pressed {
            top = top.darker(0.18);
            bottom = bottom.darker(0.18);
        } else if self.hovered {
            top = top.brighter(0.15);
            bottom = bottom.brighter(0.15);
        }

        canvas.fill_rounded_gradient(self.rect, 5.0, top, bottom);
        canvas.stroke_rounded_rect(self.rect, 5.0, 1.0, bottom.darker(0.35));

        let scale = canvas.scale();
        let label = text.ellipsize(fonts.ui, &self.label, size, scale, self.rect.w - 12.0);
        text.draw_centered(canvas, fonts.ui, &label, self.rect, size, fg);
    }
}

/// Lista vertical con scroll y una fila elegida. Cada ítem es "línea principal" o "línea principal\nlínea de detalle".
#[derive(Clone, Debug)]
pub struct ListView {
    pub rect: Rect,
    pub items: Vec<String>,
    pub selected: Option<usize>,
    pub hovered: Option<usize>,
    /// Cuánto se bajó la lista (unidades lógicas).
    pub scroll: f32,
    pub row_height: f32,
    /// true = la línea principal se escribe con la fuente "normal" (para desplegables); false = con la principal de Velin.
    pub plain_main: bool,
}

impl ListView {
    pub fn new(rect: Rect, items: Vec<String>) -> ListView {
        let selected = if items.is_empty() { None } else { Some(0) };
        ListView { rect, items, selected, hovered: None, scroll: 0.0, row_height: 46.0, plain_main: false }
    }

    pub fn content_height(&self) -> f32 {
        self.items.len() as f32 * self.row_height
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height() - self.rect.h).max(0.0)
    }

    /// La fila que está debajo del punto (x, y), si hay.
    pub fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.rect.contains(x, y) {
            return None;
        }
        let index = ((y - self.rect.y + self.scroll) / self.row_height).floor();
        if index >= 0.0 && (index as usize) < self.items.len() {
            Some(index as usize)
        } else {
            None
        }
    }

    /// Actualiza la fila resaltada por el mouse. true si cambió (hay que volver a dibujar).
    pub fn set_hover(&mut self, x: f32, y: f32) -> bool {
        let new = self.row_at(x, y);
        let changed = new != self.hovered;
        self.hovered = new;
        changed
    }

    pub fn clear_hover(&mut self) -> bool {
        let changed = self.hovered.is_some();
        self.hovered = None;
        changed
    }

    /// Rueda del mouse: `lines` positivo = hacia arriba (como la rueda de winit). true si se movió.
    pub fn wheel(&mut self, lines: f32) -> bool {
        let new = (self.scroll - lines * self.row_height).clamp(0.0, self.max_scroll());
        let changed = (new - self.scroll).abs() > f32::EPSILON;
        self.scroll = new;
        changed
    }

    /// Hace scroll lo justo para que la fila `index` se vea completa.
    pub fn ensure_visible(&mut self, index: usize) {
        let top = index as f32 * self.row_height;
        let bottom = top + self.row_height;
        if top < self.scroll {
            self.scroll = top;
        } else if bottom > self.scroll + self.rect.h {
            self.scroll = bottom - self.rect.h;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme) {
        canvas.fill_rounded_rect(self.rect, 4.0, theme.input_bg);
        canvas.push_clip(self.rect);

        let scale = canvas.scale();
        let first = (self.scroll / self.row_height).floor().max(0.0) as usize;
        let last = (((self.scroll + self.rect.h) / self.row_height).ceil() as usize).min(self.items.len());

        for index in first..last {
            let row = Rect::new(self.rect.x, self.rect.y + index as f32 * self.row_height - self.scroll, self.rect.w, self.row_height);
            let selected = self.selected == Some(index);
            if selected {
                canvas.fill_rect(row, theme.accent);
            } else if self.hovered == Some(index) {
                canvas.fill_rect(row, Color::rgba(0, 0, 0, 0x18));
            }

            let (main_color, detail_color) = if selected {
                (theme.accent_text, theme.accent_text.mix(theme.accent, 0.35))
            } else {
                (theme.input_text, theme.input_text.mix(theme.input_bg, 0.45))
            };

            let mut parts = self.items[index].splitn(2, '\n');
            let name = parts.next().unwrap_or("");
            let detail = parts.next();

            let max_width = self.rect.w - 28.0;
            let main_font = if self.plain_main { fonts.plain } else { fonts.ui };
            let name = text.ellipsize(main_font, name, 13.0, scale, max_width);
            let name_y = if self.plain_main { row.y + (self.row_height - text.line_height(main_font, 13.0, scale)) / 2.0 } else { row.y + 6.0 };
            text.draw(canvas, main_font, &name, row.x + 10.0, name_y, 13.0, main_color);
            if let Some(detail) = detail {
                let detail = text.ellipsize(fonts.plain, detail, 10.5, scale, max_width);
                let y = row.y + 6.0 + text.line_height(fonts.ui, 13.0, scale);
                text.draw(canvas, fonts.plain, &detail, row.x + 10.0, y, 10.5, detail_color);
            }
        }
        canvas.pop_clip();

        // Barra de scroll.
        let max_scroll = self.max_scroll();
        if max_scroll > 0.0 {
            let thumb_h = (self.rect.h * self.rect.h / self.content_height()).max(20.0);
            let thumb_y = self.rect.y + (self.rect.h - thumb_h) * (self.scroll / max_scroll);
            let thumb = Rect::new(self.rect.right() - 7.0, thumb_y + 1.0, 4.0, thumb_h - 2.0);
            canvas.fill_rounded_rect(thumb, 2.0, theme.input_text.with_alpha(90));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::test_support::engine;

    fn items(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("Instancia {i}\n1.21.1 · Fabric")).collect()
    }

    #[test]
    fn la_lista_encuentra_la_fila_bajo_el_mouse() {
        let l = ListView::new(Rect::new(10.0, 10.0, 300.0, 100.0), items(10));
        assert_eq!(l.selected, Some(0));
        assert_eq!(l.row_at(20.0, 15.0), Some(0));
        assert_eq!(l.row_at(20.0, 10.0 + 46.0), Some(1));
        assert_eq!(l.row_at(5.0, 15.0), None); // fuera de la lista
        assert_eq!(l.row_at(20.0, 120.0), None);
        assert_eq!(ListView::new(Rect::new(0.0, 0.0, 10.0, 10.0), Vec::new()).selected, None);
    }

    #[test]
    fn el_scroll_se_limita_y_cambia_la_fila_visible() {
        let mut l = ListView::new(Rect::new(0.0, 0.0, 300.0, 100.0), items(10)); // contenido: 460, visible: 100
        assert_eq!(l.max_scroll(), 360.0);
        assert!(!l.wheel(1.0)); // ya está arriba de todo
        assert!(l.wheel(-2.0)); // dos filas hacia abajo
        assert_eq!(l.scroll, 92.0);
        assert_eq!(l.row_at(5.0, 5.0), Some(2)); // (5 + 92) / 46 = 2
        assert!(l.wheel(-100.0));
        assert_eq!(l.scroll, 360.0);
        assert!(!l.wheel(-1.0));

        let mut l = ListView::new(Rect::new(0.0, 0.0, 300.0, 100.0), items(10));
        l.ensure_visible(5);
        assert_eq!(l.scroll, 5.0 * 46.0 + 46.0 - 100.0);
        l.ensure_visible(0);
        assert_eq!(l.scroll, 0.0);

        let corta = ListView::new(Rect::new(0.0, 0.0, 300.0, 500.0), items(3));
        assert_eq!(corta.max_scroll(), 0.0);
    }

    #[test]
    fn el_hover_avisa_si_cambio() {
        let mut l = ListView::new(Rect::new(0.0, 0.0, 300.0, 100.0), items(5));
        assert!(l.set_hover(10.0, 10.0));
        assert!(!l.set_hover(20.0, 20.0)); // misma fila
        assert!(l.set_hover(10.0, 60.0));
        assert!(l.clear_hover());
        assert!(!l.clear_hover());
    }

    fn near(pixel: u32, color: Color, tolerance: i32) -> bool {
        let channels = [((pixel >> 16) & 0xFF) as i32, ((pixel >> 8) & 0xFF) as i32, (pixel & 0xFF) as i32];
        let expected = [color.r as i32, color.g as i32, color.b as i32];
        (0..3).all(|i| (channels[i] - expected[i]).abs() <= tolerance)
    }

    #[test]
    fn el_boton_primario_usa_el_color_de_acento() {
        let (mut text, font) = engine();
        let fonts = UiFonts { ui: font, plain: font };
        let theme = UiTheme::default();
        let mut buffer = vec![theme.bg.to_u32(); 220 * 60];
        let mut canvas = Canvas::new(&mut buffer, 220, 60, 1.0);

        let mut b = Button::new(Rect::new(10.0, 10.0, 200.0, 40.0), "Ok", ButtonStyle::Primary);
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        // A la izquierda del texto (centrado), el botón es del color de acento (con el degradado).
        assert!(near(canvas.pixel(20, 30), theme.accent, 30), "{:06X}", canvas.pixel(20, 30));
        // Afuera del botón sigue el fondo.
        assert_eq!(canvas.pixel(2, 30), theme.bg.to_u32());

        // Con el mouse encima se aclara; apretado se oscurece; deshabilitado se apaga hacia el fondo.
        let normal = canvas.pixel(20, 30) & 0xFF;
        b.hovered = true;
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        assert!((canvas.pixel(20, 30) & 0xFF) > normal);
        b.hovered = false;
        b.pressed = true;
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        assert!((canvas.pixel(20, 30) & 0xFF) < normal);
        b.pressed = false;
        b.enabled = false;
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        let apagado = canvas.pixel(20, 30);
        assert!(!near(apagado, theme.accent, 30), "{apagado:06X}");
    }

    #[test]
    fn la_lista_dibuja_la_fila_elegida_y_el_texto() {
        let (mut text, font) = engine();
        let fonts = UiFonts { ui: font, plain: font };
        let theme = UiTheme::default();
        let mut buffer = vec![theme.bg.to_u32(); 320 * 120];
        let mut canvas = Canvas::new(&mut buffer, 320, 120, 1.0);

        let mut l = ListView::new(Rect::new(10.0, 10.0, 300.0, 100.0), items(10));
        l.selected = Some(1);
        l.draw(&mut canvas, &mut text, fonts, &theme);

        // La fila 0 es del color de la lista, la fila 1 (elegida) del acento.
        assert!(near(canvas.pixel(300, 20), theme.input_bg, 2), "{:06X}", canvas.pixel(300, 20));
        assert!(near(canvas.pixel(300, 10 + 46 + 20), theme.accent, 2), "{:06X}", canvas.pixel(300, 10 + 46 + 20));
        // Hay texto en la primera fila (píxeles distintos del color de la lista, a la izquierda).
        let mut con_texto = 0;
        for x in 20..120 {
            for y in 14..40 {
                if !near(canvas.pixel(x, y), theme.input_bg, 2) {
                    con_texto += 1;
                }
            }
        }
        assert!(con_texto > 30, "{con_texto}");
        // Fuera de la lista no se dibujó nada.
        assert_eq!(canvas.pixel(5, 60), theme.bg.to_u32());
        assert_eq!(canvas.pixel(315, 60), theme.bg.to_u32());
    }
}
