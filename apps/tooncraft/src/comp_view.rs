//! The compositing graph as a node view sees it: each node with its title, kind, ports and place,
//! the links between ports, which links may be made, and a catalogue of nodes to add. Edits come
//! back as [`ViewEdit`]s and become `edit_comp` commands ([`to_command`]), so every one is an undo
//! step.
//!
//! **The seam for the shared node editor.** The node canvas is the craft-ui node editor
//! (storytold/craft-libs#3337, not merged yet). Its `GraphSource` asks for exactly what
//! [`GraphModel`] gives (`NodeInfo` = [`ViewNode`], `Link` = [`ViewLink`], `Entry` =
//! [`ViewEntry`]) and its `Edit` is [`ViewEdit`]. When the pin moves to a craft-libs with the
//! editor, the bump implements `GraphSource` for [`GraphModel`] by these one-to-one maps and
//! shows the editor above the list in `comp_panel.rs`; nothing else changes. Until then the
//! Compositing panel draws the same model as a list.

use tooncraft_doc::comp::{CompGraph, CompLink, NodeKind, Placement};
use tooncraft_doc::{LayerId, Project};
use tooncraft_engine::CompEdit;
use tooncraft_fx::{Effect, EffectKind};

/// A node as the view shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewNode {
    pub id: u64,
    /// Its name (a layer node: the layer's name).
    pub title: String,
    /// What kind of node it is.
    pub kind: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub pos: Option<[f32; 2]>,
}

/// A link from an output port to an input port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ViewLink {
    pub from: u64,
    pub output: usize,
    pub to: u64,
    pub input: usize,
}

/// A kind of node to add.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewEntry {
    /// The catalogue id ([`kind_for`] turns it into a node).
    pub id: String,
    pub title: String,
    pub category: String,
}

/// An edit asked for in the view.
#[derive(Clone, Debug, PartialEq)]
pub enum ViewEdit {
    Add {
        kind: String,
        pos: [f32; 2],
    },
    Remove(u64),
    Link(ViewLink),
    Unlink {
        to: u64,
        input: usize,
    },
    #[expect(dead_code, reason = "the node canvas moves nodes; the list view has no positions to drag")]
    Move {
        node: u64,
        pos: [f32; 2],
    },
}

/// The shot's graph for the view.
pub struct GraphModel<'a> {
    pub project: &'a Project,
}

impl GraphModel<'_> {
    fn graph(&self) -> &CompGraph {
        &self.project.comp
    }

    pub fn nodes(&self) -> Vec<ViewNode> {
        self.graph()
            .nodes
            .iter()
            .map(|n| ViewNode {
                id: n.id,
                title: node_title(&n.kind, self.project),
                kind: kind_name(&n.kind),
                inputs: n.kind.inputs().iter().map(|i| input_name(i)).collect(),
                outputs: if n.kind.has_output() { vec![tl!("Picture").to_string()] } else { Vec::new() },
                pos: Some(n.pos),
            })
            .collect()
    }

    pub fn links(&self) -> Vec<ViewLink> {
        self.graph().links.iter().map(|l| ViewLink { from: l.from, output: 0, to: l.to, input: l.input }).collect()
    }

    pub fn can_link(&self, link: &ViewLink) -> bool {
        link.output == 0 && self.graph().can_link(&CompLink { from: link.from, to: link.to, input: link.input })
    }

    /// Layers first (each layer of the shot), then a colour, the combining nodes, a transform,
    /// every effect that works on a picture, and the output when there is none.
    pub fn catalog(&self) -> Vec<ViewEntry> {
        let p = self.project;
        let e = |id: String, title: String, category: &str| ViewEntry { id, title, category: category.to_string() };
        let mut out: Vec<ViewEntry> = p.layers.iter().map(|l| e(format!("layer:{}", l.id.0), l.name.clone(), tl!("Layers"))).collect();
        out.push(e("colour".into(), tl!("Colour").into(), tl!("Sources")));
        out.push(e("blend".into(), tl!("Blend").into(), tl!("Combine")));
        out.push(e("mask".into(), tl!("Mask").into(), tl!("Combine")));
        out.push(e("mask-luma".into(), tl!("Mask by brightness").into(), tl!("Combine")));
        out.push(e("transform".into(), tl!("Transform").into(), tl!("Move")));
        for k in EffectKind::catalogue(p.width(), p.height()).into_iter().filter(|k| !k.is_time()) {
            out.push(e(format!("effect:{}", k.id()), crate::effects_panel::effect_name(&k), tl!("Effects")));
        }
        if !self.graph().nodes.iter().any(|n| n.kind == NodeKind::Output) {
            out.push(e("output".into(), tl!("Output").into(), tl!("Output")));
        }
        out
    }
}

