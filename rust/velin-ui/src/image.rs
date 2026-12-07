//! Una imagen RGBA en memoria (para el ícono de la barra de título). Sin decodificadores: el ícono de Velin viene ya como bytes crudos.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    /// R, G, B, A por píxel, fila por fila.
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    /// `None` si la cantidad de bytes no corresponde a `width` x `height` x 4.
    pub fn from_rgba(width: usize, height: usize, rgba: Vec<u8>) -> Option<RgbaImage> {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            return None;
        }
        Some(RgbaImage { width, height, rgba })
    }

    /// El ícono de Velin (el de `Assets\velin.ico`, en 64 x 64).
    pub fn velin_icon() -> RgbaImage {
        RgbaImage::from_rgba(64, 64, include_bytes!("../assets/velin-icon-64.rgba").to_vec()).expect("el ícono incluido tiene 64 x 64 x 4 bytes")
    }

    fn texel(&self, x: i32, y: i32) -> (f32, f32, f32, f32) {
        let x = x.clamp(0, self.width as i32 - 1) as usize;
        let y = y.clamp(0, self.height as i32 - 1) as usize;
        let i = (y * self.width + x) * 4;
        let a = self.rgba[i + 3] as f32;
        // Premultiplicado: así los píxeles transparentes no "manchan" los bordes al mezclar.
        (self.rgba[i] as f32 * a / 255.0, self.rgba[i + 1] as f32 * a / 255.0, self.rgba[i + 2] as f32 * a / 255.0, a)
    }

    /// Color (premultiplicado) y alfa en la posición (u, v) de la imagen, interpolando entre los 4 píxeles vecinos.
    pub fn sample_premultiplied(&self, u: f32, v: f32) -> (f32, f32, f32, f32) {
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let t00 = self.texel(x0, y0);
        let t10 = self.texel(x0 + 1, y0);
        let t01 = self.texel(x0, y0 + 1);
        let t11 = self.texel(x0 + 1, y0 + 1);
        let mix = |a: f32, b: f32, c: f32, d: f32| (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy;
        (mix(t00.0, t10.0, t01.0, t11.0), mix(t00.1, t10.1, t01.1, t11.1), mix(t00.2, t10.2, t01.2, t11.2), mix(t00.3, t10.3, t01.3, t11.3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_icono_de_velin_esta_completo_y_no_es_todo_transparente() {
        let icon = RgbaImage::velin_icon();
        assert_eq!((icon.width, icon.height, icon.rgba.len()), (64, 64, 64 * 64 * 4));
        assert!(icon.rgba.chunks(4).any(|p| p[3] > 200), "tiene que haber píxeles opacos");
        assert!(icon.rgba.chunks(4).any(|p| p[3] == 0), "y también transparentes (las esquinas)");
    }

    #[test]
    fn los_bytes_tienen_que_coincidir_con_el_tamano() {
        assert!(RgbaImage::from_rgba(2, 2, vec![0; 16]).is_some());
        assert!(RgbaImage::from_rgba(2, 2, vec![0; 15]).is_none());
        assert!(RgbaImage::from_rgba(0, 2, Vec::new()).is_none());
    }

    #[test]
    fn el_muestreo_interpola_y_respeta_el_alfa() {
        // 2 x 1: un píxel rojo opaco y uno transparente.
        let img = RgbaImage::from_rgba(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).unwrap();
        let (r, g, _, a) = img.sample_premultiplied(0.0, 0.0);
        assert_eq!((r, g, a), (255.0, 0.0, 255.0));
        let (r, g, _, a) = img.sample_premultiplied(1.0, 0.0);
        assert_eq!((r, g, a), (0.0, 0.0, 0.0)); // el transparente no aporta verde
        let (_, _, _, a) = img.sample_premultiplied(0.5, 0.0);
        assert!((a - 127.5).abs() < 0.01);
    }
}
