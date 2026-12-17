//! Menú contextual: se dibuja dentro de la ventana, por encima de todo lo demás.

use crate::{Canvas, Rect, TextEngine, UiFonts, UiTheme};

const WIDTH: f32 = 250.0;
const ROW: f32 = 24.0;
const SEPARATOR: f32 = 9.0;
const PAD: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct MenuItem {
    /// Vacío = separador.
    pub label: String,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub struct ContextMenu {
    pub rect: Rect,
    pub items: Vec<MenuItem>,
    pub hovered: Option<usize>,
    /// Cuánto apareció (0 a 1).
    pub open: f32,
}

fn height(item: &MenuItem) -> f32 {
    if item.label.is_empty() { SEPARATOR } else { ROW }
}

impl ContextMenu {
    /// Abre el menú en (x, y), corriéndolo lo necesario para que entre en `bounds`.
    pub fn new(items: Vec<MenuItem>, x: f32, y: f32, bounds: Rect) -> ContextMenu {
        let h = items.iter().map(height).sum::<f32>() + 2.0 * PAD;
        let x = x.min(bounds.right() - WIDTH).max(bounds.x);
        let y = y.min(bounds.bottom() - h).max(bounds.y);
        ContextMenu { rect: Rect::new(x, y, WIDTH, h), items, hovered: None, open: 1.0 }
    }

    pub fn item_rect(&self, index: usize) -> Rect {
        let y = self.rect.y + PAD + self.items.iter().take(index).map(height).sum::<f32>();
        Rect::new(self.rect.x, y, self.rect.w, self.items.get(index).map_or(0.0, height))
    }

    fn selectable(&self, index: usize) -> bool {
        self.items.get(index).map_or(false, |i| i.enabled && !i.label.is_empty())
    }

    /// El ítem que se puede elegir debajo del punto, si hay.
    pub fn item_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.items.len()).find(|&i| self.selectable(i) && self.item_rect(i).contains(x, y))
    }

    /// true si cambió el resaltado.
    pub fn set_hover(&mut self, x: f32, y: f32) -> bool {
        let new = self.item_at(x, y);
        let changed = new != self.hovered;
        self.hovered = new;
        changed
    }

    /// Flechas del teclado: pasa al siguiente (o anterior) que se pueda elegir, dando la vuelta.
    pub fn step(&mut self, down: bool) {
        let n = self.items.len();
        let mut i = self.hovered.unwrap_or(if down { n.saturating_sub(1) } else { 0 });
        for _ in 0..n {
            i = if down { (i + 1) % n } else { (i + n - 1) % n };
            if self.selectable(i) {
                self.hovered = Some(i);
                return;
            }
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme) {
        let scale = canvas.scale();
        let radius = f32::from(theme.radius);
        canvas.fill_rounded_rect(self.rect, radius, theme.panel);
        canvas.stroke_rounded_rect(self.rect, radius, 1.0, theme.accent);
        for (i, item) in self.items.iter().enumerate() {
            let r = self.item_rect(i);
            if item.label.is_empty() {
                let y = r.y + r.h / 2.0;
                canvas.stroke_line(r.x + 8.0, y, r.right() - 8.0, y, 1.0, theme.text.mix(theme.panel, 0.7));
                continue;
            }
            let color = if !item.enabled {
                theme.text.mix(theme.panel, 0.55)
            } else if self.hovered == Some(i) {
                canvas.fill_rect(r.inset(1.0), theme.accent);
                theme.accent_text
            } else {
                theme.text
            };
            let label = text.ellipsize(fonts.ui, &item.label, 13.0, scale, r.w - 24.0);
            let y = r.y + (r.h - text.line_height(fonts.ui, 13.0, scale)) / 2.0;
            text.draw(canvas, fonts.ui, &label, r.x + 12.0, y, 13.0, color);
        }
        if self.open < 1.0 {
            // El contenido aparece de a poco sobre el fondo del menú.
            let hidden = (1.0 - self.open) * (1.0 - self.open);
            canvas.fill_rect(self.rect.inset(1.0), theme.panel.with_alpha((hidden * 255.0) as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, enabled: bool) -> MenuItem {
        MenuItem { label: label.to_string(), enabled }
    }

    #[test]
    fn entra_en_la_ventana_y_saltea_separadores_y_apagados() {
        let items = vec![item("a", true), item("", true), item("b", false), item("c", true)];
        let mut m = ContextMenu::new(items, 500.0, 500.0, Rect::new(0.0, 0.0, 600.0, 520.0));
        assert!(m.rect.right() <= 600.0 && m.rect.bottom() <= 520.0);
        let c = m.item_rect(3);
        assert_eq!(m.item_at(c.x + 5.0, c.y + 5.0), Some(3));
        let b = m.item_rect(2);
        assert_eq!(m.item_at(b.x + 5.0, b.y + 5.0), None);
        m.step(true);
        assert_eq!(m.hovered, Some(0));
        m.step(true);
        assert_eq!(m.hovered, Some(3));
        m.step(true);
        assert_eq!(m.hovered, Some(0));
        m.step(false);
        assert_eq!(m.hovered, Some(3));
    }
}
