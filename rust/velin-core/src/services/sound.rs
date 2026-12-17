//! El sonido del clic. Solo WAV (sin librerías de decodificación): se lee el archivo, se le aplica el volumen a las muestras y se
//! reproduce desde la memoria. En Windows suena con `PlaySound` (winmm); en los demás sistemas todavía no suena (queda para el port a Linux).
//!
//! En Windows los clics se superponen: se usan varias voces de `waveOut` (winmm), sin hilos ni librerías. Si el formato no se puede
//! abrir así, se toca con `PlaySound`, que corta el sonido anterior.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// El sonido que trae Velin (el mismo `click.wav` de la versión en C#).
pub const BUILT_IN_CLICK: &[u8] = include_bytes!("../../../../Velin/Assets/click.wav");

/// El segundo sonido que trae Velin, y el valor de `ClickSoundPath` que lo elige ("" es el primero).
pub const BUILT_IN_CLICK_2: &[u8] = include_bytes!("../../../../Velin/Assets/click2.wav");
pub const SECOND_CLICK: &str = "builtin:2";
pub const BUILT_IN_CLICK_3: &[u8] = include_bytes!("../../../../Velin/Assets/click3.wav");
pub const THIRD_CLICK: &str = "builtin:3";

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

/// Copia del WAV sin el silencio del principio y del final, para que el clic suene apenas se toca. Solo PCM de 16 bits; lo demás
/// (o un archivo todo en silencio) queda igual.
pub fn trim_silence(bytes: &[u8]) -> Vec<u8> {
    let Some(info) = parse_wav(bytes).filter(|i| i.format == 1 && i.bits == 16 && i.channels > 0) else {
        return bytes.to_vec();
    };
    let data = &bytes[info.data_start..info.data_start + info.data_len];
    let frame = usize::from(info.channels) * 2;
    let level = |s: &[u8]| i32::from(i16::from_le_bytes([s[0], s[1]])).abs();
    // "Silencio" es menos del 2 % del pico del propio archivo.
    let threshold = (data.chunks_exact(2).map(level).max().unwrap_or(0) / 50).max(32);
    let loud = |f: &[u8]| f.chunks_exact(2).any(|s| level(s) > threshold);
    let Some(first) = data.chunks_exact(frame).position(loud) else {
        return bytes.to_vec();
    };
    let last = data.chunks_exact(frame).rposition(loud).unwrap_or(first);
    // Un margen mínimo (1 ms antes, 5 ms después) para no cortar el golpe ni la cola.
    let ms = info.sample_rate as usize / 1000;
    let start = first.saturating_sub(ms) * frame;
    let end = (last + 1 + 5 * ms).min(data.len() / frame) * frame;
    let body = &data[start..end];
    let mut out = Vec::with_capacity(44 + body.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + body.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&info.channels.to_le_bytes());
    out.extend_from_slice(&info.sample_rate.to_le_bytes());
    out.extend_from_slice(&info.sample_rate.wrapping_mul(frame as u32).to_le_bytes());
    out.extend_from_slice(&(frame as u16).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// Los WAV guardados en la carpeta de sonidos, por nombre.
pub fn saved_sounds(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().map_or(false, |x| x.eq_ignore_ascii_case("wav")))
        .collect();
    found.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    found
}

/// Guarda una copia del WAV elegido en la carpeta de sonidos y devuelve dónde quedó. Si ya estaba, no lo duplica; si hay otro
/// distinto con el mismo nombre, le agrega un número.
pub fn import_sound(dir: &Path, source: &Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(source).map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
    if parse_wav(&bytes).is_none() {
        return Err("Ese archivo no es un WAV que Velin pueda usar.".to_string());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("No se pudo guardar el sonido: {e}"))?;
    let stem = source.file_stem().map_or_else(|| "sonido".to_string(), |s| s.to_string_lossy().to_string());
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem}.wav") } else { format!("{stem} ({n}).wav") };
        let target = dir.join(name);
        if !target.exists() {
            std::fs::write(&target, &bytes).map_err(|e| format!("No se pudo guardar el sonido: {e}"))?;
            return Ok(target);
        }
        if std::fs::read(&target).map_or(false, |old| old == bytes) {
            return Ok(target);
        }
        n += 1;
    }
}

