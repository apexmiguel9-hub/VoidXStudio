//! The document's present and share controls, in one implementation shared by the desktop right
//! panel's top bar and the narrow (mobile) top bar: the play button with its Present/Preview menu,
//! and the Share button with its live-session popover. Both dispatch the existing commands
//! (`proto.present`, `proto.preview`, `proto.closePreview`) — the helpers only place them, so the
//! two bars can never drift apart in behaviour.

use egui::{CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::a11y::Tip;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::right::{menu_item, menu_popup};
use crate::theme::{Tokens, semibold};

/// The play control's width: the triangle and its chevron, as the right panel draws them.
pub(crate) const PLAY_W: f32 = 42.0;

/// The Share button's width: as wide as its label needs (longer in some languages), 56 pt at least.
pub(crate) fn share_width(ui: &Ui, t: &Tokens) -> f32 {
    let label = ui.painter().layout_no_wrap(tr("Share").to_string(), semibold(11.5), t.accent_on);
    (label.size().x + 24.0).max(56.0)
}

/// The accent Share button at `r`: the live session's share popover (export, publish, join).
pub(crate) fn share_button(app: &mut FigApp, ui: &mut Ui, t: &Tokens, r: Rect) {
    let label = ui.painter().layout_no_wrap(tr("Share").to_string(), semibold(11.5), t.accent_on);
    let resp = ui.interact(r, ui.scope_id().with("share"), Sense::click()).tip(tr("Share: live session, export"));
    a11y::button(&resp, tr("Share"));
    ui.painter().rect_filled(r, CornerRadius::same(6), if resp.hovered() { t.accent_hover } else { t.accent });
    ui.painter().galley(r.center() - label.size() / 2.0, label, t.accent_on);
    crate::live::share_popover(app, &resp);
}

/// The play control at `r`: the triangle runs `proto.present`, the chevron opens the
/// Present/Preview menu (the preview row toggles to "Close preview" while the pane is open).
pub(crate) fn play_control(app: &mut FigApp, ui: &mut Ui, t: &Tokens, r: Rect) {
    let (tri_r, chev_r) = (Rect::from_min_max(r.min, pos2(r.max.x - 16.0, r.max.y)), Rect::from_min_max(pos2(r.max.x - 16.0, r.min.y), r.max));
    let present_keys = crate::toolbar::pretty_shortcut(crate::shortcuts::shortcut("proto.present").unwrap_or(""));
    let presp = ui.interact(tri_r, ui.scope_id().with("play"), Sense::click()).tip(format!("{}  {present_keys}", tr("Present")));
    let mresp = ui.interact(chev_r, ui.scope_id().with("play_menu"), Sense::click()).tip(tr("Present or preview"));
    a11y::button(&presp, tr("Present"));
    a11y::menu_button(&mresp, tr("Present or preview"), a11y::menu_open(&mresp));
    if presp.hovered() || mresp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(5), t.hover);
    }
    let tri = Rect::from_center_size(r.center() - vec2(7.0, 0.0), vec2(16.0, 16.0));
    let c = tri.center();
    ui.painter().add(egui::Shape::closed_line(vec![c + vec2(-5.0, -7.0), c + vec2(7.0, 0.0), c + vec2(-5.0, 7.0)], Stroke::new(1.4, t.icon)));
    icons::paint(ui.painter(), Rect::from_center_size(r.center() + vec2(12.0, 0.0), vec2(10.0, 10.0)), Icon::Chevron, t.icon_secondary);
    if presp.clicked() {
        app.run("proto.present", json!({}));
    }
    menu_popup(&mresp).width(200.0).show(|ui| {
        if menu_item(ui, tr("Present"), &present_keys) {
            app.run("proto.present", json!({}));
            ui.close();
        }
        let (label, cmd) = if app.ui.preview.is_some() { (tr("Close preview"), "proto.closePreview") } else { (tr("Preview"), "proto.preview") };
        if menu_item(ui, label, "") {
            app.run(cmd, json!({}));
            ui.close();
        }
    });
}
