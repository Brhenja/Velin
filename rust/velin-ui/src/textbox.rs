use crate::canvas::{Canvas, Rect};
use crate::editor::TextEditor;
use crate::input::{Clipboard, Key, KeyResult, Modifiers};
use crate::text::{FontId, TextEngine};
use crate::widgets::{UiFonts, UiTheme};

/// Qué se acepta en la caja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputFilter {
    Any,
    /// Solo dígitos (por ejemplo la RAM).
    Digits,
}

const PAD: f32 = 8.0;
const SIZE: f32 = 13.0;

/// Todo lo que una caja de texto necesita para medir y escribir.
pub struct TextCtx<'a> {
    pub text: &'a mut TextEngine,
    pub fonts: UiFonts,
    pub scale: f32,
    pub clipboard: &'a mut dyn Clipboard,
}

/// Caja de texto de una línea: cursor, selección con teclado y mouse, copiar / cortar / pegar, y scroll horizontal.
#[derive(Clone, Debug)]
pub struct TextBox {
    pub rect: Rect,
    pub editor: TextEditor,
    pub placeholder: String,
    pub filter: InputFilter,
    pub enabled: bool,
    /// Cuánto del texto quedó oculto a la izquierda (unidades lógicas).
    scroll: f32,
    /// Cuánto se ve el resaltado del foco (0 a 1); sube de a poco al tocar la caja.
    pub lit: f32,
}

// Suma de lo que avanzan las letras: es la posición (desde el inicio del texto) de ese lugar.
fn prefix_width(text: &mut TextEngine, font: FontId, chars: &[char], upto: usize, scale: f32) -> f32 {
    chars.iter().take(upto).map(|c| text.advance(font, *c, SIZE, scale)).sum()
}

impl TextBox {
    pub fn new(rect: Rect, text: &str) -> TextBox {
        TextBox { rect, editor: TextEditor::new(text), placeholder: String::new(), filter: InputFilter::Any, enabled: true, scroll: 0.0, lit: 1.0 }
    }

    pub fn text(&self) -> String {
        self.editor.text()
    }

    pub fn set_text(&mut self, text: &str) {
        self.editor.set_text(text);
        self.scroll = 0.0;
    }

    fn inner_width(&self) -> f32 {
        (self.rect.w - 2.0 * PAD).max(1.0)
    }

    /// Si el cursor quedó fuera de la vista, corre el texto lo justo para que se vea.
    pub fn ensure_caret_visible(&mut self, ctx: &mut TextCtx) {
        let font = ctx.fonts.plain;
        let caret = prefix_width(ctx.text, font, self.editor.chars(), self.editor.cursor(), ctx.scale);
        let total = prefix_width(ctx.text, font, self.editor.chars(), self.editor.len(), ctx.scale);
        let inner = self.inner_width() - 2.0;
        if total <= inner {
            self.scroll = 0.0;
        } else if caret < self.scroll {
            self.scroll = caret;
        } else if caret > self.scroll + inner {
            self.scroll = caret - inner;
        }
        self.scroll = self.scroll.max(0.0);
    }

    /// El carácter (posición del cursor) que queda debajo de la coordenada `x` de la ventana.
    pub fn index_at(&self, ctx: &mut TextCtx, x: f32) -> usize {
        let relative = x - (self.rect.x + PAD) + self.scroll;
        let font = ctx.fonts.plain;
        let mut accumulated = 0.0;
        for (i, c) in self.editor.chars().iter().enumerate() {
            let advance = ctx.text.advance(font, *c, SIZE, ctx.scale);
            if relative < accumulated + advance / 2.0 {
                return i;
            }
            accumulated += advance;
        }
        self.editor.len()
    }

    fn accepts(&self, text: &str) -> String {
        match self.filter {
            InputFilter::Any => text.to_string(),
            InputFilter::Digits => text.chars().filter(|c| c.is_ascii_digit()).collect(),
        }
    }

