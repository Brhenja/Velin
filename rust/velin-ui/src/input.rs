/// Teclas que entiende la interfaz, ya traducidas desde el sistema (winit en Windows y Linux).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    /// Texto ya compuesto (acentos, teclas muertas, IME...), o la letra de un atajo cuando `ctrl` está apretado ("a", "c", "x", "v").
    Char(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    pub const SHIFT: Modifiers = Modifiers { shift: true, ctrl: false, alt: false };
    pub const CTRL: Modifiers = Modifiers { shift: false, ctrl: true, alt: false };

    /// En Windows, AltGr llega como Ctrl + Alt. Con ese teclado se escriben letras (por ejemplo la @ en un teclado español),
    /// así que Ctrl + Alt no es un atajo.
    pub fn is_shortcut(&self) -> bool {
        self.ctrl && !self.alt
    }
}

/// El portapapeles del sistema. La interfaz solo sabe esto; cada plataforma lo implementa a su manera.
pub trait Clipboard {
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str);
}

/// Un portapapeles en memoria (para pruebas, o si el sistema no tiene uno).
#[derive(Default, Debug)]
pub struct MemoryClipboard {
    pub content: Option<String>,
}

impl Clipboard for MemoryClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.content.clone()
    }

    fn set_text(&mut self, text: &str) {
        self.content = Some(text.to_string());
    }
}

/// Qué pasó con una tecla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyResult {
    /// El control no la usa (otro puede usarla, por ejemplo Tab o Enter).
    Ignored,
    /// La usó pero no cambió el valor (mover el cursor, copiar...).
    Handled,
    /// Cambió el valor (se escribió, se borró, se pegó...).
    Changed,
}
