use crate::canvas::{Canvas, Rect};
use crate::color::Color;
use crate::icons::{draw_icon, IconKind};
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
    /// Redondeo de botones y menús.
    pub radius: u8,
    /// Brillos del color de acento y botones algo transparentes.
    pub glow: bool,
    /// Los dos extremos del degradé del fondo (`BgDark` y `BgLight` del tema).
    pub bg: Color,
    pub bg_light: Color,
    pub panel: Color,
    pub text: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub input_bg: Color,
    pub input_text: Color,
    pub button_top: Color,
    pub button_bottom: Color,
    pub title_bar_bg: Color,
    pub title_bar_text: Color,
    pub progress: Color,
}

impl Default for UiTheme {
    /// El tema "Velin (medieval)".
    fn default() -> Self {
        UiTheme {
            radius: 0,
            glow: false,
            bg: Color::rgb(0x3B, 0x27, 0x14),
            bg_light: Color::rgb(0x6B, 0x44, 0x23),
            panel: Color::rgb(0x5A, 0x3D, 0x22),
            text: Color::rgb(0xF0, 0xE1, 0xC0),
            accent: Color::rgb(0xB9, 0x8A, 0x4F),
            accent_text: Color::rgb(0x2A, 0x1A, 0x0D),
            input_bg: Color::rgb(0xE8, 0xD9, 0xB5),
            input_text: Color::rgb(0x3D, 0x29, 0x14),
            button_top: Color::rgb(0x7D, 0x51, 0x28),
            button_bottom: Color::rgb(0x5A, 0x3D, 0x22),
            title_bar_bg: Color::rgb(0x2A, 0x1A, 0x0D),
            title_bar_text: Color::rgb(0xF0, 0xE1, 0xC0),
            progress: Color::rgb(0xC8, 0xA1, 0x65),
        }
    }
}

impl UiTheme {
    /// El redondeo de una pieza: el propio de siempre, salvo que el tema pida esquinas redondeadas.
    pub fn corner(&self, usual: f32) -> f32 {
        if self.radius > 0 { f32::from(self.radius) * 0.75 } else { usual }
    }

    /// ¿El color es claro? (misma cuenta que la versión en C#: luminancia mayor a 150)
    pub fn is_light(color: Color) -> bool {
        0.299 * color.r as f32 + 0.587 * color.g as f32 + 0.114 * color.b as f32 > 150.0
    }
}

/// Suma (o resta) `amount` a cada canal, sin pasarse de 0 a 255 (el `Lighten` / `Darken` de la versión en C#).
fn shift(color: Color, amount: i32) -> Color {
    let f = |c: u8| (c as i32 + amount).clamp(0, 255) as u8;
    Color { r: f(color.r), g: f(color.g), b: f(color.b), a: color.a }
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
    pub icon: Option<IconKind>,
    /// Tamaño del texto (14 por defecto; el botón Jugar lo usa más grande).
    pub font_size: f32,
    pub style: ButtonStyle,
    pub enabled: bool,
    /// false = no se dibuja ni recibe clics (por ejemplo el botón Cancelar, que solo aparece mientras se lanza el juego).
    pub visible: bool,
    pub hovered: bool,
    pub pressed: bool,
    /// Mientras se ilumina o se apaga: cuánto del resaltado se ve (0 a 1). `None` = quieto.
    pub fade: Option<f32>,
}

impl Button {
    pub fn new(rect: Rect, label: &str, style: ButtonStyle) -> Button {
        Button { rect, label: label.to_string(), icon: None, font_size: 12.7, style, enabled: true, visible: true, hovered: false, pressed: false, fade: None }
    }

    /// El resaltado al que tiene que llegar.
    pub fn glow_target(&self) -> f32 {
        if self.enabled && (self.hovered || self.pressed) { 1.0 } else { 0.0 }
    }

    pub fn with_font_size(mut self, size: f32) -> Button {
        self.font_size = size;
        self
    }

