use std::fmt;
use std::io::Read;
use std::time::Duration;

use serde::de::DeserializeOwned;

use super::app_info;
use crate::models::AppSettings;

/// Error de red: `status` es el código HTTP cuando el servidor respondió con un error (404, 403...), o None si ni siquiera hubo respuesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpError {
    pub status: Option<u16>,
    pub message: String,
}

impl HttpError {
    pub fn other(message: impl Into<String>) -> HttpError {
        HttpError { status: None, message: message.into() }
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for HttpError {}

fn convert(error: ureq::Error) -> HttpError {
    match error {
        ureq::Error::Status(code, _response) => HttpError {
            status: Some(code),
            message: format!("el servidor respondió con el error {}", code),
        },
        ureq::Error::Transport(transport) => HttpError { status: None, message: transport.to_string() },
    }
}

/// Cliente HTTP de Velin: manda siempre el User-Agent de Velin y respeta el proxy de los ajustes.
/// Es barato de clonar (comparte las conexiones).
#[derive(Clone)]
pub struct HttpClient {
    agent: ureq::Agent,
}

impl HttpClient {
    pub fn new() -> HttpClient {
        HttpClient::build(None)
    }

    /// Con proxy (`host` y `port`). Un proxy inválido se ignora.
    pub fn with_proxy(host: &str, port: i32) -> HttpClient {
        let proxy = if !host.trim().is_empty() && port > 0 && port < 65536 {
            ureq::Proxy::new(format!("{}:{}", host.trim(), port)).ok()
        } else {
            None
        };
        HttpClient::build(proxy)
    }

    pub fn from_settings(settings: &AppSettings) -> HttpClient {
        HttpClient::with_proxy(&settings.proxy_host, settings.proxy_port)
    }

    fn build(proxy: Option<ureq::Proxy>) -> HttpClient {
        let mut builder = ureq::AgentBuilder::new()
            .user_agent(&app_info::user_agent())
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .timeout_write(Duration::from_secs(60));
        if let Some(p) = proxy {
            builder = builder.proxy(p);
        }
        HttpClient { agent: builder.build() }
    }

    fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&str>) -> Result<String, HttpError> {
        let mut request = self.agent.request(method, url);
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let result = match body {
            Some(text) => request.set("Content-Type", "application/json").send_string(text),
            None => request.call(),
        };
        match result {
            Ok(response) => {
                let mut text = String::new();
                response
                    .into_reader()
                    .read_to_string(&mut text)
                    .map_err(|e| HttpError::other(e.to_string()))?;
                Ok(text)
            }
            Err(e) => Err(convert(e)),
        }
    }

    pub fn get_string(&self, url: &str, headers: &[(&str, &str)]) -> Result<String, HttpError> {
        self.send("GET", url, headers, None)
    }

    /// Como `get_string`, pero un 404 es `Ok(None)` (por ejemplo "Modrinth no conoce este archivo").
    pub fn get_string_optional(&self, url: &str, headers: &[(&str, &str)]) -> Result<Option<String>, HttpError> {
        match self.send("GET", url, headers, None) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.status == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn post_json(&self, url: &str, body: &str, headers: &[(&str, &str)]) -> Result<String, HttpError> {
        self.send("POST", url, headers, Some(body))
    }

    pub fn get_json<T: DeserializeOwned>(&self, url: &str, headers: &[(&str, &str)]) -> Result<T, HttpError> {
        let text = self.get_string(url, headers)?;
        parse_json(&text)
    }

    /// Abre una descarga: devuelve el lector del cuerpo y el tamaño total si el servidor lo informa.
    pub fn get_reader(&self, url: &str) -> Result<(Box<dyn Read + Send + Sync + 'static>, Option<u64>), HttpError> {
        let response = self.agent.get(url).call().map_err(convert)?;
        let total = response.header("Content-Length").and_then(|v| v.trim().parse::<u64>().ok());
        Ok((response.into_reader(), total))
    }
}

impl Default for HttpClient {
    fn default() -> Self {
        HttpClient::new()
    }
}

pub fn parse_json<T: DeserializeOwned>(text: &str) -> Result<T, HttpError> {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| HttpError::other(format!("respuesta no válida: {}", e)))
}

/// Equivalente de `Uri.EscapeDataString`: deja sin tocar las letras, los números y `-_.~`, y codifica el resto (en UTF-8).
pub fn escape_data_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            other => out.push_str(&format!("%{:02X}", other)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::start_server;

    #[test]
    fn escapa_como_uri_escape_data_string() {
        assert_eq!(escape_data_string("abc-XYZ_09.~"), "abc-XYZ_09.~");
        assert_eq!(escape_data_string("a b&c/é"), "a%20b%26c%2F%C3%A9");
        assert_eq!(escape_data_string("[\"1.21\"]"), "%5B%221.21%22%5D");
        assert_eq!(escape_data_string(""), "");
    }

    #[test]
    fn pide_un_texto_y_un_404_es_none() {
        let base = start_server(vec![(200, b"hola".to_vec()), (404, Vec::new()), (500, Vec::new())]);
        let client = HttpClient::new();
        assert_eq!(client.get_string(&format!("{base}/a"), &[]).unwrap(), "hola");
        assert_eq!(client.get_string_optional(&format!("{base}/b"), &[]).unwrap(), None);
        let error = client.get_string_optional(&format!("{base}/c"), &[]).unwrap_err();
        assert_eq!(error.status, Some(500));
    }

    #[test]
    fn lee_json_y_avisa_si_no_es_valido() {
        let base = start_server(vec![(200, br#"{"a":1}"#.to_vec()), (200, b"no es json".to_vec())]);
        let client = HttpClient::new();
        let ok: serde_json::Value = client.get_json(&format!("{base}/a"), &[]).unwrap();
        assert_eq!(ok["a"], 1);
        let mal: Result<serde_json::Value, HttpError> = client.get_json(&format!("{base}/b"), &[]);
        assert!(mal.unwrap_err().message.contains("respuesta no válida"));
    }

    #[test]
    fn un_servidor_que_no_existe_da_error_sin_codigo() {
        let client = HttpClient::new();
        let error = client.get_string("http://127.0.0.1:1/", &[]).unwrap_err();
        assert_eq!(error.status, None);
    }

    #[test]
    fn el_proxy_invalido_se_ignora() {
        let _ = HttpClient::with_proxy("", 0);
        let _ = HttpClient::with_proxy("host", 99999);
        let _ = HttpClient::from_settings(&AppSettings::default());
    }
}
