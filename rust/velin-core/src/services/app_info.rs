/// Datos de la aplicación en un solo lugar (versión, autor, repositorio).
pub const NAME: &str = "Velin";
pub const AUTHOR: &str = "Brhenja";
pub const REPO_URL: &str = "https://github.com/Brhenja/Velin";

/// Versión de la 2.0 (Rust). Mientras esté en desarrollo lleva "-dev".
pub const VERSION: &str = "2.0.0-dev";

/// Identificación que se manda a Modrinth, CurseForge, Microsoft, etc.
pub fn user_agent() -> String {
    format!("{}/{} ({})", NAME, VERSION, REPO_URL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_user_agent_tiene_nombre_version_y_repo() {
        assert_eq!(user_agent(), "Velin/2.0.0-dev (https://github.com/Brhenja/Velin)");
    }
}
