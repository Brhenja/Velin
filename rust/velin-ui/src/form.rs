use crate::canvas::{Canvas, Rect};
use crate::controls::{Checkbox, Dropdown, DropdownHit};
use crate::input::{Key, KeyResult, Modifiers};
use crate::text::TextEngine;
use crate::textbox::{TextBox, TextCtx};
use crate::widgets::{Button, UiFonts, UiTheme};

/// Un texto fijo (el título de un campo, una ayuda...).
#[derive(Clone, Debug)]
pub struct Label {
    pub rect: Rect,
    pub text: String,
    /// true = más apagado (una ayuda).
    pub muted: bool,
    /// Tamaño de la letra.
    pub size: f32,
    /// true = título: letra principal de Velin en "negrita".
    pub bold: bool,
    /// true = el texto baja a la línea siguiente cuando no entra en `rect.w` (se corta al llegar al alto de `rect`).
    pub wrap: bool,
}

#[derive(Clone, Debug)]
pub enum Control {
    Text(TextBox),
    Check(Checkbox),
    Drop(Dropdown),
    Button(Button),
}

impl Control {
    fn rect(&self) -> Rect {
        match self {
            Control::Text(c) => c.rect,
            Control::Check(c) => c.rect,
            Control::Drop(c) => c.rect,
            Control::Button(c) => c.rect,
        }
    }

    fn enabled(&self) -> bool {
        match self {
            Control::Text(c) => c.enabled,
            Control::Check(c) => c.enabled,
            Control::Drop(c) => c.enabled,
            Control::Button(c) => c.enabled && c.visible,
        }
    }
}

/// Lo que le pasó a un control, para que quien arma la pantalla reaccione.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormEvent {
    /// Se apretó un botón.
    Activated(String),
    /// Cambió el valor de un campo (texto, casilla u opción).
    Changed(String),
}

/// Un formulario: controles con foco, Tab, mouse, teclado y listas desplegables. Se encarga de todo el trato entre ellos, así cada
/// ventana de Velin solo tiene que decir qué controles tiene y dónde.
pub struct Form {
    pub theme: UiTheme,
    /// false = no pinta el fondo (para un formulario que va encima de otro, como el panel de una sección de Ajustes).
    pub background: bool,
    /// true = los botones se iluminan de a poco. Quien lo activa tiene que llamar a `tick` mientras `animating`.
    pub animate: bool,
    labels: Vec<Label>,
    note: Option<Label>,
    named: Vec<(String, Label)>,
    controls: Vec<(String, Control)>,
    focus: Option<usize>,
    /// El recuadro del foco se ve solo si se está usando el teclado.
    ring: bool,
    pressed_button: Option<usize>,
    dragging_text: Option<usize>,
    caret_on: bool,
    damage: Option<Rect>,
    last_click: Option<(u64, f32, f32, usize)>,
}

const DOUBLE_CLICK_MS: u64 = 450;

impl Form {
    pub fn new(theme: UiTheme) -> Form {
        Form { theme, background: true, animate: false, labels: Vec::new(), note: None, named: Vec::new(), controls: Vec::new(), focus: None, ring: false, pressed_button: None, dragging_text: None, caret_on: true, damage: None, last_click: None }
    }

    // --- Armado ---

    pub fn add_label(&mut self, rect: Rect, text: &str, muted: bool) {
        self.labels.push(Label { rect, text: text.to_string(), muted, size: if muted { 11.0 } else { 13.0 }, bold: false, wrap: false });
    }

    /// Un texto con todas sus opciones: tamaño, "negrita" (título) y ajuste de línea.
    /// Un texto con nombre (gris, chico) que se puede cambiar después sin tocar los demás. Vacío lo saca.
    pub fn set_label(&mut self, id: &str, rect: Rect, text: &str) {
        self.named.retain(|(name, _)| name != id);
        if !text.is_empty() {
            self.named.push((id.to_string(), Label { rect, text: text.to_string(), muted: false, size: 12.0, bold: false, wrap: false }));
        }
        self.mark(rect.inset(-4.0));
    }

    /// Saca un control (por ejemplo, un botón que ya no hace falta).
    pub fn remove(&mut self, id: &str) {
        if let Some(i) = self.controls.iter().position(|(name, _)| name == id) {
            self.controls.remove(i);
            self.focus = None;
            self.pressed_button = None;
            self.dragging_text = None;
        }
    }

    /// Saca todos los textos (para cambiar un aviso).
    pub fn labels_clear(&mut self) {
        self.labels.clear();
    }

    pub fn add_text(&mut self, rect: Rect, text: &str, size: f32, muted: bool, bold: bool, wrap: bool) {
        self.labels.push(Label { rect, text: text.to_string(), muted, size, bold, wrap });
    }

    /// Le saca el foco al control que lo tenga (por ejemplo al cambiar de sección). `area` = la zona que hay que redibujar.
    pub fn blur(&mut self, area: Rect) {
        if self.focus.take().is_some() {
            self.mark(area);
        }
    }

