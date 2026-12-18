//! Pasar la descripción de un mod (Markdown de Modrinth o HTML de CurseForge) a texto simple, partido en renglones para mostrarlo.

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        match tail.find(';').filter(|&end| end <= 10) {
            Some(end) => {
                let name = &tail[1..end];
                let decoded = match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" | "#39" => Some('\''),
                    "nbsp" => Some(' '),
                    _ => name.strip_prefix('#').and_then(|n| if let Some(hex) = n.strip_prefix(['x', 'X']) { u32::from_str_radix(hex, 16).ok() } else { n.parse().ok() }).and_then(char::from_u32),
                };
                match decoded {
                    Some(c) => {
                        out.push(c);
                        rest = &tail[end + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &tail[1..];
                    }
                }
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Saca las etiquetas HTML; los cortes de párrafo, renglón y lista se vuelven saltos de línea.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut skip_until: Option<&str> = None;
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        if skip_until.is_none() {
            out.push_str(&rest[..start]);
        }
        let tail = &rest[start..];
        let Some(end) = tail.find('>') else {
            rest = "";
            break;
        };
        let tag = tail[1..end].trim().to_ascii_lowercase();
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        match skip_until {
            Some(close) => {
                if tag == close {
                    skip_until = None;
                }
            }
            None => match (name.as_str(), tag.starts_with('/')) {
                ("script", false) => skip_until = Some("/script"),
                ("style", false) => skip_until = Some("/style"),
                ("br", _) | ("p", true) | ("div", true) | ("li", true) | ("tr", true) | ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) | ("ul" | "ol", _) => out.push('\n'),
                ("li", false) => out.push_str("\n• "),
                ("p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => out.push('\n'),
                _ => {}
            },
        }
        rest = &tail[end + 1..];
    }
    if skip_until.is_none() {
        out.push_str(rest);
    }
    decode_entities(&out)
}

/// Markdown (con algo de HTML adentro, como en Modrinth) a texto: sin imágenes, enlaces ni marcas de formato.
pub fn markdown_to_text(markdown: &str) -> String {
    let mut lines = Vec::new();
    let mut in_code = false;
    for raw in markdown.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            lines.push(format!("    {line}"));
            continue;
        }
        let mut text = line.trim_start().trim_start_matches('#').trim_start().trim_start_matches('>').trim_start().to_string();
        if let Some(item) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")).or_else(|| text.strip_prefix("+ ")) {
            text = format!("• {item}");
        }
        text = strip_links(&text).replace("**", "").replace("__", "").replace('`', "");
        lines.push(text);
    }
    html_to_text(&lines.join("\n"))
}

/// `![alt](url)` desaparece y `[texto](url)` queda como `texto`.
fn strip_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let image = chars[i] == '!' && chars.get(i + 1) == Some(&'[');
        if chars[i] == '[' || image {
            let open = if image { i + 1 } else { i };
            if let Some(close) = chars[open..].iter().position(|&c| c == ']').map(|p| open + p) {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close + 2..].iter().position(|&c| c == ')').map(|p| close + 2 + p) {
                        if !image {
                            out.extend(&chars[open + 1..close]);
                        }
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Parte el texto en renglones de hasta `width` letras (por palabras), sin renglones vacíos repetidos.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut blank = true;
    for paragraph in text.lines() {
        let paragraph = paragraph.trim_end();
        if paragraph.trim().is_empty() {
            if !blank {
                lines.push(String::new());
            }
            blank = true;
            continue;
        }
        blank = false;
        let indent: String = paragraph.chars().take_while(|c| *c == ' ').collect();
        let mut current = indent.clone();
        for word in paragraph.split_whitespace() {
            let used = current.chars().count();
            if used > indent.len() && used + 1 + word.chars().count() > width {
                lines.push(std::mem::replace(&mut current, indent.clone()));
            }
            if current.chars().count() > indent.len() {
                current.push(' ');
            }
            current.push_str(word);
        }
        lines.push(current);
    }
    while lines.last().map_or(false, |l| l.is_empty()) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_html_pierde_las_etiquetas_y_decodifica() {
        let text = html_to_text("<h2>Hola</h2><p>Un &amp; dos&nbsp;tres &#233;</p><script>x()</script><ul><li>uno</li><li>dos</li></ul>");
        assert!(text.contains("Hola") && text.contains("Un & dos tres é") && !text.contains("x()"));
        assert!(text.contains("• uno") && text.contains("• dos"));
    }

    #[test]
    fn el_markdown_pierde_el_formato() {
        let text = markdown_to_text("# Título\n\n**Negrita** y [un enlace](https://x.y) ![img](a.png)\n- item\n```\ncodigo\n```");
        assert_eq!(text.lines().next(), Some("Título"));
        assert!(text.contains("Negrita y un enlace ") && !text.contains("http") && text.contains("• item") && text.contains("    codigo"));
    }

    #[test]
    fn parte_en_renglones_sin_cortar_palabras() {
        let lines = wrap("uno dos tres cuatro cinco\n\n\n\nseis", 10);
        assert_eq!(lines, vec!["uno dos", "tres", "cuatro", "cinco", "", "seis"]);
    }
}
