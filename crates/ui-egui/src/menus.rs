//! The main menu (from the engine's menu catalog), the canvas/layer context menu and the
//! Actions palette (⌘K / ⌘/).

use egui::{Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use figcraft_engine::catalog::{MENU, SEP};
use serde_json::json;

use crate::FigApp;
use crate::a11y;
use crate::i18n::{self, tr, tr_noop, trf, trn};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::toolbar::pretty_shortcut;

mod clipboard;
mod palette;
mod select_layer;
mod tree;

pub use clipboard::paste;
use clipboard::{figcraft_svg_export, text_layers_text};
use palette::palette;
#[cfg(test)]
pub(crate) use palette::{ActionRow, command_sections, palette_sections, recent_row, run_action};
pub use palette::{PaletteTab, set_palette, toggle_palette};
pub use select_layer::open_select_layer;
use select_layer::{SELECT_LAYER, select_layer_ask_id, select_layer_menu};
use tree::set_open;
pub(crate) use tree::{forget_tree, item, separator, submenu};

/// Commands the UI layer implements itself (dialogs and platform actions).
pub const UI_COMMANDS: &[&str] = &[
    "plugin.import",
    "file.open",
    "file.import",
    "file.placeImage",
    "file.save",
    "file.saveAs",
    "file.export",
    "file.exportSvg",
    "edit.copyAsText",
    "edit.copyAsCss",
    "edit.copyAsSvg",
    "edit.copyAsPng",
    "edit.copyLink",
];

/// Dev Mode (the Inspect tab) refuses command `id` from the menus, shortcuts, clipboard, the
/// Pages list, the layers panel, files dropped on the canvas and the Assets panel: it edits the
/// design ([`figcraft_engine::devinspect::dev_mode_allows`]). Says so when it does.
pub fn dev_mode_refuses(app: &mut FigApp, id: &str) -> bool {
    let refused = app.ui.right_tab == crate::RightTab::Inspect && !figcraft_engine::devinspect::dev_mode_allows(id);
    if refused {
        app.toast(tr("Developer Mode only inspects: switch to Design (Shift+D) to edit"));
    }
    refused
}

/// Remember an action run from the palette for its Recents (newest first, capped).
pub fn record_recent(app: &mut FigApp, key: &str) {
    let r = &mut app.session.prefs.recent_actions;
    if r.first().is_some_and(|f| f == key) {
        return;
    }
    r.retain(|k| k != key);
    r.insert(0, key.to_string());
    r.truncate(figcraft_engine::MAX_RECENT_ACTIONS);
}

/// Run a menu, shortcut or palette action by id: actions that need the UI (dialogs, panels, the
/// clipboard) are handled here, the rest go to the engine.
pub fn invoke(app: &mut FigApp, id: &str) {
    if dev_mode_refuses(app, id) {
        return;
    }
    match id {
        // Edit ▸ Delete (and the Delete binding) with an interaction open in the Prototype tab
        // removes that interaction, not the layer (#767).
        "edit.delete" if app.ui_context.clone().is_some_and(|ctx| crate::proto_panel::delete_selected_interaction(app, &ctx)) => {}
        // After a click in the Pages list, while the list is on screen and its file open, with no
        // layers selected, it deletes the current page (#859).
        "edit.delete" if crate::layers::pages_have_keyboard(app) && app.session.selection().is_empty() => {
            if let Ok(page) = app.session.page() {
                crate::layers::delete_page(app, page);
            }
        }
        // Otherwise the list gives up the keyboard: once Delete has taken layers selected since the
        // click (Select all, say), a second Delete must not take the page.
        "edit.delete" if app.ui.pages_focus.is_some() => {
            app.ui.pages_focus = None;
            app.run(id, json!({}));
        }
        "file.open" => app.open_dialog(),
        // From the keyboard or a menu, typing goes on in the new sticky.
        "board.nextSticky" => {
            app.run(id, json!({"edit": true}));
        }
        "help.checkForUpdates" | "app.checkForUpdates" => crate::updates_ui::check(app),
        "plugin.import" => crate::plugins_ui::import_dialog(app),
        "file.import" => app.import_dialog(false),
        "file.placeImage" => app.import_dialog(true),
        "file.save" => app.save(),
        "file.saveAs" => app.save_as_dialog(),
        "file.openRecent" => {
            app.ui.home = true;
            app.ui.home_view.section = crate::home::Section::Recents;
        }
        "file.saveVersion" => crate::versions::start_save(app),
        "branch.create" => crate::versions::start_branch(app),
        "file.export" | "file.exportSvg" => app.ui.export_preview = true,
        "file.exportFramesPdf" => export_frames_pdf(app),
        "edit.copyAsCss" => {
            let ids = app.session.selection();
            if let (Some(first), Ok(doc)) = (ids.first(), app.session.doc()) {
                let css = figcraft_engine::codegen::code_for(doc, *first, figcraft_engine::codegen::CodeLang::Css);
                app.clipboard_set_text(&css);
                app.toast(tr("Copied as CSS"));
            }
        }
        "edit.copyAsSvg" => {
            let ids = app.session.selection();
            if let Some(svg) = app.session.doc().ok().and_then(|d| figcraft_svg_export(d, &ids)) {
                app.clipboard_set_text(&svg);
                app.toast(tr("Copied as SVG"));
            }
        }
        "edit.copyAsPng" => {
            let ids = app.session.selection();
            if let Some((mut pix, profile)) =
                app.session.doc().ok().and_then(|d| Some((figcraft_engine::cmd::file::copy_png(d, &ids)?, d.color_profile)))
            {
                // Clipboard images are read as sRGB.
                figcraft_render::to_srgb(&mut pix, profile);
                let rgba = figcraft_render::to_rgba8(&pix);
                app.clipboard_set_png(pix.width(), pix.height(), &rgba);
                app.toast(tr("Copied as PNG"));
            }
        }
        "edit.copyAsText" => {
            let doc = app.session.doc().ok();
            let text: Vec<String> = app
                .session
                .selection()
                .iter()
                .filter_map(|i| doc.and_then(|d| d.node(*i)).and_then(|n| n.kind.text().map(|t| t.characters.clone())))
                .collect();
            app.clipboard_set_text(&text.join("\n"));
            app.toast(tr("Copied as text"));
        }
        "edit.copyLink" => {
            // Only a selected layer has a link, and the copy goes through the control-channel fence
            // (`clipboard_set_text`): a synthetic gesture never replaces the user's clipboard.
            if let Some(id) = app.session.selection().first() {
                app.clipboard_set_text(&format!("figcraft://node/{}", id.0));
                app.toast(tr("Link copied"));
            }
        }
        "edit.findReplace" => app.ui.find = Some((String::new(), String::new())),
        // The Actions palette invokes commands without parameters. These values are edited in
        // Preferences; sending an empty object would either fail or silently reset a preference.
        "pref.language" | "pref.userName" | "pref.publishServer" | "pref.nudge" => {
            app.run("app.preferences", json!({}));
        }
        // The file name in the left panel's header turns into its editor, the name selected.
        "file.rename" => {
            app.ui.left_tab = crate::LeftTab::File;
            app.ui.open_left_panel();
            app.ui.rename_file = true;
        }
        "text.link" => app.ui.menu_input = Some(crate::dialogs::MenuInput::Link(String::new())),
        "vector.offset" => app.ui.menu_input = Some(crate::dialogs::MenuInput::Offset(0.0)),
        "object.moveToPage" => app.ui.menu_input = Some(crate::dialogs::MenuInput::MoveToPage),
        "object.batchRename" => {
            let ids = app.session.selection();
            if !ids.is_empty() {
                crate::dialogs::open_batch_rename(app, &ids);
            }
        }
        "tool.set" => app.ui.tool_flyout = Some("move"),
        "page.select" => {
            app.ui.left_tab = crate::LeftTab::File;
            app.ui.open_left_panel();
            // The phone's Pages chip is the narrow list's own gate (Fase 2.1).
            if app.ui.narrow {
                app.ui.pages_narrow_open = true;
            } else {
                app.ui.pages_open = true;
            }
        }
        // From a menu the link is pasted into the Join dialog (`collab.join {link}` joins directly).
        "collab.join" => crate::live::open_join(app, ""),
        // So is the server address for publishing (it carries the server key).
        "collab.publish" => crate::live::open_publish(app),
        "edit.copyProperties" => {
            if app.run(id, json!({})).is_some() {
                app.toast(tr("Properties copied"));
            }
        }
        "edit.copy" | "edit.cut" => {
            let ids = app.session.selection();
            // For other apps: text layers' text, other layers as SVG; taken before a cut removes them.
            let doc = app.session.doc().ok();
            let mirror = doc.and_then(|d| text_layers_text(d, &ids).or_else(|| figcraft_svg_export(d, &ids)));
            app.run(id, json!({}));
            // Mirror to the system clipboard (text or SVG, else a marker) and remember it, so a
            // later paste knows whether the clipboard still holds our layers. Control-channel
            // gestures keep the engine's copy but never replace the user's clipboard; `run` then
            // invalidates the old mirror because it no longer describes the engine clipboard.
            if !app.control_synthetic {
                let text = mirror.unwrap_or_else(|| format!("figcraft://clipboard/{}", ids.len()));
                app.clipboard_set_text(&text);
                app.ui.last_copy = Some(text);
                app.ui.last_copy_generation = app.session.clipboard.layers_generation;
            }
        }
        "edit.paste" => paste(app, None, None),
        "file.close" if app.session.ds().is_ok_and(|d| d.is_dirty() && d.branch_of.is_none()) => {
            crate::windows::ask_close_tab(app, app.session.active);
        }
        _ => {
            app.run(id, json!({}));
        }
    }
}

/// Every visible top-level frame of the page as one PDF page each, through a save dialog.
fn export_frames_pdf(app: &mut FigApp) {
    let name = app.session.doc().map(|d| d.name.clone()).unwrap_or_else(|_| "Untitled".into());
    if app.services.downloads() {
        let file = format!("{name}.pdf");
        if let Some(r) = app.run("file.exportFramesPdf", json!({}))
            && app.download(&file, &r)
        {
            app.toast(trf("Exported {name}", &[("name", &file)]));
        }
        return;
    }
    app.pick_save(tr("Export"), &format!("{name}.pdf"), &["pdf"], |app, p| {
        if app.run("file.exportFramesPdf", json!({"path": p.to_string_lossy()})).is_some() {
            app.toast(trf("Exported {name}", &[("name", &p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())]));
        }
    });
}

/// Whether a menu id is available (registered in the engine or handled by the UI).
pub fn available(id: &str) -> bool {
    !id.is_empty() && (figcraft_engine::find_command(id).is_some() || UI_COMMANDS.contains(&id))
}

/// File-menu commands hidden inside a project's UI Workspace: they open, close, save or duplicate
/// standalone files, reach version history, branches or the server, or rename the document — any of
/// which would take the user out of the project, which saves itself. Import, Place image, Export
/// and Color profile stay, as do the editing, view, object and Preferences menus.
const PROJECT_WS_HIDDEN: &[&str] = &[
    "file.new",
    "file.newBoard",
    "file.newFromTemplate",
    "window.new",
    "file.open",
    "file.openRecent",
    "file.close",
    "file.save",
    "file.saveAs",
    "file.saveVersion",
    "file.versionHistory",
    "branch.create",
    "collab.join",
    "collab.publish",
    "file.duplicate",
    "file.rename",
    "file.revert",
];

/// Whether the editor is showing a project's UI Workspace (a UI file open with its document), where
/// the main menu drops [`PROJECT_WS_HIDDEN`] and the Home row.
fn in_project_workspace(app: &FigApp) -> bool {
    app.ui.projects.open.as_ref().is_some_and(|o| o.screen == crate::projects::Screen::Workspace && o.doc.is_some())
}

/// The main menu overlay's remembers: which section is selected, the sub-levels folded shut and
/// the search text (egui data, for the open episode; dropped when the menu closes).
fn main_menu_section_key() -> Id {
    Id::unique("main_menu_section")
}
fn main_menu_group_key() -> Id {
    Id::unique("main_menu_group")
}
/// The search field's text key: the field writes it as it is typed, and the tests set it directly.
pub(crate) fn main_menu_search_key() -> Id {
    Id::unique("main_menu_search")
}

/// The main menu's search text, as typed in the field at the top.
fn main_menu_query(ctx: &egui::Context) -> String {
    ctx.data(|d| d.get_temp::<String>(main_menu_search_key())).unwrap_or_default()
}

/// The main menu's glass: the dark blue (#0B1426) at 85 % opacity, on both themes — the overlay is
/// dark in the light theme too, so its ink is the light menu ink (`t.menu_text`).
fn glass() -> Color32 {
    Color32::from_rgba_unmultiplied(0x0B, 0x14, 0x26, 216)
}

/// Whether sub-level `full` shows its options: the state the user last toggled it to, or
/// `default_open`. The Preferences groups start open (they are the section's substance); the
/// other sections' sub-levels start folded, so a label that lives in two places — "Flatten" in
/// Object and in Boolean groups — is never seen twice at once.
fn group_open(ui: &Ui, full: &str, default_open: bool) -> bool {
    ui.data(|d| d.get_temp::<Vec<(String, bool)>>(main_menu_group_key()))
        .and_then(|v| v.into_iter().find(|(f, _)| f == full).map(|(_, o)| o))
        .unwrap_or(default_open)
}

fn toggle_group(ui: &Ui, full: &str, default_open: bool) {
    let now = group_open(ui, full, default_open);
    ui.data_mut(|d| {
        let mut v = d.get_temp::<Vec<(String, bool)>>(main_menu_group_key()).unwrap_or_default();
        match v.iter().position(|(f, _)| f == full) {
            Some(at) => v[at].1 = !now,
            None => v.push((full.to_string(), !now)),
        }
        d.insert_temp(main_menu_group_key(), v);
    });
}

/// The catalog gives both flattens the same label ("Flatten"); the menu names the boolean one by
/// its group so the two rows never read as duplicates.
fn distinct_label(id: &str, label: &str) -> String {
    if id == "bool.flatten" { format!("{label} ({})", tr("Boolean groups")) } else { label.to_string() }
}

/// A sub-level's header inside the right pane: its label and a chevron (up while the options show,
/// right while folded). Returns whether it was clicked (the caller toggles it).
fn group_header(ui: &mut Ui, label: &str, open: bool, t: &Tokens) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(7), Color32::from_white_alpha(10));
    }
    a11y::menu_item(&resp, label, "", None);
    a11y::own_focus(&resp);
    ui.painter().text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, label, semibold(12.0), Color32::from_white_alpha(210));
    icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(r.max.x - 16.0, r.center().y), vec2(12.0, 12.0)),
        if open { Icon::ChevronUp } else { Icon::ChevronRight },
        t.menu_dim,
    );
    resp.clicked()
}

