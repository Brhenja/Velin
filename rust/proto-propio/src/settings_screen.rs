//! La pantalla de Ajustes, con la misma forma que la de la versión en C#: a la izquierda la lista de secciones (General, Juego, Java,
//! Contenido, Sonido, Red y datos, Acerca de), a la derecha las opciones de la sección elegida, y abajo Guardar y Cerrar.
//! Lee y escribe el mismo `settings.json` que la versión en C#. No sabe nada de ventanas: devuelve `SettingsEvent`s.

use crate::screen::{TOP, WINDOW_WIDTH};
use velin_core::models::{AppSettings, ThemeDefinition};
use velin_core::services::font_choices::{self, normalize_ui_style, UI_STYLE_LEGACY, UI_STYLE_NEW};
use velin_core::services::language::{self, LanguageInfo, Localization};
use velin_core::services::paths::Paths;
use velin_core::services::sound::{saved_sounds, SECOND_CLICK, THIRD_CLICK};
use velin_core::services::{app_info, cache};
use velin_ui::{
    Button, ButtonStyle, Canvas, Checkbox, Control, Dropdown, Form, FormEvent, InputFilter, Key, ListView, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine,
    TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const ID_LANGUAGE: &str = "language";
pub const ID_THEME: &str = "theme";
pub const ID_FONT: &str = "font";
pub const ID_UI_STYLE: &str = "ui_style";
pub const ID_USERNAME: &str = "username";
pub const ID_SPLASH: &str = "splash";
pub const ID_CONFIRM_DELETE: &str = "confirm_delete";
pub const ID_KEEP_OPEN: &str = "keep_open";
pub const ID_CHECK_UPDATES: &str = "check_updates";
pub const ID_ANIMATIONS: &str = "animations";
pub const ID_RAM: &str = "ram";
pub const ID_OPT_FLAGS: &str = "opt_flags";
pub const ID_JVM_ARGS: &str = "jvm_args";
pub const ID_BACKUP: &str = "backup";
pub const ID_GRAAL_BTN: &str = "graal_btn";
pub const ID_GRAAL_ENABLED: &str = "graal_enabled";
pub const ID_SEMERU_MAJOR: &str = "semeru_major";
pub const ID_SEMERU_BTN: &str = "semeru_btn";
pub const ID_SEMERU_ENABLED: &str = "semeru_enabled";
pub const ID_SOURCE: &str = "source";
pub const ID_CF_KEY: &str = "cf_key";
pub const ID_WIN_FILES: &str = "win_files";
pub const ID_CLICK: &str = "click";
pub const ID_SOUND_1: &str = "sound_1";
pub const ID_SOUND_2: &str = "sound_2";
pub const ID_SOUND_3: &str = "sound_3";
pub const ID_SOUND_FILE: &str = "sound_file";
pub const ID_SOUND_RESET: &str = "sound_reset";

const SECTION_SOUND: usize = 4;
pub const ID_SOUND_DELETE: &str = "sound_delete";
const ID_SEARCH: &str = "search";
const DEFAULT_VOLUME: i32 = 80;
pub const ID_PROXY: &str = "proxy";
pub const ID_OPEN_DATA: &str = "open_data";
pub const ID_CLEAR_CACHE: &str = "clear_cache";
pub const ID_UPDATE_BTN: &str = "update_btn";
pub const ID_CANCEL: &str = "cancel";

pub const MIN_RAM_MB: i32 = 512;
pub const MAX_RAM_MB: i32 = 32768;

/// Alto del contenido de Ajustes en el C# (`LockSize(660, 540)`); con la barra de título, la ventana crece a `SETTINGS_HEIGHT`.
pub const SETTINGS_CONTENT_HEIGHT: f32 = 540.0;
pub const SETTINGS_HEIGHT: f32 = SETTINGS_CONTENT_HEIGHT + TOP;

const PANEL_X: f32 = 176.0;
const SECTION_KEYS: [&str; 7] = ["nav_general", "nav_game", "nav_java", "nav_content", "nav_sound", "nav_network", "nav_about"];
const SECTION_NETWORK: usize = 5;
const SECTION_ABOUT: usize = 6;
/// Filas de la barra izquierda: la sección que abre cada una (`None` = el título "Avanzado").
const NAV: [Option<usize>; 8] = [Some(0), Some(1), Some(3), Some(4), None, Some(2), Some(5), Some(6)];

/// Lo que encuentra el buscador: clave del texto y sección donde está.
const SEARCHABLE: [(&str, usize); 23] = [
    ("lbl_language", 0), ("lbl_theme", 0), ("lbl_font", 0), ("lbl_ui_style", 0), ("chk_splash", 0), ("chk_check_updates", 0), ("chk_animations", 0),
    ("lbl_default_ram", 1), ("lbl_default_username", 1), ("chk_keep_open", 1), ("chk_confirm_delete", 1), ("chk_backup", 1),
    ("lbl_default_source", 3), ("lbl_cf_key", 3), ("chk_windows_file_manager", 3),
    ("chk_click", 4),
    ("lbl_java_optional", 2), ("chk_optimized_flags", 2), ("lbl_global_jvm", 2),
    ("lbl_proxy", 5), ("btn_open_data", 5), ("btn_clear_cache", 5),
    ("btn_check_launcher_updates", 6),
];

/// Para buscar sin fijarse en mayúsculas ni acentos.
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            other => other,
        })
        .collect()
}

fn search_box() -> Rect {
    Rect::new(12.0, 12.0 + TOP, 150.0, 26.0)
}

fn results_area() -> Rect {
    px(0.0, 0.0, 472.0, 448.0)
}

/// Ayuda que se muestra abajo al pasar el mouse: sección, zona (dentro del panel) y clave del texto.
const HELP: [(usize, [f32; 4], &str); 7] = [
    (1, [0.0, 0.0, 300.0, 46.0], "help_ram"),
    (1, [0.0, 126.0, 460.0, 40.0], "help_keep_open"),
    (1, [0.0, 206.0, 460.0, 40.0], "help_backup"),
    (3, [0.0, 152.0, 460.0, 40.0], "help_files"),
    (2, [0.0, 246.0, 460.0, 40.0], "help_flags"),
    (5, [0.0, 0.0, 340.0, 46.0], "help_proxy"),
    (5, [0.0, 144.0, 220.0, 30.0], "help_cache"),
];

fn message_area() -> Rect {
    Rect::new(12.0, 488.0 + TOP, 528.0, 40.0)
}

const SEMERU_MAJORS: [i32; 3] = [8, 17, 21];

/// Lo que pasa en la pantalla de Ajustes y tiene que atender quien la maneja.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsEvent {
    /// Cerrar sin guardar.
    Close,
    DragWindow,
    Minimize,
    /// Se eligió otro tema: mostrarlo en el acto.
    ThemeChanged,
    /// Se eligió otro idioma: mostrarlo en el acto.
    LanguageChanged,
    OpenUrl(String),
    OpenDataFolder,
    /// Mirar si hay una versión nueva de Velin.
    CheckUpdates,
    /// Cambió algo del sonido: se aplica y se guarda en el acto.
    SoundChanged,
    /// Abrir el diálogo para elegir un WAV.
    ChooseSound,
}

#[derive(Clone, Debug)]
struct Link {
    section: usize,
    rect: Rect,
    text: String,
    url: String,
    hovered: bool,
}

pub struct SettingsScreen {
    /// Fondo, lista de secciones, Guardar y Cerrar.
    base: Form,
    /// Las opciones de cada sección (un formulario por sección, sin fondo propio).
    panels: Vec<Form>,
    nav: ListView,
    title: TitleBar,
    section: usize,
    languages: Vec<LanguageInfo>,
    theme_names: Vec<String>,
    /// El valor que se guarda para cada opción del desplegable de fuentes ("" = la predeterminada).
    font_values: Vec<String>,
    links: Vec<Link>,
    paths: Paths,
    cache_template: String,
    cache_text: String,
    proxy_invalid: String,
    /// Un aviso (por ejemplo un proxy mal escrito) que se muestra abajo a la izquierda.
    message: String,
    sound_path: String,
    volume: i32,
    dragging_volume: bool,
    /// Nombres de los dos sonidos de Velin y el texto "Volumen: {0} %".
    sound_names: [String; 3],
    volume_template: String,
    saved_label: String,
    saved_paths: Vec<String>,
    saved: ListView,
    /// Cuánto se mostró la sección recién elegida (0 a 1).
    reveal: f32,
    help_texts: Vec<String>,
    help: Option<usize>,
    search: Form,
    index: Vec<(String, usize)>,
    /// La sección de cada resultado que se muestra.
    found: Vec<usize>,
    results: ListView,
    search_hint: String,
    no_results: String,
}

