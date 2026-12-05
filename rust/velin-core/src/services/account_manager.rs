//! Guarda las cuentas en `data/accounts.json` (el mismo archivo y formato que la versión en C#) y arma la sesión con la que se lanza el
//! juego (port de `AccountManager.cs`). Los tokens de las cuentas de Microsoft van cifrados con el `SecretProtector` del sistema.

use std::path::PathBuf;

use super::atomic_file;
use super::game_launcher::{offline_session, offline_uuid};
use super::microsoft_auth::{MicrosoftAuth, MicrosoftAuthResult};
use super::paths::Paths;
use super::secret_protector::{self, SecretProtector};
use super::time_util;
use crate::models::{Account, AppSettings, Instance, LaunchSession};

/// El token de Minecraft se renueva si le quedan menos de estos segundos.
const RENEW_MARGIN_SECONDS: i64 = 180;

pub struct AccountManager {
    paths: Paths,
    protector: Box<dyn SecretProtector>,
}

impl AccountManager {
    /// Con el cifrado del sistema (DPAPI en Windows).
    pub fn new(paths: Paths) -> AccountManager {
        AccountManager { paths, protector: secret_protector::system_protector() }
    }

    pub fn with_protector(paths: Paths, protector: Box<dyn SecretProtector>) -> AccountManager {
        AccountManager { paths, protector }
    }

    fn file(&self) -> PathBuf {
        self.paths.data_dir().join("accounts.json")
    }

    /// Todas las cuentas. Si el archivo no existe o está roto, una lista vacía.
    pub fn load_all(&self) -> Vec<Account> {
        let text = match std::fs::read_to_string(self.file()) {
            Ok(t) => t,
            Err(_) => return Vec::new(),
        };
        serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default()
    }

    pub fn save_all(&self, accounts: &[Account]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(accounts).map_err(|e| e.to_string())?;
        atomic_file::write_all_text(&self.file(), &json).map_err(|e| format!("No se pudieron guardar las cuentas: {e}"))
    }

    pub fn add_offline(&self, username: &str) -> Result<Account, String> {
        let username = username.trim();
        if username.is_empty() {
            return Err("Escribí un nombre para la cuenta offline.".to_string());
        }
        let account = Account { kind: "offline".to_string(), username: username.to_string(), uuid: offline_uuid(username), ..Account::default() };
        let mut all = self.load_all();
        all.push(account.clone());
        self.save_all(&all)?;
        Ok(account)
    }

    /// Agrega la cuenta de Microsoft o, si ya estaba (mismo UUID), actualiza sus tokens.
    pub fn add_or_update_microsoft(&self, result: &MicrosoftAuthResult) -> Result<Account, String> {
        let mut all = self.load_all();
        let index = match all.iter().position(|a| a.is_microsoft() && a.uuid.eq_ignore_ascii_case(&result.uuid)) {
            Some(i) => i,
            None => {
                all.push(Account { kind: "microsoft".to_string(), ..Account::default() });
                all.len() - 1
            }
        };
        self.apply_result(&mut all[index], result)?;
        let account = all[index].clone();
        self.save_all(&all)?;
        Ok(account)
    }

    /// `true` si había una cuenta con ese id.
    pub fn remove(&self, id: &str) -> Result<bool, String> {
        let mut all = self.load_all();
        let before = all.len();
        all.retain(|a| a.id != id);
        let removed = all.len() != before;
        if removed {
            self.save_all(&all)?;
        }
        Ok(removed)
    }

    pub fn get(&self, id: &str) -> Option<Account> {
        if id.is_empty() {
            return None;
        }
        self.load_all().into_iter().find(|a| a.id == id)
    }

    /// La cuenta que usa una instancia: la suya, si no la predeterminada, si no ninguna (se juega offline con el nombre de la instancia).
    pub fn resolve(&self, instance: &Instance, settings: &AppSettings) -> Option<Account> {
        self.get(&instance.account_id).or_else(|| self.get(&settings.default_account_id))
    }