/// A command's card in the right pane: a rounded dark tile with its icon and label (no keyboard
/// shortcuts), and a check mark when it is a toggle that is on. Returns whether it was clicked.
fn menu_card(ui: &mut Ui, label: &str, icon: Icon, enabled: bool, checked: Option<bool>, t: &Tokens) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let hovered = enabled && resp.hovered();
    ui.painter().rect_filled(r, CornerRadius::same(9), Color32::from_white_alpha(if hovered { 26 } else { 12 }));
    let ink = if enabled { t.menu_text } else { Color32::from_white_alpha(110) };
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 22.0, r.center().y), vec2(16.0, 16.0)), icon, ink);
    ui.painter().text(pos2(r.min.x + 42.0, r.center().y), Align2::LEFT_CENTER, label, regular(13.0), ink);
    if checked == Some(true) {
        icons::paint(ui.painter(), Rect::from_center_size(pos2(r.max.x - 20.0, r.center().y), vec2(13.0, 13.0)), Icon::Check, ink);
    }
    a11y::menu_item(&resp, label, "", checked);
    a11y::own_focus(&resp);
    if !enabled {
        a11y::disabled(&resp);
    }
    resp.clicked() && enabled
}

/// A choice's card in the right pane (a radio option, e.g. Theme): the disc at the left, then the
/// label. Returns whether it was clicked.
fn menu_choice(ui: &mut Ui, label: &str, enabled: bool, on: bool, t: &Tokens) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let hovered = enabled && resp.hovered();
    ui.painter().rect_filled(r, CornerRadius::same(9), Color32::from_white_alpha(if hovered { 26 } else { 12 }));
    let ink = if enabled { t.menu_text } else { Color32::from_white_alpha(110) };
    let c = pos2(r.min.x + 22.0, r.center().y);
    ui.painter().circle_stroke(c, 7.0, Stroke::new(1.5, ink));
    if on {
        ui.painter().circle_filled(c, 3.5, ink);
    }
    ui.painter().text(pos2(r.min.x + 42.0, r.center().y), Align2::LEFT_CENTER, label, regular(13.0), ink);
    a11y::menu_item(&resp, label, "", Some(on));
    a11y::own_focus(&resp);
    if !enabled {
        a11y::disabled(&resp);
    }
    resp.clicked() && enabled
}

