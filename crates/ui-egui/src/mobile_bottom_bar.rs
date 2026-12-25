//! The mobile bottom navigation for narrow windows (Fase 2): Layers · Assets · Design · Prototype
//! and a collapse chevron, with the sheet under them hosting the REAL panels — `layers::left_panel`
//! and `right::right_panel`, each with its own scrolling — so no panel logic is duplicated and
//! every existing feature stays reachable. The floating toolbar keeps its place above the canvas:
//! the sheet never hides it. Selecting a destination opens the sheet on it; selecting the open one
//! closes it; the chevron collapses the sheet and restores the last one.

use egui::{Align2, CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::FigApp;
use crate::a11y;
use crate::a11y::Tip;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular};
use crate::{LeftTab, MobilePanel};

/// The navigation row's height: four destinations and the chevron, touch-sized.
pub(crate) const NAV_H: f32 = 44.0;
/// The chevron cell's width.
pub(crate) const CHEV_W: f32 = 36.0;
/// The sheet's height: a fraction of the window available below the top strip, clamped so the
/// canvas always keeps a working share of the screen.
const SHEET_FRACTION: f32 = 0.45;
const SHEET_MIN: f32 = 180.0;
const SHEET_MAX: f32 = 480.0;

/// The sheet's height for `avail_h` available points (0 when closed).
pub(crate) fn sheet_height(avail_h: f32) -> f32 {
    (avail_h * SHEET_FRACTION).clamp(SHEET_MIN, SHEET_MAX)
}

/// Draw the bottom navigation and, when open, the sheet under it, as one `Panel::bottom` so the
/// canvas — and the toolbar pill anchored to its bottom edge — sit above. `avail_h` is the height
/// available below the top strip.
pub(crate) fn show(app: &mut FigApp, ui: &mut Ui, t: &Tokens, avail_h: f32) {
    let open = app.ui.mobile_panel;
    let sheet_h = if open.is_some() { sheet_height(avail_h) } else { 0.0 };
    egui::Panel::bottom("mobile_bottom")
        .exact_size(NAV_H + sheet_h)
        .frame(egui::Frame::NONE.fill(t.panel).stroke(egui::Stroke::new(1.0, t.border)))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            nav_row(app, ui, t, rect);
            if let Some(side) = open {
                let body = Rect::from_min_max(pos2(rect.min.x, rect.min.y + NAV_H), rect.max);
                // The real panels, each with its own scrolling — no copy, no simplified version.
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    if side == MobilePanel::Left {
                        a11y::region(&mut app.ui.nav, ui, a11y::Region::Layers, egui::accesskit::Role::Pane, tr("Layers"));
                        crate::layers::left_panel(app, ui);
                    } else {
                        let label = crate::app::right_tab_label(app.ui.right_tab);
                        a11y::region(&mut app.ui.nav, ui, a11y::Region::Properties, egui::accesskit::Role::Pane, label);
                        crate::right::right_panel(app, ui);
                    }
                });
            }
        });
}

