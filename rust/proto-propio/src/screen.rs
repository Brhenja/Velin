use velin_ui::{Button, ButtonStyle, Canvas, ListView, Rect, TextEngine, UiFonts, UiTheme};

pub const WINDOW_WIDTH: f32 = 660.0;
pub const WINDOW_HEIGHT: f32 = 530.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    Mods,
    Modpacks,
    Content,
    OpenFolder,
    Vault,
    Settings,
    Accounts,
}

/// Los textos de los botones (salen del idioma elegido).
#[derive(Clone, Debug)]
pub struct Texts {
    pub play: String,
    pub mods: String,
    pub modpacks: String,
    pub content: String,
    pub open_folder: String,
    pub vault: String,
    pub settings: String,
    pub accounts: String,
}

impl Default for Texts {
    fn default() -> Self {
        Texts {
            play: "Jugar".into(),
            mods: "Mods".into(),
            modpacks: "Modpacks".into(),
            content: "Contenido".into(),
            open_folder: "Abrir carpeta de la instancia".into(),
            vault: "Vault".into(),
            settings: "Ajustes".into(),
            accounts: "Cuentas".into(),
        }
    }
}

pub struct MainScreen {
    pub theme: UiTheme,
    pub list: ListView,
    pub status: String,
    buttons: Vec<(Action, Button)>,
    pressed: Option<usize>,
    /// Zona de la ventana que cambió desde el último dibujo (para redibujar solo eso).
    damage: Option<Rect>,
}

/// La barra de estado de abajo.
const STATUS_RECT: Rect = Rect::new(0.0, 486.0, WINDOW_WIDTH, WINDOW_HEIGHT - 486.0);

impl MainScreen {
    /// La misma disposición que el estilo "Velin New" de la versión en C#: lista a la izquierda, botones a la derecha.
    pub fn new(texts: &Texts, theme: UiTheme, instances: Vec<String>, status: String) -> MainScreen {
        let list = ListView::new(Rect::new(12.0, 12.0, 300.0, 470.0), instances);
        let b = |action: Action, x: f32, y: f32, w: f32, h: f32, label: &str, style: ButtonStyle| (action, Button::new(Rect::new(x, y, w, h), label, style));
        let buttons = vec![
            b(Action::Play, 330.0, 12.0, 300.0, 48.0, &texts.play, ButtonStyle::Primary),
            b(Action::Mods, 330.0, 68.0, 147.0, 34.0, &texts.mods, ButtonStyle::Normal),
            b(Action::Modpacks, 483.0, 68.0, 147.0, 34.0, &texts.modpacks, ButtonStyle::Normal),
            b(Action::Content, 330.0, 108.0, 300.0, 34.0, &texts.content, ButtonStyle::Normal),
            b(Action::OpenFolder, 330.0, 148.0, 300.0, 32.0, &texts.open_folder, ButtonStyle::Normal),
            b(Action::Vault, 330.0, 188.0, 80.0, 32.0, &texts.vault, ButtonStyle::Normal),
            b(Action::Settings, 416.0, 188.0, 112.0, 32.0, &texts.settings, ButtonStyle::Normal),
            b(Action::Accounts, 534.0, 188.0, 96.0, 32.0, &texts.accounts, ButtonStyle::Normal),
        ];
        MainScreen { theme, list, status, buttons, pressed: None, damage: None }
    }

    // Anota que esta zona cambió (se juntan en un solo rectángulo).
    fn mark(&mut self, rect: Rect) {
        self.damage = Some(match self.damage {
            Some(d) => d.union(&rect),
            None => rect,
        });
    }

    /// La zona que cambió desde la última vez, y la deja en blanco. None si no cambió nada.
    pub fn take_damage(&mut self) -> Option<Rect> {
        self.damage.take()
    }

    pub fn has_damage(&self) -> bool {
        self.damage.is_some()
    }

    /// Cambia el texto de la barra de abajo.
    pub fn set_status(&mut self, status: String) {
        if self.status != status {
            self.status = status;
            self.mark(STATUS_RECT);
        }
    }

