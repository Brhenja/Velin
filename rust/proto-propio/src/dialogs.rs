//! Las ventanitas de Velin (hoy: "Nueva instancia" y las confirmaciones). Cada una ocupa toda la ventana con su propia barra de título
//! y tamaño, como si fuera una ventana aparte (igual que en la versión en C#); al cerrarse, la ventana principal vuelve a su tamaño.
//!
//! No tocan la red ni el disco más que para guardar la instancia: cuando necesitan datos de internet los piden con un `DialogEvent` y
//! quien las maneja se los devuelve con `set_manifest` / `set_loader_versions`.

use std::collections::{HashMap, HashSet};

use crate::screen::TOP;
use velin_core::models::{Instance, ModLoader};
use velin_core::services::language::Localization;
use velin_core::services::paths::Paths;
use velin_core::services::{instances, system_info};
use velin_ui::{
    Button, ButtonStyle, Canvas, Checkbox, Control, Dropdown, Form, FormEvent, InputFilter, Key, Modifiers, Rect, RgbaImage, TextBox, TextCtx, TextEngine, TitleBar, TitleHit,
    UiFonts,
};

pub const NEW_SIZE: (f32, f32) = (440.0, 515.0 + TOP);
pub const CONFIRM_SIZE: (f32, f32) = (420.0, 150.0 + TOP);
pub const DEVICE_CODE_SIZE: (f32, f32) = (440.0, 190.0 + TOP);

const ID_NAME: &str = "name";
const ID_MC: &str = "mc";
const ID_SNAPSHOTS: &str = "snapshots";
const ID_LEGACY: &str = "legacy";
const ID_LOADER: &str = "loader";
const ID_LOADER_VERSION: &str = "loader_version";
const ID_RAM: &str = "ram";
const ID_USERNAME: &str = "username";
const ID_OK: &str = "ok";
const ID_CANCEL: &str = "cancel";
const ID_SECOND: &str = "second";
const ID_PROMPT: &str = "prompt";
const ID_OPEN: &str = "open";