/// Whether theme command `id` is the current choice (the Theme group's radio).
fn theme_choice(session: &figcraft_engine::Session, id: &str) -> Option<bool> {
    let cur = session.prefs.theme.as_str();
    match id {
        "view.themeLight" => Some(cur == "light"),
        "view.themeDark" => Some(cur == "dark"),
        "view.themeSystem" => Some(cur == "system"),
        _ => None,
    }
}

/// The icon a command's card shows: by command where it has its own, else by its command family,
/// so every option has one. All drawn in `icons.rs`.
fn menu_icon(id: &str) -> Icon {
    match id {
        "file.new" | "window.new" => Icon::PenNib,
        "file.newBoard" => Icon::Board,
        "file.newFromTemplate" => Icon::Templates,
        "file.open" | "file.openRecent" | "libraries.open" => Icon::Page,
        "file.save" | "file.saveAs" => Icon::Page,
        "file.saveVersion" | "file.versionHistory" => Icon::Clock,
        "file.duplicate" | "edit.duplicate" => Icon::Plus,
        "file.rename" | "object.rename" | "object.batchRename" => Icon::Text,
        "edit.undo" => Icon::Undo,
        "edit.redo" => Icon::Redo,
        "edit.cut" => Icon::Cut,
        "edit.copy" | "edit.copyProperties" | "edit.copyAsText" | "edit.copyAsCss" | "edit.copyAsSvg" | "edit.copyAsPng" => Icon::Page,
        "edit.paste" | "edit.pasteOver" | "edit.pasteReplace" | "edit.pasteProperties" => Icon::Page,
        "edit.delete" => Icon::Trash,
        "edit.copyLink" => Icon::Link,
        "view.themeLight" => Icon::Sun,
        "view.themeDark" => Icon::Moon,
        "view.themeSystem" => Icon::Adjust,
        "object.toggleVisible" | "object.hideOthers" => Icon::Eye,
        "object.toggleLock" => Icon::Lock,
        "object.mask" | "object.releaseMask" => Icon::Mask,
        "object.flipH" => Icon::FlipH,
        "object.flipV" => Icon::FlipV,
        "object.rotate180" | "object.rotateLeft" | "object.rotateRight" => Icon::Rotate,
        "object.group" => Icon::Group,
        "object.frameSelection" | "object.removeFrame" | "object.wrapInSection" => Icon::Frame,
        "object.ungroup" => Icon::Group,
        "object.rasterize" | "image.crop" => Icon::Image,
        "component.create" | "component.createMultiple" => Icon::Component,
        "component.combineVariants" => Icon::ComponentSet,
        "component.detach" => Icon::Detach,
        "component.goToMain" => Icon::Component,
        "layout.add" | "layout.suggest" => Icon::AutoLayout,
        "layout.remove" => Icon::LayoutH,
        "arrange.front" => Icon::AlignTop,
        "arrange.back" => Icon::AlignBottom,
        "arrange.forward" | "arrange.backward" => Icon::Swap,
        "align.left" => Icon::AlignLeft,
        "align.hcenter" => Icon::AlignHCenter,
        "align.right" => Icon::AlignRight,
        "align.top" => Icon::AlignTop,
        "align.vcenter" => Icon::AlignVCenter,
        "align.bottom" => Icon::AlignBottom,
        "distribute.horizontal" => Icon::DistributeH,
        "distribute.vertical" => Icon::DistributeV,
        "vector.join" => Icon::Union,
        "vector.simplify" => Icon::Bend,
        "vector.offset" => Icon::CornerRadius,
        "vector.outlineStroke" => Icon::StrokeIcon,
        "vector.flatten" => Icon::Vector,
        "bool.union" => Icon::Union,
        "bool.subtract" => Icon::Subtract,
        "bool.intersect" => Icon::Intersect,
        "bool.exclude" => Icon::Exclude,
        "text.bold" | "text.italic" | "text.underline" | "text.strikethrough" => Icon::Text,
        "text.alignLeft" => Icon::TextAlignLeft,
        "text.alignCenter" => Icon::TextAlignCenter,
        "text.alignRight" => Icon::TextAlignRight,
        "text.alignJustify" => Icon::TextAlignJustify,
        "text.sizeUp" | "text.weightUp" | "text.lineHeightUp" | "text.trackingUp" => Icon::Plus,
        "text.sizeDown" | "text.weightDown" | "text.lineHeightDown" | "text.trackingDown" => Icon::Minus,
        "text.bulletList" | "text.numberList" => Icon::ViewList,
        "text.link" => Icon::Link,
        "help.gettingStarted" | "help.shortcuts" | "help.page" | "help.about" => Icon::Help,
        "plugins.runLast" | "plugins.manage" | "plugin.import" => Icon::Slot,
        "app.preferences" | "pref.nudge" => Icon::Adjust,
        "pref.keepTool" => Icon::Move,
        "pref.highlightHover" => Icon::Eye,
        "pref.renameDuplicates" => Icon::Text,
        "pref.showDimensions" => Icon::Measure,
        "pref.numberKeysOpacity" => Icon::Opacity,
        "view.snapGeometry" | "view.snapObjects" | "view.snapPixel" => Icon::Grid,
        _ => match id.split('.').next().unwrap_or("") {
            "file" => Icon::Page,
            "edit" | "select" => Icon::Pen,
            "view" => Icon::Eye,
            "object" => Icon::Rectangle,
            "text" => Icon::Text,
            "arrange" | "align" | "distribute" => Icon::AlignLeft,
            "vector" | "bool" => Icon::Vector,
            "component" => Icon::Component,
            "layout" => Icon::AutoLayout,
            "libraries" | "library" => Icon::Library,
            "plugin" | "plugins" => Icon::Slot,
            "pref" | "app" => Icon::Adjust,
            "help" => Icon::Help,
            _ => Icon::Dots,
        },
    }
}

