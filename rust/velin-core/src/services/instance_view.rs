//! Qué instancias se ven en la lista principal y en qué orden (port de `MainForm.Reload` del C#): filtro por grupo y tres órdenes.

use crate::models::Instance;
use super::time_util;

/// Los nombres de orden que guarda `settings.json` (`InstanceSort`), en el orden del desplegable.
pub const SORT_MODES: [&str; 3] = ["name", "lastPlayed", "playTime"];

/// El número del desplegable para un nombre de orden (0 = nombre si no se conoce).
pub fn sort_index(mode: &str) -> usize {
    SORT_MODES.iter().position(|m| m.eq_ignore_ascii_case(mode.trim())).unwrap_or(0)
}

pub fn sort_mode(index: usize) -> &'static str {
    SORT_MODES.get(index).copied().unwrap_or("name")
}

/// Los grupos que existen, sin repetir (sin importar mayúsculas) y ordenados. No incluye "todos".
pub fn group_names(all: &[Instance]) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for instance in all {
        let g = instance.group.trim();
        if !g.is_empty() && !groups.iter().any(|existing| existing.eq_ignore_ascii_case(g)) {
            groups.push(g.to_string());
        }
    }
    groups.sort_by_key(|g| g.to_lowercase());
    groups
}

/// Posiciones (dentro de `all`) de las instancias que se muestran, ya en orden. `group` vacío = todas.
pub fn view(all: &[Instance], sort: usize, group: &str) -> Vec<usize> {
    let group = group.trim();
    let mut shown: Vec<usize> = (0..all.len()).filter(|&i| group.is_empty() || all[i].group.trim().eq_ignore_ascii_case(group)).collect();
    let name = |i: usize| all[i].name.to_lowercase();
    match sort_mode(sort) {
        "lastPlayed" => {
            // Las jugadas más recientemente primero; las que nunca se jugaron (o con fecha ilegible) al final.
            let played = |i: usize| all[i].last_played_utc.as_deref().and_then(time_util::iso_to_unix).unwrap_or(i64::MIN);
            shown.sort_by(|&a, &b| played(b).cmp(&played(a)).then_with(|| name(a).cmp(&name(b))));
        }
        "playTime" => shown.sort_by(|&a, &b| all[b].total_play_seconds.cmp(&all[a].total_play_seconds).then_with(|| name(a).cmp(&name(b)))),
        _ => shown.sort_by_key(|&i| name(i)),
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(name: &str, group: &str, last: Option<&str>, seconds: i64) -> Instance {
        Instance { name: name.to_string(), group: group.to_string(), last_played_utc: last.map(|s| s.to_string()), total_play_seconds: seconds, ..Instance::default() }
    }

    fn sample() -> Vec<Instance> {
        vec![
            inst("Zeta", "Survival", Some("2026-12-01T10:00:00Z"), 100),
            inst("alfa", "", None, 5000),
            inst("Beta", "survival", Some("2026-12-05T10:00:00.1234567Z"), 100),
            inst("Gamma", " Creativo ", Some("2026-11-01T10:00:00Z"), 0),
        ]
    }

    fn names(all: &[Instance], idx: &[usize]) -> Vec<String> {
        idx.iter().map(|&i| all[i].name.clone()).collect()
    }

    #[test]
    fn los_nombres_de_orden_van_y_vuelven() {
        assert_eq!(sort_index("name"), 0);
        assert_eq!(sort_index("lastPlayed"), 1);
        assert_eq!(sort_index("LASTPLAYED"), 1);
        assert_eq!(sort_index("playTime"), 2);
        assert_eq!(sort_index("cosa rara"), 0);
        assert_eq!(sort_index(""), 0);
        for (i, mode) in SORT_MODES.iter().enumerate() {
            assert_eq!(sort_mode(i), *mode);
        }
        assert_eq!(sort_mode(99), "name");
    }

    #[test]
    fn los_grupos_no_se_repiten_y_van_ordenados() {
        assert_eq!(group_names(&sample()), vec!["Creativo", "Survival"]);
        assert!(group_names(&[inst("a", "", None, 0)]).is_empty());
        assert!(group_names(&[]).is_empty());
    }

    #[test]
    fn por_nombre_sin_importar_mayusculas() {
        let all = sample();
        assert_eq!(names(&all, &view(&all, 0, "")), vec!["alfa", "Beta", "Gamma", "Zeta"]);
    }

    #[test]
    fn por_ultima_vez_jugada_las_nunca_jugadas_al_final() {
        let all = sample();
        assert_eq!(names(&all, &view(&all, 1, "")), vec!["Beta", "Zeta", "Gamma", "alfa"]);
    }

    #[test]
    fn por_tiempo_jugado_y_a_igual_tiempo_por_nombre() {
        let all = sample();
        assert_eq!(names(&all, &view(&all, 2, "")), vec!["alfa", "Beta", "Zeta", "Gamma"]);
    }

    #[test]
    fn el_filtro_de_grupo_no_distingue_mayusculas_ni_espacios() {
        let all = sample();
        assert_eq!(names(&all, &view(&all, 0, "SURVIVAL")), vec!["Beta", "Zeta"]);
        assert_eq!(names(&all, &view(&all, 0, "creativo")), vec!["Gamma"]);
        assert!(view(&all, 0, "No existe").is_empty());
        assert_eq!(view(&all, 0, "  ").len(), 4);
    }
}
