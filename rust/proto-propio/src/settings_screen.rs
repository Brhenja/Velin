//! La pantalla de Ajustes (sección General) hecha con la interfaz propia: listas desplegables, cajas de texto y casillas.
//! Lee y escribe el mismo `settings.json` que la versión en C#. No sabe nada de ventanas.

use velin_core::models::{AppSettings, ThemeDefinition};
use velin_core::services::font_choices::{normalize_ui_style, UI_STYLE_LEGACY, UI_STYLE_NEW};
use velin_core::services::language::{LanguageInfo, Localization};
use crate::screen::{TOP, WINDOW_WIDTH};
use velin_ui::{Button, ButtonStyle, Canvas, Checkbox, Control, Dropdown, Form, InputFilter, Rect, RgbaImage, TextBox, TextEngine, TitleBar, UiFonts, UiTheme};

pub const ID_LANGUAGE: &str = "language";
pub const ID_THEME: &str = "theme";
pub const ID_UI_STYLE: &str = "ui_style";
pub const ID_USERNAME: &str = "username";
pub const ID_RAM: &str = "ram";
pub const ID_CF_KEY: &str = "cf_key";
pub const ID_SPLASH: &str = "splash";
pub const ID_CLICK: &str = "click";
pub const ID_CONFIRM_DELETE: &str = "confirm_delete";
pub const ID_KEEP_OPEN: &str = "keep_open";
pub const ID_CHECK_UPDATES: &str = "check_updates";
pub const ID_SAVE: &str = "save";
pub const ID_CANCEL: &str = "cancel";

pub const MIN_RAM_MB: i32 = 256;
pub const MAX_RAM_MB: i32 = 131072;

pub struct SettingsScreen {
    pub form: Form,
    /// La barra de título (la misma que la de la ventana principal).
    pub title: TitleBar,
    languages: Vec<LanguageInfo>,
    theme_names: Vec<String>,
}

