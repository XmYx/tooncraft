//! The docked workspace, on the suite's dock (`craft_behavior::dock` shown by
//! `craft_ui::patterns::dock::DockArea`): the canvas in the middle, the timeline under it, and
//! tabbed groups for colour, brush, layers and onion skin on the right. Panels can be moved,
//! tabbed together, floated and closed; the Window menu lists every panel and puts a closed one
//! back where it was (View ▸ Reset Panels restores the whole layout). The canvas stays put.
//!
//! ToonCraft keeps the arrangement as a [`Layout`] and the closed panels' places; each pass the
//! dock is shown an [`Arrangement`] of them (the same `Arc` while nothing changed), and the moves
//! it reports are applied here, under the panels' permissions.

use std::collections::HashMap;
use std::sync::Arc;

use craft_behavior::dock::{Action, Layout, Location, Node, Permissions, SplitSize};
use craft_behavior::flow::Axis;
use craft_ui::contract::{Bind, PlainData, SizeLimits, Tracked};
use craft_ui::docking::{DockConfig, DockSource, PanelSpec, PanelSpecs};
use craft_ui::patterns::dock::DockArea;

use crate::app::ToonApp;

/// What the dock shows: the layout with the closed panels' places.
pub type Arrangement = craft_behavior::dock::Workspace<Pane>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    Canvas,
    Timeline,
    Colour,
    Brush,
    Layers,
    Onion,
    Camera,
    Pegs,
    Library,
    Effects,
    Sound,
    LipSync,
    Timing,
    History,
    Drawings,
    Curves,
    Palette,
    SecondView,
    Navigator,
    ToolProperties,
    Shots,
    Compositing,
    Script,
    Review,
    Assets,
}

impl Pane {
    /// Every panel, in the Window menu's order.
    pub const ALL: [Pane; 25] = [
        Pane::Canvas,
        Pane::Timeline,
        Pane::Colour,
        Pane::Brush,
        Pane::Library,
        Pane::Drawings,
        Pane::Layers,
        Pane::Onion,
        Pane::Camera,
        Pane::Pegs,
        Pane::Effects,
        Pane::Sound,
        Pane::LipSync,
        Pane::Timing,
        Pane::Shots,
        Pane::History,
        Pane::Curves,
        Pane::Palette,
        Pane::SecondView,
        Pane::Navigator,
        Pane::ToolProperties,
        Pane::Compositing,
        Pane::Script,
        Pane::Review,
        Pane::Assets,
    ];

    /// The panel's title (from the panel registry).
    pub fn label(self) -> String {
        crate::panel_views::view(self).title()
    }

    /// The panel a `--panel` name means (the canvas for an unknown name).
    pub fn from_name(name: &str) -> Pane {
        crate::panel_views::by_name(name).unwrap_or(Pane::Canvas)
    }

    pub fn permissions(self) -> Permissions {
        match self {
            // the canvas stays put and is never closed; panels may split it
            Pane::Canvas => Permissions::PROTECTED.accepts_splits(true),
            _ => Permissions::ALL,
        }
    }

    /// The panel's place in [`Pane::ALL`].
    fn index(self) -> usize {
        Pane::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }
}

pub struct Workspace {
    pub layout: Layout<Pane>,
    /// The canvas viewport last frame (keyboard zoom anchors on it).
    pub canvas_rect: egui::Rect,
    raise: Option<Pane>,
    /// Where each closed panel was, so the Window menu puts it back there.
    closed: HashMap<Pane, Location<Pane>>,
    /// The arrangement the dock showed last, kept while the layout and the closed places are the
    /// same, so an idle pass reads no panel spec.
    shown: Option<Arc<Arrangement>>,
    /// The tabs, title bars, grips and dividers the dock drew last pass, with their rects.
    pub sources: Vec<DockSource<Pane>>,
    /// Where the dock was drawn last pass: a window floated from a menu opens inside it.
    pub area: egui::Rect,
}

pub(crate) fn tabs(panels: &[Pane], active: usize) -> Node<Pane> {
    Node::tabs(panels.to_vec(), active)
}

pub(crate) fn split(axis: Axis, size: SplitSize, first: Node<Pane>, second: Node<Pane>) -> Node<Pane> {
    Node::split(axis, size, first, second)
}

/// The panels a new window (and the Draw workspace) shows beside the canvas and the timeline. The
/// others are closed at first and open from the Window menu, Find Command or `--panel`, each in
/// its own place of [`home_layout`]: a tab strip of a few names reads; one of fourteen does not.
pub const STARTING: [Pane; 9] = [Pane::Canvas, Pane::Timeline, Pane::Curves, Pane::Colour, Pane::Brush, Pane::Library, Pane::Layers, Pane::Onion, Pane::Camera];

/// The Draw workspace's layout, which a new window starts with: [`home_layout`] with only the
/// [`STARTING`] panels open.
pub fn default_layout() -> Layout<Pane> {
    starting().0
}

