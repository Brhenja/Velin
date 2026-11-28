/// Separa una línea de argumentos respetando las comillas dobles (`"a b"` cuenta como uno solo).
pub fn split(line: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let line = match line {
        Some(l) if !l.trim().is_empty() => l,
        _ => return args,
    };

    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for ch in line.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            has_token = true;
            continue;
        }
        if ch.is_whitespace() && !in_quotes {
            if has_token {
                args.push(std::mem::take(&mut current));
                has_token = false;
            }
            continue;
        }
        current.push(ch);
        has_token = true;
    }
    if has_token {
        args.push(current);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respeta_comillas() {
        assert_eq!(split(Some("-Xmx2G \"-Dfoo=a b\" x")), vec!["-Xmx2G", "-Dfoo=a b", "x"]);
    }

    #[test]
    fn vacio_y_nulo() {
        assert!(split(Some("   ")).is_empty());
        assert!(split(None).is_empty());
    }

    #[test]
    fn comillas_vacias_cuentan_como_argumento() {
        assert_eq!(split(Some("a \"\" b")), vec!["a", "", "b"]);
    }
}
