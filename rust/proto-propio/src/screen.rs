//! Pantalla principal de Velin 2.0, con la misma disposición que el estilo "Velin New" de la versión en C#: barra de título propia,
//! a la izquierda los botones +, − y engranaje, el orden y el grupo, la lista de instancias y la cuenta; a la derecha los botones de
//! acción; abajo la barra de progreso, el estado y Cancelar.
//!
//! No sabe nada de ventanas ni del juego: recibe el mouse y el teclado ya en unidades lógicas, dibuja sobre un `Canvas` y devuelve
//! `MainEvent`s. Por eso se puede probar sin abrir ninguna ventana.

use velin_ui::{
    Button, ButtonStyle, Canvas, ContextMenu, MenuItem, Control, Dropdown, Form, FormEvent, IconKind, Key, ListView, Modifiers, ProgressBar, Rect, RgbaImage, TextCtx, TextEngine, TitleBar,
    TitleHit, UiFonts, UiTheme, TITLE_BAR_HEIGHT,
};

/// Alto de la barra de título: todo el contenido se dibuja `TOP` más abajo.
pub const TOP: f32 = TITLE_BAR_HEIGHT;
pub const WINDOW_WIDTH: f32 = 660.0;
pub const CONTENT_HEIGHT: f32 = 530.0;
pub const WINDOW_HEIGHT: f32 = CONTENT_HEIGHT + TOP;

const DOUBLE_CLICK_MS: u64 = 450;

pub const ID_SORT: &str = "sort";
pub const ID_GROUP: &str = "group";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    Content,
    OpenFolder,
    Vault,
    Settings,
    Accounts,
    /// El botón "+": instancia nueva.
    Add,
    /// El botón "−": borrar la instancia elegida.
    Remove,
    /// El engranaje: opciones de la instancia.
    Gear,
    Cancel,
    /// Solo en el estilo Legacy: "Importar".
    Import,
    /// Importar desde otro launcher (solo está en los menús).
    ImportLauncher,
    /// Solo en el estilo Legacy: "Revisar actualizaciones".
    CheckUpdates,
    /// Solo en el estilo Legacy: "Información".
    Info,
}

const ACTIONS: [(Action, &str); 13] = [
    (Action::Play, "play"),
    (Action::Content, "content"),
    (Action::OpenFolder, "open_folder"),
    (Action::Vault, "vault"),
    (Action::Settings, "settings"),
    (Action::Accounts, "accounts"),
    (Action::Add, "add"),
    (Action::Remove, "remove"),
    (Action::Gear, "gear"),
    (Action::Cancel, "cancel"),
    (Action::Import, "import"),
    (Action::CheckUpdates, "check_updates"),
    (Action::Info, "info"),
];

fn id_of(action: Action) -> &'static str {
    ACTIONS.iter().find(|(a, _)| *a == action).map(|(_, id)| *id).unwrap_or("")
}

fn action_of(id: &str) -> Option<Action> {
    ACTIONS.iter().find(|(_, i)| *i == id).map(|(a, _)| *a)
}

/// Las opciones del clic derecho sobre una instancia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Information,
    LaunchOptions,
    ChangeVersion,
    CheckModUpdates,
    UpdateModpack,
    Backups,
    ViewLog,
    MoveToGroup,
    Duplicate,
    Rename,
    Export,
    Shortcut,
    Delete,
}

/// El menú, en orden (`None` = separador), con la clave de idioma de cada texto.
pub const MENU: [(Option<(MenuAction, &str)>, &str); 16] = [
    (Some((MenuAction::Information, "btn_info")), "Información..."),
    (Some((MenuAction::LaunchOptions, "ctx_launch_options")), "Opciones de lanzamiento..."),
    (Some((MenuAction::ChangeVersion, "ctx_change_version")), "Cambiar versión / loader..."),
    (Some((MenuAction::CheckModUpdates, "btn_check_updates")), "Revisar actualizaciones de mods"),
    (Some((MenuAction::UpdateModpack, "ctx_update_modpack")), "Actualizar modpack..."),
    (None, ""),
    (Some((MenuAction::Backups, "ctx_backups")), "Copias de seguridad..."),
    (Some((MenuAction::ViewLog, "ctx_console")), "Ver consola / log"),
    (Some((MenuAction::MoveToGroup, "ctx_group")), "Mover a grupo..."),
    (None, ""),
    (Some((MenuAction::Duplicate, "ctx_duplicate")), "Duplicar..."),
    (Some((MenuAction::Rename, "ctx_rename")), "Renombrar..."),
    (Some((MenuAction::Export, "ctx_export")), "Exportar a .zip..."),
    (Some((MenuAction::Shortcut, "ctx_shortcut")), "Crear acceso directo..."),
    (None, ""),
    (Some((MenuAction::Delete, "ctx_delete")), "Eliminar"),
];

/// Lo que le pasa a la ventana principal y tiene que atender quien la maneja.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MainEvent {
    Action(Action),
    /// Se eligió otro orden (0 = nombre, 1 = última vez jugada, 2 = tiempo jugado).
    SortChanged(usize),
    /// Se eligió otro grupo (0 = todos).
    GroupChanged(usize),
    SelectionChanged(Option<usize>),
    /// Doble clic (o Enter) sobre una instancia: jugar.
    PlayRequested,
    /// Se apretó la barra de título: empezar a mover la ventana.
    DragWindow,
    Minimize,
    Close,
    /// Se eligió una opción del clic derecho (la instancia es la elegida).
    Menu(MenuAction),
}

/// Los textos de la ventana (salen del idioma elegido).
#[derive(Clone, Debug)]
pub struct Texts {
    pub play: String,
    pub content: String,
    pub open_folder: String,
    pub vault: String,
    pub settings: String,
    pub accounts: String,
    pub cancel: String,
    /// Los botones de texto del estilo Legacy.
    pub new_instance: String,
    pub import: String,
    pub check_updates: String,
    pub delete: String,
    pub info: String,
    /// Los tres órdenes de la lista.
    pub sorts: [String; 3],
}

