//! Panel chrome for the dock: every tab shows the panel's glyph and name (the dock's tab strip
//! shortens a tab to its glyph when the names do not fit, and the name stays the tab's accessible
//! name and its tooltip). Each group's panel menu, which its menu button and a right click on a tab
//! open, is the dock's: the shown panel's own commands and Reset Panel, then the dock's Float, Move
//! Panel To and Close.
//!
//! The dock takes a host's menu rows only as craft-ui runtime commands, so ToonCraft hands the
//! runtime a catalog of them ([`RuntimeCommands::input`], each frame's `CommandInput`), and the
//! runtime gives back the ones the user picked in the next frame's `FrameOutput::fired`, which
//! [`run`] carries out (`framework.rs`).

use std::hash::{Hash, Hasher};

use craft_ui::contract::{BodyCx, MemoKey, MemoProps, Tracked};
use craft_ui::docking::{DockPanels, GroupAt};
use craft_ui::menu::PanelRow;
use craft_ui::primitives::{Glyph, IconSpec};
use craft_ui::runtime::commands::{AppCatalog, CommandDef, CommandInput, CommandKind, CommandRef, CommandState, CommandStates, Scope};
use craft_ui::style::UiTokens;
use egui::{Color32, Painter, Rect, Ui};

use crate::app::ToonApp;
use crate::dock::Pane;

/// A panel's glyph, as the dock paints it in the panel's tab.
#[derive(Clone, Copy)]
pub struct PaneGlyph(Pane);

impl MemoProps for PaneGlyph {
    fn key(&self, key: &mut MemoKey) {
        key.write_u32(self.0 as u32);
    }
}

impl Glyph for PaneGlyph {
    fn paint(&self, painter: &Painter, _tokens: &UiTokens, rect: Rect, color: Color32, _mirrored: bool) {
        crate::icons::paint(painter, rect, crate::icons::for_pane(self.0), color, false);
    }
}

/// Every panel's glyph, in [`Pane::ALL`] order.
static GLYPHS: [PaneGlyph; Pane::ALL.len()] = {
    let mut glyphs = [PaneGlyph(Pane::Canvas); Pane::ALL.len()];
    let mut i = 0;
    while i < Pane::ALL.len() {
        glyphs[i] = PaneGlyph(Pane::ALL[i]);
        i += 1;
    }
    glyphs
};

/// The icon of `pane`'s tab.
pub fn tab_icon(pane: Pane) -> IconSpec<'static> {
    let glyph = GLYPHS.iter().find(|g| g.0 == pane).unwrap_or(&GLYPHS[0]);
    IconSpec::glyph(glyph)
}

/// The dock's view of the panels: their bodies, the canvas, and the panel menus' own rows.
pub struct Chrome<'a> {
    pub app: &'a mut ToonApp,
}

impl<'a> Chrome<'a> {
    pub fn new(app: &'a mut ToonApp) -> Self {
        Self { app }
    }
}

impl DockPanels<Pane> for Chrome<'_> {
    fn body(&mut self, pane: &Pane, ui: &mut Ui, _: &mut BodyCx<'_>) {
        let view = crate::panel_views::view(*pane);
        #[cfg(test)]
        BODIES.with(|b| b.borrow_mut().insert(*pane, ui.max_rect()));
        if edge_to_edge(*pane) {
            (view.ui)(self.app, ui);
            return;
        }
        // a form panel keeps its labels and fields off the panel's edges
        egui::Frame::NONE.inner_margin(BODY_MARGIN).show(ui, |ui| (view.ui)(self.app, ui));
    }

    /// The canvas, edge to edge in its group with no tab strip (it stands alone).
    fn group_view(&mut self, panels: &[Pane], _: usize, ui: &mut Ui, at: GroupAt, _: &mut BodyCx<'_>) -> Option<f32> {
        if !panels.contains(&Pane::Canvas) {
            return None;
        }
        let GroupAt::Show(rect) = at else { return None };
        // the dock leaves the room of a group it hands over unpainted: the canvas bar sits on the
        // panel colour, as the other panels' bodies do
        ui.painter().rect_filled(rect, 0.0, crate::theme::palette(self.app.light_theme).panel);
        (crate::panel_views::view(Pane::Canvas).ui)(self.app, ui);
        Some(rect.height())
    }

    /// The panel's own commands, then Reset Panel: the rows before the dock's own.
    fn panel_rows(&mut self, pane: &Pane) -> Vec<PanelRow> {
        panel_rows(*pane)
    }
}

