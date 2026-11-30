# Check-out and check-in of shots

Several artists share shots in one folder that everyone can reach: a network share (SMB or NFS) or a
synced folder (Nextcloud, Syncthing, Dropbox, OneDrive). There is no server. A small lock file
beside the shot says who is working on it; everyone else opens the shot read-only until it is
checked in again.

## The lock file

**File ▸ Check Out** writes `<shot>.toon.lock` beside `<shot>.toon`. The whole lock is written to a
temporary file first and then hard-linked into place, which fails when a lock exists, so only one
artist can hold it and nobody reads a half-written lock (where a file system has no hard links, the
lock is created with create-new instead). It is JSON:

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
- `token` is unique to each check-out (a hash of the time, the process and a counter; it is not a
  secret). Only the session holding the token may check in or release.
- `size` and `hash` (a content hash of the `.toon` file) are the shot as it was checked out.
- The file is read as hostile input: at most 64 KB, unknown fields ignored, text cut to the same
  lengths as comment authors.

## Opening a shot

- **No lock, or our own token:** the shot opens as usual.
- **Someone else's lock:** the shot opens **read-only**. A bar over the canvas says "Checked out
  by Ann on studio-3 since 14:05 (2 h ago)" and offers:
  - **Open a Copy**: the shot opens as an unsaved copy (Save As to keep it);
  - **Take Over…**: asks first, then rewrites the lock with our name and a new token, keeping the
    old holder in `previous`, and opens the shot again from disk, so the work goes on from the last
    version saved, never from an older copy this session had open. It is meant for a lock left by a
    crash or by someone away.
- Read-only means every command that changes the shot is refused with the bar's message; viewing,
  playback, export and comments on a copy still work. Save is disabled; Save As works and makes an
  unlocked copy elsewhere.
- The lock is read again every 30 seconds and before every save, so a shot checked in elsewhere
  shows **Reload** in the bar and becomes editable after it. A lock written by the same artist on the
  same computer (after a crash or a restart) is still theirs.

## Check-in

**File ▸ Check In** saves through the existing journaled, atomic save, keeps a dated copy through
the versioned saves (`shot_v004.toon`) so every check-in can be gone back to, then deletes the lock,
but only when the lock still carries our token.

The check-in is refused, with Save As offered, when:

- the lock is gone or holds another token (someone took over): our work is never lost and never
  overwrites theirs;
- the `.toon` file on disk no longer matches the size and hash recorded at check-out (it was changed
  by someone or something else).

Saving while the shot is checked out to you updates the size and hash in the lock, so the check-in
compares against your own last save. Save As or Save New Version to another file gives the old
shot's lock back (this session now works on the new file), and Save As over a shot someone else has
checked out is refused.

**Release** gives the lock back without saving. **Check Out** on a shot whose file changed since it
was opened is refused with a message to reload it first.

## Sync folders

Sync tools copy files after the fact, so create-new is atomic only on one machine. Two artists
checking out the same shot within seconds of each other on different machines can both succeed.
ToonCraft reads the lock again every 30 seconds and before every save; when the token is no longer
ours it says so, switches the shot to read-only and leaves Save As. A real network share has no
such window.

Nothing stops someone editing the file in another program or deleting the lock by hand; the hash
check at check-in catches the first, and the read-back catches the second.

## Command line

`tooncraft-cli checkout | checkin | release | lock-status <shot.toon> [--artist NAME]` let a pipeline
script show and manage locks; the artist is `--artist`, else `TOONCRAFT_ARTIST`, else the account's
name, and a lock is theirs when it names that artist on this computer. `checkin` keeps a numbered
copy of the shot as it is on disk and removes the lock; it does not compare the file with the
check-out, since command-line runs change the shot on disk in between. Commands that save a shot (`run`,
`run-script` …) refuse a shot someone else has checked out.

The machine name comes from `HOSTNAME`, `COMPUTERNAME` or `HOST`, else the system's host-name file.

## What this does not do

- No accounts or permissions: the name is what an artist types. Anyone with the folder can take
  over a lock, on purpose, with a record of it.
- No merging of two artists' changes to one shot; one shot has one artist at a time.

## Questions for the user

1. Is a shared folder (network share or synced folder) the setup to aim at, rather than a small
   server? (The pass 4 brief says file-based with no server; this design follows that.)
2. Is a free-text name in Preferences enough as the artist's identity, with no accounts?
