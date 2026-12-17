//! Drawn icons for builds without SF Symbols (Android).
//!
//! The shared UI asks for icons by SF Symbol name. iOS has the real symbols; here every name the
//! app uses is drawn from a few shapes on a 24 x 24 grid in the Material style (rounded, even
//! strokes) and rasterised with a signed-distance function, so the edges are anti-aliased at any
//! scale and no font or image files are needed.

use crate::SymbolBitmap;

type P = (f32, f32);

/// Stroke width marker: "use the width that goes with the requested weight".
const DEFAULT: f32 = f32::NAN;

enum Shape {
    Stroke { pts: Vec<P>, closed: bool, width: f32 },
    Fill(Vec<P>),
    Disc(P, f32),
    Ring(P, f32, f32),
}

/// One shape of an icon. Shapes are added in order; a `cut` shape is taken out of what is
/// there so far (the check inside a filled circle, say).
struct Op {
    shape: Shape,
    cut: bool,
}

fn add(shape: Shape) -> Op {
    Op { shape, cut: false }
}

fn cut(shape: Shape) -> Op {
    Op { shape, cut: true }
}

fn line(pts: &[P]) -> Shape {
    Shape::Stroke { pts: pts.to_vec(), closed: false, width: DEFAULT }
}

fn closed(pts: Vec<P>) -> Shape {
    Shape::Stroke { pts, closed: true, width: DEFAULT }
}

fn thin(pts: &[P], width: f32) -> Shape {
    Shape::Stroke { pts: pts.to_vec(), closed: false, width }
}

/// Points along an arc; angles in radians, 0 = right, increasing clockwise on screen.
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<P> {
    let steps = (((a1 - a0).abs() * r).ceil() as usize * 2).clamp(6, 64);
    (0..=steps)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A rounded rectangle as a closed outline.
fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<P> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut pts = Vec::new();
    pts.extend(arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0));
    pts.extend(arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2));
    pts.extend(arc(x + r, y + h - r, r, FRAC_PI_2, PI));
    pts.extend(arc(x + r, y + r, r, PI, PI + FRAC_PI_2));
    pts
}

fn rotated(pts: Vec<P>, center: P, degrees: f32) -> Vec<P> {
    let (s, c) = degrees.to_radians().sin_cos();
    pts.into_iter()
        .map(|(x, y)| {
            let (dx, dy) = (x - center.0, y - center.1);
            (center.0 + dx * c - dy * s, center.1 + dx * s + dy * c)
        })
        .collect()
}

