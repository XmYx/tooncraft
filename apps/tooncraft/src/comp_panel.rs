//! The Compositing panel: the shot's compositing graph. Switch it on, build it from the layers,
//! add nodes from the catalogue, choose what feeds each input, change each node's settings at
//! the current frame (and key a transform), and view any node's picture. Every change is an
//! `edit_comp` command, one undo step. The panel draws [`crate::comp_view::GraphModel`]; the node
//! canvas joins it there when the shared node editor lands (see `comp_view.rs`).

use egui::vec2;
use tooncraft_doc::comp::{self, CompNode, NodeKind};
use tooncraft_engine::{Command, CompEdit};

use crate::app::ToonApp;
use crate::comp_view::{GraphModel, ViewEdit, ViewLink};

/// Largest side of the node viewer's picture (pixels).
const VIEW_SIDE: u32 = 320;

/// The panel's own state: the node in the viewer and its picture (kept until the shot, the frame
/// or the node changes; not rebuilt during playback or while a value is being dragged), and the
/// node the node commands act on (the one last clicked or right-clicked).
#[derive(Default)]
pub struct CompUi {
    pub view: Option<u64>,
    shown: Option<((u64, u32, u64), Option<egui::TextureHandle>)>,
    pub target: Option<u64>,
    /// Focus the Add node list on the next frame (the Add Compositing Node command).
    focus_add: bool,
}

/// The node commands' target, if it is still in the graph.
fn target(a: &ToonApp) -> Option<u64> {
    a.comp_ui.target.filter(|t| a.engine.project.comp.node(*t).is_some())
}

pub fn has_nodes(a: &ToonApp) -> Result<(), String> {
    if a.engine.project.comp.nodes.is_empty() { Err(tl!("Build the graph from the layers or add nodes first").to_string()) } else { Ok(()) }
}

pub fn is_enabled(a: &ToonApp) -> bool {
    a.engine.project.comp.enabled
}

pub fn has_target(a: &ToonApp) -> Result<(), String> {
    target(a).map(|_| ()).ok_or_else(|| tl!("Click a node in the Compositing panel first").to_string())
}

pub fn target_linked(a: &ToonApp) -> Result<(), String> {
    let t = target(a).ok_or_else(|| tl!("Click a node in the Compositing panel first").to_string())?;
    if a.engine.project.comp.links.iter().any(|l| l.from == t || l.to == t) { Ok(()) } else { Err(tl!("The node has no links").to_string()) }
}

/// The `comp.*` commands.
pub fn run(app: &mut ToonApp, _: &egui::Context, id: &'static str) {
    match id {
        "comp.add_node" => {
            app.workspace.raise(crate::dock::Pane::Compositing);
            app.comp_ui.focus_add = true;
        }
        "comp.from_layers" => edit(app, CompEdit::FromLayers),
        "comp.enabled" => {
            let on = !app.engine.project.comp.enabled;
            edit(app, CompEdit::SetEnabled { enabled: on });
        }
        "comp.view_node" => {
            app.comp_ui.view = target(app);
            app.workspace.raise(crate::dock::Pane::Compositing);
        }
        "comp.disconnect_node" => {
            let Some(t) = target(app) else { return };
            // every link into and out of the node, as one undo step
            let commands = app
                .engine
                .project
                .comp
                .links
                .iter()
                .filter(|l| l.from == t || l.to == t)
                .map(|l| Command::EditComp { edit: CompEdit::Unlink { to: l.to, input: l.input } })
                .collect();
            app.run(Command::Batch { label: tl!("Disconnect node").to_string(), commands });
        }
        "comp.delete_node" => {
            if let Some(t) = target(app) {
                edit(app, CompEdit::RemoveNode { node: t });
            }
        }
        _ => {}
    }
}

fn edit(app: &mut ToonApp, e: CompEdit) {
    app.run(Command::EditComp { edit: e });
}

fn view_edit(app: &mut ToonApp, e: ViewEdit) {
    if let Some(c) = crate::comp_view::to_command(e, &app.engine.project) {
        edit(app, c);
    }
}