/// The room between a form panel's edges and what it shows.
pub const BODY_MARGIN: egui::Margin = egui::Margin::symmetric(8, 6);

/// Whether `pane` draws up to its edges (a picture, a grid or an editor) instead of a form: it
/// gets no [`BODY_MARGIN`].
pub fn edge_to_edge(pane: Pane) -> bool {
    matches!(pane, Pane::Canvas | Pane::Timeline | Pane::Curves | Pane::SecondView | Pane::Navigator)
}

/// `pane`'s rows of its panel menu: its own commands, a separator, then Reset Panel (none for the
/// canvas, which has no menu and stays in its place).
pub fn panel_rows(pane: Pane) -> Vec<PanelRow> {
    if pane == Pane::Canvas {
        return Vec::new();
    }
    let mut rows: Vec<PanelRow> = own_rows(pane).iter().map(|id| PanelRow::Command(CommandRef::new(*id))).collect();
    if !rows.is_empty() {
        rows.push(PanelRow::Separator);
    }
    rows.push(PanelRow::Command(reset_panel(pane)));
    rows
}

/// The runtime command of Reset Panel for `pane`: the panel is its parameter.
pub fn reset_panel(pane: Pane) -> CommandRef {
    CommandRef::with_params(RESET_PANEL, serde_json::json!({ "pane": crate::panel_views::view(pane).id }))
}

/// The Reset Panel command's id, as the command registry has it.
const RESET_PANEL: &str = "panel.reset";

/// One of a panel's own menu commands.
struct Own {
    id: &'static str,
    label: fn() -> String,
    /// The menu row's tooltip.
    hint: Option<fn() -> String>,
    /// For a switch: whether it is on (the row shows a tick).
    checked: Option<fn(&ToonApp) -> bool>,
    run: fn(&mut ToonApp, &egui::Context),
}

/// The panels' own commands, by id.
const OWN: [Own; 9] = [
    Own {
        id: "timeline.vertical_sheet",
        label: || tl!("Vertical Exposure Sheet").to_string(),
        hint: Some(|| tl!("Frames down the page, layers as columns").to_string()),
        checked: Some(|a| a.tl.vertical),
        run: |a, _| a.tl.vertical = !a.tl.vertical,
    },
    Own {
        id: "colour.hue_wheel",
        label: || tl!("Hue Wheel").to_string(),
        hint: None,
        checked: Some(|a| a.colour.wheel),
        run: |a, _| a.colour.wheel = !a.colour.wheel,
    },
    Own {
        id: "colour.picker_window",
        label: || tl!("Picker Window").to_string(),
        hint: None,
        checked: Some(|a| a.colour.window),
        run: |a, _| a.colour.window = !a.colour.window,
    },
    Own {
        id: "onion.enabled",
        label: || tl!("Onion Skin").to_string(),
        hint: None,
        checked: Some(|a| a.engine.project.onion.enabled),
        run: |a, _| a.engine.project.onion.enabled = !a.engine.project.onion.enabled,
    },
    Own { id: "script.new", label: || crate::keys::label("script.new"), hint: None, checked: None, run: |a, ctx| run_registry(a, ctx, "script.new") },
    Own { id: "script.open", label: || crate::keys::label("script.open"), hint: None, checked: None, run: |a, ctx| run_registry(a, ctx, "script.open") },
    Own { id: "script.save", label: || crate::keys::label("script.save"), hint: None, checked: None, run: |a, ctx| run_registry(a, ctx, "script.save") },
    Own {
        id: "script.save_as",
        label: || crate::keys::label("script.save_as"),
        hint: None,
        checked: None,
        run: |a, ctx| run_registry(a, ctx, "script.save_as"),
    },
    Own { id: "script.clear_log", label: || tl!("Clear Log").to_string(), hint: None, checked: None, run: |a, _| a.script.clear_log() },
];
/// Runs the registry command `id` as its menu item would (an unavailable one says why).
fn run_registry(app: &mut ToonApp, ctx: &egui::Context, id: &str) {
    crate::commands::run(app, ctx, id);
}

