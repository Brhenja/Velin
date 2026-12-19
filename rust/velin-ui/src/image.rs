//! Una imagen RGBA en memoria: el ícono de la barra de título y las imágenes que llegan de internet (PNG y JPEG).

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

    /// Decodifica un PNG o un JPEG (se reconoce por los primeros bytes) y la achica si pasa de `max_side`, para no gastar memoria.
    /// `None` si el formato no se conoce (por ejemplo WebP) o el archivo está dañado.
    pub fn decode(bytes: &[u8], max_side: usize) -> Option<RgbaImage> {
        Self::try_decode(bytes, max_side).ok()
    }

    /// Como `decode`, pero explica por qué falló.
    pub fn try_decode(bytes: &[u8], max_side: usize) -> Result<RgbaImage, String> {
        let kind = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            "PNG"
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            "JPEG"
        } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            "WebP"
        } else {
            let start: String = bytes.iter().take(4).map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
            return Err(format!("formato no reconocido ({start})"));
        };
        Self::decode_known(bytes, max_side).ok_or_else(|| format!("no se pudo leer el {kind}"))
    }

    fn decode_known(bytes: &[u8], max_side: usize) -> Option<RgbaImage> {
        let image = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            Self::decode_png(bytes)?
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            Self::decode_jpeg(bytes)?
        } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Self::decode_webp(bytes)?
        } else {
            return None;
        };
        Some(image.shrunk_to(max_side.max(1)))
    }

    fn decode_png(bytes: &[u8]) -> Option<RgbaImage> {
        // El tope de memoria por defecto (64 MB) rechaza capturas grandes; acá alcanza con 512 MB.
        let mut decoder = png::Decoder::new_with_limits(std::io::Cursor::new(bytes), png::Limits { bytes: 512 * 1024 * 1024 });
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let mut buffer = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).ok()?;
        let (w, h) = (info.width as usize, info.height as usize);
        let data = &buffer[..info.buffer_size()];
        let mut rgba = Vec::with_capacity(w * h * 4);
        match info.color_type {
            png::ColorType::Rgba => rgba.extend_from_slice(data),
            png::ColorType::Rgb => data.chunks_exact(3).for_each(|p| rgba.extend_from_slice(&[p[0], p[1], p[2], 255])),
            png::ColorType::Grayscale => data.iter().for_each(|&g| rgba.extend_from_slice(&[g, g, g, 255])),
            png::ColorType::GrayscaleAlpha => data.chunks_exact(2).for_each(|p| rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]])),
            png::ColorType::Indexed => return None,
        }
        RgbaImage::from_rgba(w, h, rgba)
    }

    fn decode_webp(bytes: &[u8]) -> Option<RgbaImage> {
        let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        let (w, h) = decoder.dimensions();
        let mut buffer = vec![0u8; decoder.output_buffer_size()?];
        decoder.read_image(&mut buffer).ok()?;
        let rgba = if decoder.has_alpha() { buffer } else { buffer.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
        RgbaImage::from_rgba(w as usize, h as usize, rgba)
    }

    fn decode_jpeg(bytes: &[u8]) -> Option<RgbaImage> {
        let options = zune_jpeg::zune_core::options::DecoderOptions::default().jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::RGBA);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(bytes, options);
        let rgba = decoder.decode().ok()?;
        let (w, h) = decoder.dimensions()?;
        RgbaImage::from_rgba(w, h, rgba)
    }

    /// Una copia con el lado más largo de como mucho `max_side`, promediando bloques de píxeles.
    pub fn shrunk_to(self, max_side: usize) -> RgbaImage {
        let factor = self.width.max(self.height).div_ceil(max_side);
        if factor <= 1 {
            return self;
        }
        let (w, h) = (self.width / factor, self.height / factor);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 4];
                for dy in 0..factor {
                    for dx in 0..factor {
                        let i = ((y * factor + dy) * self.width + x * factor + dx) * 4;
                        (0..4).for_each(|c| sum[c] += u32::from(self.rgba[i + c]));
                    }
                }
                let n = (factor * factor) as u32;
                rgba.extend(sum.iter().map(|s| (s / n) as u8));
            }
        }
        RgbaImage { width: w.max(1), height: h.max(1), rgba }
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

#[cfg(test)]
mod decode_tests {
    use super::*;

    #[test]
    fn un_png_chico_se_decodifica_y_se_achica() {
        // PNG de 2 x 2 (rojo, verde, azul, blanco), armado a mano con el codificador de la propia librería.
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]).unwrap();
        }
        let image = RgbaImage::decode(&bytes, 100).unwrap();
        assert_eq!((image.width, image.height, &image.rgba[..4]), (2, 2, &[255u8, 0, 0, 255][..]));
        let small = image.shrunk_to(1);
        assert_eq!((small.width, small.height), (1, 1));
        assert!(RgbaImage::decode(b"RIFFxxxxWEBP", 100).is_none());
        // WebP: se arma con el codificador de la propia librería (sin pérdida) y se lee de vuelta.
        let mut webp = Vec::new();
        image_webp::WebPEncoder::new(&mut webp).encode(&[10, 20, 30, 255, 40, 50, 60, 255], 2, 1, image_webp::ColorType::Rgba8).unwrap();
        let back = RgbaImage::decode(&webp, 100).unwrap();
        assert_eq!((back.width, back.height, &back.rgba[..4]), (2, 1, &[10u8, 20, 30, 255][..]));
    }
}
