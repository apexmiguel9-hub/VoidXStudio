//! The mobile top bar, driven headless at phone widths: every control exists with an accessible
//! name inside the strip, runs the command the desktop runs for it ("@" opens the Actions palette,
//! the triangle presents, the chevron previews, undo/redo/delete act, the document menu arms the
//! catalog's document commands), and the desktop strip keeps its own shape when the window is
//! wide. The harness follows `titlebar_tests`/`present_tab_tests`: a real `FigApp` over egui's
//! headless `Context`, clicks through pointer events, assertions through the AccessKit tree and
//! the app's own state.

use egui::accesskit::Node;
use egui::{Event, PointerButton, Pos2, RawInput, Rect, ViewportId, pos2, vec2};
use figcraft_doc::NodeId;
use figcraft_engine::Session;
use serde_json::json;

use crate::{FigApp, NoServices};

/// A portrait phone (393 dp at 1×): narrow by the `NARROW_WIDTH` criterion.
const PHONE: egui::Vec2 = vec2(393.0, 873.0);
/// The desktop width the existing strip tests use.
const DESK: egui::Vec2 = vec2(1440.0, 900.0);

struct Ui {
    ctx: egui::Context,
    app: FigApp,
    size: egui::Vec2,
    time: f64,
}

impl Ui {
    fn new(size: egui::Vec2) -> Self {
        let app = FigApp::new(Session::new(), Box::new(NoServices));
        let mut u = Self { ctx: egui::Context::default(), app, size, time: 0.0 };
        for _ in 0..3 {
            u.frame(vec![]);
        }
        u
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 1.0 / 60.0;
        let mut input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)), time: Some(self.time), events, ..Default::default() };
        input.viewports.entry(ViewportId::ROOT).or_default();
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui));
        out.textures_delta.clear();
        out
    }

    fn button(&mut self, p: Pos2, pressed: bool) {
        self.frame(vec![
            Event::PointerMoved(p),
            Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Default::default() },
        ]);
    }

    fn click(&mut self, p: Pos2) {
        self.button(p, true);
        self.button(p, false);
    }

    /// One frame with the AccessKit tree on; every node of it.
    fn nodes(&mut self) -> Vec<Node> {
        self.ctx.enable_accesskit();
        let out = self.frame(vec![]);
        out.platform_output.accesskit_update.expect("an AccessKit update").nodes.into_iter().map(|(_, n)| n).collect()
    }

    /// A node whose accessible name is exactly `label`; panics when the control is not on screen.
    fn node(&mut self, label: &str) -> Node {
        self.nodes().into_iter().find(|n| n.label().is_some_and(|l| l.trim() == label)).unwrap_or_else(|| panic!("no {label:?} on screen"))
    }

    fn centre(&self, n: &Node) -> Pos2 {
        let b = n.bounds().expect("bounds");
        pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }

    fn click_label(&mut self, label: &str) {
        let n = self.node(label);
        let p = self.centre(&n);
        self.click(p);
    }
}

/// A node inside the top strip (the mobile bar and the desktop strip both live there). The
/// AccessKit bounds are `f64`; the strip's height goes through `f64::from`.
fn in_strip(n: &Node) -> bool {
    n.bounds().is_some_and(|b| b.y1 <= f64::from(crate::tabs::HEIGHT) + 1.0)
}

/// The active document's node count, including its page.
fn node_count(u: &Ui) -> usize {
    u.app.session.doc().expect("a document").nodes().count()
}

fn labelled(nodes: &[Node], label: &str) -> bool {
    nodes.iter().any(|n| in_strip(n) && n.label().is_some_and(|l| l.trim() == label))
}

/// A phone-width app with one document and one frame selected.
fn phone() -> Ui {
    let mut u = Ui::new(PHONE);
    let frame = u
        .app
        .session
        .execute("node.create", &json!({"type": "frame", "name": "Home", "x": 0.0, "y": 0.0, "width": 393.0, "height": 852.0}))
        .expect("a frame")["id"]
        .as_u64()
        .expect("an id");
    u.app.session.execute("select.set", &json!({"ids": [NodeId(frame)]})).expect("select");
    u.frame(vec![]);
    u
}

/// The mobile bar carries every control at phone width, with accessible names, inside the strip —
/// and none of the desktop strip's own controls (no Home tab).
#[test]
fn the_mobile_bar_carries_every_control_at_phone_width() {
    let mut u = phone();
    let name = u.app.session.ds().expect("a document").doc.name.clone();
    let nodes = u.nodes();
    for label in ["Main menu", name.as_str(), "Undo", "Redo", "Delete", "Present", "Share"] {
        assert!(labelled(&nodes, label), "no {label:?} in the mobile bar");
    }
    assert!(!labelled(&nodes, "Home"), "the desktop strip's Home tab is not in the mobile bar");
}

