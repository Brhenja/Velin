use serde::{Deserialize, Serialize};

use crate::services::ids::new_guid_n;

/// Cuenta guardada en `data\accounts.json`. Las cuentas offline solo tienen nombre y UUID. En las de Microsoft los tokens
/// van cifrados (en Windows con DPAPI, igual que en la versión en C#); nunca en texto plano.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Account {
    pub id: String,
    /// "offline" o "microsoft".
    #[serde(rename = "Type")]
    pub kind: String,
    pub username: String,
    pub uuid: String,
    pub refresh_token_protected: String,
    pub mc_token_protected: String,
    pub mc_token_expires_utc: String,
}

impl Default for Account {
    fn default() -> Self {
        Account {
            id: new_guid_n(),
            kind: "offline".into(),
            username: String::new(),
            uuid: String::new(),
            refresh_token_protected: String::new(),
            mc_token_protected: String::new(),
            mc_token_expires_utc: "0001-01-01T00:00:00".into(),
        }
    }
}

impl Account {
    pub fn is_microsoft(&self) -> bool {
        self.kind.eq_ignore_ascii_case("microsoft")
    }

    /// "Nombre (Microsoft)" o "Nombre (offline)".
    pub fn display(&self) -> String {
        let suffix = if self.is_microsoft() { "Microsoft" } else { "offline" };
        format!("{} ({})", self.username, suffix)
    }
}

/// Lo que necesita el juego para arrancar con una cuenta.
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchSession {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    /// "legacy" para offline, "msa" para Microsoft.
    pub user_type: String,
}

impl Default for LaunchSession {
    fn default() -> Self {
        LaunchSession {
            username: String::new(),
            uuid: String::new(),
            access_token: "0".into(),
            user_type: "legacy".into(),
        }
    }
}
