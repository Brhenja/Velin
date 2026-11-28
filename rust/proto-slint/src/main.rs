// Sin ventana de consola en la versión release (Windows).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::rc::Rc;

use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};
use velin_core::models::theme::parse_hex_color;
use velin_core::models::{Instance, ModLoader};
use velin_core::services::language::Localization;
use velin_core::services::paths::Paths;
use velin_core::services::{instances, settings, themes};

slint::include_modules!();

fn color(hex: &str, fallback: [u8; 3]) -> Color {
    let [r, g, b] = parse_hex_color(hex).unwrap_or(fallback);
    Color::from_rgb_u8(r, g, b)
}

/// Si no hay instancias reales en `data\instances` se muestran 20 de ejemplo, para poder medir una lista con contenido.
fn sample_instances() -> Vec<Instance> {
    (1..=20)
        .map(|n| {
            let mut i = Instance::default();
            i.name = format!("Instancia de ejemplo {n}");
            i.mc_version = if n % 2 == 0 { "1.21.1".into() } else { "1.20.1".into() };
            i.loader = if n % 3 == 0 { ModLoader::NeoForge } else { ModLoader::Fabric };
            i.total_play_seconds = n * 1500;
            i
        })
        .collect()
}

fn main() -> Result<(), slint::PlatformError> {
    // Los mismos archivos que usa la versión en C#: data\settings.json, data\instances, Assets\Lang y Assets\Themes.
    let paths = Paths::from_env();
    let app_settings = settings::load(&paths);
    let loc = Localization::load(Some(&app_settings.language), &paths.built_in_lang_dir(), &paths.user_lang_dir());
    let theme = themes::find_by_name(&paths, &app_settings.theme_name);

    let mut list = instances::load_all(&paths);
    let real = !list.is_empty();
    if !real {
        list = sample_instances();
    }

    let ui = MainWindow::new()?;

    ui.set_bg_color(color(&theme.bg_dark, [0x3B, 0x27, 0x14]));
    ui.set_panel_color(color(&theme.control_bg, [0x5A, 0x3D, 0x22]));
    ui.set_text_color(color(&theme.control_text, [0xF0, 0xE1, 0xC0]));
    ui.set_accent_color(color(&theme.accent, [0xB9, 0x8A, 0x4F]));
    ui.set_accent_text_color(color(&theme.button_text_on_accent, [0x2A, 0x1A, 0x0D]));
    ui.set_input_bg(color(&theme.input_bg, [0xE8, 0xD9, 0xB5]));
    ui.set_input_text(color(&theme.input_text, [0x3D, 0x29, 0x14]));

    ui.set_t_new(SharedString::from(loc.t("btn_new_instance")));
    ui.set_t_play(SharedString::from(loc.t("btn_play")));
    ui.set_t_mods(SharedString::from(loc.t("ic_mods")));
    ui.set_t_modpacks(SharedString::from(loc.t("ic_modpacks")));
    ui.set_t_content(SharedString::from(loc.t("btn_content")));
    ui.set_t_open_folder(SharedString::from(loc.t("btn_open_folder")));
    ui.set_t_vault(SharedString::from(loc.t("btn_vault")));
    ui.set_t_settings(SharedString::from(loc.t("btn_settings")));
    ui.set_t_accounts(SharedString::from(loc.t("btn_accounts")));

    let cards: Vec<SharedString> = list.iter().map(|i| SharedString::from(i.list_card())).collect();
    ui.set_instances(ModelRc::from(Rc::new(VecModel::from(cards))));

    let origin = if real { "leídas de data\\instances" } else { "de ejemplo" };
    ui.set_status_text(SharedString::from(format!(
        "Prototipo Slint · tema: {} · idioma: {} · {} instancias ({})",
        theme.name,
        loc.lang(),
        list.len(),
        origin
    )));

    let names: Vec<String> = list.iter().map(|i| i.name.clone()).collect();
    let weak = ui.as_weak();
    ui.on_play(move |index| {
        if let Some(ui) = weak.upgrade() {
            let name = names.get(index as usize).cloned().unwrap_or_default();
            ui.set_status_text(SharedString::from(format!("Jugar → {name} (es un prototipo: no lanza nada)")));
        }
    });

    ui.run()
}
