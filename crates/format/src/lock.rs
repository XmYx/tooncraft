//! Check-out and check-in of shots for several artists, with no server (see `docs/checkout.md`).
//!
//! A lock file beside the shot (`<shot>.toon.lock`) says who is working on it. It is created with
//! create-new, so of two artists checking out on one file system only one succeeds. The lock
//! holds a random token (only the session that holds it may check in or release), and the size and
//! content hash of the shot at check-out, so a check-in over a file that changed in the meantime is
//! refused instead of overwriting someone's work.
//!
//! Lock files are read as hostile input: at most [`MAX_LOCK_BYTES`], unknown fields ignored, texts
//! cut short.

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const LOCK_FORMAT: &str = "tooncraft-lock";
pub const LOCK_VERSION: u32 = 1;
/// Largest lock file read.
pub const MAX_LOCK_BYTES: u64 = 64 << 10;
/// Longest artist or machine name kept.
const MAX_NAME: usize = 80;

/// Someone who held a lock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    pub artist: String,
    pub machine: String,
    pub since: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    pub format: String,
    pub version: u32,
    pub artist: String,
    pub machine: String,
    pub since: DateTime<Utc>,
    #[serde(default)]
    pub app: String,
    pub token: String,
    /// The shot file's size and content hash at check-out (`None`: the shot had no file yet).
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub hash: Option<String>,
    /// Who held the lock before a take-over.
    #[serde(default)]
    pub previous: Option<Holder>,
}

