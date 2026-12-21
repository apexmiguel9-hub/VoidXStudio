//! The Design panel's fields under the soft keyboard (narrow window): a tapped field keeps its
//! focus and stays on screen — the panel re-arms its scroll for the focused field each frame, so
//! the sheet brings it into view as the keyboard shrinks the sheet's clip. The headless harness has
//! no keyboard animation or IME resize, so these cover the focus and visibility contract of the
//! narrow path; the rise itself is device-verified.

use egui::{Pos2, accesskit::Role, pos2, vec2};
use figcraft_doc::NodeId;
use figcraft_engine::Session;
use serde_json::json;

use crate::MobilePanel;
use crate::a11y;
use crate::layers_drag_tests::Ui;

fn rect(s: &mut Session, x: f64) -> NodeId {
    let v = s.execute("shape.rectangle", &json!({"x": x, "y": 0, "width": 20, "height": 20})).unwrap();
    NodeId(v["id"].as_u64().unwrap())
}

/// A phone-width window with the Design sheet open and one rectangle selected.
fn narrow_design() -> Ui {
    let mut s = Session::new();
    let a = rect(&mut s, 0.0);
    s.execute("select.set", &json!({"ids": [a]})).unwrap();
    let mut u = Ui::new(s);
    u.screen = vec2(393.0, 873.0);
    u.app.ui.mobile_panel = Some(MobilePanel::Right);
    u.ctx.enable_accesskit();
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u
}

/// The topmost SpinButton field named `name`: its centre.
fn field_centre(u: &mut Ui, name: &str) -> Pos2 {
    let out = u.frame_output(vec![]);
    let nodes = out.platform_output.accesskit_update.expect("an AccessKit update").nodes;
    let n = nodes
        .iter()
        .map(|(_, n)| n)
        .filter(|n| n.role() == Role::SpinButton && n.label() == Some(name))
        .min_by(|a, b| a.bounds().map_or(f64::INFINITY, |r| r.y0).total_cmp(&b.bounds().map_or(f64::INFINITY, |r| r.y0)))
        .unwrap_or_else(|| panic!("no field {name:?} on screen"));
    let b = n.bounds().expect("bounds");
    pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
}

/// Whether a SpinButton named `name` is on screen this frame.
fn field_on_screen(u: &mut Ui, name: &str) -> bool {
    let out = u.frame_output(vec![]);
    let nodes = out.platform_output.accesskit_update.expect("an AccessKit update").nodes;
    nodes.iter().map(|(_, n)| n).any(|n| n.role() == Role::SpinButton && n.label() == Some(name))
}

#[test]
fn tapping_a_narrow_design_field_focuses_it_and_keeps_it_on_screen() {
    let mut u = narrow_design();
    let p = field_centre(&mut u, "X");
    u.button(p, true);
    u.button(p, false);
    u.frame(vec![]);
    u.frame(vec![]);
    // The narrow path re-arms the panel's scroll for the focused field; it runs without losing the
    // field, which stays on screen in the sheet.
    assert!(a11y::focused_field(&u.ctx).is_some(), "tapping a Design field focuses it");
    assert!(field_on_screen(&mut u, "X"), "the focused field stays on screen in the narrow Design sheet");
}

#[test]
fn focused_field_reports_the_focused_widget_and_none_at_rest() {
    let mut u = narrow_design();
    assert!(a11y::focused_field(&u.ctx).is_none(), "no widget is focused at rest");
    let p = field_centre(&mut u, "X");
    u.button(p, true);
    u.button(p, false);
    u.frame(vec![]);
    assert!(a11y::focused_field(&u.ctx).is_some(), "a focused field reports its id");
}