/// The Preferences section's groups: the catalog's options under headings that say what they do,
/// plus the Theme choice the design puts here. Every Preferences option appears (the remainder of
/// the section follows as cards).
const PREF_GROUPS: &[(&str, &[&str])] = &[
    ("Theme", &["view.themeLight", "view.themeDark", "view.themeSystem"]),
    ("Snap", &["view.snapGeometry", "view.snapObjects", "view.snapPixel"]),
    ("Editing", &["pref.keepTool", "pref.highlightHover", "pref.renameDuplicates", "pref.showDimensions", "pref.numberKeysOpacity"]),
];

/// A dim section label inside the glass panel, above the control it names.
fn pref_label(ui: &mut Ui, t: &Tokens, label: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    ui.painter().text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, label, semibold(11.0), t.menu_dim);
}

/// File ▸ Open recent, inline: the recent files (greyed when gone) and Clear recent as cards
/// under the "Open recent" header. Returns whether one ran (and opens it).
fn open_recent_inline(app: &mut FigApp, ui: &mut Ui, t: &Tokens) -> bool {
    let recents: Vec<String> = crate::home_recents::listed(&app.session.prefs.recent_files).cloned().collect();
    let mut params = None;
    for p in &recents {
        let path = std::path::Path::new(p);
        let name = path.file_name().map_or_else(|| p.clone(), |f| f.to_string_lossy().into_owned());
        let exists = path.exists();
        if menu_card(ui, &name, Icon::Clock, exists, None, t) && exists {
            params = Some(json!({"path": p}));
        }
    }
    if menu_card(ui, tr("Clear recent"), Icon::Trash, !recents.is_empty(), None, t) && !recents.is_empty() {
        params = Some(json!({"clear": true}));
    }
    let Some(params) = params else { return false };
    // Through the user path, so an import report shows; `file.openRecent` also drops a file that is gone.
    if app.run_user("file.openRecent", params).is_some_and(|r| r.get("index").is_some()) {
        app.ui.home = false;
    }
    true
}

/// The Preferences section is the whole old dialog, inside the panel: the Theme, Snap and Editing
/// groups, the toggles the dialog had beyond the menu's own, then the fields and controls — your
/// name, the sharing server, the nudge amounts, the interface size, the language — and the board
/// grid as its own sub-section. Every change is saved as it happens: Android can be killed without
/// a clean exit. Not offered: "Start on the Home screen" (Android always opens on Home) and "Open
/// invite links" (Windows only). The old "Preferences…" row goes away with this section — nothing
/// the dialog had is missing. A preference change never closes the panel: the user stays to keep
/// choosing.
fn preferences_section(app: &mut FigApp, ui: &mut Ui, t: &Tokens) -> bool {
    // The panel is dark glass in both themes: egui's widgets read their ink from the visuals.
    ui.visuals_mut().override_text_color = Some(t.menu_text);
    let mut clicked: Option<&'static str> = None;
    for (g, ids) in PREF_GROUPS {
        let full = format!("Preferences/{g}");
        // The Preferences groups start open: they are the section's substance.
        let open = group_open(ui, &full, true);
        // The group names, written out so the i18n catalog test sees the keys used as literals.
        let glabel = match *g {
            "Theme" => tr("Theme"),
            "Snap" => tr("Snap"),
            _ => tr("Editing"),
        };
        if group_header(ui, glabel, open, t) {
            toggle_group(ui, &full, true);
        }
        if !open {
            continue;
        }
        for id in *ids {
            let Some(m) = MENU.iter().find(|m| m.id == *id) else { continue };
            let enabled = available(id);
            let label = i18n::menu_item(m.id, m.label);
            let res = if *g == "Theme" {
                menu_choice(ui, &label, enabled, theme_choice(&app.session, id) == Some(true), t)
            } else {
                menu_card(ui, &label, menu_icon(id), enabled, figcraft_engine::cmd::view::checked(&app.session, id), t)
            };
            if res {
                clicked = Some(id);
            }
        }
        ui.add_space(4.0);
    }
    if let Some(id) = clicked {
        invoke(app, id);
        app.services.save_prefs(&app.session.prefs);
    }
    // The dialog's toggles that are not menu items of their own.
    let mut toggles: Vec<(&str, &str)> = vec![("pref.scrollWheelZoom", tr("Scroll wheel zoom")), ("pref.reduceMotion", tr("Reduce motion"))];
    if !cfg!(target_arch = "wasm32") {
        toggles.push(("pref.autoSave", tr("Save files automatically")));
    }
    for (id, label) in toggles {
        if menu_card(ui, label, menu_icon(id), available(id), figcraft_engine::cmd::view::checked(&app.session, id), t) {
            invoke(app, id);
            app.services.save_prefs(&app.session.prefs);
        }
    }
    ui.add_space(6.0);
    // Your name, shown as the live dialogs show it; the field saves as it is committed.
    pref_label(ui, t, tr("Your name"));
    crate::live::name_field(app, ui, Id::unique("pref_panel_name"), ui.available_width());
    ui.add_space(6.0);
    // Where Share ▸ Online keeps files and join codes are asked for; no key here (they are text).
    pref_label(ui, t, tr("Server for online sharing"));
    if let Some(url) = crate::widgets::text_field_named(
        ui,
        Id::unique("pref_panel_server"),
        &app.session.prefs.publish_server,
        ui.available_width(),
        tr("Server for online sharing"),
    ) {
        app.run("pref.publishServer", json!({"url": url}));
        app.services.save_prefs(&app.session.prefs);
    }
    let usual = app.session.prefs.publish_server == figcraft_engine::live::DEFAULT_SERVER;
    ui.horizontal(|ui| {
        if crate::widgets::button(ui, tr("Reset"), false, !usual).on_hover_text(tr("Back to the FigCraft server")).clicked() {
            app.run("pref.publishServer", json!({}));
            app.services.save_prefs(&app.session.prefs);
        }
    });
    if app.session.prefs.publish_server.is_empty() {
        ui.label(tr("Online sharing is off: files are shared on the local network only."));
    }
    ui.add_space(6.0);
    // The nudge amounts, as the dialog's two fields.
    pref_label(ui, t, tr("Nudge amount"));
    let mut small = app.session.prefs.nudge_small;
    let mut big = app.session.prefs.nudge_big;
    ui.horizontal(|ui| {
        let a = ui.add(egui::DragValue::new(&mut small).range(0.1..=100.0));
        let b = ui.add(egui::DragValue::new(&mut big).range(1.0..=1000.0));
        if a.changed() || b.changed() {
            app.run("pref.nudge", json!({"small": small, "big": big}));
            app.services.save_prefs(&app.session.prefs);
        }
    });
    ui.add_space(6.0);
    // The interface size, and the language.
    crate::dialogs::interface_size(app, ui, app.session.prefs.ui_scale);
    ui.add_space(6.0);
    pref_label(ui, t, tr("Language"));
    let mut pick: Option<&str> = None;
    {
        let langs = || {
            [("system", tr("System"))].into_iter().chain(i18n::languages().iter().filter(|l| crate::cjk::can_show(l.code)).map(|l| (l.code, l.name)))
        };
        let on = |code: &str| app.session.prefs.language.eq_ignore_ascii_case(code);
        let selected = langs().find(|(code, _)| on(code)).map_or(tr("System"), |(_, name)| name);
        let resp = crate::widgets::dropdown(ui, selected, ui.available_width(), None);
        crate::right::menu_popup(&resp).show(|ui| {
            for (code, name) in langs() {
                if crate::right::menu_check(ui, on(code), name, "") {
                    pick = Some(code);
                    ui.close();
                }
            }
        });
    }
    if let Some(code) = pick {
        app.run("pref.language", json!({"language": code}));
        app.services.save_prefs(&app.session.prefs);
        ui.ctx().request_repaint();
    }
    ui.add_space(6.0);
    // The board grid, as its own sub-section (the board bar's own settings, header included).
    crate::canvas::board_bar::grid_settings(app, ui);
    // The catalog's remaining Preferences items: none left — "Preferences…" and "Nudge amount…"
    // are the whole dialog above, inline. The loop stays for whatever a later catalog adds.
    for m in MENU.iter().filter(|m| m.menu == "Preferences" && m.label != SEP && m.id != "app.preferences" && m.id != "pref.nudge") {
        if PREF_GROUPS.iter().any(|(_, ids)| ids.contains(&m.id)) {
            continue;
        }
        let label = i18n::menu_item(m.id, m.label);
        if menu_card(ui, &label, menu_icon(m.id), available(m.id), None, t) {
            invoke(app, m.id);
            app.services.save_prefs(&app.session.prefs);
        }
    }
    false
}

