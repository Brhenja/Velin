//! El sonido del clic. Solo WAV (sin librerías de decodificación): se lee el archivo, se le aplica el volumen a las muestras y se
//! reproduce desde la memoria. En Windows suena con `PlaySound` (winmm); en los demás sistemas todavía no suena (queda para el port a Linux).
//!
//! Límite conocido: `PlaySound` toca de a un sonido por vez (un clic nuevo corta al anterior). El C# mezcla varios a la vez; eso queda
//! para más adelante.

use std::sync::{Arc, Mutex};

/// El sonido que trae Velin (el mismo `click.wav` de la versión en C#).
pub const BUILT_IN_CLICK: &[u8] = include_bytes!("../../../../Velin/Assets/click.wav");

/// El segundo sonido que trae Velin, y el valor de `ClickSoundPath` que lo elige ("" es el primero).
pub const BUILT_IN_CLICK_2: &[u8] = include_bytes!("../../../../Velin/Assets/click2.wav");
pub const SECOND_CLICK: &str = "builtin:2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavInfo {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits: u16,
    /// 1 = PCM entero (el único formato al que se le puede cambiar el volumen).
    pub format: u16,
    pub data_start: usize,
    pub data_len: usize,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Lee la cabecera de un WAV (`RIFF`/`WAVE`, con los bloques `fmt ` y `data`). `None` si no es un WAV entendible.
pub fn parse_wav(bytes: &[u8]) -> Option<WavInfo> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32_at(bytes, at + 4)? as usize;
        let body = at + 8;
        if id == b"fmt " {
            let format = u16_at(bytes, body)?;
            let channels = u16_at(bytes, body + 2)?;
            let rate = u32_at(bytes, body + 4)?;
            let bits = u16_at(bytes, body + 14)?;
            fmt = Some((format, channels, rate, bits));
        } else if id == b"data" {
            let (format, channels, sample_rate, bits) = fmt?;
            let data_len = size.min(bytes.len().saturating_sub(body));
            return Some(WavInfo { channels, sample_rate, bits, format, data_start: body, data_len });
        }
        // Los bloques se alinean a 2 bytes.
        at = body.checked_add(size)?.checked_add(size & 1)?;
    }
    None
}

/// Copia del WAV con el volumen aplicado (0 a 100). Solo cambia el volumen de los PCM de 16 bits; con otros formatos devuelve el
/// mismo sonido sin tocar (el volumen no se puede aplicar).
pub fn with_volume(bytes: &[u8], volume_percent: i32) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let volume = volume_percent.clamp(0, 100);
    if volume == 100 {
        return out;
    }
    if let Some(info) = parse_wav(bytes) {
        if info.format == 1 && info.bits == 16 {
            let factor = volume as i32;
            let end = info.data_start + info.data_len;
            let mut i = info.data_start;
            while i + 1 < end {
                let sample = i16::from_le_bytes([out[i], out[i + 1]]) as i32;
                let scaled = (sample * factor / 100).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                out[i..i + 2].copy_from_slice(&scaled.to_le_bytes());
                i += 2;
            }
        }
    }
    out
}

/// Lo que se va a tocar: el archivo elegido (o el que trae Velin si no hay uno o no se puede leer) con el volumen aplicado.
pub fn prepare_click(custom_path: &str, volume_percent: i32) -> Vec<u8> {
    if custom_path.trim() == SECOND_CLICK {
        return with_volume(BUILT_IN_CLICK_2, volume_percent);
    }
    let custom = if custom_path.trim().is_empty() { None } else { std::fs::read(custom_path.trim()).ok().filter(|b| parse_wav(b).is_some()) };
    match custom {
        Some(bytes) => with_volume(&bytes, volume_percent),
        None => with_volume(BUILT_IN_CLICK, volume_percent),
    }
}

/// Reproduce sonidos. Guarda el último sonido armado (y los anteriores por un rato) porque Windows lee de la memoria mientras suena.
#[derive(Default)]
pub struct ClickPlayer {
    current: Mutex<Option<Arc<Vec<u8>>>>,
    retired: Mutex<Vec<Arc<Vec<u8>>>>,
}

impl ClickPlayer {
    pub fn new() -> ClickPlayer {
        ClickPlayer::default()
    }

    /// Arma el sonido con el archivo y el volumen de los ajustes (se llama al arrancar y cuando cambian).
    pub fn set(&self, custom_path: &str, volume_percent: i32) {
        let new = Arc::new(prepare_click(custom_path, volume_percent));
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        let mut retired = self.retired.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = current.replace(new) {
            retired.push(old);
            // El que sonaba hace unos cambios ya terminó (un clic dura una fracción de segundo).
            if retired.len() > 4 {
                retired.remove(0);
            }
        }
    }

    /// Toca el sonido ya armado (si todavía no hay ninguno, no hace nada).
    pub fn play(&self) {
        let sound = self.current.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(sound) = sound {
            play_memory(&sound);
        }
    }

