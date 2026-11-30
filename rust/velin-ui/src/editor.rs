/// El texto de una caja de una sola línea, con cursor y selección. Trabaja con caracteres (no con bytes), así que las ñ y los
/// acentos cuentan como uno. No sabe nada de pantallas: se puede probar entera.
#[derive(Clone, Debug, Default)]
pub struct TextEditor {
    chars: Vec<char>,
    cursor: usize,
    anchor: usize,
    pub max_len: Option<usize>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl TextEditor {
    pub fn new(text: &str) -> TextEditor {
        let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        let n = chars.len();
        TextEditor { chars, cursor: n, anchor: n, max_len: None }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// Reemplaza todo el texto (el cursor queda al final, sin selección).
    pub fn set_text(&mut self, text: &str) {
        self.chars = text.chars().filter(|c| !c.is_control()).collect();
        if let Some(max) = self.max_len {
            self.chars.truncate(max);
        }
        self.cursor = self.chars.len();
        self.anchor = self.cursor;
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// La selección (desde, hasta), o None si no hay.
    pub fn selection(&self) -> Option<(usize, usize)> {
        if self.cursor == self.anchor {
            None
        } else {
            Some((self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
        }
    }

    pub fn selected_text(&self) -> String {
        match self.selection() {
            Some((a, b)) => self.chars[a..b].iter().collect(),
            None => String::new(),
        }
    }

    fn delete_selection(&mut self) -> bool {
        match self.selection() {
            Some((a, b)) => {
                self.chars.drain(a..b);
                self.cursor = a;
                self.anchor = a;
                true
            }
            None => false,
        }
    }

    /// Escribe texto en el cursor (reemplaza la selección). Los saltos de línea y demás caracteres de control se descartan.
    /// Devuelve true si cambió algo.
    pub fn insert(&mut self, text: &str) -> bool {
        let mut incoming: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        let had_selection = self.selection().is_some();
        let selected = self.selection().map(|(a, b)| b - a).unwrap_or(0);
        if let Some(max) = self.max_len {
            let room = max.saturating_sub(self.chars.len() - selected);
            incoming.truncate(room);
        }
        if incoming.is_empty() && !had_selection {
            return false;
        }
        self.delete_selection();
        let at = self.cursor;
        let count = incoming.len();
        for (i, c) in incoming.into_iter().enumerate() {
            self.chars.insert(at + i, c);
        }
        self.cursor = at + count;
        self.anchor = self.cursor;
        true
    }

    fn word_start(&self, from: usize) -> usize {
        let mut i = from.min(self.chars.len());
        while i > 0 && !is_word(self.chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(self.chars[i - 1]) {
            i -= 1;
        }
        i
    }

    // Como en Windows: Ctrl+Derecha va al principio de la palabra siguiente.
    fn word_end(&self, from: usize) -> usize {
        let n = self.chars.len();
        let mut i = from.min(n);
        while i < n && is_word(self.chars[i]) {
            i += 1;
        }
        while i < n && !is_word(self.chars[i]) {
            i += 1;
        }
        i
    }

    /// Retroceso (con `word`, borra una palabra entera). true si cambió algo.
    pub fn backspace(&mut self, word: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let start = if word { self.word_start(self.cursor) } else { self.cursor - 1 };
        self.chars.drain(start..self.cursor);
        self.cursor = start;
        self.anchor = start;
        true
    }

    /// Suprimir (con `word`, borra hasta la palabra siguiente). true si cambió algo.
    pub fn delete_forward(&mut self, word: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.chars.len() {
            return false;
        }
        let end = if word { self.word_end(self.cursor) } else { self.cursor + 1 };
        self.chars.drain(self.cursor..end);
        self.anchor = self.cursor;
        true
    }

    fn move_to(&mut self, target: usize, select: bool) {
        self.cursor = target.min(self.chars.len());
        if !select {
            self.anchor = self.cursor;
        }
    }

    pub fn move_left(&mut self, select: bool, word: bool) {
        if !select && !word {
            if let Some((a, _)) = self.selection() {
                self.move_to(a, false); // con una selección, la flecha la deshace y va a su inicio
                return;
            }
        }
        let target = if word { self.word_start(self.cursor) } else { self.cursor.saturating_sub(1) };
        self.move_to(target, select);
    }

    pub fn move_right(&mut self, select: bool, word: bool) {
        if !select && !word {
            if let Some((_, b)) = self.selection() {
                self.move_to(b, false);
                return;
            }
        }
        let target = if word { self.word_end(self.cursor) } else { self.cursor + 1 };
        self.move_to(target, select);
    }

    pub fn home(&mut self, select: bool) {
        self.move_to(0, select);
    }

    pub fn end(&mut self, select: bool) {
        self.move_to(self.chars.len(), select);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.chars.len();
    }

    /// Para el mouse: pone el cursor en esa posición (con `select`, extiende la selección desde donde estaba el ancla).
    pub fn set_cursor(&mut self, index: usize, select: bool) {
        self.move_to(index, select);
    }

    /// Doble clic: selecciona la palabra (o el grupo de espacios / signos) que está en esa posición.
    pub fn select_word_at(&mut self, index: usize) {
        let n = self.chars.len();
        if n == 0 {
            return;
        }
        let i = index.min(n - 1);
        let word = is_word(self.chars[i]);
        let mut start = i;
        while start > 0 && is_word(self.chars[start - 1]) == word {
            start -= 1;
        }
        let mut end = i + 1;
        while end < n && is_word(self.chars[end]) == word {
            end += 1;
        }
        self.anchor = start;
        self.cursor = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escribe_en_el_cursor_y_descarta_los_caracteres_de_control() {
        let mut e = TextEditor::new("");
        assert!(e.insert("Hola"));
        assert!(e.insert(" "));
        assert!(e.insert("mun\ndo\t\r"));
        assert_eq!(e.text(), "Hola mundo");
        assert_eq!(e.cursor(), 10);
        assert!(!e.insert("\n")); // solo control: no cambia nada
        assert_eq!(e.text(), "Hola mundo");

        e.move_left(false, false);
        e.move_left(false, false);
        e.insert("X");
        assert_eq!(e.text(), "Hola munXdo");
        assert_eq!(e.cursor(), 9);
    }

    #[test]
    fn los_acentos_y_las_enies_cuentan_como_un_caracter() {
        let mut e = TextEditor::new("camión ñandú");
        assert_eq!(e.len(), 12);
        e.backspace(false);
        assert_eq!(e.text(), "camión ñand");
        e.home(false);
        e.delete_forward(false);
        assert_eq!(e.text(), "amión ñand");
        assert!(e.insert("¿Qué? 😀"));
        assert_eq!(e.text(), "¿Qué? 😀amión ñand");
    }

    #[test]
    fn la_seleccion_se_reemplaza_al_escribir() {
        let mut e = TextEditor::new("uno dos tres");
        e.set_cursor(4, false);
        e.set_cursor(7, true);
        assert_eq!(e.selection(), Some((4, 7)));
        assert_eq!(e.selected_text(), "dos");
        e.insert("2");
        assert_eq!(e.text(), "uno 2 tres");
        assert_eq!(e.selection(), None);
        assert_eq!(e.cursor(), 5);

        e.select_all();
        assert_eq!(e.selected_text(), "uno 2 tres");
        assert!(e.backspace(false));
        assert!(e.is_empty());
        assert!(!e.backspace(false)); // ya no hay nada
        assert!(!e.delete_forward(false));
    }

    #[test]
    fn mover_con_flechas_y_con_shift() {
        let mut e = TextEditor::new("abcdef");
        e.home(false);
        e.move_right(true, false);
        e.move_right(true, false);
        assert_eq!(e.selection(), Some((0, 2)));
        e.move_right(false, false); // sin shift, la flecha deshace la selección y va al final de ella
        assert_eq!((e.cursor(), e.selection()), (2, None));
        e.move_left(true, false);
        assert_eq!(e.selection(), Some((1, 2)));
        e.move_left(false, false); // deshace y va al inicio de la selección
        assert_eq!((e.cursor(), e.selection()), (1, None));
        e.end(true);
        assert_eq!(e.selection(), Some((1, 6)));
        e.home(true);
        assert_eq!(e.selection(), Some((0, 1)));
    }

    #[test]
    fn mover_y_borrar_por_palabras() {
        let mut e = TextEditor::new("uno dos  tres");
        e.home(false);
        e.move_right(false, true);
        assert_eq!(e.cursor(), 4); // principio de "dos"
        e.move_right(false, true);
        assert_eq!(e.cursor(), 9); // principio de "tres"
        e.move_left(false, true);
        assert_eq!(e.cursor(), 4);

        e.end(false);
        e.backspace(true);
        assert_eq!(e.text(), "uno dos  ");
        e.backspace(true);
        assert_eq!(e.text(), "uno ");
        e.home(false);
        e.delete_forward(true);
        assert_eq!(e.text(), "");
    }

    #[test]
    fn limite_de_largo_y_pegado() {
        let mut e = TextEditor::new("");
        e.max_len = Some(5);
        e.insert("abcdefgh");
        assert_eq!(e.text(), "abcde");
        assert!(!e.insert("z")); // sin lugar
        e.set_cursor(1, false);
        e.set_cursor(3, true);
        e.insert("XYZ12"); // reemplaza 2 caracteres, entran 2 más: "a" + "XY" + "de" = 5
        assert_eq!(e.text(), "aXYde");

        let mut e = TextEditor::new("0123456789");
        e.max_len = Some(4);
        e.set_text("0123456789");
        assert_eq!(e.text(), "0123");
    }

    #[test]
    fn doble_clic_selecciona_la_palabra() {
        let mut e = TextEditor::new("uno dos_x tres");
        e.select_word_at(5);
        assert_eq!(e.selected_text(), "dos_x");
        e.select_word_at(3); // el espacio: selecciona el grupo de espacios
        assert_eq!(e.selected_text(), " ");
        e.select_word_at(100); // más allá del final: la última palabra
        assert_eq!(e.selected_text(), "tres");
        let mut vacio = TextEditor::new("");
        vacio.select_word_at(0);
        assert_eq!(vacio.selection(), None);
    }
}