fn star(cx: f32, cy: f32, outer: f32, inner: f32, points: usize) -> Vec<P> {
    (0..points * 2)
        .map(|i| {
            let r = if i % 2 == 0 { outer } else { inner };
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / points as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A cog: `teeth` blocks between an inner and an outer radius.
fn cog(teeth: usize) -> Vec<P> {
    let mut pts = Vec::new();
    let step = std::f32::consts::TAU / teeth as f32;
    for i in 0..teeth {
        let a = step * i as f32;
        for (offset, r) in [(-0.30, 7.2), (-0.20, 9.6), (0.20, 9.6), (0.30, 7.2)] {
            let angle = a + step * offset;
            pts.push((12.0 + r * angle.cos(), 12.0 + r * angle.sin()));
        }
    }
    pts
}

fn check_points() -> [P; 3] {
    [(7.4, 12.4), (10.7, 15.6), (16.6, 9.0)]
}

fn bell_body() -> Vec<P> {
    use std::f32::consts::PI;
    let mut pts = vec![(5.0, 18.0), (7.0, 16.0)];
    pts.extend(arc(12.0, 10.0, 5.0, PI, 2.0 * PI));
    pts.extend([(17.0, 16.0), (19.0, 18.0)]);
    pts
}

fn ops_for(name: &str) -> Option<Vec<Op>> {
    use std::f32::consts::PI;
    Some(match name {
        "house" => vec![
            add(line(&[(3.5, 11.5), (12.0, 4.0), (20.5, 11.5)])),
            add(line(&[(6.0, 10.0), (6.0, 20.0), (18.0, 20.0), (18.0, 10.0)])),
            add(line(&[(10.0, 20.0), (10.0, 14.5), (14.0, 14.5), (14.0, 20.0)])),
        ],
        "calendar" => vec![
            add(closed(rrect(4.0, 5.0, 16.0, 15.0, 3.0))),
            add(line(&[(4.0, 10.0), (20.0, 10.0)])),
            add(line(&[(8.0, 3.0), (8.0, 7.0)])),
            add(line(&[(16.0, 3.0), (16.0, 7.0)])),
        ],
        "square.grid.2x2" => vec![
            add(closed(rrect(4.0, 4.0, 6.5, 6.5, 1.5))),
            add(closed(rrect(13.5, 4.0, 6.5, 6.5, 1.5))),
            add(closed(rrect(4.0, 13.5, 6.5, 6.5, 1.5))),
            add(closed(rrect(13.5, 13.5, 6.5, 6.5, 1.5))),
        ],
        "checklist" => vec![
            add(line(&[(3.2, 5.6), (4.8, 7.2), (7.8, 3.9)])),
            add(line(&[(12.0, 5.5), (21.0, 5.5)])),
            add(line(&[(3.2, 12.1), (4.8, 13.7), (7.8, 10.4)])),
            add(line(&[(12.0, 12.0), (21.0, 12.0)])),
            add(line(&[(3.2, 18.6), (4.8, 20.2), (7.8, 16.9)])),
            add(line(&[(12.0, 18.5), (21.0, 18.5)])),
        ],
        "bell" | "bell.fill" => vec![
            add(Shape::Stroke { pts: bell_body(), closed: true, width: DEFAULT }),
            add(line(&arc(12.0, 19.5, 2.2, 0.0, PI))),
            add(line(&[(12.0, 3.8), (12.0, 5.2)])),
        ],
        "bell.slash" => vec![
            add(Shape::Stroke { pts: bell_body(), closed: true, width: DEFAULT }),
            add(line(&arc(12.0, 19.5, 2.2, 0.0, PI))),
            add(line(&[(12.0, 3.8), (12.0, 5.2)])),
            cut(thin(&[(3.5, 3.5), (20.5, 20.5)], 5.0)),
            add(line(&[(3.5, 3.5), (20.5, 20.5)])),
        ],
        "ellipsis" => vec![
            add(Shape::Disc((5.0, 12.0), 1.9)),
            add(Shape::Disc((12.0, 12.0), 1.9)),
            add(Shape::Disc((19.0, 12.0), 1.9)),
        ],
        "qrcode.viewfinder" => vec![
            add(line(&[(3.5, 8.0), (3.5, 3.5), (8.0, 3.5)])),
            add(line(&[(16.0, 3.5), (20.5, 3.5), (20.5, 8.0)])),
            add(line(&[(3.5, 16.0), (3.5, 20.5), (8.0, 20.5)])),
            add(line(&[(16.0, 20.5), (20.5, 20.5), (20.5, 16.0)])),
            add(Shape::Fill(vec![(8.0, 8.0), (11.0, 8.0), (11.0, 11.0), (8.0, 11.0)])),
            add(Shape::Fill(vec![(13.0, 8.0), (16.0, 8.0), (16.0, 11.0), (13.0, 11.0)])),
            add(Shape::Fill(vec![(8.0, 13.0), (11.0, 13.0), (11.0, 16.0), (8.0, 16.0)])),
            add(Shape::Fill(vec![(13.0, 13.0), (16.0, 13.0), (16.0, 16.0), (13.0, 16.0)])),
        ],
        "arrow.clockwise" => {
            let a0 = (-60.0f32).to_radians();
            let a1 = 225.0f32.to_radians();
            let tip_at = (12.0 + 8.0 * a1.cos(), 12.0 + 8.0 * a1.sin());
            let tangent = (-a1.sin(), a1.cos());
            let normal = (a1.cos(), a1.sin());
            let head = vec![
                (tip_at.0 + tangent.0 * 4.2, tip_at.1 + tangent.1 * 4.2),
                (tip_at.0 + normal.0 * 3.6 - tangent.0 * 0.6, tip_at.1 + normal.1 * 3.6 - tangent.1 * 0.6),
                (tip_at.0 - normal.0 * 3.6 - tangent.0 * 0.6, tip_at.1 - normal.1 * 3.6 - tangent.1 * 0.6),
            ];
            vec![add(line(&arc(12.0, 12.0, 8.0, a0, a1))), add(Shape::Fill(head))]
        }
        "chevron.left" => vec![add(line(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]))],
        "chevron.right" => vec![add(line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]))],
        "chevron.down" => vec![add(line(&[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)]))],
        "chevron.up" => vec![add(line(&[(5.0, 15.0), (12.0, 8.0), (19.0, 15.0)]))],
        "xmark" => vec![
            add(line(&[(6.0, 6.0), (18.0, 18.0)])),
            add(line(&[(18.0, 6.0), (6.0, 18.0)])),
        ],
        "doc.text" => vec![
            add(closed(vec![(6.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (6.0, 21.0)])),
            add(line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)])),
            add(line(&[(9.5, 12.5), (15.5, 12.5)])),
            add(line(&[(9.5, 16.5), (15.5, 16.5)])),
        ],
        "creditcard" => vec![
            add(closed(rrect(3.0, 5.0, 18.0, 14.0, 3.0))),
            add(line(&[(3.0, 10.0), (21.0, 10.0)])),
            add(line(&[(6.5, 15.0), (10.5, 15.0)])),
        ],
        "creditcard.fill" => vec![
            add(Shape::Fill(rrect(2.5, 4.5, 19.0, 15.0, 3.0))),
            cut(thin(&[(2.0, 9.8), (22.0, 9.8)], 2.2)),
            cut(thin(&[(6.0, 15.0), (10.0, 15.0)], 1.8)),
        ],
        "info.circle" => vec![
            add(Shape::Ring((12.0, 12.0), 9.0, DEFAULT)),
            add(Shape::Disc((12.0, 7.6), 1.15)),
            add(line(&[(12.0, 11.0), (12.0, 16.8)])),
        ],
        "info.circle.fill" => vec![
            add(Shape::Disc((12.0, 12.0), 10.0)),
            cut(Shape::Disc((12.0, 7.6), 1.2)),
            cut(thin(&[(12.0, 11.0), (12.0, 16.8)], 2.0)),
        ],
        "person" => vec![
            add(Shape::Ring((12.0, 8.0), 3.6, DEFAULT)),
            add(line(&arc(12.0, 21.5, 7.5, PI, 2.0 * PI))),
        ],
        "lock" => vec![
            add(closed(rrect(5.0, 11.0, 14.0, 10.0, 2.5))),
            {
                let mut shackle = vec![(8.0, 11.0), (8.0, 8.0)];
                shackle.extend(arc(12.0, 8.0, 4.0, PI, 2.0 * PI));
                shackle.push((16.0, 11.0));
                add(line(&shackle))
            },
        ],
        "gearshape" => vec![
            add(closed(cog(8))),
            add(Shape::Ring((12.0, 12.0), 3.0, DEFAULT)),
        ],
        "gearshape.fill" => vec![
            add(Shape::Fill(cog(8))),
            cut(Shape::Disc((12.0, 12.0), 3.3)),
        ],
        "link" => vec![
            add(closed(rotated(rrect(2.5, 13.0, 11.0, 6.0, 3.0), (12.0, 12.0), -45.0))),
            add(closed(rotated(rrect(10.5, 5.0, 11.0, 6.0, 3.0), (12.0, 12.0), -45.0))),
        ],
        "dollarsign.circle.fill" => vec![
            add(Shape::Disc((12.0, 12.0), 10.0)),
            cut(thin(
                &[
                    (15.0, 9.3), (13.6, 8.1), (10.6, 8.1), (9.1, 9.4), (9.1, 10.8), (10.6, 12.0),
                    (13.4, 12.0), (14.9, 13.2), (14.9, 14.6), (13.4, 15.9), (10.4, 15.9), (9.0, 14.7),
                ],
                1.6,
            )),
            cut(thin(&[(12.0, 5.8), (12.0, 8.1)], 1.6)),
            cut(thin(&[(12.0, 15.9), (12.0, 18.2)], 1.6)),
        ],
        "text.book.closed.fill" => vec![
            add(Shape::Fill(rrect(4.5, 2.5, 15.0, 19.0, 2.5))),
            cut(thin(&[(8.4, 2.0), (8.4, 22.0)], 1.5)),
            cut(thin(&[(11.5, 8.0), (16.0, 8.0)], 1.6)),
        ],
        "graduationcap.fill" => vec![
            add(Shape::Fill(vec![(12.0, 4.0), (23.0, 9.5), (12.0, 15.0), (1.0, 9.5)])),
            add(Shape::Fill(vec![(5.5, 12.6), (12.0, 15.9), (18.5, 12.6), (18.5, 17.0), (12.0, 20.2), (5.5, 17.0)])),
            cut(thin(&[(4.5, 11.8), (12.0, 15.5), (19.5, 11.8)], 1.3)),
        ],
        "stethoscope" => {
            let mut tube = vec![(6.0, 3.0), (6.0, 9.0)];
            tube.extend(arc(10.0, 9.0, 4.0, PI, 0.0));
            tube.extend([(14.0, 3.0)]);
            let mut stem = vec![(10.0, 13.0), (10.0, 16.0)];
            stem.extend(arc(15.0, 16.0, 5.0, PI, 0.0));
            stem.push((20.0, 13.5));
            vec![add(line(&tube)), add(line(&stem)), add(Shape::Disc((20.0, 11.8), 2.0))]
        }
        "star.fill" => vec![add(Shape::Fill(star(12.0, 12.8, 10.0, 4.4, 5)))],
        "snowflake" => {
            let arm = |deg: f32| {
                let (s, c) = deg.to_radians().sin_cos();
                add(line(&[(12.0 - 9.0 * c, 12.0 - 9.0 * s), (12.0 + 9.0 * c, 12.0 + 9.0 * s)]))
            };
            vec![arm(90.0), arm(30.0), arm(150.0)]
        }
        "map" => vec![
            add(closed(vec![
                (3.0, 6.0), (9.0, 4.0), (15.0, 6.5), (21.0, 4.5), (21.0, 18.0), (15.0, 20.0), (9.0, 17.5), (3.0, 19.5),
            ])),
            add(line(&[(9.0, 4.0), (9.0, 17.5)])),
            add(line(&[(15.0, 6.5), (15.0, 20.0)])),
        ],
        "map.fill" => vec![
            add(Shape::Fill(vec![
                (2.5, 6.0), (9.0, 3.8), (15.0, 6.3), (21.5, 4.2), (21.5, 18.2), (15.0, 20.2), (9.0, 17.7), (2.5, 19.8),
            ])),
            cut(thin(&[(9.0, 3.0), (9.0, 18.5)], 1.4)),
            cut(thin(&[(15.0, 5.5), (15.0, 21.0)], 1.4)),
        ],
        "cross.case.fill" => vec![
            add(Shape::Fill(rrect(3.0, 7.0, 18.0, 13.5, 2.5))),
            add(line(&[(9.0, 7.0), (9.0, 5.0), (15.0, 5.0), (15.0, 7.0)])),
            cut(thin(&[(12.0, 10.6), (12.0, 16.8)], 1.8)),
            cut(thin(&[(8.9, 13.7), (15.1, 13.7)], 1.8)),
        ],
        "checkmark.seal.fill" => vec![
            add(Shape::Fill(star(12.0, 12.0, 11.0, 9.4, 12))),
            cut(thin(&check_points(), 1.9)),
        ],
        "checkmark.circle.fill" => vec![
            add(Shape::Disc((12.0, 12.0), 10.0)),
            cut(thin(&check_points(), 1.9)),
        ],
        "chart.line.uptrend.xyaxis" => vec![
            add(line(&[(3.5, 3.5), (3.5, 20.5), (20.5, 20.5)])),
            add(line(&[(7.0, 16.0), (10.5, 11.5), (13.5, 14.0), (20.0, 7.0)])),
            add(line(&[(15.5, 7.0), (20.0, 7.0), (20.0, 11.5)])),
        ],
        "chart.bar.fill" => vec![
            add(Shape::Fill(rrect(3.5, 12.0, 4.8, 8.5, 1.2))),
            add(Shape::Fill(rrect(9.6, 4.5, 4.8, 16.0, 1.2))),
            add(Shape::Fill(rrect(15.7, 8.5, 4.8, 12.0, 1.2))),
        ],
        "arrow.up.right" => vec![
            add(line(&[(7.0, 17.0), (17.0, 7.0)])),
            add(line(&[(8.5, 7.0), (17.0, 7.0), (17.0, 15.5)])),
        ],
        "checkmark" => vec![add(line(&check_points()))],
        "plus" => vec![
            add(line(&[(12.0, 5.0), (12.0, 19.0)])),
            add(line(&[(5.0, 12.0), (19.0, 12.0)])),
        ],
        _ => return None,
    })
}

