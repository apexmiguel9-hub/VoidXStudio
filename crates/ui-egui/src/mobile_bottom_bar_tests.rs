//! The mobile bottom navigation and its sheet, headless at phone width: the four destinations open
//! the REAL panels in a sheet under the canvas (the toolbar stays visible, the selection is kept),
//! selecting the open destination or the chevron closes it, the chevron restores the last one, the
//! canvas keeps a working share of the screen, and the desktop keeps its side panels with no
//! bottom bar. Nav clicks go through positions (the panel's own tab row repeats the destination
//! labels); panel content is recognised by labels unique to each panel ("Pages" in the layers
//! panel, the "Zoom" combo in the right panel).

use egui::accesskit::{Node, Role};
use egui::{Event, PointerButton, Pos2, RawInput, Rect, ViewportId, pos2, vec2};
use figcraft_doc::NodeId;
use figcraft_engine::Session;
use serde_json::json;

use crate::mobile_bottom_bar::{CHEV_W, NAV_H, sheet_height};
use crate::{FigApp, LeftTab, MobilePanel, NoServices};

const PHONE: egui::Vec2 = vec2(393.0, 873.0);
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

    fn nodes(&mut self) -> Vec<Node> {
        self.ctx.enable_accesskit();
        let out = self.frame(vec![]);
        out.platform_output.accesskit_update.expect("an AccessKit update").nodes.into_iter().map(|(_, n)| n).collect()
    }

    fn has(&mut self, label: &str) -> bool {
        self.nodes().iter().any(|n| n.label().is_some_and(|l| l.trim() == label))
    }

    /// A node whose name starts with `prefix` (the toolbar's tool buttons append their shortcut).
    fn has_prefix(&mut self, prefix: &str) -> bool {
        self.nodes().iter().any(|n| n.label().is_some_and(|l| l.trim().starts_with(prefix)))
    }

    /// How many nodes carry exactly `label`.
    fn count(&mut self, label: &str) -> usize {
        self.nodes().iter().filter(|n| n.label().is_some_and(|l| l.trim() == label)).count()
    }

    /// A pane-region node named `label` — the sheet's a11y region marks which panel it hosts.
    /// The navigation's own tabs are `Role::Tab`, so this cannot match them.
    fn has_pane(&mut self, label: &str) -> bool {
        self.nodes().iter().any(|n| n.role() == Role::Pane && n.label().is_some_and(|l| l.trim() == label))
    }
}

/// The navigation row's top edge: the window minus the top strip minus the whole bottom bar.
fn nav_y0(size: egui::Vec2) -> f32 {
    size.y - (NAV_H + sheet_height(size.y - crate::tabs::HEIGHT))
}

/// The middle of navigation destination `i` (0 Layers, 1 Assets, 2 Design, 3 Prototype, 4 Categories).
fn dest(size: egui::Vec2, i: usize) -> Pos2 {
    let cells = (size.x - CHEV_W).max(0.0) / 5.0;
    pos2((i as f32 + 0.5) * cells, nav_y0(size) + NAV_H / 2.0)
}

/// The middle of the collapse chevron.
fn chevron(size: egui::Vec2) -> Pos2 {
    pos2(size.x - CHEV_W / 2.0, nav_y0(size) + NAV_H / 2.0)
}

/// The bottom navigation shows its five destinations, the toolbar stays visible, and no panel is
/// open yet.
#[test]
fn the_bottom_navigation_shows_five_destinations_and_the_toolbar_stays() {
    let mut u = Ui::new(PHONE);
    for label in ["Layers", "Assets", "Design", "Prototype", "Categories"] {
        assert!(u.has(label), "no {label:?} destination in the bottom navigation");
    }
    assert!(u.has_prefix("Move"), "the floating toolbar is visible with the sheet closed");
    assert!(!u.has("Pages"), "no panel is open");
}

/// Layers opens the sheet with the real layers panel — and the toolbar stays visible.
#[test]
fn layers_destination_opens_the_sheet_with_the_real_layers_panel() {
    let mut u = Ui::new(PHONE);
    u.click(dest(PHONE, 0));
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Left));
    assert_eq!(u.app.ui.left_tab, LeftTab::File);
    assert!(u.has("Pages"), "the real layers panel (Pages) is in the sheet");
    assert!(u.has_prefix("Move"), "the toolbar is NOT hidden by the sheet");
    assert!(!u.has("Zoom"), "the right panel is not drawn");
}

/// Assets switches the left panel to the real assets panel, sheet still open.
#[test]
fn assets_destination_switches_to_the_assets_panel() {
    let mut u = Ui::new(PHONE);
    u.click(dest(PHONE, 0));
    u.click(dest(PHONE, 1));
    assert_eq!(u.app.ui.left_tab, LeftTab::Assets);
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Left));
    assert!(!u.has("Pages"), "the pages list belongs to the File tab only");
    assert!(u.has_prefix("Move"), "the toolbar stays visible");
}

