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
}

impl<'a> Canvas<'a> {
    /// `width` y `height` en píxeles reales; `scale` = píxeles por unidad lógica (1.0 al 100 %, 1.5 al 150 %...).
    pub fn new(pixels: &'a mut [u32], width: usize, height: usize, scale: f32) -> Canvas<'a> {
        // Si el búfer es más corto de lo esperado, se limita la altura para no salirse nunca.
        let height = if width == 0 { 0 } else { height.min(pixels.len() / width) };
        let scale = if scale > 0.0 { scale } else { 1.0 };
        Canvas { pixels, width, height, scale, clip: (0, 0, width as i32, height as i32) }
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

    /// Limita el dibujo a un rectángulo (en unidades lógicas); `None` lo saca. Sirve para las listas con scroll.
    pub fn set_clip(&mut self, rect: Option<Rect>) {
        self.clip = match rect {
            None => (0, 0, self.width as i32, self.height as i32),
            Some(r) => {
                let x0 = ((r.x * self.scale).floor() as i32).clamp(0, self.width as i32);
                let y0 = ((r.y * self.scale).floor() as i32).clamp(0, self.height as i32);
                let x1 = ((r.right() * self.scale).ceil() as i32).clamp(0, self.width as i32);
                let y1 = ((r.bottom() * self.scale).ceil() as i32).clamp(0, self.height as i32);
                (x0, y0, x1.max(x0), y1.max(y0))
            }
        };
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
        self.paint_rounded(rect, radius, |_, _| color, None);
    }

    /// Degradado vertical (de `top` arriba a `bottom` abajo).
    pub fn fill_rounded_gradient(&mut self, rect: Rect, radius: f32, top: Color, bottom: Color) {
        let y0 = rect.y * self.scale;
        let height = (rect.h * self.scale).max(1.0);
        self.paint_rounded(
            rect,
            radius,
            move |_, py| top.mix(bottom, ((py as f32 + 0.5 - y0) / height).clamp(0.0, 1.0)).with_alpha(top.a),
            None,
        );
    }

    /// Solo el borde (un aro) de un rectángulo redondeado. `width` en unidades lógicas.
    pub fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        let w_px = (width * self.scale).max(1.0);
        self.paint_rounded(rect, radius, |_, _| color, Some(w_px));
    }

    // Recorre los píxeles del rectángulo y pinta cada uno con su cobertura (bordes suaves por distancia al contorno).
    // `ring` = Some(grosor en píxeles) pinta solo el aro.
    fn paint_rounded<F>(&mut self, rect: Rect, radius: f32, color_at: F, ring: Option<f32>)
    where
        F: Fn(i32, i32) -> Color,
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

        let half_w = (x1 - x0) / 2.0;
        let half_h = (y1 - y0) / 2.0;
        let center_x = x0 + half_w;
        let center_y = y0 + half_h;

        for py in py_start..py_end {
            for px in px_start..px_end {
                let fx = px as f32 + 0.5;
                let fy = py as f32 + 0.5;
                // Distancia con signo al rectángulo redondeado (negativa adentro).
                let qx = (fx - center_x).abs() - (half_w - r);
                let qy = (fy - center_y).abs() - (half_h - r);
                let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;

                let mut coverage = (0.5 - dist).clamp(0.0, 1.0);
                if let Some(width) = ring {
                    coverage *= (dist + width + 0.5).clamp(0.0, 1.0);
                }
                if coverage > 0.0 {
                    let color = color_at(px, py);
                    let index = py as usize * self.width + px as usize;
                    self.pixels[index] = blend(self.pixels[index], color, coverage);
                }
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
}
