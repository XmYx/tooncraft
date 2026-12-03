//! The craft-ui runtime, hosted from ToonCraft's own eframe `App` (craft-libs
//! docs/craft-framework.md, section 2.2), as the other ArtCraft apps host it: [`install`] once when
//! the window is created, [`ToonApp::before_input`] in `raw_input_hook`, [`ToonApp::close_path`]
//! last in `logic`, and [`before_ui`] first in `ui`. Tests and picture runs without a native window
//! install with [`install_headless`]; every kittest harness is built by [`kittest`], which does.
//!
//! The runtime takes Tab, F6, F10 and Escape for the whole window while none of ToonCraft's own
//! egui widgets has the keyboard. ToonCraft keeps its own shortcut table (`keys.rs`) and moves the
//! keyboard between the canvas and the sheet with F6 itself, so the framework's pane keys are
//! unbound here ([`command_overrides`]), and the window's Escape is handed back to egui as a key
//! press ([`return_window_escape`]) so ToonCraft's Escape handlers (cancel a tool, close a dialog,
//! leave a field) keep reading it where they did.

use std::sync::{Arc, OnceLock};

use craft_host::target::ShellInfo;
use craft_host::{AppInfo, Host};
use craft_keymap::Overrides;
use craft_ui::fonts::{I18nScripts, SystemFonts, UiFonts};
use craft_ui::runtime::commands::{CommandInput, CommandSet as _, FirePhase, NavCommand};
use craft_ui::runtime::env::{RootEnv, Scale};
use craft_ui::runtime::frame::{FrameInput, FrameOutput};
use craft_ui::runtime::keys::{Intent, with_window_intents};
use craft_ui::shell::embed::{self, CloseDecision};
use craft_window::system::WindowSystem;

use crate::app::ToonApp;

/// Each pass of the root window, first in `App::ui`: hands the runtime the native window it
/// answers the hit test of (Windows) and fits the window to its monitor once.
pub use craft_ui::shell::embed::before_ui;

/// The scripts of the interface languages, for the font stack.
static SCRIPTS: I18nScripts = I18nScripts;

/// The runtime's first font stack: egui's bundled faces and no installed system fonts.
/// ToonCraft's own definitions (`i18n::install_fonts`) replace it before anything is drawn.
fn ui_fonts() -> UiFonts<'static> {
    UiFonts::new(&SCRIPTS).system_fonts(SystemFonts::Off)
}

fn install_with(ctx: &egui::Context, shell: ShellInfo, windows: Arc<dyn WindowSystem>) -> Result<(), String> {
    let spec = craft_ui::InstallSpec::new(shell, windows).app_id(crate::APP_ID);
    embed::install(ctx, spec, &ui_fonts()).map(drop).map_err(|error| format!("the UI runtime could not be installed: {error}"))
}

/// Installs the runtime on the desktop window's context, once, before the first pass.
pub fn install(ctx: &egui::Context) -> Result<(), String> {
    let shell = ShellInfo::default().backend(craft_host::target::Backend::from_env());
    install_with(ctx, shell, Arc::new(craft_window::system::SystemWindows))
}

/// Installs the runtime on a context with no native window of its own: tests and the kittest
/// harnesses. A context that has it already is left as it is.
pub fn install_headless(ctx: &egui::Context) {
    if let Err(error) = install_with(ctx, ShellInfo::default(), Arc::new(craft_window::system::NoWindows)) {
        log::debug!("{error}");
    }
}

/// The kittest harness builder every UI test starts from: the runtime is installed on the
/// harness's context before its first pass, as the desktop window has it.
#[cfg(test)]
pub fn kittest<State>() -> egui_kittest::HarnessBuilder<State> {
    egui_kittest::Harness::builder().with_context_setup(install_headless)
}

