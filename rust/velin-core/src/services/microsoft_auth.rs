//! Login de Microsoft para Minecraft (port de `MicrosoftAuth.cs`) con el "flujo de código de dispositivo": el usuario escribe un código en
//! microsoft.com/link; no hace falta ventana de login embebida ni client secret. La cadena es:
//! código de dispositivo -> token de Microsoft -> Xbox Live -> XSTS -> token de Minecraft -> perfil (nombre y UUID).
//!
//! (El login "con el navegador y PKCE" del C# queda para después: este flujo alcanza para entrar.)

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::cancel::CancelToken;
use super::file_downloader;
use super::http::{HttpClient, HttpError};
use super::time_util;

/// El Client ID NO es un secreto: es el identificador PÚBLICO de la app de Azure de Velin (aprobada por Mojang), el mismo que usa la
/// versión en C#.
pub const CLIENT_ID: &str = "c36a9fb6-4f2a-41ff-90bd-ae7cc92031eb";
const SCOPE: &str = "XboxLive.signin offline_access";

/// Las direcciones de cada paso (se pueden cambiar para probar contra un servidor local).
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub oauth_base: String,
    pub xbox_user: String,
    pub xsts: String,
    pub minecraft_login: String,
    pub minecraft_profile: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            oauth_base: "https://login.microsoftonline.com/consumers/oauth2/v2.0".to_string(),
            xbox_user: "https://user.auth.xboxlive.com/user/authenticate".to_string(),
            xsts: "https://xsts.auth.xboxlive.com/xsts/authorize".to_string(),
            minecraft_login: "https://api.minecraftservices.com/authentication/login_with_xbox".to_string(),
            minecraft_profile: "https://api.minecraftservices.com/minecraft/profile".to_string(),
        }
    }
}

impl Endpoints {
    /// Todo en un mismo servidor (para las pruebas).
    pub fn all_at(base: &str) -> Endpoints {
        Endpoints {
            oauth_base: format!("{base}/oauth"),
            xbox_user: format!("{base}/xbl"),
            xsts: format!("{base}/xsts"),
            minecraft_login: format!("{base}/mclogin"),
            minecraft_profile: format!("{base}/mcprofile"),
        }
    }
}

/// Lo que se le muestra al usuario: entrar a `verification_uri` y escribir `user_code`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCodeInfo {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in_seconds: u64,
    pub interval_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicrosoftAuthResult {
    pub ms_refresh_token: String,
    pub mc_access_token: String,
    /// Texto ISO en UTC (`2026-12-05T17:00:00Z`).
    pub mc_expires_utc: String,
    pub username: String,
    pub uuid: String,
}

#[derive(Clone)]
pub struct MicrosoftAuth {
    client: HttpClient,
    client_id: String,
    endpoints: Endpoints,
    poll_interval_override: Option<Duration>,
}

impl MicrosoftAuth {
    pub fn new(client: HttpClient, client_id: &str) -> MicrosoftAuth {
        MicrosoftAuth { client, client_id: client_id.trim().to_string(), endpoints: Endpoints::default(), poll_interval_override: None }
    }

    pub fn with_endpoints(mut self, endpoints: Endpoints) -> MicrosoftAuth {
        self.endpoints = endpoints;
        self
    }

    /// Cada cuánto se pregunta si el usuario ya ingresó el código (normalmente lo indica Microsoft; esto es para las pruebas).
    pub fn with_poll_interval(mut self, interval: Duration) -> MicrosoftAuth {
        self.poll_interval_override = Some(interval);
        self
    }

    /// El Client ID que se usa: el que trae Velin adentro o, solo para pruebas del desarrollador, el que se escriba a mano en
    /// `settings.json` (`MicrosoftClientId`).
    pub fn resolve_client_id(settings_override: &str) -> String {
        let text = settings_override.trim();
        if text.is_empty() {
            CLIENT_ID.to_string()
        } else {
            text.to_string()
        }
    }

    fn require_client_id(&self) -> Result<(), String> {
        if self.client_id.is_empty() {
            Err("El login de Microsoft todavía no está habilitado en esta versión de Velin.".to_string())
        } else {
            Ok(())
        }
    }

    fn token_url(&self) -> String {
        format!("{}/token", self.endpoints.oauth_base)
    }