    pub fn add(&mut self, id: &str, control: Control) {
        self.controls.push((id.to_string(), control));
    }

    // --- Valores ---

    fn index_of(&self, id: &str) -> Option<usize> {
        self.controls.iter().position(|(i, _)| i == id)
    }

    /// El botón con ese id, para cambiarle el texto, activarlo, ocultarlo... (quien lo cambia avisa con `mark`).
    pub fn button_mut(&mut self, id: &str) -> Option<&mut Button> {
        let index = self.index_of(id)?;
        match &mut self.controls[index].1 {
            Control::Button(b) => Some(b),
            _ => None,
        }
    }

    /// El desplegable con ese id.
    pub fn dropdown_mut(&mut self, id: &str) -> Option<&mut Dropdown> {
        let index = self.index_of(id)?;
        match &mut self.controls[index].1 {
            Control::Drop(d) => Some(d),
            _ => None,
        }
    }

    pub fn text_of(&self, id: &str) -> Option<String> {
        match self.controls.get(self.index_of(id)?) {
            Some((_, Control::Text(t))) => Some(t.text()),
            _ => None,
        }
    }

    pub fn set_text(&mut self, id: &str, value: &str) {
        if let Some(i) = self.index_of(id) {
            if let Control::Text(t) = &mut self.controls[i].1 {
                t.set_text(value);
                let rect = t.rect;
                self.mark(rect);
            }
        }
    }

    /// Enciende o apaga un control (casilla, desplegable, caja de texto o botón).
    pub fn set_enabled(&mut self, id: &str, on: bool) {
        let Some(i) = self.index_of(id) else { return };
        match &mut self.controls[i].1 {
            Control::Text(t) => t.enabled = on,
            Control::Check(c) => c.enabled = on,
            Control::Drop(d) => d.enabled = on,
            Control::Button(b) => b.enabled = on,
        }
        self.mark_control(i);
    }

    /// Elige una opción de un desplegable (sin avisar con un evento).
    pub fn set_selected(&mut self, id: &str, index: usize) {
        let Some(i) = self.index_of(id) else { return };
        if let Control::Drop(d) = &mut self.controls[i].1 {
            d.selected = index.min(d.items.len().saturating_sub(1));
        }
        self.mark_control(i);
    }

    /// El aviso de la pantalla: un texto aparte de los fijos (vacío lo saca).
    pub fn set_note(&mut self, rect: Rect, text: &str, size: f32) {
        self.note = (!text.is_empty()).then(|| Label { rect, text: text.to_string(), muted: false, size, bold: false, wrap: true });
        self.mark(rect.inset(-4.0));
    }

    /// Marca o desmarca una casilla (sin avisar con un evento: es para quien arma o cambia la pantalla).
    pub fn set_checked(&mut self, id: &str, value: bool) {
        let Some(index) = self.index_of(id) else { return };
        let mut zone = None;
        if let Control::Check(c) = &mut self.controls[index].1 {
            c.checked = value;
            zone = Some(c.rect);
        }
        if let Some(z) = zone {
            self.mark(z);
        }
    }

    pub fn checked(&self, id: &str) -> Option<bool> {
        match self.controls.get(self.index_of(id)?) {
            Some((_, Control::Check(c))) => Some(c.checked),
            _ => None,
        }
    }

    pub fn selected(&self, id: &str) -> Option<usize> {
        match self.controls.get(self.index_of(id)?) {
            Some((_, Control::Drop(d))) => Some(d.selected),
            _ => None,
        }
    }

    pub fn focus_id(&self) -> Option<&str> {
        self.focus.map(|i| self.controls[i].0.as_str())
    }

    pub fn set_focus_id(&mut self, id: &str) {
        let target = self.index_of(id);
        self.change_focus(target);
    }

    // --- Zona que cambió (para redibujar solo eso) ---

    /// Anota que esta zona cambió (para que el próximo dibujo la redibuje).
    pub fn mark(&mut self, rect: Rect) {
        self.damage = Some(match self.damage {
            Some(d) => d.union(&rect),
            None => rect,
        });
    }

    fn mark_control(&mut self, index: usize) {
        let rect = self.full_rect(index);
        self.mark(rect);
    }

    // El control y, si es un desplegable abierto, también su lista.
    fn full_rect(&self, index: usize) -> Rect {
        match &self.controls[index].1 {
            Control::Drop(d) if d.open => d.rect.union(&d.popup_rect()).inset(-3.0),
            other => other.rect().inset(-3.0),
        }
    }

    pub fn take_damage(&mut self) -> Option<Rect> {
        self.damage.take()
    }

    pub fn has_damage(&self) -> bool {
        self.damage.is_some()
    }

    pub fn mark_all(&mut self, window: Rect) {
        self.mark(window);
    }

    // --- Foco ---

