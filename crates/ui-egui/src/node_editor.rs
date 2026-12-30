//! Node editor for a VoidXStudio project's logic files (Main, Engine, Network): the graph is
//! drawn as mini-panels with animated flow cables, nodes are dragged, connected and removed, and
//! new nodes are added from a searchable modal. The graph lives in the project (`logic.rs`); the
//! editor mutates it in place and flags [`NodeEditorState::changed`] so the project can save it.
//!
//! The screens are dark by design (like the rest of the project UI), so the canvas palette is
//! fixed. Node names, descriptions and categories come from the graph model as data; the editor's
//! own chrome is translated with `tr`.

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::a11y;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::logic::{LogicGraph, LogicNode, NodeKind, NodeLink, NodeProps};
use crate::project::FileKind;
use crate::projects::kind_color;
use crate::theme::{regular, semibold};

/// The dark canvas palette (the project screens are dark whatever the app theme).
const CANVAS: Color32 = Color32::from_rgb(0x12, 0x13, 0x17);
const NODE_BG: Color32 = Color32::from_rgb(34, 34, 38);
const NODE_BORDER: Color32 = Color32::from_rgb(70, 70, 75);
const PANEL_BG: Color32 = Color32::from_rgb(30, 30, 34);
const MODAL_BG: Color32 = Color32::from_rgb(28, 28, 32);
const FIELD_BG: Color32 = Color32::from_rgb(40, 40, 46);
const ROW_BG: Color32 = Color32::from_rgb(45, 45, 52);
const ROW_HOVER: Color32 = Color32::from_rgb(55, 55, 62);
const LIST_BG: Color32 = Color32::from_rgb(34, 34, 39);
const OK: Color32 = Color32::from_rgb(16, 185, 129);
const BAD: Color32 = Color32::from_rgb(239, 68, 68);
const WHITE: Color32 = Color32::WHITE;
const BLACK: Color32 = Color32::BLACK;
const GRAY: Color32 = Color32::from_gray(190);
const GRAY2: Color32 = Color32::from_gray(170);

#[derive(Clone, Debug, Default)]
pub struct NodeEditorState {
    pub pan: egui::Vec2,
    pub zoom: f32,
    pub dragging_node: Option<u64>,
    pub selected_node: Option<u64>,
    pub add_open: bool,
    pub add_query: String,
    pub add_selected: Option<NodeKind>,
    pub connect_panel: Option<ConnectPanel>,
    /// The graph changed since the last save; the project writes it back and flags itself saved.
    pub changed: bool,
    /// The nodes taken out of the graph, newest last: "Undo" brings one back with its links.
    undo: Vec<DeletedNode>,
}

/// How many deleted nodes the undo stack keeps.
const UNDO_CAP: usize = 50;

/// A node taken out of the graph, kept so "Undo" can bring it (and its links) back.
#[derive(Clone, Debug)]
struct DeletedNode {
    node: LogicNode,
    links: Vec<NodeLink>,
}

#[derive(Clone, Debug)]
pub struct ConnectPanel {
    pub node_id: u64,
    pub port: String,
    pub is_output: bool,
    pub create_mode: bool,
}

/// The canvas view the drawing helpers share: geometry, the file's kind (its accent and the node
/// catalog it may hold) and the clock.
struct Scene {
    rect: Rect,
    pan: egui::Vec2,
    zoom: f32,
    accent: Color32,
    time: f64,
    kind: FileKind,
}

/// Draw the node editor for `graph` (a `kind` file's logic) into the whole `ui`, keeping `st`.
pub fn show(ui: &mut Ui, kind: FileKind, graph: &mut LogicGraph, st: &mut NodeEditorState) {
    let rect = ui.max_rect();
    let modal_open = st.add_open || st.connect_panel.is_some();
    let resp = ui.interact(rect, ui.scope_id().with("node_editor_canvas"), if modal_open { Sense::hover() } else { Sense::click_and_drag() });
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, CANVAS);

    let pan = pan_zoom(ui, &resp, rect, st, modal_open);
    let scene = Scene { rect, pan, zoom: st.zoom, accent: kind_color(kind), time: ui.input(|i| i.time), kind };

    draw_grid(&painter, rect, pan, st.zoom);

    if resp.clicked() && !resp.dragged() {
        st.selected_node = None;
        st.connect_panel = None;
    }

    let links = graph.links.clone();
    draw_cables(&painter, &scene, graph, &links, st.selected_node);

    let nodes = graph.nodes.clone();
    let mut remove_node = None;
    for n in &nodes {
        let nr = node_rect(&scene, n);
        if let Some(id) = draw_node(ui, &painter, &scene, n, nr, graph, st) {
            remove_node = Some(id);
        }
        draw_node_pills(ui, &painter, &scene, n, nr, graph, &links, st);
    }
    if !ui.input(|i| i.pointer.any_down()) {
        st.dragging_node = None;
    }
    if let Some(id) = remove_node {
        if let Some(lost) = take_node(graph, id) {
            st.undo.push(lost);
            if st.undo.len() > UNDO_CAP {
                st.undo.remove(0);
            }
        }
        if st.selected_node == Some(id) {
            st.selected_node = None;
        }
        if st.connect_panel.as_ref().is_some_and(|p| p.node_id == id) {
            st.connect_panel = None;
        }
        st.changed = true;
    }

    if let Some(panel) = st.connect_panel.clone() {
        match graph.nodes.iter().find(|n| n.id == panel.node_id).cloned() {
            Some(node) => draw_connect_panel(ui, &painter, &scene, &node, graph, st, &panel),
            None => st.connect_panel = None,
        }
    }

    if st.add_open {
        draw_add_modal(ui, &painter, &scene, kind, graph, st);
    }

    draw_fab(ui, &painter, &scene, st);
    if !modal_open && !st.undo.is_empty() {
        draw_undo(ui, &painter, &scene, graph, st);
    }
    // The cables' energy pulses animate: keep the frames coming.
    ui.ctx().request_repaint();
}

