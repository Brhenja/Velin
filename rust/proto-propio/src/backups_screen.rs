//! "Copias de seguridad" de los mundos de una instancia: crear una ahora, restaurar, eliminar y abrir la carpeta. No toca el disco:
//! avisa con `BackupsEvent`s y quien la maneja le devuelve la lista con `set_backups`.

use std::path::PathBuf;

use crate::screen::TOP;
use velin_core::services::backups::{BackupInfo, KEEP_PER_INSTANCE};
use velin_core::services::language::Localization;
use velin_core::services::time_util::civil_from_days;
use velin_ui::{Button, ButtonStyle, Canvas, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme};

pub const BACKUPS_SIZE: (f32, f32) = (480.0, 388.0 + TOP);

const ID_CREATE: &str = "create";
const ID_RESTORE: &str = "restore";
const ID_DELETE: &str = "delete";
const ID_FOLDER: &str = "folder";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupsEvent {
    DragWindow,
    Minimize,
    Close,
    Create,
    /// Restaurar esa copia (se pide confirmación antes).
    Restore(PathBuf),
    /// Eliminar esa copia (se pide confirmación antes).
    Delete(PathBuf),
    OpenFolder,
}

pub struct BackupsScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
    backups: Vec<BackupInfo>,
    /// El nombre de la instancia.
    pub instance: String,
    empty_text: String,
    hint_text: String,
    loc: Localization,
    busy: bool,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, BACKUPS_SIZE.0, BACKUPS_SIZE.1)
}

/// "2025-12-21 10:15 UTC".
pub fn format_when(unix_seconds: i64) -> String {
    let (days, rest) = (unix_seconds.div_euclid(86_400), unix_seconds.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rest / 3600, rest % 3600 / 60)
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1 << 20 { format!("{:.1} MB", bytes as f64 / f64::from(1 << 20)) } else { format!("{} KB", bytes.div_ceil(1024)) }
}

impl BackupsScreen {
    pub fn new(theme: UiTheme, loc: &Localization, instance: &str, backups: Vec<BackupInfo>) -> BackupsScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        form.add(ID_CREATE, button(r(12.0, 292.0, 110.0, 32.0), &loc.t("bk_create")));
        form.add(ID_RESTORE, button(r(128.0, 292.0, 110.0, 32.0), &loc.t("bk_restore")));
        form.add(ID_DELETE, button(r(244.0, 292.0, 100.0, 32.0), &loc.t("bk_delete")));
        form.add(ID_FOLDER, button(r(350.0, 292.0, 118.0, 32.0), &loc.t("bk_open_folder")));
        let keep = KEEP_PER_INSTANCE.to_string();
        let title = loc.t("bk_title").replace("{0}", instance);
        let mut screen = BackupsScreen {
            form,
            list: ListView::new(r(12.0, 12.0, 456.0, 272.0), Vec::new()),
            title: TitleBar::new(&title, BACKUPS_SIZE.0, Some(RgbaImage::velin_icon())),
            backups: Vec::new(),
            instance: instance.to_string(),
            empty_text: loc.t("bk_empty").replace("{0}", &keep),
            hint_text: loc.t("bk_hint").replace("{0}", &keep),
            loc: loc.clone(),
            busy: false,
        };
        screen.set_backups(backups);
        screen
    }

    fn reason_text(&self, reason: &str) -> String {
        let key = format!("bk_reason_{reason}");
        let text = self.loc.t(&key);
        if text == key { reason.to_string() } else { text }
    }

    pub fn set_backups(&mut self, backups: Vec<BackupInfo>) {
        let items = backups.iter().map(|b| format!("{}\n{} · {}", format_when(b.created), format_size(b.size_bytes), self.reason_text(&b.reason))).collect();
        let mut list = ListView::new(self.list.rect, items);
        list.row_height = 40.0;
        list.panel_style = true;
        self.list = list;
        self.backups = backups;
        self.apply_enabled();
        self.set_message("");
    }

    fn selected(&self) -> Option<&BackupInfo> {
        self.list.selected.and_then(|i| self.backups.get(i))
    }

    fn apply_enabled(&mut self) {
        let (busy, has) = (self.busy, self.list.selected.is_some());
        for (id, on) in [(ID_CREATE, !busy), (ID_RESTORE, !busy && has), (ID_DELETE, !busy && has)] {
            if let Some(b) = self.form.button_mut(id) {
                b.enabled = on;
            }
        }
        self.form.mark(window_rect());
    }

    pub fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
        self.apply_enabled();
    }

    /// Un aviso abajo; sin texto, la ayuda de siempre (o el aviso de que todavía no hay copias).
    pub fn set_message(&mut self, text: &str) {
        let shown = if !text.is_empty() {
            text.to_string()
        } else if self.backups.is_empty() {
            self.empty_text.clone()
        } else {
            self.hint_text.clone()
        };
        self.form.set_note(r(12.0, 332.0, 456.0, 44.0), &shown, 11.0);
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<BackupsEvent> {
        let mut out = Vec::new();
        for event in events {
            let FormEvent::Activated(id) = event else { continue };
            let path = self.selected().map(|b| b.path.clone());
            match (id.as_str(), path) {
                (ID_CREATE, _) => out.push(BackupsEvent::Create),
                (ID_RESTORE, Some(path)) => out.push(BackupsEvent::Restore(path)),
                (ID_DELETE, Some(path)) => out.push(BackupsEvent::Delete(path)),
                (ID_FOLDER, _) => out.push(BackupsEvent::OpenFolder),
                _ => {}
            }
        }
        out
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<BackupsEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![BackupsEvent::DragWindow],
            _ => return Vec::new(),
        }
        if let Some(row) = self.list.row_at(x, y) {
            self.list.selected = Some(row);
            self.apply_enabled();
            return Vec::new();
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<BackupsEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![BackupsEvent::Close],
            Some(TitleHit::Minimize) => return vec![BackupsEvent::Minimize],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        let moved = self.list.rect.contains(x, y) && self.list.wheel(lines);
        if moved {
            self.form.mark(self.list.rect.inset(-2.0));
        }
        moved
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<BackupsEvent> {
        if *key == Key::Escape {
            return vec![BackupsEvent::Close];
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.list.draw(canvas, text, fonts, &theme);
            self.title.draw(canvas, text, fonts, &theme);
        });
    }
}