/// The search results: every catalog option whose label contains `query` (already lowercase),
/// across all sections, as cards. Returns true when one ran.
fn menu_search(app: &mut FigApp, ui: &mut Ui, query: &str, t: &Tokens) -> bool {
    let mut clicked: Option<&'static str> = None;
    let mut hits = 0;
    for m in MENU.iter() {
        if m.label == SEP || m.menu == "Tools" || m.id == "help.shortcuts" {
            continue;
        }
        if in_project_workspace(app) && PROJECT_WS_HIDDEN.contains(&m.id) {
            continue;
        }
        let label = i18n::menu_item(m.id, m.label);
        if !label.to_lowercase().contains(query) {
            continue;
        }
        hits += 1;
        if hits > 80 {
            break;
        }
        let enabled = available(m.id) && !(m.id == "window.new" && ui.ctx().embed_viewports());
        let checked = figcraft_engine::cmd::view::checked(&app.session, m.id);
        if menu_card(ui, &distinct_label(m.id, &label), menu_icon(m.id), enabled, checked, t) {
            clicked = Some(m.id);
        }
    }
    if hits == 0 {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        ui.painter().text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, tr("No results"), regular(13.0), t.menu_dim);
    }
    if let Some(id) = clicked {
        invoke(app, id);
        return true;
    }
    false
}

/// The main menu's right pane: the selected `section`'s options as cards (its sub-levels — "View/
/// Theme", "Edit/Copy as", … — grouped under their header, and the search field's results when it
/// holds text). No floating submenus. Returns true when a command ran.
fn menu_section(app: &mut FigApp, ui: &mut Ui, section: &str, t: &Tokens) -> bool {
    let query = main_menu_query(ui.ctx()).trim().to_lowercase();
    if !query.is_empty() {
        return menu_search(app, ui, &query, t);
    }
    if section == "Preferences" {
        return preferences_section(app, ui, t);
    }
    // The installed plugins head the Plugins menu.
    if section == "Plugins" && crate::plugins_ui::menu(app, ui, t) {
        return true;
    }
    let mut clicked: Option<&'static str> = None;
    let mut shown: Vec<String> = Vec::new();
    for m in MENU.iter() {
        if m.menu == section {
            if m.label == SEP {
                continue;
            }
            // "Keyboard shortcuts" is out of the menus (the polish takes the shortcut UI out).
            if m.id == "help.shortcuts" {
                continue;
            }
            // Inside a project's UI Workspace the file/window/collab commands that would leave the
            // project are not offered (it saves itself).
            if in_project_workspace(app) && PROJECT_WS_HIDDEN.contains(&m.id) {
                continue;
            }
            let label = i18n::menu_item(m.id, m.label);
            if m.id == "file.openRecent" {
                let full = format!("{section}/@recent");
                let open = group_open(ui, &full, false);
                if group_header(ui, &label, open, t) {
                    toggle_group(ui, &full, false);
                }
                if open && open_recent_inline(app, ui, t) {
                    return true;
                }
                continue;
            }
            let enabled = available(m.id) && !(m.id == "window.new" && ui.ctx().embed_viewports());
            let checked = figcraft_engine::cmd::view::checked(&app.session, m.id);
            if menu_card(ui, &label, menu_icon(m.id), enabled, checked, t) {
                clicked = Some(m.id);
            }
        } else if let Some(rest) = m.menu.strip_prefix(section).and_then(|r| r.strip_prefix('/')) {
            let sub = rest.split('/').next().unwrap_or(rest).to_string();
            if shown.contains(&sub) {
                continue;
            }
            shown.push(sub.clone());
            // Theme lives only in Preferences now, not under View.
            if sub == "Theme" {
                continue;
            }
            let full = format!("{section}/{sub}");
            let open = group_open(ui, &full, false);
            if group_header(ui, tr(&sub), open, t) {
                toggle_group(ui, &full, false);
            }
            if !open {
                continue;
            }
            for sm in MENU.iter().filter(|x| x.menu == full) {
                if sm.label == SEP {
                    continue;
                }
                if in_project_workspace(app) && PROJECT_WS_HIDDEN.contains(&sm.id) {
                    continue;
                }
                let enabled = available(sm.id) && !(sm.id == "window.new" && ui.ctx().embed_viewports());
                let label = distinct_label(sm.id, &i18n::menu_item(sm.id, sm.label));
                if menu_card(ui, &label, menu_icon(sm.id), enabled, figcraft_engine::cmd::view::checked(&app.session, sm.id), t) {
                    clicked = Some(sm.id);
                }
            }
        }
    }
    if let Some(id) = clicked {
        invoke(app, id);
        return true;
    }
    false
}

/// Open the main menu at top-level menu `top` (control channel).
pub fn open_main_menu(ctx: &egui::Context, top: &str) {
    set_open(ctx, main_menu_id(), "", Some(top));
}

/// The context menu's area (and menu tree).
fn ctx_menu_id() -> Id {
    Id::unique("ctx_menu")
}

/// The main menu's area.
pub fn main_menu_id() -> Id {
    Id::unique("main_menu")
}

/// When the current main-menu episode opened (egui time), for the opening-frame grace below.
fn menu_opened_at_id() -> Id {
    Id::unique("main_menu_opened_at")
}

/// Whether `p` is over a menu (any foreground area).
fn over_menu_at(ctx: &egui::Context, p: egui::Pos2) -> bool {
    ctx.layer_id_at(p).is_some_and(|l| l.order == egui::Order::Foreground)
}

/// Whether a release closed the menu: a TAP outside every menu panel and the parent area.
///
/// This waits for the release. Closing on the press hit an Android touch race: the press that
/// opened a submenu could be followed by a frame without an interact position, which counted
/// as "outside" and closed the whole menu before the row ever ran.
/// The release must be a click: egui only calls a release a click when it lands near where the
/// gesture pressed, soon enough. A swipe, a pan or a scroll fling that happens to lift off
/// outside the menu is none of those — it must never count as "tapping outside"; only a tap
/// dismisses.
fn released_outside(ctx: &egui::Context, parent: egui::Rect) -> bool {
    // Take the position out before asking the context anything else: `ctx.input` holds the
    // context's write lock while its closure runs, and `over_menu_at` -> `layer_id_at` locks it
    // again. egui's own docs warn that calling into `ctx` from an `input` closure deadlocks.
    // On Android the release of a tap outside the main panel (on a submenu, or on the canvas to
    // dismiss) hit exactly that, froze the UI for 10 s and aborted the process.
    let (released, tapped) = ctx
        .input(|i| (i.pointer.any_released().then(|| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos())).flatten(), i.pointer.any_click()));
    released.is_some_and(|p| tapped && !parent.contains(p) && !over_menu_at(ctx, p))
}

