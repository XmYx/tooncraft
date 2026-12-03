//! Remappable shortcuts through craft-keymap: ToonCraft's command catalog with default keys, the
//! user's changes saved as JSON next to the app's settings, dispatch of a frame's key presses, and
//! the model behind the shortcut editor (Help ▸ Keyboard Shortcuts).
//!
//! The craft-ui runtime (`framework.rs`) owns Tab, F10 and the window's Escape while nothing of
//! ToonCraft's has the keyboard; everything else stays in egui's input for [`Dispatcher`].

use std::path::PathBuf;

use craft_keymap::{Active, Binding, Chord, CommandDef, CommandRef, Hit, KeyInput, Keymap, Layout, Matcher, Mods, Overrides, Platform, Press, Scope, Scopes};
use craft_menu::shortcuts::{FixedRow, Options, Outcome, ShortcutsDialog};

use crate::app::ToonApp;

/// A command's name in the interface language.
pub fn label(id: &str) -> String {
    crate::commands::get(id).map(|c| c.label()).unwrap_or_else(|| id.to_string())
}

/// A key as the user sees it on this platform ("Ctrl+S"); the text itself when it does not parse.
pub fn chord_text(key: &str) -> String {
    match Chord::parse(key) {
        Ok(c) => Binding::new(c).text(&Scope::app()),
        Err(_) => key.to_string(),
    }
}

fn platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::Mac
    } else if cfg!(target_os = "windows") {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

fn catalog() -> Vec<CommandDef> {
    crate::commands::remappable()
        .map(|(id, _, key)| {
            let b = CommandDef::new(CommandRef::new(id), label(id), Scope::app());
            match Chord::parse(key) {
                Ok(c) => b.with_default(Binding::new(c)),
                Err(_) => b,
            }
        })
        .collect()
}

/// Where the user's shortcut changes are kept.
pub fn overrides_path() -> Option<PathBuf> {
    tooncraft_interop::control::config_dir().map(|d| d.join("shortcuts.json"))
}

/// The frame's key presses as the shortcuts they run: egui's key events (and its Copy, Cut and
/// Paste events, as their plain chords) matched one at a time in press order. A press that runs a
/// command is taken out of egui's input with the text it typed; one that runs nothing, or that
/// `accept` declines, stays.
#[derive(Default)]
pub struct Dispatcher {
    matcher: Matcher,
    layout: Layout,
}

impl Dispatcher {
    pub fn dispatch_filtered(&mut self, input: &mut egui::InputState, keymap: &Keymap, active: &Active<'_>, mut accept: impl FnMut(&Hit) -> bool) -> Vec<Hit> {
        let platform = keymap.platform();
        let now = input.time;
        let held = Mods::from_egui(&input.modifiers, platform);
        if let Some(latin) = input.keyboard_layout_is_latin() {
            self.layout.set_latin(Some(latin));
        }
        let events = std::mem::take(&mut input.events);
        let mut kept = Vec::with_capacity(events.len());
        let mut hits = Vec::new();
        // A press that ran a command also drops the Text event it typed (the next event, when it
        // is text and no command key was held).
        let mut drop_text = false;
        for event in events {
            if drop_text && matches!(event, egui::Event::Text(_)) {
                drop_text = false;
                continue;
            }
            drop_text = false;
            let input_key = match &event {
                egui::Event::Key { pressed: true, .. } => KeyInput::from_egui(&event, platform).map(|mut k| {
                    if let egui::Event::Key { physical_key: Some(physical), .. } = &event {
                        k.latin = input.latin_layout_char(*physical);
                    }
                    k
                }),
                egui::Event::Copy => Some(KeyInput::new(Mods { shift: false, ..Mods::CMD }).with_typed(craft_keymap::Key::C)),
                egui::Event::Cut => Some(KeyInput::new(Mods { shift: false, ..Mods::CMD }).with_typed(craft_keymap::Key::X)),
                egui::Event::Paste(_) => Some(KeyInput::new(Mods { shift: held.shift, ..Mods::CMD }).with_typed(craft_keymap::Key::V)),
                _ => None,
            };
            if let Some(key) = input_key {
                let repeat = matches!(event, egui::Event::Key { repeat: true, .. });
                let press = Press { input: &key, repeat, now, active, outer: &[] };
                if let Some(hit) = self.matcher.press(&self.layout, keymap, &press).filter(&mut accept) {
                    drop_text = !(key.mods.cmd || key.mods.ctrl);
                    hits.push(hit);
                    continue;
                }
            }
            kept.push(event);
        }
        input.events = kept;
        hits
    }
}

pub struct Keys {
    pub map: Keymap,
    dispatcher: Dispatcher,
    save: bool,
}

impl Keys {
    /// The catalog with the saved overrides (`load`: read them from disk).
    pub fn new(load: bool) -> Self {
        let mut map = Keymap::new(catalog(), Scopes::new(), platform());
        if load
            && let Some(p) = overrides_path()
            && let Ok(text) = std::fs::read_to_string(&p)
            && text.len() < 1 << 20
            && let Ok(o) = serde_json::from_str::<Overrides>(&text)
        {
            map.set_overrides(o);
        }
        Self { map, dispatcher: Dispatcher::default(), save: load }
    }

    /// The commands whose keys were pressed this frame and that `accept` lets through (those are
    /// consumed from the input; the rest stay for the widgets).
    pub fn dispatch_filtered(&mut self, ctx: &egui::Context, accept: impl Fn(&str) -> bool) -> Vec<String> {
        let map = &self.map;
        let d = &mut self.dispatcher;
        ctx.input_mut(|i| d.dispatch_filtered(i, map, &Active::NONE, |h| accept(&h.command.key()))).into_iter().map(|h| h.command.key()).collect()
    }

    /// The keys bound to a command, as shown to the user.
    pub fn text(&self, id: &str) -> String {
        let b = self.map.bindings(&CommandRef::new(id));
        if b.is_empty() {
            return tl!("none").to_string();
        }
        b.iter().map(|b| b.text(&Scope::app())).collect::<Vec<_>>().join(", ")
    }

    /// The catalog again with the commands' names in the interface language of now (the language
    /// can change after launch), keeping the user's changes: the shortcut dialog shows these names.
    fn relabel(&mut self) {
        let overrides = self.map.overrides().clone();
        let mut map = Keymap::new(catalog(), Scopes::new(), platform());
        map.set_overrides(overrides);
        self.map = map;
    }

    /// Saves the user's changes next to the app's settings (not in tests and picture runs).
    fn persist(&self) {
        if !self.save {
            return;
        }
        let Some(p) = overrides_path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self.map.overrides())
            && let Err(e) = craft_atomic::atomic_write(&p, text.as_bytes())
        {
            log::warn!("could not save shortcuts: {e}");
        }
    }
}

