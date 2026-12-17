use crate::canvas::{Canvas, Rect};
use crate::input::{Key, KeyResult};
use crate::text::TextEngine;
use crate::widgets::{ListView, UiFonts, UiTheme};

const SIZE: f32 = 13.0;

/// Casilla de verificación con su texto.
#[derive(Clone, Debug)]
pub struct Checkbox {
    pub rect: Rect,
    pub label: String,
    pub checked: bool,
    pub enabled: bool,
    pub hovered: bool,
}

const BOX_SIZE: f32 = 18.0;

impl Checkbox {
    pub fn new(rect: Rect, label: &str, checked: bool) -> Checkbox {
        Checkbox { rect, label: label.to_string(), checked, enabled: true, hovered: false }
    }

    pub fn toggle(&mut self) {
        if self.enabled {
            self.checked = !self.checked;
        }
    }

    fn box_rect(&self) -> Rect {
        Rect::new(self.rect.x, self.rect.y + (self.rect.h - BOX_SIZE) / 2.0, BOX_SIZE, BOX_SIZE)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme, focused: bool) {
        let scale = canvas.scale();
        let b = self.box_rect();
        let (fill, mark) = if self.checked { (theme.accent, theme.accent_text) } else { (theme.input_bg, theme.input_text) };
        let fill = if self.enabled { fill } else { fill.mix(theme.bg, 0.5) };
        canvas.fill_rounded_rect(b, theme.corner(3.0), fill);
        let border = if focused || self.hovered || (theme.glow && self.checked) { theme.accent.brighter(0.15) } else { theme.input_text.mix(theme.input_bg, 0.5) };
        canvas.stroke_rounded_rect(b, theme.corner(3.0), if focused { 2.0 } else { 1.0 }, border);
        if self.checked {
            // La tilde: dos segmentos.
            canvas.stroke_line(b.x + 4.5, b.y + 9.5, b.x + 7.5, b.y + 12.5, 2.0, mark);
            canvas.stroke_line(b.x + 7.5, b.y + 12.5, b.x + 13.5, b.y + 5.5, 2.0, mark);
        }

        let label_x = self.rect.x + BOX_SIZE + 8.0;
        let label = text.ellipsize(fonts.plain, &self.label, SIZE, scale, self.rect.w - BOX_SIZE - 8.0);
        let line_height = text.line_height(fonts.plain, SIZE, scale);
        let color = if self.enabled { theme.text } else { theme.text.mix(theme.bg, 0.5) };
        text.draw(canvas, fonts.plain, &label, label_x, self.rect.y + (self.rect.h - line_height) / 2.0, SIZE, color);
    }
}

/// Qué pasó con un clic en un desplegable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropdownHit {
    /// El clic cayó afuera del desplegable (y de su lista abierta).
    Outside,
    /// Se abrió o se cerró la lista.
    Toggled,
    /// Se eligió esa opción.
    Selected(usize),
}

const ROW_HEIGHT: f32 = 28.0;
const MAX_ROWS: usize = 7;

/// Desplegable: una caja con la opción elegida y, al abrirla, una lista (con scroll si son muchas).
#[derive(Clone, Debug)]
pub struct Dropdown {
    pub rect: Rect,
    pub items: Vec<String>,
    pub selected: usize,
    pub open: bool,
    /// Cuánto apareció la lista abierta (0 a 1).
    pub shown: f32,
    pub enabled: bool,
    pub hovered: bool,
    list: ListView,
}

impl Dropdown {
    pub fn new(rect: Rect, items: Vec<String>, selected: usize) -> Dropdown {
        let selected = if items.is_empty() { 0 } else { selected.min(items.len() - 1) };
        let mut dropdown = Dropdown { rect, items, selected, open: false, shown: 1.0, enabled: true, hovered: false, list: ListView::new(Rect::new(0.0, 0.0, 1.0, 1.0), Vec::new()) };
        dropdown.rebuild_list();
        dropdown
    }

    /// El rectángulo de la lista abierta (debajo de la caja).
    pub fn popup_rect(&self) -> Rect {
        let rows = self.items.len().min(MAX_ROWS).max(1);
        Rect::new(self.rect.x, self.rect.bottom() + 2.0, self.rect.w, rows as f32 * ROW_HEIGHT)
    }