/// Lo que se va a tocar: el archivo elegido (o el que trae Velin si no hay uno o no se puede leer) con el volumen aplicado.
pub fn prepare_click(custom_path: &str, volume_percent: i32) -> Vec<u8> {
    let path = custom_path.trim();
    let bytes = if path == SECOND_CLICK {
        Some(BUILT_IN_CLICK_2.to_vec())
    } else if path == THIRD_CLICK {
        Some(BUILT_IN_CLICK_3.to_vec())
    } else if path.is_empty() {
        None
    } else {
        std::fs::read(path).ok().filter(|b| parse_wav(b).is_some())
    };
    with_volume(&trim_silence(bytes.as_deref().unwrap_or(BUILT_IN_CLICK)), volume_percent)
}

/// Reproduce sonidos. Guarda el último sonido armado (y los anteriores por un rato) porque Windows lee de la memoria mientras suena.
#[derive(Default)]
pub struct ClickPlayer {
    current: Mutex<Option<Arc<Vec<u8>>>>,
    /// Qué se preparó la última vez (ruta y volumen).
    chosen: Mutex<Option<(String, i32)>>,
    retired: Mutex<Vec<Arc<Vec<u8>>>>,
    #[cfg(windows)]
    voices: Mutex<voices::Voices>,
}

impl ClickPlayer {
    pub fn new() -> ClickPlayer {
        ClickPlayer::default()
    }

    /// Arma el sonido con el archivo y el volumen de los ajustes (se llama al arrancar y cuando cambian).
    pub fn set(&self, custom_path: &str, volume_percent: i32) {
        // Volver a prepararlo cortaría el clic que está sonando: solo si cambió algo.
        {
            let mut chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner());
            let wanted = Some((custom_path.to_string(), volume_percent));
            if *chosen == wanted {
                return;
            }
            *chosen = wanted;
        }
        let new = Arc::new(prepare_click(custom_path, volume_percent));
        // Las voces abiertas apuntan al sonido anterior: se cierran y se vuelven a abrir al tocar.
        #[cfg(windows)]
        self.voices.lock().unwrap_or_else(|e| e.into_inner()).clear();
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
            #[cfg(windows)]
            if self.voices.lock().unwrap_or_else(|e| e.into_inner()).play(&sound) {
                return;
            }
            play_memory(&sound);
        }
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

#[cfg(windows)]
mod voices {
    use super::{parse_wav, Arc};

    /// Cuántos clics pueden sonar a la vez; con más, se reinicia el más viejo.
    const MAX_VOICES: usize = 8;
    const WAVE_MAPPER: u32 = u32::MAX;
    const WHDR_DONE: u32 = 1;

    /// `WAVEFORMATEX`.
    #[repr(C)]
    struct WaveFormat {
        tag: u16,
        channels: u16,
        rate: u32,
        bytes_per_second: u32,
        block_align: u16,
        bits: u16,
        extra: u16,
    }

    /// `WAVEHDR`.
    #[repr(C)]
    struct WaveHeader {
        data: *const u8,
        length: u32,
        recorded: u32,
        user: usize,
        flags: u32,
        loops: u32,
        next: *mut WaveHeader,
        reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutOpen(out: *mut isize, device: u32, format: *const WaveFormat, callback: usize, instance: usize, flags: u32) -> u32;
        fn waveOutPrepareHeader(out: isize, header: *mut WaveHeader, size: u32) -> u32;
        fn waveOutUnprepareHeader(out: isize, header: *mut WaveHeader, size: u32) -> u32;
        fn waveOutWrite(out: isize, header: *mut WaveHeader, size: u32) -> u32;
        fn waveOutReset(out: isize) -> u32;
        fn waveOutClose(out: isize) -> u32;
    }

    const HEADER_SIZE: u32 = std::mem::size_of::<WaveHeader>() as u32;

    /// Una salida de audio abierta con el sonido ya cargado. La cabecera va en un `Box` porque Windows guarda su dirección.
    struct Voice {
        out: isize,
        header: Box<WaveHeader>,
        _sound: Arc<Vec<u8>>,
    }