/// Take the node `id` and its links out of `graph`, returning what "Undo" needs to bring them
/// back. `None` when the graph has no such node.
fn take_node(graph: &mut LogicGraph, id: u64) -> Option<DeletedNode> {
    let node = graph.nodes.iter().find(|n| n.id == id)?.clone();
    let links = graph.links.iter().filter(|w| w.from_node == id || w.to_node == id).cloned().collect();
    graph.nodes.retain(|n| n.id != id);
    graph.links.retain(|w| w.from_node != id && w.to_node != id);
    Some(DeletedNode { node, links })
}

/// Pan and zoom from touch, drag, scroll and pinch; returns the new pan (and stores pan/zoom).
fn pan_zoom(ui: &mut Ui, resp: &egui::Response, rect: Rect, st: &mut NodeEditorState, modal_open: bool) -> egui::Vec2 {
    if modal_open {
        return st.pan;
    }
    let mut pan = st.pan;
    let mut zoom = if st.zoom == 0.0 { 1.0 } else { st.zoom.clamp(0.25, 3.0) };
    let pointer_in = resp.hover_pos().unwrap_or(rect.center());
    let scroll = ui.input(|i| i.smooth_scroll_delta);
    let pinch = ui.input(|i| i.zoom_delta());
    if let Some(mt) = ui.input(|i| i.multi_touch()) {
        if (mt.zoom_delta - 1.0).abs() > 0.001 {
            let before = (mt.start_pos - rect.min - pan) / zoom;
            zoom = (zoom * mt.zoom_delta).clamp(0.25, 3.0);
            pan = mt.start_pos - rect.min - before * zoom;
        }
        pan += mt.translation_delta;
    } else if resp.dragged() && st.dragging_node.is_none() {
        pan += resp.drag_delta();
    } else if resp.hovered() {
        if (pinch - 1.0).abs() > 0.001 {
            let before = (pointer_in - rect.min - pan) / zoom;
            zoom = (zoom * pinch).clamp(0.25, 3.0);
            pan = pointer_in - rect.min - before * zoom;
        } else if scroll != egui::Vec2::ZERO {
            if ui.input(|i| i.modifiers.command || i.modifiers.ctrl) {
                let factor = (scroll.y / 200.0).exp();
                zoom = (zoom * factor).clamp(0.25, 3.0);
                let before = (pointer_in - rect.min - pan) / zoom;
                pan = pointer_in - rect.min - before * zoom;
            } else {
                pan += scroll;
            }
        }
    }
    st.pan = pan;
    st.zoom = zoom;
    pan
}

/// The flow cables behind the nodes, with an energy pulse travelling each one.
fn draw_cables(painter: &egui::Painter, scene: &Scene, graph: &LogicGraph, links: &[NodeLink], selected: Option<u64>) {
    let accent = scene.accent;
    for l in links {
        let Some((from_p, _)) = port_pos(scene, graph, l.from_node, &l.from_port, false) else { continue };
        let Some((to_p, _)) = port_pos(scene, graph, l.to_node, &l.to_port, true) else { continue };
        let related = selected.is_some_and(|s| s == l.from_node || s == l.to_node);
        let (alpha, width, pulse_alpha, speed, pulse_r) = if selected.is_some() {
            if related { (1.0f32, 2.2f32, 220u8, 1.8, 3.2 * scene.zoom.max(0.7)) } else { (0.10, 1.2, 40, 0.8, 2.0 * scene.zoom.max(0.7)) }
        } else {
            (0.35, 1.2, 110, 1.0, 2.4 * scene.zoom.max(0.7))
        };
        let base = with_alpha(accent, (alpha * 255.0) as u8);
        // The cable's thickness scales with the zoom, so it stays proportional to the nodes it joins.
        painter.add(egui::Shape::line(bezier_points(from_p, to_p), Stroke::new((width * scene.zoom).max(1.0), base)));
        let pulse_pos = sample_bezier(from_p, to_p, ((scene.time * speed) as f32).fract());
        painter.circle_filled(pulse_pos, pulse_r * 1.8, with_alpha(accent, pulse_alpha / 3));
        painter.circle_filled(pulse_pos, pulse_r, with_alpha(WHITE, pulse_alpha));
    }
}

