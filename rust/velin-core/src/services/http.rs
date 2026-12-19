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

/// Una respuesta con su estado y su cuerpo (ver `HttpClient::request_raw`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawResponse {
    pub status: u16,
    pub body: String,
}

impl RawResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Arma el cuerpo de un formulario: `clave=valor&otra=otro valor` con todo escapado.
pub fn form_body(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(k, v)| format!("{}={}", escape_data_string(k), escape_data_string(v))).collect::<Vec<_>>().join("&")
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

    /// Baja un archivo chico a memoria (por ejemplo una imagen). Falla si pasa de `max_bytes`.
    pub fn get_bytes(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>, HttpError> {
        let response = self.agent.get(url).call().map_err(convert)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(response.into_reader(), max_bytes + 1), &mut bytes).map_err(|e| HttpError::other(e.to_string()))?;
        if bytes.len() as u64 > max_bytes {
            return Err(HttpError::other("El archivo es demasiado grande."));
        }
        Ok(bytes)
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

    /// Como `send`, pero la respuesta se devuelve SIEMPRE con su estado y su cuerpo, también cuando es un error (400, 401, 404...).
    /// Los servidores de login (Microsoft, Xbox, Minecraft) explican el motivo en el cuerpo de esas respuestas.
    /// `body` es (tipo de contenido, texto). Solo falla si ni siquiera hubo respuesta.
    pub fn request_raw(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<(&str, &str)>) -> Result<RawResponse, HttpError> {
        let mut request = self.agent.request(method, url);
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let result = match body {
            Some((content_type, text)) => request.set("Content-Type", content_type).send_string(text),
            None => request.call(),
        };
        match result {
            Ok(response) => {
                let status = response.status();
                let body = response.into_string().map_err(|e| HttpError::other(e.to_string()))?;
                Ok(RawResponse { status, body })
            }
            Err(ureq::Error::Status(status, response)) => Ok(RawResponse { status, body: response.into_string().unwrap_or_default() }),
            Err(ureq::Error::Transport(transport)) => Err(HttpError { status: None, message: transport.to_string() }),
        }
    }

    /// POST de un formulario (`application/x-www-form-urlencoded`).
    pub fn post_form_raw(&self, url: &str, fields: &[(&str, &str)]) -> Result<RawResponse, HttpError> {
        let body = form_body(fields);
        self.request_raw("POST", url, &[("Accept", "application/json")], Some(("application/x-www-form-urlencoded", body.as_str())))
    }

    /// POST de un JSON.
    pub fn post_json_raw(&self, url: &str, json: &str, headers: &[(&str, &str)]) -> Result<RawResponse, HttpError> {
        let mut all: Vec<(&str, &str)> = vec![("Accept", "application/json")];
        all.extend_from_slice(headers);
        self.request_raw("POST", url, &all, Some(("application/json", json)))
    }

    pub fn get_raw(&self, url: &str, headers: &[(&str, &str)]) -> Result<RawResponse, HttpError> {
        self.request_raw("GET", url, headers, None)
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
    fn la_respuesta_cruda_trae_el_cuerpo_tambien_en_los_errores() {
        let base = start_server(vec![
            (400, br#"{"error":"authorization_pending"}"#.to_vec()),
            (200, b"listo".to_vec()),
            (404, Vec::new()),
        ]);
        let client = HttpClient::new();
        let pending = client.post_form_raw(&format!("{base}/token"), &[("a", "1")]).unwrap();
        assert_eq!(pending.status, 400);
        assert!(!pending.is_success());
        assert!(pending.body.contains("authorization_pending"));
        let ok = client.post_json_raw(&format!("{base}/x"), "{\"k\":1}", &[("Authorization", "Bearer t")]).unwrap();
        assert!(ok.is_success());
        assert_eq!(ok.body, "listo");
        let missing = client.get_raw(&format!("{base}/y"), &[]).unwrap();
        assert_eq!((missing.status, missing.body.as_str()), (404, ""));
        // Sin servidor no hay respuesta: ahí sí es un error.
        assert_eq!(client.get_raw("http://127.0.0.1:1/", &[]).unwrap_err().status, None);
    }

    #[test]
    fn el_cuerpo_de_un_formulario_va_escapado() {
        assert_eq!(form_body(&[("client_id", "abc"), ("scope", "XboxLive.signin offline_access"), ("redirect", "http://x/y?z=1&w")]), "client_id=abc&scope=XboxLive.signin%20offline_access&redirect=http%3A%2F%2Fx%2Fy%3Fz%3D1%26w");
        assert_eq!(form_body(&[]), "");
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