/// `--comp`: the graph from the layers, the nodes `ids` chained between the output and what fed
/// it (each into its first input), the last one in the viewer and the panel in front.
pub fn launch(app: &mut ToonApp, ids: &[String]) {
    edit(app, CompEdit::FromLayers);
    let g = &app.engine.project.comp;
    let Some(out) = g.nodes.iter().find(|n| n.kind == NodeKind::Output).map(|n| n.id) else { return };
    let mut last = g.source(out, 0);
    for id in ids {
        let pos = crate::comp_view::next_pos(&app.engine.project.comp);
        let Some(kind) = crate::comp_view::kind_for(id, &app.engine.project) else {
            app.status = tlf!("No compositing node called {id}", id = id);
            continue;
        };
        if !app.run(Command::EditComp { edit: CompEdit::AddNode { kind, pos } }) {
            break;
        }
        let Some(node) = app.engine.project.comp.nodes.iter().map(|n| n.id).max() else { break };
        if let Some(from) = last {
            edit(app, CompEdit::Link { from, to: node, input: 0 });
        }
        last = Some(node);
        app.comp_ui.view = Some(node);
    }
    if let Some(from) = last {
        edit(app, CompEdit::Link { from, to: out, input: 0 });
    }
    app.workspace.raise(crate::dock::Pane::Compositing);
}

pub fn show(app: &mut ToonApp, ui: &mut egui::Ui) {
    let g = app.engine.project.comp.clone();
    ui.horizontal_wrapped(|ui| {
        let mut on = g.enabled;
        if ui.checkbox(&mut on, tl!("Use the Compositing Graph")).on_hover_text(tl!("Build the frame from the graph instead of stacking the layers")).changed()
        {
            edit(app, CompEdit::SetEnabled { enabled: on });
        }
        if ui.button(tl!("Build From Layers")).on_hover_text(tl!("Replace the graph with one that stacks the layers as they are")).clicked() {
            crate::commands::run(app, ui.ctx(), "comp.from_layers");
        }
    });
    let size = (app.engine.project.width(), app.engine.project.height());
    if !g.enabled {
        ui.weak(tl!("Off: the layers are stacked as usual."));
    } else if !g.active() {
        ui.weak(tl!("Nothing is linked to the output, so the layer stack is shown."));
    } else if !g.fits(size) {
        ui.weak(tl!("This graph needs too much memory at this canvas size, so the layer stack is shown."));
    }
    let model = GraphModel { project: &app.engine.project };
    ui.weak(tlf!("{nodes} nodes, {links} links", nodes = model.nodes().len(), links = model.links().len()));
    add_menu(app, ui);
    viewer(app, ui, &g);
    ui.separator();
    if g.nodes.is_empty() {
        ui.weak(tl!("No nodes yet. Build the graph from the layers, or add nodes."));
        return;
    }
    egui::ScrollArea::vertical().id_salt("comp-nodes").show(ui, |ui| {
        for n in &g.nodes {
            ui.push_id(("comp-node", n.id), |ui| node(app, ui, &g, n));
            ui.separator();
        }
    });
}

fn add_menu(app: &mut ToonApp, ui: &mut egui::Ui) {
    let entries = GraphModel { project: &app.engine.project }.catalog();
    let full = app.engine.project.comp.nodes.len() >= comp::MAX_NODES;
    let mut pick = None;
    ui.horizontal(|ui| {
        let l = ui.label(tl!("Add node"));
        ui.add_enabled_ui(!full, |ui| {
            let combo = egui::ComboBox::from_id_salt("comp-add")
                .selected_text(tl!("Choose…"))
                .height(420.0)
                .show_ui(ui, |ui| {
                    let mut category = String::new();
                    for e in &entries {
                        if e.category != category {
                            category.clone_from(&e.category);
                            ui.weak(&category);
                        }
                        if ui.selectable_label(false, &e.title).clicked() {
                            pick = Some(e.id.clone());
                        }
                    }
                })
                .response
                .labelled_by(l.id);
            if std::mem::take(&mut app.comp_ui.focus_add) {
                combo.request_focus();
            }
        });
    });
    if let Some(kind) = pick {
        let pos = crate::comp_view::next_pos(&app.engine.project.comp);
        view_edit(app, ViewEdit::Add { kind, pos });
    }
}