/// One node: body, header, delete, select, drag and the input/output connection buttons. Returns
/// the node's id when its delete was pressed.
fn draw_node(
    ui: &mut Ui,
    painter: &egui::Painter,
    scene: &Scene,
    n: &LogicNode,
    nr: Rect,
    graph: &mut LogicGraph,
    st: &mut NodeEditorState,
) -> Option<u64> {
    let id = ui.scope_id().with(("node", n.id));
    let node_resp = ui.interact(nr, id, Sense::click_and_drag());
    let zoom = scene.zoom;
    let is_sel = st.selected_node == Some(n.id);
    // Every measurement is the base node multiplied by `zoom` — corners, border, fonts, buttons and
    // gaps alike — so a node looks identical at any zoom, only smaller or larger. Nothing is
    // truncated and no minimum breaks the proportions.
    let radius = CornerRadius::same((10.0 * zoom) as u8);
    let header = Rect::from_min_size(nr.min, vec2(nr.width(), 28.0 * zoom));

    painter.rect_filled(nr, radius, NODE_BG);
    painter.rect_stroke(
        nr,
        radius,
        Stroke::new((if is_sel { 2.0 } else { 1.0 }) * zoom, if is_sel || node_resp.hovered() { scene.accent } else { NODE_BORDER }),
        StrokeKind::Inside,
    );
    painter.rect_filled(header, CornerRadius { nw: (10.0 * zoom) as u8, ne: (10.0 * zoom) as u8, sw: 0, se: 0 }, scene.accent);
    painter.text(pos2(header.min.x + 8.0 * zoom, header.center().y), Align2::LEFT_CENTER, n.kind.label(), semibold(12.0 * zoom), WHITE);

    let del = Rect::from_min_size(pos2(header.max.x - 22.0 * zoom, header.min.y + 4.0 * zoom), vec2(18.0 * zoom, 18.0 * zoom));
    let del_resp = ui.interact(del, ui.scope_id().with(("node_del", n.id)), Sense::click());
    a11y::button(&del_resp, tr("Delete node"));
    painter.text(del.center(), Align2::CENTER_CENTER, "×", regular(14.0 * zoom), if del_resp.hovered() { BAD } else { WHITE });
    let mut remove = None;
    if del_resp.clicked() {
        remove = Some(n.id);
    }

    if node_resp.clicked() {
        st.selected_node = Some(n.id);
    }
    if node_resp.drag_started() {
        st.dragging_node = Some(n.id);
        st.selected_node = Some(n.id);
    }
    if st.dragging_node == Some(n.id)
        && node_resp.dragged()
        && let Some(gn) = graph.nodes.iter_mut().find(|x| x.id == n.id)
    {
        let d = node_resp.drag_delta() / zoom;
        gn.x += d.x;
        gn.y += d.y;
    }
    if st.dragging_node == Some(n.id) && node_resp.drag_stopped() {
        st.changed = true;
    }

    // Connection buttons scale with the node like everything else.
    let btn_h = 36.0 * zoom;
    let btn_w = (nr.width() - 18.0 * zoom) / 2.0;
    let y = nr.max.y - btn_h - 6.0 * zoom;
    if !n.kind.inputs().is_empty() {
        let r = Rect::from_min_size(pos2(nr.min.x + 6.0 * zoom, y), vec2(btn_w, btn_h));
        let resp = ui.interact(r, ui.scope_id().with(("in_btn", n.id)), Sense::click());
        a11y::button(&resp, tr("Input"));
        painter.rect_filled(r, CornerRadius::same((8.0 * zoom) as u8), if resp.hovered() { ROW_HOVER } else { ROW_BG });
        painter.text(r.center(), Align2::CENTER_CENTER, format!("⬅ {}", tr("Input")), regular(11.0 * zoom), WHITE);
        if resp.clicked() {
            st.selected_node = Some(n.id);
            let port = n.kind.inputs().first().map_or("execute", |p| p.name).to_string();
            st.connect_panel = Some(ConnectPanel { node_id: n.id, port, is_output: false, create_mode: false });
            st.add_open = false;
        }
    }
    if !n.kind.outputs().is_empty() {
        let r = Rect::from_min_size(pos2(nr.min.x + 6.0 * zoom + btn_w + 6.0 * zoom, y), vec2(btn_w, btn_h));
        let resp = ui.interact(r, ui.scope_id().with(("out_btn", n.id)), Sense::click());
        a11y::button(&resp, tr("Output"));
        painter.rect_filled(r, CornerRadius::same((8.0 * zoom) as u8), if resp.hovered() { ROW_HOVER } else { ROW_BG });
        painter.text(r.center(), Align2::CENTER_CENTER, format!("{} ➡", tr("Output")), regular(11.0 * zoom), WHITE);
        if resp.clicked() {
            st.selected_node = Some(n.id);
            let port = n.kind.outputs().first().map_or("out", |p| p.name).to_string();
            st.connect_panel = Some(ConnectPanel { node_id: n.id, port, is_output: true, create_mode: false });
            st.add_open = false;
        }
    }
    remove
}

/// The node's property preview lines and its connection pills (each removable).
fn draw_node_pills(
    ui: &mut Ui,
    painter: &egui::Painter,
    scene: &Scene,
    n: &LogicNode,
    nr: Rect,
    graph: &mut LogicGraph,
    links: &[NodeLink],
    st: &mut NodeEditorState,
) {
    let zoom = scene.zoom;
    let mut py = nr.min.y + 28.0 * zoom + 8.0 * zoom;
    for line in prop_preview(&n.props, n.kind) {
        painter.text(pos2(nr.min.x + 10.0 * zoom, py), Align2::LEFT_TOP, line, regular(10.0 * zoom), GRAY);
        py += 14.0 * zoom;
    }
    py += 2.0 * zoom;
    let btn_h = 36.0 * zoom;
    for l in links.iter().filter(|l| l.from_node == n.id || l.to_node == n.id) {
        let (label, link) = if l.from_node == n.id {
            let other = graph.nodes.iter().find(|x| x.id == l.to_node).map_or("node", |x| x.kind.label());
            (format!("{} → {}", l.from_port, other), l.clone())
        } else {
            let other = graph.nodes.iter().find(|x| x.id == l.from_node).map_or("node", |x| x.kind.label());
            (format!("{} ← {}", l.to_port, other), l.clone())
        };
        let font = regular(9.5 * zoom);
        let g = painter.layout_no_wrap(label.clone(), font.clone(), WHITE);
        let pill = Rect::from_min_size(pos2(nr.min.x + 8.0 * zoom, py), vec2((g.size().x + 28.0 * zoom).min(nr.width() - 16.0 * zoom), 18.0 * zoom));
        painter.rect_filled(pill, CornerRadius::same((9.0 * zoom) as u8), ROW_BG);
        painter.text(pos2(pill.min.x + 6.0 * zoom, pill.center().y), Align2::LEFT_CENTER, label, font, Color32::from_gray(220));
        let x_rect = Rect::from_min_size(pos2(pill.max.x - 16.0 * zoom, pill.min.y), vec2(16.0 * zoom, pill.height()));
        let x_resp = ui.interact(
            x_rect,
            ui.scope_id().with(("unlink", link.from_node, &link.from_port, link.to_node, &link.to_port, n.id, py as i32)),
            Sense::click(),
        );
        a11y::button(&x_resp, tr("Disconnect"));
        painter.text(x_rect.center(), Align2::CENTER_CENTER, "×", regular(10.0 * zoom), if x_resp.hovered() { BAD } else { GRAY });
        if x_resp.clicked() {
            graph.links.retain(|w| {
                !(w.from_node == link.from_node && w.from_port == link.from_port && w.to_node == link.to_node && w.to_port == link.to_port)
            });
            st.changed = true;
        }
        py += 20.0 * zoom;
        if py > nr.max.y - btn_h - 10.0 * zoom {
            break;
        }
    }
}

