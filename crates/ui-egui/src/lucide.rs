//! Lucide icons bundled as SVG files under `assets/icons/lucide/` and painted straight from
//! their paths. Only the icons the VoidXStudio project screens use are included:
//! `play`, `layers`, `settings`, `globe` and `chevron-down` (ISC licence, see ATTRIBUTION.md).

use std::sync::OnceLock;

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

/// The Lucide icons the project screens use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lucide {
    Play,
    Layers,
    Settings,
    Globe,
    ChevronDown,
}

impl Lucide {
    /// The bundled SVG source (24×24 viewBox, stroked with `currentColor`).
    fn svg(self) -> &'static str {
        match self {
            Lucide::Play => include_str!("../../../assets/icons/lucide/play.svg"),
            Lucide::Layers => include_str!("../../../assets/icons/lucide/layers.svg"),
            Lucide::Settings => include_str!("../../../assets/icons/lucide/settings.svg"),
            Lucide::Globe => include_str!("../../../assets/icons/lucide/globe.svg"),
            Lucide::ChevronDown => include_str!("../../../assets/icons/lucide/chevron-down.svg"),
        }
    }

    fn parsed(self) -> &'static Parsed {
        static PLAY: OnceLock<Parsed> = OnceLock::new();
        static LAYERS: OnceLock<Parsed> = OnceLock::new();
        static SETTINGS: OnceLock<Parsed> = OnceLock::new();
        static GLOBE: OnceLock<Parsed> = OnceLock::new();
        static CHEVRON_DOWN: OnceLock<Parsed> = OnceLock::new();
        let cell = match self {
            Lucide::Play => &PLAY,
            Lucide::Layers => &LAYERS,
            Lucide::Settings => &SETTINGS,
            Lucide::Globe => &GLOBE,
            Lucide::ChevronDown => &CHEVRON_DOWN,
        };
        cell.get_or_init(|| Parsed::parse(self.svg()))
    }
}

const VIEWBOX: f32 = 24.0;

struct Subpath {
    points: Vec<(f32, f32)>,
    closed: bool,
}

struct Parsed {
    subpaths: Vec<Subpath>,
    stroke: f32,
}

impl Parsed {
    fn parse(svg: &str) -> Self {
        let mut out = Parsed { subpaths: Vec::new(), stroke: 2.0 };
        let Ok(tree) = usvg::Tree::from_str(svg, &usvg::Options::default()) else { return out };
        collect_group(tree.root(), &mut out);
        out
    }
}

fn collect_group(group: &usvg::Group, out: &mut Parsed) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect_group(g, out),
            usvg::Node::Path(p) => collect_path(p, out),
            _ => {}
        }
    }
}

fn collect_path(p: &usvg::Path, out: &mut Parsed) {
    if let Some(s) = p.stroke() {
        out.stroke = s.width().get();
    }
    let tf = p.abs_transform();
    let map = |x: f32, y: f32| (tf.sx * x + tf.kx * y + tf.tx, tf.ky * x + tf.sy * y + tf.ty);
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let mut closed = false;
    for seg in p.data().segments() {
        use usvg::tiny_skia_path::PathSegment::*;
        match seg {
            MoveTo(pt) => {
                flush(&mut cur, closed, out);
                closed = false;
                cur.push(map(pt.x, pt.y));
            }
            LineTo(pt) => cur.push(map(pt.x, pt.y)),
            QuadTo(c, pt) => {
                if let Some(&(sx, sy)) = cur.last() {
                    let (cx, cy) = map(c.x, c.y);
                    let (ex, ey) = map(pt.x, pt.y);
                    for i in 1..=10 {
                        let t = i as f32 / 10.0;
                        let u = 1.0 - t;
                        cur.push((u * u * sx + 2.0 * u * t * cx + t * t * ex, u * u * sy + 2.0 * u * t * cy + t * t * ey));
                    }
                }
            }
            CubicTo(c1, c2, pt) => {
                if let Some(&(sx, sy)) = cur.last() {
                    let (ax, ay) = map(c1.x, c1.y);
                    let (bx, by) = map(c2.x, c2.y);
                    let (ex, ey) = map(pt.x, pt.y);
                    for i in 1..=14 {
                        let t = i as f32 / 14.0;
                        let u = 1.0 - t;
                        let (u2, t2) = (u * u, t * t);
                        let x = u2 * u * sx + 3.0 * u2 * t * ax + 3.0 * u * t2 * bx + t2 * t * ex;
                        let y = u2 * u * sy + 3.0 * u2 * t * ay + 3.0 * u * t2 * by + t2 * t * ey;
                        cur.push((x, y));
                    }
                }
            }
            Close => closed = true,
        }
    }
    flush(&mut cur, closed, out);
}

fn flush(cur: &mut Vec<(f32, f32)>, closed: bool, out: &mut Parsed) {
    if cur.len() >= 2 {
        out.subpaths.push(Subpath { points: std::mem::take(cur), closed });
    } else {
        cur.clear();
    }
}

/// Paint `icon` inside `rect`, tinted `color` (stroke width scales with the rect).
pub fn paint(painter: &Painter, rect: Rect, icon: Lucide, color: Color32) {
    let parsed = icon.parsed();
    let side = rect.width().min(rect.height());
    if side <= 0.0 || !rect.is_finite() {
        return;
    }
    let scale = side / VIEWBOX;
    let origin = rect.center() - vec2(VIEWBOX * scale / 2.0, VIEWBOX * scale / 2.0);
    let width = (parsed.stroke.max(1.0) * scale).max(1.0);
    let stroke = Stroke::new(width, color);
    let radius = (width / 2.0).max(0.5);
    for sub in &parsed.subpaths {
        let points: Vec<Pos2> = sub.points.iter().map(|&(x, y)| origin + vec2(x * scale, y * scale)).collect();
        if points.len() < 2 {
            continue;
        }
        if sub.closed {
            painter.add(Shape::closed_line(points, stroke));
        } else {
            let first = points[0];
            let last = points[points.len() - 1];
            painter.add(Shape::line(points, stroke));
            // Lucide strokes are round-capped.
            painter.circle_filled(first, radius, color);
            painter.circle_filled(last, radius, color);
        }
    }
}
