//! The narrow window's colour picker: a bottom-anchored full-width sheet — compact by default,
//! grown by its header's expand button, and closed by a press above it. The desktop popover keeps
//! its own behaviour (the 1440x900 tests cover it).

use egui::{pos2, vec2};
use figcraft_doc::NodeId;
use figcraft_engine::Session;
use serde_json::json;

use crate::colorpicker::PickerTarget;
use crate::layers_drag_tests::Ui;

fn rect(s: &mut Session, x: f64) -> NodeId {
    let v = s.execute("shape.rectangle", &json!({"x": x, "y": 0, "width": 20, "height": 20})).unwrap();
    NodeId(v["id"].as_u64().unwrap())
}

/// A phone-width window with one selected rectangle and its fill, its picker open.
fn narrow_picker() -> Ui {
    let mut s = Session::new();
    let a = rect(&mut s, 0.0);
    s.execute("fill.add", &json!({"ids": [a], "color": "#FF0000"})).unwrap();
    s.execute("select.set", &json!({"ids": [a]})).unwrap();
    let mut u = Ui::new(s);
    u.screen = vec2(420.0, 800.0);
    u.app.ui.picker = Some(PickerTarget::Paint { fills: true, index: 0, ids: vec![a] });
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u
}

#[test]
fn the_narrow_picker_is_a_bottom_anchored_full_width_sheet() {
    let u = narrow_picker();
    let pop = u.app.ui.picker_popover.as_ref().expect("the picker's popover");
    assert!(pop.is_bottom(), "a narrow window shows the picker as a bottom sheet");
    let screen = u.screen;
    assert!(pop.rect.width() > screen.x - 4.0, "the sheet spans the width: {:?}", pop.rect);
    assert!((pop.rect.max.y - screen.y).abs() < 2.0, "the sheet meets the screen's bottom: {:?}", pop.rect);
    assert!(pop.rect.height() < screen.y * 0.6, "compact by default: {:?}", pop.rect);
    // The expand button sits on the header's row, separated from the X.
    assert!(
        pop.expand.min.y >= pop.header.min.y && pop.expand.max.y <= pop.header.max.y,
        "the expand button is on the header: {:?} in {:?}",
        pop.expand,
        pop.header
    );
    assert!(pop.expand.max.x < pop.close.min.x, "the expand button is separated from the X");
}

#[test]
fn the_sheet_closes_on_a_press_above_it() {
    let mut u = narrow_picker();
    let top = u.app.ui.picker_popover.as_ref().expect("the popover").rect.min.y;
    u.button(pos2(210.0, top - 40.0), true);
    u.frame(vec![]);
    assert!(u.app.ui.picker.is_none(), "a press above the sheet closes it");
}

#[test]
fn the_expanded_sheet_fills_the_available_height_without_a_gap() {
    let mut u = narrow_picker();
    let expand = u.app.ui.picker_popover.as_ref().expect("the popover").expand.center();
    u.button(expand, true);
    u.button(expand, false);
    u.frame(vec![]);
    u.frame(vec![]);
    let pop = u.app.ui.picker_popover.as_ref().expect("the popover");
    let screen = u.screen;
    // Expanded: the whole available height, top to bottom — no strip of the panel behind it.
    assert!(pop.rect.min.y.abs() < 2.0, "the expanded sheet reaches the top: {:?}", pop.rect);
    assert!((pop.rect.max.y - screen.y).abs() < 2.0, "and meets the bottom: {:?}", pop.rect);
    assert!(pop.rect.height() > screen.y * 0.9, "it fills the available height: {:?}", pop.rect);
}

#[test]
fn the_expand_button_grows_the_sheet_and_collapses_it_again() {
    let mut u = narrow_picker();
    let h0 = u.app.ui.picker_popover.as_ref().expect("the popover").rect.height();
    let expand = u.app.ui.picker_popover.as_ref().expect("the popover").expand.center();
    u.button(expand, true);
    u.button(expand, false);
    u.frame(vec![]);
    u.frame(vec![]);
    let h1 = u.app.ui.picker_popover.as_ref().expect("the popover").rect.height();
    assert!(h1 > h0 + 20.0, "the expand button grows the sheet: {h0} -> {h1}");
    let collapse = u.app.ui.picker_popover.as_ref().expect("the popover").expand.center();
    u.button(collapse, true);
    u.button(collapse, false);
    u.frame(vec![]);
    u.frame(vec![]);
    let h2 = u.app.ui.picker_popover.as_ref().expect("the popover").rect.height();
    assert!(h2 < h1 - 20.0, "and collapses it again: {h1} -> {h2}");
}

#[test]
fn the_sheet_body_offers_the_eyedropper() {
    let mut u = narrow_picker();
    u.ctx.enable_accesskit();
    let out = u.frame_output(vec![]);
    let nodes = out.platform_output.accesskit_update.expect("an AccessKit update").nodes;
    let labels: Vec<String> = nodes.iter().map(|(_, n)| n).filter_map(|n| n.label().map(str::to_string)).collect();
    assert!(labels.iter().any(|l| l == "Pick color (I)"), "the sheet's body carries the eyedropper: {labels:?}");
    assert!(labels.iter().any(|l| l == "Expand"), "the sheet's header carries the expand button: {labels:?}");
}