    pub fn label_of(&self, action: Action) -> &str {
        self.buttons.iter().find(|(a, _)| *a == action).map(|(_, b)| b.label.as_str()).unwrap_or("")
    }

    fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        self.buttons.iter().position(|(_, b)| b.enabled && b.rect.contains(x, y))
    }

    /// El mouse se movió. true si hay que volver a dibujar.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let mut changed: Vec<Rect> = Vec::new();
        let over = self.button_at(x, y);
        for (i, (_, button)) in self.buttons.iter_mut().enumerate() {
            let hovered = over == Some(i);
            if button.hovered != hovered {
                button.hovered = hovered;
                changed.push(button.rect);
            }
        }
        let list_changed = self.list.set_hover(x, y);
        if list_changed {
            changed.push(self.list.rect);
        }
        let any = !changed.is_empty();
        for rect in changed {
            self.mark(rect);
        }
        any
    }

    pub fn mouse_leave(&mut self) -> bool {
        let mut changed: Vec<Rect> = Vec::new();
        for (_, button) in self.buttons.iter_mut() {
            if button.hovered || button.pressed {
                button.hovered = false;
                button.pressed = false;
                changed.push(button.rect);
            }
        }
        self.pressed = None;
        if self.list.clear_hover() {
            changed.push(self.list.rect);
        }
        let any = !changed.is_empty();
        for rect in changed {
            self.mark(rect);
        }
        any
    }

    /// Se apretó el botón izquierdo.
    pub fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        if let Some(i) = self.button_at(x, y) {
            self.buttons[i].1.pressed = true;
            self.pressed = Some(i);
            let rect = self.buttons[i].1.rect;
            self.mark(rect);
            return true;
        }
        if let Some(row) = self.list.row_at(x, y) {
            let changed = self.list.selected != Some(row);
            self.list.selected = Some(row);
            if changed {
                let rect = self.list.rect;
                self.mark(rect);
            }
            return changed;
        }
        false
    }

    /// Se soltó el botón izquierdo. Devuelve si hay que volver a dibujar y, si fue un clic completo en un botón, su acción.
    pub fn mouse_up(&mut self, x: f32, y: f32) -> (bool, Option<Action>) {
        let Some(i) = self.pressed.take() else {
            return (false, None);
        };
        self.buttons[i].1.pressed = false;
        let rect = self.buttons[i].1.rect;
        self.mark(rect);
        let action = if rect.contains(x, y) { Some(self.buttons[i].0) } else { None };
        (true, action)
    }

    /// Rueda del mouse: mueve la lista solo si el mouse está encima.
    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        if self.list.rect.contains(x, y) {
            let moved = self.list.wheel(lines);
            let hover_changed = self.list.set_hover(x, y);
            if moved || hover_changed {
                let rect = self.list.rect;
                self.mark(rect);
            }
            moved | hover_changed
        } else {
            false
        }
    }

    /// Dibuja la pantalla. Con `region` se redibuja solo esa zona (el resto del búfer se deja como estaba, así que solo sirve si
    /// el búfer ya tenía el dibujo anterior); con `None`, todo.
    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        match region {
            Some(r) => {
                canvas.push_clip(r);
                canvas.fill_clip(self.theme.bg);
            }
            None => canvas.clear(self.theme.bg),
        }
        self.list.draw(canvas, text, fonts, &self.theme);
        for (action, button) in &self.buttons {
            let size = if *action == Action::Play { 17.0 } else { 14.0 };
            button.draw(canvas, text, fonts, &self.theme, size);
        }

        let scale = canvas.scale();
        let status = text.ellipsize(fonts.plain, &self.status, 11.5, scale, WINDOW_WIDTH - 24.0);
        text.draw(canvas, fonts.plain, &status, 12.0, 496.0, 11.5, self.theme.text);

        if region.is_some() {
            canvas.pop_clip();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> MainScreen {
        let items: Vec<String> = (0..20).map(|i| format!("Instancia {i}\n1.21.1 · Fabric")).collect();
        MainScreen::new(&Texts::default(), UiTheme::default(), items, "listo".into())
    }

    fn center(r: Rect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    #[test]
    fn ningun_boton_se_sale_de_la_ventana_ni_se_pisa_con_otro() {
        let s = screen();
        for (i, (_, a)) in s.buttons.iter().enumerate() {
            assert!(a.rect.x >= 0.0 && a.rect.y >= 0.0 && a.rect.right() <= WINDOW_WIDTH && a.rect.bottom() <= WINDOW_HEIGHT, "el botón {i} se sale");
            assert!(a.rect.x >= s.list.rect.right(), "el botón {i} pisa la lista");
            for (j, (_, b)) in s.buttons.iter().enumerate().skip(i + 1) {
                let separados = a.rect.right() <= b.rect.x || b.rect.right() <= a.rect.x || a.rect.bottom() <= b.rect.y || b.rect.bottom() <= a.rect.y;
                assert!(separados, "los botones {i} y {j} se pisan");
            }
        }
    }

    #[test]
    fn un_clic_completo_en_un_boton_da_su_accion() {
        let mut s = screen();
        let (x, y) = center(s.buttons[0].1.rect);
        assert!(s.mouse_down(x, y));
        assert!(s.buttons[0].1.pressed);
        let (redraw, action) = s.mouse_up(x, y);
        assert!(redraw);
        assert_eq!(action, Some(Action::Play));
        assert!(!s.buttons[0].1.pressed);
        assert_eq!(s.label_of(Action::Play), "Jugar");
    }

    #[test]
    fn soltar_afuera_cancela_el_clic() {
        let mut s = screen();
        let (x, y) = center(s.buttons[3].1.rect);
        s.mouse_down(x, y);
        let (redraw, action) = s.mouse_up(5.0, 5.0);
        assert!(redraw);
        assert_eq!(action, None);
        // Soltar sin haber apretado un botón no hace nada.
        assert_eq!(s.mouse_up(x, y), (false, None));
    }

    #[test]
    fn el_hover_resalta_un_solo_boton() {
        let mut s = screen();
        let (x, y) = center(s.buttons[1].1.rect);
        assert!(s.mouse_move(x, y));
        assert_eq!(s.buttons.iter().filter(|(_, b)| b.hovered).count(), 1);
        assert!(s.buttons[1].1.hovered);
        assert!(!s.mouse_move(x + 1.0, y)); // sigue en el mismo botón: nada que redibujar
        assert!(s.mouse_leave());
        assert_eq!(s.buttons.iter().filter(|(_, b)| b.hovered).count(), 0);
        assert!(!s.mouse_leave());
    }

    #[test]
    fn el_clic_en_la_lista_elige_la_fila_y_la_rueda_la_mueve() {
        let mut s = screen();
        assert_eq!(s.list.selected, Some(0));
        let y = s.list.rect.y + 46.0 * 2.0 + 10.0;
        assert!(s.mouse_down(30.0, y));
        assert_eq!(s.list.selected, Some(2));
        assert!(!s.mouse_down(30.0, y)); // misma fila: no cambia nada

        // La rueda solo mueve la lista si el mouse está encima de ella.
        assert!(!s.wheel(400.0, 300.0, -1.0));
        assert!(s.wheel(30.0, 100.0, -1.0));
        assert_eq!(s.list.scroll, 46.0);
    }

    #[test]
    fn dibuja_la_pantalla_completa() {
        let mut text = TextEngine::new();
        let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets/MedievalSharp.ttf")).unwrap();
        let font = text.add_font(bytes).unwrap();
        let fonts = UiFonts { ui: font, plain: font };

        let s = screen();
        let mut buffer = vec![0u32; 660 * 530];
        let mut canvas = Canvas::new(&mut buffer, 660, 530, 1.0);
        s.draw(&mut canvas, &mut text, fonts, None);

        // Hay fondo, lista y botones: se ven al menos tres colores distintos en puntos clave.
        let fondo = canvas.pixel(2, 2);
        let lista = canvas.pixel(300, 30);
        let boton = canvas.pixel(340, 40);
        assert_eq!(fondo, s.theme.bg.to_u32());
        assert_eq!(lista, s.theme.accent.to_u32()); // la fila 0 está elegida
        assert_ne!(boton, fondo);
        assert_ne!(canvas.pixel(340, 120), fondo); // botón "Contenido"
    }

    fn render(s: &MainScreen, text: &mut TextEngine, fonts: UiFonts, buffer: &mut Vec<u32>, scale: f32, region: Option<Rect>) {
        let (w, h) = ((WINDOW_WIDTH * scale) as usize, (WINDOW_HEIGHT * scale) as usize);
        buffer.resize(w * h, 0);
        let mut canvas = Canvas::new(buffer, w, h, scale);
        s.draw(&mut canvas, text, fonts, region);
    }

    /// Redibujar solo lo que cambió tiene que dejar EXACTAMENTE la misma imagen que redibujar todo.
    #[test]
    fn el_dibujo_parcial_es_igual_al_completo() {
        let mut text = TextEngine::new();
        let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Velin/Assets/MedievalSharp.ttf")).unwrap();
        let font = text.add_font(bytes).unwrap();
        let fonts = UiFonts { ui: font, plain: font };

        for scale in [1.0f32, 1.5] {
            let mut s = screen();
            let mut a: Vec<u32> = Vec::new();
            render(&s, &mut text, fonts, &mut a, scale, None);
            s.take_damage();

            // Una serie de cambios: hover, clic, rueda, estado, y de nuevo hover.
            let (bx, by) = center(s.buttons[1].1.rect);
            let (lx, ly) = (60.0, 200.0);
            let pasos: Vec<Box<dyn Fn(&mut MainScreen)>> = vec![
                Box::new(move |s: &mut MainScreen| { s.mouse_move(bx, by); }),
                Box::new(move |s: &mut MainScreen| { s.mouse_down(bx, by); }),
                Box::new(move |s: &mut MainScreen| { s.mouse_up(bx, by); }),
                Box::new(move |s: &mut MainScreen| { s.mouse_move(lx, ly); }),
                Box::new(move |s: &mut MainScreen| { s.mouse_down(lx, ly); }),
                Box::new(move |s: &mut MainScreen| { s.wheel(lx, ly, -3.0); }),
                Box::new(|s: &mut MainScreen| s.set_status("Botón: Mods".to_string())),
                Box::new(move |s: &mut MainScreen| { s.mouse_leave(); }),
            ];
            for (n, paso) in pasos.iter().enumerate() {
                paso(&mut s);
                let damage = s.take_damage();
                let mut parcial = a.clone();
                render(&s, &mut text, fonts, &mut parcial, scale, damage);
                let mut completo: Vec<u32> = Vec::new();
                render(&s, &mut text, fonts, &mut completo, scale, None);
                assert!(parcial == completo, "escala {scale}: el paso {n} deja una imagen distinta al dibujo completo");
                a = parcial;
            }
        }
    }

    #[test]
    fn la_zona_que_cambio_se_junta_en_un_solo_rectangulo() {
        let mut s = screen();
        assert!(!s.has_damage());
        let (x, y) = center(s.buttons[1].1.rect);
        assert!(s.mouse_move(x, y));
        let uno = s.take_damage().unwrap();
        assert_eq!(uno, s.buttons[1].1.rect);
        assert!(s.take_damage().is_none());

        s.mouse_move(x, y); // sin cambios: no hay nada que redibujar
        assert!(!s.has_damage());
        s.mouse_move(100.0, 100.0); // sale del botón y entra en la lista: se juntan los dos rectángulos
        let junto = s.take_damage().unwrap();
        assert!(junto.contains(x, y) && junto.contains(100.0, 100.0));
        s.set_status("x".to_string());
        assert!(s.has_damage());
    }
}