    fn rebuild_list(&mut self) {
        let mut list = ListView::new(self.popup_rect(), self.items.clone());
        list.row_height = ROW_HEIGHT;
        list.plain_main = true;
        list.selected = if self.items.is_empty() { None } else { Some(self.selected) };
        self.list = list;
        if !self.items.is_empty() {
            self.list.ensure_visible(self.selected);
        }
    }

    pub fn selected_text(&self) -> &str {
        self.items.get(self.selected).map(|s| s.as_str()).unwrap_or("")
    }

    pub fn set_selected(&mut self, index: usize) {
        if !self.items.is_empty() {
            self.selected = index.min(self.items.len() - 1);
            self.list.selected = Some(self.selected);
        }
    }

    pub fn open_list(&mut self) {
        if self.enabled && !self.items.is_empty() {
            self.rebuild_list();
            self.open = true;
            self.shown = if crate::anim::animations_enabled() { 0.0 } else { 1.0 };
        }
    }

    pub fn close_list(&mut self) {
        self.open = false;
    }

    /// El mouse se movió: resalta la opción de abajo si la lista está abierta. true si cambió algo.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hovered = self.rect.contains(x, y);
        let mut changed = hovered != self.hovered;
        self.hovered = hovered;
        if self.open {
            changed |= self.list.set_hover(x, y);
        }
        changed
    }

    pub fn mouse_down(&mut self, x: f32, y: f32) -> DropdownHit {
        if self.open {
            if let Some(row) = self.list.row_at(x, y) {
                self.selected = row;
                self.list.selected = Some(row);
                self.open = false;
                return DropdownHit::Selected(row);
            }
            if self.rect.contains(x, y) {
                self.open = false;
                return DropdownHit::Toggled;
            }
            self.open = false;
            return DropdownHit::Outside;
        }
        if self.rect.contains(x, y) {
            self.open_list();
            return DropdownHit::Toggled;
        }
        DropdownHit::Outside
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        if self.open && self.list.rect.contains(x, y) {
            let moved = self.list.wheel(lines);
            moved | self.list.set_hover(x, y)
        } else {
            false
        }
    }

    /// Flechas arriba y abajo cambian la opción; Enter o espacio abren y cierran; Escape cierra.
    pub fn key(&mut self, key: &Key) -> KeyResult {
        if !self.enabled || self.items.is_empty() {
            return KeyResult::Ignored;
        }
        match key {
            Key::Up | Key::Down => {
                let before = self.selected;
                if *key == Key::Up {
                    self.selected = self.selected.saturating_sub(1);
                } else {
                    self.selected = (self.selected + 1).min(self.items.len() - 1);
                }
                self.list.selected = Some(self.selected);
                self.list.ensure_visible(self.selected);
                if self.selected != before {
                    KeyResult::Changed
                } else {
                    KeyResult::Handled
                }
            }
            Key::Enter => {
                if self.open {
                    self.close_list();
                } else {
                    self.open_list();
                }
                KeyResult::Handled
            }
            Key::Char(s) if s == " " => {
                if self.open {
                    self.close_list();
                } else {
                    self.open_list();
                }
                KeyResult::Handled
            }
            Key::Escape if self.open => {
                self.close_list();
                KeyResult::Handled
            }
            _ => KeyResult::Ignored,
        }
    }

    /// La caja (siempre visible).
    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme, focused: bool) {
        let scale = canvas.scale();
        let background = if self.enabled { theme.input_bg } else { theme.input_bg.mix(theme.bg, 0.45) };
        canvas.fill_rounded_rect(self.rect, theme.corner(4.0), background);
        let border = if focused || self.open || self.hovered { theme.accent } else { theme.input_text.mix(theme.input_bg, 0.6) };
        canvas.stroke_rounded_rect(self.rect, theme.corner(4.0), if focused || self.open { 2.0 } else { 1.0 }, border);

        let label = text.ellipsize(fonts.plain, self.selected_text(), SIZE, scale, self.rect.w - 36.0);
        let line_height = text.line_height(fonts.plain, SIZE, scale);
        text.draw(canvas, fonts.plain, &label, self.rect.x + 8.0, self.rect.y + (self.rect.h - line_height) / 2.0, SIZE, theme.input_text);

        // La flechita (una V) a la derecha.
        let cx = self.rect.right() - 16.0;
        let cy = self.rect.y + self.rect.h / 2.0;
        let (dy1, dy2) = if self.open { (2.5, -2.5) } else { (-2.5, 2.5) };
        canvas.stroke_line(cx - 4.5, cy + dy1, cx, cy + dy2, 1.6, theme.input_text);
        canvas.stroke_line(cx, cy + dy2, cx + 4.5, cy + dy1, 1.6, theme.input_text);
    }

    /// La lista abierta. Se dibuja al final de todo, encima del resto de los controles.
    pub fn draw_popup(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme) {
        if !self.open {
            return;
        }
        let popup = self.popup_rect();
        // Un poco más grande que la lista, para el borde y la sombra suave.
        let frame = Rect::new(popup.x - 1.0, popup.y - 1.0, popup.w + 2.0, popup.h + 2.0);
        canvas.fill_rounded_rect(Rect::new(frame.x + 1.0, frame.y + 2.0, frame.w, frame.h), 5.0, crate::Color::rgba(0, 0, 0, 60));
        canvas.fill_rounded_rect(frame, theme.corner(5.0), theme.accent);
        self.list.draw(canvas, text, fonts, theme);
        if self.shown < 1.0 {
            let hidden = (1.0 - self.shown) * (1.0 - self.shown);
            canvas.fill_rect(popup, theme.input_bg.with_alpha((hidden * 255.0) as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::test_support::engine;

    fn items(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("Opción {i}")).collect()
    }

    #[test]
    fn la_casilla_se_marca_y_desmarca() {
        let mut c = Checkbox::new(Rect::new(0.0, 0.0, 200.0, 24.0), "Hola", false);
        c.toggle();
        assert!(c.checked);
        c.toggle();
        assert!(!c.checked);
        c.enabled = false;
        c.toggle();
        assert!(!c.checked);
    }

    #[test]
    fn la_casilla_marcada_se_dibuja_distinta() {
        let (mut text, font) = engine();
        let fonts = UiFonts { ui: font, plain: font };
        let theme = UiTheme::default();
        let render = |c: &Checkbox, text: &mut TextEngine| -> Vec<u32> {
            let mut buffer = vec![theme.bg.to_u32(); 220 * 30];
            let mut canvas = Canvas::new(&mut buffer, 220, 30, 1.0);
            c.draw(&mut canvas, text, fonts, &theme, false);
            buffer
        };
        let mut c = Checkbox::new(Rect::new(5.0, 3.0, 200.0, 24.0), "Mostrar", false);
        let desmarcada = render(&c, &mut text);
        c.checked = true;
        let marcada = render(&c, &mut text);
        assert_ne!(desmarcada, marcada);
        // Marcada, el centro de la casilla es del color de acento (con la tilde encima, así que miro una esquina interior).
        let corner = marcada[(6 + 3) * 220 + (5 + 3)];
        assert_eq!(corner, theme.accent.to_u32());
    }

    #[test]
    fn el_desplegable_se_abre_elige_y_se_cierra() {
        let mut d = Dropdown::new(Rect::new(10.0, 10.0, 200.0, 28.0), items(5), 1);
        assert_eq!(d.selected_text(), "Opción 1");
        assert!(!d.open);

        assert_eq!(d.mouse_down(20.0, 20.0), DropdownHit::Toggled);
        assert!(d.open);
        // La lista está debajo: la fila 3 empieza en y = 10 + 28 + 2 + 3 * 28 = 124.
        assert_eq!(d.popup_rect(), Rect::new(10.0, 40.0, 200.0, 140.0));
        assert_eq!(d.mouse_down(30.0, 40.0 + 28.0 * 3.0 + 5.0), DropdownHit::Selected(3));
        assert_eq!((d.selected, d.open), (3, false));

        // Abrir y tocar afuera lo cierra sin cambiar nada.
        d.mouse_down(20.0, 20.0);
        assert_eq!(d.mouse_down(500.0, 500.0), DropdownHit::Outside);
        assert!(!d.open);
        assert_eq!(d.selected, 3);
        // Tocar la caja con la lista abierta la cierra.
        d.mouse_down(20.0, 20.0);
        assert_eq!(d.mouse_down(20.0, 20.0), DropdownHit::Toggled);
        assert!(!d.open);
        // Cerrado, un clic afuera no es de él.
        assert_eq!(d.mouse_down(500.0, 500.0), DropdownHit::Outside);
    }

    #[test]
    fn el_desplegable_con_muchas_opciones_hace_scroll() {
        let mut d = Dropdown::new(Rect::new(0.0, 0.0, 200.0, 28.0), items(13), 0);
        d.open_list();
        assert_eq!(d.popup_rect().h, 7.0 * 28.0); // se ven 7
        assert!(d.wheel(20.0, 60.0, -2.0));
        // La fila de arriba de la lista ahora es la 2 (dos filas hacia abajo).
        assert_eq!(d.mouse_down(20.0, 30.5), DropdownHit::Selected(2));
        // Abierto de nuevo, la opción elegida queda a la vista.
        d.set_selected(12);
        d.open_list();
        assert_eq!(d.mouse_down(20.0, 30.0 + 28.0 * 6.0 + 1.0), DropdownHit::Selected(12));
    }

    #[test]
    fn el_desplegable_con_el_teclado() {
        let mut d = Dropdown::new(Rect::new(0.0, 0.0, 200.0, 28.0), items(3), 0);
        assert_eq!(d.key(&Key::Down), KeyResult::Changed);
        assert_eq!(d.selected, 1);
        assert_eq!(d.key(&Key::Down), KeyResult::Changed);
        assert_eq!(d.key(&Key::Down), KeyResult::Handled); // ya es la última
        assert_eq!(d.selected, 2);
        assert_eq!(d.key(&Key::Up), KeyResult::Changed);
        assert_eq!(d.key(&Key::Enter), KeyResult::Handled);
        assert!(d.open);
        assert_eq!(d.key(&Key::Escape), KeyResult::Handled);
        assert!(!d.open);
        assert_eq!(d.key(&Key::Escape), KeyResult::Ignored); // cerrado, Escape no es suyo
        assert_eq!(d.key(&Key::Char(" ".into())), KeyResult::Handled);
        assert!(d.open);
        assert_eq!(d.key(&Key::Tab), KeyResult::Ignored);
        let mut vacio = Dropdown::new(Rect::new(0.0, 0.0, 100.0, 28.0), Vec::new(), 0);
        assert_eq!(vacio.key(&Key::Down), KeyResult::Ignored);
        assert_eq!(vacio.mouse_down(5.0, 5.0), DropdownHit::Toggled); // intenta abrir, pero no hay nada: queda cerrado
        assert!(!vacio.open);
    }

    #[test]
    fn el_desplegable_abierto_se_dibuja_encima() {
        let (mut text, font) = engine();
        let fonts = UiFonts { ui: font, plain: font };
        let theme = UiTheme::default();
        let render = |d: &Dropdown, text: &mut TextEngine| -> Vec<u32> {
            let mut buffer = vec![theme.bg.to_u32(); 220 * 240];
            let mut canvas = Canvas::new(&mut buffer, 220, 240, 1.0);
            d.draw(&mut canvas, text, fonts, &theme, false);
            d.draw_popup(&mut canvas, text, fonts, &theme);
            buffer
        };
        let mut d = Dropdown::new(Rect::new(10.0, 10.0, 200.0, 28.0), items(5), 0);
        let cerrado = render(&d, &mut text);
        d.open_list();
        let abierto = render(&d, &mut text);
        assert_ne!(cerrado, abierto);
        // La lista cubre el área de abajo: un píxel de la fila elegida (la 0) es del color de acento.
        assert_eq!(abierto[(40 + 14) * 220 + 190], theme.accent.to_u32());
        // Y el fondo de una zona lejana quedó igual.
        assert_eq!(cerrado[230 * 220 + 5], abierto[230 * 220 + 5]);
    }
}