/// The mini-panel that connects a node's port to another node (or to a new one).
fn draw_connect_panel(
    ui: &mut Ui,
    painter: &egui::Painter,
    scene: &Scene,
    node: &LogicNode,
    graph: &mut LogicGraph,
    st: &mut NodeEditorState,
    panel: &ConnectPanel,
) {
    let nr = node_rect(scene, node);
    let panel_w = 300.0f32.min(scene.rect.width() - 20.0);
    let panel_h = 260.0f32.min(scene.rect.height() - 20.0);
    let anchor = if panel.is_output { pos2(nr.max.x + 8.0, nr.min.y) } else { pos2(nr.min.x - panel_w - 8.0, nr.min.y) };
    let panel_rect = Rect::from_min_size(
        anchor.clamp(scene.rect.min + vec2(8.0, 8.0), scene.rect.max - vec2(panel_w + 8.0, panel_h + 8.0)),
        vec2(panel_w, panel_h),
    );
    let _ = ui.interact(panel_rect, ui.scope_id().with(("conn_panel", panel.node_id, &panel.port, panel.is_output)), Sense::click());
    painter.rect_filled(panel_rect, CornerRadius::same(12), PANEL_BG);
    painter.rect_stroke(panel_rect, CornerRadius::same(12), Stroke::new(1.0, scene.accent), StrokeKind::Inside);
    painter.text(
        pos2(panel_rect.min.x + 12.0, panel_rect.min.y + 18.0),
        Align2::LEFT_CENTER,
        if panel.is_output { tr("Connect output") } else { tr("Connect input") },
        semibold(12.5),
        WHITE,
    );
    let close_r = Rect::from_min_size(pos2(panel_rect.max.x - 34.0, panel_rect.min.y + 8.0), vec2(26.0, 26.0));
    let close_resp = ui.interact(close_r, ui.scope_id().with(("conn_close", panel.node_id)), Sense::click());
    a11y::button(&close_resp, tr("Close"));
    painter.text(close_r.center(), Align2::CENTER_CENTER, "×", regular(15.0), if close_resp.hovered() { WHITE } else { GRAY });
    if close_resp.clicked() {
        st.connect_panel = None;
    }

    let y = panel_rect.min.y + 38.0;
    if panel.create_mode {
        draw_connect_kinds(ui, painter, scene, panel_rect, y, node, graph, st);
    } else {
        draw_connect_candidates(ui, painter, scene, panel_rect, y, graph, st);
    }
}

/// The connect panel's candidate list (existing nodes), or its empty state.
fn draw_connect_candidates(
    ui: &mut Ui,
    painter: &egui::Painter,
    scene: &Scene,
    panel_rect: Rect,
    mut y: f32,
    graph: &mut LogicGraph,
    st: &mut NodeEditorState,
) {
    let candidates: Vec<LogicNode> = graph.nodes.iter().filter(|c| c.id != st.connect_panel.as_ref().map_or(0, |p| p.node_id)).cloned().collect();
    if candidates.is_empty() {
        painter.text(pos2(panel_rect.min.x + 12.0, y + 8.0), Align2::LEFT_TOP, tr("No other nodes on this canvas"), regular(12.0), GRAY);
        let add_r = Rect::from_min_size(pos2(panel_rect.min.x + 12.0, y + 44.0), vec2(panel_rect.width() - 24.0, 40.0));
        let add_resp = ui.interact(add_r, ui.scope_id().with("conn_empty_add"), Sense::click());
        a11y::button(&add_resp, tr("Add node"));
        painter.rect_filled(add_r, CornerRadius::same(8), if add_resp.hovered() { with_alpha(scene.accent, 220) } else { scene.accent });
        painter.text(add_r.center(), Align2::CENTER_CENTER, format!("+ {}", tr("Add node")), semibold(12.0), BLACK);
        if add_resp.clicked() {
            st.add_open = true;
            st.add_query.clear();
            st.add_selected = None;
            st.connect_panel = None;
        }
        return;
    }
    let Some(panel) = st.connect_panel.clone() else { return };
    painter.text(pos2(panel_rect.min.x + 12.0, y), Align2::LEFT_TOP, tr("Available nodes"), regular(10.5), GRAY2);
    y += 20.0;
    for cand in candidates.iter().take(5) {
        let (ok, reason) = connection_status(graph, &panel, cand);
        let r = Rect::from_min_size(pos2(panel_rect.min.x + 8.0, y), vec2(panel_rect.width() - 16.0, 36.0));
        let rr = ui.interact(r, ui.scope_id().with(("conn_pick", panel.node_id, cand.id, &panel.port, panel.is_output)), Sense::click());
        a11y::button(&rr, cand.kind.label());
        let bg = if ok {
            Color32::from_rgba_unmultiplied(16, 185, 129, if rr.hovered() { 55 } else { 35 })
        } else {
            Color32::from_rgba_unmultiplied(239, 68, 68, if rr.hovered() { 45 } else { 28 })
        };
        let stroke = if ok { OK } else { BAD };
        painter.rect_filled(r, CornerRadius::same(8), bg);
        painter.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, stroke), StrokeKind::Inside);
        painter.text(pos2(r.min.x + 8.0, r.center().y), Align2::LEFT_CENTER, cand.kind.label(), regular(11.5), WHITE);
        let tag = if ok { tr("Compatible") } else { connect_reason(reason) };
        let tag_font = regular(9.5);
        let tg = painter.layout_no_wrap(tag.to_string(), tag_font.clone(), WHITE);
        let tr_rect = Rect::from_min_size(pos2(r.max.x - tg.size().x - 16.0, r.center().y - 9.0), vec2(tg.size().x + 10.0, 18.0));
        painter.rect_filled(tr_rect, CornerRadius::same(9), with_alpha(stroke, 90));
        painter.text(tr_rect.center(), Align2::CENTER_CENTER, tag, tag_font, WHITE);
        if rr.clicked() && ok {
            create_link(graph, &panel, cand.id);
            st.connect_panel = None;
            st.changed = true;
        }
        y += 40.0;
    }
    let create_r = Rect::from_min_size(pos2(panel_rect.min.x + 8.0, panel_rect.max.y - 44.0), vec2(panel_rect.width() - 16.0, 36.0));
    let create_resp = ui.interact(create_r, ui.scope_id().with("conn_create_mode"), Sense::click());
    a11y::button(&create_resp, tr("Create and connect a new node"));
    painter.rect_filled(create_r, CornerRadius::same(8), if create_resp.hovered() { with_alpha(scene.accent, 220) } else { scene.accent });
    painter.text(create_r.center(), Align2::CENTER_CENTER, format!("+ {}", tr("Create and connect a new node")), regular(11.0), BLACK);
    if create_resp.clicked()
        && let Some(cp) = st.connect_panel.as_mut()
    {
        cp.create_mode = true;
    }
}