fn saved_area() -> Rect {
    px(0.0, 222.0, 456.0, 224.0)
}

fn volume_bar() -> Rect {
    px(0.0, 170.0, 260.0, 16.0)
}

fn px(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(PANEL_X + x, 12.0 + TOP + y, w, h)
}

/// La zona de las opciones de la sección (a la derecha de la lista, arriba de Guardar y Cerrar).
fn panel_area() -> Rect {
    Rect::new(PANEL_X, 12.0 + TOP, 472.0, 470.0)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, WINDOW_WIDTH, SETTINGS_HEIGHT)
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn check(rect: Rect, label: &str, value: bool) -> Control {
    Control::Check(Checkbox::new(rect, label, value))
}

fn disabled_button(rect: Rect, label: &str) -> Control {
    let mut b = Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0);
    b.enabled = false;
    Control::Button(b)
}

impl SettingsScreen {
    pub fn new(settings: &AppSettings, loc: &Localization, languages: Vec<LanguageInfo>, themes: &[ThemeDefinition], ui_theme: UiTheme, paths: &Paths) -> SettingsScreen {
        let new_panel = || {
            let mut f = Form::new(ui_theme.clone());
            f.background = false;
            f.animate = true;
            f
        };
        let mut links: Vec<Link> = Vec::new();

        // ───── General ─────
        let mut g = new_panel();
        g.add_label(px(0.0, 0.0, 300.0, 20.0), &loc.t("lbl_language"), false);
        let language_index = languages.iter().position(|l| l.code.eq_ignore_ascii_case(&settings.language)).unwrap_or(0);
        let language_names: Vec<String> = languages.iter().map(|l| l.name.clone()).collect();
        g.add(ID_LANGUAGE, Control::Drop(Dropdown::new(px(0.0, 22.0, 260.0, 24.0), language_names, language_index)));

        g.add_label(px(0.0, 58.0, 220.0, 20.0), &loc.t("lbl_theme"), false);
        g.add_label(px(236.0, 58.0, 220.0, 20.0), &loc.t("lbl_font"), false);
        let theme_names: Vec<String> = themes.iter().map(|t| t.name.clone()).collect();
        let theme_index = theme_names.iter().position(|n| *n == settings.theme_name).unwrap_or(0);
        g.add(ID_THEME, Control::Drop(Dropdown::new(px(0.0, 80.0, 220.0, 24.0), theme_names.clone(), theme_index)));

        // Fuente: la predeterminada y la propia de Velin (las demás necesitan cargar fuentes del sistema, que todavía no se puede).
        let mut font_labels = vec![loc.t("font_default"), font_choices::MEDIEVAL.to_string()];
        let mut font_values = vec![String::new(), font_choices::MEDIEVAL.to_string()];
        let saved_font = font_choices::normalize(Some(settings.ui_font.as_str()));
        let font_index = if saved_font.is_empty() {
            0
        } else if let Some(i) = font_values.iter().position(|v| *v == saved_font) {
            i
        } else {
            // Una fuente elegida en la versión en C#: se conserva para no perderla al guardar.
            font_labels.push(saved_font.clone());
            font_values.push(saved_font);
            font_values.len() - 1
        };
        let mut font = Dropdown::new(px(236.0, 80.0, 220.0, 24.0), font_labels, font_index);
        font.enabled = language::cjk_font_names(loc.lang()).is_empty();
        g.add(ID_FONT, Control::Drop(font));
        g.add_text(px(0.0, 108.0, 456.0, 30.0), &loc.t("lbl_themes_hint"), 11.0, true, false, true);

        g.add_label(px(0.0, 140.0, 300.0, 20.0), &loc.t("lbl_ui_style"), false);
        let style_index = if normalize_ui_style(Some(&settings.ui_style)) == UI_STYLE_LEGACY { 1 } else { 0 };
        g.add(ID_UI_STYLE, Control::Drop(Dropdown::new(px(0.0, 162.0, 220.0, 24.0), vec!["Velin New".to_string(), "Velin Legacy".to_string()], style_index)));

        g.add(ID_SPLASH, check(px(0.0, 206.0, 460.0, 24.0), &loc.t("chk_splash"), settings.show_splash));
        g.add(ID_ANIMATIONS, check(px(0.0, 274.0, 460.0, 24.0), &loc.t("chk_animations"), settings.animations));
        g.add(ID_CHECK_UPDATES, check(px(0.0, 240.0, 460.0, 24.0), &loc.t("chk_check_updates"), settings.check_updates_on_start));

        // ───── Juego ─────
        let mut game = new_panel();
        game.add_label(px(0.0, 0.0, 400.0, 20.0), &loc.t("lbl_default_ram"), false);
        let mut ram = TextBox::new(px(0.0, 22.0, 150.0, 24.0), &settings.default_ram_mb.to_string());
        ram.filter = InputFilter::Digits;
        ram.editor.max_len = Some(5);
        game.add(ID_RAM, Control::Text(ram));
        game.add_label(px(0.0, 62.0, 300.0, 20.0), &loc.t("lbl_default_username"), false);
        let mut username = TextBox::new(px(0.0, 84.0, 200.0, 24.0), &settings.default_username);
        username.editor.max_len = Some(16);
        game.add(ID_USERNAME, Control::Text(username));
        game.add(ID_KEEP_OPEN, check(px(0.0, 126.0, 460.0, 40.0), &loc.t("chk_keep_open"), settings.keep_launcher_open));
        game.add(ID_CONFIRM_DELETE, check(px(0.0, 172.0, 460.0, 24.0), &loc.t("chk_confirm_delete"), settings.confirm_delete));
        game.add(ID_BACKUP, check(px(0.0, 206.0, 460.0, 40.0), &loc.t("chk_backup"), settings.backup_worlds_enabled));

        // ───── Java opcionales (se instalan desde la versión en C#; acá todavía no) ─────
        let mut java = new_panel();
        java.add_text(px(0.0, 0.0, 456.0, 24.0), &loc.t("lbl_java_optional"), 14.0, false, true, false);
        java.add_text(px(0.0, 28.0, 450.0, 48.0), &loc.t("lbl_java_hint"), 11.0, true, false, true);
        // Dos filas: nombre corto y estado a la izquierda; a la derecha el botón y la casilla.
        java.add_label(px(0.0, 84.0, 220.0, 20.0), "GraalVM 21", false);
        java.add_text(px(0.0, 104.0, 220.0, 18.0), &loc.t("java_status_missing"), 11.0, true, false, false);
        java.add(ID_GRAAL_BTN, disabled_button(px(230.0, 90.0, 110.0, 28.0), &loc.t("btn_download")));
        let mut graal = Checkbox::new(px(352.0, 92.0, 110.0, 24.0), &loc.t("chk_java_enabled"), false);
        graal.enabled = false;
        java.add(ID_GRAAL_ENABLED, Control::Check(graal));
        java.add_label(px(0.0, 138.0, 70.0, 20.0), "OpenJ9", false);
        java.add_text(px(0.0, 158.0, 220.0, 18.0), &loc.t("java_status_missing"), 11.0, true, false, false);
        let majors: Vec<String> = SEMERU_MAJORS.iter().map(|m| format!("Java {m}")).collect();
        java.add(ID_SEMERU_MAJOR, Control::Drop(Dropdown::new(px(80.0, 136.0, 100.0, 24.0), majors, SEMERU_MAJORS.len() - 1)));
        java.add(ID_SEMERU_BTN, disabled_button(px(230.0, 144.0, 110.0, 28.0), &loc.t("btn_download")));
        let mut semeru = Checkbox::new(px(352.0, 146.0, 110.0, 24.0), &loc.t("chk_java_enabled"), false);
        semeru.enabled = false;
        java.add(ID_SEMERU_ENABLED, Control::Check(semeru));
        java.add_text(px(0.0, 196.0, 456.0, 36.0), "Instalar o quitar estos Java desde Velin 2.0 todavía no está disponible; se hace desde la versión 1.x.", 11.0, true, false, true);

        java.add(ID_OPT_FLAGS, check(px(0.0, 246.0, 460.0, 40.0), &loc.t("chk_optimized_flags"), settings.use_optimized_flags));
        java.add_label(px(0.0, 292.0, 400.0, 20.0), &loc.t("lbl_global_jvm"), false);
        java.add(ID_JVM_ARGS, Control::Text(TextBox::new(px(0.0, 314.0, 440.0, 24.0), &settings.global_jvm_args)));
        java.add_text(px(0.0, 342.0, 456.0, 30.0), &loc.t("lbl_global_jvm_hint"), 11.0, true, false, true);

        // ───── Contenido ─────
        let mut content = new_panel();
        content.add_label(px(0.0, 0.0, 400.0, 20.0), &loc.t("lbl_default_source"), false);
        let source_index = if settings.default_content_source.eq_ignore_ascii_case("curseforge") { 1 } else { 0 };
        content.add(ID_SOURCE, Control::Drop(Dropdown::new(px(0.0, 22.0, 200.0, 24.0), vec!["Modrinth".to_string(), "CurseForge".to_string()], source_index)));
        content.add_label(px(0.0, 62.0, 456.0, 20.0), &loc.t("lbl_cf_key"), false);
        content.add(ID_CF_KEY, Control::Text(TextBox::new(px(0.0, 84.0, 340.0, 24.0), &settings.curse_forge_api_key)));
        links.push(Link { section: 3, rect: px(0.0, 112.0, 456.0, 18.0), text: loc.t("lbl_cf_key_link"), url: "https://console.curseforge.com/".to_string(), hovered: false });
        content.add(ID_WIN_FILES, check(px(0.0, 152.0, 460.0, 40.0), &loc.t("chk_windows_file_manager"), settings.use_windows_file_manager));

        // ───── Sonido ─────
        let mut sound = new_panel();
        sound.add(ID_CLICK, check(px(0.0, 0.0, 460.0, 24.0), &loc.t("chk_click"), settings.click_sound_enabled));
        let small = |x: f32, y: f32, w: f32, label: &str| Control::Button(Button::new(px(x, y, w, 30.0), label, ButtonStyle::Normal).with_font_size(13.0));
        sound.add(ID_SOUND_1, small(0.0, 58.0, 90.0, &loc.t("snd_click1")));
        sound.add(ID_SOUND_2, small(98.0, 58.0, 90.0, &loc.t("snd_click2")));
        sound.add(ID_SOUND_3, small(196.0, 58.0, 90.0, &loc.t("snd_click3")));
        sound.add(ID_SOUND_FILE, small(294.0, 58.0, 150.0, &loc.t("btn_browse")));
        sound.add(ID_SOUND_RESET, small(0.0, 96.0, 110.0, &loc.t("snd_reset")));

        sound.add(ID_SOUND_DELETE, small(118.0, 96.0, 110.0, &loc.t("ctx_delete")));

        // ───── Red y datos ─────
        let mut network = new_panel();
        network.add_label(px(0.0, 0.0, 400.0, 20.0), &loc.t("lbl_proxy"), false);
        let proxy_text = if !settings.proxy_host.is_empty() && settings.proxy_port > 0 { format!("{}:{}", settings.proxy_host, settings.proxy_port) } else { String::new() };
        network.add(ID_PROXY, Control::Text(TextBox::new(px(0.0, 22.0, 340.0, 24.0), &proxy_text)));
        network.add(ID_OPEN_DATA, Control::Button(Button::new(px(0.0, 70.0, 220.0, 30.0), &loc.t("btn_open_data"), ButtonStyle::Normal).with_font_size(13.0)));
        network.add(ID_CLEAR_CACHE, Control::Button(Button::new(px(0.0, 144.0, 220.0, 30.0), &loc.t("btn_clear_cache"), ButtonStyle::Normal).with_font_size(13.0)));

        // ───── Acerca de ─────
        let mut about = new_panel();
        about.add_text(px(0.0, 0.0, 456.0, 30.0), &format!("Velin {}", app_info::VERSION), 18.0, false, true, false);
        about.add_text(px(0.0, 36.0, 456.0, 24.0), &loc.t("lbl_credit"), 11.0, true, false, true);
        links.push(Link { section: SECTION_ABOUT, rect: px(0.0, 62.0, 456.0, 20.0), text: format!("GitHub: {}", app_info::REPO_URL), url: app_info::REPO_URL.to_string(), hovered: false });
        about.add(ID_UPDATE_BTN, Control::Button(Button::new(px(0.0, 96.0, 220.0, 30.0), &loc.t("btn_check_launcher_updates"), ButtonStyle::Normal).with_font_size(13.0)));
        about.add_text(px(0.0, 136.0, 450.0, 64.0), &loc.t("lbl_about_disclaimer"), 11.0, true, false, true);

        // ───── Lo de siempre: la lista de secciones y los botones de abajo ─────
        let mut base = Form::new(ui_theme);
        base.animate = true;
        base.add(ID_CANCEL, Control::Button(Button::new(Rect::new(548.0, 492.0 + TOP, 100.0, 32.0), &loc.t("btn_close"), ButtonStyle::Normal).with_font_size(13.0)));

        let names = NAV.iter().map(|row| row.map_or_else(|| loc.t("nav_advanced"), |i| loc.t(SECTION_KEYS[i]))).collect();
        let mut nav = ListView::new(Rect::new(12.0, 46.0 + TOP, 150.0, 436.0), names);
        nav.row_height = 30.0;
        nav.panel_style = true;
        nav.selected = Some(0);

        let mut search = Form::new(base.theme.clone());
        search.background = false;
        search.add(ID_SEARCH, Control::Text(TextBox::new(search_box(), "")));
        let index = SEARCHABLE.iter().map(|&(key, section)| (format!("{}  ·  {}", loc.t(key).trim_end_matches(':'), loc.t(SECTION_KEYS[section])), section)).collect();

        let paths = paths.clone();
        let cache_template = loc.t("lbl_cache_size");
        let mut screen = SettingsScreen {
            base,
            panels: vec![g, game, java, content, sound, network, about],
            nav,
            title: TitleBar::new(&loc.t("settings_title"), WINDOW_WIDTH, Some(RgbaImage::velin_icon())),
            section: 0,
            languages,
            theme_names,
            font_values,
            links,
            paths,
            cache_template,
            cache_text: String::new(),
            proxy_invalid: loc.t("proxy_invalid"),
            message: String::new(),
            sound_path: settings.click_sound_path.clone(),
            volume: settings.click_volume.clamp(0, 100),
            dragging_volume: false,
            sound_names: [loc.t("snd_click1"), loc.t("snd_click2"), loc.t("snd_click3")],
            volume_template: loc.t("snd_volume"),
            saved_label: loc.t("snd_saved"),
            help_texts: HELP.iter().map(|(_, _, key)| loc.t(key)).collect(),
            help: None,
            reveal: 1.0,
            search,
            index,
            found: Vec::new(),
            results: ListView::new(results_area(), Vec::new()),
            search_hint: loc.t("settings_search"),
            no_results: loc.t("settings_no_results"),
            saved_paths: Vec::new(),
            saved: ListView::new(saved_area(), Vec::new()),
        };
        screen.refresh_saved();
        screen.refresh_cache_text();
        screen
    }

