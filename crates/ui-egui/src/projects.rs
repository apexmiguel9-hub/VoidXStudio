//! VoidXStudio project screens: the Home overlay that lists and creates `.vxs` projects, the
//! Worldspace (the project's files as draggable cards over a dark canvas) and the Workspace (one
//! file open: a UI file in the FigCraft editor, the rest on their dark canvas until the node
//! editor lands).
//!
//! An open project saves itself: the linked document's revision is watched every tick and the
//! archive is rewritten (atomically) shortly after a change, at once when a drag ends or a file
//! is added, and as soon as the window loses the keyboard (the app going to the background).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::FigApp;
use crate::a11y;
use crate::a11y::Tip;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::lucide::{self, Lucide};
use crate::project::{self, FileKind, ProjectSummary};
use crate::theme::{regular, semibold};
use crate::widgets;

/// The project screens are dark by design, whatever the app theme.
const BG: Color32 = Color32::from_rgb(0x0e, 0x0f, 0x12);
const PANEL: Color32 = Color32::from_rgb(0x14, 0x16, 0x1c);
const HDR: Color32 = Color32::from_rgb(0x10, 0x12, 0x18);
const BORDER: Color32 = Color32::from_rgb(0x26, 0x2a, 0x35);
const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf4, 0xf8);
const TEXT2: Color32 = Color32::from_rgb(0x8b, 0x93, 0xa3);
const TEXT3: Color32 = Color32::from_rgb(0x5b, 0x62, 0x70);
const GRID: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x26);
/// A Worldspace card's base size (world units; scaled by the canvas zoom). About half the old
/// height, so a phone shows several cards without scrolling.
const CARD_W: f32 = 300.0;
const CARD_H: f32 = 88.0;
/// The Worldspace canvas zoom bounds.
const MIN_ZOOM: f32 = 0.45;
const MAX_ZOOM: f32 = 2.6;
/// The top bar the project screens draw in place of the tab bar.
pub const HEADER_H: f32 = 56.0;
/// A pending project save waits this long after the last change (seconds).
const SAVE_DEBOUNCE: f64 = 0.4;
/// A failed save is retried this long later (seconds).
const SAVE_RETRY: f64 = 3.0;
/// How long a finger must rest on a card (seconds) for the long press to delete it, and how far
/// (points) it may drift in that time — the same drift the editor canvas allows a long press.
const CARD_LONG_PRESS_SECS: f64 = 0.55;
const CARD_LONG_PRESS_PX: f32 = 12.0;
/// The red a destructive answer wears (the delete confirmation's "Yes").
const BAD: Color32 = Color32::from_rgb(0xef, 0x44, 0x44);

/// The kind's colour on the cards and overlays.
pub fn kind_color(kind: FileKind) -> Color32 {
    match kind {
        FileKind::Main => Color32::from_rgb(0x2e, 0xd6, 0x7a),
        FileKind::Ui => Color32::from_rgb(0xa7, 0x8b, 0xfa),
        FileKind::Engine => Color32::from_rgb(0xf4, 0x3f, 0x5e),
        FileKind::Network => Color32::from_rgb(0x38, 0xbd, 0xf8),
    }
}

/// The kind's icon on the cards and overlays.
pub fn kind_icon(kind: FileKind) -> Lucide {
    match kind {
        FileKind::Main => Lucide::Play,
        FileKind::Ui => Lucide::Layers,
        FileKind::Engine => Lucide::Settings,
        FileKind::Network => Lucide::Globe,
    }
}

/// `bg` tinted `amount` of the way towards `c`.
fn tint(bg: Color32, c: Color32, amount: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(mix(bg.r(), c.r()), mix(bg.g(), c.g()), mix(bg.b(), c.b()))
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Where the open project is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The project's files as cards.
    Worldspace,
    /// One file open.
    Workspace,
}

/// The document linked to the UI file the Workspace edits.
#[derive(Clone, Debug)]
pub struct DocLink {
    uid: u64,
    file_id: String,
    /// The document revision the last save covered.
    saved_rev: u64,
}

/// An open project and what it shows.
pub struct Open {
    pub path: PathBuf,
    pub project: project::Project,
    pub screen: Screen,
    /// The file the Workspace shows (`None`: the Worldspace).
    pub file_id: Option<String>,
    /// The UI file's document, while the Workspace edits it.
    pub doc: Option<DocLink>,
    /// The document in front before the Workspace opened (restored when it closes).
    pub prev_uid: Option<u64>,
    /// The node editor's state for the logic file being edited (reset when the file changes).
    pub editor: crate::node_editor::NodeEditorState,
    /// The file [`Open::editor`] belongs to.
    pub editor_for: Option<String>,
    /// The Worldspace view: pan (screen offset) and zoom of the canvas the cards live on.
    pub world_pan: egui::Vec2,
    pub world_zoom: f32,
}

/// The projects state, in [`crate::UiState`].
#[derive(Default)]
pub struct Projects {
    /// The Home overlay is open.
    pub overlay_open: bool,
    /// The name being typed to create a project.
    pub new_name: String,
    /// The saved projects, newest first (read when the overlay opens).
    pub list: Vec<ProjectSummary>,
    /// The list has been read since the overlay last opened.
    list_read: bool,
    /// The open project.
    pub open: Option<Open>,
    /// The Worldspace's Add overlay is open.
    pub add_open: bool,
    /// The name being typed for the new file.
    pub add_name: String,
    /// The card under a finger held still — its id, when the press began and where: holding a
    /// card a moment deletes it (the long press that stands for delete here).
    card_press: Option<(String, f64, egui::Pos2)>,
    /// The file whose delete awaits the Yes/No answer, because it has a design or nodes.
    confirm_delete: Option<String>,
    /// The last file taken out of the project, kept so "Undo" can bring it (and its nodes or
    /// design) back.
    pending_undo: Option<project::ProjectFile>,
    /// The window had the keyboard when the last frame ran: losing it saves at once.
    was_focused: bool,
    /// When (monotonic seconds) a pending project save is due (`None`: nothing pending).
    save_at: Option<f64>,
}

impl Projects {
    /// The state `ui.inspect` shows.
    pub fn inspect(&self) -> Value {
        json!({
            "overlay": self.overlay_open,
            "open": self.open.as_ref().map(|o| json!({
                "name": o.project.name,
                "screen": if o.screen == Screen::Worldspace { "worldspace" } else { "workspace" },
                "file": o.file_id,
                "doc": o.doc.is_some(),
                "files": o.project.files.len(),
            })),
            "add": self.add_open,
            "listed": self.list.len(),
        })
    }

    /// The node editor state for `file_id`, reset when the edited logic file changes.
    fn editor_state(&mut self, file_id: &str) -> Option<&mut crate::node_editor::NodeEditorState> {
        let open = self.open.as_mut()?;
        if open.editor_for.as_deref() != Some(file_id) {
            open.editor = Default::default();
            open.editor_for = Some(file_id.to_string());
        }
        Some(&mut open.editor)
    }
}

/// Open the Home's projects overlay (refreshing the list).
pub fn open_overlay(app: &mut FigApp) {
    let p = &mut app.ui.projects;
    p.overlay_open = true;
    p.list_read = false;
    p.new_name.clear();
}

/// Read the saved projects into the overlay's list.
fn refresh_list(app: &mut FigApp) {
    let p = &mut app.ui.projects;
    p.list = match app.services.projects_dir() {
        Some(dir) => project::list_projects(&dir),
        None => Vec::new(),
    };
    p.list_read = true;
}

/// Create the project `name` names and open it; false (with a toast) when it couldn't be written.
pub fn create_project(app: &mut FigApp) -> bool {
    let name = app.ui.projects.new_name.trim().to_string();
    let Some(dir) = app.services.projects_dir() else {
        app.toast(tr("This build can't keep projects."));
        return false;
    };
    let path = project::unique_project_path(&dir, &name);
    let new = project::new_project(&name);
    if let Err(e) = project::save_to_path(&path, &new) {
        app.show_error(save_error(&e));
        return false;
    }
    app.ui.projects.new_name.clear();
    open_project(app, &path)
}

/// Open the project at `path` in the Worldspace.
pub fn open_project(app: &mut FigApp, path: &Path) -> bool {
    match project::load_from_path(path) {
        Ok(project) => {
            let p = &mut app.ui.projects;
            p.open = Some(Open {
                path: path.to_path_buf(),
                project,
                screen: Screen::Worldspace,
                file_id: None,
                doc: None,
                prev_uid: None,
                editor: Default::default(),
                editor_for: None,
                world_pan: egui::Vec2::ZERO,
                world_zoom: 1.0,
            });
            p.overlay_open = false;
            p.add_open = false;
            p.add_name.clear();
            p.card_press = None;
            p.confirm_delete = None;
            p.pending_undo = None;
            p.save_at = None;
            app.ui.home = false;
            true
        }
        Err(e) => {
            app.show_error(trf("Couldn't open the project: {error}", &[("error", &e)]));
            false
        }
    }
}

/// Back to the home screen from wherever: an open project is flushed and closed first. A failed
/// flush with a document in front keeps the project open (its edits are not on disk to lose).
pub fn go_home(app: &mut FigApp) {
    let has_doc = app.ui.projects.open.as_ref().is_some_and(|o| o.doc.is_some());
    if let Err(e) = save_now(app) {
        app.show_error(save_error(&e));
        if has_doc {
            return;
        }
    }
    close_doc(app);
    app.ui.projects.open = None;
    app.ui.projects.overlay_open = false;
    app.ui.projects.add_open = false;
    app.ui.projects.card_press = None;
    app.ui.projects.confirm_delete = None;
    app.ui.projects.pending_undo = None;
    app.ui.home = true;
}