/// The connect panel's "create a new node" kind list.
fn draw_connect_kinds(
    ui: &mut Ui,
    painter: &egui::Painter,
    scene: &Scene,
    panel_rect: Rect,
    mut y: f32,
    node: &LogicNode,
    graph: &mut LogicGraph,
    st: &mut NodeEditorState,
) {
    let Some(panel) = st.connect_panel.clone() else { return };
    painter.text(pos2(panel_rect.min.x + 12.0, y), Align2::LEFT_TOP, tr("Type of the new node"), regular(10.5), GRAY2);
    y += 20.0;
    for kind in NodeKind::allowed_for(scene.kind).iter().take(6) {
        let r = Rect::from_min_size(pos2(panel_rect.min.x + 8.0, y), vec2(panel_rect.width() - 16.0, 30.0));
        let rr = ui.interact(r, ui.scope_id().with(("conn_new_kind", panel.node_id, kind.label(), panel.is_output)), Sense::click());
        a11y::button(&rr, kind.label());
        painter.rect_filled(r, CornerRadius::same(8), if rr.hovered() { Color32::from_rgb(52, 52, 60) } else { Color32::from_rgb(42, 42, 48) });
        painter.text(pos2(r.min.x + 8.0, r.center().y), Align2::LEFT_CENTER, kind.label(), regular(11.0), WHITE);
        if rr.clicked() {
            let id = graph.next_id();
            let nx = node.x + if panel.is_output { 280.0 } else { -280.0 };
            let ny = node.y + 40.0 * (graph.nodes.len() % 4) as f32;
            graph.nodes.push(LogicNode { id, kind: *kind, x: nx, y: ny, props: default_props(*kind) });
            let new_panel = ConnectPanel { node_id: panel.node_id, port: panel.port.clone(), is_output: panel.is_output, create_mode: false };
            let ok = graph.nodes.iter().find(|n| n.id == id).is_some_and(|n| connection_status(graph, &new_panel, n).0);
            if ok {
                create_link(graph, &new_panel, id);
            }
            st.selected_node = Some(id);
            st.connect_panel = None;
            st.changed = true;
        }
        y += 34.0;
    }
}

/// The "+" button that opens the add-node modal.
fn draw_fab(ui: &mut Ui, painter: &egui::Painter, scene: &Scene, st: &mut NodeEditorState) {
    let fab = Rect::from_min_size(pos2(scene.rect.max.x - 84.0, scene.rect.max.y - 84.0), vec2(64.0, 64.0));
    let fab_resp = ui.interact(fab, ui.scope_id().with("add_node_fab"), Sense::click());
    a11y::button(&fab_resp, tr("Add node"));
    painter.circle_filled(fab.center(), 30.0, if fab_resp.hovered() { with_alpha(scene.accent, 230) } else { scene.accent });
    painter.text(fab.center(), Align2::CENTER_CENTER, "+", semibold(30.0), BLACK);
    if fab_resp.clicked() {
        st.add_open = !st.add_open;
        st.connect_panel = None;
        if st.add_open && st.add_selected.is_none() {
            st.add_selected = NodeKind::allowed_for(scene.kind).first().copied();
        }
    }
}

/// The undo button above the add FAB: brings the last deleted node (and its links) back. It only
/// shows while there is something to bring back and no modal is up.
fn draw_undo(ui: &mut Ui, painter: &egui::Painter, scene: &Scene, graph: &mut LogicGraph, st: &mut NodeEditorState) {
    let r = Rect::from_min_size(pos2(scene.rect.max.x - 76.0, scene.rect.max.y - 148.0), vec2(48.0, 48.0));
    let resp = ui.interact(r, ui.scope_id().with("undo_node"), Sense::click());
    a11y::button(&resp, tr("Undo"));
    painter.circle_filled(r.center(), 24.0, if resp.hovered() { with_alpha(scene.accent, 200) } else { MODAL_BG });
    icons::paint(painter, Rect::from_center_size(r.center(), vec2(22.0, 22.0)), Icon::Undo, WHITE);
    if resp.clicked()
        && let Some(lost) = st.undo.pop()
    {
        graph.nodes.push(lost.node);
        graph.links.extend(lost.links);
        st.changed = true;
    }
}