/// What a name this file does not know shows: never a blank hole.
fn fallback_ops() -> Vec<Op> {
    vec![
        add(Shape::Ring((12.0, 12.0), 8.0, DEFAULT)),
        add(Shape::Disc((12.0, 12.0), 1.8)),
    ]
}

fn segment_distance(p: P, a: P, b: P) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let (apx, apy) = (p.0 - a.0, p.1 - a.1);
    let len2 = abx * abx + aby * aby;
    let t = if len2 <= f32::EPSILON { 0.0 } else { ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0) };
    let (dx, dy) = (apx - abx * t, apy - aby * t);
    (dx * dx + dy * dy).sqrt()
}

fn outline_distance(p: P, pts: &[P], closed: bool) -> f32 {
    let mut best = f32::MAX;
    for pair in pts.windows(2) {
        best = best.min(segment_distance(p, pair[0], pair[1]));
    }
    if closed && pts.len() > 2 {
        best = best.min(segment_distance(p, pts[pts.len() - 1], pts[0]));
    }
    best
}

/// Distance from `p` to the shape's edge: negative inside, positive outside.
fn signed_distance(shape: &Shape, p: P, stroke: f32) -> f32 {
    let width = |w: f32| if w.is_nan() { stroke } else { w };
    match shape {
        Shape::Stroke { pts, closed, width: w } => outline_distance(p, pts, *closed) - width(*w) / 2.0,
        Shape::Fill(pts) => {
            let edge = outline_distance(p, pts, true);
            let mut inside = false;
            let mut j = pts.len() - 1;
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[j]);
                if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
                    inside = !inside;
                }
                j = i;
            }
            if inside { -edge } else { edge }
        }
        Shape::Disc(c, r) => ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt() - r,
        Shape::Ring(c, r, w) => {
            (((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt() - r).abs() - width(*w) / 2.0
        }
    }
}

