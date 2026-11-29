//! The Asset Library panel: one folder of reusable assets shared between shots, and between the
//! artists who can reach it (a network share or a synced folder; Preferences ▸ General ▸ Asset
//! library folder, the user's own folder by default). It keeps, in sub-folders by kind:
//!
//! - `drawings/`: drawing-library items with their timing (`.toondrawings`);
//! - `sounds/`: sound files (dialogue, effects, music);
//! - `palettes/`: colour palettes (`.gpl`, `.aco` read);
//! - `brushes/`: brushes (`.toonbrush`);
//! - `shots/`: shots used as templates (a rig, a layout, a set of layers), opened as new unsaved
//!   shots.
//!
//! Adding to the library always makes a new file: the bytes go to a file of their own first, which
//! is then linked under the first free name, and a name someone took in the meantime is skipped,
//! so two artists adding at once never overwrite each other ([`publish`]). Folders are read with a cap on entries ([`MAX_SCAN`]) and files
//! ([`MAX_FILES`]) so a huge or slow folder cannot stall the panel; each kind is read when shown.

use std::path::{Path, PathBuf};

use tooncraft_engine::Command;

use crate::app::ToonApp;

/// Most folder entries looked at per kind, and most files listed.
const MAX_SCAN: usize = 5000;
const MAX_FILES: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Drawings,
    Sounds,
    Palettes,
    Brushes,
    Shots,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Drawings, Kind::Sounds, Kind::Palettes, Kind::Brushes, Kind::Shots];

    fn folder(self) -> &'static str {
        match self {
            Kind::Drawings => "drawings",
            Kind::Sounds => "sounds",
            Kind::Palettes => "palettes",
            Kind::Brushes => "brushes",
            Kind::Shots => "shots",
        }
    }

    fn label(self) -> String {
        match self {
            Kind::Drawings => tl!("Drawings"),
            Kind::Sounds => tl!("Sounds"),
            Kind::Palettes => tl!("Palettes"),
            Kind::Brushes => tl!("Brushes"),
            Kind::Shots => tl!("Shot Templates"),
        }
        .to_string()
    }

    fn accepts(self, ext: &str) -> bool {
        let ext = ext.to_ascii_lowercase();
        match self {
            Kind::Drawings => ext == tooncraft_interop::drawing_file::EXTENSION,
            Kind::Sounds => ["wav", "aif", "aiff", "mp3", "m4a", "aac", "flac", "ogg", "opus"].contains(&ext.as_str()),
            Kind::Palettes => ext == "gpl" || ext == "aco",
            Kind::Brushes => ext == "toonbrush",
            Kind::Shots => ext == tooncraft_format::EXTENSION,
        }
    }
}

#[derive(Default)]
pub struct Assets {
    pub kind: Kind,
    /// The files of `kind`, sorted by name (`None`: not read yet).
    files: Option<Vec<PathBuf>>,
    pub chosen: usize,
    /// The folder used instead of the preferences' (tests).
    #[cfg(test)]
    pub folder: Option<PathBuf>,
}

impl Assets {
    /// Read the folder again when it is next shown.
    pub fn rescan(&mut self) {
        self.files = None;
    }
}

/// The user's own asset folder, beside their other settings.
fn default_folder() -> Option<PathBuf> {
    crate::keys::overrides_path().and_then(|p| p.parent().map(|d| d.join("assets")))
}

/// The library folder: the one set in the preferences, else the user's own.
pub fn folder(app: &ToonApp) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(f) = &app.assets.folder {
        return Some(f.clone());
    }
    let set = app.preferences.prefs.asset_folder.trim();
    if set.is_empty() { default_folder() } else { Some(PathBuf::from(set)) }
}

/// The files of `kind` in `dir`, sorted by name, within the caps.
fn scan(dir: &Path, kind: Kind) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir.join(kind.folder())) else { return Vec::new() };
    let mut files: Vec<PathBuf> = rd
        .take(MAX_SCAN)
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()).is_some_and(|x| kind.accepts(x)))
        .collect();
    files.sort();
    files.truncate(MAX_FILES);
    files
}

/// Most names tried for one file (`name`, `name 2` … `name 10000`).
const MAX_NAMES: usize = 10_000;

/// The names to try for a new file: `<dir>/<name>.<ext>`, then with ` 2`, ` 3` …; the name is
/// made safe for the file system.
fn candidates(dir: &Path, name: &str, ext: &str) -> impl Iterator<Item = PathBuf> {
    let base = tooncraft_interop::safe_file_name(if name.trim().is_empty() { "untitled" } else { name.trim() });
    let dir = dir.to_path_buf();
    let ext = ext.to_string();
    (1..=MAX_NAMES).map(move |n| if n == 1 { dir.join(format!("{base}.{ext}")) } else { dir.join(format!("{base} {n}.{ext}")) })
}

