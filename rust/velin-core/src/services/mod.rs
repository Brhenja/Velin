pub mod app_info;
pub mod args;
pub mod atomic_file;
pub mod cancel;
pub mod curseforge_api;
pub mod custom_jar;
pub mod dpi;
pub mod file_downloader;
pub mod font_choices;
pub mod game_launcher;
pub mod http;
pub mod ids;
pub mod instances;
pub mod java_args_builder;
pub mod java_info;
pub mod java_manager;
pub mod language;
pub mod launch_log;
pub mod loader_versions;
pub mod minecraft_downloader;
pub mod mod_list_view;
pub mod modrinth_api;
pub mod parallel;
pub mod paths;
pub mod platform;
pub mod settings;
pub mod system_info;
pub mod themes;
pub mod version_compare;
pub mod zip_util;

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

    /// Un servidor HTTP de mentira que responde según la ruta pedida. `routes` recibe la dirección base del servidor (para poder
    /// armar respuestas que apunten a él) y devuelve la tabla (ruta, estado, cuerpo). Una ruta que no está responde 404.
    pub fn start_router(routes: impl FnOnce(&str) -> Vec<(String, u16, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{}", port);
        let table = routes(&base);
        std::thread::spawn(move || {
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
                let request = String::from_utf8_lossy(&received).to_string();
                let path = request.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_string();
                let (status, body) = match table.iter().find(|(p, _, _)| *p == path) {
                    Some((_, status, body)) => (*status, body.clone()),
                    None => (404, Vec::new()),
                };
                let head = format!("HTTP/1.1 {} Respuesta\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", status, body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        base
    }
}
