//! Check-out and check-in of shots for several artists (see `docs/checkout.md` and
//! `tooncraft_format::lock`). A shot someone else has checked out opens read-only, with a bar over
//! the canvas that says who has it and offers Open a Copy, Take Over and Reload. The lock is read
//! again when a shot opens, before every save and every half minute.

use std::path::{Path, PathBuf};

use tooncraft_format::lock::{self, Lock, LockError};

use crate::app::ToonApp;

/// How often the lock is read again, seconds.
const RECHECK: f64 = 30.0;

#[derive(Default)]
pub struct Checkout {
    /// Our lock on the open shot.
    pub held: Option<Lock>,
    /// Someone else's lock on the open shot (it is read-only).
    pub theirs: Option<Lock>,
    /// The lock is damaged (the shot is read-only until taken over).
    pub damaged: bool,
    /// The shot file's size and hash when it was opened or last saved here.
    opened: Option<(u64, String)>,
    /// Their lock went away since: the shot can be reloaded to edit.
    pub released: bool,
    /// Take Over was asked for and waits for a yes.
    pub confirm_take_over: bool,
    last_check: f64,
}

/// The artist's name: Preferences ▸ General ▸ Your name, else the account's name.
pub fn artist(app: &ToonApp) -> String {
    let n = app.preferences.prefs.name.trim();
    if !n.is_empty() {
        return n.to_string();
    }
    ["USER", "USERNAME"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty())).unwrap_or_default()
}

fn fingerprint(p: &Path) -> Option<(u64, String)> {
    let bytes = std::fs::read(p).ok()?;
    Some((bytes.len() as u64, lock::content_hash(&bytes)))
}

/// Is `l` ours: written by this artist on this computer (so a lock survives a restart)?
fn is_ours(app: &ToonApp, l: &Lock) -> bool {
    app.checkout.held.as_ref().is_some_and(|h| h.token == l.token) || (l.artist == artist(app).trim() && l.machine == lock::machine_name())
}

fn holder(l: &Lock) -> String {
    let local = l.since.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string();
    tlf!("Checked out by {artist} on {machine} since {time} ({age} ago)", artist = l.artist, machine = l.machine, time = local, age = lock::age(l)).to_string()
}

/// Read the lock of the open shot again and set the shot read-only (or not) to match.
pub fn refresh(app: &mut ToonApp) {
    let Some(path) = app.path.clone() else {
        app.checkout = Checkout::default();
        app.engine.set_read_only(None);
        return;
    };
    match lock::read(&path) {
        Ok(Some(l)) if is_ours(app, &l) => {
            app.checkout.held = Some(l);
            app.checkout.theirs = None;
            app.checkout.damaged = false;
            app.engine.set_read_only(None);
        }
        Ok(Some(l)) => {
            if app.checkout.held.take().is_some() {
                app.set_status(tlf!("Your check-out was taken over: {who}", who = holder(&l)));
            }
            app.engine.set_read_only(Some(holder(&l)));
            app.checkout.theirs = Some(l);
            app.checkout.damaged = false;
        }
        Ok(None) => {
            if app.checkout.theirs.take().is_some() {
                // they checked in: our copy may be old, so it stays read-only until reloaded
                app.checkout.released = true;
            } else if !app.checkout.released {
                app.engine.set_read_only(None);
            }
            if app.checkout.held.take().is_some() {
                app.set_status(tl!("Your check-out is gone: the lock file was removed"));
            }
            app.checkout.damaged = false;
        }
        Err(e) => {
            app.checkout.damaged = true;
            app.engine.set_read_only(Some(e.to_string()));
        }
    }
}

/// After a shot was opened (or a new one started).
pub fn opened(app: &mut ToonApp) {
    app.checkout = Checkout::default();
    app.engine.set_read_only(None);
    app.checkout.opened = app.path.as_deref().and_then(fingerprint);
    refresh(app);
}

/// After the open shot was saved at its path (`before` is the path it had before the save): the
/// lock holder's lock records the new file; a save to another file (Save As, Save New Version)
/// gives the old shot's lock back, since this session now works on the new file.
pub fn saved(app: &mut ToonApp, before: Option<&Path>) {
    app.checkout.opened = app.path.as_deref().and_then(fingerprint);
    let Some(token) = app.checkout.held.as_ref().map(|l| l.token.clone()) else { return };
    match (before, app.path.clone()) {
        (Some(old), Some(new)) if old == new => match lock::note_save(&new, &token) {
            Ok(l) => app.checkout.held = Some(l),
            Err(e) => app.set_status(tlf!("Saved, but the check-out lock could not be updated: {error}", error = e)),
        },
        (Some(old), _) => {
            let _ = lock::release(old, &token);
            app.checkout.held = None;
            app.set_status(tlf!("Saved as a new file; the check-out of {file} was given back", file = old.display()));
        }
        _ => {}
    }
}

/// Before saving to `target`: false (with a message) when someone else has that shot checked out
/// or took our lock.
pub fn may_save(app: &mut ToonApp, target: &Path) -> bool {
    if app.path.as_deref() != Some(target) {
        // Save As over another shot: refused when someone else has it checked out
        return match lock::read(target) {
            Ok(Some(l)) if !(l.artist == artist(app).trim() && l.machine == lock::machine_name()) => {
                let who = holder(&l);
                app.set_status(tlf!("Not saved: {who}", who = who));
                false
            }
            Ok(_) => true,
            Err(e) => {
                app.set_status(tlf!("Not saved: {error}", error = e));
                false
            }
        };
    }
    refresh(app);
    if let Some(l) = &app.checkout.theirs {
        let who = holder(l);
        app.set_status(tlf!("Not saved: {who}. Use Save As to keep your work.", who = who));
        return false;
    }
    true
}