/// Write `bytes` as a new file in `dir` named after `name`, never replacing a file: the bytes go
/// to a temporary file first, which is then hard-linked under the first name not taken (a link
/// fails when the name exists, even if another artist took it a moment ago). Without hard links
/// (some shares) each name is created exclusively and written in place.
pub fn publish(dir: &Path, name: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write;
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".adding-{}-{n}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let written = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: {e}", tmp.display()));
    }
    let mut result = Err(tl!("Every name for this asset is taken").to_string());
    for path in candidates(dir, name, ext) {
        let made = match std::fs::hard_link(&tmp, &path) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                std::fs::OpenOptions::new().write(true).create_new(true).open(&path).and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
            }
            other => other,
        };
        match made {
            Ok(()) => {
                result = Ok(path);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                result = Err(format!("{}: {e}", path.display()));
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    result
}

/// The kind's folder in the library, made when missing.
fn kind_dir(app: &ToonApp, kind: Kind) -> Result<PathBuf, String> {
    let root = folder(app).ok_or_else(|| tl!("There is no asset library folder on this system").to_string())?;
    let dir = root.join(kind.folder());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// Write `bytes` to a new file of `kind` named after `name`.
fn add_bytes(app: &ToonApp, kind: Kind, name: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    publish(&kind_dir(app, kind)?, name, ext, bytes)
}

/// Put the current shot's asset of `kind` into the library: the chosen drawing-library item, the
/// first sound clip at or before the current frame, the current palette, the current brush, or
/// the whole shot as a template.
pub fn add_current(app: &mut ToonApp, ctx: &egui::Context, kind: Kind) {
    let result: Result<PathBuf, String> = match kind {
        Kind::Drawings => {
            let item = crate::drawing_library::chosen_item(ctx, app);
            match item.and_then(|i| app.engine.project.library.get(i).map(|it| (i, it.name.clone()))) {
                Some((item, name)) => kind_dir(app, kind).and_then(|d| {
                    // the item's file is made beside the library, then published under a free name
                    let tmp = d.join(format!(".item-{}.tmp", std::process::id()));
                    let made = app.run(Command::SaveLibraryFile { item, path: tmp.to_string_lossy().into_owned() });
                    let bytes = std::fs::read(&tmp);
                    let _ = std::fs::remove_file(&tmp);
                    match (made, bytes) {
                        (true, Ok(b)) => publish(&d, &name, tooncraft_interop::drawing_file::EXTENSION, &b),
                        _ => Err(tl!("The item was not saved").to_string()),
                    }
                }),
                None => Err(tl!("Choose an item in the Drawing Library first").to_string()),
            }
        }
        Kind::Sounds => {
            let f = app.frame as i32;
            let clip = app.engine.project.sounds.iter().filter(|s| s.offset <= f).max_by_key(|s| s.offset).or(app.engine.project.sounds.first()).cloned();
            match clip {
                Some(c) => {
                    let p = Path::new(&c.name);
                    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "sound".into());
                    let ext = p.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "wav".into());
                    add_bytes(app, kind, &stem, &ext, &c.bytes)
                }
                None => Err(tl!("The shot has no sound").to_string()),
            }
        }
        Kind::Palettes => {
            // the palette the Colour panel shows (the built-in Basic one too)
            let p = crate::colour_tools::shown(app);
            add_bytes(app, kind, &p.name, "gpl", tooncraft_interop::palette::to_gpl(&p).as_bytes())
        }
        Kind::Brushes => {
            let b = app.brush();
            let typed = app.library.new_name.trim().to_string();
            let name = if typed.is_empty() { format!("{:?}", b.kind) } else { typed };
            let tip = b.tip.and_then(|id| app.engine.project.tips.get(&id).cloned());
            tooncraft_engine::preset::Preset::new(&name, &b, tip.as_deref(), None)
                .to_bytes()
                .and_then(|bytes| add_bytes(app, kind, &name, tooncraft_engine::preset::EXTENSION, &bytes))
        }
        Kind::Shots => {
            let name = app.engine.project.name.clone();
            match tooncraft_format::to_bytes(&app.engine.project) {
                Ok(bytes) => add_bytes(app, kind, &name, tooncraft_format::EXTENSION, &bytes),
                Err(e) => Err(e.to_string()),
            }
        }
    };
    match result {
        Ok(p) => app.set_status(tlf!("Added {file} to the asset library", file = p.display())),
        Err(e) => app.set_status(tlf!("Not added to the asset library: {error}", error = e)),
    }
    app.assets.rescan();
}

/// Use the library file `path` of `kind` in the current shot.
pub fn use_file(app: &mut ToonApp, kind: Kind, path: &Path) {
    let p = path.to_string_lossy().into_owned();
    match kind {
        Kind::Drawings => {
            if app.run(Command::OpenLibraryFile { path: p, placement: Default::default() }) {
                app.set_status(tl!("Added to the shot's Drawing Library"));
            }
        }
        Kind::Sounds => {
            let track = app.engine.project.sounds.iter().map(|s| s.track + 1).max().unwrap_or(0);
            if app.run(Command::AddSound { path: p, offset: app.frame as i32, track }) {
                app.set_status(tl!("Sound added at the current frame"));
            }
        }
        Kind::Palettes => crate::colour_tools::open_file(app, path),
        Kind::Brushes => match app.library.library.import(path, tl!("Asset library")) {
            Ok(id) => {
                crate::brush_library::use_brush(app, &id);
                app.set_status(tl!("Brush added to your brushes"));
            }
            Err(e) => app.set_status(e),
        },
        Kind::Shots => crate::unsaved::request(app, crate::unsaved::Replace::Template(path.to_path_buf())),
    }
}

