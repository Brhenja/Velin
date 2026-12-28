//! Pantalla principal del prototipo. No sabe nada de ventanas: recibe los eventos del mouse ya en unidades lógicas y dibuja
//! sobre un `Canvas`. Por eso se puede probar sin abrir ninguna ventana.

/// Los métodos que repiten todas las pantallas hechas con un `Form`: tema, zona a redibujar y animaciones. La pantalla tiene que tener
/// un campo `form` y una función `window_rect()`. Con `text`, también los del cursor que parpadea en las cajas de texto.
#[macro_export]
macro_rules! form_screen_basics {
    ($screen:ty) => {
        impl $screen {
            pub fn set_theme(&mut self, theme: velin_ui::UiTheme) {
                self.form.theme = theme;
                self.form.mark_all(window_rect());
            }

            pub fn has_damage(&self) -> bool {
                self.form.has_damage()
            }

            pub fn take_damage(&mut self) -> Option<velin_ui::Rect> {
                self.form.take_damage()
            }

            pub fn mark_all(&mut self) {
                self.form.mark_all(window_rect());
            }

            pub fn animating(&self) -> bool {
                self.form.animating()
            }

            pub fn tick(&mut self, dt: f32) -> bool {
                self.form.tick(dt)
            }
        }
    };
    ($screen:ty, text) => {
        $crate::form_screen_basics!($screen);

        impl $screen {
            pub fn wants_blink(&self) -> bool {
                self.form.wants_blink()
            }

            pub fn tick_caret(&mut self) -> bool {
                self.form.tick_caret()
            }

            pub fn wants_text_cursor(&self, x: f32, y: f32) -> bool {
                self.form.wants_text_cursor(x, y)
            }
        }
    };
}

pub mod accounts_screen;
pub mod backups_screen;
pub mod content_screen;
pub mod details_screen;
pub mod dialogs;
pub mod info_screen;
pub mod launch_options_screen;
pub mod launcher_import_screen;
pub mod mods_screen;
pub mod vault_screen;
pub mod version_screen;
pub mod screen;
pub mod search_pane;
pub mod settings_screen;