    /// Los datos de sesión para lanzar. Con una cuenta de Microsoft renueva el token de Minecraft si venció (o está por vencer).
    pub fn session_for(&self, account: Option<&Account>, instance: &Instance, auth: &MicrosoftAuth, now_unix: i64) -> Result<LaunchSession, String> {
        let account = match account {
            None => return Ok(offline_session(&instance.username)),
            Some(a) => a,
        };
        if !account.is_microsoft() {
            return Ok(LaunchSession { username: account.username.clone(), uuid: account.uuid.clone(), ..LaunchSession::default() });
        }

        let mut account = account.clone();
        let expires_soon = time_util::iso_to_unix(&account.mc_token_expires_utc).map_or(true, |t| t <= now_unix + RENEW_MARGIN_SECONDS);
        if expires_soon || account.mc_token_protected.is_empty() {
            let refresh = self.protector.unprotect(&account.refresh_token_protected);
            if refresh.is_empty() {
                return Err(format!("Falta la sesión guardada de {}. Volvé a iniciar sesión desde Cuentas.", account.username));
            }
            let result = auth.refresh(&refresh)?;
            let mut all = self.load_all();
            match all.iter().position(|a| a.id == account.id) {
                Some(i) => {
                    self.apply_result(&mut all[i], &result)?;
                    account = all[i].clone();
                    self.save_all(&all)?;
                }
                None => self.apply_result(&mut account, &result)?,
            }
        }

        let access_token = self.protector.unprotect(&account.mc_token_protected);
        if access_token.is_empty() {
            return Err(format!("No se pudo leer la sesión guardada de {}. Volvé a iniciar sesión desde Cuentas.", account.username));
        }
        Ok(LaunchSession { username: account.username.clone(), uuid: account.uuid.clone(), access_token, user_type: "msa".to_string() })
    }

    /// `resolve` + `session_for` con la hora de ahora.
    pub fn session_for_instance(&self, instance: &Instance, settings: &AppSettings, auth: &MicrosoftAuth) -> Result<LaunchSession, String> {
        let account = self.resolve(instance, settings);
        self.session_for(account.as_ref(), instance, auth, time_util::now_unix())
    }

    fn apply_result(&self, account: &mut Account, result: &MicrosoftAuthResult) -> Result<(), String> {
        account.username = result.username.clone();
        account.uuid = result.uuid.clone();
        account.refresh_token_protected = self.protector.protect(&result.ms_refresh_token)?;
        account.mc_token_protected = self.protector.protect(&result.mc_access_token)?;
        account.mc_token_expires_utc = result.mc_expires_utc.clone();
        Ok(())
    }
}

