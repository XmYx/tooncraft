//! Panel chrome for the dock: every tab shows the panel's glyph and name (the dock's tab strip
//! shortens a tab to its glyph when the names do not fit, and the name stays the tab's accessible
//! name and its tooltip). Each group starts with a `⋯` menu: the shown panel's own commands, then
//! Float, Move To and Close, then Reset Panel.

use craft_behavior::dock::{Action, DockPlacement};
use craft_ui::contract::{BodyCx, MemoKey, MemoProps};
use craft_ui::docking::{DockPanels, GroupAt};
use craft_ui::primitives::{Glyph, IconSpec};
use craft_ui::style::UiTokens;
use egui::{Color32, Painter, Rect, Ui, vec2};

use crate::app::ToonApp;
use crate::dock::Pane;
use crate::icons::{Icon, IconButton};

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

/// The dock's view of the panels: their bodies, the canvas, and the `⋯` menus.
pub struct Chrome<'a> {
    pub app: &'a mut ToonApp,
    /// Actions picked in the `⋯` menus, applied with the dock's own.
    pub queued: Vec<Action<Pane>>,
}

impl<'a> Chrome<'a> {
    pub fn new(app: &'a mut ToonApp) -> Self {
        Self { app, queued: Vec::new() }
    }
}

impl DockPanels<Pane> for Chrome<'_> {
    fn body(&mut self, pane: &Pane, ui: &mut Ui, _: &mut BodyCx<'_>) {
        (crate::panel_views::view(*pane).ui)(self.app, ui);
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

    fn group_header(&mut self, panels: &[Pane], active: usize, ui: &mut Ui, _: &mut BodyCx<'_>) {
        let Some(&pane) = panels.get(active).or(panels.first()) else { return };
        let floating = self.app.workspace.layout.floating.iter().any(|w| w.contains(&pane));
        let name = tlf!("{panel} panel menu", panel = pane.label());
        let resp = ui.add(IconButton::new(Icon::More, name).size(ui.available_height().clamp(16.0, 24.0)));
        // `--context-menu tab`: the first group drawn opens its menu
        let mut popup = egui::Popup::menu(&resp);
        if crate::context_menus::launch_now(ui.ctx(), "tab") {
            popup = popup.open_memory(Some(egui::SetOpenCommand::Bool(true)));
        }
        popup.show(|ui| stack_menu(self, ui, pane, floating));
    }
}

/// The `⋯` menu of the stack showing `pane`.
fn stack_menu(c: &mut Chrome<'_>, ui: &mut Ui, pane: Pane, floating: bool) {
    ui.set_min_width(180.0);
    if own_commands(c.app, ui, pane) {
        ui.separator();
    }
    let p = pane.permissions();
    if p.movable && p.floatable && !floating && ui.button(tl!("Float")).on_hover_text(tl!("A window of its own")).clicked() {
        // left of the pointer, inside the dock (where the window shows)
        let area = c.app.workspace.area;
        let at = ui.ctx().pointer_latest_pos().unwrap_or(egui::pos2(200.0, 120.0)) - vec2(320.0, 0.0);
        let at = if area.is_positive() { at.max(area.min) } else { at.max(egui::Pos2::ZERO) };
        c.queued.push(Action::float(pane, egui::Rect::from_min_size(at, vec2(320.0, 380.0))));
        ui.close();
    }
    let targets: Vec<Pane> =
        if p.movable { c.app.workspace.layout.move_targets(&pane, |q| q.permissions()).into_iter().copied().collect() } else { Vec::new() };
    if !targets.is_empty() {
        ui.menu_button(tl!("Move To"), |ui| {
            for t in targets {
                if ui.button(tlf!("Beside {panel}", panel = t.label())).clicked() {
                    c.queued.push(Action::move_beside(pane, t, DockPlacement::tab(None)));
                    ui.close();
                }
            }
        });
    }
    if p.closable && ui.button(tl!("Close")).on_hover_text(tl!("Window puts it back")).clicked() {
        c.queued.push(Action::close(pane));
        ui.close();
    }
    ui.separator();
    crate::context_menus::panel_tab(c.app, ui, pane);
}

/// The panel's own commands at the top of its `⋯` menu (from the panel registry); false when it
/// has none.
fn own_commands(app: &mut ToonApp, ui: &mut Ui, pane: Pane) -> bool {
    match crate::panel_views::view(pane).menu {
        Some(menu) => {
            menu(app, ui);
            true
        }
        None => false,
    }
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
    fn every_panel_has_its_own_tab_glyph() {
        for pane in Pane::ALL {
            assert!(GLYPHS.iter().any(|g| g.0 == pane), "{pane:?}");
            assert!(
                matches!(tab_icon(pane).source, craft_ui::primitives::IconSource::Glyph(g) if (g as &dyn std::any::Any).downcast_ref::<PaneGlyph>().is_some_and(|g| g.0 == pane))
            );
        }
    }
}