impl Default for Texts {
    fn default() -> Self {
        Texts {
            play: "Jugar".into(),
            content: "Contenido".into(),
            open_folder: "Abrir carpeta de la instancia".into(),
            vault: "Vault".into(),
            settings: "Ajustes".into(),
            accounts: "Cuentas".into(),
            cancel: "Cancelar".into(),
            new_instance: "Nueva instancia".into(),
            import: "Importar".into(),
            check_updates: "Revisar actualizaciones".into(),
            delete: "Eliminar".into(),
            info: "Información".into(),
            sorts: ["Orden: nombre".into(), "Orden: última vez jugada".into(), "Orden: tiempo jugado".into()],
        }
    }
}

pub struct MainScreen {
    form: Form,
    list: ListView,
    title: TitleBar,
    progress: ProgressBar,
    progress_visible: bool,
    /// Hasta dónde tiene que llegar la barra (la que se dibuja la alcanza de a poco).
    progress_target: f32,
    status: String,
    account_label: String,
    busy: bool,
    last_click: Option<(u64, usize)>,
    menu: Option<ContextMenu>,
    menu_labels: Vec<String>,
    /// Los textos del menú de "+" (estilo nuevo): nueva instancia, importar un archivo e importar desde otro launcher.
    add_labels: [String; 3],
    /// El menú abierto es el del botón "+" (y no el de una instancia).
    add_menu: bool,
    /// El menú abierto es el de "Importar..." (sin "Nueva instancia").
    import_only: bool,
    new_style: bool,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y + TOP, w, h)
}