/// The add-node modal: a searchable, categorised list of the kinds a `kind` file may hold.
fn draw_add_modal(ui: &mut Ui, painter: &egui::Painter, scene: &Scene, kind: FileKind, graph: &mut LogicGraph, st: &mut NodeEditorState) {
    let overlay = scene.rect;
    let overlay_resp = ui.interact(overlay, ui.scope_id().with("add_modal_overlay"), Sense::click());
    painter.rect_filled(overlay, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 110));
    let panel_w = 420.0f32.min(scene.rect.width() - 24.0);
    let panel_h = 460.0f32.min(scene.rect.height() - 24.0);
    let panel = Rect::from_center_size(scene.rect.center(), vec2(panel_w, panel_h));
    let panel_resp = ui.interact(panel, ui.scope_id().with("add_modal_panel"), Sense::click());
    painter.rect_filled(panel, CornerRadius::same(14), MODAL_BG);
    painter.rect_stroke(panel, CornerRadius::same(14), Stroke::new(1.5, scene.accent), StrokeKind::Inside);

    painter.text(pos2(panel.min.x + 16.0, panel.min.y + 24.0), Align2::LEFT_CENTER, tr("Add node"), semibold(18.0), WHITE);
    let allowed = NodeKind::allowed_for(kind);
    let badge_text = trf("{count} nodes available", &[("count", &allowed.len().to_string())]);
    let bf = regular(11.0);
    let bg = painter.layout_no_wrap(badge_text.clone(), bf.clone(), BLACK);
    let badge_r = Rect::from_min_size(pos2(panel.min.x + 132.0, panel.min.y + 14.0), vec2(bg.size().x + 14.0, 22.0));
    painter.rect_filled(badge_r, CornerRadius::same(11), scene.accent);
    painter.text(badge_r.center(), Align2::CENTER_CENTER, badge_text, bf, BLACK);
    let close_r = Rect::from_min_size(pos2(panel.max.x - 40.0, panel.min.y + 10.0), vec2(28.0, 28.0));
    let close_resp = ui.interact(close_r, ui.scope_id().with("add_modal_close"), Sense::click());
    a11y::button(&close_resp, tr("Close"));
    painter.text(close_r.center(), Align2::CENTER_CENTER, "×", regular(18.0), if close_resp.hovered() { WHITE } else { GRAY });

    let search_r = Rect::from_min_size(pos2(panel.min.x + 14.0, panel.min.y + 48.0), vec2(panel.width() - 28.0, 40.0));
    painter.rect_filled(search_r, CornerRadius::same(8), FIELD_BG);
    painter.rect_stroke(search_r, CornerRadius::same(8), Stroke::new(1.0, with_alpha(scene.accent, 120)), StrokeKind::Inside);
    let search_id = ui.scope_id().with("add_node_query");
    let mut query = st.add_query.clone();
    let mut te_resp = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(search_r.shrink2(vec2(10.0, 6.0))), |ui| {
        let te = egui::TextEdit::singleline(&mut query)
            .id(search_id)
            .hint_text(tr("Search nodes..."))
            .frame(egui::Frame::NONE)
            .desired_width(f32::INFINITY);
        te_resp = Some(ui.add(te));
    });
    st.add_query = query;

    let q = st.add_query.trim().to_ascii_lowercase();
    let filtered: Vec<NodeKind> = allowed
        .iter()
        .copied()
        .filter(|k| {
            q.is_empty()
                || k.label().to_ascii_lowercase().contains(&q)
                || k.semantic_id().to_ascii_lowercase().contains(&q)
                || k.description().to_ascii_lowercase().contains(&q)
                || k.category().map(|c| c.label().to_ascii_lowercase().contains(&q)).unwrap_or(false)
        })
        .collect();

    let list_top = search_r.max.y + 10.0;
    let create_r = Rect::from_min_size(pos2(panel.min.x + 14.0, panel.max.y - 54.0), vec2(panel.width() - 28.0, 40.0));
    let list_rect = Rect::from_min_max(pos2(panel.min.x + 14.0, list_top), pos2(panel.max.x - 14.0, create_r.min.y - 10.0));
    painter.rect_filled(list_rect, CornerRadius::same(8), LIST_BG);

    let mut create_clicked = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(list_rect.shrink2(vec2(6.0, 6.0))), |ui| {
        egui::ScrollArea::vertical().id_salt("add_node_scroll").auto_shrink([false, false]).max_height((list_rect.height() - 12.0).max(120.0)).show(
            ui,
            |ui| {
                if filtered.is_empty() {
                    ui.add_space(24.0);
                    ui.label(egui::RichText::new(tr("No results")).color(GRAY2));
                    return;
                }
                let mut last_cat = None;
                for kind in filtered.iter().copied() {
                    if let Some(cat) = kind.category()
                        && last_cat != Some(cat)
                    {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(cat.label()).font(semibold(11.0)).color(with_alpha(scene.accent, 220)));
                        last_cat = Some(cat);
                    }
                    let selected = st.add_selected == Some(kind);
                    let (row_rect, row_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                    a11y::button(&row_resp, kind.label());
                    let rp = ui.painter_at(row_rect);
                    rp.rect_filled(
                        row_rect,
                        CornerRadius::same(8),
                        if selected {
                            with_alpha(scene.accent, 55)
                        } else if row_resp.hovered() {
                            Color32::from_rgb(48, 48, 55)
                        } else {
                            Color32::TRANSPARENT
                        },
                    );
                    if selected {
                        rp.rect_stroke(row_rect, CornerRadius::same(8), Stroke::new(1.0, scene.accent), StrokeKind::Inside);
                    }
                    rp.text(pos2(row_rect.min.x + 10.0, row_rect.min.y + 15.0), Align2::LEFT_CENTER, kind.label(), semibold(12.5), WHITE);
                    rp.text(pos2(row_rect.min.x + 10.0, row_rect.min.y + 33.0), Align2::LEFT_CENTER, kind.description(), regular(10.0), GRAY);
                    if row_resp.clicked() {
                        st.add_selected = Some(kind);
                    }
                    ui.add_space(2.0);
                }
            },
        );
    });

    let can_create = st.add_selected.is_some();
    let create_resp = ui.interact(create_r, ui.scope_id().with("add_modal_create"), Sense::click());
    a11y::button(&create_resp, tr("Create"));
    painter.rect_filled(
        create_r,
        CornerRadius::same(8),
        if can_create { if create_resp.hovered() { with_alpha(scene.accent, 220) } else { scene.accent } } else { Color32::from_rgb(70, 70, 76) },
    );
    painter.text(create_r.center(), Align2::CENTER_CENTER, tr("Create"), semibold(13.0), WHITE);
    if create_resp.clicked() {
        create_clicked = st.add_selected;
    }
    if let Some(kind) = create_clicked {
        let id = graph.next_id();
        let world = (scene.rect.center() - scene.rect.min - scene.pan) / scene.zoom;
        graph.nodes.push(LogicNode { id, kind, x: world.x, y: world.y, props: default_props(kind) });
        st.selected_node = Some(id);
        st.add_open = false;
        st.add_query.clear();
        st.add_selected = None;
        st.changed = true;
    }

    if close_resp.clicked() || (overlay_resp.clicked() && !panel_resp.clicked() && te_resp.as_ref().is_none_or(|r| !r.clicked())) {
        st.add_open = false;
    }
}

