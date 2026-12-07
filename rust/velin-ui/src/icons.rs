//! Los íconos de los botones, dibujados por código (igual que `Icons.cs` de la versión en C#): sin imágenes ni fuentes que cargar y
//! con el color del texto del botón.

use crate::canvas::{Canvas, Rect};
use crate::color::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Play,
    Puzzle,
    Chest,
    Plus,
    Minus,
    Gear,
    Folder,
    Head,
}

fn outline(canvas: &mut Canvas, points: &[(f32, f32)], width: f32, color: Color) {
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        canvas.stroke_line(a.0, a.1, b.0, b.1, width, color);
    }
}

/// Dibuja el ícono centrado en `bounds` (se usa el lado más corto, como un cuadrado).
pub fn draw_icon(canvas: &mut Canvas, kind: IconKind, bounds: Rect, color: Color) {
    if bounds.w < 6.0 || bounds.h < 6.0 {
        return;
    }
    let s = bounds.w.min(bounds.h);
    let x0 = bounds.x + (bounds.w - s) / 2.0;
    let y0 = bounds.y + (bounds.h - s) / 2.0;
    let pw = (s / 11.0).max(1.6);
    let p = |u: f32, v: f32| (x0 + u * s, y0 + v * s);
    // Un rectángulo (u, v, ancho, alto) como cuatro esquinas.
    let corners = |u: f32, v: f32, w: f32, h: f32| [p(u, v), p(u + w, v), p(u + w, v + h), p(u, v + h)];

    match kind {
        IconKind::Plus => {
            let (a, b, c, d) = (p(0.18, 0.5), p(0.82, 0.5), p(0.5, 0.18), p(0.5, 0.82));
            canvas.stroke_line(a.0, a.1, b.0, b.1, pw, color);
            canvas.stroke_line(c.0, c.1, d.0, d.1, pw, color);
        }
        IconKind::Minus => {
            let (a, b) = (p(0.18, 0.5), p(0.82, 0.5));
            canvas.stroke_line(a.0, a.1, b.0, b.1, pw, color);
        }
        IconKind::Play => {
            canvas.fill_polygon(&[p(0.26, 0.14), p(0.88, 0.5), p(0.26, 0.86)], color);
        }
        IconKind::Gear => {
            // Aro con 8 dientes cortos y un hueco en el centro.
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let from = p(0.5 + a.cos() * 0.33, 0.5 + a.sin() * 0.33);
                let to = p(0.5 + a.cos() * 0.47, 0.5 + a.sin() * 0.47);
                canvas.stroke_line(from.0, from.1, to.0, to.1, pw * 1.5, color);
            }
            let c = p(0.5, 0.5);
            canvas.stroke_circle(c.0, c.1, 0.30 * s, pw, color);
            canvas.stroke_circle(c.0, c.1, 0.11 * s, pw, color);
        }
        IconKind::Puzzle => {
            // Pieza de rompecabezas: cuerpo cuadrado con una perilla arriba y otra a la derecha.
            canvas.fill_polygon(&corners(0.14, 0.30, 0.60, 0.60), color);
            let top = p(0.44, 0.22);
            canvas.fill_circle(top.0, top.1, 0.13 * s, color);
            let right = p(0.80, 0.60);
            canvas.fill_circle(right.0, right.1, 0.13 * s, color);
        }
        IconKind::Folder => {
            // Carpeta: solapa arriba a la izquierda y cuerpo.
            outline(canvas, &[p(0.10, 0.78), p(0.10, 0.24), p(0.40, 0.24), p(0.50, 0.36), p(0.90, 0.36), p(0.90, 0.78)], pw, color);
        }
        IconKind::Head => {
            // Cabeza de Minecraft simple: cara blanca con borde del color del texto, ojos y boca negros.
            let face = corners(0.12, 0.12, 0.76, 0.76);
            canvas.fill_polygon(&face, Color::rgb(255, 255, 255));
            outline(canvas, &face, (s / 14.0).max(1.0), color);
            let black = Color::rgb(0, 0, 0);
            canvas.fill_polygon(&corners(0.27, 0.36, 0.15, 0.15), black);
            canvas.fill_polygon(&corners(0.58, 0.36, 0.15, 0.15), black);
            canvas.fill_polygon(&corners(0.33, 0.62, 0.34, 0.11), black);
        }
        IconKind::Chest => {
            // Cofre: tapa, cuerpo y cerradura.
            outline(canvas, &corners(0.12, 0.20, 0.76, 0.26), pw, color);
            outline(canvas, &corners(0.12, 0.46, 0.76, 0.38), pw, color);
            canvas.fill_polygon(&corners(0.43, 0.38, 0.14, 0.20), color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG: u32 = 0x00112233;

    fn render(kind: IconKind, size: usize, scale: f32) -> Vec<u32> {
        let mut buffer = vec![BG; size * size];
        {
            let mut canvas = Canvas::new(&mut buffer, size, size, scale);
            let logical = size as f32 / scale;
            draw_icon(&mut canvas, kind, Rect::new(0.0, 0.0, logical, logical), Color::rgb(240, 225, 192));
        }
        buffer
    }

    fn painted(buffer: &[u32]) -> usize {
        buffer.iter().filter(|&&p| p != BG).count()
    }

    #[test]
    fn cada_icono_dibuja_algo_y_deja_los_bordes_libres() {
        for kind in [IconKind::Play, IconKind::Puzzle, IconKind::Chest, IconKind::Plus, IconKind::Minus, IconKind::Gear, IconKind::Folder, IconKind::Head] {
            for (size, scale) in [(32usize, 1.0f32), (48, 1.5)] {
                let b = render(kind, size, scale);
                assert!(painted(&b) > 15, "{kind:?} a escala {scale}: casi no dibuja nada");
                // La primera fila (y la última) quedan vacías: el ícono respeta su margen. (Los dientes del engranaje, con la
                // punta redondeada, llegan justo hasta el borde.)
                if kind != IconKind::Gear {
                    assert!(b[..size].iter().all(|&p| p == BG), "{kind:?}: pinta sobre el borde de arriba");
                    assert!(b[size * (size - 1)..].iter().all(|&p| p == BG), "{kind:?}: pinta sobre el borde de abajo");
                }
            }
        }
    }

    #[test]
    fn el_mas_tiene_centro_y_deja_las_esquinas_vacias_y_el_menos_es_horizontal() {
        let plus = render(IconKind::Plus, 32, 1.0);
        assert_ne!(plus[16 * 32 + 16], BG);
        assert_eq!(plus[3 * 32 + 3], BG);
        assert_eq!(plus[28 * 32 + 28], BG);
        let minus = render(IconKind::Minus, 32, 1.0);
        assert_ne!(minus[16 * 32 + 16], BG);
        assert_eq!(minus[8 * 32 + 16], BG, "el menos no tiene parte vertical");
    }

    #[test]
    fn la_flecha_de_jugar_apunta_a_la_derecha() {
        let play = render(IconKind::Play, 40, 1.0);
        // Cerca del borde izquierdo el triángulo ocupa casi todo el alto; cerca de la punta, solo el medio.
        let column = |x: usize| (0..40).filter(|&y| play[y * 40 + x] != BG).count();
        assert!(column(12) > column(32), "{} vs {}", column(12), column(32));
        assert_ne!(play[20 * 40 + 20], BG);
    }

    #[test]
    fn un_cuadro_demasiado_chico_no_dibuja() {
        let mut buffer = vec![BG; 100];
        let mut canvas = Canvas::new(&mut buffer, 10, 10, 1.0);
        draw_icon(&mut canvas, IconKind::Gear, Rect::new(0.0, 0.0, 5.0, 5.0), Color::rgb(255, 255, 255));
        assert!(buffer.iter().all(|&p| p == BG));
    }

    #[test]
    fn la_cabeza_tiene_cara_blanca_y_ojos_negros() {
        let head = render(IconKind::Head, 48, 1.0);
        let at = |x: usize, y: usize| head[y * 48 + x];
        assert_eq!(at(24, 14), 0x00FFFFFF); // frente
        assert_eq!(at(16, 21), 0x00000000); // ojo izquierdo
    }
}