/// Runs the harness as the desktop window runs a frame: `App::raw_input_hook` first (the runtime's
/// frame input and output, so the commands picked in its components run), then the passes. A
/// kittest harness built on a `Ui` closure has no such hook of its own.
#[cfg(test)]
pub fn frame(h: &mut egui_kittest::Harness<'_, ToonApp>) {
    let ctx = h.ctx.clone();
    let mut raw = egui::RawInput::default();
    h.state_mut().raw_input(&ctx, &mut raw);
    for event in raw.events {
        h.event(event);
    }
    h.run();
}

/// Opens the panel menu of the group showing `pane` from its menu button, by keyboard.
#[cfg(test)]
pub fn open_panel_menu(h: &mut egui_kittest::Harness<'_, ToonApp>, pane: crate::dock::Pane) {
    let tab = crate::panel_chrome::tab_rect(h.state(), pane).expect("the panel has a tab");
    {
        use egui_kittest::kittest::{By, Queryable};
        let button = h
            .query_all(By::new().role(egui::Role::Button).label("Panel Menu"))
            .filter(|n| n.rect().left() > tab.left() && (n.rect().center().y - tab.center().y).abs() < tab.height())
            .min_by(|a, b| (a.rect().left() - tab.left()).total_cmp(&(b.rect().left() - tab.left())))
            .expect("the group has a panel menu button");
        button.focus();
    }
    frame(h);
    h.key_press(egui::Key::Enter);
    frame(h);
}

/// Who ToonCraft is to the framework: its id names its section of a suite theme
/// (`apps.tooncraft`) and its name and icon show in the framework's dialogs.
fn host() -> Arc<Host> {
    static HOST: OnceLock<Arc<Host>> = OnceLock::new();
    HOST.get_or_init(|| {
        Arc::new(
            Host::builder(AppInfo { id: crate::theme::APP_ID, name: "ToonCraft", version: env!("CARGO_PKG_VERSION") })
                .icon_png(include_bytes!("../../../assets/app-icon/hicolor/128x128/apps/ai.storyteller.tooncraft.png"))
                .build(),
        )
    })
    .clone()
}

/// ToonCraft's shortcut table binds F6 (Next Panel: the canvas and the sheet) and runs its own
/// pane moves, so the framework's F6 and Shift+F6 pane commands are unbound.
fn command_overrides() -> Arc<Overrides> {
    static OVERRIDES: OnceLock<Arc<Overrides>> = OnceLock::new();
    OVERRIDES
        .get_or_init(|| {
            let mut overrides = Overrides::new();
            for id in [NavCommand::NextPane.id(), NavCommand::PreviousPane.id()] {
                overrides.insert(id, Vec::new());
            }
            Arc::new(overrides)
        })
        .clone()
}

