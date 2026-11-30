# The `.toon` file

A ZIP archive (PKWARE APPNOTE), written and read with craft-zip.

| Entry | Contents |
|---|---|
| `mimetype` | `application/vnd.storyteller.tooncraft`, first, stored |
| `project.json` | `{"format":"tooncraft","version":1,"app","saved_at","project":{name,width,height,fps,length,paper,layers,onion,light_table},"drawings":[{id,tiles}]}` |
| `drawings/<id>.tiles` | `TCT1`, u32 LE tile count, then per tile u32 LE tile index (row-major, 64 px tiles) and 16384 bytes of premultiplied RGBA8 |
| `audio/sound-<n>` | a sound file as imported (any format craft-audio decodes), once per file |
| `drawings/<id>.fine` | a 16-bit drawing's residuals (when its entry in `drawings` has `fine: true`): `TCF1`, u32 LE count, then per tile u32 LE tile index and 16384 signed bytes, one per channel; the 16-bit value is `8-bit value × 257 + residual` |
| `profiles/working.icc`, `profiles/proof.icc` | an ICC profile loaded from a file for the working space or the soft proof (only when `project.colour` names no built-in `id`), at most 4 MB |
| `preview.png` | frame 1, at most 256 px |
| `shots/<id>.toon` | each other shot of a project with several shots: a whole `.toon` of its own, without a shot list. `project.json` gains `shot_id` (this shot's id) and `shots` (the list in order: `id`, and `current` for the shot being edited). Files of one shot have neither, as before |

`project` may hold `deep: true` (the drawings keep 16 bits per channel; see `drawings/<id>.fine`) and `colour`: the working space and proof profile (`working`, `proof`, each a built-in `id` such as `srgb`, `display-p3`, `coated-fogra39`, or a loaded profile's `name`), `intent` (`perceptual`, `relative`, `saturation`, `absolute`), `black_point`, `paper_white` and `gamut_warning`. Drawing colours are in the working space (sRGB when absent). A profile that is missing or does not parse is replaced by sRGB (working) or the default press (proof); the shot still opens.

`project` may also hold `pegs` (`id`, `name`, `parent`, `pivot`, `keys` with `frame`, `x`, `y`,
`angle`, `scale_x`, `scale_y`, `skew`, `ease`) and `camera.shakes`; a layer may name its `peg` and its
`depth`, and `clip` (clipped to the layer below). Folders may carry `locked`, `color` and `parent`
(the folder they are in). `project.marks` lists `{drawing, mark}` (`key`, `breakdown`, `inbetween`).
`project.vectors` lists `{drawing, strokes}`: each stroke has `color` and `points` (`x`, `y`, `width`),
the centre line of a line on a layer with `"vector": true`; the drawing's tiles hold the painted line,
so readers that ignore `vectors` still show it. Loaders keep strokes only for drawings that exist,
clamp every number and refuse a shot with more than 4 000 000 vector points.
Older readers ignore these fields; loaders drop unknown parents, break loops and clamp values.

Layers list bottom to top; each has `id`, `name`, `visible`, `locked`, `opacity` and `cells`, one per
frame: `"blank"`, `"hold"` or `{"key": <drawing id>}`. A layer may have `effects`: a list, run in order, of
`{"enabled", "kind": {"type": "blur", "radius": 4, …}, "keys": [{"frame", "value": {…}}], "blend", "mix"}`; the
kinds and their parameters are `tooncraft_fx::EffectKind`, and loading clamps every parameter
and drops keys of another kind. `opacity_keys` (`[{"frame", "opacity"}]`) animate the opacity, and
`matte` (`"inside"` / `"outside"`) makes the layer a matte for the layers right below it. `saved_at` is RFC 3339 UTC (chrono).

Readers must refuse a higher `version` with a clear message, cap entries and expanded size, and
repair rather than reject inconsistent cells (holds with nothing to hold and keys to missing
drawings become blanks). ToonCraft's loader is property-tested with random corruption.

Sound: `sounds` lists the clips (`name`, `offset` frame, `track`, `trim_start`, `length`, `fade_in`,
`fade_out` in seconds, `volume`, `volume_keys` `[{"frame", "gain"}]`, `muted`, and the `entry` of
its file); `audio_tracks` holds each track's `name`, `muted`, `solo` and `volume`. Files written
before clips have one `soundtrack` (`name`, `offset`, `entry: "audio/soundtrack"`), which loads as a
single clip.

`project.library` is the shot's drawing library: `[{"name", "cells"}]`, cells as on a layer (the first is
never a hold). Its drawings are ordinary entries of `drawings`. Loading keeps at most 256 items of 1024
cells, cuts names to 80 characters, turns keys to missing drawings into blanks and drops empty items.

`project.review` holds the shot's review: `comments` (`[{"id", "frame", "author", "at", "text",
"resolved", "replies": [{"author", "at", "text"}]}]`, frames 0-based, `at` an RFC 3339 UTC time),
drawn `notes` (`[{"frame", "colour", "width", "points": [[x, y], …]}]` in canvas pixels) and `next_id`.
Review notes are never rendered or exported. On load, comments and notes past the shot's end are
dropped, texts and counts are capped (4096 comments, 256 replies each, 4000 characters, 4 MB of text
in all, 8192 notes, one million note points in all), duplicate ids are renumbered, and a missing or
malformed `at` reads as the start of 1970 instead of failing the load.

## Drawing files

A `.toondrawings` file is one drawing-library item to use in other shots: a ZIP whose first entry is
a stored `mimetype` (`application/vnd.storyteller.tooncraft-drawings`), then `item.json`
(`{"format":"tooncraft-drawings","version":1,"name","width","height","cells":["blank" | "hold" | {"key": <drawing index>}],"drawings":<count>}`)
and `drawings/<index>.png`, one straight-alpha PNG per drawing at `width`×`height`. Readers cap the file
at 256 MB, the drawings at 1024 and the pictures at the declared size before decoding, and repair the
cells like a shot's (keys past the drawings and orphan holds become blanks, at most 1024 cells kept).

A layer's `mouth_chart` maps mouths (`rest`, `closed`, `open`, `wide`, `round`, `pucker`, `teeth`,
`tongue`, `consonant`) to drawing ids.

## Mouth sheets

Plain UTF-8 text, one item per line, `#` starts a comment, blank lines are ignored.

- **ToonCraft mouth sheet** (`.txt`): the first line is `tooncraft-mouths 1`; an optional
  `fps N` line gives the frame rate the frames count in; then `FRAME MOUTH` lines, one per change,
  frames from 1, mouths by the names above. Example: `tooncraft-mouths 1` / `fps 24` / `1 rest` /
  `5 open` / `9 closed`.
- **Switch data** (`.dat`): the first line is `MohoSwitch1`, then `FRAME NAME` lines with frames
  from 1 and the phoneme-group names `AI`, `E`, `O`, `U`, `WQ`, `MBP`, `FV`, `L`, `etc`, `rest`
  (read case-insensitively; our names are accepted too).

Readers refuse a missing header, frame 0, frames past 2^20 and unknown mouths with the line
number, and read at most 200 000 lines.