    fn change_focus(&mut self, target: Option<usize>) {
        if self.focus == target {
            return;
        }
        if let Some(old) = self.focus {
            self.mark_control(old);
            if let Control::Drop(d) = &mut self.controls[old].1 {
                if d.open {
                    d.close_list();
                    self.mark_control(old);
                }
            }
        }
        self.focus = target;
        self.caret_on = true;
        if let Some(new) = target {
            if let Control::Text(t) = &mut self.controls[new].1 {
                t.lit = if self.animate && crate::anim::animations_enabled() { 0.0 } else { 1.0 };
            }
        }
        if let Some(new) = target {
            self.mark_control(new);
        }
    }

    fn move_focus(&mut self, backwards: bool) {
        self.ring = true;
        if let Some(i) = self.focus {
            self.mark_control(i);
        }
        let count = self.controls.len();
        if count == 0 {
            return;
        }
        // Se saltean los controles deshabilitados.
        let start = match self.focus {
            Some(i) => i as isize,
            None => {
                if backwards {
                    count as isize
                } else {
                    -1
                }
            }
        };
        let step: isize = if backwards { -1 } else { 1 };
        let mut candidate = start;
        for _ in 0..count {
            candidate = (candidate + step).rem_euclid(count as isize);
            if self.controls[candidate as usize].1.enabled() {
                self.change_focus(Some(candidate as usize));
                return;
            }
        }
    }

    // --- Mouse ---

    fn control_at(&self, x: f32, y: f32) -> Option<usize> {
        self.controls.iter().position(|(_, c)| c.enabled() && c.rect().contains(x, y))
    }

    fn open_dropdown(&self) -> Option<usize> {
        self.controls.iter().position(|(_, c)| matches!(c, Control::Drop(d) if d.open))
    }

    /// Hay algún botón a medio iluminar.
    pub fn animating(&self) -> bool {
        self.controls.iter().any(|(_, c)| match c {
            Control::Button(b) => b.fade.is_some(),
            Control::Drop(d) => d.open && d.shown < 1.0,
            Control::Text(t) => t.lit < 1.0,
            _ => false,
        })
    }

