use crate::color::{blend, Color};

/// Un rectángulo en unidades lógicas (las que usa la interfaz; el `Canvas` las multiplica por la escala de la pantalla).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    /// El rectángulo más chico que contiene a los dos.
    pub fn union(&self, other: &Rect) -> Rect {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());
        Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }

    /// Achica el rectángulo `d` por cada lado.
    pub fn inset(&self, d: f32) -> Rect {
        Rect { x: self.x + d, y: self.y + d, w: (self.w - 2.0 * d).max(0.0), h: (self.h - 2.0 * d).max(0.0) }
    }
}

/// Superficie de dibujo sobre un búfer de píxeles 0x00RRGGBB (por ejemplo el de la ventana). No reserva memoria propia:
/// dibuja directo en el búfer que le pasan.
pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: usize,
    height: usize,
    scale: f32,
    clip: (i32, i32, i32, i32),
    clip_stack: Vec<(i32, i32, i32, i32)>,
}

impl<'a> Canvas<'a> {
    /// `width` y `height` en píxeles reales; `scale` = píxeles por unidad lógica (1.0 al 100 %, 1.5 al 150 %...).
    pub fn new(pixels: &'a mut [u32], width: usize, height: usize, scale: f32) -> Canvas<'a> {
        // Si el búfer es más corto de lo esperado, se limita la altura para no salirse nunca.
        let height = if width == 0 { 0 } else { height.min(pixels.len() / width) };
        let scale = if scale > 0.0 { scale } else { 1.0 };
        Canvas { pixels, width, height, scale, clip: (0, 0, width as i32, height as i32), clip_stack: Vec::new() }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// El color de un píxel real (para pruebas). 0 si está fuera.
    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return 0;
        }
        self.pixels[y as usize * self.width + x as usize]
    }

    // El rectángulo (unidades lógicas) pasado a píxeles reales, sin salirse del lienzo.
    fn rect_to_clip(&self, r: Rect) -> (i32, i32, i32, i32) {
        let x0 = ((r.x * self.scale).floor() as i32).clamp(0, self.width as i32);
        let y0 = ((r.y * self.scale).floor() as i32).clamp(0, self.height as i32);
        let x1 = ((r.right() * self.scale).ceil() as i32).clamp(0, self.width as i32);
        let y1 = ((r.bottom() * self.scale).ceil() as i32).clamp(0, self.height as i32);
        (x0, y0, x1.max(x0), y1.max(y0))
    }

    /// Limita el dibujo a un rectángulo (en unidades lógicas); `None` lo saca (todo el lienzo).
    pub fn set_clip(&mut self, rect: Option<Rect>) {
        self.clip_stack.clear();
        self.clip = match rect {
            None => (0, 0, self.width as i32, self.height as i32),
            Some(r) => self.rect_to_clip(r),
        };
    }

    /// Limita el dibujo a la intersección entre el recorte actual y `rect`. Se deshace con `pop_clip`.
    pub fn push_clip(&mut self, rect: Rect) {
        self.clip_stack.push(self.clip);
        let r = self.rect_to_clip(rect);
        let x0 = r.0.max(self.clip.0);
        let y0 = r.1.max(self.clip.1);
        let x1 = r.2.min(self.clip.2).max(x0);
        let y1 = r.3.min(self.clip.3).max(y0);
        self.clip = (x0, y0, x1, y1);
    }

    pub fn pop_clip(&mut self) {
        if let Some(previous) = self.clip_stack.pop() {
            self.clip = previous;
        }
    }

    /// El recorte actual en píxeles reales: (x0, y0, x1, y1), con x1 e y1 excluidos.
    pub fn clip_bounds(&self) -> (i32, i32, i32, i32) {
        self.clip
    }

    /// Pinta todo el recorte actual con un color (valores exactos, sin bordes suaves).
    pub fn fill_clip(&mut self, color: Color) {
        let (x0, y0, x1, y1) = self.clip;
        if x1 <= x0 {
            return;
        }
        let value = color.to_u32();
        for y in y0..y1 {
            let base = y as usize * self.width;
            for p in &mut self.pixels[base + x0 as usize..base + x1 as usize] {
                *p = value;
            }
        }
    }