    impl Voice {
        fn open(sound: &Arc<Vec<u8>>) -> Option<Voice> {
            let info = parse_wav(sound).filter(|i| i.format == 1)?;
            let block_align = info.channels.checked_mul(info.bits / 8)?;
            let format = WaveFormat {
                tag: 1,
                channels: info.channels,
                rate: info.sample_rate,
                bytes_per_second: info.sample_rate.checked_mul(u32::from(block_align))?,
                block_align,
                bits: info.bits,
                extra: 0,
            };
            let data = sound.get(info.data_start..info.data_start + info.data_len)?;
            let mut header = Box::new(WaveHeader {
                data: data.as_ptr(),
                length: u32::try_from(data.len()).ok()?,
                recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: std::ptr::null_mut(),
                reserved: 0,
            });
            let mut out = 0isize;
            // SAFETY: las estructuras son válidas; el audio y la cabecera viven en la `Voice` hasta que se cierra.
            unsafe {
                if waveOutOpen(&mut out, WAVE_MAPPER, &format, 0, 0, 0) != 0 {
                    return None;
                }
                if waveOutPrepareHeader(out, &mut *header, HEADER_SIZE) != 0 {
                    waveOutClose(out);
                    return None;
                }
            }
            Some(Voice { out, header, _sound: sound.clone() })
        }

        fn finished(&self) -> bool {
            // SAFETY: Windows cambia `flags` por su cuenta: se lee como volátil.
            unsafe { std::ptr::read_volatile(&self.header.flags) & WHDR_DONE != 0 }
        }

        /// Toca desde el principio. false si la salida ya no sirve (por ejemplo se desconectó el dispositivo).
        fn start(&mut self) -> bool {
            // SAFETY: la salida está abierta y la cabecera preparada.
            unsafe {
                waveOutReset(self.out);
                waveOutWrite(self.out, &mut *self.header, HEADER_SIZE) == 0
            }
        }
    }

    impl Drop for Voice {
        fn drop(&mut self) {
            // SAFETY: después de `waveOutReset` Windows ya no usa la cabecera ni el audio.
            unsafe {
                waveOutReset(self.out);
                waveOutUnprepareHeader(self.out, &mut *self.header, HEADER_SIZE);
                waveOutClose(self.out);
            }
        }
    }

    /// Las voces abiertas, de la usada hace más tiempo a la más reciente.
    #[derive(Default)]
    pub struct Voices(Vec<Voice>);

    impl Voices {
        pub fn clear(&mut self) {
            self.0.clear();
        }

        /// Usa una voz libre; si no hay, abre otra; si ya están todas, reinicia la más vieja. false = no se pudo.
        pub fn play(&mut self, sound: &Arc<Vec<u8>>) -> bool {
            let voice = match self.0.iter().position(Voice::finished) {
                Some(i) => Some(self.0.remove(i)),
                None if self.0.len() < MAX_VOICES => Voice::open(sound),
                None => None,
            };
            let Some(mut voice) = voice.or_else(|| (!self.0.is_empty()).then(|| self.0.remove(0))) else {
                return false;
            };
            if !voice.start() {
                self.0.clear();
                return false;
            }
            self.0.push(voice);
            true
        }
    }
}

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
        assert!(parse_wav(BUILT_IN_CLICK_3).is_some());
        assert_eq!(prepare_click(THIRD_CLICK, 100), trim_silence(BUILT_IN_CLICK_3));
        assert_eq!(prepare_click(SECOND_CLICK, 100), trim_silence(BUILT_IN_CLICK_2));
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
    fn saca_el_silencio_de_las_puntas() {
        // A 44100 Hz el margen es de 44 muestras antes y 220 después.
        let mut samples = vec![0i16; 1000];
        samples.push(8000);
        samples.extend(vec![0i16; 1000]);
        let trimmed = samples_of(&trim_silence(&wav(&samples)));
        assert_eq!((trimmed.len(), trimmed[44]), (44 + 1 + 220, 8000));
        // Todo en silencio: queda como estaba.
        let mute = wav(&[0; 10]);
        assert_eq!(trim_silence(&mute), mute);
    }

    #[test]
    fn guarda_los_sonidos_sin_duplicarlos() {
        let dir = temp_dir("guardados");
        let source = dir.join("mio.wav");
        std::fs::write(&source, wav(&[1, 2])).unwrap();
        let store = dir.join("sounds");
        let first = import_sound(&store, &source).unwrap();
        assert_eq!(import_sound(&store, &source).unwrap(), first);
        std::fs::write(&source, wav(&[3, 4])).unwrap();
        let second = import_sound(&store, &source).unwrap();
        assert_ne!(first, second);
        assert_eq!(saved_sounds(&store).len(), 2);
        std::fs::write(&source, b"no").unwrap();
        assert!(import_sound(&store, &source).is_err());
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
        assert_eq!(de_velin, trim_silence(BUILT_IN_CLICK));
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
        player.set("", 0); // volumen 0: silencioso, pero no falla
        // Muchos clics seguidos tampoco (con o sin placa de sonido).
        for _ in 0..30 {
            player.play();
        }
    }
}