/// Close the linked document (after its bytes are in the project), restoring the document that
/// was in front.
fn close_doc(app: &mut FigApp) {
    let (link, prev) = match app.ui.projects.open.as_mut() {
        Some(open) => (open.doc.take(), open.prev_uid.take()),
        None => return,
    };
    if let Some(link) = link
        && let Some(i) = app.session.docs.iter().position(|d| d.uid == link.uid)
    {
        let _ = app.run("file.close", json!({"index": i, "force": true}));
    }
    if let Some(uid) = prev
        && let Some(i) = app.session.docs.iter().position(|d| d.uid == uid)
    {
        app.session.active = i;
        app.observe_presentation();
    }
}

/// Back from the Workspace to the Worldspace: the file's bytes go into the project first (a
/// failed save keeps the Workspace open with its document still dirty).
pub fn leave_workspace(app: &mut FigApp) {
    if let Err(e) = save_now(app) {
        app.show_error(save_error(&e));
        return;
    }
    close_doc(app);
    if let Some(open) = app.ui.projects.open.as_mut() {
        open.screen = Screen::Worldspace;
        open.file_id = None;
    }
    app.ui.projects.save_at = None;
}

/// Open `file_id` in the Workspace: a UI file's document (from its bytes, or blank), the rest on
/// their dark canvas.
pub fn enter_workspace(app: &mut FigApp, file_id: &str) {
    if let Err(e) = save_now(app) {
        app.show_error(save_error(&e));
        return;
    }
    let Some(file) = app.ui.projects.open.as_ref().and_then(|o| o.project.file(file_id)).cloned() else {
        return;
    };
    let prev_uid = app.session.ds().ok().map(|d| d.uid);
    let uid = if file.kind.opens_figcraft() { open_ui_doc(app, &file) } else { None };
    if let Some(open) = app.ui.projects.open.as_mut() {
        open.prev_uid = prev_uid;
        open.file_id = Some(file_id.to_string());
        open.screen = Screen::Workspace;
        open.doc = uid.map(|uid| DocLink {
            uid,
            file_id: file_id.to_string(),
            saved_rev: app.session.docs.iter().find(|d| d.uid == uid).map_or(0, |d| d.revision),
        });
        if file.kind.opens_figcraft() && uid.is_none() {
            // The document could not open: stay in the Worldspace.
            open.screen = Screen::Worldspace;
            open.file_id = None;
        }
    }
}

/// The UI file's document: from its saved bytes when it has them, blank otherwise. Its uid, or
/// `None` when it could not open.
fn open_ui_doc(app: &mut FigApp, file: &project::ProjectFile) -> Option<u64> {
    use base64::Engine as _;
    let result = if let Some(bytes) = file.visual.as_ref().filter(|b| !b.is_empty()) {
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        app.run("file.open", json!({"data": data, "name": format!("{}.figcraft", file.name)}))
    } else {
        app.run("file.new", json!({"name": file.name.clone()}))
    };
    let index = result.and_then(|r| r["index"].as_u64()).and_then(|i| usize::try_from(i).ok())?;
    app.session.docs.get(index).map(|d| d.uid)
}

fn save_error(e: &str) -> String {
    trf("Couldn't save the project: {error}", &[("error", &e)])
}

/// Write the open project to its `.vxs`: the linked document's bytes (when it changed) first,
/// then the archive itself, atomically. The document is only marked saved once the file is on
/// disk, so a failed write leaves it dirty and the Workspace open.
pub fn save_now(app: &mut FigApp) -> Result<(), String> {
    if let Some(link) = app.ui.projects.open.as_ref().and_then(|o| o.doc.clone()) {
        let Some(i) = app.session.docs.iter().position(|d| d.uid == link.uid) else {
            // The document closed elsewhere: unlink it.
            if let Some(open) = app.ui.projects.open.as_mut() {
                open.doc = None;
            }
            return Ok(());
        };
        if app.session.docs[i].is_dirty() {
            let bytes = figcraft_engine::cmd::file::FileSnapshot::of(&app.session.docs[i]).encode().map_err(|e| e.to_string())?;
            if let Some(thumb) = figcraft_engine::cmd::file::thumbnail(&app.session.docs[i].doc)
                && let Some(open) = app.ui.projects.open.as_mut()
            {
                open.project.thumbnail = Some(thumb);
            }
            if let Some(open) = app.ui.projects.open.as_mut() {
                open.project.set_visual(&link.file_id, bytes);
            }
        }
    }
    let result = match app.ui.projects.open.as_ref() {
        Some(open) => project::save_to_path(&open.path, &open.project),
        None => return Ok(()),
    };
    result?;
    // On disk: the linked document is saved as of these bytes.
    if let Some(open) = app.ui.projects.open.as_mut()
        && let Some(link) = open.doc.as_mut()
        && let Some(ds) = app.session.docs.iter_mut().find(|d| d.uid == link.uid)
    {
        ds.mark_saved();
        link.saved_rev = ds.revision;
    }
    app.ui.projects.save_at = None;
    Ok(())
}

/// Save with the app's Save: an open project saves to its `.vxs` (never a picker), so this
/// answers the Save. True when the project took it.
pub fn save_intercept(app: &mut FigApp) -> bool {
    if app.ui.projects.open.is_none() {
        return false;
    }
    match save_now(app) {
        Ok(()) => {
            app.toast(tr("Saved"));
            true
        }
        Err(e) => {
            app.show_error(save_error(&e));
            true
        }
    }
}

/// Per-frame project housekeeping: save at once when the window loses the keyboard (the app went
/// to the background), and notice a linked document that closed elsewhere.
pub fn frame_tick(app: &mut FigApp, ctx: &egui::Context) {
    let focused = ctx.input(|i| i.focused);
    let was = app.ui.projects.was_focused;
    app.ui.projects.was_focused = focused;
    if was && !focused && app.ui.projects.open.is_some() {
        let pending = app.ui.projects.save_at.is_some()
            || app
                .ui
                .projects
                .open
                .as_ref()
                .and_then(|o| o.doc.as_ref())
                .is_some_and(|link| app.session.docs.iter().find(|d| d.uid == link.uid).is_some_and(|d| d.is_dirty()));
        if pending && let Err(e) = save_now(app) {
            app.show_error(save_error(&e));
        }
    }
    let gone = app.ui.projects.open.as_ref().and_then(|o| o.doc.as_ref()).is_some_and(|link| !app.session.docs.iter().any(|d| d.uid == link.uid));
    if gone {
        if let Some(open) = app.ui.projects.open.as_mut() {
            open.doc = None;
            open.screen = Screen::Worldspace;
            open.file_id = None;
        }
        app.ui.projects.save_at = None;
    }
}

/// The project tick (from [`FigApp::background_tick`](crate::FigApp::background_tick)): the
/// linked document's revision is watched and a pending save is written when due.
pub fn tick(app: &mut FigApp, ctx: &egui::Context) {
    let now = app.clock.now();
    let changed = app.ui.projects.open.as_ref().is_some_and(|open| {
        open.doc
            .as_ref()
            .is_some_and(|link| app.session.docs.iter().find(|d| d.uid == link.uid).is_some_and(|d| d.is_dirty() || d.revision != link.saved_rev))
    });
    if changed {
        match app.ui.projects.save_at {
            None => {
                app.ui.projects.save_at = Some(now + SAVE_DEBOUNCE);
                crate::repaint_in(ctx, SAVE_DEBOUNCE);
            }
            Some(at) if now >= at => {
                app.ui.projects.save_at = None;
                if let Err(e) = save_now(app) {
                    app.show_error(save_error(&e));
                    app.ui.projects.save_at = Some(now + SAVE_RETRY);
                    crate::repaint_in(ctx, SAVE_RETRY);
                }
            }
            Some(at) => crate::repaint_in(ctx, at - now),
        }
    } else if app.ui.projects.save_at.is_some() {
        // Nothing changed anymore (an undo?): the pending save is dropped.
        app.ui.projects.save_at = None;
    }
}

