//! The Categories tool's panels (Fase C).
//!
//! - [`pending_panel`]: the pending-category selector shown in the Design panel while the Categories
//!   tool is active and nothing is selected. Picking a category only remembers it for the next
//!   stroke — it draws no rectangle and applies no fixed size (unlike the Frame tool's presets).
//!   Drawing without picking uses `None`, the neutral fallback.
//! - [`tab_panel`]: the `[Categories]` tab stub; C3 fills in the category browser.

use egui::Ui;
use figcraft_doc::NodeCategory;
use serde_json::json;

use crate::FigApp;
use crate::i18n::tr;
use crate::right::{menu_item, menu_popup, row};
use crate::theme::Tokens;
use crate::widgets;

/// The pending-category selector (Fase C): shown in the Design panel while the Categories tool is
/// active and no node is selected. Choosing a category only sets the category the next container
/// drawn will carry; it creates nothing and applies no preset size. With nothing picked, a drawn
/// container is [`NodeCategory::None`].
pub fn pending_panel(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    widgets::section_header(ui, tr("Category"), &[], false);
    let current = app.session.pending_category;
    row(ui, 32.0, |ui| {
        let resp = widgets::dropdown(ui, current.label(), 150.0, None);
        menu_popup(&resp).show(|ui| {
            for cat in NodeCategory::ALL {
                if menu_item(ui, cat.label(), "") {
                    if cat != current {
                        app.session.pending_category = cat;
                    }
                    ui.close();
                }
            }
        });
    });
    // Picking here draws nothing yet: the next stroke on the canvas carries the category, and a
    // stroke with nothing picked is the neutral `None` container.
    ui.colored_label(t.text_secondary, tr("The next container you draw carries this category. Drag on the canvas; drawing without picking uses None."));
}

/// The `[Categories]` tab stub (Fase C): the category browser arrives in C3. Until then the tab is
/// prepared but empty, with a shortcut to the tool that draws typed containers today.
pub fn tab_panel(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    widgets::section_header(ui, tr("Categories"), &[], false);
    ui.colored_label(t.text_secondary, tr("The category browser arrives in C3. Draw typed containers with the Categories tool."));
    if ui.button(tr("Categories tool")).clicked() {
        app.run("tool.set", json!({"tool": "categories"}));
    }
}