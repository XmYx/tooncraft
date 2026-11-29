# Scripting

ToonCraft embeds [Rhai](https://rhai.rs) 1.27 (`MIT OR Apache-2.0`), a small scripting language
written in Rust, in the `tooncraft-script` crate. ModelCraft made the same choice after measuring
Rhai against Rune (see its `docs/scripting.md`). Rhai's 1.x API is stable. Its map literals are the
JSON form of a command, and every error carries a line and column. The crate has no UI.

```
tooncraft-cli run-script shot.toon examples/scripts/number_layers.rhai --arg prefix=Level
tooncraft-cli batch-script examples/scripts/mark_seconds.rhai a.toon b.toon c.toon --out-dir marked
```

```rhai
// Number every drawing exposure on the top layer as a note, on twos
let top = layer_count() - 1;
for f in range(0, length(), 2) {
    if drawing_at(top, f) != () {
        run(#{cmd: "set_marker", frame: f, text: `key ${f + 1}`});
    }
}
```

## In the app

The Script panel (Window ▸ Script, or the Script workspace in the top bar, `--layout scripting`)
edits a script and runs it on the open shot: Run, Edit ▸ Run Script (F5, remappable in the
shortcut editor) or Ctrl+Enter in the editor. The run starts on the current frame and layer, is one
undo step named after the script file, and is limited to 5 seconds because it runs on the window's
thread (the window waits for it). What the script prints goes to the log below the editor (the
last 2000 lines, 512 KiB in all, each cut at 400 characters); an error says where, Go to Line puts
the cursor there, and nothing is changed. Arguments are `name=value` pairs separated by `;`. New
Script, Open Script…, Save Script and Save Script As… are commands too (Find Command, the panel's
`⋯` menu); New and Open ask before discarding unsaved changes. A script is at most 1 MiB in the
editor, on disk and in a run.

## Tool scripts and plugins

Next to the preferences (`TOONCRAFT_CONFIG_DIR` moves them) are two folders the Script panel's
**Tools and plugins** list reads at start and on Reload:

- `scripts/`: every `.rhai` file is a **tool script**, a button that runs it on the shot (one
  undo step, from the current frame and layer). **Add to Palette** puts the button in the tool
  palette shown (palette id `script:user/<file>`).
- `plugins/<name>/plugin.json`: a **plugin**. It does nothing until it is enabled in the list.
  Then its tools are buttons too (`script:plugin/<name>/<tool>`), and its effect stacks are offered
  as "Add … to the Layer" (one undo step).
  - Enabling is kept for the plugin's content: a fingerprint of its manifest and every tool
    script. A plugin whose files change is off again, and its row says so, until it is enabled
    again.
  - A plugin's scripts are read once, when the plugin is read, so what runs is what was enabled.
  - The fingerprint tells changes apart; it is not a signature. Whoever can write the plugins
    folder can also write the preferences.

Any tool can go in one of nine **command slots** from its row in the list. Tool Script 1 to 9
(`script.slot_1` …) are registry commands, Alt+1 to Alt+9 by default, so a slotted script gets a
key, a pen button, Find Command, palettes and the radial menu like any command. The menu shows
the slot with its script's name.

A plugin is data and sandboxed scripts only. ToonCraft never loads native code from a plugin, so a
plugin can do what a command can and nothing else: no files, network or programs. Its effects are
stacks of ToonCraft's own effects with their parameters, written as in a shot file's layer
effects, and sanitized when they are added. An example is `examples/plugins/glow-helpers`:

```json
{
  "name": "Glow helpers",
  "version": "1.0",
  "description": "…",
  "tools": [{"id": "name-layer", "label": "Name the layer Glow", "script": "name_layer.rhai", "args": {"name": "Glow"}}],
  "effects": [{"id": "soft-glow", "label": "Soft glow", "effects": [{"kind": {"type": "glow", "radius": 6, "intensity": 1.5, "colour": [255, 240, 200]}}]}]
}
```

The manifest is checked as hostile input:
- It must be under 256 KiB, with no unknown fields.
- It may have at most 64 tools and 64 effects. Ids are letters, digits, `-`, `_` and `.`.
- A script path must stay inside the plugin's folder, also once links are followed.
- Every effect must be one ToonCraft knows.
- Names, labels and descriptions lose control and invisible format characters (bidirectional
  overrides, zero-width characters). A tool or effect whose label is then empty is refused.
- A plugin's scripts are at most 4 MiB in all.

A plugin that fails any check is listed with the reason and not loaded. At most 64 plugins and 256
tool scripts are read.

## Model

- **Changes are commands.** `run(#{cmd: …, …})` applies one `tooncraft_engine::Command`, written
  as its JSON form (the same form `tooncraft-cli run` reads, see
  [control-protocol.md](control-protocol.md)). A script can do whatever a command can and nothing
  else.
- **Reading.** `shot()`, `layers()`, `name()`, `width()`, `height()`, `fps()`, `length()`,
  `layer_count()`, `layer_name(i)`, `layer_visible(i)`, `layer_locked(i)`, `drawing_at(layer,
  frame)` and `note(frame)`. Frames count from 0 and layers from the bottom. The table is
  `tooncraft_script::API`.
- **Objects.** `shot()` is the shot as an object, and its layers and pegs are objects too
  (see "Object API" below). `layers()` still returns plain maps.
- **Changed since 0.2.0.** In 0.2.0 `shot()` was a map and `shot().layers` was the number of
  layers. `shot().layers` is now the array of `Layer` objects, so `shot().layers > 1` and
  `for i in 0..shot().layers` no longer work: count with `layer_count()` or
  `shot().layers.len()`. Reading the shot as a map still works as it did:
  `shot()["layers"]` is the count, and `shot()["name"]`, `["width"]`, `["height"]`, `["fps"]` and
  `["length"]` read as before.
- **Where the user is.** A script starts on the user's current frame and layer (`shot().frame`,
  `shot().layer`); the command line starts on frame 0 and the bottom layer. Setting them, or
  calling `go_to(frame)` and `select_layer(i)`, records where to move the user once the run
  finishes (`Report::moved_to`), kept inside the shot as the run left it: a deleted layer or a
  shortened shot moves it to the last layer or frame there is.