    pub fn clear(&mut self, color: Color) {
        let value = color.to_u32();
        for p in self.pixels.iter_mut() {
            *p = value;
        }
    }

    /// Pinta un píxel real respetando el recorte. `coverage` 0.0 a 1.0.
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color, coverage: f32) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        if x < cx0 || y < cy0 || x >= cx1 || y >= cy1 {
            return;
        }
        let index = y as usize * self.width + x as usize;
        self.pixels[index] = blend(self.pixels[index], color, coverage);
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.fill_rounded_rect(rect, 0.0, color);
    }

    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        self.paint_rounded(rect, radius, |_| color, None);
    }

    /// Degradado vertical (de `top` arriba a `bottom` abajo).
    pub fn fill_rounded_gradient(&mut self, rect: Rect, radius: f32, top: Color, bottom: Color) {
        let y0 = rect.y * self.scale;
        let height = (rect.h * self.scale).max(1.0);
        self.paint_rounded(
            rect,
            radius,
            move |py| top.mix(bottom, ((py as f32 + 0.5 - y0) / height).clamp(0.0, 1.0)).with_alpha(top.a),
            None,
        );
    }

    /// Solo el borde (un aro) de un rectángulo redondeado. `width` en unidades lógicas.
    pub fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        let w_px = (width * self.scale).max(1.0);
        self.paint_rounded(rect, radius, |_| color, Some(w_px));
    }

    /// Una línea con puntas redondeadas y bordes suaves (para tildes, flechitas, etc.). Coordenadas y grosor en unidades lógicas.
    pub fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, color: Color) {
        let s = self.scale;
        let (ax, ay, bx, by) = (x0 * s, y0 * s, x1 * s, y1 * s);
        let half = (width * s).max(1.0) / 2.0;
        let (cx0, cy0, cx1, cy1) = self.clip;
        let px_start = ((ax.min(bx) - half - 1.0).floor() as i32).max(cx0);
        let px_end = ((ax.max(bx) + half + 1.0).ceil() as i32).min(cx1);
        let py_start = ((ay.min(by) - half - 1.0).floor() as i32).max(cy0);
        let py_end = ((ay.max(by) + half + 1.0).ceil() as i32).min(cy1);
        let (dx, dy) = (bx - ax, by - ay);
        let length_sq = dx * dx + dy * dy;
        for py in py_start..py_end {
            for px in px_start..px_end {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                // Distancia del centro del píxel al segmento.
                let t = if length_sq <= f32::EPSILON { 0.0 } else { (((fx - ax) * dx + (fy - ay) * dy) / length_sq).clamp(0.0, 1.0) };
                let dist = (fx - (ax + t * dx)).hypot(fy - (ay + t * dy));
                let coverage = (0.5 - (dist - half)).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    let index = py as usize * self.width + px as usize;
                    self.pixels[index] = blend(self.pixels[index], color, coverage);
                }
            }
        }
    }

    // Pinta un rectángulo redondeado. El color puede cambiar de una fila a otra (degradado) pero no dentro de una fila.
    // `ring` = Some(grosor en píxeles) pinta solo el aro.
    //
    // Para no gastar CPU: el interior (lo que está lejos de los bordes y las esquinas) se rellena de corrido, sin calcular
    // distancias; las cuentas de borde suave solo se hacen en los pocos píxeles de las orillas.
    fn paint_rounded<F>(&mut self, rect: Rect, radius: f32, color_for_row: F, ring: Option<f32>)
    where
        F: Fn(i32) -> Color,
    {
        let s = self.scale;
        let x0 = rect.x * s;
        let y0 = rect.y * s;
        let x1 = rect.right() * s;
        let y1 = rect.bottom() * s;
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let r = (radius * s).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);

        let (cx0, cy0, cx1, cy1) = self.clip;
        let px_start = (x0.floor() as i32).max(cx0);
        let px_end = (x1.ceil() as i32).min(cx1);
        let py_start = (y0.floor() as i32).max(cy0);
        let py_end = (y1.ceil() as i32).min(cy1);
        if px_end <= px_start || py_end <= py_start {
            return;
        }

        let geometry = Geometry { cx: (x0 + x1) / 2.0, cy: (y0 + y1) / 2.0, half_w: (x1 - x0) / 2.0, half_h: (y1 - y0) / 2.0, r };
        let coverage_at = |px: i32, py: i32| -> f32 {
            let outer = sdf_coverage(&geometry, px as f32 + 0.5, py as f32 + 0.5);
            match ring {
                Some(width) => {
                    let dist = sdf_distance(&geometry, px as f32 + 0.5, py as f32 + 0.5);
                    outer * (dist + width + 0.5).clamp(0.0, 1.0)
                }
                None => outer,
            }
        };

        // Zona interior: píxeles cuyo centro está a más de `inset` de cualquier orilla (cobertura total, o nula en un aro).
        let inset = r + 1.0 + ring.unwrap_or(0.0);
        let band_top = y0 + inset;
        let band_bottom = y1 - inset;
        let span_left = x0 + inset;
        let span_right = x1 - inset;

        for py in py_start..py_end {
            let color = color_for_row(py);
            let fy = py as f32 + 0.5;
            let base = py as usize * self.width;

            // Tramo [x_a, x_b) de esta fila que es interior (si lo hay).
            let (mut x_a, mut x_b) = (px_end, px_end);
            if fy >= band_top && fy <= band_bottom && span_right >= span_left {
                let a = ((span_left - 0.5).ceil() as i32).max(px_start);
                let b = (((span_right - 0.5).floor() as i32) + 1).min(px_end);
                if b > a {
                    x_a = a;
                    x_b = b;
                }
            }

            for px in px_start..x_a {
                let coverage = coverage_at(px, py);
                if coverage > 0.0 {
                    let index = base + px as usize;
                    self.pixels[index] = blend(self.pixels[index], color, coverage);
                }
            }
            if x_b > x_a && ring.is_none() {
                if color.a == 255 {
                    let value = color.to_u32();
                    for p in &mut self.pixels[base + x_a as usize..base + x_b as usize] {
                        *p = value;
                    }
                } else {
                    for p in &mut self.pixels[base + x_a as usize..base + x_b as usize] {
                        *p = blend(*p, color, 1.0);
                    }
                }
            }
            for px in x_b..px_end {
                let coverage = coverage_at(px, py);
                if coverage > 0.0 {
                    let index = base + px as usize;
                    self.pixels[index] = blend(self.pixels[index], color, coverage);
                }
            }
        }
    }
}

