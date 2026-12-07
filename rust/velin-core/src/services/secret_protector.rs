//! Cómo se cifran en disco los tokens de las cuentas (`accounts.json`). En Windows se usa DPAPI (solo tu usuario de Windows puede
//! leerlos), igual que la versión en C#: el mismo archivo sirve en las dos. Otros sistemas necesitan su propia implementación (el
//! llavero del sistema); hasta entonces no se pueden guardar cuentas de Microsoft ahí, y se dice claro.

// Solo la usan DPAPI (Windows) y el protector de pruebas.
#[cfg(any(windows, test))]
use super::base64;

pub trait SecretProtector: Send + Sync {
    /// Texto -> texto cifrado en base64 (`""` si no hay nada que cifrar).
    fn protect(&self, plain: &str) -> Result<String, String>;
    /// Lo inverso. `""` si el texto está vacío o no se puede descifrar (por ejemplo, lo cifró otro usuario).
    fn unprotect(&self, protected_b64: &str) -> String;
}

/// El cifrado que corresponde a este sistema.
#[cfg(windows)]
pub fn system_protector() -> Box<dyn SecretProtector> {
    Box::new(DpapiProtector)
}

/// El cifrado que corresponde a este sistema.
#[cfg(not(windows))]
pub fn system_protector() -> Box<dyn SecretProtector> {
    Box::new(UnsupportedProtector)
}

/// Para los sistemas que todavía no tienen cifrado: no guarda nada en texto plano.
pub struct UnsupportedProtector;

impl SecretProtector for UnsupportedProtector {
    fn protect(&self, plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        Err("Todavía no hay forma de guardar cuentas de Microsoft de manera segura en este sistema (falta el llavero). Las cuentas offline sí funcionan.".to_string())
    }

    fn unprotect(&self, _protected_b64: &str) -> String {
        String::new()
    }
}

#[cfg(windows)]
pub struct DpapiProtector;

#[cfg(windows)]
mod dpapi {
    use std::ffi::c_void;

    #[repr(C)]
    pub struct DataBlob {
        pub cb_data: u32,
        pub pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        pub fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        pub fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }
}

#[cfg(windows)]
impl SecretProtector for DpapiProtector {
    fn protect(&self, plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let bytes = plain.as_bytes();
        let input = dpapi::DataBlob { cb_data: bytes.len() as u32, pb_data: bytes.as_ptr() as *mut u8 };
        let mut output = dpapi::DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };
        // SAFETY: `input` apunta a `bytes` (vivo durante la llamada, DPAPI no lo modifica) y `output` es una estructura válida.
        let ok = unsafe { dpapi::CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 0, &mut output) };
        if ok == 0 || output.pb_data.is_null() {
            return Err("Windows no pudo cifrar la sesión de la cuenta (DPAPI).".to_string());
        }
        // SAFETY: DPAPI devolvió `cb_data` bytes válidos en `pb_data`; se copian y se libera la memoria que reservó Windows.
        let data = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize).to_vec() };
        unsafe {
            dpapi::LocalFree(output.pb_data as *mut std::ffi::c_void);
        }
        Ok(base64::encode(&data))
    }

    fn unprotect(&self, protected_b64: &str) -> String {
        if protected_b64.is_empty() {
            return String::new();
        }
        let mut data = match base64::decode(protected_b64) {
            Some(d) if !d.is_empty() => d,
            _ => return String::new(),
        };
        let input = dpapi::DataBlob { cb_data: data.len() as u32, pb_data: data.as_mut_ptr() };
        let mut output = dpapi::DataBlob { cb_data: 0, pb_data: std::ptr::null_mut() };
        // SAFETY: igual que en `protect`; la descripción opcional no se pide (null).
        let ok = unsafe { dpapi::CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 0, &mut output) };
        if ok == 0 || output.pb_data.is_null() {
            return String::new();
        }
        let plain = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize).to_vec() };
        unsafe {
            dpapi::LocalFree(output.pb_data as *mut std::ffi::c_void);
        }
        String::from_utf8(plain).unwrap_or_default()
    }
}

/// Para las pruebas: reversible y sin depender del sistema (NO cifra de verdad).
#[cfg(test)]
pub(crate) struct TestProtector;

#[cfg(test)]
impl SecretProtector for TestProtector {
    fn protect(&self, plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let scrambled: Vec<u8> = plain.bytes().map(|b| b ^ 0x5A).collect();
        Ok(base64::encode(&scrambled))
    }

    fn unprotect(&self, protected_b64: &str) -> String {
        match base64::decode(protected_b64) {
            Some(bytes) => String::from_utf8(bytes.into_iter().map(|b| b ^ 0x5A).collect()).unwrap_or_default(),
            None => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_protector_de_prueba_va_y_vuelve() {
        let p = TestProtector;
        let coded = p.protect("token-secreto ñ").unwrap();
        assert!(!coded.contains("secreto"));
        assert_eq!(p.unprotect(&coded), "token-secreto ñ");
        assert_eq!(p.protect("").unwrap(), "");
        assert_eq!(p.unprotect(""), "");
        assert_eq!(p.unprotect("***"), "");
    }

    #[test]
    fn sin_cifrado_no_se_guarda_nada_en_texto_plano() {
        let p = UnsupportedProtector;
        assert_eq!(p.protect("").unwrap(), "");
        assert!(p.protect("token").unwrap_err().contains("llavero"));
        assert_eq!(p.unprotect("lo-que-sea"), "");
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_cifra_y_descifra_con_el_usuario_de_windows() {
        let p = DpapiProtector;
        let plain = "eyJhbGciOi... token largo con acentos é ñ y € ".repeat(20);
        let coded = p.protect(&plain).unwrap();
        assert_ne!(coded, plain);
        assert!(!coded.contains("eyJhbGci"));
        assert_eq!(p.unprotect(&coded), plain);
        assert_eq!(p.protect("").unwrap(), "");
        assert_eq!(p.unprotect(""), "");
        assert_eq!(p.unprotect("esto no es base64 válido!!"), "");
        assert_eq!(p.unprotect(&base64::encode(b"bytes que DPAPI no cifro")), "");
    }

    #[test]
    fn el_del_sistema_se_puede_crear() {
        let p = system_protector();
        assert_eq!(p.protect("").unwrap(), "");
    }
}