    /// Con el ícono (si tiene) a la izquierda del texto, o solo y centrado si no hay texto.
    pub fn with_icon(mut self, icon: IconKind) -> Button {
        self.icon = Some(icon);
        self
    }

    /// El aspecto de los botones de la versión en C#: degradé vertical del tema, borde de 1 px del color de acento y esquinas rectas.
    /// Al pasar el mouse se aclara (en temas oscuros) o se oscurece (en claros); deshabilitado se ve apagado.
    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme, size: f32) {
        let (mut top, mut bottom) = (theme.button_top, theme.button_bottom);
        let mut fg = theme.text;
        let mut border = theme.accent;
        if !self.enabled {
            fg = theme.text.mix(bottom, 0.55);
            border = theme.accent.mix(bottom, 0.6);
        } else {
            let glow = self.fade.unwrap_or_else(|| self.glow_target());
            if glow > 0.0 {
                let lit = |c: Color| if UiTheme::is_light(c) { shift(c, -28) } else { shift(c, 34) };
                top = top.mix(lit(top), glow);
                bottom = bottom.mix(lit(bottom), glow);
                border = border.mix(border.brighter(0.35), glow);
            }
        }

        let radius = f32::from(theme.radius);
        if theme.glow {
            (top, bottom) = (top.with_alpha(0xD0), bottom.with_alpha(0xD0));
        }
        canvas.fill_rounded_gradient(self.rect, radius, top, bottom);
        if theme.glow && self.enabled {
            // El brillo va hacia adentro, así no se sale de la zona que se redibuja.
            let lit = self.fade.unwrap_or_else(|| self.glow_target());
            let strength = if self.style == ButtonStyle::Primary { 0.5 + 0.5 * lit } else { lit };
            if strength > 0.0 {
                for (inset, alpha) in [(1.0, 90.0), (2.5, 50.0), (4.0, 24.0)] {
                    let color = theme.accent.with_alpha((alpha * strength) as u8);
                    canvas.stroke_rounded_rect(self.rect.inset(inset), (radius - inset).max(0.0), 1.5, color);
                }
            }
        }

        let scale = canvas.scale();
        match self.icon {
            Some(icon) => {
                let icon_size = (self.rect.h * 0.55).max(12.0);
                let has_text = !self.label.is_empty();
                let text_width = if has_text { text.measure(fonts.ui, &self.label, size, scale) } else { 0.0 };
                let gap = if has_text { (icon_size / 3.0).max(6.0) } else { 0.0 };
                let total = icon_size + gap + text_width;
                let left = self.rect.x + ((self.rect.w - total) / 2.0).max(6.0);
                let icon_rect = Rect::new(left, self.rect.y + (self.rect.h - icon_size) / 2.0, icon_size, icon_size);
                draw_icon(canvas, icon, icon_rect, fg);
                if has_text {
                    let text_x = left + icon_size + gap;
                    let label = text.ellipsize(fonts.ui, &self.label, size, scale, (self.rect.right() - 4.0 - text_x).max(1.0));
                    let y = self.rect.y + (self.rect.h - text.line_height(fonts.ui, size, scale)) / 2.0;
                    text.draw(canvas, fonts.ui, &label, text_x, y, size, fg);
                    text.draw(canvas, fonts.ui, &label, text_x + 0.6, y, size, fg);
                }
            }
            None => {
                let label = text.ellipsize(fonts.ui, &self.label, size, scale, self.rect.w - 12.0);
                text.draw_centered(canvas, fonts.ui, &label, self.rect, size, fg);
                text.draw_centered(canvas, fonts.ui, &label, Rect::new(self.rect.x + 0.6, self.rect.y, self.rect.w, self.rect.h), size, fg);
            }
        }
        canvas.stroke_rounded_rect(self.rect, radius, 1.0, border);
    }
}

/// La barra de progreso de la versión en C#: fondo del panel, relleno con el color de progreso y borde de acento.
#[derive(Clone, Debug)]
pub struct ProgressBar {
    pub rect: Rect,
    /// 0.0 a 1.0.
    pub value: f32,
    /// Posición (0 a 1) del brillo que recorre lo llenado mientras se trabaja. `None` = sin brillo.
    pub shine: Option<f32>,
}