/// The ids of `pane`'s own commands, in menu order.
fn own_rows(pane: Pane) -> &'static [&'static str] {
    match pane {
        Pane::Timeline => &["timeline.vertical_sheet"],
        Pane::Colour => &["colour.hue_wheel", "colour.picker_window"],
        Pane::Onion => &["onion.enabled"],
        Pane::Script => &["script.new", "script.open", "script.save", "script.save_as", "script.clear_log"],
        _ => &[],
    }
}

fn own(id: &str) -> Option<&'static Own> {
    OWN.iter().find(|o| o.id == id)
}

/// ToonCraft's commands as the craft-ui runtime knows them: the catalog of the panel menus' rows
/// and their states (on or off), kept between frames so the runtime rebuilds its keymap only when
/// a name changes (a language switch) and reads the states only when one of them changes.
#[derive(Default)]
pub struct RuntimeCommands {
    catalog: Option<AppCatalog>,
    states: Tracked<CommandStates>,
    /// The switches' states and the tooltips the states hold.
    shown: Vec<(Option<bool>, Option<String>)>,
}

impl RuntimeCommands {
    /// This frame's command input: ToonCraft's catalog and command states, over `base`.
    pub fn input(app: &mut ToonApp, base: CommandInput) -> CommandInput {
        let labels: Vec<String> = OWN.iter().map(|o| (o.label)()).chain(std::iter::once(crate::keys::label(RESET_PANEL))).collect();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        labels.hash(&mut hasher);
        let generation = hasher.finish();
        let shown: Vec<(Option<bool>, Option<String>)> = OWN.iter().map(|o| (o.checked.map(|c| c(app)), o.hint.map(|h| h()))).collect();
        let this = &mut app.runtime_commands;
        if this.catalog.as_ref().is_none_or(|c| c.generation() != generation) {
            let defs: Vec<CommandDef> = OWN
                .iter()
                .zip(&labels)
                .map(|(o, label)| {
                    let def = CommandDef::new(CommandRef::new(o.id), label.clone(), Scope::app());
                    if o.checked.is_some() { def.with_kind(CommandKind::Toggle) } else { def }
                })
                .chain(std::iter::once(CommandDef::new(CommandRef::new(RESET_PANEL), crate::keys::label(RESET_PANEL), Scope::app())))
                .collect();
            match AppCatalog::new(defs, generation) {
                Ok(catalog) => this.catalog = Some(catalog),
                Err(e) => log::warn!("the panel menu commands were refused: {e:?}"),
            }
        }
        if this.shown != shown {
            this.states.edit(|states| {
                *states = CommandStates::new();
                for (o, (checked, hint)) in OWN.iter().zip(&shown) {
                    let mut state = CommandState::new();
                    if let Some(on) = checked {
                        state = state.checked(*on);
                    }
                    if let Some(hint) = hint {
                        state = state.hint(hint.as_str());
                    }
                    states.set(CommandRef::new(o.id), state);
                }
            });
            this.shown = shown;
        }
        let input = base.states(&this.states);
        match &this.catalog {
            Some(catalog) => input.catalog(catalog.clone()),
            None => input,
        }
    }
}