    /// 1) Pide el código que el usuario tiene que escribir en la web de Microsoft.
    pub fn start_device_flow(&self) -> Result<DeviceCodeInfo, String> {
        self.require_client_id()?;
        let url = format!("{}/devicecode", self.endpoints.oauth_base);
        let response = self.client.post_form_raw(&url, &[("client_id", self.client_id.as_str()), ("scope", SCOPE)]).map_err(connection_error)?;
        let json = parse_lenient(&response.body);
        if !response.is_success() || json.get("device_code").is_none() {
            return Err(describe_oauth_error(&json, "No se pudo iniciar el login con Microsoft."));
        }
        let verification = text_of(&json, "verification_uri");
        Ok(DeviceCodeInfo {
            device_code: text_of(&json, "device_code").to_string(),
            user_code: text_of(&json, "user_code").to_string(),
            verification_uri: if verification.is_empty() { "https://www.microsoft.com/link".to_string() } else { verification.to_string() },
            expires_in_seconds: json.get("expires_in").and_then(Value::as_u64).unwrap_or(900),
            interval_seconds: json.get("interval").and_then(Value::as_u64).unwrap_or(5).max(1),
        })
    }

    /// 2) Espera a que el usuario ingrese el código y completa toda la cadena de tokens. Se puede cancelar.
    pub fn complete_device_flow(&self, info: &DeviceCodeInfo, cancel: &CancelToken) -> Result<MicrosoftAuthResult, String> {
        self.require_client_id()?;
        let deadline = Instant::now() + Duration::from_secs(info.expires_in_seconds);
        let mut interval = self.poll_interval_override.unwrap_or_else(|| Duration::from_secs(info.interval_seconds.max(1)));

        while Instant::now() < deadline {
            sleep_cancellable(interval, cancel)?;
            let response = self
                .client
                .post_form_raw(
                    &self.token_url(),
                    &[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", self.client_id.as_str()), ("device_code", info.device_code.as_str())],
                )
                .map_err(connection_error)?;
            let json = parse_lenient(&response.body);

            if response.is_success() {
                if let Some(access_token) = json.get("access_token").and_then(Value::as_str) {
                    return self.finish(access_token, text_of(&json, "refresh_token"));
                }
            }
            match json.get("error").and_then(Value::as_str) {
                Some("authorization_pending") => continue,
                Some("slow_down") => {
                    if self.poll_interval_override.is_none() {
                        interval += Duration::from_secs(5);
                    }
                    continue;
                }
                Some("authorization_declined") => return Err("Cancelaste el inicio de sesión en la página de Microsoft.".to_string()),
                Some("expired_token") | Some("bad_verification_code") => return Err("El código venció. Probá de nuevo.".to_string()),
                _ => return Err(describe_oauth_error(&json, "Microsoft rechazó el inicio de sesión.")),
            }
        }
        Err("El código venció. Probá de nuevo.".to_string())
    }

    /// Renueva la sesión con el refresh token guardado (sin que el usuario haga nada).
    pub fn refresh(&self, refresh_token: &str) -> Result<MicrosoftAuthResult, String> {
        self.require_client_id()?;
        let response = self
            .client
            .post_form_raw(
                &self.token_url(),
                &[("grant_type", "refresh_token"), ("client_id", self.client_id.as_str()), ("refresh_token", refresh_token), ("scope", SCOPE)],
            )
            .map_err(connection_error)?;
        let json = parse_lenient(&response.body);
        let access_token = match json.get("access_token").and_then(Value::as_str) {
            Some(t) if response.is_success() => t.to_string(),
            _ => return Err("La sesión de Microsoft venció. Volvé a iniciar sesión desde Cuentas.".to_string()),
        };
        let new_refresh = match text_of(&json, "refresh_token") {
            "" => refresh_token,
            newer => newer,
        };
        self.finish(&access_token, new_refresh)
    }

    /// Token de Microsoft -> Xbox Live -> XSTS -> Minecraft -> perfil.
    fn finish(&self, ms_access_token: &str, ms_refresh_token: &str) -> Result<MicrosoftAuthResult, String> {
        // Xbox Live.
        let xbl_body = json!({
            "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_access_token}")},
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        });
        let xbl = self.client.post_json_raw(&self.endpoints.xbox_user, &xbl_body.to_string(), &[]).map_err(xbox_error)?;
        if !xbl.is_success() {
            return Err(format!("Xbox Live rechazó el inicio de sesión ({}).", xbl.status));
        }
        let xbl_json = parse_lenient(&xbl.body);
        let xbl_token = text_of(&xbl_json, "Token").to_string();
        let user_hash = xbl_json.pointer("/DisplayClaims/xui/0/uhs").and_then(Value::as_str).unwrap_or("").to_string();
        if xbl_token.is_empty() || user_hash.is_empty() {
            return Err("Xbox Live respondió algo que no se entiende.".to_string());
        }