/// The top bar the project screens draw in place of the tab bar: back, what is open, and — for a
/// UI file's Workspace — the editor's own undo / redo / delete trio beside the name (the tab bar
/// that usually carries them is skipped here, so they would otherwise be missing).
pub fn header(app: &mut FigApp, ui: &mut Ui) {
    let (title, sub, ui_workspace) = match app.ui.projects.open.as_ref() {
        Some(open) if open.screen == Screen::Worldspace => (tr("Worldspace"), open.project.name.clone(), false),
        Some(open) => {
            let file = open.file_id.as_ref().and_then(|id| open.project.file(id));
            (tr("Workspace"), file.map_or("", |f| f.name.as_str()).to_string(), file.is_some_and(|f| f.kind.opens_figcraft()))
        }
        None => (tr("Worldspace"), String::new(), false),
    };
    egui::Panel::top("project_header").exact_size(HEADER_H).frame(egui::Frame::NONE.fill(HDR)).show(ui, |ui| {
        let rect = ui.max_rect();
        let back = Rect::from_min_size(pos2(rect.min.x + 6.0, rect.center().y - 22.0), vec2(44.0, 44.0));
        let resp = ui.interact(back, ui.scope_id().with("back"), Sense::click());
        a11y::button(&resp, tr("Back"));
        if resp.hovered() {
            ui.painter().rect_filled(back, CornerRadius::same(8), Color32::from_white_alpha(14));
        }
        icons::paint(ui.painter(), back.shrink(13.0), Icon::ChevronLeft, TEXT);
        if resp.clicked() {
            match app.ui.projects.open.as_ref().map(|o| o.screen) {
                Some(Screen::Workspace) => leave_workspace(app),
                _ => go_home(app),
            }
        }
        // The undo/redo/delete trio and the menu (hamburger) sit at the right for a UI file's
        // Workspace; the name is elided to leave them room, so back + name + four buttons fit a
        // phone's width in portrait. The trio is 3×32 pt, then an 8 pt gap, then the 32 pt menu.
        let hist_x = rect.max.x - 142.0;
        ui.painter().text(pos2(rect.min.x + 62.0, rect.center().y - 9.0), Align2::LEFT_CENTER, title, semibold(15.0), TEXT);
        if !sub.is_empty() {
            let sub_right = if ui_workspace { hist_x - 10.0 } else { rect.max.x - 18.0 };
            let sub_w = (sub_right - (rect.min.x + 62.0)).max(40.0);
            ui.painter().text(
                pos2(rect.min.x + 62.0, rect.center().y + 10.0),
                Align2::LEFT_CENTER,
                widgets::elide(ui, &sub, sub_w),
                regular(11.0),
                TEXT2,
            );
        }
        if ui_workspace {
            // Undo / redo / delete dirty the document, so the project's save tick persists them.
            // The disabled ink is a grey that still reads on the near-black header (TEXT3 all but
            // vanished there), so active and disabled stay tellable apart.
            crate::tabs::history_buttons_colored(app, ui, hist_x, rect, TEXT, TEXT2, Color32::from_white_alpha(20));
            // The main menu (hamburger) after the delete button: it opens the editor's own menu,
            // the same `ui.main_menu` the mobile top bar toggles, drawn by `menus::popups`.
            let menu_r = Rect::from_center_size(pos2(rect.max.x - 22.0, rect.center().y), vec2(32.0, 32.0));
            let mresp = ui.interact(menu_r, ui.scope_id().with("project_menu"), Sense::click()).tip(tr("Main menu"));
            crate::a11y::menu_button(&mresp, tr("Main menu"), app.ui.main_menu);
            if app.ui.main_menu || mresp.hovered() {
                ui.painter().rect_filled(menu_r, CornerRadius::same(5), Color32::from_white_alpha(20));
            }
            icons::paint(ui.painter(), Rect::from_center_size(menu_r.center(), vec2(20.0, 20.0)), Icon::Menu, TEXT);
            if mresp.clicked() {
                app.ui.main_menu = !app.ui.main_menu;
            }
            if app.ui.main_menu {
                crate::a11y::popup(&mut app.ui.nav, mresp.id, crate::menus::main_menu_id());
            }
        }
    });
}

/// The Worldspace: the project's files as draggable cards over a pannable, zoomable dark canvas,
/// with the Add button and its overlay. The header is drawn by `frame` (once per frame), not here.
///
/// Gestures match the editor canvas: two fingers pan and zoom together, pinch and Cmd/Ctrl+scroll
/// zoom, the wheel pans. One finger drags a card (it moves; a tap on the card does nothing) and
/// only "Editar" opens the file. Main's play is a separate, still inert button.
pub fn worldspace(app: &mut FigApp, ui: &mut Ui) {
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| {
        let rect = ui.max_rect();

        // The view (pan + zoom) and its gestures.
        let (mut pan, mut zoom) = app.ui.projects.open.as_ref().map_or((egui::Vec2::ZERO, 1.0), |o| (o.world_pan, o.world_zoom));
        let pointer = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
        if let Some(mt) = ui.input(|i| i.multi_touch()) {
            if (mt.zoom_delta - 1.0).abs() > 0.001 {
                let old = zoom;
                zoom = (zoom * mt.zoom_delta).clamp(MIN_ZOOM, MAX_ZOOM);
                pan = zoom_about(pan, old, zoom, mt.start_pos, rect.center());
            }
            pan += mt.translation_delta;
        } else {
            let pinch = ui.input(|i| i.zoom_delta());
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            if (pinch - 1.0).abs() > 0.001 {
                let old = zoom;
                zoom = (zoom * pinch).clamp(MIN_ZOOM, MAX_ZOOM);
                pan = zoom_about(pan, old, zoom, pointer, rect.center());
            } else if scroll != egui::Vec2::ZERO {
                if ui.input(|i| i.modifiers.command || i.modifiers.ctrl) {
                    let old = zoom;
                    zoom = (zoom * (scroll.y / 200.0).exp()).clamp(MIN_ZOOM, MAX_ZOOM);
                    pan = zoom_about(pan, old, zoom, pointer, rect.center());
                } else {
                    pan += scroll;
                }
            }
        }
        if let Some(open) = app.ui.projects.open.as_mut() {
            open.world_pan = pan;
            open.world_zoom = zoom;
        }

        paint_grid(ui.painter(), rect, pan, zoom);
        let card_w = CARD_W.min(rect.width() - 24.0).max(120.0) * zoom;
        let card_h = CARD_H * zoom;
        let ids: Vec<(String, String, FileKind)> = app
            .ui
            .projects
            .open
            .as_ref()
            .map(|o| o.project.files.iter().map(|f| (f.id.clone(), f.name.clone(), f.kind)).collect())
            .unwrap_or_default();
        if ids.is_empty() {
            ui.painter().text(rect.center() + vec2(0.0, -40.0), Align2::CENTER_CENTER, tr("Press + to add your first file"), regular(13.0), TEXT2);
        }
        let mut saved = false;
        let mut enter = None;
        // A card only drags with one finger; two fingers pan and zoom the canvas instead.
        let single = ui.input(|i| i.multi_touch().is_none());
        // The long press that deletes a card: a finger held still on it for a moment. Drift or
        // release cancels it, and it stands down while a modal is up or two fingers are down.
        let now = ui.input(|i| i.time);
        let pressing = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
        let press_origin = ui.input(|i| i.pointer.press_origin());
        let pointer_now = ui.input(|i| i.pointer.hover_pos());
        let mut long_press: Option<String> = None;
        let modal_up = app.ui.projects.confirm_delete.is_some() || app.ui.projects.add_open;
        if !single || modal_up {
            app.ui.projects.card_press = None;
        } else if let Some((pid, t0, origin)) = app.ui.projects.card_press.clone() {
            let drift = pointer_now.map_or(f32::MAX, |p| p.distance(origin));
            if !pressing || drift > CARD_LONG_PRESS_PX {
                app.ui.projects.card_press = None;
            } else if now - t0 >= CARD_LONG_PRESS_SECS {
                long_press = Some(pid);
                app.ui.projects.card_press = None;
            }
        }
        for (id, name, kind) in &ids {
            let (wx, wy) = app.ui.projects.open.as_ref().and_then(|o| o.project.file(id)).map_or((0.0, 0.0), |f| (f.x, f.y));
            let center = rect.center().to_vec2() + pan + vec2(wx, wy) * zoom;
            let layout = card_layout(Rect::from_center_size(center.to_pos2(), vec2(card_w, card_h)), *kind);
            // Arm the long press when the press began on this card — and not on its Edit or play
            // button, so reaching for those never deletes the file. Two fingers (panning) and an
            // open modal never arm it.
            if single
                && !modal_up
                && long_press.is_none()
                && pressing
                && app.ui.projects.card_press.is_none()
                && let Some(p0) = press_origin
                && layout.card.contains(p0)
                && !layout.edit.contains(p0)
                && layout.play.is_none_or(|r| !r.contains(p0))
            {
                app.ui.projects.card_press = Some((id.clone(), now, p0));
            }
            // The body moves the card when dragged; a tap on it does nothing.
            let body = ui.interact(layout.card, ui.scope_id().with(("card", id)), Sense::click_and_drag());
            if single && body.dragged() {
                let d = body.drag_delta() / zoom;
                if let Some(open) = app.ui.projects.open.as_mut()
                    && let Some(f) = open.project.file_mut(id)
                {
                    f.x += d.x;
                    f.y += d.y;
                }
            }
            if body.drag_stopped() {
                saved = true;
            }
            // "Editar" sits on top of the body and is the only way in.
            let edit = ui.interact(layout.edit, ui.scope_id().with(("card_edit", id)), Sense::click());
            a11y::button(&edit, &format!("{}: {}", tr("Edit"), name));
            if edit.clicked() {
                enter = Some(id.clone());
            }
            // Main's play: a separate button, inert for now.
            if let Some(play) = layout.play {
                let play_resp = ui.interact(play, ui.scope_id().with(("card_play", id)), Sense::click());
                a11y::button(&play_resp, kind.label());
            }
            draw_card(ui, &layout, name, *kind, body.hovered() || edit.hovered());
        }
        if saved && let Err(e) = save_now(app) {
            app.show_error(save_error(&e));
        }
        if let Some(id) = long_press {
            request_delete(app, &id);
        }
        if let Some(id) = enter {
            enter_workspace(app, &id);
        }
        // The one Add button, at the bottom right (fixed on screen).
        let fab = Rect::from_min_size(rect.max - vec2(24.0 + 56.0, 24.0 + 56.0), vec2(56.0, 56.0));
        let resp = ui.interact(fab, ui.scope_id().with("fab"), Sense::click());
        a11y::button(&resp, tr("Add file"));
        let green = kind_color(FileKind::Main);
        ui.painter().circle_filled(fab.center() + vec2(0.0, 2.0), 28.0, Color32::from_black_alpha(90));
        ui.painter().circle_filled(fab.center(), 28.0, if resp.hovered() { alpha(green, 235) } else { green });
        icons::paint(ui.painter(), fab.shrink(16.0), Icon::Plus, Color32::from_rgb(0x08, 0x0a, 0x0f));
        if resp.clicked() {
            app.ui.projects.add_open = !app.ui.projects.add_open;
            app.ui.projects.add_name.clear();
        }
        // The pill that brings back the last deleted file, at the bottom centre.
        draw_undo_pill(app, ui, rect);
    });
    if app.ui.projects.add_open {
        add_overlay(app, ui.ctx());
    }
    if app.ui.projects.confirm_delete.is_some() {
        confirm_delete_modal(app, ui.ctx());
    }
}