/// The first button opens the MAIN MENU — the rail logo's menu — not the Actions palette, and
/// with the real content: the catalog's top menus and the "Actions…" row.
#[test]
fn the_first_button_opens_the_main_menu_not_the_palette() {
    let mut u = phone();
    u.click_label("Main menu");
    assert!(u.app.ui.main_menu, "the mobile button toggles ui.main_menu like the rail logo");
    assert!(u.app.ui.palette.is_none(), "it is not the Actions palette");
    let nodes = u.nodes();
    // Labels unique to the main menu at phone width (the toolbar's own names differ).
    for label in ["File", "Arrange", "Preferences", "Libraries", "Actions…"] {
        assert!(nodes.iter().any(|n| n.label().is_some_and(|l| l.trim() == label)), "no {label:?} in the main menu");
    }
}

/// The main menu keeps its actions from the mobile bar: a top menu opens its submenu.
#[test]
fn the_main_menu_keeps_its_submenus_from_the_mobile_bar() {
    let mut u = phone();
    u.click_label("Main menu");
    u.click_label("File");
    let nodes = u.nodes();
    assert!(nodes.iter().any(|n| n.label().is_some_and(|l| l.trim() == "New design file")), "File ▸ New design file (the catalog's) opens");
}

/// The Actions palette keeps its own way in: the main menu's "Actions…" row opens it and closes
/// the menu (the toolbar's Actions button and Cmd+K remain the other ways).
#[test]
fn actions_stays_reachable_from_the_main_menu() {
    let mut u = phone();
    u.click_label("Main menu");
    u.click_label("Actions…");
    assert!(u.app.ui.palette.is_some(), "the Actions… row opens the palette");
    assert!(!u.app.ui.main_menu, "and closes the main menu");
}

/// The play triangle presents the selection: `proto.present`, the desktop control's command.
#[test]
fn play_presents_the_selection() {
    let mut u = phone();
    u.click_label("Present");
    assert!(u.app.ui.present.is_some(), "proto.present from the mobile bar opens the presenter");
}

/// The chevron's menu previews: `proto.preview` opens the floating pane over the canvas.
#[test]
fn the_chevron_opens_preview() {
    let mut u = phone();
    u.click_label("Present or preview");
    u.click_label("Preview");
    assert!(u.app.ui.preview.is_some(), "proto.preview from the mobile bar opens the pane");
}

/// Undo, redo and delete run the commands the desktop history buttons run.
#[test]
fn undo_redo_and_delete_run_their_commands() {
    let mut u = phone();
    let rect = u
        .app
        .session
        .execute("node.create", &json!({"type": "rectangle", "x": 10.0, "y": 10.0, "width": 40.0, "height": 40.0}))
        .expect("a rectangle")["id"]
        .as_u64()
        .expect("an id");
    u.app.session.execute("select.set", &json!({"ids": [NodeId(rect)]})).expect("select");
    u.frame(vec![]);
    let before = node_count(&u);
    u.click_label("Delete");
    assert_eq!(node_count(&u), before - 1, "edit.delete removed the rectangle");
    u.click_label("Undo");
    assert_eq!(node_count(&u), before, "edit.undo restored it");
    u.click_label("Redo");
    assert_eq!(node_count(&u), before - 1, "edit.redo removed it again");
}

/// The document button's menu lists the catalog's document commands and dispatches them through
/// `menus::invoke`, exactly like the main menu.
#[test]
fn the_document_menu_runs_the_existing_document_commands() {
    let mut u = phone();
    let name = u.app.session.ds().expect("a document").doc.name.clone();
    u.click_label(&name);
    for label in ["Rename", "Duplicate", "Export…", "Version history", "Close"] {
        assert!(u.nodes().iter().any(|n| n.label().is_some_and(|l| l.trim() == label)), "no {label:?} in the document menu");
    }
    u.click_label("Rename");
    assert!(u.app.ui.rename_file, "file.rename through menus::invoke arms the left panel's rename");
}

/// A smoke click: the Share button opens its popover at phone width without crashing.
#[test]
fn the_share_button_is_clickable_at_phone_width() {
    let mut u = phone();
    u.click_label("Share");
    u.frame(vec![]);
}

/// The desktop strip keeps its shape when the window is wide: its Home tab is there, and the
/// mobile bar's "@" is not.
#[test]
fn the_desktop_strip_keeps_its_home_tab_and_has_no_mobile_bar() {
    let mut u = Ui::new(DESK);
    let nodes = u.nodes();
    assert!(labelled(&nodes, "Home"), "the desktop strip keeps its Home tab");
    assert!(!labelled(&nodes, "Main menu"), "the mobile bar's first button is not in the desktop strip");
}
