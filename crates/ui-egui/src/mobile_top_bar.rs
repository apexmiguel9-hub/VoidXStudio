//! The mobile top bar for narrow windows, in place of the desktop strip: the Actions palette
//! ("@"), the document's name and its menu, undo/redo/delete, present and share. Every control is
//! the desktop's existing one moved, not rebuilt: the history buttons are [`crate::tabs`]' own,
//! present and share are [`crate::play_share`]' (the right panel's too), the document menu runs
//! the catalog's document commands through [`crate::menus::invoke`], and "@" toggles the same
//! palette the toolbar's Actions button opens.

use egui::{Align2, CornerRadius, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::json;

use crate::FigApp;
use crate::a11y::Tip;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::play_share;
use crate::theme::{Tokens, regular};

/// The strip's side padding, as the desktop strip's 8 pt start.
const PAD: f32 = 8.0;
const GAP: f32 = 8.0;
/// The "@" button: the desktop new-tab button's size.
const AT: f32 = 32.0;
/// The "@" mark, as the strip's own icons.
const BAR_ICON: f32 = 20.0;
/// Three 32 pt history buttons ([`crate::tabs::history_buttons`]).
const HISTORY_W: f32 = 96.0;
/// The document button's chevron.
const CHEVRON: f32 = 10.0;
/// The document button's least width, so a very narrow window still shows its chevron.
const DOC_MIN: f32 = 48.0;

/// When the mobile top bar replaces the desktop strip: `FigApp::frame`'s narrow criterion
/// ([`crate::NARROW_WIDTH`]); a hidden UI keeps the desktop shape, as everywhere else.
pub(crate) fn is_narrow(app: &FigApp, ui: &Ui) -> bool {
    let hidden = app.session.ds().map(|d| d.view.ui_hidden).unwrap_or(false);
    !hidden && ui.available_width() < crate::NARROW_WIDTH
}

/// The mobile top bar inside the tab strip's `rect`:
/// `[@] [document ▾] [undo] [redo] [trash] [play ▾] [share]`.
pub(crate) fn show(app: &mut FigApp, ui: &mut Ui, t: &Tokens, rect: Rect) {
    let cy = rect.center().y;
    let mut x = rect.min.x + PAD;
    // "@" — the Actions palette: the toolbar's Actions button moved here, the same toggle and the
    // same one-shot focus so the soft keyboard does not flicker (MEDIDO en Android, ver
    // `palette_focus_pending`). The toggle runs before the palette's own dismissal pass, so
    // pressing "@" while open closes it; no `actions_rect` here — the toolbar owns that rect.
    let ar = Rect::from_center_size(pos2(x + AT / 2.0, cy), vec2(AT, AT));
    let aresp = ui.interact(ar, ui.scope_id().with("mobile_actions"), Sense::click()).tip(crate::shortcuts::tip(tr("Actions"), "app.actions"));
    crate::a11y::menu_button(&aresp, tr("Actions"), app.ui.palette.is_some());
    let open = app.ui.palette.is_some();
    if open || aresp.hovered() {
        ui.painter().rect_filled(ar, CornerRadius::same(5), if open { t.accent } else { t.hover });
    }
    icons::paint(ui.painter(), Rect::from_center_size(ar.center(), Vec2::splat(BAR_ICON)), Icon::Actions, if open { t.accent_on } else { t.icon });
    if aresp.clicked() {
        crate::menus::toggle_palette(&mut app.ui);
        app.ui.palette_focus_pending = true;
    }
    x += AT + GAP;
    // The right-hand group sizes first: history, play, share and the strip's end padding.
    let share_w = play_share::share_width(ui, t);
    let right = HISTORY_W + GAP + play_share::PLAY_W + GAP + share_w + PAD;
    let doc_w = (rect.max.x - right - x).max(DOC_MIN);
    document_button(app, ui, t, Rect::from_min_size(pos2(x, cy - 14.0), vec2(doc_w, 28.0)));
    x += doc_w + GAP;
    // Undo, redo, delete — the desktop's own buttons, moved (their a11y, tips and commands too).
    crate::tabs::history_buttons(app, ui, t, x, rect);
    x += HISTORY_W + GAP;
    play_share::play_control(app, ui, t, Rect::from_min_size(pos2(x, cy - 14.0), vec2(play_share::PLAY_W, 28.0)));
    x += play_share::PLAY_W + GAP;
    play_share::share_button(app, ui, t, Rect::from_min_size(pos2(x, cy - 16.0), vec2(share_w, 32.0)));
}

/// The document button: the active document's name (with its unsaved dot) and its menu — the open
/// documents to switch to when there is more than one, then the document commands the catalog
/// already has, dispatched through [`crate::menus::invoke`] exactly like the main menu's.
fn document_button(app: &mut FigApp, ui: &mut Ui, t: &Tokens, r: Rect) {
    let name = app.session.ds().map(|d| d.doc.name.clone()).unwrap_or_default();
    let dirty = app.session.ds().is_ok_and(|d| d.is_dirty());
    let resp = ui.interact(r, ui.scope_id().with("mobile_doc"), Sense::click());
    crate::a11y::menu_button(&resp, &name, crate::a11y::menu_open(&resp));
    let open = crate::a11y::menu_open(&resp);
    let fill = if open || resp.hovered() { t.hover } else { t.panel };
    ui.painter().rect(r, 6.0, fill, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let shown = if dirty { format!("{name} •") } else { name };
    let text_w = (r.width() - 10.0 - GAP - CHEVRON - 8.0).max(0.0);
    let elided = crate::widgets::elide(ui, &shown, text_w);
    ui.painter().text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, elided, regular(12.0), t.text);
    icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(r.max.x - 8.0 - CHEVRON / 2.0, r.center().y), vec2(CHEVRON, CHEVRON)),
        Icon::Chevron,
        t.icon_secondary,
    );
    // The menu: the open documents (switching, as the strip's overflow lists them), then the
    // document commands — every one an existing catalog command.
    let docs: Vec<(usize, String, bool)> =
        app.session.docs.iter().enumerate().filter(|&(i, d)| app.shows(d.uid)).map(|(i, d)| (i, d.doc.name.clone(), d.is_dirty())).collect();
    let mut switch = None;
    let mut invoke = None;
    crate::right::menu_popup(&resp).show(|ui| {
        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
            if docs.len() > 1 {
                for (i, doc_name, doc_dirty) in &docs {
                    let on = *i == app.session.active && !app.ui.home && app.ui.present.is_none();
                    let label = if *doc_dirty { format!("{doc_name} •") } else { doc_name.clone() };
                    if crate::right::menu_check(ui, on, &label, "") {
                        switch = Some(*i);
                        ui.close();
                    }
                }
                ui.separator();
            }
            for (label, cmd) in [
                (tr("Rename"), "file.rename"),
                (tr("Duplicate"), "file.duplicate"),
                (tr("Export…"), "file.export"),
                (tr("Version history"), "file.versionHistory"),
                (tr("Close"), "file.close"),
            ] {
                if crate::right::menu_item(ui, label, crate::shortcuts::shortcut(cmd).unwrap_or("")) {
                    invoke = Some(cmd);
                    ui.close();
                }
            }
        });
    });
    if let Some(i) = switch {
        crate::tabs::pause_present(app);
        app.run("doc.switch", json!({"index": i}));
        app.ui.home = false;
    }
    if let Some(cmd) = invoke {
        crate::menus::invoke(app, cmd);
    }
}
