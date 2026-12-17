//! La interfaz propia de Velin. Es una biblioteca **sin nada del sistema operativo**: dibuja sobre un búfer de píxeles
//! (`&mut [u32]`, formato 0x00RRGGBB) y recibe eventos ya traducidos. Quien la use (en Windows o en Linux) solo tiene que
//! abrir una ventana, pasarle el búfer y los eventos del mouse. Eso hace que portarla a Linux sea cambiar la capa de ventana.

pub mod canvas;
pub mod color;
pub mod controls;
pub mod editor;
pub mod form;
pub mod icons;
pub mod image;
pub mod anim;
pub mod input;
pub mod menu;
pub mod text;
pub mod textbox;
pub mod titlebar;
pub mod widgets;

pub use canvas::{Canvas, Rect};
pub use color::Color;
pub use controls::{Checkbox, Dropdown, DropdownHit};
pub use editor::TextEditor;
pub use icons::{draw_icon, IconKind};
pub use image::RgbaImage;
pub use titlebar::{TitleBar, TitleHit, TITLE_BAR_HEIGHT};
pub use form::{Control, Form, FormEvent, Label};
pub use menu::{ContextMenu, MenuItem};
pub use anim::{animations_enabled, set_animations};
pub use input::{Clipboard, Key, KeyResult, MemoryClipboard, Modifiers};
pub use text::{FontId, TextEngine};
pub use textbox::{InputFilter, TextBox, TextCtx};
pub use widgets::{Button, ButtonStyle, ListView, ProgressBar, UiFonts, UiTheme};
