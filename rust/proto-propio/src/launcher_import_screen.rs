//! "Importar desde otro launcher": las instancias encontradas, qué copiar y "Importar". No toca el disco: avisa con
//! `LauncherImportEvent`s y quien la maneja le entrega lo encontrado con `add_candidates`.

use crate::screen::TOP;
use velin_core::services::language::Localization;
use velin_core::services::launcher_import::{ImportCandidate, ImportOptions};
use velin_ui::{
    Button, ButtonStyle, Canvas, Checkbox, Control, Form, FormEvent, Key, ListView, Modifiers, Rect, RgbaImage, TextCtx, TextEngine, TitleBar, TitleHit, UiFonts, UiTheme,
};

pub const LAUNCHER_IMPORT_SIZE: (f32, f32) = (560.0, 448.0 + TOP);

const ID_WORLDS: &str = "worlds";
const ID_MODS: &str = "mods";
const ID_OTHER: &str = "other";
const ID_BROWSE: &str = "browse";
const ID_IMPORT: &str = "import";
const ID_CANCEL: &str = "cancel";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherImportEvent {
    DragWindow,
    Minimize,
    Close,
    /// Elegir otra carpeta donde buscar.
    Browse,
    Import(Vec<ImportCandidate>, ImportOptions),
}

pub struct LauncherImportScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
    found: Vec<ImportCandidate>,
    checked: Vec<bool>,
    empty_text: String,
    pick_one: String,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn window_rect() -> Rect {
    Rect::new(0.0, 0.0, LAUNCHER_IMPORT_SIZE.0, LAUNCHER_IMPORT_SIZE.1)
}

fn note_area() -> Rect {
    r(12.0, 374.0, 536.0, 28.0)
}

impl LauncherImportScreen {
    pub fn new(theme: UiTheme, loc: &Localization) -> LauncherImportScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        form.add_text(r(12.0, 8.0, 536.0, 50.0), &loc.t("imp_info"), 11.0, true, false, true);
        let check = |x: f32, w: f32, label: &str| Control::Check(Checkbox::new(r(x, 344.0, w, 24.0), label, true));
        form.add(ID_WORLDS, check(12.0, 110.0, &loc.t("imp_worlds")));
        form.add(ID_MODS, check(130.0, 190.0, &loc.t("imp_mods")));
        form.add(ID_OTHER, check(328.0, 220.0, &loc.t("imp_other")));
        let button = |rect: Rect, label: &str| Control::Button(Button::new(rect, label, ButtonStyle::Normal).with_font_size(13.0));
        form.add(ID_BROWSE, button(r(12.0, 406.0, 220.0, 32.0), &loc.t("imp_browse")));
        form.add(ID_IMPORT, button(r(330.0, 406.0, 106.0, 32.0), &loc.t("imp_import")));
        form.add(ID_CANCEL, button(r(442.0, 406.0, 106.0, 32.0), &loc.t("btn_cancel")));
        let mut screen = LauncherImportScreen {
            form,
            list: ListView::new(r(12.0, 62.0, 536.0, 276.0), Vec::new()),
            title: TitleBar::new(&loc.t("imp_title"), LAUNCHER_IMPORT_SIZE.0, Some(RgbaImage::velin_icon())),
            found: Vec::new(),
            checked: Vec::new(),
            empty_text: loc.t("imp_none_auto"),
            pick_one: loc.t("imp_pick_one"),
        };
        screen.form.set_enabled(ID_IMPORT, false);
        screen
    }

    fn item(&self, i: usize) -> String {
        let c = &self.found[i];
        let mark = if self.checked[i] { "[x]" } else { "[  ]" };
        let loader = c.loader_version.as_ref().map_or_else(|| c.loader.name().to_string(), |v| format!("{} {v}", c.loader.name()));
        format!("{mark}  {}\n{} · Minecraft {} · {loader}", c.name, c.launcher.name(), c.mc_version)
    }

    fn rebuild(&mut self) {
        let scroll = self.list.scroll;
        let selected = self.list.selected;
        let mut list = ListView::new(self.list.rect, (0..self.found.len()).map(|i| self.item(i)).collect());
        list.row_height = 40.0;
        list.panel_style = true;
        list.scroll = scroll;
        list.selected = selected.filter(|&i| i < self.found.len());
        self.list = list;
        let any = self.checked.iter().any(|c| *c);
        self.form.set_enabled(ID_IMPORT, any);
        self.form.mark(window_rect());
    }

    /// Suma lo que se encontró (sin repetir lo que ya estaba). Con una sola, queda marcada.
    pub fn add_candidates(&mut self, found: Vec<ImportCandidate>) {
        for c in found {
            if !self.found.contains(&c) {
                self.found.push(c);
                self.checked.push(false);
            }
        }
        if self.found.len() == 1 {
            self.checked[0] = true;
        }
        self.rebuild();
        let empty = self.empty_text.clone();
        self.set_message(if self.found.is_empty() { &empty } else { "" });
    }

    pub fn set_message(&mut self, text: &str) {
        self.form.set_note(note_area(), text, 11.0);
    }

    fn import_events(&mut self) -> Vec<LauncherImportEvent> {
        let chosen: Vec<ImportCandidate> = self.found.iter().zip(&self.checked).filter(|(_, on)| **on).map(|(c, _)| c.clone()).collect();
        if chosen.is_empty() {
            let text = self.pick_one.clone();
            self.set_message(&text);
            return Vec::new();
        }
        let on = |id: &str| self.form.checked(id).unwrap_or(true);
        let options = ImportOptions { worlds: on(ID_WORLDS), mods: on(ID_MODS), other: on(ID_OTHER) };
        vec![LauncherImportEvent::Import(chosen, options)]
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<LauncherImportEvent> {
        let mut out = Vec::new();
        for event in events {
            let FormEvent::Activated(id) = event else { continue };
            match id.as_str() {
                ID_BROWSE => out.push(LauncherImportEvent::Browse),
                ID_IMPORT => out.extend(self.import_events()),
                ID_CANCEL => out.push(LauncherImportEvent::Close),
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<LauncherImportEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![LauncherImportEvent::DragWindow],
            _ => return Vec::new(),
        }
        // Un clic en una fila la marca o la desmarca.
        if let Some(row) = self.list.row_at(x, y) {
            self.checked[row] = !self.checked[row];
            self.list.selected = Some(row);
            self.rebuild();
            return Vec::new();
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<LauncherImportEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Close) => return vec![LauncherImportEvent::Close],
            Some(TitleHit::Minimize) => return vec![LauncherImportEvent::Minimize],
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

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<LauncherImportEvent> {
        if *key == Key::Escape {
            return vec![LauncherImportEvent::Close];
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

crate::form_screen_basics!(LauncherImportScreen);
