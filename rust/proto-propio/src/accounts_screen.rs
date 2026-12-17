//! La ventana de Cuentas, con la misma forma que la del C#: la lista de cuentas (la predeterminada con una marca), el botón de Microsoft,
//! agregar una cuenta offline, quitar y elegir la predeterminada. No toca el disco ni la red: avisa con `AccountsEvent`s y quien la
//! maneja le devuelve la lista actualizada con `set_accounts`.

use crate::screen::TOP;
use velin_core::models::Account;
use velin_core::services::language::Localization;
use velin_ui::{
    Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const ACCOUNTS_SIZE: (f32, f32) = (460.0, 362.0 + TOP);

const ID_MICROSOFT: &str = "microsoft";
const ID_OFFLINE: &str = "offline";
const ID_REMOVE: &str = "remove";
const ID_DEFAULT: &str = "default";
const ID_SKINS: &str = "skins";
const ID_CLOSE: &str = "close";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountsEvent {
    DragWindow,
    Minimize,
    Close,
    AddOffline,
    AddMicrosoft,
    Remove(String),
    MakeDefault(String),
}

pub struct AccountsScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
    accounts: Vec<Account>,
    default_id: String,
    /// El texto de ayuda de abajo (o el último aviso, si hay uno).
    info: String,
    message: String,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, ACCOUNTS_SIZE.0, ACCOUNTS_SIZE.1)
}

/// El texto de la lista: la cuenta predeterminada lleva una marca adelante.
fn row_text(account: &Account, default_id: &str) -> String {
    format!("{}{}", if !default_id.is_empty() && account.id == default_id { "* " } else { "" }, account.display())
}

impl AccountsScreen {
    pub fn new(theme: UiTheme, loc: &Localization, accounts: Vec<Account>, default_id: &str) -> AccountsScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        form.add(ID_MICROSOFT, button(r(12.0, 172.0, 430.0, 34.0), &loc.t("acc_add_microsoft")));
        form.add(ID_OFFLINE, button(r(12.0, 214.0, 140.0, 32.0), &loc.t("acc_add_offline")));
        form.add(ID_REMOVE, button(r(158.0, 214.0, 122.0, 32.0), &loc.t("acc_remove")));
        form.add(ID_DEFAULT, button(r(286.0, 214.0, 156.0, 32.0), &loc.t("acc_make_default")));
        // Las skins todavía no están en la 2.0.
        let mut skins = Button::new(r(12.0, 318.0, 150.0, 32.0), &loc.t("acc_skins"), ButtonStyle::Normal).with_font_size(13.0);
        skins.enabled = false;
        form.add(ID_SKINS, Control::Button(skins));
        form.add(ID_CLOSE, button(r(332.0, 318.0, 110.0, 32.0), &loc.t("btn_close")));
        // La marca de la lista de la versión en C# es una estrella que la fuente de la interfaz no tiene.
        form.add_text(r(12.0, 254.0, 430.0, 18.0), &loc.t("acc_default_hint").replace('\u{2605}', "*"), 11.0, true, false, true);

        let mut list = ListView::new(r(12.0, 12.0, 430.0, 150.0), Vec::new());
        list.row_height = 30.0;
        list.panel_style = true;