/// ¿Qué cuenta tiene que quedar como predeterminada después de agregar `added`? `None` = no cambia nada.
///
/// Pasa a ser la predeterminada si no había ninguna (o la que había ya no existe) y también cuando se agrega una cuenta de Microsoft y
/// la predeterminada actual es una offline: con una offline el juego deshabilita el multijugador, así que casi nunca es lo que se quiere.
/// Una cuenta offline nunca le saca el lugar a una de Microsoft.
pub fn default_after_adding(current_default: &str, accounts_after: &[Account], added: &Account) -> Option<String> {
    if current_default == added.id {
        return None;
    }
    match accounts_after.iter().find(|a| !current_default.is_empty() && a.id == current_default) {
        None => Some(added.id.clone()),
        Some(current) if !current.is_microsoft() && added.is_microsoft() => Some(added.id.clone()),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::http::HttpClient;
    use crate::services::microsoft_auth::Endpoints;
    use crate::services::secret_protector::TestProtector;
    use crate::services::test_util::{start_server, temp_dir};
    use serde_json::json;
    use std::fs;

    fn manager(tag: &str) -> AccountManager {
        AccountManager::with_protector(Paths::new(temp_dir(tag)), Box::new(TestProtector))
    }

    fn microsoft_result(token: &str, expires_in_seconds: i64) -> MicrosoftAuthResult {
        MicrosoftAuthResult {
            ms_refresh_token: "refresh-secreto".to_string(),
            mc_access_token: token.to_string(),
            mc_expires_utc: time_util::unix_to_iso(time_util::now_unix() + expires_in_seconds),
            username: "Notch".to_string(),
            uuid: "b50ad385829d3141a2167e7d7539ba7f".to_string(),
        }
    }

    fn instance(username: &str) -> Instance {
        Instance { name: "Mundo".to_string(), username: username.to_string(), ..Instance::default() }
    }

    /// Un `MicrosoftAuth` que no puede conectarse a ningún lado (para probar lo que no debe usar la red).
    fn auth_sin_red() -> MicrosoftAuth {
        MicrosoftAuth::new(HttpClient::new(), "x").with_endpoints(Endpoints::all_at("http://127.0.0.1:1"))
    }

    #[test]
    fn las_cuentas_offline_se_guardan_y_se_leen() {
        let m = manager("cuentas-offline");
        assert!(m.load_all().is_empty());
        let a = m.add_offline("  Notch ").unwrap();
        assert_eq!((a.kind.as_str(), a.username.as_str(), a.uuid.as_str()), ("offline", "Notch", "b50ad385829d3141a2167e7d7539ba7f"));
        let b = m.add_offline("Otra").unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(m.load_all(), vec![a.clone(), b.clone()]);
        assert_eq!(m.get(&a.id), Some(a.clone()));
        assert_eq!(m.get(""), None);
        assert_eq!(m.get("no-existe"), None);
        assert!(m.add_offline("   ").unwrap_err().contains("Escribí un nombre"));

        assert_eq!(m.remove(&a.id), Ok(true));
        assert_eq!(m.remove(&a.id), Ok(false));
        assert_eq!(m.load_all(), vec![b]);
    }

    #[test]
    fn un_archivo_roto_o_inexistente_son_cero_cuentas() {
        let m = manager("cuentas-roto");
        fs::create_dir_all(m.file().parent().unwrap()).unwrap();
        fs::write(m.file(), "esto no es json").unwrap();
        assert!(m.load_all().is_empty());
        fs::write(m.file(), "{\"no\":\"una lista\"}").unwrap();
        assert!(m.load_all().is_empty());
    }

    #[test]
    fn lee_el_accounts_json_que_escribio_la_version_en_c_sharp() {
        let m = manager("cuentas-csharp");
        fs::create_dir_all(m.file().parent().unwrap()).unwrap();
        let csharp = "\u{feff}[\n  {\n    \"Id\": \"0123456789abcdef0123456789abcdef\",\n    \"Type\": \"microsoft\",\n    \"Username\": \"Notch\",\n    \"Uuid\": \"b50ad385829d3141a2167e7d7539ba7f\",\n    \"RefreshTokenProtected\": \"AAAA\",\n    \"McTokenProtected\": \"BBBB\",\n    \"McTokenExpiresUtc\": \"2026-12-05T17:00:00.1234567Z\"\n  },\n  {\n    \"Id\": \"fedcba9876543210fedcba9876543210\",\n    \"Type\": \"offline\",\n    \"Username\": \"Solo\",\n    \"Uuid\": \"abc\",\n    \"RefreshTokenProtected\": \"\",\n    \"McTokenProtected\": \"\",\n    \"McTokenExpiresUtc\": \"0001-01-01T00:00:00\"\n  }\n]";
        fs::write(m.file(), csharp).unwrap();
        let all = m.load_all();
        assert_eq!(all.len(), 2);
        assert!(all[0].is_microsoft() && !all[1].is_microsoft());
        assert_eq!(all[0].mc_token_expires_utc, "2026-12-05T17:00:00.1234567Z");
        assert_eq!(time_util::iso_to_unix(&all[0].mc_token_expires_utc), Some(1_796_490_000));
        // Al volver a guardar, las claves siguen siendo las de siempre (PascalCase) para que el C# lo lea.
        m.save_all(&all).unwrap();
        let text = fs::read_to_string(m.file()).unwrap();
        for key in ["\"Id\"", "\"Type\"", "\"Username\"", "\"Uuid\"", "\"RefreshTokenProtected\"", "\"McTokenProtected\"", "\"McTokenExpiresUtc\""] {
            assert!(text.contains(key), "{key}");
        }
    }

    #[test]
    fn una_cuenta_de_microsoft_se_agrega_una_vez_y_sus_tokens_van_cifrados() {
        let m = manager("cuentas-ms");
        let first = m.add_or_update_microsoft(&microsoft_result("token-uno", 3600)).unwrap();
        assert!(first.is_microsoft());
        let text = fs::read_to_string(m.file()).unwrap();
        assert!(!text.contains("token-uno") && !text.contains("refresh-secreto"), "los tokens no pueden quedar en texto plano");

        // La misma cuenta (mismo UUID, aunque cambie la capitalización) se actualiza.
        let mut again = microsoft_result("token-dos", 7200);
        again.uuid = again.uuid.to_uppercase();
        again.username = "NotchRenombrado".to_string();
        let second = m.add_or_update_microsoft(&again).unwrap();
        assert_eq!(second.id, first.id);
        let all = m.load_all();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].username, "NotchRenombrado");

        // Una cuenta offline con el mismo UUID no se confunde con la de Microsoft.
        m.add_offline("Otro").unwrap();
        assert_eq!(m.load_all().len(), 2);
        // Si no se pueden cifrar los tokens, no se guarda nada.
        let sin_cifrado = AccountManager::with_protector(Paths::new(temp_dir("cuentas-sin-cifrado")), Box::new(crate::services::secret_protector::UnsupportedProtector));
        assert!(sin_cifrado.add_or_update_microsoft(&microsoft_result("t", 3600)).unwrap_err().contains("llavero"));
        assert!(sin_cifrado.load_all().is_empty());
    }

    #[test]
    fn la_cuenta_de_una_instancia_es_la_suya_o_la_predeterminada() {
        let m = manager("cuentas-resolver");
        let a = m.add_offline("A").unwrap();
        let b = m.add_offline("B").unwrap();
        let mut settings = AppSettings::default();
        let mut inst = instance("Jugador");
        assert_eq!(m.resolve(&inst, &settings), None);
        settings.default_account_id = b.id.clone();
        assert_eq!(m.resolve(&inst, &settings), Some(b.clone()));
        inst.account_id = a.id.clone();
        assert_eq!(m.resolve(&inst, &settings), Some(a.clone()));
        // Una cuenta que ya no existe: se cae a la predeterminada.
        inst.account_id = "borrada".to_string();
        assert_eq!(m.resolve(&inst, &settings), Some(b));
    }

    #[test]
    fn la_sesion_offline_no_usa_la_red() {
        let m = manager("sesion-offline");
        let now = time_util::now_unix();
        // Sin cuenta: offline con el nombre de la instancia.
        let s = m.session_for(None, &instance("Notch"), &auth_sin_red(), now).unwrap();
        assert_eq!((s.username.as_str(), s.uuid.as_str(), s.access_token.as_str(), s.user_type.as_str()), ("Notch", "b50ad385829d3141a2167e7d7539ba7f", "0", "legacy"));
        // Con una cuenta offline: la de la cuenta.
        let acc = m.add_offline("Otra").unwrap();
        let s = m.session_for(Some(&acc), &instance("Notch"), &auth_sin_red(), now).unwrap();
        assert_eq!((s.username.as_str(), s.uuid.as_str(), s.user_type.as_str()), ("Otra", acc.uuid.as_str(), "legacy"));
    }

    #[test]
    fn una_sesion_de_microsoft_vigente_no_pide_nada_a_internet() {
        let m = manager("sesion-ms-vigente");
        let acc = m.add_or_update_microsoft(&microsoft_result("token-vigente", 3600)).unwrap();
        let s = m.session_for(Some(&acc), &instance("x"), &auth_sin_red(), time_util::now_unix()).unwrap();
        assert_eq!((s.username.as_str(), s.access_token.as_str(), s.user_type.as_str()), ("Notch", "token-vigente", "msa"));
        assert_eq!(s.uuid, "b50ad385829d3141a2167e7d7539ba7f");
    }

    #[test]
    fn una_sesion_vencida_se_renueva_y_se_guarda() {
        let m = manager("sesion-ms-vencida");
        let acc = m.add_or_update_microsoft(&microsoft_result("token-viejo", 60)).unwrap(); // vence en 1 minuto: ya cuenta como vencida
        let base = start_server(vec![
            (200, json!({"access_token": "ms-nuevo", "refresh_token": "refresh-nuevo"}).to_string().into_bytes()),
            (200, json!({"Token": "xbl", "DisplayClaims": {"xui": [{"uhs": "u"}]}}).to_string().into_bytes()),
            (200, json!({"Token": "xsts"}).to_string().into_bytes()),
            (200, json!({"access_token": "token-nuevo", "expires_in": 86400}).to_string().into_bytes()),
            (200, json!({"id": "b50ad385829d3141a2167e7d7539ba7f", "name": "Notch"}).to_string().into_bytes()),
        ]);
        let auth = MicrosoftAuth::new(HttpClient::new(), "x").with_endpoints(Endpoints::all_at(&base));
        let s = m.session_for(Some(&acc), &instance("x"), &auth, time_util::now_unix()).unwrap();
        assert_eq!(s.access_token, "token-nuevo");
        // Quedó guardado para la próxima vez: ahora ya no hace falta la red.
        let stored = m.get(&acc.id).unwrap();
        assert_eq!(m.protector.unprotect(&stored.mc_token_protected), "token-nuevo");
        assert_eq!(m.protector.unprotect(&stored.refresh_token_protected), "refresh-nuevo");
        let again = m.session_for(Some(&stored), &instance("x"), &auth_sin_red(), time_util::now_unix()).unwrap();
        assert_eq!(again.access_token, "token-nuevo");
    }

    #[test]
    fn los_problemas_de_la_sesion_de_microsoft_se_explican() {
        let m = manager("sesion-ms-errores");
        let now = time_util::now_unix();
        // Falta el refresh token (por ejemplo, cifrado por otro usuario de Windows).
        let mut acc = m.add_or_update_microsoft(&microsoft_result("t", 60)).unwrap();
        acc.refresh_token_protected = "***".to_string();
        let error = m.session_for(Some(&acc), &instance("x"), &auth_sin_red(), now).unwrap_err();
        assert!(error.contains("Falta la sesión guardada de Notch"), "{error}");
        // El refresh token ya no sirve.
        let acc = m.add_or_update_microsoft(&microsoft_result("t", 60)).unwrap();
        let base = start_server(vec![(400, json!({"error": "invalid_grant"}).to_string().into_bytes())]);
        let auth = MicrosoftAuth::new(HttpClient::new(), "x").with_endpoints(Endpoints::all_at(&base));
        assert!(m.session_for(Some(&acc), &instance("x"), &auth, now).unwrap_err().contains("La sesión de Microsoft venció"));
        // El token vigente no se puede descifrar.
        let mut vigente = m.add_or_update_microsoft(&microsoft_result("t", 3600)).unwrap();
        vigente.mc_token_protected = "***".to_string();
        // (vigente pero ilegible: como `mc_token_protected` no está vacío, no se renueva y se avisa)
        assert!(m.session_for(Some(&vigente), &instance("x"), &auth_sin_red(), now).unwrap_err().contains("No se pudo leer la sesión guardada"));
    }

    #[test]
    fn la_cuenta_nueva_pasa_a_ser_la_predeterminada_cuando_conviene() {
        let offline = Account { id: "off".to_string(), kind: "offline".to_string(), username: "A".to_string(), ..Account::default() };
        let offline2 = Account { id: "off2".to_string(), ..offline.clone() };
        let microsoft = Account { id: "ms".to_string(), kind: "microsoft".to_string(), username: "B".to_string(), ..Account::default() };
        let microsoft2 = Account { id: "ms2".to_string(), ..microsoft.clone() };
        let todas = vec![offline.clone(), offline2.clone(), microsoft.clone(), microsoft2.clone()];
        let nueva = |actual: &str, added: &Account| default_after_adding(actual, &todas, added);

        // Sin predeterminada (o con una que ya no existe) la primera que se agrega lo es.
        assert_eq!(nueva("", &offline), Some("off".to_string()));
        assert_eq!(nueva("", &microsoft), Some("ms".to_string()));
        assert_eq!(nueva("borrada", &offline), Some("off".to_string()));
        // Una de Microsoft le gana a una offline.
        assert_eq!(nueva("off", &microsoft), Some("ms".to_string()));
        // Una offline no le saca el lugar a nadie.
        assert_eq!(nueva("ms", &offline2), None);
        assert_eq!(nueva("off", &offline2), None);
        // Entre dos de Microsoft se queda la que estaba.
        assert_eq!(nueva("ms", &microsoft2), None);
        // Si ya es la predeterminada, no hay nada que cambiar.
        assert_eq!(nueva("ms", &microsoft), None);
    }

    #[test]
    fn session_for_instance_junta_todo() {
        let m = manager("sesion-instancia");
        let acc = m.add_offline("Elegida").unwrap();
        let mut settings = AppSettings::default();
        settings.default_account_id = acc.id.clone();
        let s = m.session_for_instance(&instance("Ignorado"), &settings, &auth_sin_red()).unwrap();
        assert_eq!(s.username, "Elegida");
        let sin_cuenta = m.session_for_instance(&instance("Ignorado"), &AppSettings::default(), &auth_sin_red()).unwrap();
        assert_eq!(sin_cuenta.username, "Ignorado");
    }
}
