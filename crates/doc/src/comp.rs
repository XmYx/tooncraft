//! The compositing graph: an optional node graph that builds the frame from the layers instead of
//! stacking them bottom to top. Layer nodes give a layer's picture (its drawing through its
//! transform, its mask, matte and effects, at its opacity); effect nodes run one effect on their
//! input; blend nodes lay one picture over another in a blend mode; mask nodes keep a picture
//! inside (or outside) another's shape or brightness; transform nodes move, scale and turn a
//! picture (keyable); colour nodes give a solid colour; the output node is the frame. When the
//! graph is switched on and its output is linked, the compositor shows what it gives; otherwise
//! the layer stack. Any node's own picture can be built on its own ([`CompGraph::render_node`]),
//! for a viewer that shows one node.
//!
//! Effects that read other pictures take them from ports: light wrap from its `Background`
//! input, displace, matte tone and normal light from their `Map` input (or, with nothing linked
//! there, from the layer the effect names).
//!
//! The graph comes from files, so it is hostile: [`CompGraph::sanitized`] caps the nodes and
//! links, drops links to missing nodes or ports and links that would close a loop, and sanitizes
//! every effect. Evaluation visits each node at most once per frame and follows links only
//! backwards from the output, so it ends even on a damaged graph.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tooncraft_raster::{BlendMode, RgbaImage};

/// Most nodes in a graph.
pub const MAX_NODES: usize = 256;
/// Most links in a graph.
pub const MAX_LINKS: usize = 1024;
/// Most keys on a transform node.
pub const MAX_PLACE_KEYS: usize = 1024;

/// Where a transform node puts its picture: moved by `x`, `y` pixels, scaled by `scale_x`,
/// `scale_y` (negative flips) and turned `angle` degrees, about the middle of the frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default = "one")]
    pub scale_x: f32,
    #[serde(default = "one")]
    pub scale_y: f32,
    #[serde(default)]
    pub angle: f32,
}

impl Default for Placement {
    fn default() -> Placement {
        Placement { x: 0.0, y: 0.0, scale_x: 1.0, scale_y: 1.0, angle: 0.0 }
    }
}

impl Placement {
    /// Moves within ±1e5 pixels, scales within ±100, angles within ±3600 degrees; NaN is neutral.
    pub fn sanitized(self) -> Placement {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Placement {
            x: f(self.x, -1e5, 1e5, 0.0),
            y: f(self.y, -1e5, 1e5, 0.0),
            scale_x: f(self.scale_x, -100.0, 100.0, 1.0),
            scale_y: f(self.scale_y, -100.0, 100.0, 1.0),
            angle: f(self.angle, -3600.0, 3600.0, 0.0),
        }
    }

    fn lerp(&self, to: &Placement, t: f32) -> Placement {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Placement {
            x: m(self.x, to.x),
            y: m(self.y, to.y),
            scale_x: m(self.scale_x, to.scale_x),
            scale_y: m(self.scale_y, to.scale_y),
            angle: m(self.angle, to.angle),
        }
    }

    /// The map from the input picture to the output, for a frame of `size`.
    pub fn affine(&self, size: (u32, u32)) -> crate::Affine {
        let pivot = (size.0 as f32 / 2.0, size.1 as f32 / 2.0);
        crate::Affine::about(pivot, self.x, self.y, self.scale_x, self.scale_y, self.angle.to_radians())
    }
}

/// A transform node's placement at one frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaceKey {
    pub frame: u32,
    pub place: Placement,
}

/// The placement at `frame`: `place` without keys; with keys, a straight line between the keys
/// either side, held before the first and after the last.
pub fn placement_at(place: &Placement, keys: &[PlaceKey], frame: u32) -> Placement {
    let Some(first) = keys.first() else { return *place };
    if frame <= first.frame {
        return first.place;
    }
    let i = keys.partition_point(|k| k.frame <= frame);
    match (keys.get(i.wrapping_sub(1)), keys.get(i)) {
        (Some(a), Some(b)) if b.frame > a.frame => a.place.lerp(&b.place, (frame - a.frame) as f32 / (b.frame - a.frame) as f32),
        (Some(a), _) => a.place,
        _ => *place,
    }
}

/// Set (or replace) the key at `frame`; false when the node already holds [`MAX_PLACE_KEYS`].
pub fn set_place_key(keys: &mut Vec<PlaceKey>, frame: u32, place: Placement) -> bool {
    let place = place.sanitized();
    match keys.binary_search_by_key(&frame, |k| k.frame) {
        Ok(i) => {
            if let Some(k) = keys.get_mut(i) {
                k.place = place;
            }
            true
        }
        Err(i) if keys.len() < MAX_PLACE_KEYS => {
            keys.insert(i, PlaceKey { frame, place });
            true
        }
        Err(_) => false,
    }
}

fn sanitize_keys(keys: Vec<PlaceKey>) -> Vec<PlaceKey> {
    let mut keys: Vec<PlaceKey> = keys.into_iter().take(MAX_PLACE_KEYS).map(|k| PlaceKey { frame: k.frame, place: k.place.sanitized() }).collect();
    keys.sort_by_key(|k| k.frame);
    keys.dedup_by_key(|k| k.frame);
    keys
}

/// What a node does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeKind {
    /// A layer's picture (its id). No inputs.
    Layer { layer: u64 },
    /// One effect on the input picture.
    Effect { effect: tooncraft_fx::Effect },
    /// The front picture laid over the back one in `mode`, at `opacity`.
    Blend {
        #[serde(default)]
        mode: BlendMode,
        #[serde(default = "one")]
        opacity: f32,
    },
    /// The picture kept inside the matte's shape (or outside, with `invert`); with `luma`, by
    /// the matte's brightness instead of its coverage.
    Mask {
        #[serde(default)]
        invert: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        luma: bool,
    },
    /// The input moved, scaled and turned (see [`Placement`]); with `keys`, animated.
    Transform {
        #[serde(default)]
        place: Placement,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keys: Vec<PlaceKey>,
    },
    /// A solid colour over the whole frame (straight RGBA). No inputs.
    Colour { colour: [u8; 4] },
    /// The frame.
    Output,
}