/// Where a card's parts sit, for drawing and for the tap targets.
struct CardLayout {
    card: Rect,
    icon: Rect,
    name: Rect,
    subtitle: Rect,
    edit: Rect,
    play: Option<Rect>,
}

fn card_layout(card: Rect, kind: FileKind) -> CardLayout {
    let z = card.height() / CARD_H;
    let icon = Rect::from_min_size(pos2(card.min.x + 16.0 * z, card.center().y - 20.0 * z), vec2(40.0 * z, 40.0 * z));
    let edit_w = 78.0 * z;
    let edit = Rect::from_min_size(pos2(card.max.x - edit_w - 12.0 * z, card.center().y - 14.0 * z), vec2(edit_w, 28.0 * z));
    // Main's big play triangle is its kind icon itself: the play button's hit rect is the icon plus
    // the Lucide chevron drawn beside it, and the name starts after both so neither hides behind the
    // text. Other kinds keep the name tight against the icon.
    let play = (kind == FileKind::Main).then_some(Rect::from_min_size(icon.min, vec2(icon.width() + 18.0 * z, icon.height())));
    let text_x = play.map_or(icon.max.x + 12.0 * z, |p| p.max.x + 6.0 * z);
    let text_w = (edit.min.x - 8.0 * z - text_x).max(20.0);
    let name = Rect::from_min_size(pos2(text_x, card.center().y - 18.0 * z), vec2(text_w, 18.0 * z));
    let subtitle = Rect::from_min_size(pos2(text_x, card.center().y + 1.0 * z), vec2(text_w, 17.0 * z));
    CardLayout { card, icon, name, subtitle, edit, play }
}

/// The pan that keeps the world point under `point` fixed while the zoom goes `old` → `new`
/// (zoom towards the pointer or the pinch centre).
fn zoom_about(pan: egui::Vec2, old: f32, new: f32, point: egui::Pos2, center: egui::Pos2) -> egui::Vec2 {
    let k = new / old;
    let d = point.to_vec2() - center.to_vec2();
    egui::Vec2::new(d.x * (1.0 - k) + pan.x * k, d.y * (1.0 - k) + pan.y * k)
}

/// A card: tinted body, neon border and glow, the kind's icon on the left (Main also a separate,
/// still inert play button), the name and its description centred, and the `<> Edit` action on the
/// right. Compact (about half the old height) so a phone shows several cards at once.
fn draw_card(ui: &Ui, layout: &CardLayout, name: &str, kind: FileKind, hovered: bool) {
    let painter = ui.painter();
    let color = kind_color(kind);
    let card = layout.card;
    // Every measurement is the base card multiplied by the zoom (`z`) — corners, glow, border,
    // fonts and gaps — so a card looks identical at any zoom, only smaller or larger. Nothing is
    // truncated and no minimum breaks the proportions.
    let z = card.height() / CARD_H;
    let radius = CornerRadius::same((16.0 * z) as u8);
    painter.rect_stroke(
        card.expand(2.0 * z),
        CornerRadius::same((18.0 * z) as u8),
        Stroke::new(3.0 * z, alpha(color, if hovered { 70 } else { 42 })),
        StrokeKind::Outside,
    );
    painter.rect_stroke(
        card.expand(5.0 * z),
        CornerRadius::same((20.0 * z) as u8),
        Stroke::new(2.0 * z, alpha(color, if hovered { 34 } else { 18 })),
        StrokeKind::Outside,
    );
    painter.rect_filled(card, radius, tint(BG, color, if hovered { 0.16 } else { 0.10 }));
    painter.rect_stroke(card, radius, Stroke::new(2.0 * z, color), StrokeKind::Inside);
    // The kind's icon on the left: for Main it is the big play triangle (the inert play button),
    // with the Lucide chevron centred beside it.
    lucide::paint(painter, layout.icon, kind_icon(kind), color);
    if layout.play.is_some() {
        // Only the big triangle is the play button (it is the kind's own icon, drawn above); a
        // Lucide chevron sits centred beside it, both scaling with the card.
        let chev = Rect::from_center_size(pos2(layout.icon.max.x + 9.0 * z, layout.icon.center().y), vec2(14.0 * z, 14.0 * z));
        lucide::paint(painter, chev, Lucide::ChevronDown, color);
    }
    // The name and the description, centred between the icon and the edit action.
    painter.text(pos2(layout.name.min.x, layout.name.center().y), Align2::LEFT_CENTER, name, semibold(13.0 * z), TEXT);
    painter.text(pos2(layout.subtitle.min.x, layout.subtitle.center().y), Align2::LEFT_CENTER, kind.description(), regular(11.0 * z), TEXT2);
    // The edit action on the right, in the kind's colour, on a faint pill so it reads as a button.
    painter.rect_filled(layout.edit, CornerRadius::same((14.0 * z) as u8), alpha(color, if hovered { 44 } else { 26 }));
    painter.text(layout.edit.center(), Align2::CENTER_CENTER, format!("<> {}", tr("Edit")), semibold(12.0 * z), color);
}

/// The Worldspace's Add overlay: the file name and the four kinds (Main only while the project
/// has none).
fn add_overlay(app: &mut FigApp, ctx: &egui::Context) {
    let modal = egui::Modal::new(Id::unique("projects_add"))
        .frame(egui::Frame::NONE.fill(PANEL).corner_radius(16).inner_margin(20).stroke(Stroke::new(1.0, BORDER)))
        .backdrop_color(Color32::from_black_alpha(170));
    let mut create: Option<FileKind> = None;
    let mut close = false;
    let resp = modal.show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 48.0).min(420.0));
        let head = ui.available_rect_before_wrap();
        let head = Rect::from_min_size(head.min, vec2(head.width(), 30.0));
        ui.painter().text(head.min + vec2(0.0, 15.0), Align2::LEFT_CENTER, tr("Add file"), semibold(16.0), TEXT);
        let close_r = Rect::from_min_size(pos2(head.max.x - 28.0, head.min.y), vec2(28.0, 28.0));
        if widgets::icon_button_at(ui, ui.scope_id().with("add_close"), close_r, Icon::Close, tr("Close")) {
            close = true;
        }
        ui.advance_cursor_after_rect(head);
        ui.add_space(10.0);
        let input = widgets::text_input(ui, Id::unique("add_name"), &mut app.ui.projects.add_name, ui.available_width(), tr("File name"));
        a11y::text(&input, tr("File name"), &app.ui.projects.add_name);
        ui.add_space(14.0);
        for kind in FileKind::ALL {
            let enabled = app.ui.projects.open.as_ref().is_some_and(|o| o.project.can_add(kind));
            let row = ui.available_rect_before_wrap();
            let row = Rect::from_min_size(row.min, vec2(row.width(), 56.0));
            let color = kind_color(kind);
            let sense = if enabled { Sense::click() } else { Sense::hover() };
            let resp = ui.interact(row, ui.scope_id().with(("add_kind", kind.id())), sense);
            a11y::button(&resp, &format!("{} · {}", kind.label(), kind.description()));
            ui.painter().rect_filled(
                row,
                CornerRadius::same(10),
                if enabled { tint(BG, color, if resp.hovered() { 0.18 } else { 0.10 }) } else { BG },
            );
            ui.painter().rect_stroke(
                row,
                CornerRadius::same(10),
                Stroke::new(1.0, if enabled { alpha(color, 120) } else { BORDER }),
                StrokeKind::Inside,
            );
            let tile = Rect::from_min_size(pos2(row.min.x + 10.0, row.center().y - 18.0), vec2(36.0, 36.0));
            ui.painter().rect_filled(tile, CornerRadius::same(8), tint(BG, color, 0.22));
            lucide::paint(ui.painter(), tile.shrink(7.0), kind_icon(kind), if enabled { color } else { TEXT3 });
            let ink = if enabled { TEXT } else { TEXT3 };
            ui.painter().text(pos2(row.min.x + 58.0, row.center().y - 8.0), Align2::LEFT_CENTER, kind.label(), semibold(13.0), ink);
            ui.painter().text(
                pos2(row.min.x + 58.0, row.center().y + 9.0),
                Align2::LEFT_CENTER,
                widgets::elide(ui, kind.description(), row.width() - 70.0),
                regular(11.0),
                if enabled { TEXT2 } else { TEXT3 },
            );
            if enabled && resp.clicked() {
                create = Some(kind);
            }
            ui.advance_cursor_after_rect(row);
            ui.add_space(8.0);
        }
    });
    if resp.should_close() || close {
        app.ui.projects.add_open = false;
    }
    if let Some(kind) = create {
        add_file(app, kind);
    }
}