/// Carries out a command the runtime fired from a panel menu: a panel's own command, or Reset
/// Panel, which runs the registry's Reset Panel on the panel the command names, as the tab menu's
/// item did. Returns whether the command is one of ToonCraft's.
pub fn run(app: &mut ToonApp, ctx: &egui::Context, command: &CommandRef) -> bool {
    if command.id == RESET_PANEL {
        match command.params.get("pane").and_then(|p| p.as_str()).and_then(crate::panel_views::by_name) {
            Some(pane) => crate::context_menus::reset_panel(app, ctx, pane),
            None => log::warn!("Reset Panel for an unknown panel: {:?}", command.params),
        }
        return true;
    }
    match own(&command.id) {
        Some(o) => {
            (o.run)(app, ctx);
            true
        }
        None => false,
    }
}

#[cfg(test)]
thread_local! {
    /// Where each panel's body was drawn last (tests check that nothing passes its edges).
    static BODIES: std::cell::RefCell<std::collections::HashMap<Pane, Rect>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The room the dock gave `pane`'s body when it last drew it (tests).
#[cfg(test)]
pub fn body_rect(pane: Pane) -> Option<Rect> {
    BODIES.with(|b| b.borrow().get(&pane).copied())
}

/// Where the dock drew `what` last pass (tests drag tabs and title bars by it).
#[cfg(test)]
pub fn source_rect(app: &ToonApp, what: &craft_ui::docking::SourceKind<Pane>) -> Option<Rect> {
    app.workspace.sources.iter().find(|s| s.kind == *what).map(|s| s.rect)
}

/// The rectangle of `pane`'s tab drawn last pass (tests).
#[cfg(test)]
pub fn tab_rect(app: &ToonApp, pane: Pane) -> Option<Rect> {
    source_rect(app, &craft_ui::docking::SourceKind::Tab(pane))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_panel_menu_row_is_a_named_runtime_command_that_runs() {
        let ctx = egui::Context::default();
        let mut app = ToonApp::with_context(&ctx, crate::args::Cli::default()).without_autosave();
        let _ = RuntimeCommands::input(&mut app, CommandInput::new());
        let catalog = app.runtime_commands.catalog.clone().expect("the catalog is valid");
        let named = |c: &CommandRef| catalog.defs().iter().any(|d| d.command.id == c.id && !d.label.is_empty());
        assert!(panel_rows(Pane::Canvas).is_empty(), "the canvas has no panel menu");
        for pane in Pane::ALL.into_iter().filter(|p| *p != Pane::Canvas) {
            let rows = panel_rows(pane);
            let Some(PanelRow::Command(last)) = rows.last() else { panic!("{pane:?} ends with Reset Panel") };
            assert_eq!(*last, reset_panel(pane), "{pane:?}");
            for row in &rows {
                if let PanelRow::Command(c) = row {
                    assert!(named(c), "{pane:?}: {c:?} is in the catalog with a name");
                }
            }
        }
        // the panels' own rows: a switch flips, Reset Panel puts a closed panel back
        let vertical = app.tl.vertical;
        assert!(run(&mut app, &ctx, &CommandRef::new("timeline.vertical_sheet")));
        assert_ne!(app.tl.vertical, vertical);
        assert!(app.workspace.close(Pane::Onion));
        assert!(run(&mut app, &ctx, &reset_panel(Pane::Onion)));
        assert!(app.workspace.is_open(Pane::Onion));
        assert!(!run(&mut app, &ctx, &CommandRef::new("dock.floatPanel")), "the dock's own commands are not ToonCraft's");
    }

    #[test]
    fn every_panel_has_its_own_tab_glyph() {
        for pane in Pane::ALL {
            assert!(GLYPHS.iter().any(|g| g.0 == pane), "{pane:?}");
            assert!(
                matches!(tab_icon(pane).source, craft_ui::primitives::IconSource::Glyph(g) if (g as &dyn std::any::Any).downcast_ref::<PaneGlyph>().is_some_and(|g| g.0 == pane))
            );
        }
    }
}