impl SettingsScreen {
    pub fn new(settings: &AppSettings, loc: &Localization, languages: Vec<LanguageInfo>, themes: &[ThemeDefinition], ui_theme: UiTheme) -> SettingsScreen {
        let mut form = Form::new(ui_theme);
        let label_x = 24.0;
        let control_x = 240.0;
        let control_w = 380.0;

        // Idioma, tema y estilo de interfaz: desplegables.
        let language_index = languages.iter().position(|l| l.code.eq_ignore_ascii_case(&settings.language)).unwrap_or(0);
        form.add_label(Rect::new(label_x, TOP + 26.0, 200.0, 20.0), &loc.t("lbl_language"), false);
        let names: Vec<String> = languages.iter().map(|l| l.name.clone()).collect();
        form.add(ID_LANGUAGE, Control::Drop(Dropdown::new(Rect::new(control_x, TOP + 20.0, control_w, 28.0), names, language_index)));

        let theme_names: Vec<String> = themes.iter().map(|t| t.name.clone()).collect();
        let theme_index = theme_names.iter().position(|n| *n == settings.theme_name).unwrap_or(0);
        form.add_label(Rect::new(label_x, TOP + 68.0, 200.0, 20.0), &loc.t("lbl_theme"), false);
        form.add(ID_THEME, Control::Drop(Dropdown::new(Rect::new(control_x, TOP + 62.0, control_w, 28.0), theme_names.clone(), theme_index)));

        let style_index = if normalize_ui_style(Some(&settings.ui_style)) == UI_STYLE_LEGACY { 1 } else { 0 };
        form.add_label(Rect::new(label_x, TOP + 110.0, 200.0, 20.0), &loc.t("lbl_ui_style"), false);
        form.add(ID_UI_STYLE, Control::Drop(Dropdown::new(Rect::new(control_x, TOP + 104.0, control_w, 28.0), vec!["Velin New".to_string(), "Velin Legacy".to_string()], style_index)));

        // Usuario y RAM: cajas de texto.
        form.add_label(Rect::new(label_x, TOP + 152.0, 200.0, 20.0), &loc.t("lbl_default_username"), false);
        let mut username = TextBox::new(Rect::new(control_x, TOP + 146.0, control_w, 28.0), &settings.default_username);
        username.editor.max_len = Some(16);
        form.add(ID_USERNAME, Control::Text(username));

        form.add_label(Rect::new(label_x, TOP + 194.0, 200.0, 20.0), &loc.t("lbl_default_ram"), false);
        let mut ram = TextBox::new(Rect::new(control_x, TOP + 188.0, 140.0, 28.0), &settings.default_ram_mb.to_string());
        ram.filter = InputFilter::Digits;
        ram.editor.max_len = Some(6);
        form.add(ID_RAM, Control::Text(ram));

        // La key de CurseForge: el texto es largo, va arriba de su caja.
        form.add_label(Rect::new(label_x, TOP + 232.0, 596.0, 20.0), &loc.t("lbl_cf_key"), false);
        let mut key = TextBox::new(Rect::new(label_x, TOP + 254.0, 596.0, 28.0), &settings.curse_forge_api_key);
        key.placeholder = "console.curseforge.com".to_string();
        form.add(ID_CF_KEY, Control::Text(key));

        // Casillas.
        let checks: [(&str, &str, bool); 5] = [
            (ID_SPLASH, "chk_splash", settings.show_splash),
            (ID_CLICK, "chk_click", settings.click_sound_enabled),
            (ID_CONFIRM_DELETE, "chk_confirm_delete", settings.confirm_delete),
            (ID_KEEP_OPEN, "chk_keep_open", settings.keep_launcher_open),
            (ID_CHECK_UPDATES, "chk_check_updates", settings.check_updates_on_start),
        ];
        for (i, (id, key, value)) in checks.iter().enumerate() {
            form.add(id, Control::Check(Checkbox::new(Rect::new(label_x, TOP + (300.0 + i as f32 * 30.0), 612.0, 24.0), &loc.t(key), *value)));
        }

        form.add(ID_SAVE, Control::Button(Button::new(Rect::new(428.0, TOP + 474.0, 100.0, 34.0), &loc.t("btn_save"), ButtonStyle::Primary)));
        form.add(ID_CANCEL, Control::Button(Button::new(Rect::new(536.0, TOP + 474.0, 100.0, 34.0), &loc.t("btn_cancel"), ButtonStyle::Normal)));

        let title = TitleBar::new(&loc.t("btn_settings"), WINDOW_WIDTH, Some(RgbaImage::velin_icon()));
        SettingsScreen { form, title, languages, theme_names }
    }

    /// El nombre del tema que está elegido ahora en el desplegable (aunque todavía no se haya guardado).
    pub fn selected_theme_name(&self) -> Option<String> {
        self.form.selected(ID_THEME).and_then(|i| self.theme_names.get(i)).cloned()
    }

    /// Cambia los colores de la pantalla en el acto (vista previa del tema elegido).
    pub fn set_theme(&mut self, theme: UiTheme) {
        self.form.theme = theme;
        self.form.mark_all(Rect::new(0.0, 0.0, WINDOW_WIDTH, crate::screen::WINDOW_HEIGHT));
    }