    /// Avanza las animaciones `dt` milisegundos y marca lo que cambió. true = todavía falta.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut changed = Vec::new();
        let mut popups = Vec::new();
        let mut lit = Vec::new();
        for (i, (_, control)) in self.controls.iter_mut().enumerate() {
            if let Control::Text(t) = control {
                if t.lit < 1.0 {
                    t.lit = (t.lit + dt / 220.0).min(1.0);
                    lit.push(i);
                }
            }
        }
        for i in lit {
            self.mark_control(i);
        }
        for (_, control) in self.controls.iter_mut() {
            if let Control::Drop(d) = control {
                if d.open && d.shown < 1.0 {
                    d.shown = (d.shown + dt / 160.0).min(1.0);
                    popups.push(d.popup_rect().inset(-3.0));
                }
            }
        }
        for zone in popups {
            self.mark(zone);
        }
        for (i, (_, control)) in self.controls.iter_mut().enumerate() {
            let Control::Button(b) = control else { continue };
            let Some(now) = b.fade else { continue };
            let target = b.glow_target();
            let step = dt / crate::anim::HOVER_MS;
            let next = if target > now { (now + step).min(target) } else { (now - step).max(target) };
            b.fade = (next != target).then_some(next);
            changed.push(i);
        }
        for i in changed {
            self.mark_control(i);
        }
        self.animating()
    }

    /// El mouse se movió. `ctx` se usa para extender la selección si se está arrastrando sobre una caja de texto.
    pub fn mouse_move(&mut self, ctx: &mut TextCtx, x: f32, y: f32) -> Vec<FormEvent> {
        if let Some(i) = self.dragging_text {
            let mut moved = false;
            if let Control::Text(t) = &mut self.controls[i].1 {
                let before = (t.editor.cursor(), t.editor.selection());
                t.mouse_drag(ctx, x);
                moved = before != (t.editor.cursor(), t.editor.selection());
            }
            if moved {
                self.mark_control(i);
            }
            return Vec::new();
        }

        let open = self.open_dropdown();
        let mut changed_rects: Vec<usize> = Vec::new();
        for (i, (_, control)) in self.controls.iter_mut().enumerate() {
            let changed = match control {
                Control::Button(b) => {
                    let hovered = open.is_none() && b.enabled && b.rect.contains(x, y);
                    let c = b.hovered != hovered;
                    let before = b.fade.unwrap_or_else(|| b.glow_target());
                    b.hovered = hovered;
                    if c && self.animate && crate::anim::animations_enabled() {
                        b.fade = Some(before);
                    }
                    c
                }
                Control::Check(c) => {
                    let hovered = open.is_none() && c.enabled && c.rect.contains(x, y);
                    let ch = c.hovered != hovered;
                    c.hovered = hovered;
                    ch
                }
                Control::Drop(d) => d.mouse_move(x, y),
                Control::Text(_) => false,
            };
            if changed {
                changed_rects.push(i);
            }
        }
        for i in changed_rects {
            self.mark_control(i);
        }
        Vec::new()
    }

    /// Botón izquierdo apretado. `now_ms` = el reloj en milisegundos (para detectar el doble clic).
    pub fn mouse_down(&mut self, ctx: &mut TextCtx, x: f32, y: f32, mods: Modifiers, now_ms: u64) -> Vec<FormEvent> {
        if self.ring {
            self.ring = false;
            if let Some(i) = self.focus {
                self.mark_control(i);
            }
        }
        let mut events = Vec::new();

        // Con una lista abierta, todos los clics son de ella.
        if let Some(i) = self.open_dropdown() {
            let id = self.controls[i].0.clone();
            let mut selected = false;
            if let Control::Drop(d) = &mut self.controls[i].1 {
                let before = d.selected;
                selected = matches!(d.mouse_down(x, y), DropdownHit::Selected(_)) && d.selected != before;
            }
            // El rectángulo de la lista abierta ya no se puede calcular (se cerró): se marca un margen generoso.
            let rect = self.controls[i].1.rect();
            self.mark(Rect::new(rect.x - 3.0, rect.y - 3.0, rect.w + 6.0, rect.h + 2.0 + 7.0 * 28.0 + 8.0));
            if selected {
                events.push(FormEvent::Changed(id));
            }
            self.change_focus(Some(i));
            return events;
        }

        let Some(i) = self.control_at(x, y) else {
            self.change_focus(None);
            self.last_click = None;
            return events;
        };
        self.change_focus(Some(i));
        let id = self.controls[i].0.clone();

        let double = matches!(self.last_click, Some((t, lx, ly, li)) if li == i && now_ms.saturating_sub(t) <= DOUBLE_CLICK_MS && (lx - x).abs() <= 4.0 && (ly - y).abs() <= 4.0);
        self.last_click = if double { None } else { Some((now_ms, x, y, i)) };

        match &mut self.controls[i].1 {
            Control::Text(t) => {
                t.mouse_down(ctx, x, mods.shift, double);
                self.dragging_text = Some(i);
                self.caret_on = true;
            }
            Control::Check(c) => {
                c.toggle();
                events.push(FormEvent::Changed(id));
            }
            Control::Drop(d) => {
                d.mouse_down(x, y);
            }
            Control::Button(b) => {
                b.pressed = true;
                self.pressed_button = Some(i);
            }
        }
        self.mark_control(i);
        events
    }

    /// Botón izquierdo soltado.
    pub fn mouse_up(&mut self, x: f32, y: f32) -> Vec<FormEvent> {
        let mut events = Vec::new();
        self.dragging_text = None;
        if let Some(i) = self.pressed_button.take() {
            let id = self.controls[i].0.clone();
            if let Control::Button(b) = &mut self.controls[i].1 {
                b.pressed = false;
                if b.rect.contains(x, y) {
                    events.push(FormEvent::Activated(id));
                }
            }
            self.mark_control(i);
        }
        events
    }

    /// La rueda mueve la lista de un desplegable abierto.
    pub fn wheel(&mut self, x: f32, y: f32, lines: f32) -> bool {
        let Some(i) = self.open_dropdown() else {
            return false;
        };
        let moved = match &mut self.controls[i].1 {
            Control::Drop(d) => d.wheel(x, y, lines),
            _ => false,
        };
        if moved {
            self.mark_control(i);
        }
        moved
    }

    /// true si hay una lista desplegable abierta (Escape tiene que cerrarla antes de cerrar la ventana).
    pub fn has_open_list(&self) -> bool {
        self.open_dropdown().is_some()
    }

    /// true si el mouse está sobre algo donde se escribe (para mostrar el cursor en forma de I).
    pub fn wants_text_cursor(&self, x: f32, y: f32) -> bool {
        self.open_dropdown().is_none() && self.controls.iter().any(|(_, c)| matches!(c, Control::Text(t) if t.enabled && t.rect.contains(x, y)))
    }

    // --- Teclado ---

    /// Una tecla (o texto ya compuesto). Devuelve lo que pasó (cambios y botones activados).
    pub fn key(&mut self, ctx: &mut TextCtx, key: &Key, mods: Modifiers) -> Vec<FormEvent> {
        let mut events = Vec::new();

        if *key == Key::Tab {
            self.move_focus(mods.shift);
            return events;
        }
        let Some(i) = self.focus else {
            return events;
        };
        let id = self.controls[i].0.clone();
        let mut handled = KeyResult::Ignored;

        match &mut self.controls[i].1 {
            Control::Text(t) => {
                handled = t.key(key, mods, ctx);
                if handled != KeyResult::Ignored {
                    self.caret_on = true;
                }
            }
            Control::Check(c) => {
                if *key == Key::Enter || matches!(key, Key::Char(s) if s == " ") {
                    c.toggle();
                    handled = KeyResult::Changed;
                }
            }
            Control::Drop(d) => {
                handled = d.key(key);
            }
            Control::Button(b) => {
                if *key == Key::Enter || matches!(key, Key::Char(s) if s == " ") {
                    events.push(FormEvent::Activated(id.clone()));
                    handled = KeyResult::Handled;
                    b.pressed = false;
                }
            }
        }

        if handled != KeyResult::Ignored {
            self.mark_control(i);
        }
        if handled == KeyResult::Changed {
            events.push(FormEvent::Changed(id));
        }
        events
    }

    // --- Cursor que parpadea ---

    /// true si hay una caja de texto con el foco (el cursor tiene que parpadear).
    pub fn wants_blink(&self) -> bool {
        matches!(self.focus, Some(i) if matches!(self.controls[i].1, Control::Text(_)))
    }

    /// Cambia el cursor entre visible e invisible. true si hay que redibujar.
    pub fn tick_caret(&mut self) -> bool {
        match self.focus {
            Some(i) if matches!(self.controls[i].1, Control::Text(_)) => {
                self.caret_on = !self.caret_on;
                self.mark_control(i);
                true
            }
            _ => false,
        }
    }

    // --- Dibujo ---

    /// Dibuja el formulario. Con `region` se redibuja solo esa zona (si el búfer ya tenía el dibujo anterior); con `None`, todo.
    pub fn draw(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>) {
        self.draw_with(canvas, text, fonts, region, |_, _| {});
    }

    /// Como `draw`, pero `between` dibuja cosas propias de la pantalla (una lista, una barra de progreso...) después del fondo y antes
    /// de los controles: así las listas desplegables abiertas quedan por encima de todo.
    pub fn draw_with<F>(&self, canvas: &mut Canvas, text: &mut TextEngine, fonts: UiFonts, region: Option<Rect>, between: F)
    where
        F: FnOnce(&mut Canvas, &mut TextEngine),
    {
        if let Some(r) = region {
            canvas.push_clip(r);
        }
        // El fondo: degradé diagonal del tema (igual que la versión en C#).
        if self.background {
            canvas.fill_window_gradient(self.theme.bg, self.theme.bg_light);
        }
        between(canvas, text);

        let scale = canvas.scale();
        for label in self.labels.iter().chain(self.note.iter()).chain(self.named.iter().map(|(_, l)| l)) {
            let color = if label.muted { self.theme.text.mix(self.theme.bg, 0.45) } else { self.theme.text };
            let font = if label.bold { fonts.ui } else { fonts.plain };
            let lines: Vec<String> = if label.wrap {
                wrap_text(text, font, &label.text, label.size, scale, label.rect.w)
            } else {
                vec![text.ellipsize(font, &label.text, label.size, scale, label.rect.w)]
            };
            let line_height = text.line_height(font, label.size, scale) + 2.0;
            for (i, line) in lines.iter().enumerate() {
                let y = label.rect.y + i as f32 * line_height;
                if i > 0 && y + line_height * 0.6 > label.rect.bottom() {
                    break;
                }
                text.draw(canvas, font, line, label.rect.x, y, label.size, color);
                if label.bold {
                    text.draw(canvas, font, line, label.rect.x + 0.6, y, label.size, color);
                }
            }
        }

        for (i, (_, control)) in self.controls.iter().enumerate() {
            let focused = self.focus == Some(i);
            // Las cajas de texto muestran el foco siempre; el resto, solo con el teclado.
            let ringed = focused && self.ring;
            match control {
                Control::Text(t) => t.draw(canvas, text, fonts, &self.theme, focused, self.caret_on),
                Control::Check(c) => c.draw(canvas, text, fonts, &self.theme, ringed),
                Control::Drop(d) => d.draw(canvas, text, fonts, &self.theme, ringed),
                Control::Button(b) if !b.visible => {}
                Control::Button(b) => {
                    b.draw(canvas, text, fonts, &self.theme, b.font_size);
                    if ringed {
                        canvas.stroke_rounded_rect(b.rect.inset(-2.0), self.theme.corner(0.0), 1.0, self.theme.text.mix(self.theme.bg, 0.2));
                    }
                }
            }
        }

        // Las listas abiertas van al final, encima de todo lo demás.
        for (_, control) in &self.controls {
            if let Control::Drop(d) = control {
                d.draw_popup(canvas, text, fonts, &self.theme);
            }
        }

        if region.is_some() {
            canvas.pop_clip();
        }
    }
}