    // ───────── Secciones ─────────

    pub fn section(&self) -> usize {
        self.section
    }

    /// Muestra otra sección (le saca el foco a lo que tenía la anterior).
    pub fn select_section(&mut self, index: usize) {
        let index = index.min(self.panels.len() - 1);
        self.clear_search();
        if index == self.section {
            return;
        }
        self.panels[self.section].blur(window_rect());
        self.section = index;
        self.reveal = if velin_ui::animations_enabled() { 0.0 } else { 1.0 };
        self.help = None;
        self.nav.selected = NAV.iter().position(|row| *row == Some(index));
        self.base.mark_all(window_rect());
    }

    // ───────── Buscador ─────────

    fn query(&self) -> String {
        self.search.text_of(ID_SEARCH).unwrap_or_default().trim().to_string()
    }

    fn searching(&self) -> bool {
        !self.query().is_empty()
    }

    fn update_results(&mut self) {
        let query = fold(&self.query());
        let (names, found): (Vec<String>, Vec<usize>) = self.index.iter().filter(|(label, _)| !query.is_empty() && fold(label).contains(&query)).cloned().unzip();
        let mut list = ListView::new(results_area(), names);
        list.row_height = 30.0;
        list.panel_style = true;
        list.selected = None;
        self.results = list;
        self.found = found;
        self.base.mark_all(window_rect());
    }

