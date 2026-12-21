//! The vector edit toolbar on a narrow screen: the tools scroll sideways under a drag or the
//! wheel, and the Done button stays pinned at the pill's right edge — on screen, one tap from
//! exit — instead of a narrow window pushing the tools (and Done) off the pill.

use egui::{Role, vec2};
use figcraft_doc::NodeId;
use figcraft_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;

fn rect(s: &mut Session, x: f64) -> NodeId {
    let v = s.execute("shape.rectangle", &json!({"x": x, "y": 0, "width": 40, "height": 30})).unwrap();
    NodeId(v["id"].as_u64().unwrap())
}

#[test]
fn the_narrow_vector_toolbar_keeps_done_on_screen() {
    let mut s = Session::new();
    let a = rect(&mut s, 0.0);
    s.execute("select.set", &json!({"ids": [a]})).unwrap();
    s.execute("vector.edit.begin", &json!({})).unwrap();
    let mut u = Ui::new(s);
    u.screen = vec2(393.0, 873.0);
    for _ in 0..4 {
        u.frame(vec![]);
    }
    u.ctx.enable_accesskit();
    let out = u.frame_output(vec![]);
    let nodes = out.platform_output.accesskit_update.expect("an AccessKit update").nodes;
    let done = nodes.iter().find(|(_, n)| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Done")));
    // On a phone the tools overflow the pill; Done must still sit inside it (and the screen),
    // pinned at the right edge, rather than past the end where a tap cannot reach it.
    assert!(done.is_some(), "the vector toolbar's Done button is on screen");
    let b = done.unwrap().1.bounds().expect("bounds");
    assert!(b.x0 >= 0.0 && b.x1 <= f64::from(u.screen.x), "Done stays within the screen on a phone: {b:?}");
}