impl ProgressBar {
    pub fn new(rect: Rect) -> ProgressBar {
        ProgressBar { rect, value: 0.0, shine: None }
    }

    pub fn draw(&self, canvas: &mut Canvas, theme: &UiTheme) {
        canvas.fill_rounded_rect(self.rect, theme.corner(0.0), theme.panel);
        let filled = (self.rect.w * self.value.clamp(0.0, 1.0)).floor();
        if filled > 0.0 {
            canvas.fill_rounded_rect(Rect::new(self.rect.x, self.rect.y, filled, self.rect.h), theme.corner(0.0), theme.progress);
            if theme.glow {
                let shine = Color::rgba(255, 255, 255, 0x50);
                canvas.fill_rect(Rect::new(self.rect.x, self.rect.y, filled, 2.0), shine);
            }
            if let Some(phase) = self.shine {
                const BAND: f32 = 90.0;
                let x = self.rect.x - BAND + (filled + BAND) * phase;
                canvas.push_clip(Rect::new(self.rect.x, self.rect.y, filled, self.rect.h));
                canvas.fill_rect(Rect::new(x, self.rect.y, BAND, self.rect.h), Color::rgba(255, 255, 255, 0x38));
                canvas.fill_rect(Rect::new(x + BAND * 0.3, self.rect.y, BAND * 0.4, self.rect.h), Color::rgba(255, 255, 255, 0x38));
                canvas.pop_clip();
            }
        }
        canvas.stroke_rounded_rect(self.rect, theme.corner(0.0), 1.0, theme.accent);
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
    /// true = el aspecto de la lista de instancias de la versión en C#: fondo del panel, esquinas rectas con borde, texto del tema,
    /// título en "negrita" y detalle más chico, y sin resaltar la fila al pasar el mouse. (Con `row_height` = 38.)
    pub panel_style: bool,
}

impl ListView {
    pub fn new(rect: Rect, items: Vec<String>) -> ListView {
        let selected = if items.is_empty() { None } else { Some(0) };
        ListView { rect, items, selected, hovered: None, scroll: 0.0, row_height: 46.0, plain_main: false, panel_style: false }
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
        if self.panel_style {
            canvas.fill_rect(self.rect, theme.panel);
        } else {
            canvas.fill_rounded_rect(self.rect, theme.corner(4.0), theme.input_bg);
        }
        canvas.push_clip(self.rect);

        let scale = canvas.scale();
        let first = (self.scroll / self.row_height).floor().max(0.0) as usize;
        let last = (((self.scroll + self.rect.h) / self.row_height).ceil() as usize).min(self.items.len());

        for index in first..last {
            let row = Rect::new(self.rect.x, self.rect.y + index as f32 * self.row_height - self.scroll, self.rect.w, self.row_height);
            let selected = self.selected == Some(index);
            if selected && theme.radius > 0 {
                canvas.fill_rounded_rect(row.inset(2.0), theme.corner(0.0), theme.accent);
            } else if selected {
                canvas.fill_rect(row, theme.accent);
            } else if !self.panel_style && self.hovered == Some(index) {
                canvas.fill_rect(row, Color::rgba(0, 0, 0, 0x18));
            }

            let (main_color, detail_color) = if selected {
                (theme.accent_text, theme.accent_text.mix(theme.accent, 0.35))
            } else if self.panel_style {
                (theme.text, theme.text.mix(theme.panel, 0.35))
            } else {
                (theme.input_text, theme.input_text.mix(theme.input_bg, 0.45))
            };

            let mut parts = self.items[index].splitn(2, '\n');
            let name = parts.next().unwrap_or("");
            let detail = parts.next();

            if self.panel_style {
                let max_width = self.rect.w - 16.0;
                let name = text.ellipsize(fonts.plain, name, 12.0, scale, max_width);
                text.draw(canvas, fonts.plain, &name, row.x + 6.0, row.y + 3.0, 12.0, main_color);
                text.draw(canvas, fonts.plain, &name, row.x + 6.6, row.y + 3.0, 12.0, main_color); // segunda pasada: "negrita"
                if let Some(detail) = detail {
                    let detail = text.ellipsize(fonts.plain, detail, 10.0, scale, max_width);
                    text.draw(canvas, fonts.plain, &detail, row.x + 6.0, row.y + 19.0, 10.0, detail_color);
                }
                continue;
            }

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
        if self.panel_style {
            canvas.stroke_rounded_rect(self.rect, 0.0, 1.0, Color::rgba(0, 0, 0, 170));
        }

        // Barra de scroll.
        let max_scroll = self.max_scroll();
        if max_scroll > 0.0 {
            let thumb_h = (self.rect.h * self.rect.h / self.content_height()).max(20.0);
            let thumb_y = self.rect.y + (self.rect.h - thumb_h) * (self.scroll / max_scroll);
            let thumb = Rect::new(self.rect.right() - 7.0, thumb_y + 1.0, 4.0, thumb_h - 2.0);
            let thumb_color = if self.panel_style { theme.text } else { theme.input_text };
            canvas.fill_rounded_rect(thumb, 2.0, thumb_color.with_alpha(90));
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
    fn el_boton_tiene_el_aspecto_de_la_version_en_c_sharp() {
        let (mut text, font) = engine();
        let fonts = UiFonts { ui: font, plain: font };
        let theme = UiTheme::default();
        let mut buffer = vec![theme.bg.to_u32(); 220 * 60];
        let mut canvas = Canvas::new(&mut buffer, 220, 60, 1.0);

        let mut b = Button::new(Rect::new(10.0, 10.0, 200.0, 40.0), "Ok", ButtonStyle::Normal);
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        // Relleno: degradé vertical del tema (a media altura, el punto medio entre los dos colores).
        let medio = theme.button_top.mix(theme.button_bottom, 0.5);
        assert!(near(canvas.pixel(20, 30), medio, 25), "{:06X}", canvas.pixel(20, 30));
        // Borde de 1 px del color de acento, con esquinas rectas.
        assert_eq!(canvas.pixel(10, 30), theme.accent.to_u32());
        assert_eq!(canvas.pixel(10, 10), theme.accent.to_u32(), "la esquina es recta");
        // Afuera del botón sigue el fondo.
        assert_eq!(canvas.pixel(2, 30), theme.bg.to_u32());

        // Con el mouse encima se aclara (tema oscuro); apretado se ve igual que con el mouse encima, como en el C#.
        let normal = canvas.pixel(20, 30) & 0xFF;
        b.hovered = true;
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        let hover = canvas.pixel(20, 30) & 0xFF;
        assert!(hover > normal);
        b.hovered = false;
        b.pressed = true;
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        assert_eq!(canvas.pixel(20, 30) & 0xFF, hover);
        b.pressed = false;

        // Deshabilitado: el borde se apaga hacia el fondo del botón.
        b.enabled = false;
        b.draw(&mut canvas, &mut text, fonts, &theme, 14.0);
        assert_ne!(canvas.pixel(10, 30), theme.accent.to_u32());

        // El estilo "Primary" ya no se distingue del normal: todos los botones se ven igual.
        let mut a = vec![theme.bg.to_u32(); 220 * 60];
        let mut c = vec![theme.bg.to_u32(); 220 * 60];
        Button::new(Rect::new(10.0, 10.0, 200.0, 40.0), "Ok", ButtonStyle::Normal).draw(&mut Canvas::new(&mut a, 220, 60, 1.0), &mut text, fonts, &theme, 14.0);
        Button::new(Rect::new(10.0, 10.0, 200.0, 40.0), "Ok", ButtonStyle::Primary).draw(&mut Canvas::new(&mut c, 220, 60, 1.0), &mut text, fonts, &theme, 14.0);
        assert!(a == c);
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
