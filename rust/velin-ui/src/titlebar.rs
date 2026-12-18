//! La barra de título propia (igual que `TitleBar.cs`): 34 px de alto con el ícono de Velin, el título, y los botones de minimizar y
//! cerrar. La ventana no tiene los bordes ni la barra de Windows; arrastrar la barra mueve la ventana.

use crate::canvas::{Canvas, Rect};
use crate::image::RgbaImage;
use crate::text::TextEngine;
use crate::widgets::{UiFonts, UiTheme};

pub const TITLE_BAR_HEIGHT: f32 = 34.0;
const BUTTON_WIDTH: f32 = 42.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleHit {
    None,
    /// El resto de la barra: sirve para arrastrar la ventana.
    Drag,
    Minimize,
    Close,
}

pub struct TitleBar {
    pub title: String,
    width: f32,
    hover: TitleHit,
    /// El botón (minimizar o cerrar) que se apretó y todavía no se soltó.
    pressed: TitleHit,
    icon: Option<RgbaImage>,
}

impl TitleBar {
    pub fn new(title: &str, width: f32, icon: Option<RgbaImage>) -> TitleBar {
        TitleBar { title: title.to_string(), width, hover: TitleHit::None, pressed: TitleHit::None, icon }
    }

    pub fn rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, TITLE_BAR_HEIGHT)
    }

    fn minimize_rect(&self) -> Rect {
        Rect::new(self.width - BUTTON_WIDTH * 2.0, 0.0, BUTTON_WIDTH, TITLE_BAR_HEIGHT)
    }

    fn close_rect(&self) -> Rect {
        Rect::new(self.width - BUTTON_WIDTH, 0.0, BUTTON_WIDTH, TITLE_BAR_HEIGHT)
    }

    /// Qué hay debajo del punto (x, y) de la ventana.
    pub fn hit(&self, x: f32, y: f32) -> TitleHit {
        if !self.rect().contains(x, y) {
            TitleHit::None
        } else if self.close_rect().contains(x, y) {
            TitleHit::Close
        } else if self.minimize_rect().contains(x, y) {
            TitleHit::Minimize
        } else {
            TitleHit::Drag
        }
    }

    /// El mouse se movió. true si cambió el botón resaltado (hay que redibujar la barra).
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let new = match self.hit(x, y) {
            TitleHit::Minimize => TitleHit::Minimize,
            TitleHit::Close => TitleHit::Close,
            _ => TitleHit::None,
        };
        let changed = new != self.hover;
        self.hover = new;
        changed
    }

    /// Se apretó el mouse. Devuelve qué había debajo: con `Drag` hay que empezar a mover la ventana; minimizar y cerrar se
    /// confirman recién al soltar (ver `mouse_up`).
    pub fn mouse_down(&mut self, x: f32, y: f32) -> TitleHit {
        let hit = self.hit(x, y);
        self.pressed = if matches!(hit, TitleHit::Minimize | TitleHit::Close) { hit } else { TitleHit::None };
        hit
    }

    /// Se soltó el mouse. `Some(Minimize)` o `Some(Close)` si se soltó sobre el mismo botón que se había apretado.
    pub fn mouse_up(&mut self, x: f32, y: f32) -> Option<TitleHit> {
        let pressed = std::mem::replace(&mut self.pressed, TitleHit::None);
        if pressed != TitleHit::None && self.hit(x, y) == pressed {
            Some(pressed)
        } else {
            None
        }
    }

    pub fn mouse_leave(&mut self) -> bool {
        self.mouse_move(-1.0, -1.0)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme) {
        let bar = self.rect();
        canvas.fill_rect(bar, theme.title_bar_bg);
        if theme.glow {
            for (up, alpha) in [(1.0, 200), (2.0, 80), (3.0, 36)] {
                canvas.fill_rect(Rect::new(bar.x, bar.bottom() - up, bar.w, 1.0), theme.accent.with_alpha(alpha));
            }
        }

        // Los botones resaltados.
        let hover_color = theme.title_bar_bg.mix(theme.title_bar_text, 0.18);
        match self.hover {
            TitleHit::Minimize => canvas.fill_rect(self.minimize_rect(), hover_color),
            TitleHit::Close => canvas.fill_rect(self.close_rect(), hover_color),
            _ => {}
        }

        // Ícono (20 x 20, dentro de un cuadro de 30 de ancho a 4 px del borde) y título.
        if let Some(icon) = &self.icon {
            canvas.draw_image(icon, Rect::new(9.0, (TITLE_BAR_HEIGHT - 20.0) / 2.0, 20.0, 20.0));
        }
        let size = 17.0;
        let scale = canvas.scale();
        let title = text.ellipsize(fonts.ui, &self.title, size, scale, self.width - 38.0 - BUTTON_WIDTH * 2.0 - 8.0);
        let y = (TITLE_BAR_HEIGHT - text.line_height(fonts.ui, size, scale)) / 2.0;
        text.draw(canvas, fonts.ui, &title, 38.0, y, size, theme.title_bar_text);

        // "–" y "×" dibujados con líneas (no dependen de que la fuente tenga esos símbolos).
        let color = theme.title_bar_text;
        let m = self.minimize_rect();
        let (mx, my) = (m.x + m.w / 2.0, m.y + m.h / 2.0);
        // Del tamaño de los símbolos "–" y "×" de la versión en C# (unos 7 px).
        canvas.stroke_line(mx - 3.0, my, mx + 3.0, my, 1.0, color);
        let c = self.close_rect();
        let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
        canvas.stroke_line(cx - 2.6, cy - 2.6, cx + 2.6, cy + 2.6, 1.0, color);
        canvas.stroke_line(cx - 2.6, cy + 2.6, cx + 2.6, cy - 2.6, 1.0, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::test_support::engine;

    fn bar() -> TitleBar {
        TitleBar::new("Velin", 660.0, Some(RgbaImage::velin_icon()))
    }

    #[test]
    fn que_hay_debajo_del_mouse() {
        let b = bar();
        assert_eq!(b.hit(300.0, 10.0), TitleHit::Drag);
        assert_eq!(b.hit(5.0, 5.0), TitleHit::Drag);
        assert_eq!(b.hit(640.0, 10.0), TitleHit::Close);
        assert_eq!(b.hit(659.0, 33.0), TitleHit::Close);
        assert_eq!(b.hit(600.0, 10.0), TitleHit::Minimize);
        assert_eq!(b.hit(575.9, 10.0), TitleHit::Drag);
        assert_eq!(b.hit(300.0, 34.0), TitleHit::None); // ya es el contenido
        assert_eq!(b.hit(300.0, -1.0), TitleHit::None);
        assert_eq!(b.hit(661.0, 10.0), TitleHit::None);
    }

    #[test]
    fn el_resaltado_avisa_solo_cuando_cambia() {
        let mut b = bar();
        assert!(!b.mouse_move(300.0, 10.0)); // sobre la barra, no sobre un botón
        assert!(b.mouse_move(640.0, 10.0));
        assert!(!b.mouse_move(645.0, 12.0));
        assert!(b.mouse_move(600.0, 10.0)); // pasa de cerrar a minimizar
        assert!(b.mouse_leave());
        assert!(!b.mouse_leave());
    }

    #[test]
    fn minimizar_y_cerrar_se_confirman_al_soltar_sobre_el_mismo_boton() {
        let mut b = bar();
        assert_eq!(b.mouse_down(300.0, 10.0), TitleHit::Drag);
        assert_eq!(b.mouse_up(300.0, 10.0), None);
        assert_eq!(b.mouse_down(640.0, 10.0), TitleHit::Close);
        assert_eq!(b.mouse_up(645.0, 12.0), Some(TitleHit::Close));
        assert_eq!(b.mouse_up(645.0, 12.0), None, "un solo aviso por clic");
        b.mouse_down(600.0, 10.0);
        assert_eq!(b.mouse_up(640.0, 10.0), None, "soltar en otro botón no cuenta");
        b.mouse_down(600.0, 10.0);
        assert_eq!(b.mouse_up(300.0, 200.0), None, "ni soltar afuera");
        assert_eq!(b.mouse_down(300.0, 100.0), TitleHit::None);
    }

    #[test]
    fn dibuja_la_barra_con_su_color_el_icono_y_los_botones() {
        let (mut text, font) = engine();
        let fonts = UiFonts { ui: font, plain: font };
        let theme = UiTheme::default();
        let mut buffer = vec![0u32; 660 * 60];
        {
            let mut canvas = Canvas::new(&mut buffer, 660, 60, 1.0);
            let mut b = bar();
            b.mouse_move(640.0, 10.0);
            b.draw(&mut canvas, &mut text, fonts, &theme);
        }
        let at = |x: usize, y: usize| buffer[y * 660 + x];
        assert_eq!(at(300, 2), theme.title_bar_bg.to_u32());
        assert_eq!(at(300, 40), 0, "debajo de la barra no se toca nada");
        assert_ne!(at(639, 5), theme.title_bar_bg.to_u32(), "el botón cerrar resaltado se ve distinto");
        assert_eq!(at(580, 2), theme.title_bar_bg.to_u32());
        // El ícono ocupa su lugar: en esa zona hay otros colores además del de fondo.
        let icon_zone = (7..27).flat_map(|y| (9..29).map(move |x| (x, y))).filter(|&(x, y)| at(x, y) != theme.title_bar_bg.to_u32()).count();
        assert!(icon_zone > 100, "{icon_zone}");
    }
}
