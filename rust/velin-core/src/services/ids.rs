use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

/// 32 caracteres hexadecimales al azar (como `Guid.ToString("N")` en C#). No es un UUID de verdad: sirve de identificador.
pub fn new_guid_n() -> String {
    let a = RandomState::new().build_hasher().finish();
    let b = RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", a, b)
}
