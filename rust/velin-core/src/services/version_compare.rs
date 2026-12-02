use std::cmp::Ordering;

// Los números que hay en el texto, en orden ("21.1.219" -> [21, 1, 219]; "1.20.1-47.1.106" -> [1, 20, 1, 47, 1, 106]).
fn number_parts(text: &str) -> Vec<u64> {
    let mut parts = Vec::new();
    let mut current: Option<u64> = None;
    for c in text.chars() {
        if let Some(d) = c.to_digit(10) {
            current = Some(current.unwrap_or(0).saturating_mul(10).saturating_add(d as u64));
        } else if let Some(n) = current.take() {
            parts.push(n);
        }
    }
    if let Some(n) = current {
        parts.push(n);
    }
    parts
}

/// Compara versiones por número ("21.1.219" es mayor que "21.1.99"), no por texto. Si los números son iguales, desempata por texto.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (pa, pb) = (number_parts(a), number_parts(b));
    for i in 0..pa.len().max(pb.len()) {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    a.cmp(b)
}

/// Ordena de la más nueva a la más vieja.
pub fn sort_versions_desc(versions: &mut [String]) {
    versions.sort_by(|a, b| compare_versions(b, a));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_por_numero_y_no_por_texto() {
        assert_eq!(compare_versions("21.1.219", "21.1.99"), Ordering::Greater);
        assert_eq!(compare_versions("1.20.1", "1.20.10"), Ordering::Less);
        assert_eq!(compare_versions("1.21", "1.21.0"), "1.21".cmp("1.21.0"));
        assert_eq!(compare_versions("47.1.106", "47.1.106"), Ordering::Equal);
        assert_eq!(compare_versions("1.20.1-47.1.106", "1.20.1-47.1.9"), Ordering::Greater);
    }

    #[test]
    fn ordena_de_la_mas_nueva_a_la_mas_vieja() {
        let mut v: Vec<String> = ["21.1.9", "21.1.100", "20.6.5", "21.1.99"].iter().map(|s| s.to_string()).collect();
        sort_versions_desc(&mut v);
        assert_eq!(v, vec!["21.1.100", "21.1.99", "21.1.9", "20.6.5"]);
    }
}