/// "3 Ink": a node's id and name, as the pickers show it.
fn named(id: u64, title: &str) -> String {
    format!("{id} {title}")
}

/// The node viewer: one node's picture at the current frame.
fn viewer(app: &mut ToonApp, ui: &mut egui::Ui, g: &comp::CompGraph) {
    let nodes = GraphModel { project: &app.engine.project }.nodes();
    if app.comp_ui.view.is_some_and(|v| g.node(v).is_none()) {
        app.comp_ui.view = None;
    }
    let name = |id: u64| nodes.iter().find(|n| n.id == id).map(|n| named(id, &n.title)).unwrap_or_default();
    let mut view = app.comp_ui.view;
    ui.horizontal(|ui| {
        let l = ui.label(tl!("View node"));
        egui::ComboBox::from_id_salt("comp-view")
            .selected_text(view.map(name).unwrap_or_else(|| tl!("Nothing").to_string()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut view, None, tl!("Nothing"));
                for n in &nodes {
                    ui.selectable_value(&mut view, Some(n.id), named(n.id, &n.title));
                }
            })
            .response
            .labelled_by(l.id);
    });
    app.comp_ui.view = view;
    let Some(id) = view else {
        app.comp_ui.shown = None;
        return;
    };
    let key = (app.engine.changes(), app.frame, id);
    // the picture is built on this thread: not every frame of playback, nor every tick of a drag
    // (the last picture stays until the value is let go or playback stops)
    let busy = app.playback.playing || ui.ctx().input(|i| i.pointer.any_down());
    let have = app.comp_ui.shown.as_ref().is_some_and(|(k, _)| k.2 == id);
    if busy && have {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    } else if app.comp_ui.shown.as_ref().is_none_or(|(k, _)| *k != key) {
        let tex = tooncraft_doc::render_comp_node(&app.engine.project, id, app.frame).map(|img| {
            let small = img.downscaled(VIEW_SIDE);
            ui.ctx().load_texture(
                "comp-view",
                egui::ColorImage::from_rgba_premultiplied([small.width as usize, small.height as usize], &small.data),
                egui::TextureOptions::LINEAR,
            )
        });
        app.comp_ui.shown = Some((key, tex));
    }
    match app.comp_ui.shown.as_ref().and_then(|(_, t)| t.as_ref()) {
        Some(t) => {
            let s = t.size_vec2();
            let w = ui.available_width().clamp(32.0, VIEW_SIDE as f32);
            let size = if s.x > 0.0 { vec2(w, w * s.y / s.x) } else { vec2(w, w) };
            let (r, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_filled(r, 0.0, ui.visuals().extreme_bg_color);
            ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            let label = tlf!("Node {node} at frame {frame}", node = name(id), frame = app.frame + 1);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, label.clone()));
        }
        None => {
            ui.weak(tl!("This node's picture needs too much memory to show."));
        }
    }
}

