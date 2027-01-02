//! The main menu overlay: it opens, closes and reopens; on a 360 pt phone the panel stays inside the
//! screen and its rows never stack over each other; and a section (File) opens again and again —
//! the part the old floating-submenu menu got wrong.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Vec2};
use figcraft_engine::Session;

use crate::layers_drag_tests::Ui;
use crate::live_tests::{flat, texts};

fn shapes(u: &mut Ui) -> Vec<Shape> {
    flat(&u.frame_output(vec![]).shapes)
}

fn click(u: &mut Ui, p: Pos2) {
    for pressed in [true, false] {
        u.frame(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
    }
    u.frame(vec![]);
}

fn escape(u: &mut Ui) {
    u.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    u.frame(vec![]);
}

fn shows(shown: &[(String, Pos2, Vec2)], text: &str) -> bool {
    shown.iter().any(|(t, ..)| t == text)
}

/// The centre of `text` where `pick` says (the section column's labels share names with command
/// labels elsewhere, so callers say which one they mean).
fn center_of(shown: &[(String, Pos2, Vec2)], text: &str, pick: impl Fn(Pos2) -> bool) -> Pos2 {
    shown
        .iter()
        .find(|(t, p, size)| t == text && pick(*p + *size / 2.0))
        .map_or_else(|| panic!("no text {text:?} in the panel"), |(_, p, size)| *p + *size / 2.0)
}

fn open(u: &mut Ui) {
    u.app.ui.main_menu = true;
    u.frame(vec![]);
}

/// The section column's chip: inside the panel and left of the screen's middle. The panel filter
/// matters — the layers rail behind the modal also has a "File" tab, and picking that (outside
/// the panel) dismisses the menu instead of selecting the section.
fn section_center(u: &mut Ui, label: &str) -> Pos2 {
    let panel = panel_rect(u);
    let shown: Vec<_> = texts(&shapes(u))
        .into_iter()
        .filter(|(_, p, size)| {
            let c = *p + *size / 2.0;
            panel.contains(c) && c.x < u.screen.x / 2.0
        })
        .collect();
    center_of(&shown, label, |_| true)
}

/// The panel's rect on `u`'s screen: the content the overlay sizes to plus its 12 pt padding.
fn panel_rect(u: &Ui) -> Rect {
    let w = (u.screen.x - 48.0).clamp(240.0, 700.0);
    let h = (u.screen.y - 48.0).clamp(240.0, 680.0);
    Rect::from_center_size(Pos2::new(u.screen.x / 2.0, u.screen.y / 2.0), Vec2::new(w + 24.0, h + 24.0))
}

#[test]
fn the_main_menu_opens_closes_and_reopens() {
    let mut u = Ui::new(Session::new()); // one document: the editor, where the main menu lives.
    u.frame(vec![]);

    // Open: the overlay is up, with its title and the sections down the left.
    open(&mut u);
    let shown = texts(&shapes(&mut u));
    assert!(shows(&shown, "Main Menu"), "the overlay opens with its title");
    assert!(shows(&shown, "File"), "the sections list shows");
    assert!(shows(&shown, "New design file"), "the File section's options show on the right");

    // Picking a section keeps the menu open and shows that section's options on the right.
    let edit = section_center(&mut u, "Edit");
    click(&mut u, edit);
    assert!(u.app.ui.main_menu, "picking a section keeps the menu open");
    let shown = texts(&shapes(&mut u));
    assert!(shows(&shown, "Undo"), "the Edit section's options show");

    // Close with Escape.
    escape(&mut u);
    assert!(!u.app.ui.main_menu, "Escape closes the menu");

    // Reopen: it comes back whole, ready to use again — the part the old menu got wrong.
    open(&mut u);
    let shown = texts(&shapes(&mut u));
    assert!(shows(&shown, "Main Menu"), "the menu reopens");
    assert!(shows(&shown, "File"), "and its sections are there again");
}

#[test]
fn the_main_menu_fits_a_360_wide_screen_without_rows_overlapping() {
    let mut u = Ui::new(Session::new());
    u.screen = Vec2::new(360.0, 740.0);
    u.frame(vec![]);
    open(&mut u);

    let panel = panel_rect(&u);
    let shown: Vec<_> = texts(&shapes(&mut u)).into_iter().filter(|(_, p, size)| panel.contains(*p + *size / 2.0)).collect();
    assert!(shows(&shown, "File"), "the panel's texts are laid out");
    // Every word of the panel is inside the 360 pt screen: nothing spills off its edges.
    for (t, p, size) in &shown {
        assert!(p.x >= -0.5 && p.x + size.x <= 360.5, "{t:?} spans {:?}..{:?}: it runs off the 360 pt screen", p.x, p.x + size.x);
        let c = *p + *size / 2.0;
        assert!(c.y > 0.0 && c.y < 740.0, "{t:?} is off the screen");
    }
    // No two texts of the two columns overlap: the cards are laid out one under the other.
    for i in 0..shown.len() {
        for j in i + 1..shown.len() {
            let (a, pa, sa) = &shown[i];
            let (b, pb, sb) = &shown[j];
            let ax = (pa.x, pa.x + sa.x);
            let ay = (pa.y, pa.y + sa.y);
            let bx = (pb.x, pb.x + sb.x);
            let by = (pb.y, pb.y + sb.y);
            let overlap = ax.0 < bx.1 && bx.0 < ax.1 && ay.0 < by.1 && by.0 < ay.1;
            assert!(!overlap, "{a:?} at {pa:?} overlaps {b:?} at {pb:?}");
        }
    }

    // The View section fits the narrow column too, with Theme moved out of it.
    let view = section_center(&mut u, "View");
    click(&mut u, view);
    let shown = texts(&shapes(&mut u));
    assert!(shows(&shown, "Rulers"), "the View section shows its own options");
    assert!(!shows(&shown, "Theme"), "Theme is not under View any more — it lives in Preferences");
}

#[test]
fn the_object_section_keeps_one_flatten_and_the_search_names_both() {
    let mut u = Ui::new(Session::new());
    u.frame(vec![]);
    open(&mut u);

    let object = section_center(&mut u, "Object");
    click(&mut u, object);
    let shown = texts(&shapes(&mut u));
    // The Object section's own Flatten (vector.flatten) shows; the boolean one lives folded inside
    // "Boolean groups", so "Flatten" is not seen twice at once.
    assert_eq!(shown.iter().filter(|(t, ..)| t == "Flatten").count(), 1, "one Flatten until the group opens");
    assert!(shows(&shown, "Boolean groups"), "the Boolean groups header shows, folded");
    assert!(!shown.iter().any(|(t, ..)| t.starts_with("Flatten (")), "the boolean Flatten is folded away");

    // The search names both flattens distinctly — the boolean one by its group, so the two rows
    // never read as duplicates (the same name the group's row carries once opened).
    u.ctx.data_mut(|d| d.insert_temp(crate::menus::main_menu_search_key(), "Flatten".to_string()));
    u.frame(vec![]);
    let shown = texts(&shapes(&mut u));
    assert!(shows(&shown, "Flatten"), "the vector Flatten in the search");
    assert!(shown.iter().any(|(t, ..)| t.starts_with("Flatten (")), "the boolean Flatten is named by its group");
}

#[test]
fn the_preferences_section_carries_the_whole_dialog() {
    let mut u = Ui::new(Session::new());
    u.frame(vec![]);
    open(&mut u);

    let prefs = section_center(&mut u, "Preferences");
    click(&mut u, prefs);
    assert!(u.app.ui.main_menu, "picking Preferences keeps the menu open");

    // The panel's right pane scrolls, and egui paints a scroll area's content while it is within
    // the viewport: the preferences are taller than the viewport, so what is below the fold is
    // checked after scrolling to the bottom, as a user scrolls there.
    let shown = texts(&shapes(&mut u));
    for label in ["Theme", "Snap to geometry", "Snap to objects", "Keep tool selected after use"] {
        assert!(shows(&shown, label), "the Preferences section shows {label:?}");
    }
    // A preference change runs and saves, and never closes the panel: the user stays to choose.
    let checked = |u: &Ui| figcraft_engine::cmd::view::checked(&u.app.session, "view.snapGeometry").unwrap_or(false);
    let before = checked(&u);
    let snap = center_of(&shown, "Snap to geometry", |_| true);
    click(&mut u, snap);
    assert!(u.app.ui.main_menu, "changing a preference keeps the menu open");
    assert_ne!(checked(&u), before, "the toggle ran");

    // Scroll the right pane to the bottom: the dialog's fields and the grid come into view.
    u.frame(vec![Event::PointerMoved(Pos2::new(800.0, 400.0))]);
    for _ in 0..25 {
        u.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta: egui::vec2(0.0, -80.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }]);
    }
    let shown = texts(&shapes(&mut u));
    for label in [
        "Scroll wheel zoom",
        "Reduce motion",
        "Save files automatically",
        "Your name",
        "Server for online sharing",
        "Nudge amount",
        "Interface size",
        "Language",
        "Board grid",
    ] {
        assert!(shows(&shown, label), "the scrolled Preferences section shows {label:?}");
    }
    // The old "Preferences…" row is gone, and Android does not offer the two the dialog had that
    // do not apply here: starting on Home (it always does) and invite links (Windows only).
    assert!(!shows(&shown, "Preferences…"), "the Preferences… row is gone");
    assert!(!shows(&shown, "Start on the Home screen"), "Android always opens on Home");
}

#[test]
fn file_opens_again_and_again() {
    let mut u = Ui::new(Session::new());
    u.frame(vec![]);
    open(&mut u);
    for attempt in 0..3 {
        // File is a section row on the left: pick it (again) and its options are shown.
        let file = section_center(&mut u, "File");
        click(&mut u, file);
        assert!(u.app.ui.main_menu, "attempt {attempt}: picking File keeps the menu open");
        let shown = texts(&shapes(&mut u));
        assert!(shows(&shown, "New design file"), "attempt {attempt}: the File options show");
        assert!(shows(&shown, "Save as…"), "attempt {attempt}: and the rest of its options");
        escape(&mut u);
        assert!(!u.app.ui.main_menu, "attempt {attempt}: Escape closes the menu");
        open(&mut u);
    }
}
