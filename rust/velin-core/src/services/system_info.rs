//! Datos de la PC que sirven para recomendar cuánta RAM darle a Minecraft y para elegir los flags de Java.
//! Es el equivalente de `SystemInfo.cs`. Sin dependencias: en Windows se llama a `GlobalMemoryStatusEx` (kernel32) y en Linux se lee
//! `/proc/meminfo`. En otros sistemas no hay dato (`None`) y el resto del código lo tolera.

/// Memoria física de la PC en MB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryInfo {
    pub total_mb: i64,
    pub free_mb: i64,
}

/// La memoria de esta PC, o `None` si no se pudo saber.
pub fn memory() -> Option<MemoryInfo> {
    read_memory()
}

/// Cantidad de núcleos (hilos) que ve el sistema; como mínimo 1.
pub fn cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Recomendado: hasta la mitad de la RAM de la PC (mínimo 1024 MB), en múltiplos de 512.
pub fn recommended_max_ram_mb(memory: MemoryInfo) -> i32 {
    let half = (memory.total_mb / 2).clamp(0, i32::MAX as i64) as i32;
    (half / 512 * 512).max(1024)
}

/// Lee el texto de `/proc/meminfo` (`MemTotal: 16384000 kB`, `MemAvailable: ...`). Si falta `MemAvailable` usa `MemFree`.
/// Está fuera del `cfg` a propósito para poder probarla en cualquier sistema.
pub fn parse_meminfo(text: &str) -> Option<MemoryInfo> {
    fn kb_of(text: &str, key: &str) -> Option<i64> {
        for line in text.lines() {
            if let Some(rest) = line.trim().strip_prefix(key) {
                if let Some(rest) = rest.trim_start().strip_prefix(':') {
                    let digits: String = rest.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
                    return digits.parse::<i64>().ok();
                }
            }
        }
        None
    }
    let total_kb = kb_of(text, "MemTotal")?;
    let free_kb = kb_of(text, "MemAvailable").or_else(|| kb_of(text, "MemFree")).unwrap_or(0);
    Some(MemoryInfo { total_mb: total_kb / 1024, free_mb: free_kb / 1024 })
}

#[cfg(windows)]
fn read_memory() -> Option<MemoryInfo> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // SAFETY: `status` es una estructura válida con `length` bien puesto, que es lo que pide la API.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return None;
    }
    Some(MemoryInfo { total_mb: (status.total_phys / 1_048_576) as i64, free_mb: (status.avail_phys / 1_048_576) as i64 })
}

#[cfg(target_os = "linux")]
fn read_memory() -> Option<MemoryInfo> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_meminfo(&text)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn read_memory() -> Option<MemoryInfo> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_ram_recomendada_es_la_mitad_en_multiplos_de_512_con_minimo_1024() {
        let de = |total_mb: i64| recommended_max_ram_mb(MemoryInfo { total_mb, free_mb: 0 });
        assert_eq!(de(16384), 8192);
        assert_eq!(de(8192), 4096);
        assert_eq!(de(6000), 2560); // la mitad es 3000: baja al múltiplo de 512 (2560)
        assert_eq!(de(4096), 2048);
        assert_eq!(de(2048), 1024);
        assert_eq!(de(1000), 1024); // nunca menos de 1024
        assert_eq!(de(0), 1024);
        assert_eq!(de(i64::MAX), 2_147_483_136); // no se desborda: es el último múltiplo de 512 que entra en un i32
    }

    #[test]
    fn lee_el_meminfo_de_linux() {
        let text = "MemTotal:       16384000 kB\nMemFree:          500000 kB\nMemAvailable:    8192000 kB\nBuffers:          100 kB\n";
        assert_eq!(parse_meminfo(text), Some(MemoryInfo { total_mb: 16000, free_mb: 8000 }));
        // Sin MemAvailable (kernels viejos) se usa MemFree.
        let viejo = "MemTotal: 2048000 kB\nMemFree: 1024000 kB\n";
        assert_eq!(parse_meminfo(viejo), Some(MemoryInfo { total_mb: 2000, free_mb: 1000 }));
        // MemTotal no se confunde con otras claves que empiezan igual.
        assert_eq!(parse_meminfo("MemTotalAlgo: 5 kB\n"), None);
        assert_eq!(parse_meminfo(""), None);
        assert_eq!(parse_meminfo("MemTotal: x kB\n"), None);
    }

    #[test]
    fn esta_pc_tiene_nucleos_y_en_windows_y_linux_se_sabe_la_memoria() {
        assert!(cores() >= 1);
        if cfg!(any(windows, target_os = "linux")) {
            let memory = memory().expect("en Windows y Linux se debe poder leer la memoria");
            assert!(memory.total_mb > 0);
            assert!(memory.free_mb >= 0 && memory.free_mb <= memory.total_mb);
        }
    }
}