    /// Toca una vista previa sin cambiar el sonido guardado (para el botón "Probar" de Ajustes).
    pub fn preview(&self, custom_path: &str, volume_percent: i32) {
        self.set(custom_path, volume_percent);
        self.play();
    }
}

#[cfg(windows)]
fn play_memory(sound: &Arc<Vec<u8>>) {
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u16, module: isize, flags: u32) -> i32;
    }
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    // SAFETY: el búfer vive en `current` (o en `retired` después de un cambio) mientras suena; PlaySound solo lo lee.
    unsafe {
        PlaySoundW(sound.as_ptr() as *const u16, 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(not(windows))]
fn play_memory(_sound: &Arc<Vec<u8>>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::temp_dir;

    /// Un WAV PCM de 16 bits, mono, con estas muestras.
    fn wav(samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&44100u32.to_le_bytes());
        out.extend_from_slice(&88200u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    fn samples_of(bytes: &[u8]) -> Vec<i16> {
        let info = parse_wav(bytes).unwrap();
        bytes[info.data_start..info.data_start + info.data_len].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
    }

    #[test]
    fn lee_la_cabecera_de_un_wav() {
        let bytes = wav(&[1, 2, 3, 4]);
        let info = parse_wav(&bytes).unwrap();
        assert_eq!((info.channels, info.sample_rate, info.bits, info.format, info.data_len), (1, 44100, 16, 1, 8));
        assert_eq!(samples_of(&bytes), vec![1, 2, 3, 4]);
        // Lo que no es un WAV (o está cortado) da None.
        assert!(parse_wav(b"hola").is_none());
        assert!(parse_wav(b"RIFFxxxxWAVE").is_none());
        assert!(parse_wav(&[]).is_none());
    }

    #[test]
    fn el_sonido_que_trae_velin_es_un_wav_valido() {
        let info = parse_wav(BUILT_IN_CLICK).expect("click.wav tiene que ser un WAV");
        assert!(info.data_len > 0 && info.channels >= 1);
        assert!(parse_wav(BUILT_IN_CLICK_2).is_some());
        assert_eq!(prepare_click(SECOND_CLICK, 100), BUILT_IN_CLICK_2.to_vec());
    }

    #[test]
    fn el_volumen_escala_las_muestras_sin_pasarse() {
        let original = wav(&[1000, -1000, 32767, -32768, 0]);
        assert_eq!(samples_of(&with_volume(&original, 100)), vec![1000, -1000, 32767, -32768, 0]);
        assert_eq!(samples_of(&with_volume(&original, 50)), vec![500, -500, 16383, -16384, 0]);
        assert_eq!(samples_of(&with_volume(&original, 0)), vec![0, 0, 0, 0, 0]);
        // Fuera de rango se limita.
        assert_eq!(samples_of(&with_volume(&original, 250)), samples_of(&original));
        assert_eq!(samples_of(&with_volume(&original, -5)), vec![0, 0, 0, 0, 0]);
        // La cabecera no se toca.
        let quieter = with_volume(&original, 30);
        assert_eq!(&quieter[..44], &original[..44]);
        assert_eq!(quieter.len(), original.len());
    }

    #[test]
    fn un_formato_que_no_es_pcm_16_queda_igual() {
        let mut bytes = wav(&[1000, 2000]);
        bytes[34] = 8; // 8 bits por muestra: no se le aplica el volumen
        assert_eq!(with_volume(&bytes, 10), bytes);
        let basura = b"esto no es un wav".to_vec();
        assert_eq!(with_volume(&basura, 10), basura);
    }

    #[test]
    fn elige_el_archivo_propio_o_el_de_velin() {
        let dir = temp_dir("sonido");
        let propio = dir.join("mio.wav");
        std::fs::write(&propio, wav(&[4000, -4000])).unwrap();
        let ruta = propio.to_string_lossy().to_string();
        assert_eq!(samples_of(&prepare_click(&ruta, 100)), vec![4000, -4000]);
        assert_eq!(samples_of(&prepare_click(&ruta, 25)), vec![1000, -1000]);
        // Sin ruta, con una que no existe o con un archivo que no es WAV: el de Velin.
        let de_velin = prepare_click("", 100);
        assert_eq!(de_velin, BUILT_IN_CLICK.to_vec());
        assert_eq!(prepare_click(&dir.join("no-existe.wav").to_string_lossy(), 100), de_velin);
        let falso = dir.join("falso.wav");
        std::fs::write(&falso, b"no soy un wav").unwrap();
        assert_eq!(prepare_click(&falso.to_string_lossy(), 100), de_velin);
    }

    #[test]
    fn el_reproductor_arma_y_toca_sin_fallar() {
        let player = ClickPlayer::new();
        player.play(); // todavía no hay sonido: no hace nada
        for volume in [100, 50, 0, 75, 20, 90] {
            player.set("", volume);
        }
        assert!(player.retired.lock().unwrap().len() <= 4);
        player.preview("", 0); // volumen 0: silencioso, pero no falla
    }
}