/// Whether `cand` can connect to the open panel, and why not (an English reason key).
fn connection_status(graph: &LogicGraph, panel: &ConnectPanel, cand: &LogicNode) -> (bool, &'static str) {
    let (from_node, from_port, to_node, to_port) = if panel.is_output {
        let Some(to_port) = cand.kind.inputs().first().map(|p| p.name) else {
            return (false, "No input");
        };
        (panel.node_id, panel.port.as_str(), cand.id, to_port)
    } else {
        let Some(from_port) = cand.kind.outputs().first().map(|p| p.name) else {
            return (false, "No output");
        };
        (cand.id, from_port, panel.node_id, panel.port.as_str())
    };
    match graph.can_connect(from_node, from_port, to_node, to_port) {
        Ok(()) => (true, "Compatible"),
        Err(e) => (false, e),
    }
}

/// The connection reason in the current language.
fn connect_reason(reason: &'static str) -> &'static str {
    match reason {
        "Invalid node" => tr("Invalid node"),
        "Same node" => tr("Same node"),
        "No output" => tr("No output"),
        "No input" => tr("No input"),
        "Invalid type" => tr("Invalid type"),
        "Invalid cycle" => tr("Invalid cycle"),
        other => other,
    }
}

/// Connect the open panel's port to `other_id` (its first compatible port).
fn create_link(graph: &mut LogicGraph, panel: &ConnectPanel, other_id: u64) {
    let (from_node, from_port, to_node, to_port) = if panel.is_output {
        let to_port =
            graph.nodes.iter().find(|n| n.id == other_id).and_then(|n| n.kind.inputs().first().map(|p| p.name)).unwrap_or("execute").to_string();
        (panel.node_id, panel.port.clone(), other_id, to_port)
    } else {
        let from_port =
            graph.nodes.iter().find(|n| n.id == other_id).and_then(|n| n.kind.outputs().first().map(|p| p.name)).unwrap_or("out").to_string();
        (other_id, from_port, panel.node_id, panel.port.clone())
    };
    let _ = graph.connect(from_node, &from_port, to_node, &to_port);
}

fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn bezier_points(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let dx = ((b.x - a.x).abs() * 0.5).max(30.0);
    let c1 = pos2(a.x + dx, a.y);
    let c2 = pos2(b.x - dx, b.y);
    (0..=28).map(|i| sample_bezier_ctrl(a, c1, c2, b, i as f32 / 28.0)).collect()
}

fn sample_bezier(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    let dx = ((b.x - a.x).abs() * 0.5).max(30.0);
    sample_bezier_ctrl(a, pos2(a.x + dx, a.y), pos2(b.x - dx, b.y), b, t)
}

fn sample_bezier_ctrl(a: Pos2, c1: Pos2, c2: Pos2, b: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    pos2(
        u * u * u * a.x + 3.0 * u * u * t * c1.x + 3.0 * u * t * t * c2.x + t * t * t * b.x,
        u * u * u * a.y + 3.0 * u * u * t * c1.y + 3.0 * u * t * t * c2.y + t * t * t * b.y,
    )
}

/// A node's default properties for its kind.
pub fn default_props(kind: NodeKind) -> NodeProps {
    let mut p = NodeProps::default();
    match kind {
        NodeKind::ApplicationReady => p.conditions = "[]".into(),
        NodeKind::InitializeContainer | NodeKind::GetContainerStatus | NodeKind::RestartContainer => p.container = "ui.main".into(),
        NodeKind::CallContainer | NodeKind::CallContainerAsync => {
            p.target_container = "ui.main".into();
            p.target_operation = "operation".into();
            p.parameters = "{}".into();
        }
        NodeKind::WaitForContainer => {
            p.container = "ui.main".into();
            p.execution_handle = "".into();
        }
        NodeKind::SetContainerState => {
            p.container = "ui.main".into();
            p.enabled = true;
        }
        NodeKind::EmitEvent => {
            p.event_name = "event.name".into();
            p.payload = "{}".into();
        }
        NodeKind::WaitForEvent => {
            p.event_name = "event.name".into();
            p.timeout_ms = 1000;
        }
        NodeKind::SubscribeToEvent => p.event_name = "event.name".into(),
        NodeKind::UnsubscribeFromEvent => p.subscription_id = "sub_1".into(),
        NodeKind::ForwardEvent => p.target = "container.target".into(),
        NodeKind::FilterEvent => p.conditions = "[]".into(),
        NodeKind::Sequence => p.steps = "[]".into(),
        NodeKind::Branch => {
            p.condition = "a == b".into();
            p.left = "a".into();
            p.cond_op = "==".into();
            p.right = "b".into();
        }
        NodeKind::Switch => {
            p.value = "".into();
            p.cases = "[\"case_a\",\"case_b\"]".into();
        }
        NodeKind::MergeFlow => p.merge_policy = "first".into(),
        NodeKind::Gate => p.enabled = true,
        NodeKind::Delay => {
            p.duration_ms = 500;
            p.ms = 500;
        }
        NodeKind::RepeatFlow => {
            p.repeat_mode = "count".into();
            p.iterations = 3;
            p.condition = "".into();
        }
        NodeKind::StartParallel | NodeKind::RaceExecution => {
            p.tasks = "[]".into();
            p.race_policy = "first_success".into();
        }
        NodeKind::WaitForAll | NodeKind::WaitForAny => p.execution_group = "group_1".into(),
        NodeKind::LimitConcurrency => p.max_concurrent = 2,
        NodeKind::TryCatchFlow => p.operation = "operation".into(),
        NodeKind::RetryExecution => {
            p.operation = "operation".into();
            p.max_attempts = 3;
            p.retry_delay_ms = 250;
        }
        NodeKind::ExecutionTimeout => {
            p.operation = "operation".into();
            p.timeout_ms = 1000;
        }
        NodeKind::FallbackExecution => {
            p.primary = "primary".into();
            p.fallback = "fallback".into();
        }
        NodeKind::SetLaunchContext => {
            p.key = "launch.key".into();
            p.value = "".into();
        }
        NodeKind::GetLaunchContext => p.key = "launch.key".into(),
        NodeKind::ShareExecutionContext => p.target = "container.target".into(),
        NodeKind::ReturnResult | NodeKind::CompleteFlow => p.result = "{}".into(),
        NodeKind::ApplicationControl => p.action = "request_close".into(),
        NodeKind::SetText => {
            p.target = "textNode".into();
            p.value = "Hello".into();
        }
        NodeKind::SetVisible => {
            p.target = "element".into();
            p.visible = true;
        }
        NodeKind::NavigateTo => p.target = "screen".into(),
        NodeKind::CallFunction => {
            p.module = "module".into();
            p.fn_name = "function".into();
        }
        NodeKind::DefineFunction => p.name = "function".into(),
        NodeKind::OnTap => p.target = "element".into(),
        NodeKind::SetVariable => {
            p.name = "var".into();
            p.value_type = "text".into();
            p.value = "".into();
        }
        NodeKind::MathOp => {
            p.op = "+".into();
            p.left = "a".into();
            p.right = "b".into();
        }
        NodeKind::IfCondition => {
            p.left = "a".into();
            p.cond_op = "==".into();
            p.right = "b".into();
        }
        NodeKind::DelayTimer => {
            p.ms = 500;
            p.duration_ms = 500;
        }
        NodeKind::SaveLocal | NodeKind::LoadLocal | NodeKind::DeleteLocal => {
            p.key = "key".into();
            p.value = "".into();
        }
        NodeKind::HttpRequest => {
            p.method = "GET".into();
            p.url = "https://api.example.com".into();
        }
        NodeKind::JsonGetField => p.field = "data".into(),
        _ => {}
    }
    p
}

/// The node card's preview lines: its properties, or its description when it has none.
fn prop_preview(p: &NodeProps, kind: NodeKind) -> Vec<String> {
    let defs = kind.prop_defs();
    if defs.is_empty() {
        return vec![kind.description().to_string()];
    }
    defs.iter()
        .take(4)
        .map(|d| {
            let v = p.get(d.key);
            let show = if v.len() > 22 { format!("{}…", &v[..22]) } else { v };
            format!("{}: {}", d.label, show)
        })
        .collect()
}

fn node_rect(scene: &Scene, n: &LogicNode) -> Rect {
    let port_rows = n.kind.inputs().len().max(n.kind.outputs().len()).max(1) as f32;
    let extra = prop_preview(&n.props, n.kind).len() as f32 * 14.0 + 40.0;
    let h = (86.0 + port_rows * 10.0 + extra).max(120.0) * scene.zoom;
    let c = pos2(scene.rect.min.x + scene.pan.x + n.x * scene.zoom, scene.rect.min.y + scene.pan.y + n.y * scene.zoom);
    Rect::from_center_size(c, vec2(230.0 * scene.zoom, h))
}

fn input_port(nr: Rect, zoom: f32, i: usize) -> (Pos2, f32) {
    (pos2(nr.min.x, nr.min.y + 44.0 * zoom + i as f32 * 22.0 * zoom), 5.0 * zoom)
}

fn output_port(nr: Rect, zoom: f32, i: usize) -> (Pos2, f32) {
    (pos2(nr.max.x, nr.min.y + 44.0 * zoom + i as f32 * 22.0 * zoom), 5.0 * zoom)
}

fn port_pos(scene: &Scene, graph: &LogicGraph, node_id: u64, port: &str, input: bool) -> Option<(Pos2, f32)> {
    let n = graph.nodes.iter().find(|n| n.id == node_id)?;
    let nr = node_rect(scene, n);
    let ports = if input { n.kind.inputs() } else { n.kind.outputs() };
    let idx = ports.iter().position(|p| p.name == port).unwrap_or(0);
    Some(if input { input_port(nr, scene.zoom, idx) } else { output_port(nr, scene.zoom, idx) })
}

fn draw_grid(painter: &egui::Painter, rect: Rect, pan: egui::Vec2, zoom: f32) {
    let mut step = 48.0 * zoom;
    if step <= 0.0001 {
        return;
    }
    while step < 12.0 {
        step *= 4.0;
    }
    let grid_col = Color32::from_rgba_unmultiplied(255, 255, 255, 16);
    let ox = (pan.x % step + step) % step;
    let oy = (pan.y % step + step) % step;
    let mut x = rect.min.x + ox;
    while x < rect.max.x {
        painter.line_segment([pos2(x, rect.min.y), pos2(x, rect.max.y)], Stroke::new(1.0, grid_col));
        x += step;
    }
    let mut y = rect.min.y + oy;
    while y < rect.max.y {
        painter.line_segment([pos2(rect.min.x, y), pos2(rect.max.x, y)], Stroke::new(1.0, grid_col));
        y += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Taking a node out keeps its links for the undo; putting them back restores both.
    #[test]
    fn take_node_keeps_what_undo_needs() {
        let mut graph = LogicGraph::default();
        graph.nodes.push(LogicNode { id: 1, kind: NodeKind::OnReady, x: 1.0, y: 2.0, props: Default::default() });
        graph.nodes.push(LogicNode { id: 2, kind: NodeKind::WaitForEvent, x: 3.0, y: 4.0, props: Default::default() });
        graph.links.push(NodeLink { from_node: 1, from_port: "on_start".into(), to_node: 2, to_port: "execute".into() });
        graph.links.push(NodeLink { from_node: 2, from_port: "completed".into(), to_node: 1, to_port: "again".into() });

        let lost = take_node(&mut graph, 1).expect("the node is there");
        assert_eq!(graph.nodes.len(), 1, "only the taken node went");
        assert!(graph.links.is_empty(), "both of its links went with it");
        assert_eq!(lost.node.id, 1);
        assert_eq!(lost.links.len(), 2);

        // Undo brings the node and its links back.
        graph.nodes.push(lost.node);
        graph.links.extend(lost.links);
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.links.len(), 2);
        assert!(take_node(&mut graph, 99).is_none(), "an unknown node is nothing to undo");
    }
}
