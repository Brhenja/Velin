pub mod args;
pub mod atomic_file;
pub mod dpi;
pub mod font_choices;
pub mod ids;
pub mod instances;
pub mod language;
pub mod mod_list_view;
pub mod paths;
pub mod settings;
pub mod themes;

#[cfg(test)]
pub(crate) mod test_util {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Una carpeta temporal vacía y única para cada prueba.
    pub fn temp_dir(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("velin-core-test-{}-{}-{}", std::process::id(), tag, n));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `Velin/Assets` del repo (idiomas y temas reales, compartidos con la versión en C#).
    pub fn repo_assets() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("Velin").join("Assets")
    }
}