    fn clear_search(&mut self) {
        if self.searching() {
            self.search.set_text(ID_SEARCH, "");
            self.update_results();
        }
        self.search.blur(window_rect());
    }

    /// La flecha arriba o abajo en la barra izquierda (saltea el título "Avanzado").
    fn step_section(&mut self, down: bool) {
        let order: Vec<usize> = NAV.iter().flatten().copied().collect();
        let at = order.iter().position(|&i| i == self.section).unwrap_or(0);
        let next = if down { (at + 1).min(order.len() - 1) } else { at.saturating_sub(1) };
        self.select_section(order[next]);
    }

    fn draw_nav(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, theme: &UiTheme) {
        let scale = canvas.scale();
        for (row, target) in NAV.iter().enumerate() {
            let r = Rect::new(self.nav.rect.x, self.nav.rect.y + row as f32 * self.nav.row_height, self.nav.rect.w, self.nav.row_height);
            let selected = *target == Some(self.section);
            if target.is_some() && (selected || self.nav.hovered == Some(row)) {
                canvas.fill_rounded_rect(r.inset(1.0), 6.0, theme.accent.with_alpha(if selected { 0x38 } else { 0x1c }));
            }
            if selected {
                canvas.fill_rounded_rect(Rect::new(r.x + 1.0, r.y + 6.0, 3.0, r.h - 12.0), 1.5, theme.accent);
            }
            let (size, color) = if target.is_some() { (13.0, theme.text) } else { (11.0, theme.text.mix(theme.bg, 0.45)) };
            let label = text.ellipsize(fonts.ui, &self.nav.items[row], size, scale, r.w - 20.0);
            let y = r.y + (r.h - text.line_height(fonts.ui, size, scale)) / 2.0;
            text.draw(canvas, fonts.ui, &label, r.x + 12.0, y, size, color);
        }
    }

    fn refresh_cache_text(&mut self) {
        let mb = cache::megabytes_text(cache::size_bytes(&self.paths.cache_dir()));
        self.cache_text = self.cache_template.replace("{0}", &mb);
        self.base.mark(px(0.0, 112.0, 456.0, 28.0));
    }

    /// Muestra (o borra, con "") un aviso abajo a la izquierda.
    pub fn set_message(&mut self, text: &str) {
        self.message = text.to_string();
        self.base.mark(message_area());
    }

    // ───────── Sonido ─────────

    /// El sonido y el volumen elegidos en la pantalla.
    pub fn sound_choice(&self) -> (bool, String, i32) {
        let enabled = self.panels[SECTION_SOUND].checked(ID_CLICK).unwrap_or(true);
        (enabled, self.sound_path.clone(), self.volume)
    }

    pub fn set_sound_path(&mut self, path: &str) {
        self.sound_path = path.to_string();
        self.saved.selected = self.saved_paths.iter().position(|p| p == path);
        self.base.mark(px(0.0, 30.0, 456.0, 22.0));
        self.base.mark(saved_area().inset(-2.0));
        // Solo se pueden borrar los sonidos guardados por Velin.
        let deletable = self.saved.selected.is_some() && std::path::Path::new(path).starts_with(self.paths.data_dir().join("sounds"));
        if let Some(b) = self.panels[SECTION_SOUND].button_mut(ID_SOUND_DELETE) {
            b.enabled = deletable;
            self.base.mark(px(0.0, 96.0, 240.0, 30.0));
        }
    }

    fn delete_sound(&mut self) -> bool {
        if std::fs::remove_file(&self.sound_path).is_err() {
            return false;
        }
        self.sound_path.clear();
        self.refresh_saved();
        self.base.mark_all(window_rect());
        true
    }

