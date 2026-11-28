/// Cuentas del escalado por DPI (sin pantallas, para poder probarlas).

/// Escala un valor en píxeles. Redondea hacia afuera en los .5 (37,5 -> 38), igual que la versión en C#.
pub fn scale(value: i32, ratio: f32) -> i32 {
    (value as f64 * ratio as f64).round() as i32
}

pub fn scale_dpi(value: i32, old_dpi: i32, new_dpi: i32) -> i32 {
    if old_dpi <= 0 || new_dpi <= 0 {
        value
    } else {
        scale(value, new_dpi as f32 / old_dpi as f32)
    }
}

/// Cuando una ventana se agranda, la escala se limita para que siga entrando en la pantalla (área de trabajo),
/// pero nunca baja de 1. Cuando se achica se respeta tal cual.
pub fn fit_ratio(desired: f32, width: i32, height: i32, area_width: i32, area_height: i32) -> f32 {
    if desired <= 1.0 || width <= 0 || height <= 0 {
        return desired;
    }
    let fit = (area_width as f32 / width as f32).min(area_height as f32 / height as f32);
    1.0_f32.max(desired.min(fit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escala_a_150_y_125_por_ciento() {
        assert_eq!(scale_dpi(34, 96, 144), 51);
        assert_eq!(scale_dpi(30, 96, 120), 38); // 37,5 redondea a 38
        assert_eq!(scale_dpi(10, 96, 96), 10);
        assert_eq!(scale_dpi(0, 96, 192), 0);
        assert_eq!(scale_dpi(12, 0, 144), 12); // DPI inválido: sin cambios
    }

    #[test]
    fn fit_ratio_limita_el_agrandado() {
        assert_eq!(fit_ratio(1.5, 800, 579, 1920, 1040), 1.5);
        assert!((fit_ratio(1.5, 900, 1000, 1920, 1040) - 1.04).abs() < 0.001);
        assert_eq!(fit_ratio(1.5, 2000, 1500, 1920, 1040), 1.0);
        assert_eq!(fit_ratio(0.67, 1200, 868, 1920, 1040), 0.67);
    }
}