// Datos de un rectángulo redondeado (en píxeles reales) para calcular la distancia a su contorno.
struct Geometry {
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    r: f32,
}

// Distancia con signo al contorno (negativa adentro, 0 en el borde, positiva afuera).
fn sdf_distance(g: &Geometry, fx: f32, fy: f32) -> f32 {
    let qx = (fx - g.cx).abs() - (g.half_w - g.r);
    let qy = (fy - g.cy).abs() - (g.half_h - g.r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - g.r
}

// Cuánto del píxel (centro en fx, fy) queda dentro del rectángulo redondeado: 0.0 a 1.0.
fn sdf_coverage(g: &Geometry, fx: f32, fy: f32) -> f32 {
    (0.5 - sdf_distance(g, fx, fy)).clamp(0.0, 1.0)
}


// ───────────── Primitivas para los íconos, el fondo y la barra de título ─────────────

/// ¿El punto (x, y) está dentro del polígono? (regla par-impar)
fn point_in_polygon(points: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (xi, yi) = points[i];
        let (xj, yj) = points[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

impl<'a> Canvas<'a> {
    /// Rellena la zona de recorte actual (o todo, si no hay recorte) con un degradé diagonal a 45° (de arriba a la izquierda hacia abajo
    /// a la derecha) calculado sobre la ventana ENTERA: el mismo fondo que pinta la versión en C#. Como depende solo de la posición,
    /// redibujar una parte da exactamente lo mismo que redibujar todo.
    pub fn fill_window_gradient(&mut self, from: Color, to: Color) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        let (x0, x1) = (cx0.max(0) as usize, (cx1.max(0) as usize).min(self.width));
        let (y0, y1) = (cy0.max(0) as usize, (cy1.max(0) as usize).min(self.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // El color depende solo de x + y: se calcula una vez por diagonal y cada fila es una copia.
        let colors = self.gradient_colors(from, to, x0 + y0, x1 + y1);
        let width = self.width;
        for py in y0..y1 {
            let row = py * width;
            let start = py - y0;
            self.pixels[row + x0..row + x1].copy_from_slice(&colors[start..start + (x1 - x0)]);
        }
    }

    /// Los colores del degradé para las diagonales `first..end`.
    fn gradient_colors(&self, from: Color, to: Color, first: usize, end: usize) -> Vec<u32> {
        let total = (self.width as f32 + self.height as f32).max(1.0);
        (first..end).map(|d| from.mix(to, (d as f32 + 1.0) / total).to_u32()).collect()
    }

    /// Tapa lo dibujado con el fondo de la ventana, con `alpha` (0 = nada, 255 = todo): para que algo aparezca de a poco.
    pub fn veil_window_gradient(&mut self, rect: Rect, from: Color, to: Color, alpha: u8) {
        let total = (self.width as f32 + self.height as f32).max(1.0) / self.scale();
        // Franjas finas: un color por franja alcanza, porque dura una fracción de segundo.
        let mut y = rect.y;
        while y < rect.bottom() {
            let h = (rect.bottom() - y).min(8.0);
            let t = (rect.x + rect.w / 2.0 + y + h / 2.0) / total;
            self.fill_rect(Rect::new(rect.x, y, rect.w, h), from.mix(to, t).with_alpha(alpha));
            y += h;
        }
    }

    /// Polígono relleno con bordes suaves (sirve para formas chicas como los íconos). Coordenadas en unidades lógicas.
    pub fn fill_polygon(&mut self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        let s = self.scale;
        let pts: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x * s, y * s)).collect();
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(x, y) in &pts {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let (cx0, cy0, cx1, cy1) = self.clip;
        let px0 = (min_x.floor() as i32).max(cx0);
        let px1 = (max_x.ceil() as i32).min(cx1);
        let py0 = (min_y.floor() as i32).max(cy0);
        let py1 = (max_y.ceil() as i32).min(cy1);
        const N: i32 = 4; // 4 x 4 muestras por píxel
        for py in py0..py1 {
            for px in px0..px1 {
                let mut inside = 0;
                for sy in 0..N {
                    for sx in 0..N {
                        let fx = px as f32 + (sx as f32 + 0.5) / N as f32;
                        let fy = py as f32 + (sy as f32 + 0.5) / N as f32;
                        if point_in_polygon(&pts, fx, fy) {
                            inside += 1;
                        }
                    }
                }
                if inside > 0 {
                    self.blend_pixel(px, py, color, inside as f32 / (N * N) as f32);
                }
            }
        }
    }

    /// Círculo relleno. Coordenadas y radio en unidades lógicas.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        self.paint_circle(cx, cy, radius, None, color);
    }

    /// Aro (el borde de un círculo) de grosor `width`, centrado sobre la circunferencia.
    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, width: f32, color: Color) {
        self.paint_circle(cx, cy, radius, Some(width), color);
    }

    fn paint_circle(&mut self, cx: f32, cy: f32, radius: f32, stroke: Option<f32>, color: Color) {
        let s = self.scale;
        let (cx, cy, r) = (cx * s, cy * s, radius * s);
        let half = stroke.map(|w| (w * s).max(1.0) / 2.0);
        let reach = r + half.unwrap_or(0.0) + 1.0;
        let (cx0, cy0, cx1, cy1) = self.clip;
        let px0 = ((cx - reach).floor() as i32).max(cx0);
        let px1 = ((cx + reach).ceil() as i32).min(cx1);
        let py0 = ((cy - reach).floor() as i32).max(cy0);
        let py1 = ((cy + reach).ceil() as i32).min(cy1);
        for py in py0..py1 {
            for px in px0..px1 {
                let d = (px as f32 + 0.5 - cx).hypot(py as f32 + 0.5 - cy);
                let coverage = match half {
                    None => r - d + 0.5,
                    Some(h) => h - (d - r).abs() + 0.5,
                };
                let coverage = coverage.clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend_pixel(px, py, color, coverage);
                }
            }
        }
    }

    /// Dibuja una imagen RGBA escalada para que ocupe `dest` (unidades lógicas), con suavizado.
    pub fn draw_image(&mut self, image: &crate::image::RgbaImage, dest: Rect) {
        let s = self.scale;
        let (x0, y0, x1, y1) = (dest.x * s, dest.y * s, dest.right() * s, dest.bottom() * s);
        if x1 <= x0 || y1 <= y0 || image.width == 0 || image.height == 0 {
            return;
        }
        let (cx0, cy0, cx1, cy1) = self.clip;
        let px0 = (x0.floor() as i32).max(cx0);
        let px1 = (x1.ceil() as i32).min(cx1);
        let py0 = (y0.floor() as i32).max(cy0);
        let py1 = (y1.ceil() as i32).min(cy1);
        for py in py0..py1 {
            for px in px0..px1 {
                // 2 x 2 muestras dentro del píxel (promedia al achicar).
                let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for (ox, oy) in [(0.25f32, 0.25f32), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let u = (px as f32 + ox - x0) / (x1 - x0) * image.width as f32 - 0.5;
                    let v = (py as f32 + oy - y0) / (y1 - y0) * image.height as f32 - 0.5;
                    let (sr, sg, sb, sa) = image.sample_premultiplied(u, v);
                    r += sr;
                    g += sg;
                    b += sb;
                    a += sa;
                }
                let a = a / 4.0; // 0 a 255
                if a <= 0.0 {
                    continue;
                }
                // Los canales vienen premultiplicados por el alfa: se vuelven a "desmultiplicar" para pintar.
                let back = |c: f32| (c / 4.0 * 255.0 / a).round().clamp(0.0, 255.0) as u8;
                self.blend_pixel(px, py, Color::rgb(back(r), back(g), back(b)), (a / 255.0).clamp(0.0, 1.0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONDO: Color = Color::rgb(10, 20, 30);
    const ROJO: Color = Color::rgb(255, 0, 0);

    fn buffer(w: usize, h: usize) -> Vec<u32> {
        vec![FONDO.to_u32(); w * h]
    }

    #[test]
    fn rect_contiene_y_se_achica() {
        let r = Rect::new(10.0, 20.0, 100.0, 50.0);
        assert!(r.contains(10.0, 20.0) && r.contains(109.9, 69.9));
        assert!(!r.contains(110.0, 30.0) && !r.contains(50.0, 70.0) && !r.contains(9.0, 30.0));
        assert_eq!(r.inset(5.0), Rect::new(15.0, 25.0, 90.0, 40.0));
        assert_eq!(Rect::new(0.0, 0.0, 4.0, 4.0).inset(10.0).w, 0.0);
    }

    #[test]
    fn limpia_y_rellena_un_rectangulo_exacto() {
        let mut b = buffer(20, 20);
        let mut c = Canvas::new(&mut b, 20, 20, 1.0);
        c.fill_rect(Rect::new(5.0, 5.0, 10.0, 10.0), ROJO);
        assert_eq!(c.pixel(5, 5), ROJO.to_u32());
        assert_eq!(c.pixel(14, 14), ROJO.to_u32());
        assert_eq!(c.pixel(4, 5), FONDO.to_u32());
        assert_eq!(c.pixel(15, 14), FONDO.to_u32());
        c.clear(Color::rgb(1, 2, 3));
        assert_eq!(c.pixel(7, 7), 0x010203);
    }

    #[test]
    fn la_escala_multiplica_las_unidades() {
        let mut b = buffer(40, 40);
        let mut c = Canvas::new(&mut b, 40, 40, 2.0);
        c.fill_rect(Rect::new(5.0, 5.0, 10.0, 10.0), ROJO); // en píxeles reales: de 10 a 30
        assert_eq!(c.pixel(10, 10), ROJO.to_u32());
        assert_eq!(c.pixel(29, 29), ROJO.to_u32());
        assert_eq!(c.pixel(9, 10), FONDO.to_u32());
        assert_eq!(c.pixel(30, 29), FONDO.to_u32());
    }

    #[test]
    fn las_esquinas_redondeadas_dejan_el_fondo() {
        let mut b = buffer(40, 40);
        let mut c = Canvas::new(&mut b, 40, 40, 1.0);
        c.fill_rounded_rect(Rect::new(0.0, 0.0, 40.0, 40.0), 10.0, ROJO);
        assert_eq!(c.pixel(20, 20), ROJO.to_u32()); // el centro está lleno
        assert_eq!(c.pixel(0, 0), FONDO.to_u32()); // la esquina queda vacía
        assert_eq!(c.pixel(20, 0), ROJO.to_u32()); // el medio del borde, lleno
    }

    #[test]
    fn el_recorte_limita_el_dibujo() {
        let mut b = buffer(20, 20);
        let mut c = Canvas::new(&mut b, 20, 20, 1.0);
        c.set_clip(Some(Rect::new(0.0, 0.0, 10.0, 20.0)));
        c.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0), ROJO);
        assert_eq!(c.pixel(9, 5), ROJO.to_u32());
        assert_eq!(c.pixel(10, 5), FONDO.to_u32());
        c.set_clip(None);
        c.fill_rect(Rect::new(10.0, 0.0, 10.0, 20.0), ROJO);
        assert_eq!(c.pixel(15, 5), ROJO.to_u32());
    }

    #[test]
    fn degradado_vertical() {
        let mut b = buffer(10, 100);
        let mut c = Canvas::new(&mut b, 10, 100, 1.0);
        c.fill_rounded_gradient(Rect::new(0.0, 0.0, 10.0, 100.0), 0.0, Color::rgb(0, 0, 0), Color::rgb(200, 200, 200));
        let arriba = c.pixel(5, 0) & 0xFF;
        let medio = c.pixel(5, 50) & 0xFF;
        let abajo = c.pixel(5, 99) & 0xFF;
        assert!(arriba < 5, "{arriba}");
        assert!((medio as i32 - 100).abs() <= 4, "{medio}");
        assert!(abajo > 195, "{abajo}");
    }

    #[test]
    fn el_borde_deja_el_centro_sin_tocar() {
        let mut b = buffer(40, 40);
        let mut c = Canvas::new(&mut b, 40, 40, 1.0);
        c.stroke_rounded_rect(Rect::new(0.0, 0.0, 40.0, 40.0), 6.0, 2.0, ROJO);
        assert_eq!(c.pixel(20, 20), FONDO.to_u32());
        assert_eq!(c.pixel(20, 0), ROJO.to_u32());
        assert_eq!(c.pixel(0, 20), ROJO.to_u32());
        assert_eq!(c.pixel(20, 5), FONDO.to_u32());
    }

    #[test]
    fn dibujar_fuera_del_lienzo_no_rompe_nada() {
        let mut b = buffer(10, 10);
        let mut c = Canvas::new(&mut b, 10, 10, 1.0);
        c.fill_rect(Rect::new(-50.0, -50.0, 200.0, 200.0), ROJO);
        c.blend_pixel(-1, -1, ROJO, 1.0);
        c.blend_pixel(100, 100, ROJO, 1.0);
        assert_eq!(c.pixel(0, 0), ROJO.to_u32());
        assert_eq!(c.pixel(-3, 4), 0);

        // Un búfer más corto de lo que dicen el ancho y el alto: se limita, sin salirse.
        let mut corto = vec![0u32; 25];
        let c = Canvas::new(&mut corto, 10, 10, 1.0);
        assert_eq!(c.height(), 2);
    }

    // Referencia lenta: la misma cuenta píxel por píxel, sin atajos. Los atajos tienen que dar exactamente lo mismo.
    fn referencia(w: usize, h: usize, scale: f32, rect: Rect, radius: f32, color: Color, ring: Option<f32>) -> Vec<u32> {
        let mut out = buffer(w, h);
        let x0 = rect.x * scale;
        let y0 = rect.y * scale;
        let x1 = rect.right() * scale;
        let y1 = rect.bottom() * scale;
        let r = (radius * scale).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        let g = Geometry { cx: (x0 + x1) / 2.0, cy: (y0 + y1) / 2.0, half_w: (x1 - x0) / 2.0, half_h: (y1 - y0) / 2.0, r };
        for py in 0..h {
            for px in 0..w {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                let mut coverage = sdf_coverage(&g, fx, fy);
                if let Some(width) = ring {
                    coverage *= (sdf_distance(&g, fx, fy) + width + 0.5).clamp(0.0, 1.0);
                }
                if coverage > 0.0 {
                    out[py * w + px] = blend(out[py * w + px], color, coverage);
                }
            }
        }
        out
    }

    #[test]
    fn los_atajos_dan_lo_mismo_que_la_cuenta_pixel_por_pixel() {
        let casos: [(Rect, f32, f32); 6] = [
            (Rect::new(3.0, 4.0, 60.0, 40.0), 0.0, 1.0),
            (Rect::new(3.5, 4.25, 60.0, 40.0), 5.0, 1.0),
            (Rect::new(0.0, 0.0, 80.0, 70.0), 12.0, 1.0),
            (Rect::new(5.0, 5.0, 3.0, 3.0), 4.0, 1.0),
            (Rect::new(2.0, 3.0, 50.0, 30.0), 5.0, 1.5),
            (Rect::new(-10.0, -5.0, 100.0, 90.0), 8.0, 2.0),
        ];
        for (rect, radius, scale) in casos {
            let (w, h) = ((90.0 * scale) as usize, (80.0 * scale) as usize);
            for color in [ROJO, Color::rgba(0, 0, 255, 100)] {
                let mut b = buffer(w, h);
                Canvas::new(&mut b, w, h, scale).fill_rounded_rect(rect, radius, color);
                assert_eq!(b, referencia(w, h, scale, rect, radius, color, None), "relleno {rect:?} r={radius} escala={scale}");

                let mut b = buffer(w, h);
                Canvas::new(&mut b, w, h, scale).stroke_rounded_rect(rect, radius, 2.0, color);
                assert_eq!(b, referencia(w, h, scale, rect, radius, color, Some(2.0 * scale)), "borde {rect:?} r={radius} escala={scale}");
            }
        }
    }

    #[test]
    fn recortes_anidados_y_union_de_rectangulos() {
        let mut b = buffer(40, 40);
        let mut c = Canvas::new(&mut b, 40, 40, 1.0);
        c.push_clip(Rect::new(0.0, 0.0, 20.0, 40.0));
        c.push_clip(Rect::new(10.0, 0.0, 20.0, 40.0)); // la intersección es x de 10 a 20
        assert_eq!(c.clip_bounds(), (10, 0, 20, 40));
        c.fill_clip(ROJO);
        assert_eq!(c.pixel(9, 5), FONDO.to_u32());
        assert_eq!(c.pixel(10, 5), ROJO.to_u32());
        assert_eq!(c.pixel(19, 5), ROJO.to_u32());
        assert_eq!(c.pixel(20, 5), FONDO.to_u32());
        c.pop_clip();
        assert_eq!(c.clip_bounds(), (0, 0, 20, 40));
        c.pop_clip();
        assert_eq!(c.clip_bounds(), (0, 0, 40, 40));
        c.pop_clip(); // de más: no pasa nada
        assert_eq!(c.clip_bounds(), (0, 0, 40, 40));

        let u = Rect::new(0.0, 0.0, 10.0, 10.0).union(&Rect::new(20.0, 5.0, 10.0, 10.0));
        assert_eq!(u, Rect::new(0.0, 0.0, 30.0, 15.0));
    }

    // ── Primitivas nuevas ──

    #[test]
    fn el_degrade_del_fondo_va_de_una_punta_a_la_otra_y_el_parcial_es_igual_al_completo() {
        let (from, to) = (Color::rgb(0x3B, 0x27, 0x14), Color::rgb(0x6B, 0x44, 0x23));
        for scale in [1.0f32, 1.5] {
            let (w, h) = ((200.0 * scale) as usize, (100.0 * scale) as usize);
            let mut full = vec![0u32; w * h];
            {
                let mut c = Canvas::new(&mut full, w, h, scale);
                c.fill_window_gradient(from, to);
            }
            // Arriba a la izquierda es casi `from` y abajo a la derecha casi `to`; en el medio, una mezcla.
            assert!(full[0] == from.to_u32() || full[0] == from.mix(to, 0.01).to_u32());
            let last = full[w * h - 1];
            assert!(last == to.to_u32() || last == to.mix(from, 0.01).to_u32());
            let mid = full[(h / 2) * w + w / 2];
            assert_ne!(mid, full[0]);
            assert_ne!(mid, last);
            // Siempre se aclara hacia la derecha y hacia abajo.
            assert!(full[10 * w + 100] != full[10 * w + 10]);

            // Redibujar solo un recorte da exactamente los mismos píxeles que el dibujo completo.
            let mut partial = vec![0u32; w * h];
            {
                let mut c = Canvas::new(&mut partial, w, h, scale);
                c.fill_window_gradient(from, to);
            }
            let mut again = partial.clone();
            {
                let mut c = Canvas::new(&mut again, w, h, scale);
                c.push_clip(Rect::new(40.0, 20.0, 80.0, 40.0));
                c.fill_window_gradient(from, to);
                c.pop_clip();
            }
            assert!(again == full, "escala {scale}");
        }
    }

    #[test]
    fn un_poligono_pinta_adentro_y_no_afuera() {
        let mut buffer = vec![0u32; 40 * 40];
        {
            let mut c = Canvas::new(&mut buffer, 40, 40, 1.0);
            c.fill_polygon(&[(5.0, 5.0), (35.0, 5.0), (5.0, 35.0)], Color::rgb(255, 0, 0));
        }
        let at = |x: usize, y: usize| buffer[y * 40 + x];
        assert_eq!(at(10, 10), 0x00FF0000); // adentro
        assert_eq!(at(30, 30), 0); // del otro lado de la diagonal
        assert_eq!(at(2, 2), 0); // afuera
        let borde = at(19, 20); // cortado por la diagonal: cobertura parcial
        assert!(borde != 0 && borde != 0x00FF0000, "{borde:#x}");
        // Menos de tres puntos no es un polígono.
        let mut vacio = vec![0u32; 16];
        Canvas::new(&mut vacio, 4, 4, 1.0).fill_polygon(&[(0.0, 0.0), (3.0, 3.0)], Color::rgb(255, 0, 0));
        assert!(vacio.iter().all(|&p| p == 0));
    }

    #[test]
    fn el_circulo_relleno_y_el_aro() {
        let mut buffer = vec![0u32; 40 * 40];
        {
            let mut c = Canvas::new(&mut buffer, 40, 40, 1.0);
            c.fill_circle(10.0, 10.0, 6.0, Color::rgb(0, 255, 0));
            c.stroke_circle(28.0, 28.0, 8.0, 2.0, Color::rgb(0, 0, 255));
        }
        let at = |x: usize, y: usize| buffer[y * 40 + x];
        assert_eq!(at(10, 10), 0x0000FF00);
        assert_eq!(at(1, 1), 0);
        assert_eq!(at(28, 28), 0, "el aro tiene el centro vacío");
        assert_ne!(at(28 + 8, 28), 0, "y el borde pintado");
        assert_eq!(at(39, 28), 0);
    }

    #[test]
    fn una_imagen_se_dibuja_en_su_lugar_y_respeta_la_transparencia() {
        // 2 x 2: rojo opaco, transparente / transparente, azul opaco.
        let img = crate::image::RgbaImage::from_rgba(2, 2, vec![255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255]).unwrap();
        let mut buffer = vec![0x00101010u32; 20 * 20];
        {
            let mut c = Canvas::new(&mut buffer, 20, 20, 1.0);
            c.draw_image(&img, Rect::new(5.0, 5.0, 10.0, 10.0));
        }
        let at = |x: usize, y: usize| buffer[y * 20 + x];
        assert_eq!(at(6, 6), 0x00FF0000);
        assert_eq!(at(13, 13), 0x000000FF);
        assert_eq!(at(13, 6), 0x00101010, "lo transparente deja ver el fondo");
        assert_eq!(at(2, 2), 0x00101010, "afuera no se toca");
    }
}