/// The node a catalogue id makes (`None`: no such entry).
pub fn kind_for(id: &str, p: &Project) -> Option<NodeKind> {
    if let Some(l) = id.strip_prefix("layer:") {
        let l: u64 = l.parse().ok()?;
        return p.layer_index(LayerId(l)).map(|_| NodeKind::Layer { layer: l });
    }
    if let Some(fx) = id.strip_prefix("effect:") {
        let mut k = EffectKind::catalogue(p.width(), p.height()).into_iter().find(|k| k.id() == fx && !k.is_time())?;
        // an effect that reads another layer starts on the first one (its Map input overrides it)
        if let (EffectKind::Displace { layer, .. } | EffectKind::MatteTone { layer, .. }, Some(first)) = (&mut k, p.layers.first()) {
            *layer = first.id.0;
        }
        return Some(NodeKind::Effect { effect: Effect::new(k) });
    }
    Some(match id {
        "colour" => NodeKind::Colour { colour: [255, 255, 255, 255] },
        "blend" => NodeKind::Blend { mode: tooncraft_doc::BlendMode::Normal, opacity: 1.0 },
        "mask" => NodeKind::Mask { invert: false, luma: false },
        "mask-luma" => NodeKind::Mask { invert: false, luma: true },
        "transform" => NodeKind::Transform { place: Placement::default(), keys: Vec::new() },
        "output" => NodeKind::Output,
        _ => return None,
    })
}

/// The command for a view edit (`None`: an unknown catalogue id).
pub fn to_command(edit: ViewEdit, p: &Project) -> Option<CompEdit> {
    Some(match edit {
        ViewEdit::Add { kind, pos } => CompEdit::AddNode { kind: kind_for(&kind, p)?, pos },
        ViewEdit::Remove(node) => CompEdit::RemoveNode { node },
        ViewEdit::Link(l) => CompEdit::Link { from: l.from, to: l.to, input: l.input },
        ViewEdit::Unlink { to, input } => CompEdit::Unlink { to, input },
        ViewEdit::Move { node, pos } => CompEdit::MoveNode { node, pos },
    })
}

/// Where a new node goes: right of the rightmost node, at the top.
pub fn next_pos(g: &CompGraph) -> [f32; 2] {
    let x = g.nodes.iter().map(|n| n.pos[0]).fold(f32::NEG_INFINITY, f32::max);
    if x.is_finite() { [(x + 220.0).min(1e6), 0.0] } else { [0.0, 0.0] }
}

/// What kind of node it is.
pub fn kind_name(k: &NodeKind) -> String {
    match k {
        NodeKind::Layer { .. } => tl!("Layer"),
        NodeKind::Effect { .. } => tl!("Effect"),
        NodeKind::Blend { .. } => tl!("Blend"),
        NodeKind::Mask { luma: false, .. } => tl!("Mask"),
        NodeKind::Mask { luma: true, .. } => tl!("Mask by brightness"),
        NodeKind::Transform { .. } => tl!("Transform"),
        NodeKind::Colour { .. } => tl!("Colour"),
        NodeKind::Output => tl!("Output"),
    }
    .to_string()
}