crate::form_screen_basics!(BackupsScreen);

#[cfg(test)]
mod tests {
    use super::*;
    use velin_ui::MemoryClipboard;

    #[test]
    fn elegir_una_copia_y_pedir_restaurarla_o_eliminarla() {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets");
        let loc = Localization::load(Some("es"), &assets.join("Lang"), &assets.join("Lang"));
        let mut text = TextEngine::new();
        let id = text.add_font(std::fs::read(assets.join("MedievalSharp.ttf")).unwrap()).unwrap();
        let mut clip = MemoryClipboard::default();
        let backups = vec![
            BackupInfo { path: PathBuf::from("a.zip"), created: 1_766_312_130, size_bytes: 2048, reason: "manual".into() },
            BackupInfo { path: PathBuf::from("b.zip"), created: 1_766_000_000, size_bytes: 1 << 21, reason: "mods".into() },
        ];
        let mut s = BackupsScreen::new(UiTheme::default(), &loc, "i", backups);
        let mut ctx = TextCtx { text: &mut text, fonts: UiFonts { ui: id, plain: id }, scale: 1.0, clipboard: &mut clip };
        let click = |s: &mut BackupsScreen, ctx: &mut TextCtx, x: f32, y: f32| {
            let mut events = s.mouse_down(ctx, x, y, Modifiers::NONE, 1000);
            events.extend(s.mouse_up(x, y));
            events
        };
        // La primera queda elegida; crear no depende de la elección.
        assert_eq!(click(&mut s, &mut ctx, 60.0, 292.0 + TOP + 16.0), vec![BackupsEvent::Create]);
        assert_eq!(click(&mut s, &mut ctx, 170.0, 292.0 + TOP + 16.0), vec![BackupsEvent::Restore(PathBuf::from("a.zip"))]);
        // Se elige la segunda y se pide restaurarla o eliminarla.
        click(&mut s, &mut ctx, 100.0, 12.0 + TOP + 40.0 + 20.0);
        assert_eq!(click(&mut s, &mut ctx, 170.0, 292.0 + TOP + 16.0), vec![BackupsEvent::Restore(PathBuf::from("b.zip"))]);
        assert_eq!(click(&mut s, &mut ctx, 290.0, 292.0 + TOP + 16.0), vec![BackupsEvent::Delete(PathBuf::from("b.zip"))]);
    }

    #[test]
    fn fecha_y_tamano_legibles() {
        assert_eq!(format_when(1_766_312_130), "2025-12-21 10:15 UTC");
        assert_eq!((format_size(500).as_str(), format_size(3 << 20).as_str()), ("1 KB", "3.0 MB"));
    }
}