/// Parte un texto en líneas que entren en `width`, cortando entre palabras (las que no entran solas se acortan con "...").
fn wrap_text(text: &mut TextEngine, font: crate::text::FontId, content: &str, size: f32, scale: f32, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in content.split_whitespace() {
        let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
        if current.is_empty() || text.measure(font, &candidate, size, scale) <= width {
            current = candidate;
        } else {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines.into_iter().map(|l| text.ellipsize(font, &l, size, scale, width)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::Checkbox;
    use crate::input::MemoryClipboard;
    use crate::text::test_support::engine;
    use crate::textbox::InputFilter;
    use crate::widgets::ButtonStyle;

    struct Env {
        text: TextEngine,
        fonts: UiFonts,
        clip: MemoryClipboard,
    }

    fn env() -> Env {
        let (text, font) = engine();
        Env { text, fonts: UiFonts { ui: font, plain: font }, clip: MemoryClipboard::default() }
    }

    impl Env {
        fn ctx(&mut self) -> TextCtx<'_> {
            TextCtx { text: &mut self.text, fonts: self.fonts, scale: 1.0, clipboard: &mut self.clip }
        }
    }

    #[test]
    fn el_boton_se_ilumina_de_a_poco_y_termina_quieto() {
        let mut f = Form::new(form().theme.clone());
        let area = Rect::new(0.0, 0.0, 100.0, 30.0);
        f.add("b", Control::Button(crate::widgets::Button::new(area, "b", ButtonStyle::Normal)));
        if let Some(b) = f.button_mut("b") {
            b.hovered = true;
            b.fade = Some(0.0);
        }
        assert!(f.tick(64.0));
        assert!(f.button_mut("b").and_then(|b| b.fade).map_or(false, |v| (v - 0.4).abs() < 0.001));
        assert!(!f.tick(120.0) && !f.animating());
    }

    fn form() -> Form {
        let mut f = Form::new(UiTheme::default());
        f.add_label(Rect::new(10.0, 10.0, 200.0, 20.0), "Nombre", false);
        f.add("name", Control::Text(TextBox::new(Rect::new(10.0, 32.0, 300.0, 28.0), "Hola mundo")));
        let mut ram = TextBox::new(Rect::new(10.0, 70.0, 120.0, 28.0), "2048");
        ram.filter = InputFilter::Digits;
        f.add("ram", Control::Text(ram));
        f.add("splash", Control::Check(Checkbox::new(Rect::new(10.0, 110.0, 300.0, 24.0), "Mostrar splash", true)));
        let idiomas: Vec<String> = (0..10).map(|i| format!("Idioma {i}")).collect();
        f.add("lang", Control::Drop(Dropdown::new(Rect::new(10.0, 145.0, 300.0, 28.0), idiomas, 2)));
        f.add("save", Control::Button(Button::new(Rect::new(10.0, 340.0, 100.0, 30.0), "Guardar", ButtonStyle::Primary)));
        f.add("cancel", Control::Button(Button::new(Rect::new(120.0, 340.0, 100.0, 30.0), "Cancelar", ButtonStyle::Normal)));
        f
    }

    fn text_box<'a>(f: &'a Form, id: &str) -> &'a TextBox {
        match &f.controls[f.index_of(id).unwrap()].1 {
            Control::Text(t) => t,
            _ => panic!("{id} no es una caja de texto"),
        }
    }

    fn press(f: &mut Form, env: &mut Env, key: Key, mods: Modifiers) -> Vec<FormEvent> {
        let mut ctx = env.ctx();
        f.key(&mut ctx, &key, mods)
    }

    fn click(f: &mut Form, env: &mut Env, x: f32, y: f32, now: u64) -> Vec<FormEvent> {
        let mut ctx = env.ctx();
        let mut events = f.mouse_down(&mut ctx, x, y, Modifiers::NONE, now);
        events.extend(f.mouse_up(x, y));
        events
    }

    #[test]
    fn tab_recorre_los_controles_en_orden() {
        let mut env = env();
        let mut f = form();
        assert_eq!(f.focus_id(), None);
        for esperado in ["name", "ram", "splash", "lang", "save", "cancel", "name"] {
            press(&mut f, &mut env, Key::Tab, Modifiers::NONE);
            assert_eq!(f.focus_id(), Some(esperado));
        }
        press(&mut f, &mut env, Key::Tab, Modifiers::SHIFT);
        assert_eq!(f.focus_id(), Some("cancel"));

        // Los deshabilitados se saltean.
        let mut f = form();
        if let Control::Text(t) = &mut f.controls[1].1 {
            t.enabled = false;
        }
        f.set_focus_id("name");
        press(&mut f, &mut env, Key::Tab, Modifiers::NONE);
        assert_eq!(f.focus_id(), Some("splash"));
    }

    #[test]
    fn escribir_en_la_caja_con_foco() {
        let mut env = env();
        let mut f = form();
        // Sin foco, las teclas no hacen nada.
        assert!(press(&mut f, &mut env, Key::Char("x".into()), Modifiers::NONE).is_empty());
        f.set_focus_id("name");
        let events = press(&mut f, &mut env, Key::Char("¡Hola!".into()), Modifiers::NONE);
        assert_eq!(events, vec![FormEvent::Changed("name".to_string())]);
        assert_eq!(f.text_of("name").unwrap(), "Hola mundo¡Hola!");
        press(&mut f, &mut env, Key::Char("a".into()), Modifiers::CTRL);
        press(&mut f, &mut env, Key::Char("Nuevo".into()), Modifiers::NONE);
        assert_eq!(f.text_of("name").unwrap(), "Nuevo");

        // La RAM solo acepta dígitos; mover el cursor no es un cambio.
        f.set_focus_id("ram");
        let events = press(&mut f, &mut env, Key::Char("12a".into()), Modifiers::NONE);
        assert_eq!(events, vec![FormEvent::Changed("ram".to_string())]);
        assert_eq!(f.text_of("ram").unwrap(), "204812");
        assert!(press(&mut f, &mut env, Key::Left, Modifiers::NONE).is_empty());
    }

    #[test]
    fn el_clic_en_una_caja_da_el_foco_y_pone_el_cursor() {
        let mut env = env();
        let mut f = form();
        click(&mut f, &mut env, 20.0, 46.0, 1000);
        assert_eq!(f.focus_id(), Some("name"));
        assert_eq!(text_box(&f, "name").editor.cursor(), 0);
        press(&mut f, &mut env, Key::Char("X".into()), Modifiers::NONE);
        assert_eq!(f.text_of("name").unwrap(), "XHola mundo");

        // Un clic en un lugar vacío saca el foco.
        click(&mut f, &mut env, 380.0, 300.0, 5000);
        assert_eq!(f.focus_id(), None);
    }

    #[test]
    fn doble_clic_elige_una_palabra_y_arrastrar_extiende_la_seleccion() {
        let mut env = env();
        let mut f = form();
        click(&mut f, &mut env, 20.0, 46.0, 1000);
        click(&mut f, &mut env, 20.0, 46.0, 1200);
        assert_eq!(text_box(&f, "name").editor.selected_text(), "Hola");

        // Si pasó demasiado tiempo, no es doble clic.
        let mut f = form();
        click(&mut f, &mut env, 20.0, 46.0, 1000);
        click(&mut f, &mut env, 20.0, 46.0, 2000);
        assert_eq!(text_box(&f, "name").editor.selection(), None);

        // Arrastrar con el botón apretado selecciona; soltar termina el arrastre.
        let mut f = form();
        {
            let mut ctx = env.ctx();
            f.mouse_down(&mut ctx, 20.0, 46.0, Modifiers::NONE, 100);
            f.mouse_move(&mut ctx, 110.0, 46.0);
        }
        assert!(text_box(&f, "name").editor.selection().is_some());
        f.mouse_up(110.0, 46.0);
        let seleccion = text_box(&f, "name").editor.selection();
        {
            let mut ctx = env.ctx();
            f.mouse_move(&mut ctx, 250.0, 46.0);
        }
        assert_eq!(text_box(&f, "name").editor.selection(), seleccion);
    }

    #[test]
    fn la_casilla_cambia_con_el_clic_y_con_el_espacio() {
        let mut env = env();
        let mut f = form();
        assert_eq!(f.checked("splash"), Some(true));
        let events = click(&mut f, &mut env, 30.0, 122.0, 100);
        assert_eq!(events, vec![FormEvent::Changed("splash".to_string())]);
        assert_eq!(f.checked("splash"), Some(false));
        let events = press(&mut f, &mut env, Key::Char(" ".into()), Modifiers::NONE);
        assert_eq!(events, vec![FormEvent::Changed("splash".to_string())]);
        assert_eq!(f.checked("splash"), Some(true));
        assert_eq!(f.checked("name"), None);
    }

    #[test]
    fn el_desplegable_abierto_captura_los_clics_aunque_tape_un_boton() {
        let mut env = env();
        let mut f = form();
        assert_eq!(f.selected("lang"), Some(2));
        assert!(click(&mut f, &mut env, 50.0, 160.0, 100).is_empty()); // se abre
        // La lista abierta tapa el botón "Guardar": el clic elige la opción de ahí (la fila 6) y no aprieta el botón.
        let events = click(&mut f, &mut env, 50.0, 345.0, 2000);
        assert_eq!(events, vec![FormEvent::Changed("lang".to_string())]);
        assert_eq!(f.selected("lang"), Some(6));
        // Ya cerrada, el mismo clic sí aprieta el botón.
        let events = click(&mut f, &mut env, 50.0, 345.0, 4000);
        assert_eq!(events, vec![FormEvent::Activated("save".to_string())]);

        // Abrir y tocar afuera la cierra sin cambiar nada ni activar nada.
        click(&mut f, &mut env, 50.0, 160.0, 6000);
        let events = click(&mut f, &mut env, 380.0, 300.0, 8000);
        assert!(events.is_empty());
        assert_eq!(f.selected("lang"), Some(6));
        assert_eq!(f.focus_id(), Some("lang"));
    }

    #[test]
    fn la_rueda_mueve_la_lista_abierta() {
        let mut env = env();
        let mut f = form();
        assert!(!f.wheel(50.0, 200.0, -2.0)); // cerrada: no hace nada
        click(&mut f, &mut env, 50.0, 160.0, 100);
        assert!(f.wheel(50.0, 200.0, -2.0));
        // Con dos filas de scroll, la que está en y = 205 es la 3 (la lista empieza en y = 175).
        let events = click(&mut f, &mut env, 50.0, 205.0, 3000);
        assert_eq!(events, vec![FormEvent::Changed("lang".to_string())]);
        assert_eq!(f.selected("lang"), Some(3));
    }

    #[test]
    fn los_botones_se_activan_con_un_clic_completo_o_con_el_teclado() {
        let mut env = env();
        let mut f = form();
        let events = click(&mut f, &mut env, 60.0, 350.0, 100);
        assert_eq!(events, vec![FormEvent::Activated("save".to_string())]);

        // Apretar adentro y soltar afuera cancela.
        {
            let mut ctx = env.ctx();
            f.mouse_down(&mut ctx, 170.0, 350.0, Modifiers::NONE, 5000);
        }
        assert!(f.mouse_up(380.0, 300.0).is_empty());

        f.set_focus_id("cancel");
        assert_eq!(press(&mut f, &mut env, Key::Enter, Modifiers::NONE), vec![FormEvent::Activated("cancel".to_string())]);
        assert_eq!(press(&mut f, &mut env, Key::Char(" ".into()), Modifiers::NONE), vec![FormEvent::Activated("cancel".to_string())]);
    }

    #[test]
    fn el_cursor_parpadea_solo_con_una_caja_de_texto_con_foco() {
        let mut f = form();
        assert!(!f.wants_blink() && !f.tick_caret());
        f.set_focus_id("name");
        assert!(f.wants_blink());
        assert!(f.tick_caret() && f.tick_caret());
        f.set_focus_id("splash");
        assert!(!f.wants_blink() && !f.tick_caret());
        assert!(f.wants_text_cursor(20.0, 46.0));
        assert!(!f.wants_text_cursor(20.0, 122.0));
    }

    // Un paso de la secuencia de la prueba de dibujo parcial.
    fn paso(n: usize, f: &mut Form, ctx: &mut TextCtx) {
        let t = (n as u64 + 1) * 1000;
        match n {
            0 => { f.mouse_move(ctx, 60.0, 350.0); }
            1 => { f.mouse_down(ctx, 20.0, 46.0, Modifiers::NONE, t); }
            2 => { f.key(ctx, &Key::Char("abc".into()), Modifiers::NONE); }
            3 => { f.tick_caret(); }
            4 => { f.key(ctx, &Key::Char("a".into()), Modifiers::CTRL); }
            5 => { f.key(ctx, &Key::Left, Modifiers::NONE); }
            6 => { f.mouse_move(ctx, 50.0, 160.0); }
            7 => { f.mouse_down(ctx, 50.0, 160.0, Modifiers::NONE, t); }
            8 => { f.mouse_move(ctx, 50.0, 250.0); }
            9 => { f.wheel(50.0, 250.0, -2.0); }
            10 => { f.mouse_down(ctx, 50.0, 345.0, Modifiers::NONE, t); }
            11 => { f.mouse_down(ctx, 20.0, 120.0, Modifiers::NONE, t); }
            12 => { f.key(ctx, &Key::Tab, Modifiers::NONE); }
            13 => { f.mouse_down(ctx, 60.0, 350.0, Modifiers::NONE, t); }
            14 => { f.mouse_up(60.0, 350.0); }
            15 => { f.mouse_down(ctx, 20.0, 84.0, Modifiers::NONE, t); }
            16 => { f.key(ctx, &Key::Char("77".into()), Modifiers::NONE); }
            17 => { f.mouse_down(ctx, 380.0, 200.0, Modifiers::NONE, t); }
            _ => {}
        }
    }

    fn dibujar(f: &Form, env: &mut Env, buffer: &mut Vec<u32>, scale: f32, region: Option<Rect>) {
        let (w, h) = ((400.0 * scale) as usize, (400.0 * scale) as usize);
        buffer.resize(w * h, 0);
        let mut canvas = Canvas::new(buffer, w, h, scale);
        f.draw(&mut canvas, &mut env.text, env.fonts, region);
    }

    /// Redibujar solo la zona que cambió tiene que dejar EXACTAMENTE la misma imagen que redibujar todo.
    #[test]
    fn el_dibujo_parcial_del_formulario_es_igual_al_completo() {
        for scale in [1.0f32, 1.5] {
            let mut env = env();
            let mut f = form();
            let mut anterior: Vec<u32> = Vec::new();
            dibujar(&f, &mut env, &mut anterior, scale, None);
            f.take_damage();

            for n in 0..18 {
                {
                    let mut ctx = TextCtx { text: &mut env.text, fonts: env.fonts, scale, clipboard: &mut env.clip };
                    paso(n, &mut f, &mut ctx);
                }
                let damage = f.take_damage();
                let mut parcial = anterior.clone();
                dibujar(&f, &mut env, &mut parcial, scale, damage);
                let mut completo: Vec<u32> = Vec::new();
                dibujar(&f, &mut env, &mut completo, scale, None);
                assert!(parcial == completo, "escala {scale}: el paso {n} deja una imagen distinta al dibujo completo");
                anterior = parcial;
            }
        }
    }
}