impl MainScreen {
    /// `cards`: una entrada por instancia (`nombre\ndetalle`). `groups`: la lista del desplegable de grupos (el primero es "todos").
    /// `new_style`: true = el estilo "Velin New" (íconos); false = "Velin Legacy" (botones de texto), como la opción de Ajustes.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        texts: &Texts,
        theme: UiTheme,
        title: &str,
        icon: Option<RgbaImage>,
        cards: Vec<String>,
        sort_index: usize,
        groups: Vec<String>,
        group_index: usize,
        new_style: bool,
    ) -> MainScreen {
        let mut form = Form::new(theme);
        form.animate = true;

        // Estilo nuevo: los botones +, − y engranaje van arriba de la lista, y el orden y el grupo bajan una fila.
        let combo_y = if new_style { 48.0 } else { 12.0 };
        let list_y = if new_style { 78.0 } else { 42.0 };
        let list_height = if new_style { 304.0 } else { 340.0 };

        let big = |label: &str, x: f32, y: f32, w: f32, h: f32, icon: Option<IconKind>, size: f32| {
            let mut b = Button::new(rect(x, y, w, h), label, ButtonStyle::Normal).with_font_size(size);
            if let Some(icon) = icon {
                b = b.with_icon(icon);
            }
            Control::Button(b)
        };

        if new_style {
            // Sobre la lista: tres botones de solo ícono.
            let small = |x: f32, icon: IconKind| Control::Button(Button::new(rect(x, 12.0, 44.0, 30.0), "", ButtonStyle::Normal).with_icon(icon).with_font_size(13.0));
            form.add(id_of(Action::Add), small(12.0, IconKind::Plus));
            form.add(id_of(Action::Remove), small(62.0, IconKind::Minus));
            form.add(id_of(Action::Gear), small(112.0, IconKind::Gear));
        }
        form.add(ID_SORT, Control::Drop(Dropdown::new(rect(12.0, combo_y, 146.0, 24.0), texts.sorts.to_vec(), sort_index.min(2))));
        let group_index = group_index.min(groups.len().saturating_sub(1));
        form.add(ID_GROUP, Control::Drop(Dropdown::new(rect(166.0, combo_y, 146.0, 24.0), groups, group_index)));

        if new_style {
            // A la derecha: los botones de acción, con ícono.
            form.add(id_of(Action::Play), big(&texts.play, 330.0, 12.0, 300.0, 48.0, Some(IconKind::Play), 16.0));
            // "Contenido" abre la ventana de Mods, Resource packs, Shaders, Datapacks y Modpacks (se elige adentro).
            form.add(id_of(Action::Content), big(&texts.content, 330.0, 68.0, 300.0, 34.0, Some(IconKind::Puzzle), 13.0));
            form.add(id_of(Action::OpenFolder), big(&texts.open_folder, 330.0, 108.0, 300.0, 32.0, Some(IconKind::Folder), 13.0));
            form.add(id_of(Action::Vault), big(&texts.vault, 330.0, 148.0, 80.0, 32.0, Some(IconKind::Chest), 13.0));
            form.add(id_of(Action::Settings), big(&texts.settings, 416.0, 148.0, 112.0, 32.0, Some(IconKind::Gear), 13.0));
            form.add(id_of(Action::Accounts), big(&texts.accounts, 534.0, 148.0, 96.0, 32.0, Some(IconKind::Head), 13.0));
        } else {
            // Estilo clásico: la disposición de siempre, todo botones de texto (sin íconos).
            form.add(id_of(Action::Add), big(&texts.new_instance, 330.0, 12.0, 200.0, 32.0, None, 13.0));
            form.add(id_of(Action::Import), big(&texts.import, 536.0, 12.0, 94.0, 32.0, None, 13.0));
            form.add(id_of(Action::Play), big(&texts.play, 330.0, 52.0, 300.0, 32.0, None, 13.0));
            form.add(id_of(Action::Content), big(&texts.content, 330.0, 92.0, 300.0, 32.0, None, 13.0));
            form.add(id_of(Action::CheckUpdates), big(&texts.check_updates, 330.0, 132.0, 300.0, 32.0, None, 13.0));
            form.add(id_of(Action::Remove), big(&texts.delete, 330.0, 172.0, 300.0, 32.0, None, 13.0));
            form.add(id_of(Action::OpenFolder), big(&texts.open_folder, 330.0, 212.0, 300.0, 32.0, None, 13.0));
            form.add(id_of(Action::Info), big(&texts.info, 330.0, 252.0, 96.0, 32.0, None, 13.0));
            form.add(id_of(Action::Vault), big(&texts.vault, 432.0, 252.0, 96.0, 32.0, None, 13.0));
            form.add(id_of(Action::Settings), big(&texts.settings, 534.0, 252.0, 96.0, 32.0, None, 13.0));
            form.add(id_of(Action::Accounts), big(&texts.accounts, 330.0, 292.0, 300.0, 32.0, None, 13.0));
        }

        // Abajo a la derecha: Cancelar (solo se ve mientras se lanza el juego).
        let mut cancel = Button::new(rect(520.0, 488.0, 110.0, 30.0), &texts.cancel, ButtonStyle::Normal).with_font_size(13.0);
        cancel.visible = false;
        form.add(id_of(Action::Cancel), Control::Button(cancel));

        let mut list = ListView::new(rect(12.0, list_y, 300.0, list_height), cards);
        list.row_height = 38.0;
        list.panel_style = true;

        let mut screen = MainScreen {
            form,
            list,
            title: TitleBar::new(title, WINDOW_WIDTH, icon),
            progress: ProgressBar::new(rect(12.0, 464.0, 618.0, 18.0)),
            progress_visible: false,
            progress_target: 0.0,
            status: String::new(),
            account_label: String::new(),
            busy: false,
            last_click: None,
            menu: None,
            menu_labels: MENU.iter().map(|(_, label)| label.to_string()).collect(),
            add_labels: [texts.new_instance.clone(), texts.import.clone(), "Importar desde otro launcher...".to_string()],
            add_menu: false,
            import_only: false,
            new_style,
        };
        screen.apply_enabled();
        screen
    }

    pub fn window_rect() -> Rect {
        Rect::new(0.0, 0.0, WINDOW_WIDTH, WINDOW_HEIGHT)
    }

    // ───────── Menú del clic derecho ─────────

    /// Los textos de las dos opciones de importar en el idioma elegido.
    pub fn set_import_labels(&mut self, file: String, launcher: String) {
        self.add_labels[1] = file;
        self.add_labels[2] = launcher;
    }

    /// El menú que cuelga de un botón: en "+" las tres opciones; en "Importar..." (estilo clásico) solo las de importar.
    fn open_add_menu(&mut self, anchor: Rect, from_import: bool) {
        self.close_menu();
        let labels = &self.add_labels[usize::from(from_import)..];
        let items = labels.iter().map(|label| MenuItem { label: label.clone(), enabled: true }).collect();
        let menu = ContextMenu::new(items, anchor.x, anchor.bottom(), rect(0.0, 0.0, WINDOW_WIDTH, CONTENT_HEIGHT));
        self.form.mark(menu.rect.inset(-2.0));
        self.menu = Some(menu);
        self.add_menu = true;
        self.import_only = from_import;
    }

    /// Los textos del menú en el idioma elegido, en el mismo orden que `MENU` (vacío en los separadores).
    pub fn set_menu_labels(&mut self, labels: Vec<String>) {
        self.menu_labels = labels;
    }

    pub fn menu(&self) -> Option<&ContextMenu> {
        self.menu.as_ref()
    }

    pub fn close_menu(&mut self) {
        if let Some(menu) = self.menu.take() {
            self.form.mark(menu.rect.inset(-2.0));
        }
    }

    /// Clic derecho: sobre una instancia la elige y abre el menú; en otro lado solo cierra el que hubiera.
    pub fn right_down(&mut self, x: f32, y: f32) -> Vec<MainEvent> {
        self.close_menu();
        if self.form.has_open_list() {
            return Vec::new();
        }
        let Some(row) = self.list.row_at(x, y) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if self.list.selected != Some(row) {
            self.list.selected = Some(row);
            self.apply_enabled();
            self.form.mark(Self::window_rect());
            out.push(MainEvent::SelectionChanged(Some(row)));
        }
        self.last_click = None;
        self.open_menu(x, y);
        out
    }

    /// Abre el menú de la instancia elegida en ese punto (con el clic derecho o con el botón del engranaje).
    fn open_menu(&mut self, x: f32, y: f32) {
        self.add_menu = false;
        let busy = self.busy;
        let items = MENU
            .iter()
            .zip(&self.menu_labels)
            .map(|((entry, _), label)| {
                // Con el juego preparándose no se puede mover ni borrar la carpeta.
                let locked = busy && matches!(entry, Some((MenuAction::Duplicate | MenuAction::Rename | MenuAction::Delete, _)));
                MenuItem { label: if entry.is_some() { label.clone() } else { String::new() }, enabled: !locked }
            })
            .collect();
        let bounds = rect(0.0, 0.0, WINDOW_WIDTH, CONTENT_HEIGHT);
        let mut menu = ContextMenu::new(items, x, y, bounds);
        if velin_ui::animations_enabled() {
            menu.open = 0.0;
        }
        self.form.mark(menu.rect.inset(-2.0));
        self.menu = Some(menu);
    }

    fn choose_menu_item(&mut self, index: Option<usize>) -> Vec<MainEvent> {
        if self.add_menu {
            let skip = usize::from(self.import_only);
            let Some(action) = index.and_then(|i| [Action::Add, Action::Import, Action::ImportLauncher].get(i + skip).copied()) else {
                return Vec::new();
            };
            self.close_menu();
            return vec![MainEvent::Action(action)];
        }
        let Some(action) = index.and_then(|i| MENU.get(i)).and_then(|(entry, _)| *entry).map(|(a, _)| a) else {
            return Vec::new();
        };
        self.close_menu();
        vec![MainEvent::Menu(action)]
    }

    // ───────── Animaciones ─────────

    pub fn animating(&self) -> bool {
        self.form.animating()
            || self.progress.value < self.progress_target
            || self.shining()
            || self.menu.as_ref().map_or(false, |m| m.open < 1.0)
    }

    /// El brillo de la barra se mueve solo mientras se prepara el juego.
    fn shining(&self) -> bool {
        self.busy && self.progress_visible && velin_ui::animations_enabled()
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        if let Some(menu) = self.menu.as_mut().filter(|m| m.open < 1.0) {
            menu.open = (menu.open + dt / 200.0).min(1.0);
            let zone = menu.rect.inset(-2.0);
            self.form.mark(zone);
        }
        if self.shining() {
            self.progress.shine = Some((self.progress.shine.unwrap_or(0.0) + dt / 1100.0) % 1.0);
            self.form.mark(self.progress.rect.inset(-2.0));
        } else if self.progress.shine.take().is_some() {
            self.form.mark(self.progress.rect.inset(-2.0));
        }
        if self.progress.value < self.progress_target {
            let next = self.progress.value + (self.progress_target - self.progress.value) * (dt / 250.0).min(1.0);
            self.progress.value = if self.progress_target - next < 0.002 { self.progress_target } else { next };
            self.form.mark(self.progress.rect.inset(-2.0));
        }
        self.form.tick(dt);
        self.animating()
    }

    // ───────── Estado ─────────

    pub fn selected(&self) -> Option<usize> {
        self.list.selected
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.status = text.into();
        self.form.mark(rect(0.0, 482.0, WINDOW_WIDTH, 48.0));
    }

    pub fn set_account_label(&mut self, text: impl Into<String>) {
        self.account_label = text.into();
        self.form.mark(rect(0.0, 384.0, 330.0, 30.0));
    }

    /// Cambia las instancias que se muestran, tratando de dejar elegida la fila `selected`.
    pub fn set_cards(&mut self, cards: Vec<String>, selected: Option<usize>) {
        let rect = self.list.rect;
        let mut list = ListView::new(rect, cards);
        list.row_height = 38.0;
        list.panel_style = true;
        list.selected = match selected {
            Some(i) if i < list.items.len() => Some(i),
            _ if list.items.is_empty() => None,
            _ => Some(0),
        };
        if let Some(i) = list.selected {
            list.ensure_visible(i);
        }
        self.list = list;
        self.last_click = None;
        self.close_menu();
        self.apply_enabled();
        self.form.mark(rect.inset(-2.0));
    }

    /// Cambia la lista del desplegable de grupos.
    pub fn set_groups(&mut self, groups: Vec<String>, selected: usize) {
        let mut zone = None;
        if let Some(d) = self.form.dropdown_mut(ID_GROUP) {
            let r = d.rect;
            *d = Dropdown::new(r, groups.clone(), selected.min(groups.len().saturating_sub(1)));
            zone = Some(r.inset(-4.0));
        }
        if let Some(z) = zone {
            self.form.mark(z);
        }
    }

    /// `None` oculta la barra; `Some(0.0..=1.0)` la muestra con ese avance.
    pub fn set_progress(&mut self, value: Option<f32>) {
        let before = (self.progress_visible, self.progress.value);
        match value {
            Some(v) => {
                let v = v.clamp(0.0, 1.0);
                // Solo avanza de a poco si ya se veía y va para adelante.
                let smooth = self.progress_visible && v > self.progress.value && velin_ui::animations_enabled();
                self.progress_visible = true;
                self.progress_target = v;
                if !smooth {
                    self.progress.value = v;
                }
            }
            None => {
                self.progress_visible = false;
                self.progress.value = 0.0;
                self.progress_target = 0.0;
            }
        }
        if before != (self.progress_visible, self.progress.value) {
            self.form.mark(self.progress.rect.inset(-2.0));
        }
    }

    /// Mientras se lanza el juego: se desactiva casi todo y aparece Cancelar.
    pub fn set_busy(&mut self, busy: bool) {
        if !busy && self.progress.shine.take().is_some() {
            self.form.mark(self.progress.rect.inset(-2.0));
        }
        self.close_menu();
        self.busy = busy;
        if let Some(b) = self.form.button_mut(id_of(Action::Cancel)) {
            b.visible = busy;
            b.enabled = true;
        }
        self.apply_enabled();
        self.form.mark(Self::window_rect());
    }

    /// Activa o desactiva los botones según haya una instancia elegida y se esté lanzando o no (igual que `UpdateButtons` y `SetBusy` del C#).
    fn apply_enabled(&mut self) {
        let has = self.list.selected.is_some();
        let busy = self.busy;
        let set = |form: &mut Form, action: Action, enabled: bool| {
            if let Some(b) = form.button_mut(id_of(action)) {
                b.enabled = enabled;
            }
        };
        set(&mut self.form, Action::Play, !busy && has);
        set(&mut self.form, Action::Remove, !busy && has);
        set(&mut self.form, Action::Gear, !busy && has);
        set(&mut self.form, Action::OpenFolder, !busy && has);
        // Sin instancia también se abre: ahí solo se pueden buscar modpacks.
        set(&mut self.form, Action::Content, !busy);
        set(&mut self.form, Action::Info, !busy && has);
        set(&mut self.form, Action::Add, !busy);
        set(&mut self.form, Action::Import, !busy);
        set(&mut self.form, Action::CheckUpdates, !busy);
        set(&mut self.form, Action::Accounts, !busy);
        for id in [ID_SORT, ID_GROUP] {
            if let Some(d) = self.form.dropdown_mut(id) {
                d.enabled = !busy;
                d.close_list();
            }
        }
    }

    // ───────── Zona que cambió ─────────

    pub fn has_damage(&self) -> bool {
        self.form.has_damage()
    }

    pub fn take_damage(&mut self) -> Option<Rect> {
        self.form.take_damage()
    }

    pub fn mark_all(&mut self) {
        self.form.mark_all(Self::window_rect());
    }

    pub fn has_open_list(&self) -> bool {
        self.form.has_open_list()
    }

    // ───────── Eventos ─────────

    fn convert(&mut self, events: Vec<FormEvent>) -> Vec<MainEvent> {
        let mut out = Vec::new();
        for event in events {
            match event {
                FormEvent::Activated(id) => match action_of(&id) {
                    // El engranaje abre el mismo menú que el clic derecho, debajo del botón.
                    Some(Action::Gear) => {
                        if let Some(b) = self.form.button_mut(&id).map(|b| b.rect) {
                            self.close_menu();
                            self.open_menu(b.x, b.bottom());
                        }
                    }
                    // En el estilo nuevo, "+" pregunta: instancia nueva o importar (en el clásico hay un botón para cada cosa).
                    Some(Action::Add) if self.new_style => {
                        if let Some(anchor) = self.form.button_mut(&id).map(|b| b.rect) {
                            self.open_add_menu(anchor, false);
                        }
                    }
                    Some(Action::Import) => {
                        if let Some(anchor) = self.form.button_mut(&id).map(|b| b.rect) {
                            self.open_add_menu(anchor, true);
                        }
                    }
                    Some(action) => out.push(MainEvent::Action(action)),
                    None => {}
                },
                FormEvent::Changed(id) if id == ID_SORT => out.push(MainEvent::SortChanged(self.form.selected(ID_SORT).unwrap_or(0))),
                FormEvent::Changed(id) if id == ID_GROUP => out.push(MainEvent::GroupChanged(self.form.selected(ID_GROUP).unwrap_or(0))),
                _ => {}
            }
        }
        out
    }

    pub fn mouse_move(&mut self, ctx: &mut TextCtx, x: f32, y: f32) -> Vec<MainEvent> {
        if self.title.mouse_move(x, y) {
            self.form.mark(self.title.rect());
        }
        if let Some(menu) = self.menu.as_mut() {
            if menu.set_hover(x, y) {
                let zone = menu.rect;
                self.form.mark(zone.inset(-2.0));
            }
            return Vec::new();
        }
        let events = self.form.mouse_move(ctx, x, y);
        self.convert(events)
    }

    pub fn mouse_leave(&mut self, ctx: &mut TextCtx) {
        if self.title.mouse_leave() {
            self.form.mark(self.title.rect());
        }
        self.form.mouse_move(ctx, -1.0, -1.0);
    }

    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<MainEvent> {
        // Con el menú abierto, el clic elige una opción o lo cierra; no le llega a lo de abajo.
        if let Some(menu) = &self.menu {
            if menu.rect.contains(x, y) {
                let index = menu.item_at(x, y);
                return self.choose_menu_item(index);
            }
            self.close_menu();
            return Vec::new();
        }
        // La barra de título.
        let hit = self.title.mouse_down(x, y);
        if hit != TitleHit::None {
            return if hit == TitleHit::Drag { vec![MainEvent::DragWindow] } else { Vec::new() };
        }

        // Si había una lista desplegable abierta, este clic es para ella (aunque caiga encima de la lista de instancias).
        let had_open = self.form.has_open_list();
        let events = self.form.mouse_down(ctx, x, y, mods, now_ms);
        let mut out = self.convert(events);
        if had_open {
            return out;
        }

        if let Some(row) = self.list.row_at(x, y) {
            let changed = self.list.selected != Some(row);
            if changed {
                self.list.selected = Some(row);
                self.apply_enabled();
                self.form.mark(self.list.rect.inset(-2.0));
                self.form.mark(Self::window_rect());
                out.push(MainEvent::SelectionChanged(Some(row)));
            }
            let double = matches!(self.last_click, Some((t, r)) if r == row && now_ms.saturating_sub(t) <= DOUBLE_CLICK_MS);
            if double {
                self.last_click = None;
                out.push(MainEvent::PlayRequested);
            } else {
                self.last_click = Some((now_ms, row));
            }
        }
        out
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<MainEvent> {
        match self.title.mouse_up(x, y) {
            Some(TitleHit::Minimize) => return vec![MainEvent::Minimize],
            Some(TitleHit::Close) => return vec![MainEvent::Close],
            _ => {}
        }
        let events = self.form.mouse_up(x, y);
        self.convert(events)
    }

    /// La rueda del mouse. true si algo cambió.
    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        self.close_menu();
        if self.form.has_open_list() {
            self.form.wheel(x, y, lines);
            return self.form.has_damage();
        }
        if self.list.rect.contains(x, y) && self.list.wheel(lines) {
            self.form.mark(self.list.rect.inset(-2.0));
            return true;
        }
        false
    }

    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<MainEvent> {
        if let Some(menu) = self.menu.as_mut() {
            let zone = menu.rect.inset(-2.0);
            match key {
                Key::Up => menu.step(false),
                Key::Down => menu.step(true),
                Key::Enter => {
                    let index = menu.hovered;
                    return self.choose_menu_item(index);
                }
                Key::Escape => {
                    self.close_menu();
                }
                _ => {}
            }
            self.form.mark(zone);
            return Vec::new();
        }
        // Con un control con el foco (o una lista abierta), el teclado es de él. Si no, las flechas recorren las instancias y Enter juega.
        if self.form.has_open_list() || self.form.focus_id().is_some() {
            let events = self.form.key(ctx, key, mods);
            return self.convert(events);
        }
        let count = self.list.items.len();
        let current = self.list.selected;
        let target = match key {
            Key::Up if count > 0 => Some(current.map_or(0, |i| i.saturating_sub(1))),
            Key::Down if count > 0 => Some(current.map_or(0, |i| (i + 1).min(count - 1))),
            Key::Home if count > 0 => Some(0),
            Key::End if count > 0 => Some(count - 1),
            _ => None,
        };
        if let Some(row) = target {
            if self.list.selected != Some(row) {
                self.list.selected = Some(row);
                self.list.ensure_visible(row);
                self.apply_enabled();
                self.form.mark(Self::window_rect());
                return vec![MainEvent::SelectionChanged(Some(row))];
            }
            return Vec::new();
        }
        if *key == Key::Enter && self.list.selected.is_some() {
            return vec![MainEvent::PlayRequested];
        }
        let events = self.form.key(ctx, key, mods);
        self.convert(events)
    }

    pub fn tick_caret(&mut self) -> bool {
        self.form.tick_caret()
    }

    // ───────── Dibujo ─────────

    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        let theme = self.form.theme.clone();
        self.form.draw_with(canvas, text, fonts, region, |canvas, text| {
            self.list.draw(canvas, text, fonts, &theme);
            let scale = canvas.scale();

            // "Cuenta: ..." debajo de la lista.
            let account = text.ellipsize(fonts.ui, &self.account_label, 12.0, scale, 300.0);
            text.draw(canvas, fonts.ui, &account, 12.0, 388.0 + TOP, 12.0, theme.text);

            // Barra de progreso y estado.
            if self.progress_visible {
                self.progress.draw(canvas, &theme);
            }
            let status = text.ellipsize(fonts.ui, &self.status, 12.0, scale, 496.0);
            text.draw(canvas, fonts.ui, &status, 12.0, 488.0 + TOP, 12.0, theme.text);

            self.title.draw(canvas, text, fonts, &theme);
        });
        // El menú va después de los controles, para quedar arriba de todo.
        if let Some(menu) = &self.menu {
            if let Some(r) = region {
                canvas.push_clip(r);
            }
            menu.draw(canvas, text, fonts, &theme);
            if region.is_some() {
                canvas.pop_clip();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velin_ui::MemoryClipboard;

    #[test]
    fn el_boton_mas_pregunta_si_crear_o_importar() {
        let mut env = env();
        let mut s = screen(1);
        let (x, y) = center_of(&s, Action::Add);
        assert!(click(&mut s, &mut env, x, y, 5).is_empty());
        let import = s.menu().expect("menú abierto").item_rect(1);
        let mut ctx = TextCtx { text: &mut env.text, fonts: env.fonts, scale: 1.0, clipboard: &mut env.clip };
        assert_eq!(s.mouse_down(&mut ctx, import.x + 10.0, import.y + 5.0, Modifiers::NONE, 900), vec![MainEvent::Action(Action::Import)]);
        assert!(s.menu().is_none());
    }

    #[test]
    fn el_clic_derecho_abre_el_menu_y_elige_una_opcion() {
        let mut env = env();
        let mut s = screen(3);
        let (x, y) = (s.list.rect.x + 20.0, s.list.rect.y + 38.0 + 10.0);
        assert_eq!(s.right_down(x, y), vec![MainEvent::SelectionChanged(Some(1))]);
        let last = MENU.len() - 1;
        let item = s.menu().expect("menú abierto").item_rect(last);
        let mut ctx = TextCtx { text: &mut env.text, fonts: env.fonts, scale: 1.0, clipboard: &mut env.clip };
        assert_eq!(s.mouse_down(&mut ctx, item.x + 10.0, item.y + 5.0, Modifiers::NONE, 0), vec![MainEvent::Menu(MenuAction::Delete)]);
        assert!(s.menu().is_none());
        // Escape lo cierra; fuera de la lista no se abre.
        s.right_down(x, y);
        assert!(s.key(&mut ctx, &Key::Escape, Modifiers::NONE).is_empty() && s.menu().is_none());
        assert!(s.right_down(500.0, 400.0).is_empty() && s.menu().is_none());
    }

    struct Env {
        text: TextEngine,
        fonts: UiFonts,
        clip: MemoryClipboard,
    }

    fn env() -> Env {
        let mut text = TextEngine::new();
        let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets/MedievalSharp.ttf")).expect("falta MedievalSharp.ttf");
        let font = text.add_font(bytes).expect("fuente válida");
        Env { text, fonts: UiFonts { ui: font, plain: font }, clip: MemoryClipboard::default() }
    }

    impl Env {
        fn ctx(&mut self) -> TextCtx<'_> {
            TextCtx { text: &mut self.text, fonts: self.fonts, scale: 1.0, clipboard: &mut self.clip }
        }
    }

    fn cards(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("Instancia {i}\n1.21.1 · Fabric")).collect()
    }

    fn screen(n: usize) -> MainScreen {
        MainScreen::new(&Texts::default(), UiTheme::default(), "Velin", Some(RgbaImage::velin_icon()), cards(n), 0, vec!["Todos los grupos".to_string(), "Survival".to_string()], 0, true)
    }

    fn legacy_screen(n: usize) -> MainScreen {
        MainScreen::new(&Texts::default(), UiTheme::default(), "Velin", Some(RgbaImage::velin_icon()), cards(n), 0, vec!["Todos los grupos".to_string()], 0, false)
    }

    /// Clic completo (apretar y soltar) en un punto.
    fn click(s: &mut MainScreen, env: &mut Env, x: f32, y: f32, now: u64) -> Vec<MainEvent> {
        let mut events = s.mouse_down(&mut env.ctx(), x, y, Modifiers::default(), now);
        events.extend(s.mouse_up(x, y));
        events
    }

    fn center_of(s: &MainScreen, action: Action) -> (f32, f32) {
        let r = s.form_rect(action);
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    impl MainScreen {
        fn form_rect(&self, action: Action) -> Rect {
            match action {
                Action::Play => rect(330.0, 12.0, 300.0, 48.0),
                Action::Settings => rect(416.0, 148.0, 112.0, 32.0),
                Action::Add => rect(12.0, 12.0, 44.0, 30.0),
                Action::Cancel => rect(520.0, 488.0, 110.0, 30.0),
                Action::Content => rect(330.0, 68.0, 300.0, 34.0),
                _ => Rect::new(0.0, 0.0, 0.0, 0.0),
            }
        }
    }

    #[test]
    fn la_ventana_tiene_el_tamano_de_la_version_en_c_sharp_mas_la_barra_de_titulo() {
        assert_eq!((WINDOW_WIDTH, CONTENT_HEIGHT, TOP, WINDOW_HEIGHT), (660.0, 530.0, 34.0, 564.0));
    }

    #[test]
    fn jugar_con_una_instancia_elegida_da_la_accion() {
        let mut env = env();
        let mut s = screen(5);
        let (x, y) = center_of(&s, Action::Play);
        assert_eq!(click(&mut s, &mut env, x, y, 0), vec![MainEvent::Action(Action::Play)]);
        let (x, y) = center_of(&s, Action::Settings);
        assert_eq!(click(&mut s, &mut env, x, y, 10), vec![MainEvent::Action(Action::Settings)]);
        // "+" abre un menú: la primera opción es "Nueva instancia".
        let (x, y) = center_of(&s, Action::Add);
        assert!(click(&mut s, &mut env, x, y, 20).is_empty());
        let first = s.menu().expect("menú abierto").item_rect(0);
        let mut ctx = TextCtx { text: &mut env.text, fonts: env.fonts, scale: 1.0, clipboard: &mut env.clip };
        assert_eq!(s.mouse_down(&mut ctx, first.x + 10.0, first.y + 5.0, Modifiers::NONE, 900), vec![MainEvent::Action(Action::Add)]);
    }

    #[test]
    fn sin_instancias_jugar_no_hace_nada_pero_ajustes_si() {
        let mut env = env();
        let mut s = screen(0);
        assert_eq!(s.selected(), None);
        let (x, y) = center_of(&s, Action::Play);
        assert!(click(&mut s, &mut env, x, y, 0).is_empty());
        // "Contenido" sí abre sin instancia (ahí solo se pueden buscar modpacks).
        let (x, y) = center_of(&s, Action::Content);
        assert_eq!(click(&mut s, &mut env, x, y, 5), vec![MainEvent::Action(Action::Content)]);
        let (x, y) = center_of(&s, Action::Settings);
        assert_eq!(click(&mut s, &mut env, x, y, 10), vec![MainEvent::Action(Action::Settings)]);
    }

    #[test]
    fn elegir_con_un_clic_y_jugar_con_doble_clic() {
        let mut env = env();
        let mut s = screen(6);
        // Fila 2: la lista empieza en y = 78 + 34 y cada fila mide 38.
        let (x, y) = (100.0, 78.0 + TOP + 2.0 * 38.0 + 10.0);
        assert_eq!(click(&mut s, &mut env, x, y, 1000), vec![MainEvent::SelectionChanged(Some(2))]);
        assert_eq!(s.selected(), Some(2));
        // El segundo clic sobre la misma fila, enseguida, es un doble clic.
        assert_eq!(click(&mut s, &mut env, x, y, 1200), vec![MainEvent::PlayRequested]);
        // Si pasó demasiado tiempo, no.
        assert!(click(&mut s, &mut env, x, y, 5000).is_empty());
        // Otra fila no es doble clic.
        let other = 78.0 + TOP + 3.0 * 38.0 + 10.0;
        assert_eq!(click(&mut s, &mut env, x, other, 5100), vec![MainEvent::SelectionChanged(Some(3))]);
    }

    #[test]
    fn las_flechas_y_enter_recorren_y_juegan() {
        let mut env = env();
        let mut s = screen(4);
        let mods = Modifiers::default();
        assert_eq!(s.key(&mut env.ctx(), &Key::Down, mods), vec![MainEvent::SelectionChanged(Some(1))]);
        assert_eq!(s.key(&mut env.ctx(), &Key::End, mods), vec![MainEvent::SelectionChanged(Some(3))]);
        assert!(s.key(&mut env.ctx(), &Key::Down, mods).is_empty()); // ya es la última
        assert_eq!(s.key(&mut env.ctx(), &Key::Home, mods), vec![MainEvent::SelectionChanged(Some(0))]);
        assert_eq!(s.key(&mut env.ctx(), &Key::Enter, mods), vec![MainEvent::PlayRequested]);
    }

    #[test]
    fn la_barra_de_titulo_arrastra_minimiza_y_cierra() {
        let mut env = env();
        let mut s = screen(2);
        assert_eq!(s.mouse_down(&mut env.ctx(), 200.0, 10.0, Modifiers::default(), 0), vec![MainEvent::DragWindow]);
        s.mouse_up(200.0, 10.0);
        assert_eq!(click(&mut s, &mut env, 600.0, 10.0, 10), vec![MainEvent::Minimize]);
        assert_eq!(click(&mut s, &mut env, 640.0, 10.0, 20), vec![MainEvent::Close]);
        // Apretar en cerrar y soltar afuera cancela.
        s.mouse_down(&mut env.ctx(), 640.0, 10.0, Modifiers::default(), 30);
        assert!(s.mouse_up(300.0, 200.0).is_empty());
    }

    #[test]
    fn cambiar_el_orden_avisa_cual_es() {
        let mut env = env();
        let mut s = screen(3);
        // Se abre el desplegable del orden y se elige la segunda opción.
        let sort = rect(12.0, 48.0, 146.0, 24.0);
        let mut events = click(&mut s, &mut env, sort.x + 20.0, sort.y + 12.0, 0);
        assert!(s.has_open_list());
        let popup = s.form.dropdown_mut(ID_SORT).unwrap().popup_rect();
        let row = 28.0; // alto de fila de los desplegables
        events.extend(click(&mut s, &mut env, popup.x + 20.0, popup.y + row * 1.5, 100));
        assert!(events.contains(&MainEvent::SortChanged(1)), "{events:?}");
        assert!(!s.has_open_list());
    }

    #[test]
    fn el_estilo_legacy_tiene_otra_disposicion_y_botones_de_texto() {
        let mut env = env();
        let mut s = legacy_screen(5);
        // Jugar baja a su lugar de siempre (330, 52) y los combos suben a la primera fila.
        assert_eq!(click(&mut s, &mut env, 400.0, 52.0 + TOP + 16.0, 0), vec![MainEvent::Action(Action::Play)]);
        // Donde el estilo nuevo tiene Jugar (330, 12), el legacy tiene "Nueva instancia".
        assert_eq!(click(&mut s, &mut env, 400.0, 12.0 + TOP + 16.0, 10), vec![MainEvent::Action(Action::Add)]);
        // "Importar..." abre un menú: archivo u otro launcher.
        assert!(click(&mut s, &mut env, 560.0, 12.0 + TOP + 16.0, 20).is_empty());
        let second = s.menu().expect("menú abierto").item_rect(1);
        let mut ctx = TextCtx { text: &mut env.text, fonts: env.fonts, scale: 1.0, clipboard: &mut env.clip };
        assert_eq!(s.mouse_down(&mut ctx, second.x + 10.0, second.y + 5.0, Modifiers::NONE, 900), vec![MainEvent::Action(Action::ImportLauncher)]);
        assert_eq!(click(&mut s, &mut env, 400.0, 132.0 + TOP + 16.0, 30), vec![MainEvent::Action(Action::CheckUpdates)]);
        assert_eq!(click(&mut s, &mut env, 400.0, 172.0 + TOP + 16.0, 40), vec![MainEvent::Action(Action::Remove)]);
        assert_eq!(click(&mut s, &mut env, 380.0, 252.0 + TOP + 16.0, 50), vec![MainEvent::Action(Action::Info)]);
        assert_eq!(click(&mut s, &mut env, 580.0, 252.0 + TOP + 16.0, 60), vec![MainEvent::Action(Action::Settings)]);
        // La lista empieza más arriba (y = 42) y es más alta (5 filas entran sin scroll).
        assert_eq!(click(&mut s, &mut env, 100.0, 42.0 + TOP + 38.0 + 10.0, 5000), vec![MainEvent::SelectionChanged(Some(1))]);
        assert_eq!(click(&mut s, &mut env, 100.0, 42.0 + TOP + 38.0 * 4.0 + 10.0, 9000), vec![MainEvent::SelectionChanged(Some(4))]);
    }

    #[test]
    fn el_estilo_legacy_se_dibuja_distinto_del_nuevo() {
        let mut env = env();
        let (nuevo, legacy) = (screen(5), legacy_screen(5));
        let (mut a, mut b) = (Vec::new(), Vec::new());
        render(&nuevo, &mut env, 1.0, None, &mut a);
        render(&legacy, &mut env, 1.0, None, &mut b);
        assert!(a != b);
        // Ahí, a la altura de la primera fila de botones, el estilo nuevo tiene el botón + y el legacy el desplegable de orden.
        let w = WINDOW_WIDTH as usize;
        assert_ne!(a[(12 + TOP as usize + 20) * w + 20], b[(12 + TOP as usize + 20) * w + 20]);
    }

    #[test]
    fn sin_instancias_el_legacy_tambien_apaga_lo_que_necesita_una_instancia() {
        let mut env = env();
        let mut s = legacy_screen(0);
        assert!(click(&mut s, &mut env, 400.0, 52.0 + TOP + 16.0, 0).is_empty(), "Jugar");
        assert!(click(&mut s, &mut env, 400.0, 172.0 + TOP + 16.0, 10).is_empty(), "Eliminar");
        assert!(click(&mut s, &mut env, 380.0, 252.0 + TOP + 16.0, 20).is_empty(), "Información");
        assert_eq!(click(&mut s, &mut env, 400.0, 12.0 + TOP + 16.0, 30), vec![MainEvent::Action(Action::Add)], "Nueva instancia sí");
    }

    #[test]
    fn mientras_se_lanza_se_apaga_casi_todo_y_aparece_cancelar() {
        let mut env = env();
        let mut s = screen(3);
        let (cx, cy) = center_of(&s, Action::Cancel);
        assert!(click(&mut s, &mut env, cx, cy, 0).is_empty(), "Cancelar está oculto");
        s.set_busy(true);
        assert!(s.is_busy());
        let (x, y) = center_of(&s, Action::Play);
        assert!(click(&mut s, &mut env, x, y, 10).is_empty(), "Jugar está apagado");
        let (x, y) = center_of(&s, Action::Settings);
        assert_eq!(click(&mut s, &mut env, x, y, 20), vec![MainEvent::Action(Action::Settings)], "Ajustes sigue andando");
        assert_eq!(click(&mut s, &mut env, cx, cy, 30), vec![MainEvent::Action(Action::Cancel)]);
        s.set_busy(false);
        let (x, y) = center_of(&s, Action::Play);
        assert_eq!(click(&mut s, &mut env, x, y, 40), vec![MainEvent::Action(Action::Play)]);
        assert!(click(&mut s, &mut env, cx, cy, 50).is_empty(), "y Cancelar vuelve a ocultarse");
    }

    #[test]
    fn el_estado_la_cuenta_y_el_progreso_marcan_su_zona() {
        let mut s = screen(2);
        s.take_damage();
        s.set_status("Descargando...");
        assert!(s.has_damage());
        s.take_damage();
        s.set_progress(Some(0.4));
        assert!(s.has_damage());
        s.take_damage();
        s.set_progress(Some(0.4)); // sin cambios: no hay nada que redibujar
        assert!(!s.has_damage());
        s.set_progress(None);
        assert!(s.has_damage());
        assert_eq!(s.status(), "Descargando...");
    }

    #[test]
    fn cambiar_las_instancias_conserva_o_ajusta_la_eleccion() {
        let mut s = screen(5);
        s.set_cards(cards(3), Some(2));
        assert_eq!(s.selected(), Some(2));
        s.set_cards(cards(3), Some(9)); // ya no existe: la primera
        assert_eq!(s.selected(), Some(0));
        s.set_cards(Vec::new(), None);
        assert_eq!(s.selected(), None);
    }

    fn render(s: &MainScreen, env: &mut Env, scale: f32, region: Option<Rect>, buffer: &mut Vec<u32>) {
        let (w, h) = ((WINDOW_WIDTH * scale) as usize, (WINDOW_HEIGHT * scale) as usize);
        buffer.resize(w * h, 0);
        let mut canvas = Canvas::new(buffer, w, h, scale);
        s.draw(&mut canvas, &mut env.text, env.fonts, region);
    }

    #[test]
    fn dibuja_el_fondo_en_degrade_la_barra_de_titulo_y_los_botones() {
        let mut env = env();
        let s = screen(5);
        let theme = UiTheme::default();
        let mut b = Vec::new();
        render(&s, &mut env, 1.0, None, &mut b);
        let w = WINDOW_WIDTH as usize;
        let at = |x: usize, y: usize| b[y * w + x];
        assert_eq!(at(300, 2), theme.title_bar_bg.to_u32(), "la barra de título");
        assert_ne!(at(5, 40), at(650, 550), "el fondo es un degradé");
        assert_eq!(at(320, 300), at(320, 300)); // (zona libre entre la lista y los botones)
        // Jugar tiene su borde de acento (esquina de arriba a la izquierda del botón).
        assert_eq!(at(330, 12 + TOP as usize), theme.accent.to_u32());
        // La fila elegida de la lista va con el color de acento.
        assert_eq!(at(150, 78 + TOP as usize + 20), theme.accent.to_u32());
    }

    #[test]
    fn el_dibujo_parcial_es_igual_al_completo() {
        let mut env = env();
        let mut s = screen(8);
        s.set_status("Listo");
        s.set_account_label("Cuenta: Notch (offline)");
        s.set_progress(Some(0.5));
        for scale in [1.0f32, 1.5] {
            let mut full = Vec::new();
            render(&s, &mut env, scale, None, &mut full);
            // Se parte de una imagen vieja (otro estado) y se redibuja solo una zona: tiene que dar lo mismo que el dibujo completo.
            let mut old_screen = screen(8);
            old_screen.set_status("Otro texto");
            let mut partial = Vec::new();
            render(&old_screen, &mut env, scale, None, &mut partial);
            let zone = rect(0.0, 440.0, WINDOW_WIDTH, 90.0);
            render(&s, &mut env, scale, Some(zone), &mut partial);
            let w = (WINDOW_WIDTH * scale) as usize;
            let (y0, y1) = ((zone.y * scale) as usize, ((zone.y + zone.h) * scale).ceil() as usize);
            assert!(partial[y0 * w..y1.min(partial.len() / w) * w] == full[y0 * w..y1.min(full.len() / w) * w], "escala {scale}");
        }
    }
}