    /// Procesa una tecla. `Ignored` si no es de la caja (Tab, Enter, flechas arriba y abajo...).
    pub fn key(&mut self, key: &Key, mods: Modifiers, ctx: &mut TextCtx) -> KeyResult {
        if !self.enabled {
            return KeyResult::Ignored;
        }
        let result = match key {
            Key::Left => {
                self.editor.move_left(mods.shift, mods.ctrl);
                KeyResult::Handled
            }
            Key::Right => {
                self.editor.move_right(mods.shift, mods.ctrl);
                KeyResult::Handled
            }
            Key::Home => {
                self.editor.home(mods.shift);
                KeyResult::Handled
            }
            Key::End => {
                self.editor.end(mods.shift);
                KeyResult::Handled
            }
            Key::Backspace => {
                if self.editor.backspace(mods.ctrl) {
                    KeyResult::Changed
                } else {
                    KeyResult::Handled
                }
            }
            Key::Delete => {
                if self.editor.delete_forward(mods.ctrl) {
                    KeyResult::Changed
                } else {
                    KeyResult::Handled
                }
            }
            Key::Char(s) if mods.is_shortcut() => match s.as_str() {
                "a" => {
                    self.editor.select_all();
                    KeyResult::Handled
                }
                "c" => {
                    if self.editor.selection().is_some() {
                        ctx.clipboard.set_text(&self.editor.selected_text());
                    }
                    KeyResult::Handled
                }
                "x" => {
                    if self.editor.selection().is_some() {
                        ctx.clipboard.set_text(&self.editor.selected_text());
                        self.editor.backspace(false);
                        KeyResult::Changed
                    } else {
                        KeyResult::Handled
                    }
                }
                "v" => match ctx.clipboard.get_text() {
                    Some(pasted) => {
                        let accepted = self.accepts(&pasted);
                        if self.editor.insert(&accepted) {
                            KeyResult::Changed
                        } else {
                            KeyResult::Handled
                        }
                    }
                    None => KeyResult::Handled,
                },
                _ => KeyResult::Ignored,
            },
            Key::Char(s) => {
                let accepted = self.accepts(s);
                if self.editor.insert(&accepted) {
                    KeyResult::Changed
                } else {
                    KeyResult::Handled
                }
            }
            _ => KeyResult::Ignored,
        };
        if result != KeyResult::Ignored {
            self.ensure_caret_visible(ctx);
        }
        result
    }