        let mut screen = AccountsScreen {
            form,
            list,
            title: TitleBar::new(&loc.t("acc_title"), ACCOUNTS_SIZE.0, Some(RgbaImage::velin_icon())),
            accounts: Vec::new(),
            default_id: String::new(),
            info: loc.t("acc_ms_hint"),
            message: String::new(),
        };
        screen.set_accounts(accounts, default_id);
        screen
    }

    pub fn size(&self) -> (f32, f32) {
        ACCOUNTS_SIZE
    }

    fn selected_account(&self) -> Option<&Account> {
        self.list.selected.and_then(|i| self.accounts.get(i))
    }

    /// Cambia la lista de cuentas (y cuál es la predeterminada), tratando de dejar elegida la misma cuenta.
    pub fn set_accounts(&mut self, accounts: Vec<Account>, default_id: &str) {
        let keep = self.selected_account().map(|a| a.id.clone());
        self.accounts = accounts;
        self.default_id = default_id.to_string();
        let rect = self.list.rect;
        let items: Vec<String> = self.accounts.iter().map(|a| row_text(a, default_id)).collect();
        let mut list = ListView::new(rect, items);
        list.row_height = 30.0;
        list.panel_style = true;
        list.selected = keep.and_then(|id| self.accounts.iter().position(|a| a.id == id));
        self.list = list;
        self.apply_enabled();
        self.form.mark(rect.inset(-2.0));
    }

    /// Un aviso (por ejemplo "nombre no válido") en lugar del texto de ayuda; "" lo borra.
    pub fn set_message(&mut self, text: &str) {
        self.message = text.to_string();
        self.form.mark(r(0.0, 270.0, ACCOUNTS_SIZE.0, 44.0));
    }

    fn apply_enabled(&mut self) {
        let has = self.list.selected.is_some();
        for id in [ID_REMOVE, ID_DEFAULT] {
            if let Some(b) = self.form.button_mut(id) {
                b.enabled = has;
            }
        }
        self.form.mark(window_rect());
    }

    pub fn set_theme(&mut self, theme: UiTheme) {
        self.form.theme = theme;
        self.form.mark_all(window_rect());
    }

    pub fn has_damage(&self) -> bool {
        self.form.has_damage()
    }

    pub fn take_damage(&mut self) -> Option<Rect> {
        self.form.take_damage()
    }

    pub fn mark_all(&mut self) {
        self.form.mark_all(window_rect());
    }

    pub fn wants_blink(&self) -> bool {
        false
    }

    pub fn tick_caret(&mut self) -> bool {
        false
    }

    pub fn wants_text_cursor(&self, _x: f32, _y: f32) -> bool {
        false
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<AccountsEvent> {
        let mut out = Vec::new();
        for event in events {
            if let FormEvent::Activated(id) = event {
                let selected = self.selected_account().map(|a| a.id.clone());
                match (id.as_str(), selected) {
                    (ID_MICROSOFT, _) => out.push(AccountsEvent::AddMicrosoft),
                    (ID_OFFLINE, _) => out.push(AccountsEvent::AddOffline),
                    (ID_REMOVE, Some(account)) => out.push(AccountsEvent::Remove(account)),
                    (ID_DEFAULT, Some(account)) => out.push(AccountsEvent::MakeDefault(account)),
                    (ID_CLOSE, _) => out.push(AccountsEvent::Close),
                    _ => {}
                }
            }
        }
        out
    }

    pub fn animating(&self) -> bool {
        self.form.animating()
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        self.form.tick(dt)
    }

    pub fn mouse_move(&mut self, ctx: &mut TextCtx, x: f32, y: f32) {
        if self.title.mouse_move(x, y) {
            let rect = self.title.rect();
            self.form.mark(rect);
        }
        self.form.mouse_move(ctx, x, y);
    }

    pub fn mouse_leave(&mut self, ctx: &mut TextCtx) {
        self.mouse_move(ctx, -1.0, -1.0);
    }

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<AccountsEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![AccountsEvent::DragWindow],
            _ => return Vec::new(),
        }
        if let Some(row) = self.list.row_at(x, y) {
            if self.list.selected != Some(row) {
                self.list.selected = Some(row);
                self.apply_enabled();
            }
            return Vec::new();
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<AccountsEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Minimize) => return vec![AccountsEvent::Minimize],
            Some(TitleHit::Close) => return vec![AccountsEvent::Close],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        if self.list.rect.contains(x, y) && self.list.wheel(lines) {
            let rect = self.list.rect.inset(-2.0);
            self.form.mark(rect);
            return true;
        }
        false
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<AccountsEvent> {
        if self.form.focus_id().is_none() {
            let count = self.accounts.len();
            let current = self.list.selected;
            let target = match key {
                Key::Escape => return vec![AccountsEvent::Close],
                Key::Up if count > 0 => Some(current.map_or(0, |i| i.saturating_sub(1))),
                Key::Down if count > 0 => Some(current.map_or(0, |i| (i + 1).min(count - 1))),
                _ => None,
            };
            if let Some(row) = target {
                self.list.selected = Some(row);
                self.list.ensure_visible(row);
                self.apply_enabled();
                return Vec::new();
            }
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.list.draw(canvas, text, fonts, &theme);
            self.title.draw(canvas, text, fonts, &theme);
            // El aviso (en el color de acento) o, si no hay, la ayuda de Microsoft (en dos renglones como máximo).
            let scale = canvas.scale();
            let (shown, color) = if self.message.is_empty() { (self.info.as_str(), theme.text.mix(theme.bg, 0.45)) } else { (self.message.as_str(), theme.accent) };
            let mut line = String::new();
            let mut y = 276.0 + TOP;
            for word in shown.split_whitespace() {
                let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if !line.is_empty() && text.measure(fonts.plain, &candidate, 11.0, scale) > 430.0 {
                    text.draw(canvas, fonts.plain, &line, 12.0, y, 11.0, color);
                    y += 16.0;
                    line = word.to_string();
                    if y > 300.0 + TOP {
                        break;
                    }
                } else {
                    line = candidate;
                }
            }
            if y <= 300.0 + TOP && !line.is_empty() {
                let last = text.ellipsize(fonts.plain, &line, 11.0, scale, 430.0);
                text.draw(canvas, fonts.plain, &last, 12.0, y, 11.0, color);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velin_core::services::paths::Paths;
    use velin_ui::MemoryClipboard;

    struct Env {
        loc: Localization,
        text: TextEngine,
        fonts: UiFonts,
        clip: MemoryClipboard,
    }

    fn env() -> Env {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets");
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("velin-accounts-screen-{}-{}", std::process::id(), n));
        let lang = base.join("Assets").join("Lang");
        std::fs::create_dir_all(&lang).unwrap();
        for entry in std::fs::read_dir(assets.join("Lang")).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, lang.join(path.file_name().unwrap())).unwrap();
        }
        let paths = Paths::new(base);
        let loc = Localization::load(Some("es"), &paths.built_in_lang_dir(), &paths.user_lang_dir());
        let mut text = TextEngine::new();
        let id = text.add_font(std::fs::read(assets.join("MedievalSharp.ttf")).unwrap()).unwrap();
        Env { loc, text, fonts: UiFonts { ui: id, plain: id }, clip: MemoryClipboard::default() }
    }

    impl Env {
        fn ctx(&mut self) -> TextCtx<'_> {
            TextCtx { text: &mut self.text, fonts: self.fonts, scale: 1.0, clipboard: &mut self.clip }
        }

        fn click(&mut self, s: &mut AccountsScreen, x: f32, y: f32) -> Vec<AccountsEvent> {
            let mut events = s.mouse_down(&mut self.ctx(), x, y, Modifiers::NONE, 1000);
            events.extend(s.mouse_up(x, y));
            events
        }
    }

    fn account(id: &str, name: &str, microsoft: bool) -> Account {
        Account { id: id.to_string(), username: name.to_string(), kind: if microsoft { "microsoft".to_string() } else { "offline".to_string() }, ..Account::default() }
    }

    fn two() -> Vec<Account> {
        vec![account("a1", "Notch", true), account("b2", "Steve", false)]
    }

    #[test]
    fn la_lista_marca_la_predeterminada() {
        let env = env();
        let s = AccountsScreen::new(UiTheme::default(), &env.loc, two(), "b2");
        assert_eq!(s.list.items.len(), 2);
        assert!(!s.list.items[0].starts_with("* "));
        assert!(s.list.items[1].starts_with("* "), "{:?}", s.list.items);
        assert_eq!(s.list.selected, None);
        assert_eq!(s.size(), ACCOUNTS_SIZE);
    }

    #[test]
    fn sin_cuenta_elegida_quitar_y_por_defecto_estan_apagados() {
        let mut env = env();
        let mut s = AccountsScreen::new(UiTheme::default(), &env.loc, two(), "");
        // Quitar está en (158..280, 214) y Por defecto en (286..442, 214).
        assert!(env.click(&mut s, 200.0, 214.0 + TOP + 16.0).is_empty(), "quitar sin elegir");
        assert!(env.click(&mut s, 350.0, 214.0 + TOP + 16.0).is_empty(), "por defecto sin elegir");
    }

    #[test]
    fn elegir_una_cuenta_y_usar_los_botones() {
        let mut env = env();
        let mut s = AccountsScreen::new(UiTheme::default(), &env.loc, two(), "a1");
        // Fila 1 (la segunda): la lista empieza en y = 12 y cada fila mide 30.
        assert!(env.click(&mut s, 100.0, 12.0 + TOP + 30.0 + 10.0).is_empty());
        assert_eq!(s.selected_account().map(|a| a.id.as_str()), Some("b2"));
        assert_eq!(env.click(&mut s, 200.0, 214.0 + TOP + 16.0), vec![AccountsEvent::Remove("b2".to_string())]);
        assert_eq!(env.click(&mut s, 350.0, 214.0 + TOP + 16.0), vec![AccountsEvent::MakeDefault("b2".to_string())]);
        // Los botones que no necesitan una cuenta elegida.
        assert_eq!(env.click(&mut s, 80.0, 214.0 + TOP + 16.0), vec![AccountsEvent::AddOffline]);
        assert_eq!(env.click(&mut s, 200.0, 172.0 + TOP + 17.0), vec![AccountsEvent::AddMicrosoft]);
        assert_eq!(env.click(&mut s, 400.0, 318.0 + TOP + 16.0), vec![AccountsEvent::Close]);
        // Skins todavía no anda.
        assert!(env.click(&mut s, 80.0, 318.0 + TOP + 16.0).is_empty());
    }

    #[test]
    fn al_actualizar_la_lista_se_conserva_la_cuenta_elegida() {
        let mut env = env();
        let mut s = AccountsScreen::new(UiTheme::default(), &env.loc, two(), "");
        env.click(&mut s, 100.0, 12.0 + TOP + 30.0 + 10.0);
        assert_eq!(s.selected_account().map(|a| a.id.as_str()), Some("b2"));
        // Se agrega una cuenta nueva adelante: la elegida sigue siendo Steve.
        let mut more = vec![account("c3", "Alex", false)];
        more.extend(two());
        s.set_accounts(more, "c3");
        assert_eq!(s.selected_account().map(|a| a.id.as_str()), Some("b2"));
        assert!(s.list.items[0].starts_with("* "));
        // Si la elegida desaparece, no queda ninguna y se apagan los botones.
        s.set_accounts(vec![account("c3", "Alex", false)], "c3");
        assert_eq!(s.selected_account(), None);
        assert!(env.click(&mut s, 200.0, 214.0 + TOP + 16.0).is_empty());
    }

    #[test]
    fn la_barra_de_titulo_y_el_teclado() {
        let mut env = env();
        let mut s = AccountsScreen::new(UiTheme::default(), &env.loc, two(), "");
        assert_eq!(s.mouse_down(&mut env.ctx(), 100.0, 10.0, Modifiers::NONE, 0), vec![AccountsEvent::DragWindow]);
        s.mouse_up(100.0, 10.0);
        assert_eq!(env.click(&mut s, 440.0, 10.0), vec![AccountsEvent::Close]);
        assert_eq!(env.click(&mut s, 400.0, 10.0), vec![AccountsEvent::Minimize]);
        assert_eq!(s.key(&mut env.ctx(), &Key::Escape, Modifiers::NONE), vec![AccountsEvent::Close]);
        s.key(&mut env.ctx(), &Key::Down, Modifiers::NONE);
        assert_eq!(s.selected_account().map(|a| a.id.as_str()), Some("a1"));
        s.key(&mut env.ctx(), &Key::Down, Modifiers::NONE);
        assert_eq!(s.selected_account().map(|a| a.id.as_str()), Some("b2"));
    }

    #[test]
    fn se_dibuja_con_aviso_y_el_parcial_es_igual_al_completo() {
        let mut env = env();
        let mut s = AccountsScreen::new(UiTheme::default(), &env.loc, two(), "a1");
        let (w, h) = (ACCOUNTS_SIZE.0 as usize, ACCOUNTS_SIZE.1 as usize);
        for message in ["", "El nombre sólo puede tener letras, números y guion bajo (máximo 16)."] {
            s.set_message(message);
            let mut full = vec![0u32; w * h];
            {
                let mut c = Canvas::new(&mut full, w, h, 1.0);
                s.draw(&mut c, &mut env.text, env.fonts, None);
            }
            assert_eq!(full[2 * w + 100], UiTheme::default().title_bar_bg.to_u32());
            let mut again = full.clone();
            {
                let mut c = Canvas::new(&mut again, w, h, 1.0);
                s.draw(&mut c, &mut env.text, env.fonts, Some(Rect::new(0.0, 250.0, w as f32, 80.0)));
            }
            assert!(again == full);
        }
    }
}