/// Add a file of `kind` to the open project and save at once.
fn add_file(app: &mut FigApp, kind: FileKind) {
    let typed = app.ui.projects.add_name.trim();
    let name = if typed.is_empty() { kind.default_name() } else { typed };
    let (x, y) = spawn_pos(app);
    let result = app.ui.projects.open.as_mut().map(|o| o.project.add_file(kind, name, x, y));
    match result {
        Some(Ok(_)) => {
            app.ui.projects.add_open = false;
            app.ui.projects.add_name.clear();
            if kind.unique() {
                // A fresh file of a unique kind replaces the deleted one, so its undo is stale.
                app.ui.projects.pending_undo = None;
            }
            if let Err(e) = save_now(app) {
                app.show_error(save_error(&e));
            }
        }
        Some(Err(e)) => app.toast(e),
        None => {}
    }
}

/// A spawn position for a new card: a grid in world units around the canvas centre, spaced wider
/// than a card so new cards never overlap each other.
fn spawn_pos(app: &FigApp) -> (f32, f32) {
    let n = app.ui.projects.open.as_ref().map_or(0, |o| o.project.files.len()) as f32;
    let col = (n % 3.0) - 1.0;
    let row = (n / 3.0).floor();
    (col * (CARD_W + 34.0), row * (CARD_H + 30.0) - 44.0)
}

/// Ask to delete `id`: a file with a design or nodes asks Yes/No first; an empty one goes at once.
fn request_delete(app: &mut FigApp, id: &str) {
    let has_content = app.ui.projects.open.as_ref().and_then(|o| o.project.file(id)).is_some_and(file_has_content);
    if has_content {
        app.ui.projects.confirm_delete = Some(id.to_string());
    } else {
        delete_file_now(app, id);
    }
}

/// Whether `f` holds something worth confirming before it goes: nodes or a design.
fn file_has_content(f: &project::ProjectFile) -> bool {
    f.logic.as_ref().is_some_and(|g| !g.nodes.is_empty()) || f.visual.as_ref().is_some_and(|v| !v.is_empty())
}

/// Take `id` out of the project, keep it for the undo pill and save at once.
fn delete_file_now(app: &mut FigApp, id: &str) {
    let removed = app.ui.projects.open.as_mut().and_then(|o| {
        let file = o.project.file(id).cloned()?;
        o.project.remove_file(id).then_some(file)
    });
    let Some(file) = removed else {
        app.ui.projects.confirm_delete = None;
        return;
    };
    app.ui.projects.pending_undo = Some(file);
    app.ui.projects.confirm_delete = None;
    app.toast(tr("File deleted"));
    if let Err(e) = save_now(app) {
        app.show_error(save_error(&e));
    }
}

/// Bring back the last deleted file — its nodes and design with it — and save.
fn undo_delete(app: &mut FigApp) {
    if app.ui.projects.open.is_none() {
        app.ui.projects.pending_undo = None;
        return;
    }
    let Some(file) = app.ui.projects.pending_undo.take() else {
        return;
    };
    if let Some(o) = app.ui.projects.open.as_mut() {
        o.project.restore_file(file);
    }
    app.toast(tr("File restored"));
    if let Err(e) = save_now(app) {
        app.show_error(save_error(&e));
    }
}

/// The pill that brings back the last deleted file (its nodes and design with it), at the bottom
/// centre of the Worldspace. It goes away once the file is back or another delete replaces it.
fn draw_undo_pill(app: &mut FigApp, ui: &mut Ui, rect: Rect) {
    if app.ui.projects.pending_undo.is_none() {
        return;
    }
    let text = tr("Undo");
    let font = semibold(13.0);
    let tw = ui.painter().layout_no_wrap(text.to_string(), font.clone(), TEXT).size().x;
    let w = tw + 62.0; // the icon, the gap and the padding
    let pill = Rect::from_center_size(pos2(rect.center().x, rect.max.y - 34.0), vec2(w, 40.0));
    let resp = ui.interact(pill, ui.scope_id().with("undo_delete"), Sense::click());
    a11y::button(&resp, text);
    ui.painter().rect_filled(pill, CornerRadius::same(20), PANEL);
    ui.painter().rect_stroke(pill, CornerRadius::same(20), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let left = pill.min.x + 16.0;
    icons::paint(ui.painter(), Rect::from_min_size(pos2(left, pill.center().y - 9.0), vec2(18.0, 18.0)), Icon::Undo, TEXT);
    ui.painter().text(pos2(left + 26.0, pill.center().y), Align2::LEFT_CENTER, text, font, TEXT);
    if resp.clicked() {
        undo_delete(app);
    }
}

/// The Yes/No that guards deleting a file with a design or nodes. "Yes" deletes it (the undo pill
/// can bring it back); "No", the close button or the backdrop leaves it be.
fn confirm_delete_modal(app: &mut FigApp, ctx: &egui::Context) {
    let Some(id) = app.ui.projects.confirm_delete.clone() else {
        return;
    };
    let Some(name) = app.ui.projects.open.as_ref().and_then(|o| o.project.file(&id)).map(|f| f.name.clone()) else {
        // The file is gone already: nothing left to confirm.
        app.ui.projects.confirm_delete = None;
        return;
    };
    let modal = egui::Modal::new(Id::unique("projects_confirm_delete"))
        .frame(egui::Frame::NONE.fill(PANEL).corner_radius(16).inner_margin(20).stroke(Stroke::new(1.0, BORDER)))
        .backdrop_color(Color32::from_black_alpha(170));
    let mut answer: Option<bool> = None;
    let resp = modal.show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 48.0).min(380.0));
        let head = ui.available_rect_before_wrap();
        let head = Rect::from_min_size(head.min, vec2(head.width(), 30.0));
        ui.painter().text(head.min + vec2(0.0, 15.0), Align2::LEFT_CENTER, tr("Delete file"), semibold(16.0), TEXT);
        let close_r = Rect::from_min_size(pos2(head.max.x - 28.0, head.min.y), vec2(28.0, 28.0));
        if widgets::icon_button_at(ui, ui.scope_id().with("confirm_close"), close_r, Icon::Close, tr("Close")) {
            answer = Some(false);
        }
        ui.advance_cursor_after_rect(head);
        ui.add_space(6.0);
        let line = ui.available_rect_before_wrap();
        let line = Rect::from_min_size(line.min, vec2(line.width(), 24.0));
        ui.painter().text(line.min + vec2(0.0, 12.0), Align2::LEFT_CENTER, trf("Delete “{name}”?", &[("name", &name)]), semibold(14.0), TEXT);
        ui.advance_cursor_after_rect(line);
        // The reason may run to two lines on a narrow phone, so it wraps as a label.
        ui.add(egui::Label::new(egui::RichText::new(tr("Its design or nodes will be deleted too.")).font(regular(12.0)).color(TEXT2)).wrap());
        ui.add_space(14.0);
        let row = ui.available_rect_before_wrap();
        let row = Rect::from_min_size(row.min, vec2(row.width(), 44.0));
        let bw = 110.0f32.min((row.width() - 12.0) / 2.0);
        let yes = Rect::from_min_size(pos2(row.max.x - bw, row.min.y), vec2(bw, 44.0));
        let no = Rect::from_min_size(pos2(yes.min.x - 12.0 - bw, row.min.y), vec2(bw, 44.0));
        let no_resp = ui.interact(no, ui.scope_id().with("confirm_no"), Sense::click());
        a11y::button(&no_resp, tr("No"));
        ui.painter().rect_filled(no, CornerRadius::same(10), Color32::from_white_alpha(if no_resp.hovered() { 26 } else { 14 }));
        ui.painter().rect_stroke(no, CornerRadius::same(10), Stroke::new(1.0, BORDER), StrokeKind::Inside);
        ui.painter().text(no.center(), Align2::CENTER_CENTER, tr("No"), semibold(14.0), TEXT);
        if no_resp.clicked() {
            answer = Some(false);
        }
        let yes_resp = ui.interact(yes, ui.scope_id().with("confirm_yes"), Sense::click());
        a11y::button(&yes_resp, tr("Yes"));
        ui.painter().rect_filled(yes, CornerRadius::same(10), if yes_resp.hovered() { BAD } else { alpha(BAD, 220) });
        ui.painter().text(yes.center(), Align2::CENTER_CENTER, tr("Yes"), semibold(14.0), Color32::WHITE);
        if yes_resp.clicked() {
            answer = Some(true);
        }
        ui.advance_cursor_after_rect(row);
    });
    if resp.should_close() {
        answer = answer.or(Some(false));
    }
    // Stay open while there is no answer yet; only a "No", a close or a backdrop/Esc dismissal
    // takes it down. (Clearing on every unanswered frame used to shut it the moment it opened.)
    if answer == Some(true) {
        delete_file_now(app, &id);
    } else if answer == Some(false) || resp.should_close() {
        app.ui.projects.confirm_delete = None;
    }
}