fn one() -> f32 {
    1.0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Does this effect read a map picture (another layer's, or its `Map` input)?
fn reads_map(k: &tooncraft_fx::EffectKind) -> bool {
    use tooncraft_fx::EffectKind as K;
    matches!(k, K::Displace { .. } | K::MatteTone { .. } | K::NormalLight { .. })
}

/// The id an effect node gives the picture on its `Map` input (no layer has it).
const MAP_ID: u64 = u64::MAX;

/// Point an effect that reads a map at [`MAP_ID`], in its parameters and every key.
fn read_map_port(kind: &mut tooncraft_fx::EffectKind) {
    use tooncraft_fx::EffectKind as K;
    match kind {
        K::Displace { layer, .. } | K::MatteTone { layer, .. } => *layer = MAP_ID,
        K::NormalLight { normals, .. } => *normals = Some(MAP_ID),
        _ => {}
    }
}

impl NodeKind {
    /// The names of its inputs, top to bottom (the host translates them).
    pub fn inputs(&self) -> &'static [&'static str] {
        match self {
            NodeKind::Layer { .. } | NodeKind::Colour { .. } => &[],
            NodeKind::Effect { effect } => match (effect.kind.needs_below(), reads_map(&effect.kind)) {
                (false, false) => &["Picture"],
                (true, false) => &["Picture", "Background"],
                (false, true) => &["Picture", "Map"],
                (true, true) => &["Picture", "Background", "Map"],
            },
            NodeKind::Blend { .. } => &["Back", "Front"],
            NodeKind::Mask { .. } => &["Picture", "Matte"],
            NodeKind::Transform { .. } | NodeKind::Output => &["Picture"],
        }
    }

    /// The input named `name`, if it has one.
    pub fn input_named(&self, name: &str) -> Option<usize> {
        self.inputs().iter().position(|n| *n == name)
    }

    /// Does it have an output?
    pub fn has_output(&self) -> bool {
        !matches!(self, NodeKind::Output)
    }

    fn sanitized(self) -> NodeKind {
        match self {
            NodeKind::Effect { effect } => NodeKind::Effect { effect: effect.sanitized() },
            NodeKind::Blend { mode, opacity } => NodeKind::Blend { mode, opacity: if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 } },
            NodeKind::Transform { place, keys } => NodeKind::Transform { place: place.sanitized(), keys: sanitize_keys(keys) },
            k => k,
        }
    }
}

/// One node: its id, what it does and where it sits in the node view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompNode {
    pub id: u64,
    pub kind: NodeKind,
    #[serde(default)]
    pub pos: [f32; 2],
}

/// The output of `from` feeds input `input` of `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CompLink {
    pub from: u64,
    pub to: u64,
    pub input: usize,
}

/// The shot's compositing graph.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompGraph {
    /// Use the graph to build frames (off: the layer stack, as without a graph).
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub nodes: Vec<CompNode>,
    #[serde(default)]
    pub links: Vec<CompLink>,
}

/// Why a graph edit was refused.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CompError {
    #[error("a compositing graph holds at most {MAX_NODES} nodes")]
    TooManyNodes,
    #[error("a compositing graph holds at most {MAX_LINKS} links")]
    TooManyLinks,
    #[error("there is no node {0}")]
    NoNode(u64),
    #[error("that link would make a loop or joins ports that do not exist")]
    BadLink,
    #[error("the graph already has an output")]
    TwoOutputs,
}

impl CompGraph {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn node(&self, id: u64) -> Option<&CompNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Will frames be built by the graph (on, with a linked output)?
    pub fn active(&self) -> bool {
        self.enabled && self.output().is_some_and(|o| self.source(o, 0).is_some())
    }

    fn output(&self) -> Option<u64> {
        self.nodes.iter().find(|n| n.kind == NodeKind::Output).map(|n| n.id)
    }

    /// The node feeding input `input` of `to`.
    pub fn source(&self, to: u64, input: usize) -> Option<u64> {
        self.links.iter().find(|l| l.to == to && l.input == input).map(|l| l.from)
    }

    /// A fresh node id.
    fn next_id(&self) -> u64 {
        self.nodes.iter().map(|n| n.id).max().map_or(1, |m| m.saturating_add(1))
    }

    /// Add a node; returns its id.
    pub fn add(&mut self, kind: NodeKind, pos: [f32; 2]) -> Result<u64, CompError> {
        if self.nodes.len() >= MAX_NODES {
            return Err(CompError::TooManyNodes);
        }
        if kind == NodeKind::Output && self.output().is_some() {
            return Err(CompError::TwoOutputs);
        }
        let id = self.next_id();
        self.nodes.push(CompNode { id, kind: kind.sanitized(), pos: finite_pos(pos) });
        Ok(id)
    }

    /// Remove a node and its links.
    pub fn remove(&mut self, id: u64) -> Result<(), CompError> {
        let before = self.nodes.len();
        self.nodes.retain(|n| n.id != id);
        if self.nodes.len() == before {
            return Err(CompError::NoNode(id));
        }
        self.links.retain(|l| l.from != id && l.to != id);
        Ok(())
    }