/// Design and Prototype open the real right panel; its duplicated chrome (zoom menu, Share,
/// play) is hidden on narrow — the top bar and the bottom navigation own those roles (Fase 2.1).
#[test]
fn design_and_prototype_destinations_open_the_right_panel() {
    let mut u = Ui::new(PHONE);
    u.click(dest(PHONE, 2));
    assert_eq!(u.app.ui.right_tab, crate::RightTab::Design);
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Right));
    assert!(u.has_pane("Design"), "the right panel's region is in the sheet");
    assert!(!u.has("Zoom"), "the duplicated zoom menu is hidden on narrow (Fase 3's pill brings it back)");
    assert_eq!(u.count("Share"), 1, "the panel's duplicate Share is hidden; the top bar's remains");
    assert_eq!(u.count("Present"), 1, "the panel's duplicate play is hidden; the top bar's remains");
    assert!(!u.has("Pages"));
    assert!(u.has_prefix("Move"), "the toolbar is NOT hidden by the sheet");
    u.click(dest(PHONE, 3));
    assert_eq!(u.app.ui.right_tab, crate::RightTab::Prototype);
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Right));
    assert!(u.has_pane("Prototype"), "the region follows the right tab");
}

/// Selecting the open destination closes the sheet and remembers it; the chevron collapses and
/// restores.
#[test]
fn the_open_destination_and_the_chevron_close_and_restore_the_sheet() {
    let mut u = Ui::new(PHONE);
    u.click(dest(PHONE, 0));
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Left));
    u.click(dest(PHONE, 0));
    assert_eq!(u.app.ui.mobile_panel, None, "selecting the open destination closes the sheet");
    assert_eq!(u.app.ui.mobile_prev, Some(MobilePanel::Left));
    u.click(chevron(PHONE));
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Left), "the chevron restores the last panel");
    u.click(dest(PHONE, 2));
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Right));
    u.click(chevron(PHONE));
    assert_eq!(u.app.ui.mobile_panel, None);
    assert_eq!(u.app.ui.mobile_prev, Some(MobilePanel::Right));
    u.click(chevron(PHONE));
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Right));
    assert!(u.has_pane("Design"), "the restored right panel is drawn");
}

/// Switching destinations never touches the engine's selection.
#[test]
fn switching_destinations_keeps_the_selection() {
    let mut u = Ui::new(PHONE);
    let rect = u
        .app
        .session
        .execute("node.create", &json!({"type": "rectangle", "x": 10.0, "y": 10.0, "width": 40.0, "height": 40.0}))
        .expect("a rectangle")["id"]
        .as_u64()
        .expect("an id");
    u.app.session.execute("select.set", &json!({"ids": [NodeId(rect)]})).expect("select");
    u.frame(vec![]);
    u.click(dest(PHONE, 0));
    u.click(dest(PHONE, 2));
    u.click(dest(PHONE, 0));
    assert_eq!(u.app.session.selection().len(), 1, "the selection survived the panel switches");
}

/// The sheet leaves the canvas a working share of the screen.
#[test]
fn the_sheet_leaves_room_for_the_canvas() {
    let mut u = Ui::new(PHONE);
    u.frame(vec![]);
    let closed = u.app.canvas.rect.height();
    u.click(dest(PHONE, 2));
    u.frame(vec![]);
    let open = u.app.canvas.rect.height();
    assert!(open < closed, "the sheet takes room from the canvas: {closed} -> {open}");
    assert!(open > 300.0, "the canvas keeps a working share with the sheet open: {open}");
}

/// The desktop keeps its side panels (rail, layers panel) and has no bottom navigation.
#[test]
fn desktop_keeps_its_side_panels_and_has_no_bottom_navigation() {
    let mut u = Ui::new(DESK);
    let nodes = u.nodes();
    assert!(nodes.iter().any(|n| n.label().is_some_and(|l| l.trim() == "Variables")), "the rail keeps its Variables button");
    assert!(nodes.iter().any(|n| n.label().is_some_and(|l| l.trim() == "Pages")), "the desktop left panel is drawn");
    assert!(nodes.iter().any(|n| n.label().is_some_and(|l| l.trim() == "Zoom")), "the desktop right panel keeps its zoom menu");
    // The band the navigation row would occupy (the bottom NAV_H points). The desktop toolbar's
    // mode switcher ("Design"/"Prototype" at y≈848) stays above it; the nav tabs would start at
    // y≈856 — a 2 pt margin each side, deterministic from the layout constants.
    let in_bottom = |n: &Node| n.bounds().is_some_and(|b| b.y0 > f64::from(DESK.y - NAV_H - 2.0));
    for label in ["Layers", "Assets", "Design", "Prototype"] {
        assert!(
            !nodes.iter().any(|n| in_bottom(n) && n.label().is_some_and(|l| l.trim() == label)),
            "no bottom navigation {label:?} at desktop width"
        );
    }
}

/// The phone's Pages chip starts collapsed so the layers tree keeps the sheet's room, and opens
/// the list on tap; desktop keeps its own header and default (Fase 2.1).
#[test]
fn the_pages_chip_is_collapsed_by_default_and_opens_on_tap() {
    let mut u = Ui::new(PHONE);
    u.click(dest(PHONE, 0));
    assert!(!u.app.ui.pages_narrow_open, "Pages starts collapsed on the phone");
    u.click_label("Pages");
    assert!(u.app.ui.pages_narrow_open, "the chip opens the pages list");
}

/// The document menu's Rename routes through `open_left_panel`: the sheet opens on Layers with
/// the compact rename row armed — the flow the hidden desktop header used to host (Fase 2.1).
#[test]
fn the_document_menu_rename_opens_the_sheet_with_its_row() {
    let mut u = Ui::new(PHONE);
    let name = u.app.session.ds().expect("a document").doc.name.clone();
    u.click_label(&name);
    u.click_label("Rename");
    assert_eq!(u.app.ui.mobile_panel, Some(MobilePanel::Left), "open_left_panel routes the rename to the sheet");
    assert!(u.app.ui.rename_file, "the compact rename row is armed");
}