    /// Clic (o doble clic) en la coordenada `x` de la ventana.
    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, shift: bool, double_click: bool) {
        let index = self.index_at(ctx, x);
        if double_click {
            self.editor.select_word_at(index);
        } else {
            self.editor.set_cursor(index, shift);
        }
        self.ensure_caret_visible(ctx);
    }

    /// El mouse se mueve con el botón apretado: extiende la selección. Si se sale por un costado, el texto se va corriendo.
    pub fn mouse_drag(&mut self, ctx: &mut TextCtx, x: f32) {
        let index = self.index_at(ctx, x);
        self.editor.set_cursor(index, true);
        self.ensure_caret_visible(ctx);
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme, focused: bool, caret_on: bool) {
        let scale = canvas.scale();
        let background = if self.enabled { theme.input_bg } else { theme.input_bg.mix(theme.bg, 0.45) };
        canvas.fill_rounded_rect(self.rect, theme.corner(4.0), background);
        let idle = theme.input_text.mix(theme.input_bg, 0.6);
        let lit = if focused { self.lit } else { 0.0 };
        canvas.stroke_rounded_rect(self.rect, theme.corner(4.0), 1.0 + lit, idle.mix(theme.accent, lit));
        if focused {
            // Un halo suave hacia adentro que se enciende de a poco (hacia adentro, para no salirse de la zona a redibujar).
            canvas.stroke_rounded_rect(self.rect.inset(2.0), (theme.corner(4.0) - 2.0).max(0.0), 3.0, theme.accent.with_alpha((70.0 * lit) as u8));
        }
        if theme.glow && focused {
            // Halo hacia adentro, para no salirse de la zona que se redibuja.
            canvas.stroke_rounded_rect(self.rect.inset(2.0), theme.corner(4.0) - 2.0, 2.0, theme.accent.with_alpha(55));
        }

        let inner = Rect::new(self.rect.x + PAD, self.rect.y + 3.0, self.inner_width(), (self.rect.h - 6.0).max(1.0));
        let font = fonts.plain;
        let line_height = text.line_height(font, SIZE, scale);
        let y = self.rect.y + (self.rect.h - line_height) / 2.0;
        let origin = inner.x - self.scroll;

        canvas.push_clip(inner);
        if let Some((a, b)) = self.editor.selection() {
            let x0 = origin + prefix_width(text, font, self.editor.chars(), a, scale);
            let x1 = origin + prefix_width(text, font, self.editor.chars(), b, scale);
            canvas.fill_rect(Rect::new(x0, y - 1.0, x1 - x0, line_height + 2.0), theme.accent.with_alpha(120));
        }
        if self.editor.is_empty() {
            if !focused && !self.placeholder.is_empty() {
                text.draw(canvas, font, &self.placeholder, origin, y, SIZE, theme.input_text.mix(theme.input_bg, 0.55));
            }
        } else {
            let color = if self.enabled { theme.input_text } else { theme.input_text.mix(theme.input_bg, 0.5) };
            text.draw(canvas, font, &self.editor.text(), origin, y, SIZE, color);
        }
        if focused && caret_on && self.enabled {
            let x = origin + prefix_width(text, font, self.editor.chars(), self.editor.cursor(), scale);
            canvas.fill_rect(Rect::new(x, y, 1.5, line_height), theme.input_text);
        }
        canvas.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::MemoryClipboard;
    use crate::text::test_support::engine;

    struct Env {
        text: TextEngine,
        fonts: UiFonts,
        clip: MemoryClipboard,
    }

    fn env() -> Env {
        let (text, font) = engine();
        Env { text, fonts: UiFonts { ui: font, plain: font }, clip: MemoryClipboard::default() }
    }

    impl Env {
        fn ctx(&mut self) -> TextCtx<'_> {
            TextCtx { text: &mut self.text, fonts: self.fonts, scale: 1.0, clipboard: &mut self.clip }
        }
    }

    fn typed(tb: &mut TextBox, env: &mut Env, s: &str) {
        let mut ctx = env.ctx();
        tb.key(&Key::Char(s.to_string()), Modifiers::NONE, &mut ctx);
    }

    #[test]
    fn escribe_borra_y_avisa_si_cambio() {
        let mut env = env();
        let mut tb = TextBox::new(Rect::new(10.0, 10.0, 200.0, 28.0), "");
        let mut ctx = env.ctx();
        assert_eq!(tb.key(&Key::Char("Hola ñandú".into()), Modifiers::NONE, &mut ctx), KeyResult::Changed);
        assert_eq!(tb.text(), "Hola ñandú");
        assert_eq!(tb.key(&Key::Backspace, Modifiers::NONE, &mut ctx), KeyResult::Changed);
        assert_eq!(tb.text(), "Hola ñand");
        assert_eq!(tb.key(&Key::Left, Modifiers::NONE, &mut ctx), KeyResult::Handled);
        assert_eq!(tb.key(&Key::Enter, Modifiers::NONE, &mut ctx), KeyResult::Ignored);
        assert_eq!(tb.key(&Key::Tab, Modifiers::NONE, &mut ctx), KeyResult::Ignored);
        tb.enabled = false;
        assert_eq!(tb.key(&Key::Char("x".into()), Modifiers::NONE, &mut ctx), KeyResult::Ignored);
    }

    #[test]
    fn copiar_cortar_y_pegar() {
        let mut env = env();
        let mut tb = TextBox::new(Rect::new(10.0, 10.0, 300.0, 28.0), "uno dos tres");
        {
            let mut ctx = env.ctx();
            tb.key(&Key::Char("a".into()), Modifiers::CTRL, &mut ctx);
            assert_eq!(tb.key(&Key::Char("c".into()), Modifiers::CTRL, &mut ctx), KeyResult::Handled);
        }
        assert_eq!(env.clip.content.as_deref(), Some("uno dos tres"));
        {
            let mut ctx = env.ctx();
            assert_eq!(tb.key(&Key::Char("x".into()), Modifiers::CTRL, &mut ctx), KeyResult::Changed);
            assert_eq!(tb.text(), "");
            assert_eq!(tb.key(&Key::Char("v".into()), Modifiers::CTRL, &mut ctx), KeyResult::Changed);
            assert_eq!(tb.text(), "uno dos tres");
        }
        // Pegar texto de varias líneas lo deja en una sola.
        env.clip.content = Some("a\nb\r\nc".to_string());
        let mut ctx = env.ctx();
        tb.key(&Key::Char("a".into()), Modifiers::CTRL, &mut ctx);
        tb.key(&Key::Char("v".into()), Modifiers::CTRL, &mut ctx);
        assert_eq!(tb.text(), "abc");
        // Sin nada en el portapapeles, pegar no hace nada.
        ctx.clipboard.set_text("");
        assert_eq!(tb.key(&Key::Char("v".into()), Modifiers::CTRL, &mut ctx), KeyResult::Handled);
    }

    #[test]
    fn altgr_escribe_la_letra_en_vez_de_ser_un_atajo() {
        // En un teclado español, AltGr + 2 escribe "@": Windows lo reporta como Ctrl + Alt.
        let mut env = env();
        let mut tb = TextBox::new(Rect::new(0.0, 0.0, 200.0, 28.0), "");
        let altgr = Modifiers { shift: false, ctrl: true, alt: true };
        let mut ctx = env.ctx();
        assert_eq!(tb.key(&Key::Char("@".into()), altgr, &mut ctx), KeyResult::Changed);
        assert_eq!(tb.text(), "@");
        // Ctrl + una letra que no es atajo no escribe nada.
        assert_eq!(tb.key(&Key::Char("q".into()), Modifiers::CTRL, &mut ctx), KeyResult::Ignored);
        assert_eq!(tb.text(), "@");
    }

    #[test]
    fn solo_digitos() {
        let mut env = env();
        let mut tb = TextBox::new(Rect::new(0.0, 0.0, 120.0, 28.0), "2048");
        tb.filter = InputFilter::Digits;
        let mut ctx = env.ctx();
        assert_eq!(tb.key(&Key::Char("abc".into()), Modifiers::NONE, &mut ctx), KeyResult::Handled); // no cambia
        assert_eq!(tb.key(&Key::Char("4G9".into()), Modifiers::NONE, &mut ctx), KeyResult::Changed);
        assert_eq!(tb.text(), "204849");
        ctx.clipboard.set_text("12 34 xx");
        tb.key(&Key::Char("a".into()), Modifiers::CTRL, &mut ctx);
        tb.key(&Key::Char("v".into()), Modifiers::CTRL, &mut ctx);
        assert_eq!(tb.text(), "1234");
    }

    #[test]
    fn el_clic_pone_el_cursor_donde_se_toca() {
        let mut env = env();
        let mut tb = TextBox::new(Rect::new(10.0, 10.0, 300.0, 28.0), "Hola mundo");
        let mut ctx = env.ctx();
        // Al principio del texto.
        tb.mouse_down(&mut ctx, 10.0 + PAD - 3.0, false, false);
        assert_eq!(tb.editor.cursor(), 0);
        // Pasado el final.
        tb.mouse_down(&mut ctx, 290.0, false, false);
        assert_eq!(tb.editor.cursor(), 10);
        // Justo en el borde entre "Hola " y "mundo".
        let borde: f32 = "Hola ".chars().map(|c| ctx.text.advance(ctx.fonts.plain, c, SIZE, 1.0)).sum();
        tb.mouse_down(&mut ctx, 10.0 + PAD + borde + 0.5, false, false);
        assert_eq!(tb.editor.cursor(), 5);
        // Con shift se extiende la selección desde donde estaba el cursor.
        tb.mouse_down(&mut ctx, 290.0, true, false);
        assert_eq!(tb.editor.selected_text(), "mundo");
        // Arrastrar extiende, y el doble clic elige la palabra.
        tb.mouse_down(&mut ctx, 10.0 + PAD + 1.0, false, false);
        tb.mouse_drag(&mut ctx, 10.0 + PAD + borde + 0.5);
        assert_eq!(tb.editor.selected_text(), "Hola ");
        tb.mouse_down(&mut ctx, 10.0 + PAD + borde + 12.0, false, true);
        assert_eq!(tb.editor.selected_text(), "mundo");
    }

    #[test]
    fn el_texto_largo_se_corre_para_que_el_cursor_se_vea() {
        let mut env = env();
        let mut tb = TextBox::new(Rect::new(0.0, 0.0, 120.0, 28.0), "");
        typed(&mut tb, &mut env, "Un texto bastante largo que no entra en la caja");
        assert!(tb.scroll > 10.0, "el texto no se corrió: {}", tb.scroll);
        // Volver al principio con Home lo muestra otra vez desde el inicio.
        let mut ctx = env.ctx();
        tb.key(&Key::Home, Modifiers::NONE, &mut ctx);
        assert_eq!(tb.scroll, 0.0);
        // Y un texto corto nunca queda corrido.
        tb.set_text("ok");
        assert_eq!(tb.scroll, 0.0);
    }

    #[test]
    fn dibuja_el_cursor_la_seleccion_y_el_texto_de_ayuda() {
        let mut env = env();
        let theme = UiTheme::default();
        let (w, h) = (220usize, 40usize);
        let mut tb = TextBox::new(Rect::new(10.0, 6.0, 200.0, 28.0), "");
        tb.placeholder = "Escribí acá".into();

        let render = |tb: &TextBox, env: &mut Env, focused: bool, caret: bool| -> Vec<u32> {
            let mut buffer = vec![theme.bg.to_u32(); w * h];
            let mut canvas = Canvas::new(&mut buffer, w, h, 1.0);
            tb.draw(&mut canvas, &mut env.text, env.fonts, &theme, focused, caret);
            buffer
        };

        let con_ayuda = render(&tb, &mut env, false, false);
        tb.placeholder.clear();
        let sin_ayuda = render(&tb, &mut env, false, false);
        assert_ne!(con_ayuda, sin_ayuda, "no se dibujó el texto de ayuda");
        tb.placeholder = "Escribí acá".into();

        // Con el foco y sin escribir, la ayuda desaparece y aparece el cursor (si toca mostrarlo).
        let sin_cursor = render(&tb, &mut env, true, false);
        let con_cursor = render(&tb, &mut env, true, true);
        assert_ne!(sin_cursor, con_cursor);

        // Con una selección, hay píxeles del color de la selección.
        tb.set_text("Hola mundo");
        let mut ctx = env.ctx();
        tb.key(&Key::Char("a".into()), Modifiers::CTRL, &mut ctx);
        let seleccionado = render(&tb, &mut env, true, false);
        let sin_seleccion = {
            tb.editor.set_cursor(0, false);
            render(&tb, &mut env, true, false)
        };
        assert_ne!(seleccionado, sin_seleccion);
    }
}