/// The Home overlay: the saved projects (newest first, with their thumbnails) and a name field
/// to create a new one.
pub fn home_overlay(app: &mut FigApp, ctx: &egui::Context) {
    if !app.ui.projects.overlay_open {
        return;
    }
    if !app.ui.projects.list_read {
        refresh_list(app);
    }
    let modal = egui::Modal::new(Id::unique("projects_overlay"))
        .frame(egui::Frame::NONE.fill(PANEL).corner_radius(16).inner_margin(20).stroke(Stroke::new(1.0, BORDER)))
        .backdrop_color(Color32::from_black_alpha(170));
    let mut create = false;
    let mut close = false;
    let mut open: Option<PathBuf> = None;
    let resp = modal.show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 48.0).min(560.0));
        let head = ui.available_rect_before_wrap();
        let head = Rect::from_min_size(head.min, vec2(head.width(), 30.0));
        ui.painter().text(head.min + vec2(0.0, 15.0), Align2::LEFT_CENTER, tr("Projects"), semibold(16.0), TEXT);
        let close_r = Rect::from_min_size(pos2(head.max.x - 28.0, head.min.y), vec2(28.0, 28.0));
        if widgets::icon_button_at(ui, ui.scope_id().with("overlay_close"), close_r, Icon::Close, tr("Close")) {
            close = true;
        }
        ui.advance_cursor_after_rect(head);
        ui.add_space(6.0);
        // The name field and the Create button.
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 12.0 - 96.0).max(120.0);
            let input = widgets::text_input(ui, Id::unique("new_project_name"), &mut app.ui.projects.new_name, w, tr("Project name"));
            a11y::text(&input, tr("Project name"), &app.ui.projects.new_name);
            if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !app.ui.projects.new_name.trim().is_empty() {
                create = true;
            }
            ui.add_space(12.0);
            if widgets::button(ui, tr("Create"), true, !app.ui.projects.new_name.trim().is_empty()).clicked() {
                create = true;
            }
        });
        ui.add_space(14.0);
        let list_h = (ctx.content_rect().height() * 0.5).min(420.0);
        let mut cache: Thumbs = ui.data_mut(|d| d.remove_temp::<Thumbs>(thumbs_id()).unwrap_or_default());
        egui::ScrollArea::vertical().id_salt("projects_list").max_height(list_h).show(ui, |ui| {
            if app.ui.projects.list.is_empty() {
                ui.add_space(20.0);
                ui.label(egui::RichText::new(tr("No projects yet")).font(semibold(13.0)).color(TEXT2));
                return;
            }
            for summary in &app.ui.projects.list {
                let row = ui.available_rect_before_wrap();
                let row = Rect::from_min_size(row.min, vec2(row.width(), 64.0));
                let resp = ui.interact(row, ui.scope_id().with(("proj", &summary.path)), Sense::click());
                a11y::button(&resp, &summary.name);
                if resp.hovered() {
                    ui.painter().rect_filled(row, CornerRadius::same(8), Color32::from_white_alpha(12));
                }
                let thumb = Rect::from_min_size(pos2(row.min.x + 8.0, row.center().y - 26.0), vec2(76.0, 52.0));
                ui.painter().rect_filled(thumb, CornerRadius::same(6), BG);
                ui.painter().rect_stroke(thumb, CornerRadius::same(6), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                match thumbnail_texture(ui.ctx(), &mut cache, summary) {
                    Some(tex) => {
                        let size = tex.size_vec2();
                        let inner = thumb.shrink(4.0);
                        let fit = (inner.width() / size.x).min(inner.height() / size.y);
                        let image = Rect::from_center_size(inner.center(), size * fit);
                        ui.painter().image(tex.id(), image, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => icons::paint(ui.painter(), thumb.shrink(26.0), Icon::LayoutGrid, TEXT3),
                }
                ui.painter().text(
                    pos2(row.min.x + 96.0, row.center().y - 9.0),
                    Align2::LEFT_CENTER,
                    widgets::elide_font(ui, &summary.name, row.width() - 110.0, semibold(13.0)),
                    semibold(13.0),
                    TEXT,
                );
                let date = chrono::DateTime::from_timestamp(i64::try_from(summary.modified).unwrap_or_default(), 0)
                    .map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string());
                ui.painter().text(pos2(row.min.x + 96.0, row.center().y + 10.0), Align2::LEFT_CENTER, date, regular(11.0), TEXT2);
                if resp.clicked() {
                    open = Some(summary.path.clone());
                }
                ui.advance_cursor_after_rect(row);
                ui.add_space(6.0);
            }
        });
        ui.data_mut(|d| d.insert_temp(thumbs_id(), cache));
    });
    if resp.should_close() || close {
        app.ui.projects.overlay_open = false;
    }
    if create {
        create_project(app);
    }
    if let Some(path) = open {
        open_project(app, &path);
    }
}

fn thumbs_id() -> Id {
    Id::unique("projects_thumbs")
}

/// Thumbnail pictures by project path and modification time.
type Thumbs = BTreeMap<PathBuf, (u64, Option<egui::TextureHandle>)>;

/// The project's thumbnail as a texture, decoded once per (path, modification time).
fn thumbnail_texture(ctx: &egui::Context, cache: &mut Thumbs, summary: &ProjectSummary) -> Option<egui::TextureHandle> {
    if let Some((m, tex)) = cache.get(&summary.path)
        && *m == summary.modified
    {
        return tex.clone();
    }
    let tex = summary.thumbnail.as_ref().and_then(|bytes| decode_texture(ctx, bytes, &summary.path));
    cache.insert(summary.path.clone(), (summary.modified, tex.clone()));
    tex
}

fn decode_texture(ctx: &egui::Context, bytes: &[u8], path: &Path) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (usize::try_from(img.width()).ok()?, usize::try_from(img.height()).ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let color = egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw());
    Some(ctx.load_texture(format!("project-thumb-{}", path.display()), color, egui::TextureOptions::LINEAR))
}

/// The Workspace of a Main/Engine/Network file: its node editor over the dark canvas. The graph
/// is taken out, edited in place and put back; when the editor flags a change, the project saves.
pub fn logic_screen(app: &mut FigApp, ui: &mut Ui) {
    // The header is drawn by `frame` (once per frame), not here.
    let mut changed = false;
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| {
        let Some((file_id, kind)) =
            app.ui.projects.open.as_ref().and_then(|o| o.file_id.as_ref().and_then(|id| o.project.file(id)).map(|f| (f.id.clone(), f.kind)))
        else {
            return;
        };
        // The graph is taken out for editing (normalised for the file's kind) and always put back.
        let mut graph =
            app.ui.projects.open.as_mut().and_then(|o| o.project.file_mut(&file_id)).map(|f| f.logic.take().unwrap_or_default()).unwrap_or_default();
        graph.normalize_for_group(kind);
        let did_change = {
            let Some(st) = app.ui.projects.editor_state(&file_id) else { return };
            crate::node_editor::show(ui, kind, &mut graph, st);
            let c = st.changed;
            st.changed = false;
            c
        };
        if let Some(o) = app.ui.projects.open.as_mut()
            && let Some(f) = o.project.file_mut(&file_id)
        {
            f.logic = Some(graph);
        }
        if did_change {
            changed = true;
        }
    });
    if changed && let Err(e) = save_now(app) {
        app.show_error(save_error(&e));
    }
}

