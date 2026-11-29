# Check-out and check-in of shots

Several artists share shots in one folder that everyone can reach: a network share (SMB or NFS) or a
synced folder (Nextcloud, Syncthing, Dropbox, OneDrive). There is no server. A small lock file
beside the shot says who is working on it; everyone else opens the shot read-only until it is
checked in again.

## The lock file

**File ▸ Check Out** writes `<shot>.toon.lock` beside `<shot>.toon`, created with create-new (an
existing file makes the call fail), so only one artist can hold it. It is JSON:

```json
{
  "format": "tooncraft-lock",
  "version": 1,
  "artist": "Ann",
  "machine": "studio-3",
  "since": "2026-11-29T14:05:00Z",
  "app": "ToonCraft 0.2.0",
  "token": "9f2c6d1e8a4b7c30",
  "size": 18234567,
  "hash": "3f1a9c0e…",
  "previous": null
}
```

- `artist` is the name set in Preferences ▸ General ▸ Your name (the same name comments use);
  `machine` is the computer's host name; `since` is UTC, written with `chrono`.
- `token` is random per check-out. Only the session holding the token may check in or release.
- `size` and `hash` (a content hash of the `.toon` file) are the shot as it was checked out.
- The file is read as hostile input: at most 64 KB, unknown fields ignored, text cut to the same
  lengths as comment authors.

## Opening a shot

- **No lock, or our own token:** the shot opens as usual.
- **Someone else's lock:** the shot opens **read-only**. A bar over the canvas says "Checked out
  by Ann on studio-3 since 14:05 (2 h ago)" and offers:
  - **Open a Copy**: the shot opens as an unsaved copy (Save As to keep it);
  - **Take Over**: rewrites the lock with our name and a new token, keeping the old holder in
    `previous`. It asks first, and is meant for a lock left by a crash or by someone away.
- Read-only means every command that changes the shot is refused with the bar's message; viewing,
  playback, export and comments on a copy still work. Save is disabled; Save As works and makes an
  unlocked copy elsewhere.
- The bar is checked again when the window gets focus and every 30 seconds, so a shot checked in
  elsewhere becomes editable after **Reload**.

## Check-in

**File ▸ Check In** saves through the existing journaled, atomic save, keeps a dated copy through
the versioned saves (`shot_v004.toon`) so every check-in can be gone back to, then deletes the lock,
but only when the lock still carries our token.

The check-in is refused, with Save As offered, when:

- the lock is gone or holds another token (someone took over): our work is never lost and never
  overwrites theirs;
- the `.toon` file on disk no longer matches the size and hash recorded at check-out (it was changed
  by someone or something else).

**Release** gives the lock back without saving. **Check Out** on a shot whose file changed since it
was opened asks to reload first.

## Sync folders

Sync tools copy files after the fact, so create-new is atomic only on one machine. Two artists
checking out the same shot within seconds of each other on different machines can both succeed.
ToonCraft reads the lock back ten seconds after checking out and again before every save; when the
token is no longer ours it warns, switches the shot to read-only and offers Save As. A sync conflict
copy of the lock (for example `shot.toon (conflicted copy).lock`) is shown as a warning too. A real
network share has no such window.

Nothing stops someone editing the file in another program or deleting the lock by hand; the hash
check at check-in catches the first, and the read-back catches the second.

## Command line

`tooncraft-cli checkout <shot.toon> [--artist NAME]`, `checkin <shot.toon>` (with the token from the
lock written by the same machine and artist) and `lock-status <shot.toon>` let a pipeline script
show and manage locks.

## What this does not do

- No accounts or permissions: the name is what an artist types. Anyone with the folder can take
  over a lock, on purpose, with a record of it.
- No merging of two artists' changes to one shot; one shot has one artist at a time.

## Questions for the user

1. Is a shared folder (network share or synced folder) the setup to aim at, rather than a small
   server? (The pass 4 brief says file-based with no server; this design follows that.)
2. Is a free-text name in Preferences enough as the artist's identity, with no accounts?
