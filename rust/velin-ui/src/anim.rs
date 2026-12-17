//! Animaciones: cortas (≤ 200 ms), desactivables, y sin gastar nada cuando no se mueve nada.

use std::sync::atomic::{AtomicBool, Ordering};

/// Cuánto tarda un botón en iluminarse o apagarse.
pub const HOVER_MS: f32 = 100.0;

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_animations(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn animations_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}