/// A faint grid over the dark canvas, aligned to the world origin (`rect.center + pan`) and spaced
/// by the zoom, so it travels with the cards as the canvas is panned and zoomed.
fn paint_grid(painter: &egui::Painter, rect: Rect, pan: egui::Vec2, zoom: f32) {
    let step = 32.0 * zoom;
    if step < 5.0 {
        return;
    }
    let cx = rect.center().x + pan.x;
    let cy = rect.center().y + pan.y;
    let mut k = (((rect.min.x - cx) / step).floor() as i64) - 1;
    loop {
        let x = cx + k as f32 * step;
        if x > rect.max.x {
            break;
        }
        if x >= rect.min.x {
            painter.line_segment([pos2(x, rect.min.y), pos2(x, rect.max.y)], Stroke::new(1.0, GRID));
        }
        k += 1;
    }
    let mut ky = (((rect.min.y - cy) / step).floor() as i64) - 1;
    loop {
        let y = cy + ky as f32 * step;
        if y > rect.max.y {
            break;
        }
        if y >= rect.min.y {
            painter.line_segment([pos2(rect.min.x, y), pos2(rect.max.x, y)], Stroke::new(1.0, GRID));
        }
        ky += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use std::io::Write as _;

    use super::*;
    use crate::Services;
    use crate::project::{
        VXS_FORMAT, VXS_VERSION, clean_display_name, file_stem, from_bytes, list_projects, load_from_path, new_project, sanitize_name, save_to_path,
        unique_project_path, write_atomic,
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A temporary directory of its own for a test's projects, removed with them when dropped.
    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("figcraft-project-{}-{stamp}-{n}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Services whose projects live in a folder of their own.
    struct DirServices(PathBuf);

    impl Services for DirServices {
        fn projects_dir(&self) -> Option<PathBuf> {
            Some(self.0.clone())
        }
    }

    /// A `.vxs` with a hand-written manifest at `version`.
    fn versioned(format: &str, version: u32) -> Vec<u8> {
        let manifest = serde_json::json!({"format": format, "version": version, "name": "x", "files": [], "assets": []});
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            zip.start_file("vxs.json", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(serde_json::to_vec(&manifest).unwrap().as_slice()).unwrap();
            zip.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn a_project_survives_a_round_trip() {
        let dir = Temp::new();
        let mut project = new_project("My app");
        let main = project.add_file(FileKind::Main, "main", 0.0, 0.0).unwrap();
        let ui = project.add_file(FileKind::Ui, "home", 120.0, -40.0).unwrap();
        assert_ne!(main, ui);
        project.set_visual(&ui, b"figcraft bytes".to_vec());
        let graph = crate::logic::LogicGraph {
            nodes: vec![crate::logic::LogicNode { id: 1, kind: crate::logic::NodeKind::OnReady, x: 0.0, y: 0.0, props: Default::default() }],
            links: vec![],
        };
        project.set_logic(&main, graph.clone());
        let path = dir.0.join("app.vxs");
        save_to_path(&path, &project).unwrap();
        let mut loaded = load_from_path(&path).unwrap();
        assert_eq!(loaded.name, "My app");
        assert_eq!(loaded.files.len(), 2);
        let lf = loaded.file(&ui).unwrap();
        assert_eq!(lf.visual.as_deref(), Some(&b"figcraft bytes"[..]));
        assert!((lf.x - 120.0).abs() < 0.001 && (lf.y + 40.0).abs() < 0.001);
        assert_eq!(loaded.file(&main).unwrap().logic, Some(graph));
        // Main is unique: a second one is refused.
        assert!(!loaded.can_add(FileKind::Main));
        assert!(loaded.add_file(FileKind::Main, "again", 0.0, 0.0).is_err());
        assert!(loaded.can_add(FileKind::Ui));
    }

    #[test]
    fn names_are_sanitized_and_unique_inside_a_project() {
        let mut project = new_project("x");
        project.add_file(FileKind::Ui, "home screen", 0.0, 0.0).unwrap();
        let second = project.add_file(FileKind::Ui, "home screen", 0.0, 0.0).unwrap();
        assert_eq!(project.file(&second).unwrap().name, "home_screen_2");
        assert_eq!(sanitize_name("  a b!c  "), "a_b_c");
        assert_eq!(sanitize_name("!!!"), "file");
        assert_eq!(file_stem("Mi app!"), "Mi_app");
        assert_eq!(file_stem("  "), "proyecto");
    }

    #[test]
    fn an_empty_name_falls_back_to_untitled() {
        assert_eq!(clean_display_name("   "), crate::i18n::tr("Untitled project"));
        assert_eq!(new_project("").name, crate::i18n::tr("Untitled project"));
    }

    #[test]
    fn a_new_project_path_never_overwrites() {
        let dir = Temp::new();
        let first = unique_project_path(&dir.0, "app");
        assert_eq!(first, dir.0.join("app.vxs"));
        save_to_path(&first, &new_project("app")).unwrap();
        let second = unique_project_path(&dir.0, "app");
        assert_eq!(second, dir.0.join("app_2.vxs"));
    }

    #[test]
    fn a_list_shows_projects_and_skips_junk() {
        let dir = Temp::new();
        std::fs::write(dir.0.join("junk.vxs"), b"not a zip").unwrap();
        std::fs::write(dir.0.join("notes.txt"), b"x").unwrap();
        save_to_path(&dir.0.join("alpha.vxs"), &new_project("Alpha")).unwrap();
        save_to_path(&dir.0.join("beta.vxs"), &new_project("Beta")).unwrap();
        let list = list_projects(&dir.0);
        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|s| s.name == "Alpha" && s.file_count == 0));
        assert!(list.iter().any(|s| s.name == "Beta"));
    }

    #[test]
    fn an_atomic_write_replaces_the_file() {
        let dir = Temp::new();
        let path = dir.0.join("x.vxs");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        // No staging file is left behind.
        let leftovers: Vec<String> = std::fs::read_dir(&dir.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn a_future_or_broken_project_is_refused() {
        assert!(from_bytes(&versioned(VXS_FORMAT, VXS_VERSION + 1)).is_err());
        assert!(from_bytes(&versioned(VXS_FORMAT, 0)).is_err());
        assert!(from_bytes(&versioned("other", 1)).is_err());
        assert!(from_bytes(b"not a zip").is_err());
    }

    #[test]
    fn a_project_flows_from_create_to_reopen() {
        let dir = Temp::new();
        let mut app = FigApp::new(figcraft_engine::Session::empty(), Box::new(DirServices(dir.0.clone())));
        app.ui.projects.new_name = "Flow".into();
        assert!(create_project(&mut app));
        let path = dir.0.join("Flow.vxs");
        assert!(path.exists());
        let open = app.ui.projects.open.as_ref().unwrap();
        assert_eq!(open.project.name, "Flow");
        assert_eq!(open.screen, Screen::Worldspace);

        // A UI file and a Main; a second Main is refused.
        app.ui.projects.add_name = "home".into();
        add_file(&mut app, FileKind::Ui);
        let ui_id = app.ui.projects.open.as_ref().unwrap().project.files[0].id.clone();
        add_file(&mut app, FileKind::Main);
        add_file(&mut app, FileKind::Main);
        assert_eq!(app.ui.projects.open.as_ref().unwrap().project.files.len(), 2);

        // The UI file's Workspace: its document opens, an edit saves into the `.vxs`.
        enter_workspace(&mut app, &ui_id);
        assert_eq!(app.ui.projects.open.as_ref().unwrap().screen, Screen::Workspace);
        assert!(app.session.doc().is_ok(), "the UI file's document is open");
        app.run("file.rename", json!({"name": "Renamed"}));
        assert!(app.session.docs.iter().any(|d| d.is_dirty()));
        save_now(&mut app).unwrap();
        assert!(!app.session.docs.iter().any(|d| d.is_dirty()), "the document is saved as of the file");

        // Leaving the Workspace closes its document; Home closes the project.
        leave_workspace(&mut app);
        assert_eq!(app.ui.projects.open.as_ref().unwrap().screen, Screen::Worldspace);
        assert!(app.session.docs.is_empty(), "the linked document closed");
        go_home(&mut app);
        assert!(app.ui.home && app.ui.projects.open.is_none());

        // Reopen: the file's bytes come back and open in the Workspace again.
        assert!(open_project(&mut app, &path));
        enter_workspace(&mut app, &ui_id);
        assert_eq!(app.session.doc().unwrap().name, "Renamed");
    }

    // ---- The Worldspace/Workspace screens, drawn headless through the real app. ----

    use crate::layers_drag_tests::Ui as Harness;
    use crate::live_tests::{flat, texts};
    use egui::{Event, Modifiers, PointerButton, Pos2};

    fn shapes(u: &mut Harness) -> Vec<egui::Shape> {
        flat(&u.frame_output(vec![]).shapes)
    }

    /// A unique, writable `.vxs` path for a test (`save_now` creates the folder it needs).
    fn test_vxs(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("figcraft-projects-test-{}-{}-{}.vxs", std::process::id(), name, NEXT.fetch_add(1, Ordering::Relaxed)))
    }

    /// An app with an open project on `screen`, holding one `kind` file at world (0, 0) — so its
    /// card sits at the canvas centre (the canvas is the window under the 56 pt header).
    fn open_project_ui(screen: Screen, kind: FileKind) -> Harness {
        let mut u = Harness::new(figcraft_engine::Session::empty());
        let mut project = new_project("Test");
        let id = project.add_file(kind, "file", 0.0, 0.0).unwrap();
        u.app.ui.home = false;
        u.app.ui.projects.open = Some(Open {
            path: test_vxs("ws"),
            project,
            screen,
            file_id: (screen == Screen::Workspace).then_some(id),
            doc: None,
            prev_uid: None,
            editor: Default::default(),
            editor_for: None,
            world_pan: egui::Vec2::ZERO,
            world_zoom: 1.0,
        });
        u
    }

    fn click(u: &mut Harness, p: Pos2) {
        for pressed in [true, false] {
            u.frame(vec![
                Event::PointerMoved(p),
                Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]);
        }
        u.frame(vec![]);
    }

    fn drag(u: &mut Harness, from: Pos2, to: Pos2) {
        u.frame(vec![Event::PointerMoved(from)]);
        u.frame(vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            u.frame(vec![Event::PointerMoved(Pos2::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t))]);
        }
        u.frame(vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        u.frame(vec![]);
    }

    /// The centre of the card's "<> Edit" action, whatever the UI language.
    fn edit_button_center(shapes: &[egui::Shape]) -> Pos2 {
        let (_, p, size) = texts(shapes).into_iter().find(|(t, _, _)| t.starts_with("<> ")).expect("the Edit action");
        p + size / 2.0
    }

    /// Bug 1: the Worldspace header — and its title — is drawn once, not twice (the doubled header
    /// used to repeat the panel and widget ids).
    #[test]
    fn the_worldspace_header_is_drawn_once() {
        let mut u = open_project_ui(Screen::Worldspace, FileKind::Ui);
        let s = shapes(&mut u);
        let n = texts(&s).iter().filter(|(t, _, _)| t == "Worldspace").count();
        assert_eq!(n, 1, "the header title must appear once (it used to be drawn twice), found {n}");
    }

    /// Bug 2: the Workspace's back arrow returns to the Worldspace, not Home.
    #[test]
    fn the_workspace_back_button_returns_to_the_worldspace() {
        let mut u = open_project_ui(Screen::Workspace, FileKind::Engine);
        u.frame(vec![]);
        // The back button sits at the top-left of the header.
        click(&mut u, Pos2::new(28.0, 28.0));
        let open = u.app.ui.projects.open.as_ref().unwrap();
        assert_eq!(open.screen, Screen::Worldspace, "back returns to the Worldspace");
        assert!(!u.app.ui.home, "and stays inside the project, not Home");
    }

    /// The UI Workspace header carries the main menu (hamburger) after the delete button: tapping
    /// it opens the editor's own menu — the same `ui.main_menu` the mobile top bar toggles.
    #[test]
    fn the_workspace_header_opens_the_main_menu() {
        let mut u = open_project_ui(Screen::Workspace, FileKind::Ui);
        u.frame(vec![]);
        // The hamburger sits at the header's right edge (32 pt wide, 6 pt from the edge).
        click(&mut u, Pos2::new(1440.0 - 22.0, 28.0));
        assert!(u.app.ui.main_menu, "the hamburger opens the main menu");
        // Tapping it again closes it.
        click(&mut u, Pos2::new(1440.0 - 22.0, 28.0));
        assert!(!u.app.ui.main_menu, "and again closes it");
    }

    /// Inside a project's UI Workspace, the Actions palette offers nothing that would leave the
    /// project or save to .figcraft — the same set the main menu drops (PROJECT_WS_HIDDEN).
    #[test]
    fn the_workspace_palette_hides_what_would_leave_or_save_the_project() {
        let mut u = open_project_ui(Screen::Workspace, FileKind::Ui);
        // The Workspace edits the file's document; that link is what makes it a project's UI
        // Workspace (in_project_workspace), so the palette drops the hidden commands.
        u.app.ui.projects.open.as_mut().unwrap().doc = Some(DocLink { uid: 1, file_id: "file".to_string(), saved_rev: 0 });
        let keys = |u: &Harness| -> Vec<String> {
            crate::menus::palette_sections(&u.app, "", crate::menus::PaletteTab::All).into_iter().flat_map(|(_, rows)| rows).map(|r| r.key).collect()
        };
        let rows = keys(&u);
        for hidden in
            ["command:file.new", "command:file.open", "command:file.save", "command:file.saveAs", "command:file.close", "command:file.duplicate"]
        {
            assert!(!rows.contains(&hidden.to_string()), "Actions must not offer {hidden} inside a project");
        }
        // The Worldspace (no document in front) offers them again.
        u.app.ui.projects.open.as_mut().unwrap().doc = None;
        let rows = keys(&u);
        assert!(rows.contains(&"command:file.save".to_string()), "the Worldspace offers Save");
        assert!(rows.contains(&"command:file.new".to_string()), "the Worldspace offers New");
    }

    /// Bug 4: tapping a card does not open it; only its "Editar" action does.
    #[test]
    fn only_editar_opens_a_card() {
        // Tapping the card body (its centre, away from "Editar") leaves the Worldspace untouched.
        let mut u = open_project_ui(Screen::Worldspace, FileKind::Ui);
        u.frame(vec![]);
        click(&mut u, Pos2::new(720.0, 478.0));
        assert_eq!(u.app.ui.projects.open.as_ref().unwrap().screen, Screen::Worldspace, "tapping the card body must not open it");

        // Tapping "Editar" opens the file's Workspace.
        let mut u = open_project_ui(Screen::Worldspace, FileKind::Ui);
        u.frame(vec![]);
        let edit = edit_button_center(&shapes(&mut u));
        click(&mut u, edit);
        assert_eq!(u.app.ui.projects.open.as_ref().unwrap().screen, Screen::Workspace, "Editar opens the file");
    }

    /// Bug 4: dragging a card moves it.
    #[test]
    fn dragging_a_card_moves_it() {
        let mut u = open_project_ui(Screen::Worldspace, FileKind::Ui);
        u.frame(vec![]);
        let before = u.app.ui.projects.open.as_ref().unwrap().project.files[0].x;
        drag(&mut u, Pos2::new(720.0, 478.0), Pos2::new(840.0, 478.0));
        let after = u.app.ui.projects.open.as_ref().unwrap().project.files[0].x;
        assert!(after > before + 50.0, "dragging the card moves it right (from {before} to {after})");
    }

    /// The long press on a card: an empty file goes at once, kept for the undo pill.
    #[test]
    fn a_long_press_on_an_empty_card_deletes_it() {
        let mut u = open_project_ui(Screen::Worldspace, FileKind::Ui);
        u.frame(vec![]);
        let card = Pos2::new(720.0, 478.0);
        u.button(card, true);
        // Held still past the long-press deadline (0.55 s is 33 frames at 60 fps).
        for _ in 0..40 {
            u.frame(vec![Event::PointerMoved(card)]);
        }
        u.button(card, false);
        u.frame(vec![]);
        let open = u.app.ui.projects.open.as_ref().unwrap();
        assert!(open.project.files.is_empty(), "the long press deleted the empty card");
        assert!(u.app.ui.projects.pending_undo.is_some(), "the deleted file waits for the undo pill");
    }

    /// A card with nodes asks Yes/No before it goes; "Yes" deletes it and the undo pill brings it
    /// (nodes and all) back.
    #[test]
    fn a_long_press_on_a_full_card_asks_then_yes_deletes_and_undo_restores() {
        let mut u = open_project_ui(Screen::Worldspace, FileKind::Main);
        let id = u.app.ui.projects.open.as_ref().unwrap().project.files[0].id.clone();
        // The Main file gets a node: it has content, so a delete must ask.
        let graph = crate::logic::LogicGraph {
            nodes: vec![crate::logic::LogicNode { id: 1, kind: crate::logic::NodeKind::OnReady, x: 0.0, y: 0.0, props: Default::default() }],
            links: vec![],
        };
        u.app.ui.projects.open.as_mut().unwrap().project.set_logic(&id, graph);
        u.frame(vec![]);
        let card = Pos2::new(720.0, 478.0);
        u.button(card, true);
        for _ in 0..40 {
            u.frame(vec![Event::PointerMoved(card)]);
        }
        u.button(card, false);
        u.frame(vec![]);
        assert_eq!(u.app.ui.projects.open.as_ref().unwrap().project.files.len(), 1, "the file waits for the answer");
        assert!(u.app.ui.projects.confirm_delete.is_some(), "the confirmation is up");
        // "Yes" deletes it.
        let yes = texts(&shapes(&mut u)).into_iter().find(|(t, _, _)| t == "Yes").map(|(_, p, size)| p + size / 2.0);
        click(&mut u, yes.expect("the Yes button"));
        assert!(u.app.ui.projects.open.as_ref().unwrap().project.files.is_empty(), "Yes deleted the file");
        assert!(u.app.ui.projects.pending_undo.is_some());
        // The undo pill brings it (and its node) back.
        let undo = texts(&shapes(&mut u)).into_iter().find(|(t, _, _)| t == "Undo").map(|(_, p, size)| p + size / 2.0);
        click(&mut u, undo.expect("the Undo pill"));
        let open = u.app.ui.projects.open.as_ref().unwrap();
        assert_eq!(open.project.files.len(), 1, "undo restored the file");
        assert!(open.project.files[0].logic.as_ref().is_some_and(|g| !g.nodes.is_empty()), "its nodes came back too");
        assert!(u.app.ui.projects.pending_undo.is_none(), "the pill is spent");
    }

    #[test]
    fn removing_a_file_and_restoring_it_brings_it_back() {
        let mut project = new_project("P");
        project.add_file(FileKind::Main, "main", 0.0, 0.0).unwrap();
        let ui = project.add_file(FileKind::Ui, "home", 10.0, 20.0).unwrap();
        project.set_visual(&ui, b"bytes".to_vec());
        let file = project.file(&ui).unwrap().clone();
        assert!(project.remove_file(&ui));
        assert!(project.file(&ui).is_none());
        project.restore_file(file);
        let back = project.file(&ui).unwrap();
        assert_eq!(back.name, "home");
        assert_eq!(back.visual.as_deref(), Some(&b"bytes"[..]));
        assert!((back.x - 10.0).abs() < 0.001 && (back.y - 20.0).abs() < 0.001);
    }

    #[test]
    fn restore_avoids_an_id_and_name_taken_in_the_meantime() {
        let mut project = new_project("P");
        project.add_file(FileKind::Main, "main", 0.0, 0.0).unwrap();
        let ui = project.add_file(FileKind::Ui, "home", 0.0, 0.0).unwrap();
        let removed = project.file(&ui).unwrap().clone();
        project.remove_file(&ui);
        // A fresh file reuses the freed id and name.
        let fresh = project.add_file(FileKind::Ui, "home", 0.0, 0.0).unwrap();
        assert_eq!(fresh, ui);
        // Restoring the removed file must not collide with it.
        project.restore_file(removed);
        assert_eq!(project.files.len(), 3);
        let mut ids: Vec<&str> = project.files.iter().map(|f| f.id.as_str()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "no id repeated");
        assert!(project.files.iter().any(|f| f.id != ui && f.name != "home"), "the restored file was renamed");
    }

    #[test]
    fn main_can_be_removed_and_added_again() {
        let mut project = new_project("P");
        let main = project.add_file(FileKind::Main, "main", 0.0, 0.0).unwrap();
        assert!(!project.can_add(FileKind::Main));
        assert!(project.remove_file(&main));
        assert!(project.can_add(FileKind::Main));
        assert!(project.add_file(FileKind::Main, "another main", 0.0, 0.0).is_ok());
    }

    #[test]
    fn a_file_with_nodes_or_design_has_content() {
        let mut project = new_project("P");
        let main = project.add_file(FileKind::Main, "m", 0.0, 0.0).unwrap();
        let ui = project.add_file(FileKind::Ui, "u", 0.0, 0.0).unwrap();
        assert!(!file_has_content(project.file(&main).unwrap()));
        assert!(!file_has_content(project.file(&ui).unwrap()));
        project.set_logic(
            &main,
            crate::logic::LogicGraph {
                nodes: vec![crate::logic::LogicNode { id: 1, kind: crate::logic::NodeKind::OnReady, x: 0.0, y: 0.0, props: Default::default() }],
                links: vec![],
            },
        );
        assert!(file_has_content(project.file(&main).unwrap()), "nodes are content");
        project.set_visual(&ui, vec![]); // an empty design is still nothing
        assert!(!file_has_content(project.file(&ui).unwrap()));
        project.set_visual(&ui, b"x".to_vec());
        assert!(file_has_content(project.file(&ui).unwrap()), "a design is content");
    }
}