- **Arguments.** `--arg NAME=VALUE` arrives in the constant map `ARGS` as strings.
- **One undo step.** A run that finishes is one undo step, named after the script. When it
  fails, through an error it does not catch or a limit, the shot and its undo history go back
  exactly as they were. A command the engine refuses is a script error that `try`/`catch` can
  handle. A failed command changes nothing (engine rule).

## Object API

An object is a handle, not a copy: `let ink = shot().layer(1);` keeps the layer's stable id, so
`ink.name` reads the layer as it is now and still finds it after layers were moved. Setting a
property applies the matching command (`ink.name = "Line"` is `rename_layer`), so it is part of
the run's one undo step and is refused exactly as the command would be. Reading or changing
a handle whose layer or peg was deleted is a script error; printing it (`print`, `to_string`)
gives `Layer (deleted)` or `Peg (deleted)` instead. The table is `tooncraft_script::OBJECTS`.

```rhai
let s = shot();
let ink = s.layer_named("Ink");
ink.opacity = 0.8;
ink.blend = "multiply";
let body = s.add_peg("Body");
ink.hang_from(body);
body.set_key(0, #{x: 0});
body.set_key(s.length - 1, #{x: 120, angle: 10});
for d in ink.exposures() { print(`${d.frame}: drawing ${d.drawing} for ${d.length} frames`); }
```

| Member | Does |
|---|---|
| `Shot.name`, `.width`, `.height` | Read only |
| `Shot.fps`, `.length` | Read and set |
| `Shot.frame`, `.layer` | The current frame and layer; setting moves the user when the run finishes |
| `Shot.layers`, `.pegs`, `.folders` | Arrays of `Layer` and `Peg` objects, and folder names |
| `Shot.layer(i)`, `.layer_named(name)`, `.peg_named(name)` | One object (`()` when no name matches) |
| `Shot.add_layer(name)`, `.add_peg(name)` | Add one; returns it |
| `Shot.note(frame)`, `.set_note(frame, text)` | A frame's note; an empty text removes it |
| `Layer.index`, `.id`, `.folder`, `.peg`, `.vector` | Read only |
| `Layer.name`, `.visible`, `.locked`, `.opacity`, `.blend`, `.depth` | Read and set |
| `Layer.drawing_at(frame)`, `.exposures()` | The drawing id on a frame; every exposure as `#{frame, length, drawing}` |
| `Layer.new_drawing(frame)`, `.clear(frame)`, `.expose(frame, length)` | Cell edits |
| `Layer.hang_from(peg)`, `.move_to(index)`, `.delete()` | Hang from a `Peg` (or `()`), reorder, delete |
| `Peg.id`, `.name` (settable), `.parent`, `.keys` | The peg |
| `Peg.at(frame)`, `.set_key(frame, values)` | Its value on a frame; key any of `x`, `y`, `angle`, `scale_x`, `scale_y`, `skew` |

## Sandbox and limits

A script cannot read or write files, open sockets, `import` modules or `eval` text. `Limits` caps:

| Limit | Default |
|---|---|
| Interpreter operations | 10 million |
| Wall-clock time (checked as it runs and before every command) | 10 s (`--time-limit`) |
| Call depth, expression depth | 24, 48 |
| String bytes, array length, map size | 256 KiB, 20 000, 2 000 |
| Commands per run | 100 000 |
| Output lines kept | 5 000 |
| Script size | 1 MiB |

The tests run hostile scripts (endless loops, runaway recursion, string and array growth, too
many commands, `eval`, `import`) and a property test feeds arbitrary text to the parser. Each case
must stop with an error and leave the shot unchanged.

## Example scripts

`examples/scripts/` holds original scripts. Each one runs against the demo shot in the CLI tests,
and the test fails when a script has no test.

| Script | Does | Arguments |
|---|---|---|
| `number_layers.rhai` | Names the layers `<prefix> 1`, `<prefix> 2`, … from the bottom | `prefix` |
| `mark_seconds.rhai` | Notes the first frame of every second, keeping existing notes | |
| `exposure_report.rhai` | Prints drawings, blank frames and exposures per layer | |
| `note_drawings.rhai` | Notes where each drawing of the current layer starts (object API) | |