        // XSTS (autorización para los servicios de Minecraft).
        let xsts_body = json!({
            "Properties": {"SandboxId": "RETAIL", "UserTokens": [xbl_token]},
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        });
        let xsts = self.client.post_json_raw(&self.endpoints.xsts, &xsts_body.to_string(), &[]).map_err(xbox_error)?;
        let xsts_json = parse_lenient(&xsts.body);
        if !xsts.is_success() {
            return Err(describe_xsts_error(&xsts_json));
        }
        let xsts_token = text_of(&xsts_json, "Token").to_string();
        if xsts_token.is_empty() {
            return Err("Xbox Live respondió algo que no se entiende.".to_string());
        }

        // Token de Minecraft.
        let mc_body = json!({"identityToken": format!("XBL3.0 x={user_hash};{xsts_token}")});
        let mc = self.client.post_json_raw(&self.endpoints.minecraft_login, &mc_body.to_string(), &[]).map_err(minecraft_error)?;
        if !mc.is_success() {
            if mc.body.to_lowercase().contains("invalid app registration") {
                return Err("Mojang todavía no aprobó el Client ID de esta app (\"Invalid app registration\").\nHay que pedir la aprobación en https://aka.ms/mce-reviewappid y esperar la respuesta.".to_string());
            }
            return Err(format!("Minecraft Services rechazó el login ({}).", mc.status));
        }
        let mc_json = parse_lenient(&mc.body);
        let mc_token = text_of(&mc_json, "access_token").to_string();
        if mc_token.is_empty() {
            return Err("Minecraft Services respondió algo que no se entiende.".to_string());
        }
        let expires_in = mc_json.get("expires_in").and_then(Value::as_i64).unwrap_or(86_400);

        // Perfil (nombre + UUID). 404 = la cuenta no tiene Minecraft Java.
        let bearer = format!("Bearer {mc_token}");
        let profile = self.client.get_raw(&self.endpoints.minecraft_profile, &[("Authorization", bearer.as_str())]).map_err(minecraft_error)?;
        if profile.status == 404 {
            return Err("Esta cuenta de Microsoft no tiene Minecraft Java Edition (o todavía no creó su perfil).".to_string());
        }
        if !profile.is_success() {
            return Err(format!("No se pudo leer el perfil de Minecraft ({}).", profile.status));
        }
        let profile_json = parse_lenient(&profile.body);
        let username = text_of(&profile_json, "name").to_string();
        let uuid = text_of(&profile_json, "id").to_string();
        if username.is_empty() || uuid.is_empty() {
            return Err("El perfil de Minecraft vino incompleto.".to_string());
        }
        Ok(MicrosoftAuthResult {
            ms_refresh_token: ms_refresh_token.to_string(),
            mc_access_token: mc_token,
            mc_expires_utc: time_util::unix_to_iso(time_util::now_unix() + expires_in),
            username,
            uuid,
        })
    }
}

fn connection_error(error: HttpError) -> String {
    format!("No se pudo conectar con Microsoft: {error}")
}

fn xbox_error(error: HttpError) -> String {
    format!("No se pudo conectar con Xbox Live: {error}")
}

fn minecraft_error(error: HttpError) -> String {
    format!("No se pudo conectar con Minecraft Services: {error}")
}