    /// Would `link` join an existing output to an existing input without closing a loop?
    pub fn can_link(&self, link: &CompLink) -> bool {
        let (Some(from), Some(to)) = (self.node(link.from), self.node(link.to)) else { return false };
        if link.from == link.to || !from.kind.has_output() || link.input >= to.kind.inputs().len() {
            return false;
        }
        // a loop: `to` already feeds `from`
        !self.feeds(link.to, link.from)
    }

    /// Does `a` feed `b`, directly or through other nodes? Each node is visited once.
    fn feeds(&self, a: u64, b: u64) -> bool {
        let mut stack = vec![b];
        let mut seen = std::collections::HashSet::new();
        while let Some(n) = stack.pop() {
            if n == a {
                return true;
            }
            if !seen.insert(n) {
                continue;
            }
            stack.extend(self.links.iter().filter(|l| l.to == n).map(|l| l.from));
        }
        false
    }

    /// Make the link; it replaces any link into the same input.
    pub fn link(&mut self, link: CompLink) -> Result<(), CompError> {
        if !self.can_link(&link) {
            return Err(CompError::BadLink);
        }
        self.links.retain(|l| !(l.to == link.to && l.input == link.input));
        if self.links.len() >= MAX_LINKS {
            return Err(CompError::TooManyLinks);
        }
        self.links.push(link);
        Ok(())
    }

    /// Take away the link into `input` of `to`; true if there was one.
    pub fn unlink(&mut self, to: u64, input: usize) -> bool {
        let before = self.links.len();
        self.links.retain(|l| !(l.to == to && l.input == input));
        self.links.len() != before
    }

    /// Move a node in the node view.
    pub fn place(&mut self, id: u64, pos: [f32; 2]) -> Result<(), CompError> {
        let n = self.nodes.iter_mut().find(|n| n.id == id).ok_or(CompError::NoNode(id))?;
        n.pos = finite_pos(pos);
        Ok(())
    }

    /// Change what a node does. Links into it follow their input by name (an effect's `Map`
    /// stays its `Map` when the new effect has one); inputs the new kind lacks lose their links.
    pub fn set_kind(&mut self, id: u64, kind: NodeKind) -> Result<(), CompError> {
        if kind == NodeKind::Output && self.output().is_some_and(|o| o != id) {
            return Err(CompError::TwoOutputs);
        }
        let n = self.nodes.iter_mut().find(|n| n.id == id).ok_or(CompError::NoNode(id))?;
        let old = n.kind.inputs();
        n.kind = kind.sanitized();
        let (new, output) = (n.kind.inputs(), n.kind.has_output());
        let mut links = Vec::with_capacity(self.links.len());
        for mut l in std::mem::take(&mut self.links) {
            if l.from == id && !output {
                continue;
            }
            if l.to == id {
                match old.get(l.input).and_then(|name| new.iter().position(|n| n == name)) {
                    Some(i) => l.input = i,
                    None => continue,
                }
            }
            links.push(l);
        }
        self.links = links;
        Ok(())
    }

    /// A graph that gives the same frame as the layer stack: a layer node for each layer, laid
    /// over each other bottom to top, into the output. A starting point the user then rewires.
    pub fn from_layers(p: &crate::Project) -> CompGraph {
        let mut g = CompGraph { enabled: true, ..Default::default() };
        let mut below: Option<u64> = None;
        for (i, l) in p.layers.iter().enumerate().take(MAX_NODES / 2 - 1) {
            let y = i as f32 * 90.0;
            let Ok(node) = g.add(NodeKind::Layer { layer: l.id.0 }, [0.0, y]) else { break };
            below = Some(match below {
                None => node,
                Some(b) => {
                    let Ok(blend) = g.add(NodeKind::Blend { mode: BlendMode::Normal, opacity: 1.0 }, [220.0, y]) else { break };
                    let _ = g.link(CompLink { from: b, to: blend, input: 0 });
                    let _ = g.link(CompLink { from: node, to: blend, input: 1 });
                    blend
                }
            });
        }
        if let (Ok(out), Some(b)) = (g.add(NodeKind::Output, [440.0, 0.0]), below) {
            let _ = g.link(CompLink { from: b, to: out, input: 0 });
        }
        g
    }

    /// Every number clamped, at most [`MAX_NODES`] nodes with unique ids and one output, at
    /// most [`MAX_LINKS`] links between existing ports, none closing a loop.
    pub fn sanitized(self) -> CompGraph {
        let mut out = CompGraph { enabled: self.enabled, ..Default::default() };
        let mut has_output = false;
        for n in self.nodes.into_iter().take(MAX_NODES) {
            if out.node(n.id).is_some() || (n.kind == NodeKind::Output && has_output) {
                continue;
            }
            has_output |= n.kind == NodeKind::Output;
            out.nodes.push(CompNode { id: n.id, kind: n.kind.sanitized(), pos: finite_pos(n.pos) });
        }
        for l in self.links.into_iter().take(MAX_LINKS) {
            let _ = out.link(l);
        }
        out
    }

    /// The nodes the output reads, directly or through others (each once, the output itself
    /// left out), and how many links from each of them those nodes and the output read.
    fn reachable(&self) -> HashMap<u64, usize> {
        match self.output() {
            Some(out) => self.reachable_from(out),
            None => HashMap::new(),
        }
    }

    /// [`CompGraph::reachable`] from any node.
    fn reachable_from(&self, out: u64) -> HashMap<u64, usize> {
        let mut uses: HashMap<u64, usize> = HashMap::new();
        let mut stack = vec![out];
        let mut seen = std::collections::HashSet::new();
        while let Some(n) = stack.pop() {
            if !seen.insert(n) {
                continue;
            }
            for l in self.links.iter().filter(|l| l.to == n) {
                *uses.entry(l.from).or_insert(0) += 1;
                stack.push(l.from);
            }
        }
        uses
    }

