//! Núcleo de Velin: todo lo que no es pantalla. Es el equivalente de `Velin.Core` (C#) y lee y escribe
//! los MISMOS archivos (`settings.json`, `instance.json`, temas e idiomas), así que los datos de `data\`
//! sirven tal cual entre la versión 1.x (C#) y la 2.0 (Rust).

pub mod models;
pub mod services;
