//! Fechas sin librerías: segundos desde 1970 <-> texto ISO 8601 en UTC (`2026-12-05T17:00:00Z`), que es lo que guarda el C# en
//! `accounts.json` (`McTokenExpiresUtc`). Todo es UTC.

use std::time::{SystemTime, UNIX_EPOCH};

/// Segundos desde 1970-01-01 00:00:00 UTC.
pub fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Días desde 1970-01-01 -> (año, mes 1-12, día 1-31), calendario gregoriano.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

/// (año, mes, día) -> días desde 1970-01-01.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let month_shifted = if month > 2 { month as i64 - 3 } else { month as i64 + 9 };
    let doy = (153 * month_shifted + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `1700000000` -> `2023-11-14T22:13:20Z`.
pub fn unix_to_iso(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs = unix_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

fn number(text: &str) -> Option<i64> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse::<i64>().ok()
}

/// Lee `2026-12-05T17:00:00Z`, con o sin fracción de segundo (`...00.1234567Z`), con `Z`, con desfase (`+02:00`) o sin nada (se toma
/// como UTC). `None` si no se entiende.
pub fn iso_to_unix(text: &str) -> Option<i64> {
    let text = text.trim();
    if !text.is_ascii() || text.len() < 19 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || !(bytes[10] == b'T' || bytes[10] == b' ') || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let year = number(&text[0..4])?;
    let month = number(&text[5..7])? as u32;
    let day = number(&text[8..10])? as u32;
    let hour = number(&text[11..13])?;
    let minute = number(&text[14..16])?;
    let second = number(&text[17..19])?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        rest = &fraction[digits..];
    }
    let offset_seconds = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let body = &rest[1..];
            let (h, m) = if body.len() == 5 && body.as_bytes()[2] == b':' {
                (number(&body[0..2])?, number(&body[3..5])?)
            } else if body.len() == 4 {
                (number(&body[0..2])?, number(&body[2..4])?)
            } else if body.len() == 2 {
                (number(body)?, 0)
            } else {
                return None;
            };
            sign * (h * 3600 + m * 60)
        }
    };
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_segundos_a_texto_y_de_vuelta() {
        assert_eq!(unix_to_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(unix_to_iso(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(unix_to_iso(951_782_400), "2000-02-29T00:00:00Z"); // año bisiesto
        assert_eq!(unix_to_iso(-1), "1969-12-31T23:59:59Z");
        assert_eq!(iso_to_unix("2023-11-14T22:13:20Z"), Some(1_700_000_000));
        assert_eq!(iso_to_unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso_to_unix("1969-12-31T23:59:59Z"), Some(-1));
    }

    #[test]
    fn ida_y_vuelta_en_un_rango_enorme() {
        let mut t: i64 = -3_000_000_000;
        while t < 6_000_000_000 {
            let text = unix_to_iso(t);
            assert_eq!(iso_to_unix(&text), Some(t), "{text}");
            t += 123_457;
        }
        for days in [-719_162_i64, -1, 0, 59, 60, 11_016, 19_000, 100_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn lo_que_escribe_c_sharp_se_lee() {
        // DateTime en UTC con 7 decimales y Z.
        assert_eq!(iso_to_unix("2023-11-14T22:13:20.1234567Z"), Some(1_700_000_000));
        // El valor por defecto de un DateTime vacío (año 1).
        assert_eq!(iso_to_unix("0001-01-01T00:00:00"), Some(-62_135_596_800));
        // Sin Z se toma como UTC; con desfase se corrige.
        assert_eq!(iso_to_unix("2023-11-14T22:13:20"), Some(1_700_000_000));
        assert_eq!(iso_to_unix("2023-11-15T00:13:20+02:00"), Some(1_700_000_000));
        assert_eq!(iso_to_unix("2023-11-14T17:13:20-05:00"), Some(1_700_000_000));
        assert_eq!(iso_to_unix("2023-11-14 22:13:20Z"), Some(1_700_000_000));
        assert_eq!(iso_to_unix("  2023-11-14T22:13:20Z  "), Some(1_700_000_000));
    }

    #[test]
    fn lo_que_no_es_una_fecha_da_none() {
        for text in ["", "ayer", "2023-11-14", "2023-13-14T22:13:20Z", "2023-11-32T22:13:20Z", "2023-11-14T25:13:20Z", "2023/11/14T22:13:20Z", "2023-11-14T22:13:20.Z", "2023-11-14T22:13:20X", "2023-11-14T22:13:20+9", "añoo-11-14T22:13:20Z"] {
            assert_eq!(iso_to_unix(text), None, "{text}");
        }
    }

    #[test]
    fn ahora_es_razonable() {
        assert!(now_unix() > 1_700_000_000);
    }
}