    /// Dibuja la pantalla: fondo, barra de título y controles. `region` = solo esa zona (o toda la ventana si es `None`).
    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| self.title.draw(canvas, text, fonts, &theme));
    }

    /// Los ajustes que quedaron en el formulario, sobre una copia de `base` (todo lo que esta pantalla no muestra se conserva).
    pub fn collect(&self, base: &AppSettings) -> AppSettings {
        let mut s = base.clone();
        if let Some(l) = self.form.selected(ID_LANGUAGE).and_then(|i| self.languages.get(i)) {
            s.language = l.code.clone();
        }
        if let Some(name) = self.form.selected(ID_THEME).and_then(|i| self.theme_names.get(i)) {
            s.theme_name = name.clone();
        }
        s.ui_style = if self.form.selected(ID_UI_STYLE) == Some(1) { UI_STYLE_LEGACY.to_string() } else { UI_STYLE_NEW.to_string() };

        let username = self.form.text_of(ID_USERNAME).unwrap_or_default();
        if !username.trim().is_empty() {
            s.default_username = username.trim().to_string();
        }
        if let Some(ram) = self.form.text_of(ID_RAM).and_then(|t| t.trim().parse::<i32>().ok()) {
            s.default_ram_mb = ram.clamp(MIN_RAM_MB, MAX_RAM_MB);
        }
        s.curse_forge_api_key = self.form.text_of(ID_CF_KEY).unwrap_or_default().trim().to_string();

        let check = |id: &str, current: bool| self.form.checked(id).unwrap_or(current);
        s.show_splash = check(ID_SPLASH, s.show_splash);
        s.click_sound_enabled = check(ID_CLICK, s.click_sound_enabled);
        s.confirm_delete = check(ID_CONFIRM_DELETE, s.confirm_delete);
        s.keep_launcher_open = check(ID_KEEP_OPEN, s.keep_launcher_open);
        s.check_updates_on_start = check(ID_CHECK_UPDATES, s.check_updates_on_start);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velin_core::services::paths::Paths;
    use velin_core::services::{language, settings, themes};
    use velin_ui::{Key, MemoryClipboard, Modifiers, TextCtx, TextEngine, UiFonts};

    fn assets() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets")
    }

    fn fixture() -> (Paths, Localization, Vec<LanguageInfo>, Vec<ThemeDefinition>) {
        // Un directorio base temporal (distinto en cada prueba, porque corren en paralelo) con los idiomas y temas reales del repo.
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("velin-settings-screen-{}-{}", std::process::id(), n));
        let _ = std::fs::remove_dir_all(&base);
        for (from, to) in [("Lang", base.join("Assets").join("Lang")), ("Themes", base.join("Assets").join("Themes"))] {
            std::fs::create_dir_all(&to).unwrap();
            for entry in std::fs::read_dir(assets().join(from)).unwrap() {
                let path = entry.unwrap().path();
                std::fs::copy(&path, to.join(path.file_name().unwrap())).unwrap();
            }
        }
        let paths = Paths::new(base);
        let loc = Localization::load(Some("es"), &paths.built_in_lang_dir(), &paths.user_lang_dir());
        let languages = language::available(&paths.built_in_lang_dir(), &paths.user_lang_dir());
        let theme_list = themes::load_all(&paths);
        (paths, loc, languages, theme_list)
    }

    fn screen(settings: &AppSettings) -> (SettingsScreen, Paths) {
        let (paths, loc, languages, theme_list) = fixture();
        (SettingsScreen::new(settings, &loc, languages, &theme_list, UiTheme::default()), paths)
    }

    #[test]
    fn el_formulario_muestra_los_ajustes_actuales_y_los_devuelve_sin_cambios() {
        let mut s = AppSettings::default();
        s.language = "en".into();
        s.ui_style = "legacy".into();
        s.theme_name = "Flash (arcade)".into();
        s.default_username = "Brhenja".into();
        s.default_ram_mb = 4096;
        s.curse_forge_api_key = "abc123".into();
        s.show_splash = false;
        s.keep_launcher_open = true;

        let (screen, _) = screen(&s);
        assert_eq!(screen.form.text_of(ID_USERNAME).as_deref(), Some("Brhenja"));
        assert_eq!(screen.form.text_of(ID_RAM).as_deref(), Some("4096"));
        assert_eq!(screen.form.checked(ID_SPLASH), Some(false));
        assert_eq!(screen.form.checked(ID_KEEP_OPEN), Some(true));
        assert_eq!(screen.form.selected(ID_UI_STYLE), Some(1));
        assert_eq!(screen.collect(&s), s);
    }

    #[test]
    fn lo_que_la_pantalla_no_muestra_se_conserva() {
        let mut s = AppSettings::default();
        s.proxy_host = "proxy.local".into();
        s.proxy_port = 8080;
        s.global_jvm_args = "-Xss2M".into();
        s.default_account_id = "cuenta-1".into();
        let (screen, _) = screen(&s);
        let out = screen.collect(&s);
        assert_eq!((out.proxy_host.as_str(), out.proxy_port, out.global_jvm_args.as_str(), out.default_account_id.as_str()), ("proxy.local", 8080, "-Xss2M", "cuenta-1"));
    }

    #[test]
    fn escribir_elegir_y_guardar_de_punta_a_punta() {
        let base = AppSettings::default();
        let (mut screen, paths) = screen(&base);
        let (text, font) = {
            let mut e = TextEngine::new();
            let bytes = std::fs::read(assets().join("MedievalSharp.ttf")).unwrap();
            let id = e.add_font(bytes).unwrap();
            (e, id)
        };
        let mut text = text;
        let mut clip = MemoryClipboard::default();
        let fonts = UiFonts { ui: font, plain: font };
        let mut ctx = TextCtx { text: &mut text, fonts, scale: 1.0, clipboard: &mut clip };

        // Usuario: clic en la caja, seleccionar todo y escribir un nombre con acentos.
        screen.form.mouse_down(&mut ctx, 300.0, 160.0 + TOP, Modifiers::NONE, 1000);
        screen.form.mouse_up(300.0, 160.0 + TOP);
        screen.form.key(&mut ctx, &Key::Char("a".into()), Modifiers::CTRL);
        screen.form.key(&mut ctx, &Key::Char("Ñandú".into()), Modifiers::NONE);

        // RAM: solo dígitos.
        screen.form.set_focus_id(ID_RAM);
        screen.form.key(&mut ctx, &Key::Char("a".into()), Modifiers::CTRL);
        screen.form.key(&mut ctx, &Key::Char("4G096x".into()), Modifiers::NONE);

        // Estilo: desplegable con el teclado (flecha abajo = Velin Legacy).
        screen.form.set_focus_id(ID_UI_STYLE);
        screen.form.key(&mut ctx, &Key::Down, Modifiers::NONE);

        // Una casilla con la barra espaciadora.
        screen.form.set_focus_id(ID_CLICK);
        screen.form.key(&mut ctx, &Key::Char(" ".into()), Modifiers::NONE);

        let result = screen.collect(&base);
        assert_eq!(result.default_username, "Ñandú");
        assert_eq!(result.default_ram_mb, 4096);
        assert_eq!(result.ui_style, "legacy");
        assert!(!result.click_sound_enabled);

        // Se guarda en settings.json y se lee de vuelta igual (el mismo archivo que usa la versión en C#).
        settings::save(&paths, &result).unwrap();
        assert_eq!(settings::load(&paths), result);
    }

    #[test]
    fn la_ram_se_limita_y_un_texto_vacio_conserva_el_valor_anterior() {
        let base = AppSettings::default();
        let (mut screen, _) = screen(&base);
        screen.form.set_text(ID_RAM, "1");
        assert_eq!(screen.collect(&base).default_ram_mb, MIN_RAM_MB);
        screen.form.set_text(ID_RAM, "999999");
        assert_eq!(screen.collect(&base).default_ram_mb, MAX_RAM_MB);
        screen.form.set_text(ID_RAM, "");
        assert_eq!(screen.collect(&base).default_ram_mb, base.default_ram_mb);
        screen.form.set_text(ID_USERNAME, "   ");
        assert_eq!(screen.collect(&base).default_username, base.default_username);
    }

    #[test]
    fn el_idioma_y_el_tema_elegidos_se_guardan_por_su_codigo_y_nombre() {
        let base = AppSettings::default();
        let (mut screen, _) = screen(&base);
        let idioma_antes = screen.collect(&base).language;
        assert_eq!(idioma_antes, "es");
        // Se elige el tema siguiente con el teclado.
        screen.form.set_focus_id(ID_THEME);
        let (mut text, font) = {
            let mut e = TextEngine::new();
            let id = e.add_font(std::fs::read(assets().join("MedievalSharp.ttf")).unwrap()).unwrap();
            (e, id)
        };
        let mut clip = MemoryClipboard::default();
        let mut ctx = TextCtx { text: &mut text, fonts: UiFonts { ui: font, plain: font }, scale: 1.0, clipboard: &mut clip };
        screen.form.key(&mut ctx, &Key::Down, Modifiers::NONE);
        let mut tema = screen.collect(&base).theme_name;
        if tema == base.theme_name {
            // Era el último de la lista: con la flecha de arriba sí cambia.
            screen.form.key(&mut ctx, &Key::Up, Modifiers::NONE);
            tema = screen.collect(&base).theme_name;
        }
        assert_ne!(tema, base.theme_name);
        assert!(!tema.is_empty());
    }
}