const TOP_MENUS: &[&str] = &[
    tr_noop("File"),
    tr_noop("Edit"),
    tr_noop("View"),
    tr_noop("Object"),
    tr_noop("Text"),
    tr_noop("Arrange"),
    tr_noop("Vector"),
    tr_noop("Plugins"),
    tr_noop("Preferences"),
    tr_noop("Libraries"),
    tr_noop("Help"),
];

/// Draw the main and context menu trees: forget closed/stale submenu state, apply
/// control-channel Select-layer open/close, close on outside click or Escape, then draw the
/// colour picker and palette popups.
pub fn popups(app: &mut FigApp, ctx: &egui::Context) {
    let t = Tokens::get(ctx);
    // A closed menu forgets its open submenus (and a context menu opened somewhere else starts
    // afresh), so neither reopens with a stale submenu showing.
    if !app.ui.main_menu {
        forget_tree(ctx, main_menu_id());
    }
    let ctx_at = app.ui.context_menu.as_ref().map(|(p, _)| *p);
    let ctx_seen = Id::unique("ctx_menu_at");
    if ctx.data(|d| d.get_temp::<Option<egui::Pos2>>(ctx_seen)) != Some(ctx_at) {
        ctx.data_mut(|d| d.insert_temp(ctx_seen, ctx_at));
        forget_tree(ctx, ctx_menu_id());
        // A context menu opened by a long press still has the finger down; one opened by a
        // right-click opens on the release itself. In both cases the release that ends the
        // gesture is not a click outside, so it must not close the menu.
        app.ui.context_menu_ignore_release = ctx_at.is_some() && ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
    }
    // Select layer opened or closed from the control channel.
    if let Some(open) = ctx.data_mut(|d| d.remove_temp::<bool>(select_layer_ask_id())) {
        set_open(ctx, ctx_menu_id(), "", open.then_some(SELECT_LAYER));
    }
    // Main menu.
    //
    // Opening grace for touch (Phase 4c Bug B): the tap that opens the menu RELEASES on the
    // opening frame — `clicked()` fires on release, and a host may deliver press+release batched
    // in one frame (an on-demand render loop drains both commands together). `released_outside`
    // would then count that very release as "outside the menu" (the logo button sits above the
    // panel) and close the menu before it is ever seen. Remember when the episode opened and
    // ignore outside-releases in the OPENING FRAME only; every later release closes normally.
    // One-shot open/close logging: field diagnostics for the small-screen menu reports
    // (transitions only, never per-frame).
    let menu_now = ctx.input(|i| i.time);
    let menu_opened_at: Option<f64> = ctx.data(|d| d.get_temp(menu_opened_at_id()));
    if app.ui.main_menu && menu_opened_at.is_none() {
        ctx.data_mut(|d| d.insert_temp(menu_opened_at_id(), menu_now));
        log::info!("voidx main menu: opened at t={menu_now}, screen {:?}", ctx.content_rect());
    } else if !app.ui.main_menu && menu_opened_at.is_some() {
        ctx.data_mut(|d| d.remove_temp::<f64>(menu_opened_at_id()));
        log::info!("voidx main menu: closed at t={menu_now}");
    }
    if app.ui.main_menu {
        let mut close = false;
        // A large centred glass panel: the sections down the left, the selected section's options
        // down the right (as cards), both scrolling on their own. It is sized from the screen, so
        // it fits in either orientation and a 360 pt phone: the panel is the content plus its
        // 12 pt padding, at most the screen less a 12 pt margin each way.
        let screen = ctx.content_rect();
        let pad = 12.0;
        let w = (screen.width() - 2.0 * (pad + 12.0)).clamp(240.0, 700.0);
        let h = (screen.height() - 2.0 * (pad + 12.0)).clamp(240.0, 680.0);
        let left_w = (w * 0.32).clamp(88.0, 168.0);
        let gap = 10.0;
        let right_w = (w - left_w - gap).max(120.0);
        let top_h = 34.0;
        let modal = egui::Modal::new(main_menu_id())
            .frame(egui::Frame::NONE.fill(glass()).corner_radius(16).inner_margin(egui::Margin::same(pad as i8)).shadow(egui::Shadow {
                offset: [0, 8],
                blur: 28,
                spread: 0,
                color: Color32::from_black_alpha(110),
            }))
            .backdrop_color(Color32::from_black_alpha(140));
        modal.show(ctx, |ui| {
            ui.set_width(w);
            ui.set_height(h);
            // Top bar: the title, the search field and the close (X).
            let (top_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), top_h), Sense::hover());
            let title = tr("Main Menu");
            let title_w = ui.painter().layout_no_wrap(title.to_string(), semibold(15.0), t.menu_text).size().x;
            ui.painter().text(pos2(top_r.min.x + 2.0, top_r.center().y), Align2::LEFT_CENTER, title, semibold(15.0), t.menu_text);
            let x_r = Rect::from_center_size(pos2(top_r.max.x - 14.0, top_r.center().y), vec2(30.0, 30.0));
            let x_resp = ui.interact(x_r, ui.scope_id().with("main_menu_x"), Sense::click());
            a11y::button(&x_resp, tr("Close"));
            if x_resp.hovered() {
                ui.painter().rect_filled(x_r, CornerRadius::same(8), Color32::from_white_alpha(18));
            }
            icons::paint(ui.painter(), Rect::from_center_size(x_r.center(), vec2(15.0, 15.0)), Icon::Close, t.menu_text);
            if x_resp.clicked() {
                close = true;
            }
            // The search field, between the title and the X: its text filters the right pane.
            let sx = top_r.min.x + title_w + 12.0;
            let search_r = Rect::from_min_max(pos2(sx, top_r.min.y + 3.0), pos2((x_r.min.x - 8.0).max(sx + 40.0), top_r.max.y - 3.0));
            ui.painter().rect_filled(search_r, CornerRadius::same((search_r.height() / 2.0) as u8), Color32::from_white_alpha(16));
            let mut query = main_menu_query(ctx);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(search_r.shrink2(vec2(10.0, 0.0))));
            let edit = child.add(
                egui::TextEdit::singleline(&mut query)
                    .frame(egui::Frame::NONE)
                    .hint_text(tr("Search…"))
                    .text_color(t.menu_text)
                    .font(regular(13.0))
                    .desired_width(f32::INFINITY)
                    .id(Id::unique("main_menu_search_field")),
            );
            if edit.changed() {
                ctx.data_mut(|d| d.insert_temp(main_menu_search_key(), query.clone()));
            }
            // The two columns. Both scroll on their own and never draw over each other.
            let body = ui.available_rect_before_wrap();
            let pane_h = body.height().max(60.0);
            let left_r = Rect::from_min_size(body.min, vec2(left_w, pane_h));
            let right_r = Rect::from_min_size(pos2(left_r.max.x + gap, body.min.y), vec2(right_w, pane_h));
            let section = ctx
                .data(|d| d.get_temp::<String>(main_menu_section_key()))
                .filter(|s| TOP_MENUS.contains(&s.as_str()))
                .unwrap_or_else(|| TOP_MENUS[0].to_string());
            ui.scope_builder(egui::UiBuilder::new().max_rect(left_r), |ui| {
                egui::ScrollArea::vertical().id_salt("main_menu_sections").max_height(pane_h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                    // Actions…: the palette — the phone's way in (the toolbar's button and ⌘K are
                    // the others). MEDIDO en Android: el foco de la paleta se pide a mano o el
                    // teclado blando parpadea (`palette_focus_pending`).
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(9), Color32::from_white_alpha(16));
                    }
                    a11y::menu_item(&resp, tr("Actions…"), "", None);
                    a11y::own_focus(&resp);
                    icons::paint(
                        ui.painter(),
                        Rect::from_center_size(pos2(r.min.x + 16.0, r.center().y), vec2(14.0, 14.0)),
                        Icon::Search,
                        t.menu_text,
                    );
                    ui.painter().text(pos2(r.min.x + 28.0, r.center().y), Align2::LEFT_CENTER, tr("Actions…"), regular(12.5), t.menu_text);
                    if resp.clicked() {
                        set_palette(&mut app.ui, true);
                        app.ui.palette_focus_pending = true;
                        close = true;
                    }
                    ui.add_space(6.0);
                    for top in TOP_MENUS {
                        let selected = *top == section.as_str();
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                        if selected {
                            ui.painter().rect_filled(r, CornerRadius::same(9), t.accent);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(9), Color32::from_white_alpha(16));
                        }
                        a11y::menu_item(&resp, tr(top), "", None);
                        a11y::own_focus(&resp);
                        ui.painter().text(
                            pos2(r.min.x + 10.0, r.center().y),
                            Align2::LEFT_CENTER,
                            tr(top),
                            if selected { semibold(12.5) } else { regular(12.5) },
                            if selected { t.accent_on } else { t.menu_text },
                        );
                        if resp.clicked() {
                            ctx.data_mut(|d| d.insert_temp(main_menu_section_key(), top.to_string()));
                        }
                    }
                    ui.add_space(6.0);
                    // Home: hidden inside a project's UI Workspace (leaving is the header's back).
                    if !in_project_workspace(app) {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(9), Color32::from_white_alpha(16));
                        }
                        a11y::menu_item(&resp, tr("Home"), "", None);
                        a11y::own_focus(&resp);
                        icons::paint(
                            ui.painter(),
                            Rect::from_center_size(pos2(r.min.x + 16.0, r.center().y), vec2(14.0, 14.0)),
                            Icon::Home,
                            t.menu_text,
                        );
                        ui.painter().text(pos2(r.min.x + 28.0, r.center().y), Align2::LEFT_CENTER, tr("Home"), regular(12.5), t.menu_text);
                        if resp.clicked() {
                            crate::projects::go_home(app);
                            close = true;
                        }
                    }
                });
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(right_r), |ui| {
                egui::ScrollArea::vertical().id_salt("main_menu_options").max_height(pane_h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
                    if menu_section(app, ui, &section, &t) {
                        close = true;
                    }
                });
            });
        });
        // Close: the X, an action that ran, a TAP outside the panel or Escape — never the opening
        // frame's own release (the tap that opened the menu lands outside the panel), and never a
        // swipe (egui only calls a release a click when it lands near where it pressed).
        let opened_at = ctx.data(|d| d.get_temp::<f64>(menu_opened_at_id())).unwrap_or(menu_now);
        let just_opened = menu_now <= opened_at;
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        // The panel's own rect: the modal's Area spans the full-screen backdrop, so its response
        // is not the panel — the panel is the content plus its 12 pt margin, centred on the screen.
        let panel = Rect::from_center_size(screen.center(), vec2(w + 2.0 * pad, h + 2.0 * pad));
        let tapped_outside =
            ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()).is_some_and(|p| !panel.contains(p)));
        if close || esc || (!just_opened && tapped_outside) {
            app.ui.main_menu = false;
            forget_tree(ctx, main_menu_id());
            ctx.data_mut(|d| {
                d.remove::<String>(main_menu_section_key());
                d.remove::<Vec<(String, bool)>>(main_menu_group_key());
                d.remove::<String>(main_menu_search_key());
            });
        }
    }
    // Context menu (from the keyboard: at the focused layer row or the canvas selection, taking the
    // keyboard from the control with it).
    if std::mem::take(&mut app.ui.key_menu) {
        a11y::context_menu(app, ctx);
    }
    if let Some((pos, ids)) = app.ui.context_menu.clone() {
        if let Some(f) = ctx.memory(|m| m.focused()) {
            a11y::popup(&mut app.ui.nav, f, Id::unique("ctx_menu"));
        }
        let mut close = false;
        let has_sel = !ids.is_empty();
        // Sections in the selection add a contents toggle naming what it will do.
        let section_toggle = app.session.doc().ok().and_then(|doc| {
            let secs: Vec<bool> = ids
                .iter()
                .filter_map(|i| doc.node(*i))
                .filter(|n| matches!(n.kind, figcraft_doc::NodeKind::Section { .. }))
                .map(|n| n.hides_contents())
                .collect();
            (!secs.is_empty()).then(|| if secs.iter().all(|h| *h) { tr("Show section contents") } else { tr("Hide section contents") })
        });
        // Frames on the page (or in a section) convert to sections, and sections to frames.
        let convert = app.session.doc().ok().and_then(|doc| {
            let nodes: Vec<_> = ids.iter().filter_map(|i| doc.node(*i)).collect();
            let on_board = |n: &figcraft_doc::Node| {
                n.parent.and_then(|p| doc.node(p)).is_some_and(|p| p.is_page() || matches!(p.kind, figcraft_doc::NodeKind::Section { .. }))
            };
            if nodes.is_empty() {
                None
            } else if nodes.iter().all(|n| matches!(n.kind, figcraft_doc::NodeKind::Section { .. })) {
                Some((tr("Convert to frame"), "object.convertToFrame"))
            } else if nodes.iter().all(|n| matches!(n.kind, figcraft_doc::NodeKind::Frame) && on_board(n)) {
                Some((tr("Convert to section"), "object.convertToSection"))
            } else {
                None
            }
        });
        // Two or more main components combine into a component set. Judged on the selection
        // the command acts on: a layer row right-clicked in a multi-selection passes only itself.
        let combine = app
            .session
            .doc()
            .ok()
            .filter(|doc| figcraft_engine::cmd::component::can_combine_variants(doc, &app.session.selection()))
            .map(|_| i18n::command("component.combineVariants", "Combine as variants"));
        // One layer with an image fill can be cropped (judged on the selection, as above).
        let crop = app.session.doc().ok().is_some_and(
            |doc| matches!(app.session.selection().as_slice(), [id] if doc.node(*id).and_then(figcraft_engine::cmd::image::top_image_fill).is_some()),
        );
        let copy_link = i18n::command("edit.copyLink", "Copy link to selection");
        let mut entries: Vec<(&str, &str)> = if has_sel {
            vec![
                (tr("Copy"), "edit.copy"),
                (tr("Paste here"), "edit.paste"),
                (tr("Paste to replace"), "edit.pasteReplace"),
                (tr("Copy as"), COPY_AS),
                ("-", ""),
                (tr("Bring to front"), "arrange.front"),
                (tr("Bring forward"), "arrange.forward"),
                (tr("Send backward"), "arrange.backward"),
                (tr("Send to back"), "arrange.back"),
                ("-", ""),
                (tr("Group selection"), "object.group"),
                (tr("Frame selection"), "object.frameSelection"),
                (tr("Wrap in new section"), "object.wrapInSection"),
                (tr("Ungroup"), "object.ungroup"),
                (tr("Flatten"), "vector.flatten"),
                (tr("Outline stroke"), "vector.outlineStroke"),
                (tr("Use as mask"), "object.mask"),
                ("-", ""),
                (tr("Add auto layout"), "layout.add"),
                (tr("Remove all auto layout"), "layout.removeAll"),
                (tr("Create component"), "component.create"),
                (tr("Detach instance"), "component.detach"),
                ("-", ""),
                (tr("Show/Hide"), "object.toggleVisible"),
                (tr("Lock/Unlock"), "object.toggleLock"),
                ("-", ""),
                (tr("Flip horizontal"), "object.flipH"),
                (tr("Flip vertical"), "object.flipV"),
                ("-", ""),
                (tr("Delete"), "edit.delete"),
            ]
        } else {
            vec![
                (tr("Paste here"), "edit.paste"),
                ("-", ""),
                (tr("Select all"), "select.all"),
                ("-", ""),
                (tr("Show/Hide UI"), "view.toggleUi"),
                (tr("Zoom to fit"), "view.zoomFit"),
                (tr("Rulers"), "view.rulers"),
                (tr("Pixel grid"), "view.pixelGrid"),
            ]
        };
        if let Some(label) = section_toggle
            && let Some(at) = entries.iter().position(|e| e.1 == "object.toggleLock")
        {
            entries.insert(at + 1, (label, "section.toggleContents"));
        }
        if let Some(entry) = convert
            && let Some(at) = entries.iter().position(|e| e.1 == "object.wrapInSection")
        {
            entries.insert(at + 1, entry);
        }
        if let Some(label) = &combine
            && let Some(at) = entries.iter().position(|e| e.1 == "component.create")
        {
            entries.insert(at + 1, (label, "component.combineVariants"));
        }
        if crop && let Some(at) = entries.iter().position(|e| e.1 == "object.mask") {
            entries.insert(at + 1, (tr("Crop image"), "image.crop"));
        }
        // An instance's actions reach its main component: replace "Create component" with
        // "Go to main component" (as in Figma's context menu).
        if app
            .session
            .doc()
            .ok()
            .is_some_and(|doc| ids.iter().all(|i| doc.node(*i).is_some_and(|n| matches!(n.kind, figcraft_doc::NodeKind::Instance { .. }))))
            && let Some(at) = entries.iter().position(|e| e.1 == "component.create")
        {
            entries[at] = (tr("Go to main component"), "component.goToMain");
        }
        // A right-clicked ruler guide (selected, with no layers) can be removed.
        if !has_sel && app.session.ds().is_ok_and(|d| d.selected_guide().is_some()) {
            entries.splice(0..0, [(tr("Remove guide"), "guide.remove"), ("-", "")]);
        }
        // The glass panel: the same dark-blue glass as the main menu, tall icon rows, and the
        // "Copy as" submenu opened inline inside the panel (no floating Area). The anchor is
        // clamped BEFORE layout — the panel never lands partly off screen, never covers the header
        // (the tab bar), and is never slid after layout (a panel moved after layout is where taps
        // land outside the row the user saw). The rows are 40 px cards 4 px apart and a separator
        // 9, and the open "Copy as" accordion's four rows count too, so the panel's height is
        // known before it is drawn and the ScrollArea only ever caps it at the screen.
        let screen = ctx.content_rect();
        let header = crate::tabs::HEIGHT + 8.0;
        let copy_as_open = ctx_copy_as_open(ctx);
        let w = 280.0f32.min((screen.width() - 16.0).max(200.0));
        let rows = entries.iter().filter(|(label, _)| *label != "-").count() as f32;
        let seps = entries.iter().filter(|(label, _)| *label == "-").count() as f32;
        let accordion = if copy_as_open { COPY_AS_ITEMS * 44.0 } else { 0.0 };
        let panel_h = 16.0 + (rows * 44.0 + seps * 9.0 + accordion).min((screen.height() - header - 16.0).max(120.0));
        let px = pos.x.clamp(screen.min.x + 8.0, (screen.max.x - 8.0 - w).max(screen.min.x + 8.0));
        let top = (screen.min.y + header).max(screen.min.y + 8.0);
        let py = pos.y.clamp(top, (screen.max.y - 8.0 - panel_h).max(top));
        // The Area's first frame measures itself at the style's default size (600x400), and a
        // ScrollArea reports its viewport — not its content — as the minimum size: without an
        // explicit size the panel would clip and the rows below the clip would sit outside the
        // panel's layer (taps there close the menu instead of running the row).
        let area = egui::Area::new(ctx_menu_id())
            .fixed_pos(pos2(px, py))
            .default_size(vec2(w + 16.0, panel_h + 16.0))
            .order(egui::Order::Foreground)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(glass())
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(8))
                    .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(110) })
                    .show(ui, |ui| {
                        ui.set_width(w);
                        // The glass is dark in both themes: egui's widgets read their ink from the
                        // visuals, so the rows stay legible on the light theme too.
                        ui.visuals_mut().override_text_color = Some(t.menu_text);
                        let max_h = (screen.height() - header - 16.0).max(120.0);
                        egui::ScrollArea::vertical().id_salt("ctx_menu_scroll").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                            if select_layer_menu(app, ui, pos, &t) {
                                close = true;
                            }
                            for (label, id) in &entries {
                                if *label == "-" {
                                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                                    ui.painter().rect_filled(
                                        Rect::from_center_size(r.center(), vec2((r.width() - 24.0).max(0.0), 1.0)),
                                        0.0,
                                        Color32::from_white_alpha(30),
                                    );
                                    continue;
                                }
                                if *id == COPY_AS {
                                    // The submenu opens inline, under its own row, in the panel.
                                    if group_header(ui, label, copy_as_open, &t) {
                                        ctx.data_mut(|d| d.insert_temp(ctx_copy_as_key(), !copy_as_open));
                                    }
                                    if ctx_copy_as_open(ctx) {
                                        for (clabel, cid) in [
                                            (tr("Copy as CSS"), "edit.copyAsCss"),
                                            (tr("Copy as SVG"), "edit.copyAsSvg"),
                                            (tr("Copy as PNG"), "edit.copyAsPng"),
                                            (&*copy_link, "edit.copyLink"),
                                        ] {
                                            if menu_card(ui, clabel, menu_icon(cid), available(cid), None, &t) {
                                                invoke(app, cid);
                                                close = true;
                                            }
                                        }
                                    }
                                    continue;
                                }
                                let checked = figcraft_engine::cmd::view::checked(&app.session, id);
                                if menu_card(ui, label, menu_icon(id), available(id), checked, &t) {
                                    if *id == "edit.paste" {
                                        let p = app.to_page(pos);
                                        paste(app, None, Some((p.x, p.y)));
                                    } else {
                                        invoke(app, id);
                                    }
                                    close = true;
                                }
                            }
                        });
                    });
            });
        // The press of a tap that opened the menu (press and release in one frame) is spared.
        let fresh = !std::mem::replace(&mut app.ui.context_menu_shown, true);
        let released = ctx.input(|i| i.pointer.any_released());
        let ignore_release = app.ui.context_menu_ignore_release;
        if ignore_release && released {
            app.ui.context_menu_ignore_release = false;
        }
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_outside = !fresh && !ignore_release && released_outside(ctx, area.response.rect);
        if close || escape || clicked_outside {
            app.ui.context_menu = None;
            app.ui.context_menu_ignore_release = false;
            ctx.data_mut(|d| d.remove::<bool>(ctx_copy_as_key()));
            forget_tree(ctx, ctx_menu_id());
        }
    } else {
        app.ui.context_menu_shown = false;
        ctx.data_mut(|d| d.remove::<bool>(ctx_copy_as_key()));
    }
    crate::colorpicker::show(app, ctx);
    palette(app, ctx);
}

/// The context menu's Copy as submenu: its marker row in the entries, and how many rows it opens
/// inline (the panel's pre-layout height counts them while it is open).
const COPY_AS: &str = "Copy as";
const COPY_AS_ITEMS: f32 = 4.0;

/// The context menu's "Copy as" accordion state — inline, inside the panel — for one episode.
fn ctx_copy_as_key() -> Id {
    Id::unique("ctx_copy_as_open")
}
fn ctx_copy_as_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(ctx_copy_as_key()).unwrap_or(false))
}