/// [`default_layout`], and where each panel it leaves closed belongs (its place in
/// [`home_layout`] at the moment it is closed, as if the user had closed it).
fn starting() -> (Layout<Pane>, HashMap<Pane, Location<Pane>>) {
    let mut layout = home_layout();
    let mut closed = HashMap::new();
    for pane in Pane::ALL.into_iter().filter(|p| !STARTING.contains(p)) {
        let Ok(at) = layout.location(&pane) else { continue };
        match layout.apply_with_permissions(Action::close(pane), |p| p.permissions()) {
            Ok(_) => {
                closed.insert(pane, at);
            }
            Err(e) => log::warn!("{pane:?} stays open at the start: {e:?}"),
        }
    }
    (layout, closed)
}

/// Every panel in its place: where a panel opens when it is closed at the start, and where Reset
/// Panel puts it back.
pub fn home_layout() -> Layout<Pane> {
    let centre = split(Axis::Y, SplitSize::FixedSecond(236.0), tabs(&[Pane::Canvas], 0), tabs(&[Pane::Timeline, Pane::Curves], 0));
    let right = split(
        Axis::Y,
        SplitSize::Ratio(0.5),
        tabs(&[Pane::Colour, Pane::Brush, Pane::Library, Pane::Drawings, Pane::Palette, Pane::SecondView, Pane::ToolProperties, Pane::Assets], 0),
        tabs(
            &[
                Pane::Layers,
                Pane::Navigator,
                Pane::Onion,
                Pane::Camera,
                Pane::Pegs,
                Pane::Effects,
                Pane::Compositing,
                Pane::Sound,
                Pane::LipSync,
                Pane::Timing,
                Pane::Shots,
                Pane::History,
                Pane::Script,
                Pane::Review,
            ],
            0,
        ),
    );
    Layout::new(Some(split(Axis::X, SplitSize::FixedSecond(300.0), centre, right)), Vec::new())
}

/// A layout read back from a file is used only when it is valid and still holds the canvas;
/// anything else (a layout saved by the earlier dock in a shape this one does not read, a damaged
/// or hostile one) is skipped.
pub fn usable(layout: Layout<Pane>) -> Option<Layout<Pane>> {
    (layout.validate().is_ok() && layout.contains(&Pane::Canvas)).then_some(layout)
}

impl Default for Workspace {
    fn default() -> Self {
        let (layout, closed) = starting();
        Self {
            layout,
            canvas_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)),
            raise: None,
            closed,
            shown: None,
            sources: Vec::new(),
            area: egui::Rect::NOTHING,
        }
    }
}

impl Workspace {
    /// Is the panel in the layout (docked or floating)?
    pub fn is_open(&self, pane: Pane) -> bool {
        self.layout.contains(&pane)
    }

    /// Close a panel, remembering where it was. The canvas stays.
    pub fn close(&mut self, pane: Pane) -> bool {
        if !self.is_open(pane) || !pane.permissions().closable {
            return false;
        }
        self.apply(Action::close(pane))
    }

    /// Apply one move under the panels' permissions; panels it closes remember where they were.
    /// A refused move leaves the layout as it was.
    pub fn apply(&mut self, action: Action<Pane>) -> bool {
        let closing: Vec<(Pane, Location<Pane>)> =
            self.layout.closed_by(&action).unwrap_or_default().into_iter().filter_map(|p| self.layout.location(&p).ok().map(|at| (p, at))).collect();
        match self.layout.apply_with_permissions(action, |p| p.permissions()) {
            Ok(_) => {
                self.closed.extend(closing);
                true
            }
            Err(e) => {
                log::warn!("panel move refused: {e:?}");
                false
            }
        }
    }

    /// Put a closed panel back where it was (or in the first panel group when that place is
    /// gone) and bring it to the front.
    pub fn open(&mut self, pane: Pane) -> bool {
        if !self.is_open(pane) {
            let back = self.closed.remove(&pane).is_some_and(|at| self.layout.restore(pane, &at).is_ok());
            if !back && let Err(e) = self.layout.apply_with_permissions(Action::open(pane, None), |p| p.permissions()) {
                log::warn!("panel open refused: {e:?}");
                return false;
            }
        }
        self.raise(pane);
        true
    }

    /// Put a panel back in its place in the default layout (a closed one opens there) and bring
    /// it to the front. False when the panel cannot move (the canvas) or its place is gone.
    pub fn reset_panel(&mut self, pane: Pane) -> bool {
        // a starting panel's place is in the starting layout; another's is where it sits in the
        // full one (a place is read against the layout it was taken from)
        let Ok(home) = default_layout().location(&pane).or_else(|_| home_layout().location(&pane)) else { return self.open(pane) };
        if self.layout.location(&pane).is_ok_and(|at| at == home) {
            self.raise(pane);
            return true;
        }
        if self.is_open(pane) && !self.close(pane) {
            return false;
        }
        self.closed.insert(pane, home);
        self.open(pane)
    }

    /// Bring a panel's tab to the front next frame (opening it first when it was closed).
    pub fn raise(&mut self, pane: Pane) {
        if !self.is_open(pane) {
            self.open(pane);
            return;
        }
        if let Err(e) = self.layout.apply(Action::activate(pane)) {
            log::warn!("panel not raised: {e:?}");
        }
        self.raise = Some(pane);
    }