pub fn panel(app: &mut ToonApp, ui: &mut egui::Ui) {
    let dir = folder(app);
    ui.horizontal_wrapped(|ui| {
        match &dir {
            Some(d) => ui.weak(tlf!("Folder: {folder}", folder = d.display())),
            None => ui.weak(tl!("No asset library folder on this system.")),
        };
        if ui.button(tl!("Choose Folder…")).on_hover_text(tl!("A folder everyone on the team can reach, such as a network share")).clicked()
            && let Some(f) = rfd::FileDialog::new().pick_folder()
        {
            app.preferences.prefs.asset_folder = f.to_string_lossy().into_owned();
            crate::preferences::save_now(app);
            app.assets.rescan();
        }
        if ui.button(tl!("Reload")).clicked() {
            app.assets.rescan();
        }
    });
    ui.horizontal_wrapped(|ui| {
        for k in Kind::ALL {
            if ui.selectable_label(app.assets.kind == k, k.label()).clicked() && app.assets.kind != k {
                app.assets.kind = k;
                app.assets.chosen = 0;
                app.assets.rescan();
            }
        }
    });
    ui.separator();
    let kind = app.assets.kind;
    if app.assets.files.is_none() {
        app.assets.files = Some(dir.as_deref().map(|d| scan(d, kind)).unwrap_or_default());
    }
    let add = match kind {
        Kind::Drawings => tl!("Add Chosen Drawing Item"),
        Kind::Sounds => tl!("Add Sound Clip Here"),
        Kind::Palettes => tl!("Add Current Palette"),
        Kind::Brushes => tl!("Add Current Brush"),
        Kind::Shots => tl!("Add This Shot as a Template"),
    };
    if ui.add_enabled(dir.is_some(), egui::Button::new(add)).clicked() {
        add_current(app, &ui.ctx().clone(), kind);
    }
    let files = app.assets.files.clone().unwrap_or_default();
    if files.is_empty() {
        ui.weak(tl!("Nothing here yet."));
        return;
    }
    app.assets.chosen = app.assets.chosen.min(files.len() - 1);
    egui::ScrollArea::vertical().id_salt("asset-files").max_height(260.0).show(ui, |ui| {
        for (i, f) in files.iter().enumerate() {
            let name = f.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let r = ui.selectable_label(app.assets.chosen == i, &name);
            if r.clicked() {
                app.assets.chosen = i;
            }
            if r.double_clicked() {
                use_file(app, kind, f);
            }
        }
    });
    let use_label = match kind {
        Kind::Drawings => tl!("Add to Shot Library"),
        Kind::Sounds => tl!("Add Sound at Current Frame"),
        Kind::Palettes => tl!("Add Palette to Shot"),
        Kind::Brushes => tl!("Use Brush"),
        Kind::Shots => tl!("New Shot from Template"),
    };
    if let Some(f) = files.get(app.assets.chosen).cloned()
        && ui.button(use_label).clicked()
    {
        use_file(app, kind, &f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_paths_never_overwrite_and_names_are_safe() {
        struct Rm(PathBuf);
        impl Drop for Rm {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!("tooncraft-assets-free-{}", std::process::id()));
        let _rm = Rm(dir.clone());
        std::fs::create_dir_all(dir.join("sounds")).unwrap();
        let a = publish(&dir, "../Blink", "gpl", b"one").unwrap();
        assert_eq!(a.parent(), Some(dir.as_path()), "a name cannot leave the folder");
        let b = publish(&dir, "../Blink", "gpl", b"two").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&a).unwrap(), b"one", "the first file is kept");
        assert_eq!(publish(&dir, "  ", "gpl", b"x").unwrap().file_name().and_then(|s| s.to_str()), Some("untitled.gpl"));
        // many artists adding the same name at once all keep their files
        let made: Vec<PathBuf> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8u8)
                .map(|i| {
                    let dir = dir.clone();
                    s.spawn(move || publish(&dir, "Same", "gpl", &[i]).unwrap())
                })
                .collect();
            hs.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        let mut names: Vec<_> = made.iter().collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 8, "eight different files");
        let mut contents: Vec<u8> = made.iter().map(|p| std::fs::read(p).unwrap()[0]).collect();
        contents.sort();
        assert_eq!(contents, (0..8).collect::<Vec<u8>>(), "nobody's file was replaced");
        assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")), "no temporary files left");
        // the scan sees only its kind's files
        std::fs::write(dir.join("sounds/line.WAV"), b"x").unwrap();
        std::fs::write(dir.join("sounds/notes.txt"), b"x").unwrap();
        assert_eq!(scan(&dir, Kind::Sounds).len(), 1);
        assert!(scan(&dir, Kind::Brushes).is_empty());
    }
}