/// The navigation row: the four destinations and the collapse chevron.
fn nav_row(app: &mut FigApp, ui: &mut Ui, t: &Tokens, rect: Rect) {
    let (nav, _) = ui.allocate_exact_size(vec2(rect.width(), NAV_H), Sense::hover());
    let cells = (nav.width() - CHEV_W).max(0.0) / 5.0;
    let open = app.ui.mobile_panel;
    let active = [
        open == Some(MobilePanel::Left) && app.ui.left_tab == LeftTab::File,
        open == Some(MobilePanel::Left) && app.ui.left_tab == LeftTab::Assets,
        open == Some(MobilePanel::Right) && app.ui.right_tab == crate::RightTab::Design,
        open == Some(MobilePanel::Right) && app.ui.right_tab == crate::RightTab::Prototype,
        open == Some(MobilePanel::Right) && app.ui.right_tab == crate::RightTab::Categories,
    ];
    let dests = [
        (Icon::Layers, tr("Layers")),
        (Icon::Assets, tr("Assets")),
        (Icon::Frame, tr("Design")),
        (Icon::Prototype, tr("Prototype")),
        (Icon::Categories, tr("Categories")),
    ];
    let mut picked = None;
    for (i, (icon, label)) in dests.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(nav.min.x + i as f32 * cells, nav.min.y), vec2(cells, NAV_H));
        let resp = ui.interact(r, ui.scope_id().with(("mb_dest", i)), Sense::click());
        a11y::tab(&resp, label, active[i]);
        if active[i] || resp.hovered() {
            ui.painter().rect_filled(r.shrink(3.0), CornerRadius::same(6), t.hover);
        }
        if active[i] {
            // The accent underline the desktop tabs use for the selected one.
            ui.painter()
                .line_segment([pos2(r.min.x + 12.0, r.max.y - 3.0), pos2(r.max.x - 12.0, r.max.y - 3.0)], Stroke::new(2.0, crate::theme::ACCENT));
        }
        icons::paint(
            ui.painter(),
            Rect::from_center_size(pos2(r.center().x, r.min.y + 15.0), vec2(16.0, 16.0)),
            icon,
            if active[i] { t.accent_text } else { t.icon },
        );
        ui.painter().text(
            pos2(r.center().x, r.min.y + 32.0),
            Align2::CENTER_CENTER,
            label,
            regular(10.0),
            if active[i] { t.text } else { t.text_secondary },
        );
        if resp.clicked() {
            picked = Some(i);
        }
    }
    // The chevron: collapses the open sheet, restores the last one when closed. A small triangle,
    // drawn like the play button's, down when open and up when closed.
    let chev = Rect::from_min_size(pos2(nav.max.x - CHEV_W, nav.min.y), vec2(CHEV_W, NAV_H));
    let cresp =
        ui.interact(chev, ui.scope_id().with("mobile_chevron"), Sense::click()).tip(if open.is_some() { tr("Collapse") } else { tr("Expand") });
    a11y::menu_button(&cresp, if open.is_some() { tr("Collapse") } else { tr("Expand") }, open.is_some());
    if cresp.hovered() {
        ui.painter().rect_filled(chev.shrink(3.0), CornerRadius::same(6), t.hover);
    }
    let c = chev.center();
    let tri = if open.is_some() {
        vec![c + vec2(-5.0, -2.0), c + vec2(5.0, -2.0), c + vec2(0.0, 4.0)]
    } else {
        vec![c + vec2(-5.0, 4.0), c + vec2(5.0, 4.0), c + vec2(0.0, -2.0)]
    };
    ui.painter().add(egui::Shape::closed_line(tri, Stroke::new(1.4, t.icon)));
    if cresp.clicked() {
        if open.is_some() {
            app.ui.mobile_prev = open;
            app.ui.mobile_panel = None;
        } else {
            app.ui.mobile_panel = Some(app.ui.mobile_prev.unwrap_or(MobilePanel::Left));
        }
    }
    // The pick, applied after the row is drawn (the sheet state changes only between frames).
    match picked {
        // Layers and Assets clear an open version history, as the catalog's `panel.assets` does:
        // `left_panel` lets versions take over the panel while they are open.
        Some(0) if !active[0] => {
            app.ui.left_tab = LeftTab::File;
            app.ui.versions = Default::default();
            app.ui.open_left_panel();
        }
        Some(1) if !active[1] => {
            app.ui.left_tab = LeftTab::Assets;
            app.ui.versions = Default::default();
            app.ui.open_left_panel();
        }
        Some(2) if !active[2] => {
            app.ui.right_tab = crate::RightTab::Design;
            app.ui.mobile_panel = Some(MobilePanel::Right);
        }
        Some(3) if !active[3] => {
            app.ui.right_tab = crate::RightTab::Prototype;
            app.ui.mobile_panel = Some(MobilePanel::Right);
        }
        Some(4) if !active[4] => {
            app.ui.right_tab = crate::RightTab::Categories;
            app.ui.mobile_panel = Some(MobilePanel::Right);
        }
        // Selecting the open destination closes the sheet, as the old side buttons did. `Some(_)`
        // covers the guarded arms' fall-through (the active destination) — `picked` is only ever
        // 0..=4 or None, and closing on any other value would be harmless anyway.
        Some(_) => {
            app.ui.mobile_prev = open;
            app.ui.mobile_panel = None;
        }
        None => {}
    }
}