/// Whether `name` has its own drawing here (anything else gets the plain fallback).
pub fn knows(name: &str) -> bool {
    ops_for(name).is_some()
}

/// `name` drawn white on transparent (premultiplied), `point_size` points tall at `scale`
/// pixels per point. `weight` follows the SF Symbol scale used by the app (3 regular, 4 medium,
/// 5 semibold).
pub fn render(name: &str, point_size: f32, weight: u8, scale: f32) -> Option<SymbolBitmap> {
    if !(point_size.is_finite() && scale.is_finite()) || point_size <= 0.0 || scale <= 0.0 {
        return None;
    }
    // The grid's glyph fills most of it; the canvas is a little larger than the point size so an
    // icon sits at the weight the SF Symbols do.
    let side = ((point_size * 1.3 * scale).ceil() as usize).clamp(8, 512);
    let units_per_px = 24.0 / side as f32;
    let px_per_unit = side as f32 / 24.0;
    let stroke = 1.55 + 0.1 * f32::from(weight.min(9));
    let ops = ops_for(name).unwrap_or_else(fallback_ops);
    let mut rgba = vec![0u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let p = ((x as f32 + 0.5) * units_per_px, (y as f32 + 0.5) * units_per_px);
            let mut acc = f32::MAX;
            for op in &ops {
                let d = signed_distance(&op.shape, p, stroke);
                acc = if op.cut { acc.max(-d) } else { acc.min(d) };
            }
            let coverage = (0.5 - acc * px_per_unit).clamp(0.0, 1.0);
            let v = (coverage * 255.0).round() as u8;
            let i = (y * side + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[v, v, v, v]);
        }
    }
    Some(SymbolBitmap { width: side, height: side, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[&str] = &[
        "house", "calendar", "square.grid.2x2", "checklist", "bell", "bell.slash", "ellipsis",
        "qrcode.viewfinder", "arrow.clockwise", "chevron.left", "chevron.right", "chevron.down", "xmark", "doc.text",
        "creditcard", "creditcard.fill", "info.circle", "info.circle.fill", "person", "lock",
        "gearshape", "gearshape.fill", "link", "dollarsign.circle.fill", "text.book.closed.fill",
        "graduationcap.fill", "stethoscope", "star.fill", "snowflake", "map", "map.fill",
        "cross.case.fill", "checkmark.seal.fill", "checkmark.circle.fill",
        "chart.line.uptrend.xyaxis", "chart.bar.fill",
    ];

    fn ink(bitmap: &SymbolBitmap) -> u64 {
        bitmap.rgba.chunks(4).map(|px| u64::from(px[3])).sum()
    }

    #[test]
    fn every_icon_the_app_uses_is_drawn() {
        for name in NAMES {
            assert!(knows(name), "{name} has no drawing");
            let bitmap = render(name, 22.0, 5, 3.0).expect(name);
            assert_eq!(bitmap.rgba.len(), bitmap.width * bitmap.height * 4);
            let total = (bitmap.width * bitmap.height) as u64 * 255;
            let covered = ink(&bitmap);
            assert!(covered > total / 40, "{name} is almost empty ({covered} of {total})");
            assert!(covered < total * 7 / 10, "{name} is almost solid ({covered} of {total})");
        }
    }

    #[test]
    fn unknown_names_still_draw_something() {
        assert!(!knows("not.a.symbol"));
        assert!(ink(&render("not.a.symbol", 20.0, 4, 2.0).unwrap()) > 0);
    }

    #[test]
    fn pixels_are_premultiplied_white() {
        let bitmap = render("house", 20.0, 5, 2.0).unwrap();
        assert!(bitmap.rgba.chunks(4).all(|px| px[0] == px[3] && px[1] == px[3] && px[2] == px[3]));
    }

    #[test]
    fn heavier_weights_draw_more_ink() {
        let light = ink(&render("chevron.right", 20.0, 3, 3.0).unwrap());
        let heavy = ink(&render("chevron.right", 20.0, 5, 3.0).unwrap());
        assert!(heavy > light);
    }

    #[test]
    fn bad_sizes_are_refused() {
        assert!(render("house", 0.0, 5, 2.0).is_none());
        assert!(render("house", 20.0, 5, f32::NAN).is_none());
    }

    #[test]
    fn a_cut_leaves_a_hole() {
        // The check inside the filled circle is empty, the ring around it is not.
        let bitmap = render("checkmark.circle.fill", 24.0, 5, 4.0).unwrap();
        let side = bitmap.width;
        let at = |gx: f32, gy: f32| {
            let x = (gx / 24.0 * side as f32) as usize;
            let y = (gy / 24.0 * side as f32) as usize;
            bitmap.rgba[(y * side + x) * 4 + 3]
        };
        assert!(at(10.7, 15.6) < 40, "the check is cut out");
        assert!(at(12.0, 4.0) > 215, "the disc is solid");
    }
}