    /// The arrangement the dock shows: the last one while the layout and the closed places are
    /// unchanged.
    fn arrangement(&mut self) -> Arc<Arrangement> {
        // A closed place whose panel is shown again (a preset brought it back) is not hidden.
        let hidden = |closed: &HashMap<Pane, Location<Pane>>| {
            let mut hidden: Vec<(Pane, Location<Pane>)> = closed.iter().filter(|(p, _)| !self.layout.contains(*p)).map(|(p, at)| (*p, at.clone())).collect();
            hidden.sort_by_key(|(p, _)| *p);
            hidden
        };
        if let Some(a) = &self.shown
            && *a.layout() == self.layout
            && a.hidden() == hidden(&self.closed).as_slice()
        {
            return Arc::clone(a);
        }
        let a = Arc::new(Arrangement::from_parts(self.layout.clone(), hidden(&self.closed), Vec::new()));
        self.shown = Some(Arc::clone(&a));
        a
    }
}

/// What the dock reads of the panels: their tab names, in [`Pane::ALL`] order.
#[derive(Clone, Debug, Default, PartialEq, PlainData)]
struct Specs {
    labels: Vec<String>,
}

impl PanelSpecs<Pane> for Specs {
    fn spec(&self, panel: &Pane) -> PanelSpec {
        let label = self.labels.get(panel.index()).cloned().unwrap_or_default();
        // Every body is ToonCraft's own egui code: the dock runs it with the window's style.
        let min = if *panel == Pane::Canvas { egui::vec2(200.0, 150.0) } else { egui::vec2(120.0, 60.0) };
        let spec = PanelSpec::new(label)
            .icon(crate::panel_chrome::tab_icon(*panel))
            .limits(SizeLimits::at_least(min))
            .float_size(egui::vec2(320.0, 380.0))
            .host_body();
        if *panel == Pane::Canvas { spec.canvas() } else { spec }
    }

    fn permissions(&self, panel: &Pane) -> Permissions {
        panel.permissions()
    }
}

thread_local! {
    /// The specs the dock area reads, kept between passes so their revision moves only when a
    /// label changes (a language switch).
    static SPECS: std::cell::RefCell<Tracked<Specs>> = std::cell::RefCell::new(Tracked::default());
}

pub fn show(app: &mut ToonApp, ui: &mut egui::Ui) {
    let shown = app.workspace.arrangement();
    let raise = app.workspace.raise.take();
    let labels: Vec<String> = Pane::ALL.iter().map(|p| p.label()).collect();
    let specs = SPECS.with(|s| {
        let mut s = s.borrow_mut();
        if s.labels != labels {
            s.labels = labels;
        }
        std::mem::take(&mut *s)
    });
    let output = {
        let mut chrome = crate::panel_chrome::Chrome::new(app);
        let mut area = DockArea::new("tooncraft-dock", Bind::given(Arc::clone(&shown)), &specs, &mut chrome, DockConfig::default());
        if let Some(p) = raise {
            area = area.raise(p);
        }
        area.show(ui)
    };
    SPECS.with(|s| *s.borrow_mut() = specs);
    app.workspace.sources = output.sources;
    app.workspace.area = output.response.rect;
    if let Some(e) = &output.error {
        log::warn!("panel layout: {:?}; restoring the default layout", e.error);
        app.workspace.layout = default_layout();
        return;
    }
    // A panel body that changed the layout this pass wins over the dock's gestures.
    let dock: Vec<_> = if app.workspace.layout == *shown.layout() { output.actions.into_iter().chain(output.requested).collect() } else { Vec::new() };
    for action in dock {
        app.workspace.apply(action);
    }
}

/// The Window menu: the workspaces, then every panel with a tick when it is open; picking one
/// opens or closes it.
pub fn window_menu(app: &mut ToonApp, ui: &mut egui::Ui) {
    ui.menu_button(tl!("Workspace"), |ui| crate::workspaces::menu(app, ui));
    ui.separator();
    for pane in Pane::ALL {
        if pane == Pane::Canvas {
            continue;
        }
        let mut open = app.workspace.is_open(pane);
        if ui.checkbox(&mut open, pane.label()).clicked() {
            if open {
                app.workspace.open(pane);
            } else {
                app.workspace.close(pane);
            }
        }
    }
    ui.separator();
    if ui.button(tl!("Reset Panels")).on_hover_text(tl!("Every panel back in its first place")).clicked() {
        app.workspace = Workspace::default();
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_layouts_are_used_only_when_valid_and_holding_the_canvas() {
        assert!(usable(default_layout()).is_some());
        assert!(usable(Layout::new(None, Vec::new())).is_none(), "no canvas");
        let twice = Layout::new(Some(split(Axis::X, SplitSize::Ratio(0.5), tabs(&[Pane::Canvas], 0), tabs(&[Pane::Canvas], 0))), Vec::new());
        assert!(usable(twice).is_none(), "a panel twice is refused");
        let mut w = Workspace::default();
        assert!(!w.close(Pane::Canvas), "the canvas never closes");
        assert!(w.is_open(Pane::Canvas));
    }
}