/// One node: its name, its inputs, its settings.
fn node(app: &mut ToonApp, ui: &mut egui::Ui, g: &comp::CompGraph, n: &CompNode) {
    let title = crate::comp_view::node_title(&n.kind, &app.engine.project);
    let kind = crate::comp_view::kind_name(&n.kind);
    ui.horizontal_wrapped(|ui| {
        // the node's name: click to make it the node commands' target, right-click (or the Menu
        // key) for View, Disconnect and Delete
        let selected = app.comp_ui.target == Some(n.id);
        let text = egui::RichText::new(named(n.id, &title)).strong();
        let head = ui.add(egui::Label::new(if selected { text.underline() } else { text }).sense(egui::Sense::click()));
        if head.clicked() || head.secondary_clicked() {
            app.comp_ui.target = Some(n.id);
        }
        crate::context_menus::attach(ui, &head, "", |ui| {
            app.comp_ui.target = Some(n.id);
            crate::menus::context(ui, app, &["comp.view_node", "comp.disconnect_node", crate::menus::SEP, "comp.delete_node"]);
        });
        if title != kind {
            ui.weak(&kind);
        }
        if ui.small_button(tlf!("View {name}", name = named(n.id, &title))).clicked() {
            app.comp_ui.view = Some(n.id);
        }
        if ui.small_button(tlf!("Remove {name}", name = named(n.id, &title))).clicked() {
            view_edit(app, ViewEdit::Remove(n.id));
        }
    });
    // what feeds each input: nothing, or any node it may be linked from
    let sources: Vec<(u64, String)> =
        g.nodes.iter().filter(|s| s.kind.has_output()).map(|s| (s.id, crate::comp_view::node_title(&s.kind, &app.engine.project))).collect();
    let label = |id: Option<u64>| match id.and_then(|id| sources.iter().find(|s| s.0 == id)) {
        Some((id, t)) => named(*id, t),
        None => tl!("Nothing").to_string(),
    };
    let model = GraphModel { project: &app.engine.project };
    let mut change: Option<ViewEdit> = None;
    if !n.kind.inputs().is_empty() {
        egui::Grid::new(("comp-inputs", n.id)).num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
            for (i, input) in n.kind.inputs().iter().enumerate() {
                let name = crate::comp_view::input_name(input);
                let l = ui.label(tlf!("{input} of {node}", input = name, node = named(n.id, &title)));
                let now = g.source(n.id, i);
                let mut pick = now;
                egui::ComboBox::from_id_salt(("comp-in", n.id, i))
                    .selected_text(label(now))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut pick, None, tl!("Nothing"));
                        for (id, _) in &sources {
                            let ok = Some(*id) == now || model.can_link(&ViewLink { from: *id, output: 0, to: n.id, input: i });
                            ui.add_enabled_ui(ok, |ui| {
                                ui.selectable_value(&mut pick, Some(*id), label(Some(*id)));
                            });
                        }
                    })
                    .response
                    .labelled_by(l.id);
                if pick != now {
                    change = Some(match pick {
                        Some(from) => ViewEdit::Link(ViewLink { from, output: 0, to: n.id, input: i }),
                        None => ViewEdit::Unlink { to: n.id, input: i },
                    });
                }
                ui.end_row();
            }
        });
    }
    if let Some(c) = change {
        view_edit(app, c);
    }
    if let Some(kind) = settings(app, ui, n) {
        edit(app, CompEdit::SetNode { node: n.id, kind });
    }
}