impl ToonApp {
    /// `App::raw_input_hook`, once per frame before the first pass: the framework's part, then
    /// the right click a `--context-menu tab` launch asks for.
    pub fn raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.before_input(ctx);
        self.launch_tab_menu(ctx, raw);
    }

    /// `--context-menu tab`: once the dock has drawn a panel tab, a right click on the first one, as
    /// the user opens its panel menu (the dock's own menu, which nothing else opens).
    fn launch_tab_menu(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let tab = self.workspace.sources.iter().find(|s| matches!(s.kind, craft_ui::docking::SourceKind::Tab(_))).map(|s| s.rect.center());
        let Some(at) = tab else { return };
        if !crate::context_menus::launch_now(ctx, "tab") {
            return;
        }
        let modifiers = egui::Modifiers::NONE;
        raw.events.push(egui::Event::PointerMoved(at));
        for pressed in [true, false] {
            raw.events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers });
        }
    }

    /// The framework's part of `App::raw_input_hook`, once per frame before the first pass.
    pub fn before_input(&mut self, ctx: &egui::Context) {
        let scale = ctx.zoom_factor();
        embed::before_input(ctx, |output| self.frame_input(ctx, output, scale));
    }

    /// Runs the commands picked in the framework's components since the last frame (the panel
    /// menus' own rows and Reset Panel), then gives the root values of this frame: the theme and
    /// mode ToonCraft shows, so the framework's components (the dock's menus and windows) match
    /// ToonCraft's own widgets, and ToonCraft's commands with their states.
    fn frame_input(&mut self, ctx: &egui::Context, output: FrameOutput, scale: f32) -> FrameInput {
        for fired in &output.fired {
            if fired.phase == FirePhase::Press {
                crate::panel_chrome::run(self, ctx, &fired.command);
            }
        }
        let mode = if self.light_theme { craft_theme::Mode::Light } else { craft_theme::Mode::Dark };
        let mut root = RootEnv::new().mode(mode).scale(Scale::new(scale));
        if let Some(def) = crate::theme::theme_def(&self.preferences.prefs.theme) {
            root = root.library_theme(Arc::new(def.clone()));
        }
        root.tab_toggles_chrome = false;
        // the Keyboard Shortcuts dialog is modal over the window
        let modal = self.shortcuts_state.is_some().then_some(egui::ViewportId::ROOT);
        let commands = crate::panel_chrome::RuntimeCommands::input(self, CommandInput::new().overrides(command_overrides()));
        FrameInput::new(root).commands(commands).host(host()).app_modal(modal)
    }

    /// The framework's part of `App::logic`, after ToonCraft's own: the root window's close path.
    /// Unsaved work holds the window open while the Unsaved Changes prompt asks.
    pub fn close_path(&mut self, ctx: &egui::Context) {
        embed::logic(ctx, || if self.wants_to_hold_close() { CloseDecision::Hold } else { CloseDecision::Close });
    }
}

/// The window's Escape (one nothing took: no framework component and no egui widget of ours had
/// the keyboard) put back into egui's input as an Escape press, so ToonCraft's handlers read it
/// as they did before the runtime. Call it once per pass, before the shortcuts run.
pub fn return_window_escape(ctx: &egui::Context) {
    let mut cancel = false;
    with_window_intents(ctx, false, |intents| {
        cancel = intents.take(Intent::Cancel);
        cancel
    });
    if cancel {
        ctx.input_mut(|i| {
            let modifiers = i.modifiers;
            i.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: Some(egui::Key::Escape), pressed: true, repeat: false, modifiers });
            i.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: Some(egui::Key::Escape), pressed: false, repeat: false, modifiers });
        });
    }
}

/// The Alt+digit chords ToonCraft binds by default (the tool script slots): the canvas claims them,
/// so the runtime does not read them as the start of an Alt code.
const CANVAS_CLAIMS: &[craft_keymap::Chord] = {
    use craft_keymap::{Chord, Key, Mods};
    const fn alt(key: Key) -> Chord {
        Chord { mods: Mods::ALT, key }
    }
    &[alt(Key::Num1), alt(Key::Num2), alt(Key::Num3), alt(Key::Num4), alt(Key::Num5), alt(Key::Num6), alt(Key::Num7), alt(Key::Num8), alt(Key::Num9)]
};

/// Declares the canvas `id`, an egui widget drawn in this pass, as the window's document canvas:
/// with it or nothing focused, the edit chords, the clipboard events and the Alt+digit slots stay
/// in egui's input for ToonCraft's shortcuts, and Tab and Shift+Tab stop at it.
pub fn host_canvas(ctx: &egui::Context, id: egui::Id) {
    use craft_ui::runtime::focus::{EditSet, KeyUse};
    const KEYS: KeyUse = KeyUse::CANVAS.with_edits(EditSet::ALL).with_claims(CANVAS_CLAIMS);
    craft_ui::runtime::focus::host_canvas(ctx, id, KEYS);
}

/// Gives `id`, one of ToonCraft's own egui widgets, the keyboard focus through the runtime, so a
/// pointer press in the same pass (the button that asked for it) does not take it back. Outside a
/// pass the runtime moves it at the next one; where the runtime takes no request, egui's own
/// request stands in.
pub fn request_focus(ctx: &egui::Context, id: egui::Id) {
    if !craft_ui::runtime::focus::request(ctx, craft_ui::runtime::focus::FocusTarget::Id(id)) {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}