/// Opens the suite's Keyboard Shortcuts dialog (Help ▸ Keyboard Shortcuts, `--open shortcuts`),
/// at the command `select` when given (a tool's Shortcut… item).
pub fn open(app: &mut ToonApp, select: Option<&str>) {
    if app.shortcuts_state.is_none() {
        app.keys.relabel();
    }
    let mut state = app.shortcuts_state.take().unwrap_or_default();
    if let Some(id) = select {
        state.select(&CommandRef::new(id));
    }
    app.shortcuts_state = Some(state);
}

/// The keys ToonCraft handles itself, listed read-only in the dialog under Fixed Keys.
fn options() -> Options {
    Options::default().with(|o| {
        let group = tl!("Built-in keys").to_string();
        o.fixed = crate::app::shortcut_table().into_iter().map(|(keys, what)| FixedRow::new(group.clone(), what, keys)).collect();
        // ToonCraft has no use for a printed summary
        o.summary = false;
    })
}

/// The suite's Keyboard Shortcuts dialog (craft-menu) over ToonCraft's keymap, while it is open:
/// it edits the keymap in place, Cancel puts it back, and OK saves the changes as the shortcuts
/// file next to the app's settings.
pub fn dialog(app: &mut ToonApp, ui: &mut egui::Ui) {
    let Some(state) = &mut app.shortcuts_state else { return };
    let options = options();
    let outcome = ShortcutsDialog::new(&mut app.keys.map).options(&options).show(ui, state).outcome;
    if !state.is_open() {
        app.shortcuts_state = None;
    }
    if matches!(outcome, Some(Outcome::Ok)) {
        app.keys.persist();
        app.set_status(tl!("Shortcuts saved"));
    }
}