    /// Vuelve a leer los sonidos guardados (y suma el elegido si está en otro lado, por ejemplo de una versión anterior).
    pub fn refresh_saved(&mut self) {
        let mut paths: Vec<String> = saved_sounds(&self.paths.data_dir().join("sounds")).iter().map(|p| p.to_string_lossy().to_string()).collect();
        let current = self.sound_path.clone();
        if !current.is_empty() && current != SECOND_CLICK && current != THIRD_CLICK && !paths.contains(&current) && std::path::Path::new(&current).is_file() {
            paths.push(current.clone());
        }
        let names = paths.iter().map(|p| std::path::Path::new(p).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
        let mut list = ListView::new(saved_area(), names);
        list.row_height = 28.0;
        list.panel_style = true;
        self.saved_paths = paths;
        self.saved = list;
        self.set_sound_path(&current);
        if let Some(i) = self.saved.selected {
            self.saved.ensure_visible(i);
        }
    }

    fn drag_volume(&mut self, x: f32) {
        let bar = volume_bar();
        let value = (((x - bar.x) / bar.w).clamp(0.0, 1.0) * 100.0).round() as i32;
        if value != self.volume {
            self.volume = value;
            self.base.mark(px(0.0, 140.0, 272.0, 50.0));
        }
    }

    // ───────── Tema ─────────

    /// El nombre del tema que está elegido ahora en el desplegable (aunque todavía no se haya guardado).
    pub fn selected_theme_name(&self) -> Option<String> {
        self.panels[0].selected(ID_THEME).and_then(|i| self.theme_names.get(i)).cloned()
    }

    /// El código del idioma que está elegido ahora en el desplegable.
    pub fn selected_language(&self) -> Option<String> {
        self.panels[0].selected(ID_LANGUAGE).and_then(|i| self.languages.get(i)).map(|l| l.code.clone())
    }

    /// Cambia los colores de toda la pantalla en el acto (vista previa del tema elegido).
    pub fn set_theme(&mut self, theme: UiTheme) {
        self.base.theme = theme.clone();
        self.search.theme = theme.clone();
        for panel in &mut self.panels {
            panel.theme = theme.clone();
        }
        self.base.mark_all(window_rect());
    }

    // ───────── Guardar ─────────

    fn collect_inner(&self, base: &AppSettings, strict: bool) -> Result<AppSettings, String> {
        let g = &self.panels[0];
        let game = &self.panels[1];
        let java = &self.panels[2];
        let content = &self.panels[3];
        let sound = &self.panels[4];
        let network = &self.panels[5];
        let mut s = base.clone();

        if let Some(l) = g.selected(ID_LANGUAGE).and_then(|i| self.languages.get(i)) {
            s.language = l.code.clone();
        }
        if let Some(name) = g.selected(ID_THEME).and_then(|i| self.theme_names.get(i)) {
            s.theme_name = name.clone();
        }
        if let Some(value) = g.selected(ID_FONT).and_then(|i| self.font_values.get(i)) {
            s.ui_font = value.clone();
        }
        s.ui_style = if g.selected(ID_UI_STYLE) == Some(1) { UI_STYLE_LEGACY.to_string() } else { UI_STYLE_NEW.to_string() };
        let username = game.text_of(ID_USERNAME).unwrap_or_default();
        s.default_username = if username.trim().is_empty() { "Player".to_string() } else { username.trim().to_string() };
        s.show_splash = g.checked(ID_SPLASH).unwrap_or(s.show_splash);
        s.confirm_delete = game.checked(ID_CONFIRM_DELETE).unwrap_or(s.confirm_delete);
        s.keep_launcher_open = game.checked(ID_KEEP_OPEN).unwrap_or(s.keep_launcher_open);
        s.animations = g.checked(ID_ANIMATIONS).unwrap_or(s.animations);
        s.check_updates_on_start = g.checked(ID_CHECK_UPDATES).unwrap_or(s.check_updates_on_start);

        if let Some(ram) = game.text_of(ID_RAM).and_then(|t| t.trim().parse::<i32>().ok()) {
            s.default_ram_mb = ram.clamp(MIN_RAM_MB, MAX_RAM_MB);
        }
        s.use_optimized_flags = java.checked(ID_OPT_FLAGS).unwrap_or(s.use_optimized_flags);
        s.global_jvm_args = java.text_of(ID_JVM_ARGS).unwrap_or_default().trim().to_string();
        s.backup_worlds_enabled = game.checked(ID_BACKUP).unwrap_or(s.backup_worlds_enabled);

        s.default_content_source = if content.selected(ID_SOURCE) == Some(1) { "curseforge".to_string() } else { "modrinth".to_string() };
        s.curse_forge_api_key = content.text_of(ID_CF_KEY).unwrap_or_default().trim().to_string();
        s.use_windows_file_manager = content.checked(ID_WIN_FILES).unwrap_or(s.use_windows_file_manager);
        s.click_sound_enabled = sound.checked(ID_CLICK).unwrap_or(s.click_sound_enabled);
        s.click_sound_path = self.sound_path.clone();
        s.click_volume = self.volume;

        // Proxy: "host:puerto" (vacío = sin proxy).
        let proxy = network.text_of(ID_PROXY).unwrap_or_default();
        let proxy = proxy.trim();
        if proxy.is_empty() {
            s.proxy_host = String::new();
            s.proxy_port = 0;
        } else {
            match proxy.rfind(':').filter(|&cut| cut > 0).and_then(|cut| proxy[cut + 1..].parse::<i32>().ok().filter(|p| (1..=65535).contains(p)).map(|p| (cut, p))) {
                Some((cut, port)) => {
                    s.proxy_host = proxy[..cut].trim().to_string();
                    s.proxy_port = port;
                }
                None if strict => return Err(self.proxy_invalid.clone()),
                None => {}
            }
        }
        Ok(s)
    }

    /// Los ajustes que quedaron en la pantalla, sobre una copia de `base` (todo lo que esta pantalla no muestra se conserva). Si el proxy
    /// está mal escrito, avisa con el texto del error y lleva a la sección "Red y datos".
    /// Como `collect`, pero sin moverse de sección si algo está mal (para guardar solo mientras se usa).
    pub fn try_collect(&mut self, base: &AppSettings) -> Result<AppSettings, String> {
        self.collect_inner(base, true)
    }

    pub fn collect(&mut self, base: &AppSettings) -> Result<AppSettings, String> {
        let result = self.collect_inner(base, true);
        if result.is_err() {
            self.select_section(SECTION_NETWORK);
        }
        result
    }

    /// Lo mismo, pero sin validar nada (un proxy mal escrito queda como estaba): sirve para rearmar la pantalla en otro idioma sin perder lo
    /// que se venía cambiando.
    pub fn snapshot(&self, base: &AppSettings) -> AppSettings {
        self.collect_inner(base, false).unwrap_or_else(|_| base.clone())
    }

    // ───────── Zona que cambió ─────────

    pub fn has_damage(&self) -> bool {
        self.base.has_damage() || self.search.has_damage() || self.panels[self.section].has_damage()
    }

    pub fn take_damage(&mut self) -> Option<Rect> {
        [self.base.take_damage(), self.search.take_damage(), self.panels[self.section].take_damage()].into_iter().flatten().reduce(union)
    }

    pub fn mark_all(&mut self) {
        self.base.mark_all(window_rect());
    }

    pub fn has_open_list(&self) -> bool {
        self.panels[self.section].has_open_list()
    }

    pub fn wants_blink(&self) -> bool {
        self.search.wants_blink() || self.panels[self.section].wants_blink()
    }

    pub fn tick_caret(&mut self) -> bool {
        if self.search.focus_id().is_some() {
            return self.search.tick_caret();
        }
        self.panels[self.section].tick_caret()
    }

    pub fn wants_text_cursor(&self, x: f32, y: f32) -> bool {
        self.search.wants_text_cursor(x, y) || (!self.searching() && self.panels[self.section].wants_text_cursor(x, y))
    }

    // ───────── Eventos ─────────

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<SettingsEvent> {
        let mut out = Vec::new();
        for event in events {
            match event {
                FormEvent::Activated(id) => match id.as_str() {
                    ID_CANCEL => out.push(SettingsEvent::Close),
                    ID_OPEN_DATA => out.push(SettingsEvent::OpenDataFolder),
                    ID_CLEAR_CACHE => {
                        cache::clear(&self.paths.cache_dir());
                        self.refresh_cache_text();
                    }
                    ID_UPDATE_BTN => out.push(SettingsEvent::CheckUpdates),
                    ID_SOUND_1 => {
                        self.set_sound_path("");
                        out.push(SettingsEvent::SoundChanged);
                    }
                    ID_SOUND_2 => {
                        self.set_sound_path(SECOND_CLICK);
                        out.push(SettingsEvent::SoundChanged);
                    }
                    ID_SOUND_DELETE => {
                        if self.delete_sound() {
                            out.push(SettingsEvent::SoundChanged);
                        }
                    }
                    ID_SOUND_3 => {
                        self.set_sound_path(THIRD_CLICK);
                        out.push(SettingsEvent::SoundChanged);
                    }
                    ID_SOUND_FILE => out.push(SettingsEvent::ChooseSound),
                    ID_SOUND_RESET => {
                        self.set_sound_path("");
                        self.volume = DEFAULT_VOLUME;
                        self.base.mark(px(0.0, 140.0, 272.0, 50.0));
                        out.push(SettingsEvent::SoundChanged);
                    }
                    _ => {}
                },
                FormEvent::Changed(id) => match id.as_str() {
                    ID_THEME => out.push(SettingsEvent::ThemeChanged),
                    ID_LANGUAGE => out.push(SettingsEvent::LanguageChanged),
                    ID_CLICK => out.push(SettingsEvent::SoundChanged),
                    _ => {}
                },
            }
        }
        out
    }

    pub fn animating(&self) -> bool {
        self.reveal < 1.0 || self.base.animating() || self.panels[self.section].animating()
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        if self.reveal < 1.0 {
            self.reveal = (self.reveal + dt / 200.0).min(1.0);
            self.base.mark(panel_area());
        }
        self.base.tick(dt);
        self.panels[self.section].tick(dt);
        self.animating()
    }

    pub fn mouse_move(&mut self, ctx: &mut TextCtx, x: f32, y: f32) {
        if self.dragging_volume {
            self.drag_volume(x);
            return;
        }
        let help = if self.searching() {
            None
        } else {
            HELP.iter().position(|&(section, [hx, hy, w, h], _)| section == self.section && px(hx, hy, w, h).contains(x, y))
        };
        if help != self.help {
            self.help = help;
            self.base.mark(message_area());
        }
        if self.title.mouse_move(x, y) {
            let r = self.title.rect();
            self.base.mark(r);
        }
        let mut dirty: Vec<Rect> = Vec::new();
        for link in self.links.iter_mut().filter(|l| l.section == self.section) {
            let hovered = link.rect.contains(x, y);
            if hovered != link.hovered {
                link.hovered = hovered;
                dirty.push(link.rect);
            }
        }
        for r in dirty {
            self.base.mark(r);
        }
        if self.nav.set_hover(x, y) {
            self.base.mark(self.nav.rect);
        }
        self.search.mouse_move(ctx, x, y);
        self.panels[self.section].mouse_move(ctx, x, y);
        self.base.mouse_move(ctx, x, y);
    }

    pub fn mouse_leave(&mut self, ctx: &mut TextCtx) {
        self.mouse_move(ctx, -1.0, -1.0);
    }

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<SettingsEvent> {
        // La barra de título.
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![SettingsEvent::DragWindow],
            _ => return Vec::new(),
        }

        // Una lista desplegable abierta se queda con el clic.
        if self.panels[self.section].has_open_list() {
            let events = self.panels[self.section].mouse_down(ctx, x, y, mods, now_ms);
            return self.convert(events);
        }

        // El buscador.
        if search_box().contains(x, y) {
            self.panels[self.section].blur(window_rect());
            self.search.mouse_down(ctx, x, y, mods, now_ms);
            return Vec::new();
        }
        if self.searching() && results_area().contains(x, y) {
            if let Some(&section) = self.results.row_at(x, y).and_then(|row| self.found.get(row)) {
                self.select_section(section);
                self.base.mark_all(window_rect());
            }
            return Vec::new();
        }
        self.search.blur(window_rect());

        // La barra izquierda.
        if let Some(row) = self.nav.row_at(x, y) {
            if let Some(section) = NAV.get(row).copied().flatten() {
                self.select_section(section);
            }
            return Vec::new();
        }

        // Con resultados a la vista, las opciones de la sección están tapadas.
        if self.searching() && panel_area().contains(x, y) {
            return Vec::new();
        }

        // Los enlaces.
        if let Some(link) = self.links.iter().find(|l| l.section == self.section && l.rect.contains(x, y)) {
            return vec![SettingsEvent::OpenUrl(link.url.clone())];
        }

        if self.section == SECTION_SOUND && volume_bar().inset(-4.0).contains(x, y) {
            self.dragging_volume = true;
            self.drag_volume(x);
            return Vec::new();
        }

        if self.section == SECTION_SOUND {
            if let Some(row) = self.saved.row_at(x, y) {
                let Some(path) = self.saved_paths.get(row).cloned() else { return Vec::new() };
                self.set_sound_path(&path);
                return vec![SettingsEvent::SoundChanged];
            }
        }

        if panel_area().contains(x, y) {
            let events = self.panels[self.section].mouse_down(ctx, x, y, mods, now_ms);
            self.convert(events)
        } else {
            self.panels[self.section].blur(window_rect());
            let events = self.base.mouse_down(ctx, x, y, mods, now_ms);
            self.convert(events)
        }
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<SettingsEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Minimize) => return vec![SettingsEvent::Minimize],
            // La "x" de la barra cierra Ajustes (sin guardar), como el botón Cerrar.
            Some(TitleHit::Close) => return vec![SettingsEvent::Close],
            _ => {}
        }
        // El volumen se aplica al soltar el deslizador.
        if self.dragging_volume {
            self.dragging_volume = false;
            return vec![SettingsEvent::SoundChanged];
        }
        let mut events = self.panels[self.section].mouse_up(x, y);
        events.extend(self.base.mouse_up(x, y));
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        if self.searching() {
            let moved = self.results.wheel(lines);
            if moved {
                self.base.mark(results_area());
            }
            return moved;
        }
        if self.panels[self.section].has_open_list() {
            self.panels[self.section].wheel(x, y, lines);
            return self.panels[self.section].has_damage();
        }
        if self.section == SECTION_SOUND && self.saved.rect.contains(x, y) && self.saved.wheel(lines) {
            self.base.mark(saved_area().inset(-2.0));
            return true;
        }
        false
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<SettingsEvent> {
        if self.search.focus_id().is_some() {
            match key {
                Key::Escape => self.clear_search(),
                Key::Enter => {
                    if let Some(&section) = self.found.first() {
                        self.select_section(section);
                    }
                }
                _ => {
                    let before = self.query();
                    self.search.key(ctx, key, mods);
                    if before != self.query() {
                        self.update_results();
                    }
                }
            }
            return Vec::new();
        }
        let panel_busy = self.panels[self.section].has_open_list() || self.panels[self.section].focus_id().is_some();
        if panel_busy {
            let events = self.panels[self.section].key(ctx, key, mods);
            return self.convert(events);
        }
        match key {
            // Con nada elegido, las flechas recorren las secciones (como la lista del C#).
            Key::Up => {
                self.step_section(false);
                Vec::new()
            }
            Key::Down => {
                self.step_section(true);
                Vec::new()
            }
            Key::Escape => vec![SettingsEvent::Close],
            _ => {
                let events = self.panels[self.section].key(ctx, key, mods);
                self.convert(events)
            }
        }
    }

    // ───────── Dibujo ─────────

    /// Dibuja la pantalla: fondo, lista de secciones, barra de título y la sección elegida. `region` = solo esa zona.
    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.base.theme.clone();
        self.base.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.draw_nav(canvas, text, fonts, &theme);
            self.title.draw(canvas, text, fonts, &theme);
            let scale = canvas.scale();
            let (line, color) = if !self.message.is_empty() {
                (self.message.as_str(), theme.accent)
            } else {
                (self.help.map_or("", |i| self.help_texts[i].as_str()), theme.text.mix(theme.bg, 0.3))
            };
            if !line.is_empty() {
                let shown = text.ellipsize(fonts.plain, line, 12.0, scale, message_area().w);
                text.draw(canvas, fonts.plain, &shown, 12.0, 498.0 + TOP, 12.0, color);
            }
        });
        self.search.draw_with(canvas, text, fonts, region, |_, _| {});
        if self.query().is_empty() && self.search.focus_id().is_none() {
            let at = search_box();
            // Recortado a la zona a redibujar: si no, el texto se pinta encima de sí mismo y queda más oscuro.
            if let Some(r) = region {
                canvas.push_clip(r);
            }
            text.draw(canvas, fonts.plain, &self.search_hint, at.x + 8.0, at.y + 5.0, 12.0, theme.input_text.mix(theme.input_bg, 0.45));
            if region.is_some() {
                canvas.pop_clip();
            }
        }
        if self.searching() {
            if let Some(r) = region {
                canvas.push_clip(r);
            }
            if self.found.is_empty() {
                let at = results_area();
                text.draw(canvas, fonts.plain, &self.no_results, at.x, at.y + 6.0, 13.0, theme.text);
            } else {
                self.results.draw(canvas, text, fonts, &theme);
            }
            if region.is_some() {
                canvas.pop_clip();
            }
            return;
        }
        // Las opciones de la sección, por encima de todo lo anterior (así sus listas desplegables tapan a Guardar y Cerrar).
        self.panels[self.section].draw_with(canvas, text, fonts, region, |canvas, text| {
            let scale = canvas.scale();
            for link in self.links.iter().filter(|l| l.section == self.section) {
                let shown = text.ellipsize(fonts.plain, &link.text, 12.0, scale, link.rect.w);
                text.draw(canvas, fonts.plain, &shown, link.rect.x, link.rect.y, 12.0, theme.accent);
                if link.hovered {
                    let width = text.measure(fonts.plain, &shown, 12.0, scale);
                    let y = link.rect.y + text.line_height(fonts.plain, 12.0, scale) + 1.0;
                    canvas.stroke_line(link.rect.x, y, link.rect.x + width, y, 1.0, theme.accent);
                }
            }
            if self.section == SECTION_SOUND {
                let scale = canvas.scale();
                let name = if self.sound_path.is_empty() {
                    self.sound_names[0].clone()
                } else if self.sound_path == THIRD_CLICK {
                    self.sound_names[2].clone()
                } else if self.sound_path == SECOND_CLICK {
                    self.sound_names[1].clone()
                } else {
                    std::path::Path::new(&self.sound_path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                };
                let shown = text.ellipsize(fonts.plain, &format!("♪ {name}"), 13.0, scale, 456.0);
                let top = px(0.0, 32.0, 456.0, 20.0);
                text.draw(canvas, fonts.plain, &shown, top.x, top.y, 13.0, theme.text);
                let label = self.volume_template.replace("{0}", &self.volume.to_string());
                let at = px(0.0, 144.0, 260.0, 20.0);
                text.draw(canvas, fonts.plain, &label, at.x, at.y, 13.0, theme.text);
                let bar = volume_bar();
                let track = Rect::new(bar.x, bar.y + 5.0, bar.w, 6.0);
                canvas.fill_rounded_rect(track, 3.0, theme.input_bg);
                let filled = bar.w * self.volume as f32 / 100.0;
                canvas.fill_rounded_rect(Rect::new(track.x, track.y, filled, track.h), 3.0, theme.accent);
                canvas.fill_circle(bar.x + filled, bar.y + 8.0, 7.0, theme.accent);
                if !self.saved_paths.is_empty() {
                    let title = px(0.0, 200.0, 456.0, 20.0);
                    text.draw(canvas, fonts.plain, &self.saved_label, title.x, title.y, 13.0, theme.text);
                    self.saved.draw(canvas, text, fonts, &theme);
                }
            }
            if self.section == SECTION_NETWORK {
                text.draw(canvas, fonts.plain, &self.cache_text, PANEL_X, 12.0 + TOP + 118.0, 13.0, theme.text);
            }
        });
        // Al cambiar de sección, las opciones aparecen de a poco.
        if self.reveal < 1.0 {
            let hidden = (1.0 - self.reveal) * (1.0 - self.reveal);
            if let Some(r) = region {
                canvas.push_clip(r);
            }
            canvas.veil_window_gradient(panel_area(), theme.bg, theme.bg_light, (hidden * 255.0) as u8);
            if region.is_some() {
                canvas.pop_clip();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velin_core::services::themes;
    use velin_ui::MemoryClipboard;

    fn assets() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets")
    }

    struct Fixture {
        paths: Paths,
        loc: Localization,
        languages: Vec<LanguageInfo>,
        themes: Vec<ThemeDefinition>,
        text: TextEngine,
        fonts: UiFonts,
        clip: MemoryClipboard,
    }

    fn fixture() -> Fixture {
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
        let mut text = TextEngine::new();
        let id = text.add_font(std::fs::read(assets().join("MedievalSharp.ttf")).unwrap()).unwrap();
        Fixture { paths, loc, languages, themes: theme_list, text, fonts: UiFonts { ui: id, plain: id }, clip: MemoryClipboard::default() }
    }

    impl Fixture {
        fn screen(&self, settings: &AppSettings) -> SettingsScreen {
            SettingsScreen::new(settings, &self.loc, self.languages.clone(), &self.themes, UiTheme::default(), &self.paths)
        }

        fn ctx(&mut self) -> TextCtx<'_> {
            TextCtx { text: &mut self.text, fonts: self.fonts, scale: 1.0, clipboard: &mut self.clip }
        }

        fn click(&mut self, s: &mut SettingsScreen, x: f32, y: f32) -> Vec<SettingsEvent> {
            let mut events = s.mouse_down(&mut self.ctx(), x, y, Modifiers::NONE, 1000);
            events.extend(s.mouse_up(x, y));
            events
        }
    }

    /// Un `settings.json` con TODO distinto de los valores por defecto.
    fn custom() -> AppSettings {
        let mut s = AppSettings::default();
        s.language = "en".into();
        s.default_username = "Steve".into();
        s.default_ram_mb = 6144;
        s.theme_name = "Velin (medieval)".into();
        s.ui_style = "legacy".into();
        s.use_windows_file_manager = true;
        s.proxy_host = "proxy.local".into();
        s.proxy_port = 8080;
        s.click_sound_enabled = false;
        s.backup_worlds_enabled = true;
        s.show_splash = false;
        s.curse_forge_api_key = "clave".into();
        s.keep_launcher_open = true;
        s.use_optimized_flags = false;
        s.global_jvm_args = "-Dfoo=bar".into();
        s.default_content_source = "curseforge".into();
        s.check_updates_on_start = false;
        s.confirm_delete = false;
        s.graal_vm_enabled = true; // lo que esta pantalla todavía no cambia se conserva
        s.instance_sort = "playTime".into();
        s.group_filter = "Survival".into();
        s
    }

    #[test]
    fn sin_tocar_nada_se_guarda_exactamente_lo_mismo() {
        let fx = fixture();
        let base = custom();
        let mut s = fx.screen(&base);
        let saved = s.collect(&base).unwrap();
        assert_eq!(saved, base);
        // Con los valores por defecto también (el idioma y el tema existen en los archivos del repo).
        let defaults = AppSettings::default();
        let mut s = fx.screen(&defaults);
        assert_eq!(s.collect(&defaults).unwrap(), defaults);
    }

    #[test]
    fn la_ventana_de_ajustes_es_mas_alta_que_la_principal() {
        assert_eq!(SETTINGS_HEIGHT, 574.0);
    }

    #[test]
    fn las_secciones_se_eligen_con_la_lista_y_cada_una_tiene_sus_controles() {
        let mut fx = fixture();
        let mut s = fx.screen(&custom());
        assert_eq!(s.section(), 0);
        // Segunda fila de la lista (cada fila mide 30).
        fx.click(&mut s, 80.0, 46.0 + TOP + 30.0 + 10.0);
        assert_eq!(s.section(), 1);
        // En "Juego" el idioma (que es de General) ya no se puede tocar: ahí hay otro texto.
        let events = fx.click(&mut s, PANEL_X + 100.0, 12.0 + TOP + 34.0);
        assert!(events.is_empty());
        assert!(!s.has_open_list());
        // Las flechas recorren las secciones cuando nada tiene el foco.
        s.select_section(0);
        assert!(s.key(&mut fx.ctx(), &Key::Down, Modifiers::NONE).is_empty());
        assert_eq!(s.section(), 1);
        s.key(&mut fx.ctx(), &Key::Up, Modifiers::NONE);
        s.key(&mut fx.ctx(), &Key::Up, Modifiers::NONE);
        assert_eq!(s.section(), 0);
        s.select_section(99);
        assert_eq!(s.section(), 6, "no se pasa de la última");
    }

    #[test]
    fn guardar_cerrar_y_escape() {
        let mut fx = fixture();
        let mut s = fx.screen(&custom());
        assert_eq!(fx.click(&mut s, 600.0, 492.0 + TOP + 16.0), vec![SettingsEvent::Close]);
        assert_eq!(s.key(&mut fx.ctx(), &Key::Escape, Modifiers::NONE), vec![SettingsEvent::Close]);
        // La "x" de la barra de título también cierra Ajustes, y minimizar avisa.
        assert_eq!(fx.click(&mut s, 640.0, 10.0), vec![SettingsEvent::Close]);
        assert_eq!(fx.click(&mut s, 600.0, 10.0), vec![SettingsEvent::Minimize]);
        assert_eq!(s.mouse_down(&mut fx.ctx(), 200.0, 10.0, Modifiers::NONE, 0), vec![SettingsEvent::DragWindow]);
    }

    #[test]
    fn elegir_tema_o_idioma_avisa_en_el_acto() {
        let mut fx = fixture();
        let mut s = fx.screen(&AppSettings::default());
        assert!(fx.themes.len() > 1 && fx.languages.len() > 1);
        // Se abre el desplegable del tema (x = 176.., y = 12 + 80) y se elige la segunda opción.
        let drop = px(0.0, 80.0, 220.0, 24.0);
        let mut events = fx.click(&mut s, drop.x + 20.0, drop.y + 12.0);
        assert!(s.has_open_list());
        let popup = s.panels[0].dropdown_mut(ID_THEME).unwrap().popup_rect();
        events.extend(fx.click(&mut s, popup.x + 20.0, popup.y + 28.0 * 1.5));
        assert!(events.contains(&SettingsEvent::ThemeChanged), "{events:?}");
        assert_eq!(s.selected_theme_name().as_deref(), Some(fx.themes[1].name.as_str()));

        let drop = px(0.0, 22.0, 260.0, 24.0);
        let mut events = fx.click(&mut s, drop.x + 20.0, drop.y + 12.0);
        let popup = s.panels[0].dropdown_mut(ID_LANGUAGE).unwrap().popup_rect();
        events.extend(fx.click(&mut s, popup.x + 20.0, popup.y + 28.0 * 1.5));
        assert!(events.contains(&SettingsEvent::LanguageChanged), "{events:?}");
        assert_eq!(s.selected_language().as_deref(), Some(fx.languages[1].code.as_str()));
    }

    #[test]
    fn la_vista_previa_del_tema_cambia_los_colores_de_todas_las_secciones() {
        let mut fx = fixture();
        let mut s = fx.screen(&AppSettings::default());
        let mut other = UiTheme::default();
        other.bg = velin_ui::Color::rgb(1, 2, 3);
        other.title_bar_bg = velin_ui::Color::rgb(9, 8, 7);
        s.set_theme(other.clone());
        assert_eq!(s.base.theme.bg, other.bg);
        assert!(s.panels.iter().all(|p| p.theme.bg == other.bg));
        let mut buffer = vec![0u32; 660 * 574];
        {
            let mut canvas = Canvas::new(&mut buffer, 660, 574, 1.0);
            s.draw(&mut canvas, &mut fx.text, fx.fonts, None);
        }
        assert_eq!(buffer[2 * 660 + 300], other.title_bar_bg.to_u32());
    }

    #[test]
    fn escribir_en_las_cajas_de_texto_y_guardar() {
        let mut fx = fixture();
        let base = AppSettings::default();
        let mut s = fx.screen(&base);
        // Usuario: sección Juego, caja en (0, 84).
        s.select_section(1);
        let user = px(0.0, 84.0, 200.0, 24.0);
        fx.click(&mut s, user.x + 10.0, user.y + 12.0);
        assert_eq!(s.panels[1].focus_id(), Some(ID_USERNAME));
        s.panels[1].set_text(ID_USERNAME, "");
        s.key(&mut fx.ctx(), &Key::Char("Alex".to_string()), Modifiers::NONE);
        // RAM: sección Juego, solo dígitos.
        s.select_section(1);
        let ram = px(0.0, 22.0, 150.0, 24.0);
        fx.click(&mut s, ram.x + 10.0, ram.y + 12.0);
        s.panels[1].set_text(ID_RAM, "");
        s.key(&mut fx.ctx(), &Key::Char("12abc34".to_string()), Modifiers::NONE);
        let saved = s.collect(&base).unwrap();
        assert_eq!(saved.default_username, "Alex");
        assert_eq!(saved.default_ram_mb, 1234);
        // Un valor fuera de rango se limita.
        s.panels[1].set_text(ID_RAM, "99999");
        assert_eq!(s.collect(&base).unwrap().default_ram_mb, MAX_RAM_MB);
        s.panels[1].set_text(ID_RAM, "10");
        assert_eq!(s.collect(&base).unwrap().default_ram_mb, MIN_RAM_MB);
        // Un usuario vacío vuelve a "Player"; una RAM vacía conserva la de antes.
        s.panels[1].set_text(ID_USERNAME, "  ");
        s.panels[1].set_text(ID_RAM, "");
        let saved = s.collect(&base).unwrap();
        assert_eq!((saved.default_username.as_str(), saved.default_ram_mb), ("Player", base.default_ram_mb));
    }

    #[test]
    fn el_proxy_se_valida_y_lleva_a_su_seccion() {
        let fx = fixture();
        let base = AppSettings::default();
        let mut s = fx.screen(&base);
        s.panels[SECTION_NETWORK].set_text(ID_PROXY, "proxy.local:8080");
        let ok = s.collect(&base).unwrap();
        assert_eq!((ok.proxy_host.as_str(), ok.proxy_port), ("proxy.local", 8080));
        assert_eq!(s.section(), 0, "si está bien no se mueve de sección");
        for malo in ["sin-puerto", ":8080", "host:abc", "host:0", "host:70000"] {
            s.select_section(0);
            s.panels[SECTION_NETWORK].set_text(ID_PROXY, malo);
            let error = s.collect(&base).unwrap_err();
            assert!(error.contains("proxy") || error.contains("Proxy"), "{malo}: {error}");
            assert_eq!(s.section(), SECTION_NETWORK, "{malo}");
            // `snapshot` no valida: deja el proxy como estaba.
            assert_eq!(s.snapshot(&base).proxy_host, "");
        }
        s.panels[SECTION_NETWORK].set_text(ID_PROXY, "");
        let sin = s.collect(&custom()).unwrap();
        assert_eq!((sin.proxy_host.as_str(), sin.proxy_port), ("", 0));
    }

    #[test]
    fn los_botones_de_red_abren_la_carpeta_y_vacian_la_cache() {
        let mut fx = fixture();
        let mut s = fx.screen(&AppSettings::default());
        s.select_section(SECTION_NETWORK);
        std::fs::create_dir_all(fx.paths.cache_dir()).unwrap();
        std::fs::write(fx.paths.cache_dir().join("a.png"), vec![0u8; 2_000_000]).unwrap();
        s.refresh_cache_text();
        assert!(s.cache_text.contains("1.9"), "{}", s.cache_text);

        let open = px(0.0, 70.0, 220.0, 30.0);
        assert_eq!(fx.click(&mut s, open.x + 10.0, open.y + 15.0), vec![SettingsEvent::OpenDataFolder]);
        let clear = px(0.0, 144.0, 220.0, 30.0);
        assert!(fx.click(&mut s, clear.x + 10.0, clear.y + 15.0).is_empty());
        assert!(!fx.paths.cache_dir().join("a.png").exists());
        assert!(s.cache_text.contains("0.0"), "{}", s.cache_text);
    }

    #[test]
    fn los_enlaces_se_abren_y_el_java_opcional_esta_apagado() {
        let mut fx = fixture();
        let mut s = fx.screen(&AppSettings::default());
        s.select_section(SECTION_ABOUT);
        let link = px(0.0, 62.0, 456.0, 20.0);
        assert_eq!(fx.click(&mut s, link.x + 20.0, link.y + 8.0), vec![SettingsEvent::OpenUrl(app_info::REPO_URL.to_string())]);
        // El botón de buscar actualizaciones pide la búsqueda.
        let update = px(0.0, 96.0, 220.0, 30.0);
        assert_eq!(fx.click(&mut s, update.x + 10.0, update.y + 15.0), vec![SettingsEvent::CheckUpdates]);
        // Contenido: el enlace de CurseForge.
        s.select_section(3);
        let cf = px(0.0, 112.0, 456.0, 18.0);
        assert_eq!(fx.click(&mut s, cf.x + 10.0, cf.y + 8.0), vec![SettingsEvent::OpenUrl("https://console.curseforge.com/".to_string())]);
        // Java: los botones de descargar están apagados.
        s.select_section(2);
        let graal = px(230.0, 90.0, 110.0, 28.0);
        assert!(fx.click(&mut s, graal.x + 10.0, graal.y + 10.0).is_empty());
    }

    #[test]
    fn se_dibujan_todas_las_secciones_y_el_parcial_es_igual_al_completo() {
        let mut fx = fixture();
        let mut s = fx.screen(&custom());
        s.select_section(SECTION_NETWORK);
        for section in 0..SECTION_KEYS.len() {
            s.select_section(section);
            for scale in [1.0f32, 1.5] {
                let (w, h) = ((WINDOW_WIDTH * scale) as usize, (SETTINGS_HEIGHT * scale) as usize);
                let mut full = vec![0u32; w * h];
                {
                    let mut c = Canvas::new(&mut full, w, h, scale);
                    s.draw(&mut c, &mut fx.text, fx.fonts, None);
                }
                // Se parte del dibujo completo y se redibuja una zona: tiene que dar lo mismo.
                let mut again = full.clone();
                {
                    let mut c = Canvas::new(&mut again, w, h, scale);
                    s.draw(&mut c, &mut fx.text, fx.fonts, Some(Rect::new(170.0, 40.0, 480.0, 200.0)));
                }
                assert!(again == full, "sección {section}, escala {scale}");
            }
        }
    }

    #[test]
    fn la_fuente_guardada_por_el_c_sharp_se_conserva() {
        let fx = fixture();
        let mut base = AppSettings::default();
        base.ui_font = "Segoe UI".into();
        let mut s = fx.screen(&base);
        assert_eq!(s.collect(&base).unwrap().ui_font, "Segoe UI");
        base.ui_font = font_choices::MEDIEVAL.into();
        let mut s = fx.screen(&base);
        assert_eq!(s.collect(&base).unwrap().ui_font, font_choices::MEDIEVAL);
        // Sin fuente elegida, queda vacío.
        base.ui_font = String::new();
        let mut s = fx.screen(&base);
        assert_eq!(s.collect(&base).unwrap().ui_font, "");
    }

    #[test]
    fn el_buscador_encuentra_sin_acentos_y_lleva_a_la_seccion() {
        let mut fx = fixture();
        let mut s = fx.screen(&custom());
        let at = search_box();
        fx.click(&mut s, at.x + 10.0, at.y + 10.0);
        for letter in ["p", "r", "o", "x"] {
            s.key(&mut fx.ctx(), &Key::Char(letter.to_string()), Modifiers::NONE);
        }
        assert_eq!(s.found, vec![SECTION_NETWORK]);
        s.key(&mut fx.ctx(), &Key::Enter, Modifiers::NONE);
        assert_eq!((s.section(), s.searching()), (SECTION_NETWORK, false));
        assert_eq!(fold("Música"), "musica");
    }
}