/// Re-read the lock now and then.
pub fn tick(app: &mut ToonApp) {
    let now = app.now();
    if app.path.is_some() && now - app.checkout.last_check >= RECHECK {
        app.checkout.last_check = now;
        refresh(app);
    }
}

fn shot_path(app: &mut ToonApp) -> Option<PathBuf> {
    let p = app.path.clone();
    if p.is_none() {
        app.set_status(tl!("Save the shot first: a check-out needs its file"));
    }
    p
}

pub fn check_out(app: &mut ToonApp) {
    let Some(path) = shot_path(app) else { return };
    if fingerprint(&path) != app.checkout.opened {
        app.set_status(tl!("The shot changed on disk since you opened it: reload it before checking it out"));
        return;
    }
    match lock::check_out(&path, &artist(app), &lock::machine_name()) {
        Ok(l) => {
            app.checkout.held = Some(l);
            app.set_status(tl!("Checked out: the shot is yours until you check it in"));
        }
        Err(LockError::Held(l)) => {
            let who = holder(&l);
            app.set_status(who);
            refresh(app);
        }
        Err(e) => app.set_status(tlf!("Not checked out: {error}", error = e)),
    }
}

pub fn check_in(app: &mut ToonApp) {
    let Some(path) = shot_path(app) else { return };
    let Some(token) = app.checkout.held.as_ref().map(|l| l.token.clone()) else {
        app.set_status(tl!("The shot is not checked out to you"));
        return;
    };
    let bytes = match tooncraft_format::to_bytes(&app.engine.project) {
        Ok(b) => b,
        Err(e) => {
            app.set_status(tlf!("Not checked in: {error}", error = e));
            return;
        }
    };
    match lock::check_in(&path, &token, &bytes) {
        Ok(copy) => {
            app.engine.mark_saved();
            app.checkout.held = None;
            app.checkout.opened = fingerprint(&path);
            app.set_status(tlf!("Checked in; this version is also kept as {file}", file = copy.display()));
        }
        Err(e) => {
            app.set_status(tlf!("Not checked in: {error}. Use Save As to keep your work.", error = e));
            refresh(app);
        }
    }
}

pub fn release(app: &mut ToonApp) {
    let Some(path) = shot_path(app) else { return };
    let Some(token) = app.checkout.held.as_ref().map(|l| l.token.clone()) else { return };
    match lock::release(&path, &token) {
        Ok(()) => {
            app.checkout.held = None;
            app.set_status(tl!("Check-out released without saving"));
        }
        Err(e) => app.set_status(tlf!("Not released: {error}", error = e)),
    }
}

/// Ask before taking the check-out over (the bar shows the question).
pub fn ask_take_over(app: &mut ToonApp) {
    app.checkout.confirm_take_over = true;
}

/// Take the check-out over, then open the shot again from disk, so this session edits the last
/// version saved (never an older copy it had open). Edits not saved here are asked about first
/// (Save, Discard or Cancel), like any other way of replacing the open shot.
pub fn take_over(app: &mut ToonApp) {
    app.checkout.confirm_take_over = false;
    let Some(path) = shot_path(app) else { return };
    crate::unsaved::request(app, crate::unsaved::Replace::TakeOver(path));
}

/// [`take_over`] once unsaved edits were dealt with.
pub fn take_over_now(app: &mut ToonApp, path: &Path) {
    let path = path.to_path_buf();
    match lock::take_over(&path, &artist(app), &lock::machine_name()) {
        Ok(_) => {
            app.open(&path);
            app.set_status(tl!("Taken over: the shot was opened again from disk and is checked out to you"));
        }
        Err(e) => app.set_status(tlf!("Not taken over: {error}", error = e)),
    }
}

/// Keep the shot as an unsaved copy, free to edit (Save As to keep it).
pub fn open_copy(app: &mut ToonApp) {
    app.path = None;
    app.checkout = Checkout::default();
    app.engine.set_read_only(None);
    app.set_status(tl!("Working on a copy: use Save As to keep it"));
}

/// The bar over the canvas while the shot is someone else's.
pub fn bar(app: &mut ToonApp, ui: &mut egui::Ui) {
    let text = if let Some(l) = &app.checkout.theirs {
        holder(l)
    } else if app.checkout.damaged {
        tl!("The shot's lock file is damaged, so it is read-only").to_string()
    } else if app.checkout.released {
        tl!("The shot was checked in elsewhere: reload it to see the new version and edit it").to_string()
    } else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(egui::Color32::from_rgb(235, 170, 40), text);
        if app.checkout.released {
            if ui.button(tl!("Reload")).clicked()
                && let Some(p) = app.path.clone()
            {
                crate::unsaved::request(app, crate::unsaved::Replace::Open(p));
            }
        } else {
            if ui.button(tl!("Open a Copy")).on_hover_text(tl!("Edit a copy that is saved somewhere else")).clicked() {
                open_copy(app);
            }
            if app.checkout.confirm_take_over {
                ui.label(tl!("Take the shot from them? Work they have not saved stays on their computer."));
                if ui.button(tl!("Yes, Take Over")).clicked() {
                    take_over(app);
                }
                if ui.button(tl!("Keep Read-Only")).clicked() {
                    app.checkout.confirm_take_over = false;
                }
            } else if ui
                .button(tl!("Take Over…"))
                .on_hover_text(tl!("Take the check-out, for example after a crash; the other artist's lock is recorded"))
                .clicked()
            {
                ask_take_over(app);
            }
        }
    });
}