/// Los mod loaders que se consultan (en este orden), además de Vanilla.
const LOADERS: [&str; 4] = ["Fabric", "Forge", "Quilt", "NeoForge"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogEvent {
    DragWindow,
    Minimize,
    /// Cerrar sin hacer nada.
    Close,
    /// Hace falta la lista de versiones de un loader para esa versión de Minecraft.
    NeedLoaderVersions { mc: String, loader: String },
    /// Se creó (y guardó) la instancia con ese nombre.
    Created(String),
    /// En "Cambiar versión": se eligió la versión de Minecraft y el loader nuevos para esa instancia.
    VersionChosen { instance: String, mc: String, loader: String, loader_version: Option<String> },
    /// Se confirmó la pregunta; trae la etiqueta con la que se abrió (por ejemplo `delete:Mi mundo`).
    Confirmed(String),
    /// Se aceptó un pedido de texto: la etiqueta con la que se abrió y lo que se escribió.
    Prompted { tag: String, value: String },
    /// Hay que abrir esta dirección en el navegador (el diálogo sigue abierto).
    OpenUrl(String),
}

/// Los textos que usa "Nueva instancia" fuera de las etiquetas (avisos y la ayuda de RAM).
#[derive(Clone, Debug)]
struct NewTexts {
    err_need_name: String,
    err_invalid_name: String,
    err_name_exists: String,
    err_need_mc_version: String,
    err_need_loader_version: String,
    loading_versions: String,
    checking_loaders: String,
    no_loader_versions: String,
    ram_hint: String,
}

/// Lo que hay que dejar elegido al abrir "Cambiar versión": la versión y el loader actuales de la instancia.
struct ChangeState {
    instance: String,
    mc: String,
    loader: String,
    loader_version: Option<String>,
}

struct NewState {
    paths: Paths,
    /// Solo en "Cambiar versión".
    change: Option<ChangeState>,
    texts: NewTexts,
    /// (id, tipo) de todas las versiones del manifiesto de Mojang.
    manifest: Vec<(String, String)>,
    /// Las que muestra el desplegable según las casillas.
    shown: Vec<String>,
    /// "Vanilla" y los loaders que tienen versiones para la versión de Minecraft elegida.
    loader_items: Vec<String>,
    /// Versiones de cada loader por versión de Minecraft (ya consultadas).
    loader_versions: HashMap<(String, String), Vec<String>>,
    asked: HashSet<(String, String)>,
    status: String,
    /// La versión de Minecraft para la que se armó la lista de loaders.
    current_mc: Option<String>,
}

struct ConfirmState {
    tag: String,
    /// Con tres botones: cada uno de los dos primeros responde con la etiqueta más ":1" o ":2".
    choice: bool,
}

struct PromptState {
    tag: String,
}

struct DeviceCodeState {
    url: String,
}

enum Kind {
    New(Box<NewState>),
    Confirm(ConfirmState),
    Prompt(PromptState),
    DeviceCode(DeviceCodeState),
}

pub struct DialogScreen {
    form: Form,
    title: TitleBar,
    size: (f32, f32),
    kind: Kind,
}

fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

fn disabled_dropdown(rect: Rect) -> Dropdown {
    let mut d = Dropdown::new(rect, vec![String::new()], 0);
    d.enabled = false;
    d
}

impl DialogScreen {
    // ───────── Confirmación ─────────

    /// Una pregunta con "aceptar" y "cancelar". `tag` vuelve en `DialogEvent::Confirmed` si se acepta.
    pub fn confirm(theme: velin_ui::UiTheme, title: &str, message: &str, accept: &str, cancel: &str, tag: &str) -> DialogScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        form.add_text(r(16.0, 18.0, 388.0, 80.0), message, 13.0, false, false, true);
        form.add(ID_OK, Control::Button(Button::new(r(200.0, 104.0, 100.0, 32.0), accept, ButtonStyle::Normal).with_font_size(13.0)));
        form.add(ID_CANCEL, Control::Button(Button::new(r(308.0, 104.0, 100.0, 32.0), cancel, ButtonStyle::Normal).with_font_size(13.0)));
        DialogScreen {
            form,
            title: TitleBar::new(title, CONFIRM_SIZE.0, Some(RgbaImage::velin_icon())),
            size: CONFIRM_SIZE,
            kind: Kind::Confirm(ConfirmState { tag: tag.to_string(), choice: false }),
        }
    }

    /// Una pregunta con dos respuestas y "cancelar": al elegir vuelve `DialogEvent::Confirmed` con `tag` más ":1" o ":2".
    pub fn choice(theme: velin_ui::UiTheme, title: &str, message: &str, first: &str, second: &str, cancel: &str, tag: &str) -> DialogScreen {
        let mut dialog = DialogScreen::confirm(theme, title, message, first, cancel, tag);
        dialog.form.remove(ID_CANCEL);
        dialog.form.remove(ID_OK);
        let button = |x: f32, label: &str| Control::Button(Button::new(r(x, 104.0, 100.0, 32.0), label, ButtonStyle::Normal).with_font_size(13.0));
        dialog.form.add(ID_OK, button(92.0, first));
        dialog.form.add(ID_SECOND, button(200.0, second));
        dialog.form.add(ID_CANCEL, button(308.0, cancel));
        if let Kind::Confirm(c) = &mut dialog.kind {
            c.choice = true;
        }
        dialog
    }

    /// Un pedido de texto con "aceptar" y "cancelar". Al aceptar vuelve `DialogEvent::Prompted` con `tag` y lo escrito.
    pub fn prompt(theme: velin_ui::UiTheme, title: &str, message: &str, initial: &str, accept: &str, cancel: &str, tag: &str) -> DialogScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        form.add_text(r(16.0, 14.0, 388.0, 40.0), message, 13.0, false, false, true);
        form.add(ID_PROMPT, Control::Text(TextBox::new(r(16.0, 58.0, 388.0, 24.0), initial)));
        form.add(ID_OK, Control::Button(Button::new(r(200.0, 104.0, 100.0, 32.0), accept, ButtonStyle::Normal).with_font_size(13.0)));
        form.add(ID_CANCEL, Control::Button(Button::new(r(308.0, 104.0, 100.0, 32.0), cancel, ButtonStyle::Normal).with_font_size(13.0)));
        DialogScreen {
            form,
            title: TitleBar::new(title, CONFIRM_SIZE.0, Some(RgbaImage::velin_icon())),
            size: CONFIRM_SIZE,
            kind: Kind::Prompt(PromptState { tag: tag.to_string() }),
        }
    }

    /// El código de inicio de sesión de Microsoft: lo que hay que escribir en la página, un botón para abrirla y Cancelar.
    #[allow(clippy::too_many_arguments)]
    pub fn device_code(theme: velin_ui::UiTheme, title: &str, intro: &str, url: &str, code: &str, waiting: &str, open_label: &str, cancel: &str) -> DialogScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        form.add_text(r(16.0, 14.0, 408.0, 44.0), intro, 13.0, false, false, true);
        form.add_text(r(16.0, 60.0, 408.0, 40.0), code, 28.0, false, true, false);
        form.add(ID_OPEN, Control::Button(Button::new(r(16.0, 108.0, 190.0, 32.0), open_label, ButtonStyle::Normal).with_font_size(13.0)));
        form.add(ID_CANCEL, Control::Button(Button::new(r(324.0, 108.0, 100.0, 32.0), cancel, ButtonStyle::Normal).with_font_size(13.0)));
        form.add_text(r(16.0, 154.0, 408.0, 20.0), waiting, 11.0, true, false, false);
        DialogScreen {
            form,
            title: TitleBar::new(title, DEVICE_CODE_SIZE.0, Some(RgbaImage::velin_icon())),
            size: DEVICE_CODE_SIZE,
            kind: Kind::DeviceCode(DeviceCodeState { url: url.to_string() }),
        }
    }

    pub fn is_new_instance(&self) -> bool {
        matches!(self.kind, Kind::New(_))
    }

    pub fn is_device_code(&self) -> bool {
        matches!(self.kind, Kind::DeviceCode(_))
    }

    // ───────── Nueva instancia ─────────

    pub fn new_instance(theme: velin_ui::UiTheme, loc: &Localization, paths: &Paths, default_ram_mb: i32, default_username: &str) -> DialogScreen {
        let mut form = Form::new(theme);
        form.animate = true;
        form.add_label(r(12.0, 12.0, 400.0, 18.0), &loc.t("lbl_name"), false);
        form.add(ID_NAME, Control::Text(TextBox::new(r(12.0, 34.0, 400.0, 24.0), "")));
        form.add_label(r(12.0, 66.0, 400.0, 18.0), &loc.t("lbl_mc_version"), false);
        form.add(ID_MC, Control::Drop(disabled_dropdown(r(12.0, 88.0, 400.0, 24.0))));
        form.add(ID_SNAPSHOTS, Control::Check(Checkbox::new(r(12.0, 118.0, 180.0, 24.0), &loc.t("chk_snapshots"), false)));
        form.add(ID_LEGACY, Control::Check(Checkbox::new(r(200.0, 118.0, 230.0, 24.0), &loc.t("chk_legacy"), false)));
        form.add_label(r(12.0, 148.0, 400.0, 18.0), &loc.t("lbl_loader"), false);
        form.add(ID_LOADER, Control::Drop(disabled_dropdown(r(12.0, 170.0, 400.0, 24.0))));
        form.add_label(r(12.0, 202.0, 400.0, 18.0), &loc.t("lbl_loader_version"), false);
        form.add(ID_LOADER_VERSION, Control::Drop(disabled_dropdown(r(12.0, 224.0, 400.0, 24.0))));
        form.add_label(r(12.0, 256.0, 400.0, 18.0), &loc.t("lbl_ram"), false);
        let mut ram = TextBox::new(r(12.0, 278.0, 150.0, 24.0), &default_ram_mb.to_string());
        ram.filter = InputFilter::Digits;
        ram.editor.max_len = Some(5);
        form.add(ID_RAM, Control::Text(ram));
        form.add_label(r(12.0, 340.0, 400.0, 18.0), &loc.t("lbl_username"), false);
        let mut user = TextBox::new(r(12.0, 362.0, 200.0, 24.0), default_username);
        user.editor.max_len = Some(16);
        form.add(ID_USERNAME, Control::Text(user));
        form.add(ID_OK, Control::Button(Button::new(r(228.0, 434.0, 90.0, 32.0), &loc.t("btn_create"), ButtonStyle::Normal).with_font_size(13.0)));
        form.add(ID_CANCEL, Control::Button(Button::new(r(324.0, 434.0, 90.0, 32.0), &loc.t("btn_cancel"), ButtonStyle::Normal).with_font_size(13.0)));

        let texts = NewTexts {
            err_need_name: loc.t("err_need_name"),
            err_invalid_name: loc.t("err_invalid_name"),
            err_name_exists: loc.t("err_name_exists"),
            err_need_mc_version: loc.t("err_need_mc_version"),
            err_need_loader_version: loc.t("err_need_loader_version"),
            loading_versions: loc.t("status_loading_versions"),
            checking_loaders: loc.t("status_checking_loaders"),
            no_loader_versions: loc.t("status_no_loader_versions"),
            ram_hint: loc.t("ram_hint"),
        };
        let state = NewState {
            paths: paths.clone(),
            change: None,
            status: texts.loading_versions.clone(),
            texts,
            manifest: Vec::new(),
            shown: Vec::new(),
            loader_items: vec!["Vanilla".to_string()],
            loader_versions: HashMap::new(),
            asked: HashSet::new(),
            current_mc: None,
        };
        DialogScreen {
            form,
            title: TitleBar::new(&loc.t("new_instance_title"), NEW_SIZE.0, Some(RgbaImage::velin_icon())),
            size: NEW_SIZE,
            kind: Kind::New(Box::new(state)),
        }
    }

    // ───────── Cambiar versión / loader ─────────

    /// Como "Nueva instancia", pero sin nombre, RAM ni usuario: elige otra versión de Minecraft y otro loader para `instance`.
    pub fn change_version(theme: velin_ui::UiTheme, loc: &Localization, paths: &Paths, instance: &Instance) -> DialogScreen {
        let mut dialog = DialogScreen::new_instance(theme, loc, paths, 0, "");
        for id in [ID_NAME, ID_RAM, ID_USERNAME] {
            dialog.form.remove(id);
        }
        dialog.form.labels_clear();
        let current = loc.t("cv_current").replace("{0}", &instance.mc_version).replace("{1}", instance.loader.name()).replace("{2}", instance.loader_version.as_deref().unwrap_or("-"));
        dialog.form.add_text(r(12.0, 12.0, 400.0, 18.0), &current, 13.0, false, true, false);
        dialog.form.add_text(r(12.0, 34.0, 400.0, 28.0), "", 11.0, true, false, true);
        dialog.form.add_label(r(12.0, 66.0, 400.0, 18.0), &loc.t("lbl_mc_version"), false);
        dialog.form.add_label(r(12.0, 148.0, 400.0, 18.0), &loc.t("lbl_loader"), false);
        dialog.form.add_label(r(12.0, 202.0, 400.0, 18.0), &loc.t("lbl_loader_version"), false);
        dialog.form.add_text(r(12.0, 262.0, 400.0, 100.0), &loc.t("cv_warning"), 11.0, true, false, true);
        if let Some(b) = dialog.form.button_mut(ID_OK) {
            b.label = loc.t("btn_apply");
        }
        dialog.title.title = loc.t("cv_title").replace("{0}", &instance.name);
        if let Some(state) = dialog.new_state() {
            state.change = Some(ChangeState { instance: instance.name.clone(), mc: instance.mc_version.clone(), loader: instance.loader.name().to_string(), loader_version: instance.loader_version.clone() });
        }
        dialog
    }

    fn new_state(&mut self) -> Option<&mut NewState> {
        match &mut self.kind {
            Kind::New(s) => Some(s),
            _ => None,
        }
    }

    fn window(&self) -> Rect {
        Rect::new(0.0, 0.0, self.size.0, self.size.1)
    }

    fn set_status(&mut self, text: &str) {
        let area = r(12.0, 392.0, 410.0, 40.0);
        if let Some(s) = self.new_state() {
            s.status = text.to_string();
        }
        self.form.mark(area);
    }

    /// Reemplaza la lista de un desplegable (con "" si no hay nada) y lo deja elegido en `selected`.
    fn fill_dropdown(&mut self, id: &str, items: &[String], selected: usize, enabled: bool) {
        let list = if items.is_empty() { vec![String::new()] } else { items.to_vec() };
        let mut zone = None;
        if let Some(d) = self.form.dropdown_mut(id) {
            let rect = d.rect;
            *d = Dropdown::new(rect, list, selected.min(items.len().saturating_sub(1)));
            d.enabled = enabled && !items.is_empty();
            zone = Some(rect.inset(-4.0));
        }
        if let Some(z) = zone {
            self.form.mark(z);
        }
    }

    /// Llegó el manifiesto de versiones de Minecraft (o el error al bajarlo).
    pub fn set_manifest(&mut self, result: Result<Vec<(String, String)>, String>) -> Vec<DialogEvent> {
        match result {
            Ok(list) => {
                // Si la versión actual es un snapshot o una beta, se marcan las casillas para que aparezca en la lista.
                let kind = self.new_state().and_then(|s| s.change.as_ref().and_then(|c| list.iter().find(|(id, _)| *id == c.mc).map(|(_, k)| k.clone())));
                match kind.as_deref() {
                    Some("snapshot") => self.form.set_checked(ID_SNAPSHOTS, true),
                    Some("old_beta" | "old_alpha") => self.form.set_checked(ID_LEGACY, true),
                    _ => {}
                }
                if let Some(s) = self.new_state() {
                    s.manifest = list;
                }
                self.refill_versions()
            }
            Err(e) => {
                self.set_status(&format!("Error: {e}"));
                Vec::new()
            }
        }
    }

    /// Armar de nuevo el desplegable de versiones según las casillas (versiones finales, snapshots, betas y alphas).
    fn refill_versions(&mut self) -> Vec<DialogEvent> {
        let snapshots = self.form.checked(ID_SNAPSHOTS).unwrap_or(false);
        let legacy = self.form.checked(ID_LEGACY).unwrap_or(false);
        let previous = {
            let index = self.form.selected(ID_MC);
            let chosen = self.new_state().and_then(|s| index.and_then(|i| s.shown.get(i).cloned()));
            // La primera vez, en "Cambiar versión", queda elegida la versión actual de la instancia.
            chosen.or_else(|| self.new_state().and_then(|s| s.change.as_ref().map(|c| c.mc.clone())))
        };
        let shown: Vec<String> = match self.new_state() {
            Some(s) => s
                .manifest
                .iter()
                .filter(|(_, kind)| kind == "release" || (snapshots && kind == "snapshot") || (legacy && (kind == "old_beta" || kind == "old_alpha")))
                .map(|(id, _)| id.clone())
                .collect(),
            None => return Vec::new(),
        };
        // Si la versión que estaba elegida sigue en la lista, se queda; si no, la primera (la más nueva).
        let index = previous.and_then(|p| shown.iter().position(|v| *v == p)).unwrap_or(0);
        self.fill_dropdown(ID_MC, &shown, index, true);
        if let Some(s) = self.new_state() {
            s.shown = shown;
            s.status = String::new();
        }
        self.form.mark(self.window());
        self.refresh_loaders()
    }

    fn selected_mc(&mut self) -> Option<String> {
        let index = self.form.selected(ID_MC)?;
        self.new_state().and_then(|s| s.shown.get(index).cloned())
    }

    /// La versión de Minecraft cambió: se averigua qué loaders tienen versiones para ella.
    fn refresh_loaders(&mut self) -> Vec<DialogEvent> {
        let Some(mc) = self.selected_mc() else {
            self.fill_dropdown(ID_LOADER, &["Vanilla".to_string()], 0, false);
            self.fill_dropdown(ID_LOADER_VERSION, &[], 0, false);
            return Vec::new();
        };
        let mut events = Vec::new();
        let mut all_known = true;
        let checking;
        if let Some(s) = self.new_state() {
            s.current_mc = Some(mc.clone());
            for loader in LOADERS {
                let key = (loader.to_string(), mc.clone());
                if !s.loader_versions.contains_key(&key) {
                    all_known = false;
                    if s.asked.insert(key) {
                        events.push(DialogEvent::NeedLoaderVersions { mc: mc.clone(), loader: loader.to_string() });
                    }
                }
            }
            checking = s.texts.checking_loaders.clone();
        } else {
            return events;
        }
        if all_known {
            self.rebuild_loaders();
        } else {
            self.fill_dropdown(ID_LOADER, &["Vanilla".to_string()], 0, false);
            self.fill_dropdown(ID_LOADER_VERSION, &[], 0, false);
            self.set_status(&checking);
        }
        events
    }

    /// Llegaron las versiones de un loader para una versión de Minecraft (lista vacía si falló o no hay).
    pub fn set_loader_versions(&mut self, mc: &str, loader: &str, versions: Vec<String>) -> Vec<DialogEvent> {
        let relevant = match self.new_state() {
            Some(s) => {
                s.loader_versions.insert((loader.to_string(), mc.to_string()), versions);
                s.current_mc.as_deref() == Some(mc)
            }
            None => return Vec::new(),
        };
        // Una respuesta de una versión que ya no está elegida solo se guarda (por si se vuelve a elegir).
        if relevant {
            return self.refresh_loaders();
        }
        Vec::new()
    }

    /// Con todas las respuestas a la vista: "Vanilla" y los loaders que tienen versiones.
    fn rebuild_loaders(&mut self) {
        let Some(mc) = self.new_state().and_then(|s| s.current_mc.clone()) else { return };
        let mut items = vec!["Vanilla".to_string()];
        if let Some(s) = self.new_state() {
            for loader in LOADERS {
                if s.loader_versions.get(&(loader.to_string(), mc.clone())).map_or(false, |v| !v.is_empty()) {
                    items.push(loader.to_string());
                }
            }
            s.loader_items = items.clone();
        }
        // En "Cambiar versión", el loader actual queda elegido (si sigue disponible para esa versión de Minecraft).
        let preset = self.new_state().and_then(|s| s.change.as_ref().filter(|c| c.mc == mc).map(|c| c.loader.clone()));
        let index = preset.and_then(|l| items.iter().position(|i| *i == l)).unwrap_or(0);
        self.fill_dropdown(ID_LOADER, &items, index, true);
        self.fill_loader_versions();
    }

    fn selected_loader(&mut self) -> Option<String> {
        let index = self.form.selected(ID_LOADER)?;
        self.new_state().and_then(|s| s.loader_items.get(index).cloned())
    }

    /// Las versiones del loader elegido (o nada, si es Vanilla).
    fn fill_loader_versions(&mut self) {
        let loader = self.selected_loader().unwrap_or_else(|| "Vanilla".to_string());
        if loader == "Vanilla" {
            self.fill_dropdown(ID_LOADER_VERSION, &[], 0, false);
            self.set_status("");
            return;
        }
        let (versions, none_text) = match self.new_state() {
            Some(s) => {
                let mc = s.current_mc.clone().unwrap_or_default();
                (s.loader_versions.get(&(loader.clone(), mc)).cloned().unwrap_or_default(), s.texts.no_loader_versions.clone())
            }
            None => return,
        };
        let preset = self.new_state().and_then(|s| s.change.as_ref().filter(|c| c.mc == s.current_mc.clone().unwrap_or_default() && c.loader == loader).and_then(|c| c.loader_version.clone()));
        let index = preset.and_then(|v| versions.iter().position(|x| *x == v)).unwrap_or(0);
        self.fill_dropdown(ID_LOADER_VERSION, &versions, index, true);
        self.set_status(if versions.is_empty() { &none_text } else { "" });
    }

    /// "Cambiar versión": valida lo elegido y avisa cuál es (quien abrió el diálogo aplica el cambio).
    fn try_apply(&mut self) -> Vec<DialogEvent> {
        let mc = self.selected_mc();
        let loader = self.selected_loader().unwrap_or_else(|| "Vanilla".to_string());
        let loader_version = {
            let index = self.form.selected(ID_LOADER_VERSION);
            let mc_key = self.new_state().and_then(|s| s.current_mc.clone()).unwrap_or_default();
            self.new_state().and_then(|s| index.and_then(|i| s.loader_versions.get(&(loader.clone(), mc_key)).and_then(|v| v.get(i).cloned())))
        };
        let (texts, instance) = match self.new_state() {
            Some(s) => (s.texts.clone(), s.change.as_ref().map(|c| c.instance.clone()).unwrap_or_default()),
            None => return Vec::new(),
        };
        let Some(mc) = mc else {
            self.set_status(&texts.err_need_mc_version);
            return Vec::new();
        };
        if loader != "Vanilla" && loader_version.is_none() {
            self.set_status(&texts.err_need_loader_version);
            return Vec::new();
        }
        vec![DialogEvent::VersionChosen { instance, mc, loader, loader_version }]
    }

    /// Valida lo escrito y, si está bien, guarda la instancia. Si no, lo dice abajo y no cierra.
    fn try_create(&mut self) -> Vec<DialogEvent> {
        let name = self.form.text_of(ID_NAME).unwrap_or_default().trim().to_string();
        let mc = self.selected_mc();
        let loader_name = self.selected_loader().unwrap_or_else(|| "Vanilla".to_string());
        let loader_version = {
            let index = self.form.selected(ID_LOADER_VERSION);
            let mc_key = self.new_state().and_then(|s| s.current_mc.clone()).unwrap_or_default();
            let loader_key = loader_name.clone();
            self.new_state().and_then(|s| index.and_then(|i| s.loader_versions.get(&(loader_key, mc_key)).and_then(|v| v.get(i).cloned())))
        };
        let ram = self.form.text_of(ID_RAM).and_then(|t| t.trim().parse::<i32>().ok()).unwrap_or(2048).clamp(512, 32768);
        let username = self.form.text_of(ID_USERNAME).unwrap_or_default().trim().to_string();

        let (texts, paths) = match self.new_state() {
            Some(s) => (s.texts.clone(), s.paths.clone()),
            None => return Vec::new(),
        };
        let fail = |this: &mut DialogScreen, message: &str| {
            this.set_status(message);
            Vec::new()
        };
        if name.is_empty() {
            return fail(self, &texts.err_need_name);
        }
        if !instances::is_valid_name(&name) {
            return fail(self, &texts.err_invalid_name);
        }
        if instances::exists(&paths, &name) {
            return fail(self, &texts.err_name_exists);
        }
        let Some(mc) = mc else {
            return fail(self, &texts.err_need_mc_version);
        };
        let loader = ModLoader::from_name(&loader_name).unwrap_or(ModLoader::Vanilla);
        if loader != ModLoader::Vanilla && loader_version.is_none() {
            return fail(self, &texts.err_need_loader_version);
        }
        let instance = Instance {
            name: name.clone(),
            mc_version: mc,
            loader,
            loader_version: if loader == ModLoader::Vanilla { None } else { loader_version },
            ram_mb: ram,
            username: if username.is_empty() { "Player".to_string() } else { username },
            ..Instance::default()
        };
        match instance.save(&paths) {
            Ok(()) => vec![DialogEvent::Created(name)],
            Err(e) => fail(self, &format!("No se pudo guardar la instancia: {e}")),
        }
    }

    // ───────── Comunes ─────────

    pub fn size(&self) -> (f32, f32) {
        self.size
    }

    pub fn has_damage(&self) -> bool {
        self.form.has_damage()
    }

    pub fn take_damage(&mut self) -> Option<Rect> {
        self.form.take_damage()
    }

    pub fn mark_all(&mut self) {
        let w = self.window();
        self.form.mark_all(w);
    }

    pub fn has_open_list(&self) -> bool {
        self.form.has_open_list()
    }

    pub fn wants_blink(&self) -> bool {
        self.form.wants_blink()
    }

    pub fn tick_caret(&mut self) -> bool {
        self.form.tick_caret()
    }

    pub fn wants_text_cursor(&self, x: f32, y: f32) -> bool {
        self.form.wants_text_cursor(x, y)
    }

    pub fn set_theme(&mut self, theme: velin_ui::UiTheme) {
        self.form.theme = theme;
        self.mark_all();
    }

    fn handle_changed(&mut self, id: &str) -> Vec<DialogEvent> {
        match id {
            ID_SNAPSHOTS | ID_LEGACY => self.refill_versions(),
            ID_MC => self.refresh_loaders(),
            ID_LOADER => {
                self.fill_loader_versions();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<DialogEvent> {
        let mut out = Vec::new();
        for event in events {
            match event {
                FormEvent::Activated(id) => {
                    if id == ID_CANCEL {
                        out.push(DialogEvent::Close);
                    } else if id == ID_OK {
                        let answer = match &self.kind {
                            Kind::Confirm(c) if c.choice => Some(DialogEvent::Confirmed(format!("{}:1", c.tag))),
                            Kind::Confirm(c) => Some(DialogEvent::Confirmed(c.tag.clone())),
                            Kind::Prompt(p) => Some(DialogEvent::Prompted { tag: p.tag.clone(), value: self.form.text_of(ID_PROMPT).unwrap_or_default().trim().to_string() }),
                            Kind::New(_) | Kind::DeviceCode(_) => None,
                        };
                        match answer {
                            Some(event) => out.push(event),
                            None => {
                                if matches!(&self.kind, Kind::New(s) if s.change.is_some()) {
                                    out.extend(self.try_apply());
                                } else if matches!(self.kind, Kind::New(_)) {
                                    out.extend(self.try_create());
                                }
                            }
                        }
                    } else if id == ID_SECOND {
                        if let Kind::Confirm(c) = &self.kind {
                            out.push(DialogEvent::Confirmed(format!("{}:2", c.tag)));
                        }
                    } else if id == ID_OPEN {
                        if let Kind::DeviceCode(d) = &self.kind {
                            out.push(DialogEvent::OpenUrl(d.url.clone()));
                        }
                    }
                }
                FormEvent::Changed(id) => out.extend(self.handle_changed(&id)),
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

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<DialogEvent> {
        match self.title.mouse_down(x, y) {
            TitleHit::None => {}
            TitleHit::Drag => return vec![DialogEvent::DragWindow],
            _ => return Vec::new(),
        }
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        self.convert(events)
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<DialogEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Minimize) => return vec![DialogEvent::Minimize],
            Some(TitleHit::Close) => return vec![DialogEvent::Close],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        self.form.wheel(x, y, lines);
        self.form.has_damage()
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<DialogEvent> {
        // Escape cierra la lista abierta y, si no hay ninguna, el diálogo; Enter acepta (salvo dentro de una lista).
        if *key == Key::Escape && !self.form.has_open_list() {
            return vec![DialogEvent::Close];
        }
        if *key == Key::Enter && !self.form.has_open_list() && self.form.focus_id().map_or(true, |id| id != ID_CANCEL && id != ID_OK) {
            return self.convert(vec![FormEvent::Activated(ID_OK.to_string())]);
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        // Se dibuja con ctx de lectura: la ayuda de RAM necesita el texto actual, que está en el formulario.
        let ram_hint = match &self.kind {
            Kind::New(_) => {
                let asked = self.form.text_of(ID_RAM).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
                self.ram_hint_text(asked)
            }
            _ => String::new(),
        };
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.title.draw(canvas, text, fonts, &theme);
            if let Kind::New(state) = &self.kind {
                let scale = canvas.scale();
                // Ayuda de RAM (dos renglones: lo de tu PC y lo recomendado).
                let (first, second) = match ram_hint.split_once(". ") {
                    Some((a, b)) => (format!("{a}."), b.to_string()),
                    None => (ram_hint.clone(), String::new()),
                };
                let muted = theme.text.mix(theme.bg, 0.45);
                let a = text.ellipsize(fonts.plain, &first, 11.0, scale, 400.0);
                text.draw(canvas, fonts.plain, &a, 12.0, 306.0 + TOP, 11.0, muted);
                if !second.is_empty() {
                    let b = text.ellipsize(fonts.plain, &second, 11.0, scale, 400.0);
                    text.draw(canvas, fonts.plain, &b, 12.0, 322.0 + TOP, 11.0, muted);
                }
                // Estado y errores.
                let status = text.ellipsize(fonts.plain, &state.status, 12.0, scale, 410.0);
                text.draw(canvas, fonts.plain, &status, 12.0, 396.0 + TOP, 12.0, theme.accent);
            }
        });
    }

    fn ram_hint_text(&self, asked: i64) -> String {
        let template = match &self.kind {
            Kind::New(s) => s.texts.ram_hint.clone(),
            _ => return String::new(),
        };
        match system_info::memory() {
            Some(m) => {
                let recommended = system_info::recommended_max_ram_mb(m);
                let mut text = template.replace("{0}", &m.total_mb.to_string()).replace("{1}", &m.free_mb.to_string()).replace("{2}", &recommended.to_string());
                if asked > recommended as i64 {
                    text.push_str("  (!)");
                }
                text
            }
            None => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velin_ui::{MemoryClipboard, UiTheme};

    /// Una carpeta temporal distinta en cada llamada (las pruebas corren en paralelo).
    fn temp_dir(tag: &str) -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("velin-dialogs-{}-{}-{}", std::process::id(), tag, n));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct Env {
        paths: Paths,
        loc: Localization,
        text: TextEngine,
        fonts: UiFonts,
        clip: MemoryClipboard,
    }

    fn env() -> Env {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets");
        let base = temp_dir("dialogos");
        let lang_dir = base.join("Assets").join("Lang");
        std::fs::create_dir_all(&lang_dir).unwrap();
        for entry in std::fs::read_dir(assets.join("Lang")).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, lang_dir.join(path.file_name().unwrap())).unwrap();
        }
        let paths = Paths::new(base);
        let loc = Localization::load(Some("es"), &paths.built_in_lang_dir(), &paths.user_lang_dir());
        let mut text = TextEngine::new();
        let id = text.add_font(std::fs::read(assets.join("MedievalSharp.ttf")).unwrap()).unwrap();
        Env { paths, loc, text, fonts: UiFonts { ui: id, plain: id }, clip: MemoryClipboard::default() }
    }

    impl Env {
        fn ctx(&mut self) -> TextCtx<'_> {
            TextCtx { text: &mut self.text, fonts: self.fonts, scale: 1.0, clipboard: &mut self.clip }
        }

        fn click(&mut self, d: &mut DialogScreen, x: f32, y: f32) -> Vec<DialogEvent> {
            let mut events = d.mouse_down(&mut self.ctx(), x, y, Modifiers::NONE, 1000);
            events.extend(d.mouse_up(x, y));
            events
        }

        fn new_dialog(&self) -> DialogScreen {
            DialogScreen::new_instance(UiTheme::default(), &self.loc, &self.paths, 4096, "Steve")
        }
    }

    fn manifest() -> Vec<(String, String)> {
        [("1.21.1", "release"), ("24w40a", "snapshot"), ("1.20.4", "release"), ("b1.7.3", "old_beta"), ("a1.2.6", "old_alpha"), ("1.8.9", "release")]
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn need(events: &[DialogEvent]) -> Vec<(String, String)> {
        events
            .iter()
            .filter_map(|e| match e {
                DialogEvent::NeedLoaderVersions { mc, loader } => Some((mc.clone(), loader.clone())),
                _ => None,
            })
            .collect()
    }

    fn select(d: &mut DialogScreen, id: &str, index: usize) -> Vec<DialogEvent> {
        d.form.dropdown_mut(id).unwrap().selected = index;
        d.handle_changed(id)
    }

    #[test]
    fn la_confirmacion_acepta_cancela_y_se_cierra_con_escape() {
        let mut env = env();
        let mut d = DialogScreen::confirm(UiTheme::default(), "Velin", "¿Eliminar la instancia \"X\"?", "Eliminar", "Cancelar", "delete:X");
        assert_eq!(d.size(), CONFIRM_SIZE);
        assert_eq!(env.click(&mut d, 250.0, 104.0 + TOP + 16.0), vec![DialogEvent::Confirmed("delete:X".to_string())]);
        assert_eq!(env.click(&mut d, 358.0, 104.0 + TOP + 16.0), vec![DialogEvent::Close]);
        assert_eq!(d.key(&mut env.ctx(), &Key::Escape, Modifiers::NONE), vec![DialogEvent::Close]);
        // Enter acepta (con el foco en Cancelar, en cambio, Enter aprieta Cancelar: el foco quedó ahí por el clic de arriba).
        assert_eq!(d.key(&mut env.ctx(), &Key::Enter, Modifiers::NONE), vec![DialogEvent::Close]);
        let mut fresh = DialogScreen::confirm(UiTheme::default(), "Velin", "¿Eliminar?", "Eliminar", "Cancelar", "delete:Y");
        assert_eq!(fresh.key(&mut env.ctx(), &Key::Enter, Modifiers::NONE), vec![DialogEvent::Confirmed("delete:Y".to_string())]);
        // La barra de título: arrastrar, minimizar y la "x" (que cierra).
        assert_eq!(d.mouse_down(&mut env.ctx(), 100.0, 10.0, Modifiers::NONE, 0), vec![DialogEvent::DragWindow]);
        assert_eq!(env.click(&mut d, 400.0, 10.0), vec![DialogEvent::Close]);
    }

    #[test]
    fn el_pedido_de_texto_devuelve_lo_escrito() {
        let mut env = env();
        let mut d = DialogScreen::prompt(UiTheme::default(), "Velin", "Nombre:", "Notch", "Aceptar", "Cancelar", "offline_name");
        assert_eq!(d.size(), CONFIRM_SIZE);
        d.form.set_text(ID_PROMPT, "  Alex_1 ");
        assert_eq!(env.click(&mut d, 250.0, 104.0 + TOP + 16.0), vec![DialogEvent::Prompted { tag: "offline_name".to_string(), value: "Alex_1".to_string() }]);
        assert_eq!(env.click(&mut d, 358.0, 104.0 + TOP + 16.0), vec![DialogEvent::Close]);
        assert_eq!(d.key(&mut env.ctx(), &Key::Escape, Modifiers::NONE), vec![DialogEvent::Close]);
        // Enter dentro de la caja acepta.
        let mut fresh = DialogScreen::prompt(UiTheme::default(), "Velin", "Nombre:", "Steve", "Aceptar", "Cancelar", "t");
        env.click(&mut fresh, 100.0, 58.0 + TOP + 12.0);
        assert_eq!(fresh.key(&mut env.ctx(), &Key::Enter, Modifiers::NONE), vec![DialogEvent::Prompted { tag: "t".to_string(), value: "Steve".to_string() }]);
    }

    #[test]
    fn el_codigo_de_microsoft_abre_la_pagina_sin_cerrarse_y_se_puede_cancelar() {
        let mut env = env();
        let mut d = DialogScreen::device_code(UiTheme::default(), "Microsoft", "Abrí la página y escribí el código", "https://www.microsoft.com/link", "ABCD-EFGH", "Esperando...", "Abrir la página", "Cancelar");
        assert!(d.is_device_code() && !d.is_new_instance());
        assert_eq!(d.size(), DEVICE_CODE_SIZE);
        assert_eq!(env.click(&mut d, 100.0, 108.0 + TOP + 16.0), vec![DialogEvent::OpenUrl("https://www.microsoft.com/link".to_string())]);
        // Sigue abierto: Enter no hace nada y Cancelar lo cierra.
        assert!(d.key(&mut env.ctx(), &Key::Enter, Modifiers::NONE).is_empty());
        assert_eq!(env.click(&mut d, 370.0, 108.0 + TOP + 16.0), vec![DialogEvent::Close]);
        // Se dibuja (con el código grande) y el parcial es igual al completo.
        let (w, h) = (d.size().0 as usize, d.size().1 as usize);
        let mut full = vec![0u32; w * h];
        {
            let mut c = Canvas::new(&mut full, w, h, 1.0);
            d.draw(&mut c, &mut env.text, env.fonts, None);
        }
        let mut again = full.clone();
        {
            let mut c = Canvas::new(&mut again, w, h, 1.0);
            d.draw(&mut c, &mut env.text, env.fonts, Some(Rect::new(0.0, 80.0, w as f32, 100.0)));
        }
        assert!(again == full);
    }

    #[test]
    fn al_llegar_las_versiones_se_muestran_las_finales_y_se_piden_los_loaders() {
        let env = env();
        let mut d = env.new_dialog();
        assert_eq!(d.size(), NEW_SIZE);
        let events = d.set_manifest(Ok(manifest()));
        // Solo las versiones finales, en el orden del manifiesto (la más nueva primero).
        assert_eq!(d.new_state().unwrap().shown, vec!["1.21.1", "1.20.4", "1.8.9"]);
        assert_eq!(
            need(&events),
            vec![("1.21.1".to_string(), "Fabric".to_string()), ("1.21.1".to_string(), "Forge".to_string()), ("1.21.1".to_string(), "Quilt".to_string()), ("1.21.1".to_string(), "NeoForge".to_string())]
        );
        // Mientras llegan las respuestas, solo Vanilla.
        assert_eq!(d.new_state().unwrap().loader_items, vec!["Vanilla"]);
    }

    #[test]
    fn las_casillas_agregan_snapshots_betas_y_alphas() {
        let env = env();
        let mut d = env.new_dialog();
        d.set_manifest(Ok(manifest()));
        d.form.set_checked(ID_SNAPSHOTS, true);
        d.handle_changed(ID_SNAPSHOTS);
        assert_eq!(d.new_state().unwrap().shown, vec!["1.21.1", "24w40a", "1.20.4", "1.8.9"]);
        d.form.set_checked(ID_LEGACY, true);
        d.handle_changed(ID_LEGACY);
        assert_eq!(d.new_state().unwrap().shown, vec!["1.21.1", "24w40a", "1.20.4", "b1.7.3", "a1.2.6", "1.8.9"]);
        // La versión elegida se conserva al cambiar las casillas.
        select(&mut d, ID_MC, 3);
        assert_eq!(d.selected_mc().as_deref(), Some("b1.7.3"));
        d.form.set_checked(ID_LEGACY, false);
        d.handle_changed(ID_LEGACY);
        assert_eq!(d.selected_mc().as_deref(), Some("1.21.1"), "b1.7.3 ya no está: queda la primera");
    }

    #[test]
    fn la_pregunta_de_dos_respuestas_avisa_cual_se_eligio() {
        let mut d = DialogScreen::choice(UiTheme::default(), "t", "¿Dónde?", "Escritorio", "Menú Inicio", "Cancelar", "shortcut:Mi mundo");
        let events = d.convert(vec![FormEvent::Activated(ID_OK.to_string())]);
        assert_eq!(events, vec![DialogEvent::Confirmed("shortcut:Mi mundo:1".into())]);
        let events = d.convert(vec![FormEvent::Activated(ID_SECOND.to_string())]);
        assert_eq!(events, vec![DialogEvent::Confirmed("shortcut:Mi mundo:2".into())]);
        assert_eq!(d.convert(vec![FormEvent::Activated(ID_CANCEL.to_string())]), vec![DialogEvent::Close]);
    }

    #[test]
    fn cambiar_la_version_deja_elegido_lo_actual_y_avisa_lo_nuevo() {
        let env = env();
        let instance = Instance { name: "Mi mundo".into(), mc_version: "1.20.4".into(), loader: ModLoader::Fabric, loader_version: Some("0.15.0".into()), ..Instance::default() };
        let mut d = DialogScreen::change_version(UiTheme::default(), &env.loc, &env.paths, &instance);
        // No pide nombre, RAM ni usuario.
        assert!(d.form.dropdown_mut(ID_NAME).is_none() && d.form.dropdown_mut(ID_LOADER).is_some());
        d.set_manifest(Ok(manifest()));
        assert_eq!(d.selected_mc().as_deref(), Some("1.20.4"));
        for loader in ["Fabric", "Forge", "Quilt", "NeoForge"] {
            let versions = if loader == "Fabric" { vec!["0.16.0".to_string(), "0.15.0".to_string()] } else { Vec::new() };
            d.set_loader_versions("1.20.4", loader, versions);
        }
        // Quedan elegidos el loader y su versión actuales.
        assert_eq!(d.selected_loader().as_deref(), Some("Fabric"));
        assert_eq!(d.form.selected(ID_LOADER_VERSION), Some(1));
        // Elegir otra versión de Minecraft y aplicar devuelve lo elegido.
        let events = d.try_apply();
        assert_eq!(events, vec![DialogEvent::VersionChosen { instance: "Mi mundo".into(), mc: "1.20.4".into(), loader: "Fabric".into(), loader_version: Some("0.15.0".into()) }]);
    }

    #[test]
    fn cambiar_la_version_marca_las_casillas_si_la_actual_es_un_snapshot() {
        let env = env();
        let instance = Instance { name: "i".into(), mc_version: "24w40a".into(), ..Instance::default() };
        let mut d = DialogScreen::change_version(UiTheme::default(), &env.loc, &env.paths, &instance);
        d.set_manifest(Ok(manifest()));
        assert_eq!(d.form.checked(ID_SNAPSHOTS), Some(true));
        assert_eq!(d.selected_mc().as_deref(), Some("24w40a"));
    }

    #[test]
    fn solo_aparecen_los_loaders_que_tienen_versiones() {
        let env = env();
        let mut d = env.new_dialog();
        d.set_manifest(Ok(manifest()));
        d.set_loader_versions("1.21.1", "Fabric", vec!["0.16.0".into(), "0.15.0".into()]);
        d.set_loader_versions("1.21.1", "Forge", Vec::new());
        d.set_loader_versions("1.21.1", "Quilt", vec!["0.27.0".into()]);
        assert_eq!(d.new_state().unwrap().loader_items, vec!["Vanilla"], "falta NeoForge: todavía no se arma la lista");
        d.set_loader_versions("1.21.1", "NeoForge", Vec::new());
        assert_eq!(d.new_state().unwrap().loader_items, vec!["Vanilla", "Fabric", "Quilt"]);
        // Con Vanilla no hay versión de loader.
        assert!(!d.form.dropdown_mut(ID_LOADER_VERSION).unwrap().enabled);
        // Elegir Fabric llena sus versiones.
        select(&mut d, ID_LOADER, 1);
        let lv = d.form.dropdown_mut(ID_LOADER_VERSION).unwrap();
        assert!(lv.enabled);
        assert_eq!(lv.items, vec!["0.16.0", "0.15.0"]);
    }

    #[test]
    fn una_respuesta_vieja_no_pisa_la_lista_actual_pero_queda_guardada() {
        let env = env();
        let mut d = env.new_dialog();
        d.set_manifest(Ok(manifest()));
        // Se cambia a otra versión antes de que lleguen las respuestas de la primera.
        let events = select(&mut d, ID_MC, 1);
        assert_eq!(need(&events).len(), 4);
        assert!(need(&events).iter().all(|(mc, _)| mc == "1.20.4"));
        d.set_loader_versions("1.21.1", "Fabric", vec!["0.16.0".into()]);
        assert_eq!(d.new_state().unwrap().loader_items, vec!["Vanilla"]);
        for loader in LOADERS {
            d.set_loader_versions("1.20.4", loader, if loader == "Forge" { vec!["49.0.0".into()] } else { Vec::new() });
        }
        assert_eq!(d.new_state().unwrap().loader_items, vec!["Vanilla", "Forge"]);
        // Al volver a la primera, lo ya consultado no se pide de nuevo.
        let events = select(&mut d, ID_MC, 0);
        assert_eq!(need(&events).len(), 0, "{events:?}");
        assert_eq!(d.new_state().unwrap().current_mc.as_deref(), Some("1.21.1"));
    }

    #[test]
    fn crear_valida_y_guarda_la_instancia() {
        let mut env = env();
        let mut d = env.new_dialog();
        d.set_manifest(Ok(manifest()));
        for loader in LOADERS {
            d.set_loader_versions("1.21.1", loader, if loader == "Fabric" { vec!["0.16.0".into(), "0.15.0".into()] } else { Vec::new() });
        }
        let status = |d: &mut DialogScreen| d.new_state().unwrap().status.clone();

        // Sin nombre.
        assert!(d.try_create().is_empty());
        assert_eq!(status(&mut d), env.loc.t("err_need_name"));
        // Nombre con caracteres que Windows no permite.
        d.form.set_text(ID_NAME, "a/b");
        assert!(d.try_create().is_empty());
        assert_eq!(status(&mut d), env.loc.t("err_invalid_name"));
        // Vanilla.
        d.form.set_text(ID_NAME, "  Mi mundo  ");
        d.form.set_text(ID_RAM, "3072");
        let events = d.try_create();
        assert_eq!(events, vec![DialogEvent::Created("Mi mundo".to_string())]);
        let saved = instances::load_all(&env.paths);
        assert_eq!(saved.len(), 1);
        let i = &saved[0];
        assert_eq!((i.name.as_str(), i.mc_version.as_str(), i.loader, i.ram_mb, i.username.as_str()), ("Mi mundo", "1.21.1", ModLoader::Vanilla, 3072, "Steve"));
        assert_eq!(i.loader_version, None);
        // Ya existe.
        assert!(d.try_create().is_empty());
        assert_eq!(status(&mut d), env.loc.t("err_name_exists"));

        // Con Fabric y su versión elegida (la segunda).
        d.form.set_text(ID_NAME, "Con Fabric");
        select(&mut d, ID_LOADER, 1);
        select(&mut d, ID_LOADER_VERSION, 1);
        d.form.set_text(ID_USERNAME, "");
        let events = d.try_create();
        assert_eq!(events, vec![DialogEvent::Created("Con Fabric".to_string())]);
        let fabric = instances::load_all(&env.paths).into_iter().find(|i| i.name == "Con Fabric").unwrap();
        assert_eq!((fabric.loader, fabric.loader_version.as_deref(), fabric.username.as_str()), (ModLoader::Fabric, Some("0.15.0"), "Player"));
        // La RAM fuera de rango se limita.
        d.form.set_text(ID_NAME, "Mucha RAM");
        d.form.set_text(ID_RAM, "99999");
        d.try_create();
        let big = instances::load_all(&env.paths).into_iter().find(|i| i.name == "Mucha RAM").unwrap();
        assert_eq!(big.ram_mb, 32768);
        let _ = env.ctx();
    }

    #[test]
    fn sin_version_de_minecraft_o_de_loader_avisa() {
        let env = env();
        let mut d = env.new_dialog();
        d.form.set_text(ID_NAME, "Algo");
        assert!(d.try_create().is_empty());
        assert_eq!(d.new_state().unwrap().status, env.loc.t("err_need_mc_version"));
        // Fabric elegido pero sin versiones cargadas todavía.
        d.set_manifest(Ok(manifest()));
        d.new_state().unwrap().loader_items = vec!["Vanilla".to_string(), "Fabric".to_string()];
        d.fill_dropdown(ID_LOADER, &["Vanilla".to_string(), "Fabric".to_string()], 1, true);
        assert!(d.try_create().is_empty());
        assert_eq!(d.new_state().unwrap().status, env.loc.t("err_need_loader_version"));
        assert!(instances::load_all(&env.paths).is_empty());
    }

    #[test]
    fn si_falla_la_descarga_del_manifiesto_se_dice() {
        let env = env();
        let mut d = env.new_dialog();
        d.set_manifest(Err("sin internet".to_string()));
        assert_eq!(d.new_state().unwrap().status, "Error: sin internet");
    }

    #[test]
    fn se_dibujan_los_dos_dialogos_y_el_parcial_es_igual_al_completo() {
        let mut env = env();
        let mut dialogs = vec![env.new_dialog(), DialogScreen::confirm(UiTheme::default(), "Velin", "¿Seguro?", "Sí", "No", "x")];
        dialogs[0].set_manifest(Ok(manifest()));
        for d in &dialogs {
            let (w, h) = (d.size().0 as usize, d.size().1 as usize);
            let mut full = vec![0u32; w * h];
            {
                let mut c = Canvas::new(&mut full, w, h, 1.0);
                d.draw(&mut c, &mut env.text, env.fonts, None);
            }
            assert_eq!(full[2 * w + 100], UiTheme::default().title_bar_bg.to_u32(), "la barra de título");
            let mut again = full.clone();
            {
                let mut c = Canvas::new(&mut again, w, h, 1.0);
                d.draw(&mut c, &mut env.text, env.fonts, Some(Rect::new(0.0, 100.0, w as f32, 150.0)));
            }
            assert!(again == full);
        }
    }
}
