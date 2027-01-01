//! The main menu overlay: it opens, closes and reopens cleanly. The menu it replaces kept a
//! floating sub-level that could open once and then stop answering; this locks the new overlay's
//! open / close / reopen behaviour so a regression is caught here and by the focused CI job.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Shape, Vec2};
use figcraft_engine::Session;

use crate::layers_drag_tests::Ui;
use crate::live_tests::{flat, texts};

fn shapes(u: &mut Ui) -> Vec<Shape> {
    flat(&u.frame_output(vec![]).shapes)
}

fn click(u: &mut Ui, p: Pos2) {
    for pressed in [true, false] {
        u.frame(vec![
            Event::PointerMoved(p),
            Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]);
    }
    u.frame(vec![]);
}

fn shows(shown: &[(String, Pos2, Vec2)], text: &str) -> bool {
    shown.iter().any(|(t, ..)| t == text)
}

#[test]
fn the_main_menu_opens_closes_and_reopens() {
    let mut u = Ui::new(Session::new()); // one document: the editor, where the main menu lives.
    u.frame(vec![]);

    // Open: the overlay is up, with its title and the sections down the left.
    u.app.ui.main_menu = true;
    u.frame(vec![]);
    let shown = texts(&shapes(&mut u));
    assert!(shows(&shown, "Menu"), "the overlay opens with its title");
    assert!(shows(&shown, "File"), "the sections list shows");

    // Picking a section keeps the menu open and shows that section's options on the right.
    let edit = shown.into_iter().find(|(t, ..)| t == "Edit").map(|(_, p, size)| p + size / 2.0);
    click(&mut u, edit.expect("the Edit section"));
    assert!(u.app.ui.main_menu, "picking a section keeps the menu open");

    // Close with Escape.
    u.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    u.frame(vec![]);
    assert!(!u.app.ui.main_menu, "Escape closes the menu");

    // Reopen: it comes back whole, ready to use again — the part the old menu got wrong.
    u.app.ui.main_menu = true;
    u.frame(vec![]);
    let shown = texts(&shapes(&mut u));
    assert!(shows(&shown, "Menu"), "the menu reopens");
    assert!(shows(&shown, "File"), "and its sections are there again");
}