    /// Can a frame of `size` be built within [`MAX_GRAPH_BYTES`], even if every node the output
    /// reads held its picture at once? When not, the compositor uses the layer stack.
    pub fn fits(&self, size: (u32, u32)) -> bool {
        let frame = size.0 as u64 * size.1 as u64 * 4;
        let uses = self.reachable();
        // the nodes' pictures, the maps effects read from layers, plus the one being built
        let pictures = (uses.len() as u64).saturating_add(self.layer_maps(uses.keys().copied())).saturating_add(1);
        pictures.saturating_mul(frame) <= MAX_GRAPH_BYTES
    }

    /// How many of `nodes` are effects that may read a map picture from a layer (their `Map`
    /// input unlinked): each holds one more picture while it runs.
    fn layer_maps(&self, nodes: impl Iterator<Item = u64>) -> u64 {
        nodes
            .filter(|id| match self.node(*id).map(|n| &n.kind) {
                Some(k @ NodeKind::Effect { .. }) => k.input_named("Map").is_some_and(|i| self.source(*id, i).is_none()),
                _ => false,
            })
            .count() as u64
    }

    /// Build the frame: `layer(id)` gives a layer's picture (the whole canvas, premultiplied),
    /// `None` when there is no such layer. `None` when the graph is not active or would not fit
    /// in [`MAX_GRAPH_BYTES`] (see [`CompGraph::fits`]); the compositor then uses the layer stack.
    /// Each node's picture is kept only until the last node that reads it has.
    pub fn render(&self, frame: u32, size: (u32, u32), layer: &dyn Fn(u64) -> Option<RgbaImage>) -> Option<RgbaImage> {
        if !self.active() || !self.fits(size) {
            return None;
        }
        let out = self.output()?;
        let src = self.source(out, 0)?;
        let mut ev = Eval { graph: self, frame, size, layer, uses: self.reachable(), done: HashMap::new() };
        Some(ev.take(src, 0))
    }

    /// One node's own picture at `frame` (the output node's is what feeds it), whether or not
    /// the graph is switched on: for a viewer that shows one node. `None` when there is no such
    /// node or it would not fit in [`MAX_GRAPH_BYTES`].
    pub fn render_node(&self, node: u64, frame: u32, size: (u32, u32), layer: &dyn Fn(u64) -> Option<RgbaImage>) -> Option<RgbaImage> {
        let n = self.node(node)?;
        let frame_bytes = size.0 as u64 * size.1 as u64 * 4;
        let uses = self.reachable_from(node);
        let maps = self.layer_maps(uses.keys().copied().chain(std::iter::once(node)));
        if (uses.len() as u64).saturating_add(maps).saturating_add(1).saturating_mul(frame_bytes) > MAX_GRAPH_BYTES {
            return None;
        }
        let mut ev = Eval { graph: self, frame, size, layer, uses, done: HashMap::new() };
        Some(match n.kind {
            NodeKind::Output => ev.input(node, 0, 0),
            _ => ev.build(node, 0),
        })
    }
}

/// Most bytes of node pictures one frame of the graph may need (when more, the layer stack is
/// used).
pub const MAX_GRAPH_BYTES: u64 = 4 << 30;

/// One frame's evaluation: the pictures made so far, each with how many reads are left.
struct Eval<'a> {
    graph: &'a CompGraph,
    frame: u32,
    size: (u32, u32),
    layer: &'a dyn Fn(u64) -> Option<RgbaImage>,
    /// Reads left of each node's picture (links from it into the nodes being built).
    uses: HashMap<u64, usize>,
    done: HashMap<u64, RgbaImage>,
}

impl Eval<'_> {
    fn blank(&self) -> RgbaImage {
        RgbaImage::transparent(self.size.0, self.size.1)
    }

    /// Node `id`'s picture for one reader: moved out at its last read, copied before.
    fn take(&mut self, id: u64, depth: usize) -> RgbaImage {
        if !self.done.contains_key(&id) {
            let img = self.build(id, depth);
            self.done.insert(id, img);
        }
        let left = self.uses.get(&id).copied().unwrap_or(1);
        if left <= 1 {
            self.uses.remove(&id);
            self.done.remove(&id).unwrap_or_else(|| self.blank())
        } else {
            self.uses.insert(id, left - 1);
            self.done.get(&id).cloned().unwrap_or_else(|| self.blank())
        }
    }

    fn input(&mut self, id: u64, i: usize, depth: usize) -> RgbaImage {
        match self.graph.source(id, i) {
            Some(s) => self.take(s, depth + 1),
            None => self.blank(),
        }
    }

    fn build(&mut self, id: u64, depth: usize) -> RgbaImage {
        // links never close a loop (sanitized), and the depth cap ends a damaged graph anyway
        if depth > MAX_NODES {
            return self.blank();
        }
        match self.graph.node(id).map(|n| n.kind.clone()) {
            Some(NodeKind::Layer { layer: l }) => (self.layer)(l).filter(|i| (i.width, i.height) == self.size).unwrap_or_else(|| self.blank()),
            Some(NodeKind::Effect { mut effect }) => {
                let kind = NodeKind::Effect { effect: effect.clone() };
                let mut img = self.input(id, 0, depth);
                let below = kind.input_named("Background").map(|i| self.input(id, i, depth));
                // the map: the `Map` input when linked, else the layer the effect names
                let map = match kind.input_named("Map") {
                    Some(i) if self.graph.source(id, i).is_some() => {
                        read_map_port(&mut effect.kind);
                        effect.keys.iter_mut().for_each(|k| read_map_port(&mut k.value));
                        Some((MAP_ID, self.input(id, i, depth)))
                    }
                    Some(_) => {
                        effect.at(self.frame).source_layer().and_then(|l| (self.layer)(l).filter(|i| (i.width, i.height) == self.size).map(|img| (l, img)))
                    }
                    None => None,
                };
                let layers: Vec<(u64, RgbaImage)> = map.into_iter().collect();
                let inputs = tooncraft_fx::Inputs { below: below.as_ref(), layers: &layers };
                tooncraft_fx::apply_stack_with(&mut img, (0, 0), std::slice::from_ref(&effect), self.frame, inputs);
                img
            }
            Some(NodeKind::Blend { mode, opacity }) => {
                let mut back = self.input(id, 0, depth);
                let front = self.input(id, 1, depth);
                back.composite(&front, mode, opacity);
                back
            }
            Some(NodeKind::Transform { place, keys }) => {
                let img = self.input(id, 0, depth);
                transformed(&img, &placement_at(&place, &keys, self.frame).affine(self.size))
            }
            Some(NodeKind::Colour { colour }) => RgbaImage::filled(self.size.0, self.size.1, tooncraft_raster::premultiply(colour)),
            Some(NodeKind::Mask { invert, luma }) => {
                let mut img = self.input(id, 0, depth);
                let matte = self.input(id, 1, depth);
                for (d, s) in img.data.as_chunks_mut::<4>().0.iter_mut().zip(matte.data.as_chunks::<4>().0.iter()) {
                    // premultiplied, so the brightness is already weighted by coverage
                    let m = if luma { ((s[0] as u32 * 54 + s[1] as u32 * 183 + s[2] as u32 * 19 + 128) >> 8).min(255) as u8 } else { s[3] };
                    let k = if invert { 255 - m } else { m };
                    if k < 255 {
                        *d = tooncraft_raster::scale_alpha(*d, k);
                    }
                }
                img
            }
            Some(NodeKind::Output) | None => self.blank(),
        }
    }
}