/// The node's name: a layer node's layer, an effect node's effect, otherwise its kind.
pub fn node_title(k: &NodeKind, p: &Project) -> String {
    match k {
        NodeKind::Layer { layer } => {
            p.layer_index(LayerId(*layer)).and_then(|i| p.layers.get(i)).map(|l| l.name.clone()).unwrap_or_else(|| tl!("Missing layer").to_string())
        }
        NodeKind::Effect { effect } => crate::effects_panel::effect_name(&effect.kind),
        k => kind_name(k),
    }
}

/// An input's name in the UI.
pub fn input_name(name: &str) -> String {
    match name {
        "Picture" => tl!("Picture"),
        "Background" => tl!("Background"),
        "Map" => tl!("Map"),
        "Back" => tl!("Back"),
        "Front" => tl!("Front"),
        "Matte" => tl!("Matte"),
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tooncraft_engine::{Command, Engine};

    fn shot() -> Engine {
        let mut e = Engine::new(Project::new("c", 64, 48, 24, 4).unwrap());
        e.apply(Command::AddLayer { name: "Top".into(), index: None }).unwrap();
        e
    }

    #[test]
    fn the_model_mirrors_the_graph_and_its_edits_become_undoable_commands() {
        let mut e = shot();
        e.apply(Command::EditComp { edit: CompEdit::FromLayers }).unwrap();
        let m = GraphModel { project: &e.project };
        let nodes = m.nodes();
        assert_eq!(nodes.len(), e.project.comp.nodes.len());
        let top = nodes.iter().find(|n| n.title == "Top").unwrap();
        assert!(top.inputs.is_empty() && top.outputs.len() == 1);
        let out = nodes.iter().find(|n| n.kind == "Output").unwrap();
        assert!(out.outputs.is_empty() && out.inputs == ["Picture"]);
        let out_id = out.id;
        assert_eq!(m.links().len(), e.project.comp.links.len());
        // the output is already there, so the catalogue leaves it out; every entry makes a node
        let cat = m.catalog();
        assert!(!cat.iter().any(|c| c.id == "output"));
        assert!(cat.iter().any(|c| c.id == "effect:blur") && !cat.iter().any(|c| c.id == "effect:motion_blur"), "time effects belong on layers");
        for c in &cat {
            assert!(kind_for(&c.id, &e.project).is_some(), "{}", c.id);
        }
        assert_eq!(kind_for("layer:9999", &e.project), None);
        assert_eq!(kind_for("nonsense", &e.project), None);
        // add a blur after the blend and link it to the output: commands, each undoable
        let before = e.project.comp.clone();
        let pos = next_pos(&e.project.comp);
        assert!(e.project.comp.nodes.iter().all(|n| n.pos[0] < pos[0]), "to the right of every node");
        let add = to_command(ViewEdit::Add { kind: "effect:blur".into(), pos }, &e.project).unwrap();
        e.apply(Command::EditComp { edit: add }).unwrap();
        let blur = e.project.comp.nodes.iter().map(|n| n.id).max().unwrap();
        let src = e.project.comp.source(out_id, 0).unwrap();
        let m = GraphModel { project: &e.project };
        assert!(m.can_link(&ViewLink { from: src, output: 0, to: blur, input: 0 }));
        assert!(!m.can_link(&ViewLink { from: blur, output: 0, to: blur, input: 0 }), "itself");
        assert!(!m.can_link(&ViewLink { from: src, output: 1, to: blur, input: 0 }), "one output");
        for edit in
            [ViewEdit::Link(ViewLink { from: src, output: 0, to: blur, input: 0 }), ViewEdit::Link(ViewLink { from: blur, output: 0, to: out_id, input: 0 })]
        {
            let c = to_command(edit, &e.project).unwrap();
            e.apply(Command::EditComp { edit: c }).unwrap();
        }
        assert_eq!(e.project.comp.source(out_id, 0), Some(blur));
        for _ in 0..3 {
            e.undo().unwrap();
        }
        assert_eq!(e.project.comp, before);
    }
}