fn parse_lenient(text: &str) -> Value {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_else(|_| json!({}))
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Espera sin dejar de mirar si se canceló (en pasos de 100 ms como máximo).
fn sleep_cancellable(total: Duration, cancel: &CancelToken) -> Result<(), String> {
    let end = Instant::now() + total;
    loop {
        if cancel.is_cancelled() {
            return Err(file_downloader::CANCELLED.to_string());
        }
        let now = Instant::now();
        if now >= end {
            return Ok(());
        }
        std::thread::sleep((end - now).min(Duration::from_millis(100)));
    }
}

/// Explica en castellano los errores de OAuth de Microsoft.
pub fn describe_oauth_error(root: &Value, fallback: &str) -> String {
    if root.is_object() {
        let code = text_of(root, "error");
        let description = text_of(root, "error_description");
        if code == "invalid_client" || description.contains("AADSTS700016") {
            return "El Client ID no es válido o la app de Azure no está configurada como cliente público para cuentas personales.".to_string();
        }
        if description.contains("AADSTS70002") {
            return "En Azure hay que activar \"Permitir flujos de cliente público\" (Autenticación).".to_string();
        }
        if !description.is_empty() {
            return format!("{fallback}\n{}", description.lines().next().unwrap_or(""));
        }
    }
    fallback.to_string()
}

/// Explica en castellano los errores de XSTS (`XErr`).
pub fn describe_xsts_error(root: &Value) -> String {
    let code = root.get("XErr").and_then(Value::as_i64).unwrap_or(0);
    match code {
        2_148_916_233 => "Esta cuenta de Microsoft no tiene perfil de Xbox. Creá uno en xbox.com e intentá de nuevo.".to_string(),
        2_148_916_235 => "Xbox Live no está disponible en el país de esta cuenta.".to_string(),
        2_148_916_236 | 2_148_916_237 => "Esta cuenta necesita una verificación de edad/identidad adicional en Xbox.".to_string(),
        2_148_916_238 => "Es una cuenta de menor de edad: un adulto tiene que agregarla a un grupo familiar de Microsoft.".to_string(),
        0 => "Xbox Live rechazó la autorización.".to_string(),
        other => format!("Xbox Live rechazó la autorización (código {other})."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_util::start_server;

    fn ok(value: Value) -> (u16, Vec<u8>) {
        (200, value.to_string().into_bytes())
    }

    fn status(code: u16, value: Value) -> (u16, Vec<u8>) {
        (code, value.to_string().into_bytes())
    }

    fn auth_at(base: &str) -> MicrosoftAuth {
        MicrosoftAuth::new(HttpClient::new(), "client-de-prueba").with_endpoints(Endpoints::all_at(base)).with_poll_interval(Duration::from_millis(5))
    }

    /// Las cuatro respuestas de la cadena Xbox -> Minecraft -> perfil, en el orden en que se piden.
    fn chain() -> Vec<(u16, Vec<u8>)> {
        vec![
            ok(json!({"Token": "xbl-token", "DisplayClaims": {"xui": [{"uhs": "uhs-123"}]}})),
            ok(json!({"Token": "xsts-token"})),
            ok(json!({"access_token": "mc-token", "expires_in": 86400})),
            ok(json!({"id": "b50ad385829d3141a2167e7d7539ba7f", "name": "Notch"})),
        ]
    }

    #[test]
    fn el_client_id_es_el_de_velin_salvo_que_se_pise_a_mano() {
        assert_eq!(MicrosoftAuth::resolve_client_id(""), CLIENT_ID);
        assert_eq!(MicrosoftAuth::resolve_client_id("   "), CLIENT_ID);
        assert_eq!(MicrosoftAuth::resolve_client_id("  otro-id "), "otro-id");
    }

    #[test]
    fn los_errores_de_oauth_se_explican() {
        let invalid = json!({"error": "invalid_client"});
        assert!(describe_oauth_error(&invalid, "x").contains("Client ID no es válido"));
        let aadsts = json!({"error": "x", "error_description": "AADSTS700016: no existe"});
        assert!(describe_oauth_error(&aadsts, "x").contains("Client ID no es válido"));
        let publico = json!({"error": "x", "error_description": "AADSTS70002: falta"});
        assert!(describe_oauth_error(&publico, "x").contains("flujos de cliente público"));
        let otro = json!({"error": "x", "error_description": "primera línea\nsegunda"});
        assert_eq!(describe_oauth_error(&otro, "Falló."), "Falló.\nprimera línea");
        assert_eq!(describe_oauth_error(&json!({}), "Falló."), "Falló.");
        assert_eq!(describe_oauth_error(&json!("texto"), "Falló."), "Falló.");
    }

    #[test]
    fn los_errores_de_xsts_se_explican() {
        let de = |code: i64| describe_xsts_error(&json!({"XErr": code}));
        assert!(de(2_148_916_233).contains("no tiene perfil de Xbox"));
        assert!(de(2_148_916_235).contains("país"));
        assert!(de(2_148_916_236).contains("verificación") && de(2_148_916_237).contains("verificación"));
        assert!(de(2_148_916_238).contains("menor de edad"));
        assert!(de(12345).contains("12345"));
        assert_eq!(describe_xsts_error(&json!({})), "Xbox Live rechazó la autorización.");
    }

    #[test]
    fn pide_el_codigo_de_dispositivo() {
        let base = start_server(vec![ok(json!({"device_code": "dc", "user_code": "ABCD-EFGH", "verification_uri": "https://www.microsoft.com/link", "expires_in": 900, "interval": 5}))]);
        let info = auth_at(&base).start_device_flow().unwrap();
        assert_eq!(
            info,
            DeviceCodeInfo { device_code: "dc".into(), user_code: "ABCD-EFGH".into(), verification_uri: "https://www.microsoft.com/link".into(), expires_in_seconds: 900, interval_seconds: 5 }
        );
        // Lo que no viene usa los valores de siempre.
        let base = start_server(vec![ok(json!({"device_code": "dc", "user_code": "X", "interval": 0}))]);
        let info = auth_at(&base).start_device_flow().unwrap();
        assert_eq!((info.verification_uri.as_str(), info.expires_in_seconds, info.interval_seconds), ("https://www.microsoft.com/link", 900, 1));
    }

    #[test]
    fn si_microsoft_rechaza_el_pedido_el_error_es_claro() {
        let base = start_server(vec![status(400, json!({"error": "invalid_client", "error_description": "AADSTS700016"}))]);
        assert!(auth_at(&base).start_device_flow().unwrap_err().contains("Client ID no es válido"));
        // Sin servidor.
        let sin_red = MicrosoftAuth::new(HttpClient::new(), "x").with_endpoints(Endpoints::all_at("http://127.0.0.1:1"));
        assert!(sin_red.start_device_flow().unwrap_err().contains("No se pudo conectar con Microsoft"));
        // Sin Client ID.
        let sin_id = MicrosoftAuth::new(HttpClient::new(), "  ");
        assert!(sin_id.start_device_flow().unwrap_err().contains("todavía no está habilitado"));
        assert!(sin_id.refresh("r").unwrap_err().contains("todavía no está habilitado"));
    }

    #[test]
    fn el_login_completo_espera_al_usuario_y_arma_la_sesion() {
        let mut plan = vec![
            status(400, json!({"error": "authorization_pending"})),
            status(400, json!({"error": "authorization_pending"})),
            ok(json!({"access_token": "ms-access", "refresh_token": "ms-refresh", "expires_in": 3600})),
        ];
        plan.extend(chain());
        let base = start_server(plan);
        let info = DeviceCodeInfo { device_code: "dc".into(), user_code: "X".into(), verification_uri: "u".into(), expires_in_seconds: 60, interval_seconds: 5 };
        let before = time_util::now_unix();
        let result = auth_at(&base).complete_device_flow(&info, &CancelToken::new()).unwrap();
        assert_eq!((result.username.as_str(), result.uuid.as_str()), ("Notch", "b50ad385829d3141a2167e7d7539ba7f"));
        assert_eq!((result.mc_access_token.as_str(), result.ms_refresh_token.as_str()), ("mc-token", "ms-refresh"));
        let expires = time_util::iso_to_unix(&result.mc_expires_utc).unwrap();
        assert!(expires >= before + 86_400 && expires <= time_util::now_unix() + 86_400, "{}", result.mc_expires_utc);
    }

    #[test]
    fn el_usuario_cancela_o_el_codigo_vence() {
        let info = DeviceCodeInfo { device_code: "dc".into(), user_code: "X".into(), verification_uri: "u".into(), expires_in_seconds: 60, interval_seconds: 5 };
        let base = start_server(vec![status(400, json!({"error": "authorization_declined"}))]);
        assert!(auth_at(&base).complete_device_flow(&info, &CancelToken::new()).unwrap_err().contains("Cancelaste"));
        let base = start_server(vec![status(400, json!({"error": "expired_token"}))]);
        assert!(auth_at(&base).complete_device_flow(&info, &CancelToken::new()).unwrap_err().contains("El código venció"));
        let base = start_server(vec![status(400, json!({"error": "invalid_grant", "error_description": "otra cosa\nmás"}))]);
        assert!(auth_at(&base).complete_device_flow(&info, &CancelToken::new()).unwrap_err().contains("otra cosa"));
        // Un código que ya venció de entrada ni siquiera pregunta.
        let vencido = DeviceCodeInfo { expires_in_seconds: 0, ..info.clone() };
        assert!(auth_at(&base).complete_device_flow(&vencido, &CancelToken::new()).unwrap_err().contains("El código venció"));
        // Cancelado desde Velin: corta enseguida, aunque falte mucho para la próxima pregunta.
        let cancel = CancelToken::new();
        cancel.cancel();
        let lento = MicrosoftAuth::new(HttpClient::new(), "x").with_endpoints(Endpoints::all_at(&base));
        let started = Instant::now();
        assert_eq!(lento.complete_device_flow(&info, &cancel).unwrap_err(), file_downloader::CANCELLED);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn renovar_la_sesion_con_el_refresh_token() {
        let mut plan = vec![ok(json!({"access_token": "ms-nuevo", "refresh_token": "refresh-nuevo"}))];
        plan.extend(chain());
        let base = start_server(plan);
        let result = auth_at(&base).refresh("refresh-viejo").unwrap();
        assert_eq!((result.ms_refresh_token.as_str(), result.mc_access_token.as_str(), result.username.as_str()), ("refresh-nuevo", "mc-token", "Notch"));

        // Si Microsoft no manda un refresh token nuevo, queda el que había.
        let mut plan = vec![ok(json!({"access_token": "ms-nuevo"}))];
        plan.extend(chain());
        let base = start_server(plan);
        assert_eq!(auth_at(&base).refresh("refresh-viejo").unwrap().ms_refresh_token, "refresh-viejo");

        // Un refresh token vencido o revocado.
        let base = start_server(vec![status(400, json!({"error": "invalid_grant"}))]);
        assert!(auth_at(&base).refresh("viejo").unwrap_err().contains("La sesión de Microsoft venció"));
    }

    #[test]
    fn los_fallos_de_xbox_y_minecraft_se_explican() {
        // XSTS: la cuenta no tiene perfil de Xbox.
        let base = start_server(vec![chain().remove(0), status(401, json!({"XErr": 2148916233_i64}))]);
        assert!(auth_at(&base).finish("ms", "r").unwrap_err().contains("no tiene perfil de Xbox"));
        // Xbox Live rechaza el token de Microsoft.
        let base = start_server(vec![status(400, json!({}))]);
        assert!(auth_at(&base).finish("ms", "r").unwrap_err().contains("Xbox Live rechazó el inicio de sesión (400)"));
        // La app todavía no fue aprobada por Mojang.
        let mut plan = chain();
        plan.truncate(2);
        plan.push(status(403, json!({"errorMessage": "Invalid app registration, see https://aka.ms/AppRegInfo for more information"})));
        let base = start_server(plan);
        assert!(auth_at(&base).finish("ms", "r").unwrap_err().contains("mce-reviewappid"));
        // Minecraft rechaza por otro motivo.
        let mut plan = chain();
        plan.truncate(2);
        plan.push(status(500, json!({})));
        let base = start_server(plan);
        assert!(auth_at(&base).finish("ms", "r").unwrap_err().contains("Minecraft Services rechazó el login (500)"));
        // La cuenta no tiene Minecraft Java.
        let mut plan = chain();
        plan.truncate(3);
        plan.push(status(404, json!({})));
        let base = start_server(plan);
        assert!(auth_at(&base).finish("ms", "r").unwrap_err().contains("no tiene Minecraft Java Edition"));
        // Respuestas incompletas.
        let base = start_server(vec![ok(json!({"Token": "t"}))]);
        assert!(auth_at(&base).finish("ms", "r").unwrap_err().contains("no se entiende"));
    }
}