/// `img` drawn through `t` (input pixels → output pixels) onto a transparent picture of its size.
fn transformed(img: &RgbaImage, t: &crate::Affine) -> RgbaImage {
    if t.is_identity(1e-6) {
        return img.clone();
    }
    let mut out = RgbaImage::transparent(img.width, img.height);
    let Some(inv) = t.inverse().filter(|i| i.is_finite()) else { return out };
    let w = img.width as usize;
    for (i, d) in out.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % w.max(1)) as f32 + 0.5, (i / w.max(1)) as f32 + 0.5);
        let (sx, sy) = inv.apply(x, y);
        *d = tooncraft_raster::sample_bilinear(img, sx, sy);
    }
    out
}

fn finite_pos(p: [f32; 2]) -> [f32; 2] {
    p.map(|v| if v.is_finite() { v.clamp(-1e6, 1e6) } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(c: [u8; 4]) -> RgbaImage {
        RgbaImage::filled(4, 4, c)
    }

    fn blur() -> NodeKind {
        NodeKind::Effect { effect: tooncraft_fx::Effect::new(tooncraft_fx::EffectKind::Blur { radius: 1.0 }) }
    }

    #[test]
    fn links_refuse_loops_and_bad_ports() {
        let mut g = CompGraph::default();
        let a = g.add(NodeKind::Layer { layer: 1 }, [0.0, 0.0]).unwrap();
        let fx = g.add(blur(), [0.0, 0.0]).unwrap();
        let out = g.add(NodeKind::Output, [0.0, 0.0]).unwrap();
        assert_eq!(g.add(NodeKind::Output, [0.0, 0.0]), Err(CompError::TwoOutputs));
        g.link(CompLink { from: a, to: fx, input: 0 }).unwrap();
        g.link(CompLink { from: fx, to: out, input: 0 }).unwrap();
        assert_eq!(g.link(CompLink { from: fx, to: fx, input: 0 }), Err(CompError::BadLink), "itself");
        assert_eq!(g.link(CompLink { from: a, to: fx, input: 3 }), Err(CompError::BadLink), "no such input");
        assert_eq!(g.link(CompLink { from: out, to: fx, input: 0 }), Err(CompError::BadLink), "the output has no output");
        let fx2 = g.add(blur(), [0.0, 0.0]).unwrap();
        g.link(CompLink { from: fx, to: fx2, input: 0 }).unwrap();
        // fx feeds fx2, so fx2 → fx would close a loop
        assert_eq!(g.link(CompLink { from: fx2, to: fx, input: 0 }), Err(CompError::BadLink));
        g.enabled = true;
        assert!(g.active());
        g.remove(fx).unwrap();
        assert!(g.links.iter().all(|l| l.from != fx && l.to != fx));
        assert!(!g.active(), "the output lost its source");
    }

    #[test]
    fn blends_masks_and_effects_build_the_frame() {
        let mut g = CompGraph { enabled: true, ..Default::default() };
        let red = g.add(NodeKind::Layer { layer: 1 }, [0.0, 0.0]).unwrap();
        let blue = g.add(NodeKind::Layer { layer: 2 }, [0.0, 0.0]).unwrap();
        let blend = g.add(NodeKind::Blend { mode: BlendMode::Normal, opacity: 0.5 }, [0.0, 0.0]).unwrap();
        let out = g.add(NodeKind::Output, [0.0, 0.0]).unwrap();
        g.link(CompLink { from: red, to: blend, input: 0 }).unwrap();
        g.link(CompLink { from: blue, to: blend, input: 1 }).unwrap();
        g.link(CompLink { from: blend, to: out, input: 0 }).unwrap();
        let layer = |id: u64| match id {
            1 => Some(picture([255, 0, 0, 255])),
            2 => Some(picture([0, 0, 255, 255])),
            _ => None,
        };
        let img = g.render(0, (4, 4), &layer).unwrap();
        let p = img.pixel(1, 1);
        assert!(p[0] > 100 && p[2] > 100 && p[3] == 255, "half blue over red: {p:?}");
        // a mask by a missing layer keeps nothing
        let mask = g.add(NodeKind::Mask { invert: false, luma: false }, [0.0, 0.0]).unwrap();
        let gone = g.add(NodeKind::Layer { layer: 99 }, [0.0, 0.0]).unwrap();
        g.link(CompLink { from: blend, to: mask, input: 0 }).unwrap();
        g.link(CompLink { from: gone, to: mask, input: 1 }).unwrap();
        g.link(CompLink { from: mask, to: out, input: 0 }).unwrap();
        assert_eq!(g.render(0, (4, 4), &layer).unwrap().pixel(1, 1)[3], 0);
        g.set_kind(mask, NodeKind::Mask { invert: true, luma: false }).unwrap();
        assert_eq!(g.render(0, (4, 4), &layer).unwrap().pixel(1, 1)[3], 255, "inverted: everything kept");
        g.enabled = false;
        assert!(g.render(0, (4, 4), &layer).is_none(), "switched off: the layer stack");
    }

    #[test]
    fn hostile_graphs_are_cleaned_and_end() {
        // duplicate ids, two outputs, loops, links to nowhere, too many nodes
        let mut nodes: Vec<CompNode> = (0..MAX_NODES as u64 + 50)
            .map(|i| CompNode { id: i % 300, kind: NodeKind::Blend { mode: BlendMode::Normal, opacity: f32::NAN }, pos: [f32::INFINITY, 0.0] })
            .collect();
        nodes.insert(0, CompNode { id: 500, kind: NodeKind::Output, pos: [0.0, 0.0] });
        nodes.push(CompNode { id: 1000, kind: NodeKind::Output, pos: [0.0, 0.0] });
        let links = vec![
            CompLink { from: 1, to: 2, input: 0 },
            CompLink { from: 2, to: 1, input: 0 },
            CompLink { from: 7, to: 7, input: 1 },
            CompLink { from: 3, to: 4242, input: 0 },
            CompLink { from: 2, to: 500, input: 0 },
        ];
        let g = CompGraph { enabled: true, nodes, links }.sanitized();
        assert!(g.nodes.len() <= MAX_NODES);
        assert_eq!(g.nodes.iter().filter(|n| n.kind == NodeKind::Output).count(), 1);
        assert!(g.nodes.iter().all(|n| n.pos[0].is_finite()));
        assert!(g.nodes.iter().all(|n| !matches!(n.kind, NodeKind::Blend { opacity, .. } if !opacity.is_finite())));
        assert_eq!(g.links.len(), 2, "the loop's second half, the self link and the dangling one are gone: {:?}", g.links);
        let img = g.render(0, (2, 2), &|_| None).unwrap();
        assert_eq!(img.data.len(), 16);
    }

    #[test]
    fn pictures_are_freed_after_their_last_reader_and_big_graphs_fall_back() {
        // one layer read by a chain of 100 blends (each also reading the layer): a fan-out
        let mut g = CompGraph { enabled: true, ..Default::default() };
        let l = g.add(NodeKind::Layer { layer: 1 }, [0.0, 0.0]).unwrap();
        let mut last = l;
        for _ in 0..100 {
            let b = g.add(NodeKind::Blend { mode: BlendMode::Normal, opacity: 0.5 }, [0.0, 0.0]).unwrap();
            g.link(CompLink { from: last, to: b, input: 0 }).unwrap();
            g.link(CompLink { from: l, to: b, input: 1 }).unwrap();
            last = b;
        }
        let out = g.add(NodeKind::Output, [0.0, 0.0]).unwrap();
        g.link(CompLink { from: last, to: out, input: 0 }).unwrap();
        let uses = g.reachable();
        assert_eq!(uses.get(&l), Some(&101), "the layer is read by every blend and the first");
        let calls = std::cell::Cell::new(0);
        let layer = |_: u64| {
            calls.set(calls.get() + 1);
            Some(picture([255, 0, 0, 255]))
        };
        let img = g.render(0, (4, 4), &layer).unwrap();
        assert_eq!(img.pixel(0, 0), [255, 0, 0, 255]);
        assert_eq!(calls.get(), 1, "the layer's picture is made once and shared");
        // a frame too big for the budget: the graph steps aside for the layer stack
        assert!(g.fits((64, 64)));
        assert!(!g.fits((16384, 16384)), "102 pictures of 1 GiB each");
        assert!(g.render(0, (16384, 16384), &|_| None).is_none());
    }

    fn effect(kind: tooncraft_fx::EffectKind) -> NodeKind {
        NodeKind::Effect { effect: tooncraft_fx::Effect::new(kind) }
    }

    /// A graph of `source` → `node` → output, with `extra` linked into `node`'s other inputs.
    fn chain(node: NodeKind, extra: &[(usize, NodeKind)]) -> (CompGraph, u64) {
        let mut g = CompGraph { enabled: true, ..Default::default() };
        let src = g.add(NodeKind::Layer { layer: 1 }, [0.0, 0.0]).unwrap();
        let n = g.add(node, [0.0, 0.0]).unwrap();
        let out = g.add(NodeKind::Output, [0.0, 0.0]).unwrap();
        g.link(CompLink { from: src, to: n, input: 0 }).unwrap();
        for (input, k) in extra {
            let e = g.add(k.clone(), [0.0, 0.0]).unwrap();
            g.link(CompLink { from: e, to: n, input: *input }).unwrap();
        }
        g.link(CompLink { from: n, to: out, input: 0 }).unwrap();
        (g, n)
    }

    #[test]
    fn transforms_move_and_animate_the_picture() {
        // a 1-pixel dot in the corner of an 8×8 frame
        let dot = || {
            let mut i = RgbaImage::transparent(8, 8);
            i.data[..4].copy_from_slice(&[255, 0, 0, 255]);
            Some(i)
        };
        let moved = Placement { x: 3.0, y: 2.0, ..Default::default() };
        let (mut g, n) = chain(NodeKind::Transform { place: moved, keys: vec![] }, &[]);
        let img = g.render(0, (8, 8), &|_| dot()).unwrap();
        assert_eq!(img.pixel(3, 2), [255, 0, 0, 255], "moved by 3, 2");
        assert_eq!(img.pixel(0, 0)[3], 0);
        // keys: from no move at frame 0 to 4 across at frame 4; halfway at frame 2
        let mut keys = Vec::new();
        assert!(set_place_key(&mut keys, 4, Placement { x: 4.0, ..Default::default() }));
        assert!(set_place_key(&mut keys, 0, Placement::default()));
        assert_eq!(keys.iter().map(|k| k.frame).collect::<Vec<_>>(), [0, 4], "kept in frame order");
        g.set_kind(n, NodeKind::Transform { place: Placement::default(), keys }).unwrap();
        assert_eq!(g.render(2, (8, 8), &|_| dot()).unwrap().pixel(2, 0), [255, 0, 0, 255]);
        assert_eq!(g.render(99, (8, 8), &|_| dot()).unwrap().pixel(4, 0), [255, 0, 0, 255], "held after the last key");
        // a flat scale draws nothing rather than failing
        let flat = Placement { scale_x: 0.0, ..Default::default() };
        g.set_kind(n, NodeKind::Transform { place: flat, keys: vec![] }).unwrap();
        assert!(g.render(0, (8, 8), &|_| dot()).unwrap().data.iter().all(|v| *v == 0));
    }

    #[test]
    fn hostile_placements_are_clamped() {
        let p = Placement { x: f32::NAN, y: f32::INFINITY, scale_x: 1e30, scale_y: f32::NEG_INFINITY, angle: -1e9 }.sanitized();
        assert_eq!(p, Placement { x: 0.0, y: 0.0, scale_x: 100.0, scale_y: 1.0, angle: -3600.0 });
        let keys = (0..MAX_PLACE_KEYS as u32 + 10).rev().map(|frame| PlaceKey { frame: frame / 2, place: Placement::default() }).collect();
        let NodeKind::Transform { keys, .. } = (NodeKind::Transform { place: Placement::default(), keys }).sanitized() else { panic!("a transform") };
        assert!(keys.len() <= MAX_PLACE_KEYS && keys.windows(2).all(|w| w[0].frame < w[1].frame), "capped, sorted, one key a frame");
        let mut full: Vec<PlaceKey> = (0..MAX_PLACE_KEYS as u32).map(|frame| PlaceKey { frame, place: Placement::default() }).collect();
        assert!(!set_place_key(&mut full, 5000, Placement::default()), "full");
        assert!(set_place_key(&mut full, 3, Placement { x: 1.0, ..Default::default() }), "replacing is still fine");
    }

    #[test]
    fn colour_nodes_and_brightness_mattes() {
        // half-grey colour as the matte: by brightness half the picture stays, by coverage all of it
        let grey = NodeKind::Colour { colour: [128, 128, 128, 255] };
        let (mut g, n) = chain(NodeKind::Mask { invert: false, luma: true }, &[(1, grey)]);
        let layer = |_: u64| Some(picture([255, 255, 255, 255]));
        let a = g.render(0, (4, 4), &layer).unwrap().pixel(0, 0)[3];
        assert!((120..=136).contains(&a), "half kept by brightness: {a}");
        g.set_kind(n, NodeKind::Mask { invert: false, luma: false }).unwrap();
        assert_eq!(g.render(0, (4, 4), &layer).unwrap().pixel(0, 0)[3], 255, "the colour covers everything");
        // a colour node premultiplies its straight colour
        let mut c = CompGraph { enabled: true, ..Default::default() };
        let col = c.add(NodeKind::Colour { colour: [255, 0, 0, 128] }, [0.0, 0.0]).unwrap();
        let out = c.add(NodeKind::Output, [0.0, 0.0]).unwrap();
        c.link(CompLink { from: col, to: out, input: 0 }).unwrap();
        assert_eq!(c.render(0, (2, 2), &|_| None).unwrap().pixel(1, 1), [128, 0, 0, 128]);
        assert!(NodeKind::Colour { colour: [0; 4] }.inputs().is_empty());
    }

    #[test]
    fn effects_read_their_background_and_map_inputs() {
        use tooncraft_fx::EffectKind as K;
        // light wrap has a background input; without one it does nothing
        let wrap = effect(K::LightWrap { radius: 2.0, intensity: 2.0 });
        assert_eq!(wrap.inputs(), ["Picture", "Background"]);
        let displace = effect(K::Displace { layer: 7, amount_x: 2.0, amount_y: 0.0, brightness: false });
        assert_eq!(displace.input_named("Map"), Some(1));
        assert_eq!(blur().inputs(), ["Picture"]);
        // a square of red in the middle of a 16×16 frame
        let square = || {
            let mut i = RgbaImage::transparent(16, 16);
            for y in 6..10 {
                for x in 6..10 {
                    let o = (y * 16 + x) * 4;
                    i.data[o..o + 4].copy_from_slice(&[255, 0, 0, 255]);
                }
            }
            Some(i)
        };
        let white = NodeKind::Colour { colour: [255, 255, 255, 255] };
        let (g, _) = chain(wrap.clone(), &[(1, white)]);
        let lit = g.render(0, (16, 16), &|_| square()).unwrap().pixel(6, 6);
        let (g, _) = chain(wrap, &[]);
        let dark = g.render(0, (16, 16), &|_| square()).unwrap().pixel(6, 6);
        assert!(lit[1] > dark[1], "the white background bleeds into the edge: {lit:?} vs {dark:?}");
        // displace by a linked map (full red: the most to the right) moves the picture
        let right = NodeKind::Colour { colour: [255, 128, 0, 255] };
        let only_1 = |id: u64| if id == 1 { square() } else { None };
        let (g, _) = chain(displace.clone(), &[(1, right)]);
        let moved = g.render(0, (16, 16), &only_1).unwrap();
        let (g, _) = chain(displace.clone(), &[]);
        let still = g.render(0, (16, 16), &only_1).unwrap();
        assert_ne!(moved.data, still.data, "the map input moves it");
        assert_eq!(still.data, square().unwrap().data, "no map and no layer 7: unchanged");
        // with nothing linked, the effect reads the layer it names
        let by_layer = |id: u64| match id {
            7 => Some(RgbaImage::filled(16, 16, [255, 128, 0, 255])),
            _ => square(),
        };
        assert_eq!(g.render(0, (16, 16), &by_layer).unwrap().data, moved.data, "layer 7 as the map, the same move");
    }

    #[test]
    fn changing_a_node_keeps_links_by_input_name() {
        use tooncraft_fx::EffectKind as K;
        // displace (Picture, Map) → light wrap (Picture, Background): the map link goes, the
        // picture stays; light wrap → matte tone (Picture, Map): the background link goes
        let displace = effect(K::Displace { layer: 7, amount_x: 2.0, amount_y: 0.0, brightness: false });
        let (mut g, n) = chain(displace, &[(1, NodeKind::Colour { colour: [255, 0, 0, 255] })]);
        assert!(g.source(n, 1).is_some());
        g.set_kind(n, effect(K::LightWrap { radius: 2.0, intensity: 1.0 })).unwrap();
        assert!(g.source(n, 0).is_some(), "Picture kept");
        assert_eq!(g.source(n, 1), None, "a Map is not a Background");
        let bg = g.add(NodeKind::Colour { colour: [0; 4] }, [0.0, 0.0]).unwrap();
        g.link(CompLink { from: bg, to: n, input: 1 }).unwrap();
        let tone = effect(K::MatteTone { layer: 7, colour: [0, 0, 0], amount: 1.0, offset_x: 0.0, offset_y: 0.0, softness: 0.0, highlight: false });
        g.set_kind(n, tone.clone()).unwrap();
        assert_eq!(g.source(n, 1), None, "a Background is not a Map");
        // matte tone → displace: Map to Map
        g.link(CompLink { from: bg, to: n, input: 1 }).unwrap();
        g.set_kind(n, effect(K::Displace { layer: 7, amount_x: 1.0, amount_y: 0.0, brightness: false })).unwrap();
        assert_eq!(g.source(n, 1), Some(bg), "Map follows Map");
        // an effect that reads a layer's map counts that picture in the memory budget
        let (g, _) = chain(tone, &[]);
        let one_less = (MAX_GRAPH_BYTES / 4 / 4) as u32; // four pictures of this many pixels fit
        let size = (one_less, 1);
        assert!(g.reachable().len() == 2 && g.layer_maps(g.reachable().keys().copied()) == 1);
        assert!(g.fits(size), "layer + effect + map + the frame: four pictures");
        assert!(!g.fits((one_less + 1, 1)), "one pixel more and the map no longer fits");
    }

    #[test]
    fn graphs_saved_before_ports_and_new_nodes_still_load() {
        // a pass-3 graph: a mask with only `invert`, an effect with one input, no transform keys
        let json = r#"{"enabled":true,"nodes":[
            {"id":1,"kind":{"type":"layer","layer":1},"pos":[0,0]},
            {"id":2,"kind":{"type":"effect","effect":{"kind":{"type":"blur","radius":1.0}}},"pos":[0,0]},
            {"id":3,"kind":{"type":"mask","invert":true}},
            {"id":4,"kind":{"type":"output"}}],
            "links":[{"from":1,"to":2,"input":0},{"from":2,"to":3,"input":0},{"from":3,"to":4,"input":0}]}"#;
        let g: CompGraph = serde_json::from_str::<CompGraph>(json).unwrap().sanitized();
        assert_eq!(g.node(3).map(|n| &n.kind), Some(&NodeKind::Mask { invert: true, luma: false }));
        assert_eq!(g.links.len(), 3);
        assert!(g.active());
        // no matte linked, inverted: everything is kept
        let img = g.render(0, (4, 4), &|_| Some(picture([255, 0, 0, 255]))).unwrap();
        assert_eq!(img.pixel(1, 1)[3], 255);
    }

    #[test]
    fn any_node_can_be_viewed_on_its_own() {
        let (mut g, n) = chain(NodeKind::Blend { mode: BlendMode::Normal, opacity: 1.0 }, &[(1, NodeKind::Colour { colour: [0, 0, 255, 255] })]);
        g.enabled = false;
        let layer = |_: u64| Some(picture([255, 0, 0, 255]));
        assert_eq!(g.render_node(n, 0, (4, 4), &layer).unwrap().pixel(0, 0), [0, 0, 255, 255], "switched off, still viewable");
        let src = g.source(n, 0).unwrap();
        assert_eq!(g.render_node(src, 0, (4, 4), &layer).unwrap().pixel(0, 0), [255, 0, 0, 255]);
        let out = g.output().unwrap();
        assert_eq!(g.render_node(out, 0, (4, 4), &layer).unwrap().pixel(0, 0), [0, 0, 255, 255], "the output shows what feeds it");
        assert!(g.render_node(4242, 0, (4, 4), &layer).is_none());
        assert!(g.render_node(n, 0, (32768, 32768), &layer).is_none(), "three pictures of 4 GiB each");
    }
}
