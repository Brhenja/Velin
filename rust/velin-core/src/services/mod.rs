pub mod app_info;
pub mod args;
pub mod atomic_file;
pub mod curseforge_api;
pub mod dpi;
pub mod file_downloader;
pub mod font_choices;
pub mod http;
pub mod ids;
pub mod instances;
pub mod language;
pub mod mod_list_view;
pub mod modrinth_api;
pub mod paths;
pub mod settings;
pub mod themes;

#[cfg(test)]
pub(crate) mod test_util {
    use std::io::{Read, Write};
    use std::net::TcpListener;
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

    /// Un servidor HTTP de mentira en 127.0.0.1 para probar la red sin internet. Responde a cada pedido con el siguiente
    /// (estado, cuerpo) del plan; cuando se acaba el plan repite el último. Devuelve la dirección base ("http://127.0.0.1:puerto").
    pub fn start_server(plan: Vec<(u16, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut served = 0usize;
            for stream in listener.incoming() {
                let mut stream = match stream {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let mut received: Vec<u8> = Vec::new();
                let mut buffer = [0u8; 4096];
                loop {
                    let read = stream.read(&mut buffer).unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    received.extend_from_slice(&buffer[..read]);
                    if received.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let (status, body) = &plan[served.min(plan.len() - 1)];
                served += 1;
                let head = format!("HTTP/1.1 {} Respuesta\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", status, body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });
        format!("http://127.0.0.1:{}", port)
    }
}