#[derive(Debug, thiserror::Error)]
pub enum LockError {
    #[error("checked out by {} on {} since {}", .0.artist, .0.machine, .0.since.format("%Y-%m-%d %H:%M UTC"))]
    Held(Box<Lock>),
    #[error("the shot is not checked out")]
    NotHeld,
    #[error("the lock was taken over by {} on {}", .0.artist, .0.machine)]
    TakenOver(Box<Lock>),
    #[error("the shot file changed since it was checked out; save your work as a copy")]
    Changed,
    #[error("the lock file is damaged: {0}")]
    Damaged(String),
    #[error(transparent)]
    Format(#[from] crate::FormatError),
    #[error("could not read or write the lock: {0}")]
    Io(#[from] std::io::Error),
}

pub type LockResult<T> = std::result::Result<T, LockError>;

/// Where the lock of `shot` lives.
pub fn lock_path(shot: &Path) -> PathBuf {
    let mut name = shot.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".lock");
    shot.with_file_name(name)
}

/// FNV-1a over the bytes, as 16 hex digits: a stable fingerprint to see that a file changed (the
/// size is compared too).
pub fn content_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The size and hash of the shot file as it is on disk now (`None` when there is no file).
fn fingerprint(shot: &Path) -> LockResult<Option<(u64, String)>> {
    match std::fs::metadata(shot) {
        Ok(m) if m.len() > crate::MAX_PROJECT_BYTES => Ok(Some((m.len(), String::new()))),
        Ok(_) => {
            let bytes = std::fs::read(shot)?;
            Ok(Some((bytes.len() as u64, content_hash(&bytes))))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// A token unique to this check-out (not a secret): the time, the process, a counter and an
/// address, hashed.
fn new_token() -> String {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let probe = 0u8;
    let seed = format!("{:?}{}{n}{:p}", std::time::SystemTime::now(), std::process::id(), &probe);
    content_hash(seed.as_bytes())
}

fn clean(s: &str) -> String {
    let s: String = s.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    if s.is_empty() { "Someone".into() } else { s }
}

/// The name of this computer: from the environment, else the system's host-name file
/// (`Unknown computer` without either).
pub fn machine_name() -> String {
    let env = ["HOSTNAME", "COMPUTERNAME", "HOST"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty()));
    let file = || {
        ["/proc/sys/kernel/hostname", "/etc/hostname"].iter().find_map(|p| {
            // a host name is short; a larger file is not one
            let meta = std::fs::metadata(p).ok()?;
            if meta.len() > 256 {
                return None;
            }
            std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        })
    };
    env.or_else(file).map(|s| clean(&s)).unwrap_or_else(|| "Unknown computer".into())
}

/// The lock of `shot`, if any. A lock that does not parse is [`LockError::Damaged`].
pub fn read(shot: &Path) -> LockResult<Option<Lock>> {
    let path = lock_path(shot);
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if meta.len() > MAX_LOCK_BYTES {
        return Err(LockError::Damaged("larger than 64 KB".into()));
    }
    let bytes = std::fs::read(&path)?;
    let mut l: Lock = serde_json::from_slice(&bytes).map_err(|e| LockError::Damaged(e.to_string()))?;
    if l.format != LOCK_FORMAT {
        return Err(LockError::Damaged(format!("not a ToonCraft lock ({})", l.format.chars().take(40).collect::<String>())));
    }
    l.artist = clean(&l.artist);
    l.machine = clean(&l.machine);
    l.token = l.token.chars().take(64).collect();
    l.app = l.app.chars().take(MAX_NAME).collect();
    l.hash = l.hash.map(|h| h.chars().take(64).collect());
    if let Some(p) = &mut l.previous {
        p.artist = clean(&p.artist);
        p.machine = clean(&p.machine);
    }
    Ok(Some(l))
}

fn new_lock(shot: &Path, artist: &str, machine: &str, previous: Option<Holder>) -> LockResult<Lock> {
    let fp = fingerprint(shot)?;
    Ok(Lock {
        format: LOCK_FORMAT.into(),
        version: LOCK_VERSION,
        artist: clean(artist),
        machine: clean(machine),
        since: Utc::now(),
        app: format!("ToonCraft {}", env!("CARGO_PKG_VERSION")),
        token: new_token(),
        size: fp.as_ref().map(|f| f.0),
        hash: fp.map(|f| f.1),
        previous,
    })
}

fn bytes(l: &Lock) -> LockResult<Vec<u8>> {
    serde_json::to_vec_pretty(l).map_err(|e| LockError::Damaged(e.to_string()))
}

/// Check `shot` out for `artist` on `machine`. The whole lock is written to a file of its own
/// first and then linked into place, which fails when a lock is already there, so a reader never
/// sees a half-written lock and only one artist gets it. Someone else's lock is
/// [`LockError::Held`].
pub fn check_out(shot: &Path, artist: &str, machine: &str) -> LockResult<Lock> {
    let lock = new_lock(shot, artist, machine, None)?;
    let data = bytes(&lock)?;
    let path = lock_path(shot);
    let tmp = path.with_file_name(format!(".{}.{}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), lock.token));
    {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        if let Err(e) = f.write_all(&data).and_then(|_| f.sync_all()) {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
    }
    let linked = match std::fs::hard_link(&tmp, &path) {
        // a file system without hard links (some shares): create the lock in place instead
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            std::fs::OpenOptions::new().write(true).create_new(true).open(&path).and_then(|mut f| f.write_all(&data).and_then(|_| f.sync_all()))
        }
        other => other,
    };
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => Ok(lock),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match read(shot)? {
            Some(held) => Err(LockError::Held(Box::new(held))),
            None => Err(e.into()),
        },
        Err(e) => Err(e.into()),
    }
}

/// After the lock holder saved the shot: record the file as it is now, so the check-in compares
/// against the holder's own last save.
pub fn note_save(shot: &Path, token: &str) -> LockResult<Lock> {
    let mut l = verify(shot, token)?;
    let fp = fingerprint(shot)?;
    l.size = fp.as_ref().map(|f| f.0);
    l.hash = fp.map(|f| f.1);
    craft_atomic::atomic_write(&lock_path(shot), &bytes(&l)?)?;
    Ok(l)
}

/// How long ago the lock was taken, in words ("5 min", "3 h", "2 days").
pub fn age(l: &Lock) -> String {
    let mins = (Utc::now() - l.since).num_minutes().max(0);
    match mins {
        m if m < 60 => format!("{m} min"),
        m if m < 48 * 60 => format!("{} h", m / 60),
        m => format!("{} days", m / (24 * 60)),
    }
}

/// Take the lock over from whoever holds it, keeping them as `previous`.
pub fn take_over(shot: &Path, artist: &str, machine: &str) -> LockResult<Lock> {
    let previous = match read(shot) {
        Ok(Some(l)) => Some(Holder { artist: l.artist, machine: l.machine, since: l.since }),
        Ok(None) | Err(LockError::Damaged(_)) => None,
        Err(e) => return Err(e),
    };
    let lock = new_lock(shot, artist, machine, previous)?;
    craft_atomic::atomic_write(&lock_path(shot), &bytes(&lock)?)?;
    Ok(lock)
}

/// Is the lock on disk still the one with `token`? Someone else's is [`LockError::TakenOver`].
pub fn verify(shot: &Path, token: &str) -> LockResult<Lock> {
    match read(shot)? {
        Some(l) if l.token == token => Ok(l),
        Some(l) => Err(LockError::TakenOver(Box::new(l))),
        None => Err(LockError::NotHeld),
    }
}

/// Save `bytes` (an encoded shot) as a check-in: only while the lock still carries `token` and
/// the file on disk is the one checked out. Saves through the journaled save, keeps a numbered
/// copy beside it, then removes the lock. Returns the numbered copy's path.
pub fn check_in(shot: &Path, token: &str, encoded: &[u8]) -> LockResult<PathBuf> {
    let lock = verify(shot, token)?;
    let now = fingerprint(shot)?;
    let then = lock.size.zip(lock.hash.clone());
    if now != then {
        return Err(LockError::Changed);
    }
    crate::save_bytes(shot, encoded)?;
    let copy = crate::next_version_path(shot);
    craft_atomic::atomic_write(&copy, encoded)?;
    // the lock is still ours (nobody took it over while saving) before it goes
    verify(shot, token)?;
    std::fs::remove_file(lock_path(shot))?;
    Ok(copy)
}

/// Give the lock back without saving (only with its token).
pub fn release(shot: &Path, token: &str) -> LockResult<()> {
    verify(shot, token)?;
    std::fs::remove_file(lock_path(shot))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("tooncraft-lock-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn shot_bytes(name: &str) -> Vec<u8> {
        crate::to_bytes(&tooncraft_doc::Project::new(name, 16, 16, 12, 3).unwrap()).unwrap()
    }

    #[test]
    fn one_artist_at_a_time_and_check_in_releases() {
        let d = dir("one");
        let shot = d.0.join("sc01.toon");
        std::fs::write(&shot, shot_bytes("a")).unwrap();
        let ann = check_out(&shot, "Ann", "studio-1").unwrap();
        assert_eq!(lock_path(&shot), d.0.join("sc01.toon.lock"));
        match check_out(&shot, "Bo", "studio-2") {
            Err(LockError::Held(l)) => assert_eq!((l.artist.as_str(), l.machine.as_str()), ("Ann", "studio-1")),
            other => panic!("{other:?}"),
        }
        assert!(matches!(check_in(&shot, "not-the-token", &shot_bytes("b")), Err(LockError::TakenOver(_))));
        let copy = check_in(&shot, &ann.token, &shot_bytes("b")).unwrap();
        assert!(copy.ends_with("sc01_v002.toon") && copy.is_file());
        assert_eq!(crate::load(&shot).unwrap().name, "b");
        assert!(read(&shot).unwrap().is_none(), "the lock is gone");
        assert!(check_out(&shot, "Bo", "studio-2").is_ok(), "now Bo can");
    }

    #[test]
    fn saves_by_the_holder_keep_the_check_in_possible() {
        let d = dir("saves");
        let shot = d.0.join("sc05.toon");
        std::fs::write(&shot, shot_bytes("a")).unwrap();
        let l = check_out(&shot, "Ann", "m1").unwrap();
        crate::save_bytes(&shot, &shot_bytes("saved once")).unwrap();
        note_save(&shot, &l.token).unwrap();
        check_in(&shot, &l.token, &shot_bytes("checked in")).unwrap();
        assert_eq!(crate::load(&shot).unwrap().name, "checked in");
    }

    #[test]
    fn of_many_artists_checking_out_at_once_exactly_one_gets_the_shot() {
        let d = dir("race");
        let shot = d.0.join("sc06.toon");
        std::fs::write(&shot, shot_bytes("a")).unwrap();
        let wins: usize = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|i| {
                    let shot = shot.clone();
                    s.spawn(move || check_out(&shot, &format!("artist {i}"), "m").is_ok())
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or(false) as usize).sum()
        });
        assert_eq!(wins, 1);
        assert!(read(&shot).unwrap().is_some(), "the lock is whole");
        let leftovers = std::fs::read_dir(&d.0).unwrap().filter(|e| e.as_ref().is_ok_and(|e| e.file_name().to_string_lossy().starts_with('.'))).count();
        assert_eq!(leftovers, 0, "no temporary lock files are left");
    }

    #[test]
    fn a_lock_says_how_old_it_is() {
        let mut l = check_out(&dir("age").0.join("sc07.toon"), "Ann", "m").unwrap();
        l.since -= chrono::Duration::hours(3);
        assert_eq!(age(&l), "3 h");
        l.since -= chrono::Duration::days(2);
        assert_eq!(age(&l), "2 days");
    }

    #[test]
    fn a_changed_file_or_a_take_over_refuses_the_check_in() {
        let d = dir("changed");
        let shot = d.0.join("sc02.toon");
        std::fs::write(&shot, shot_bytes("a")).unwrap();
        let ann = check_out(&shot, "Ann", "m1").unwrap();
        std::fs::write(&shot, shot_bytes("edited elsewhere")).unwrap();
        assert!(matches!(check_in(&shot, &ann.token, &shot_bytes("b")), Err(LockError::Changed)));
        assert_eq!(crate::load(&shot).unwrap().name, "edited elsewhere", "nothing was overwritten");
        // Bo takes over: Ann's token no longer works, and Bo's lock remembers her
        let bo = take_over(&shot, "Bo", "m2").unwrap();
        assert_eq!(bo.previous.as_ref().map(|p| p.artist.as_str()), Some("Ann"));
        assert!(matches!(release(&shot, &ann.token), Err(LockError::TakenOver(_))));
        release(&shot, &bo.token).unwrap();
        assert!(matches!(release(&shot, &bo.token), Err(LockError::NotHeld)));
    }

    #[test]
    fn a_new_shot_without_a_file_can_be_checked_out_and_in() {
        let d = dir("new");
        let shot = d.0.join("sc03.toon");
        let l = check_out(&shot, " ", "m").unwrap();
        assert_eq!(l.artist, "Someone");
        assert_eq!(l.size, None);
        check_in(&shot, &l.token, &shot_bytes("first")).unwrap();
        assert!(shot.is_file());
    }

    #[test]
    fn hostile_lock_files_are_errors() {
        let d = dir("hostile");
        let shot = d.0.join("sc04.toon");
        std::fs::write(lock_path(&shot), b"{not json").unwrap();
        assert!(matches!(read(&shot), Err(LockError::Damaged(_))));
        std::fs::write(lock_path(&shot), vec![b' '; MAX_LOCK_BYTES as usize + 1]).unwrap();
        assert!(matches!(read(&shot), Err(LockError::Damaged(_))));
        let long = "x".repeat(10_000);
        let json =
            format!(r#"{{"format":"tooncraft-lock","version":1,"artist":"{long}","machine":"\u0007","since":"2026-11-29T14:05:00Z","token":"t","extra":1}}"#);
        std::fs::write(lock_path(&shot), json).unwrap();
        let l = read(&shot).unwrap().unwrap();
        assert_eq!(l.artist.chars().count(), MAX_NAME);
        assert_eq!(l.machine, "Someone");
        // a damaged lock still blocks a check-out (create-new fails) and can be taken over
        std::fs::write(lock_path(&shot), b"{not json").unwrap();
        assert!(matches!(check_out(&shot, "A", "m"), Err(LockError::Damaged(_))));
        assert!(take_over(&shot, "A", "m").is_ok());
    }

    #[test]
    fn the_hash_sees_any_change() {
        assert_ne!(content_hash(b"abc"), content_hash(b"abd"));
        assert_eq!(content_hash(b""), "cbf29ce484222325");
        assert_ne!(new_token(), new_token());
    }
}