/// The node's settings at the current frame; the new kind when one changed.
fn settings(app: &mut ToonApp, ui: &mut egui::Ui, n: &CompNode) -> Option<NodeKind> {
    use crate::effects_panel::{check, num};
    let frame = app.frame;
    let p = &app.engine.project;
    let mut k = n.kind.clone();
    let mut ch = false;
    match &mut k {
        NodeKind::Layer { layer } => {
            egui::Grid::new(("comp-layer", n.id)).num_columns(2).show(ui, |ui| {
                let l = ui.label(tl!("Layer"));
                egui::ComboBox::from_id_salt(("comp-layer-pick", n.id))
                    .selected_text(crate::comp_view::node_title(&n.kind, p))
                    .show_ui(ui, |ui| {
                        for l in &p.layers {
                            ch |= ui.selectable_value(layer, l.id.0, &l.name).changed();
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
            });
        }
        NodeKind::Effect { effect } => {
            let cx =
                crate::effects_panel::ParamContext { layers: p.layers.iter().map(|l| (l.id.0, l.name.clone())).collect(), selection: app.selection.clone() };
            let mut value = effect.at(frame);
            // the effect panel's grids are salted by stack index; node ids sit far above them
            let salt = usize::try_from(n.id).unwrap_or(usize::MAX).saturating_add(1 << 20);
            if crate::effects_panel::params(ui, salt, &mut value, &cx) {
                ch |= effect.edit(frame, value);
            }
            let name = crate::effects_panel::effect_name(&effect.kind);
            let key_here = effect.keys.iter().any(|key| key.frame == frame);
            ui.horizontal(|ui| {
                if ui.button(tlf!("Key {name} here", name = name)).clicked() {
                    let v = effect.at(frame);
                    ch |= effect.set_key(frame, v);
                }
                if ui.add_enabled(key_here, egui::Button::new(tlf!("Remove {name} key", name = name))).clicked() {
                    ch |= effect.remove_key(frame);
                }
            });
        }
        NodeKind::Blend { mode, opacity } => {
            egui::Grid::new(("comp-blend", n.id)).num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                let l = ui.label(tl!("Blend mode"));
                egui::ComboBox::from_id_salt(("comp-blend-mode", n.id))
                    .selected_text(crate::panels::blend_name(*mode))
                    .show_ui(ui, |ui| {
                        for b in tooncraft_doc::BlendMode::ALL {
                            ch |= ui.selectable_value(mode, b, crate::panels::blend_name(b)).changed();
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
                ch |= num(ui, tl!("Opacity"), opacity, 0.0..=1.0, 0.005);
            });
        }
        NodeKind::Mask { invert, luma } => {
            egui::Grid::new(("comp-mask", n.id)).num_columns(2).show(ui, |ui| {
                ch |= check(ui, tl!("Keep the outside"), invert);
                ch |= check(ui, tl!("By brightness"), luma);
            });
        }
        NodeKind::Transform { place, keys } => {
            let mut now = comp::placement_at(place, keys, frame);
            let mut moved = false;
            egui::Grid::new(("comp-transform", n.id)).num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                moved |= num(ui, tl!("Move across"), &mut now.x, -1e5..=1e5, 0.5);
                moved |= num(ui, tl!("Move down"), &mut now.y, -1e5..=1e5, 0.5);
                moved |= num(ui, tl!("Scale across"), &mut now.scale_x, -100.0..=100.0, 0.005);
                moved |= num(ui, tl!("Scale down"), &mut now.scale_y, -100.0..=100.0, 0.005);
                moved |= num(ui, tl!("Turn"), &mut now.angle, -3600.0..=3600.0, 0.5);
            });
            if moved {
                // with keys, a change keys this frame; without, it changes the node
                if keys.is_empty() {
                    *place = now;
                    ch = true;
                } else {
                    ch |= comp::set_place_key(keys, frame, now);
                }
            }
            let key_here = keys.iter().any(|key| key.frame == frame);
            ui.horizontal_wrapped(|ui| {
                if ui.button(tl!("Key Transform Here")).clicked() {
                    ch |= comp::set_place_key(keys, frame, now);
                }
                if ui.add_enabled(key_here, egui::Button::new(tl!("Remove Transform Key"))).clicked() {
                    keys.retain(|key| key.frame != frame);
                    ch = true;
                }
                if !keys.is_empty() {
                    ui.weak(tlf!("{n} keys", n = keys.len()));
                }
            });
        }
        NodeKind::Colour { colour } => {
            egui::Grid::new(("comp-colour", n.id)).num_columns(2).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                let mut rgb = [colour[0], colour[1], colour[2]];
                if crate::effects_panel::colour(ui, &format!("comp-colour-{}", n.id), tl!("Colour"), &mut rgb) {
                    colour[..3].copy_from_slice(&rgb);
                    ch = true;
                }
                let mut a = colour[3] as f32 / 255.0;
                if num(ui, tl!("Opacity"), &mut a, 0.0..=1.0, 0.005) {
                    colour[3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
                    ch = true;
                }
            });
        }
        NodeKind::Output => {
            ui.weak(tl!("The frame: what is linked here is what the shot shows and exports."));
        }
    }
    (ch && k != n.kind).then_some(k)
}
