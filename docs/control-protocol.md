# Commands (CLI and agents)

Every change to a project is an engine `Command`, serialised as one JSON object per line with a
`cmd` tag. `tooncraft-cli run shot.toon commands.jsonl` applies a file (or `-` for stdin) and saves;
`#` lines are comments. The desktop app runs the same commands, so anything an animator does by
hand a script can do.

| `cmd` | Fields |
|---|---|
| `stroke` | `layer`, `frame`, `brush` (`kind`: pencil / ink / airbrush / chalk / eraser, `size`, `opacity`, `flow`, `hardness`, `spacing`, `grain`, `dynamics`, `smoothing`, `color`), `samples` (`x`, `y`, `pressure`, `tilt_x`, `tilt_y`, `time`, `rotation` in turns, optional) |
| `fill` | `layer`, `frame`, `x`, `y`, `color`, `options` (`tolerance`, `gap`, `spread`), `reference` (`layer` / `all_layers` / `reference_layers`) |
| `auto_paint` | `layer`, `from` (the painted drawing's frame), `frames` (the frames whose drawings to paint; each drawing once), optional `options`, `reference`: each enclosed empty area takes the colour the reference drawing has most under it; one undo step |
| `new_drawing`, `duplicate_drawing`, `extend_hold`, `shorten_hold`, `clear_cell`, `clear_drawing` | `layer`, `frame` |
| `insert_frame`, `delete_frame` | `frame`, optional `layer` (all layers when absent) |
| `retime` | `layer`, `from`, `to`, `step` |
| `set_exposure` | `layer`, `frame`, `length` (hold the drawing exactly that long) |
| `paste_cells` | `layer`, `frame`, `block` (rows of cells, bottom layer first), `insert`, `duplicate` |
| `clear_range` | `layers`, `from`, `to`, `shift` (remove the frames instead of blanking) |
| `reverse`, `cycle` | `layer`, `from`, `to` (+ `times` for `cycle`) |
| `import_images` | `paths`, `frame`, `hold`, `name` |
| `import_layers`, `import_gif` | `path` (PSD / PSB / OpenRaster, or GIF), `frame` |
| `import_video` | `path` (MP4 or QuickTime, H.264 or H.265), `frame` (default 0), `options` (`from_seconds`, `every`, `max_frames` (0 = as many as fit), `reference` (default true: bottom, locked, half opacity, a guide layer), `grow` (default true: lengthen the shot to fit)) |
| `import_sheet` | `path` (an XDTS sheet; drawings are read from the folders beside it) |
| `set_sound` | `path` (replaces every clip with this file; absent removes all sound), `offset` frames |
| `add_sound`, `remove_sound`, `move_sound` | `path`, `offset`, `track`; `index`; `offset` and `index` (default 0) |
| `set_sound_clip` | `index`, optional `track`, `offset`, `trim_start`, `length` (seconds), `to_end`, `fade_in`, `fade_out`, `volume` (0…4), `muted` |
| `set_volume_key`, `remove_volume_key` | `index`, `frame` (+ `gain` 0…4) |
| `set_mouth` | `layer`, `mouth` (`rest`, `closed`, `open`, `wide`, `round`, `pucker`, `teeth`, `tongue`, `consonant`), `drawing` (absent: forget it) |
| `lip_sync` | `layer`, `from`, `settings` (`silence` 0…1, `min_hold` frames) |
| `lip_sync_text` | `layer`, `from`, `text`, `settings`: the typed line's mouths over the voiced frames of the sound, or `min_hold` frames each without sound |
| `import_mouth_sheet` | `layer`, `path`, `from` |
| `set_audio_track` | `track`, optional `name`, `muted`, `solo`, `volume` |
| `transform_selection` | `layer`, `frame`, `polygon`, `dx`, `dy`, `scale_x`, `scale_y`, `angle` (radians); optional `feather` (soft edge, pixels, up to 64; also on `distort_selection`, `clear_selection` and `gradient`) |
| `mesh_warp_selection` | `layer`, `frame`, `polygon` (+ `rings`), `cols`, `rows` (1…16), `points` ((cols + 1) × (rows + 1), row by row: where the grid over the selection's box goes), optional `resample`, `feather` |
| `clear_selection`, `paste_pixels` | `polygon`; or `x`, `y`, `width`, `height`, `rgba` |
| `shape` | `layer`, `frame`, `brush`, `shape` (line / rectangle / ellipse), `from`, `to`, `constrain` |
| `fill_all_frames` | as `fill`, without `frame` |
| `set_camera_key`, `remove_camera_key`, `set_camera` | `frame`, `x`, `y`, `zoom`, `angle` (degrees); `enabled` |
| `set_camera_turn`, `remove_camera_turn` | `frame`; `pan` (degrees, right), `tilt` (degrees, up, at most 89), `fov` (lens in degrees across the width, 5 to 150; 53.13, the default, is the flat camera's); optional `camera`. A turned camera films each layer as a card at its depth; turn keys ease between frames like camera keys. At most 10000 turn keys |
| `set_camera_focus`, `remove_camera_focus` | `frame`; `depth` (the layer depth in focus), `blur` (pixels of blur for the far distance, 0 to 64; 0 is sharp); optional `camera`. Layers soften with their distance from the focus; focus keys ease between frames |
| `add_model_layer` | `name`, optional `path` (a glTF / GLB, OBJ or STL file; without one, the posable figure), optional `index`. A 3D reference layer, centred, 0.6 of the canvas height. At most 100 000 triangles a model and 250 000 in a shot |
| `set_model_key`, `remove_model_key` | `layer`, `frame`; `x`, `y` (canvas pixels), `depth`, `pan`, `tilt`, `roll` (degrees), `size` (canvas pixels across). Keys ease between frames; the last key stays |
| `set_model_joint`, `remove_model_pose` | `layer`, `frame`; `joint` (`hips`, `waist`, `chest`, `neck`, `head`, `left_shoulder`, `left_elbow`, `left_wrist`, the same on the right, `left_hip`, `left_knee`, `left_ankle`, the same on the right), `bend`, `twist`, `swing` (degrees). The figure only |
| `set_model_look` | `layer`, optional `look` (`shaded`, `lines`, `silhouette`), optional `tint` ([r, g, b]) |
| `add_camera`, `rename_camera`, `remove_camera`, `set_camera_cut`, `remove_camera_cut` | `add_camera`: `name`, optional `from` (a camera to copy); `rename_camera`: `camera`, `name`; `remove_camera`: `camera` (not 0; its cuts go, later cameras move down one); `set_camera_cut`: `frame`, `camera` (from that frame on, film through it); `remove_camera_cut`: `frame`. `set_camera_key`, `remove_camera_key`, `set_camera`, `add_camera_shake` and `remove_camera_shake` take an optional `camera` (0, the main camera, by default). At most 32 cameras besides the main one and 2000 cuts |
| `move_camera_keys`, `remove_camera_keys`, `move_opacity_keys`, `remove_opacity_keys` | `move_camera_keys`: `camera` (default 0), `frames`, `by_frames`, optional `value` (`x`, `y`, `zoom`, `angle`) and `by_value`; `move_opacity_keys`: `layer`, `frames`, `by_frames`, `by_value`; the `remove_` forms take `frames` (and `camera` or `layer`). A move is refused whole when a key would leave the shot or land on a key that is not moving |
| `import_boards` | `path` (a `.boardcraft` file), `frame` (start, default 0), `camera` (default true) |
| `resize_canvas` | `width`, `height`, `anchor` ([x, y] in 0…1, default centre); drawings move, never resample |
| `crop_canvas` | `x`, `y`, `width`, `height` |
| `set_mark` | `layer`, `frame`, `mark` (`key` / `breakdown` / `inbetween`; absent removes it) |
| `apply_timing` | `layer`, `from`, `to`, `preset` (`{"kind":"even","frames":2}`, `slow_start`, `slow_end`, `slow_both`, `{"kind":"holds","holds":[…]}`) |
| `retime_between_keys` | `layer`, `from`, `to`, `ease` (keys and breakdowns keep their frames) |
| `add_inbetweens` | `layer`, `frame`, `count` (1–32), `ease`, `guides` (default true) |
| `generate_inbetweens` | `layer`, `frame`, `count` (1–32), `ease`: new drawings between the vector key at or before `frame` and the next key, filled with lines morphed from the two keys and placed along the spacing chart; generated drawings are marked, never taken for keys, and a new run between the same keys replaces them; blank frames between come to hold the drawing before; one undo step |
| `add_folder`, `rename_folder`, `set_folder_parent`, `set_folder_lock`, `set_folder_color` | `name` (+ `parent`, `layers`; `to`; `parent`; `locked`; `color`) |
| `set_layer_clip` | `layer`, `clip` (show only where the layer below has paint) |
| `add_peg`, `delete_peg`, `rename_peg`, `set_peg_parent`, `set_peg_pivot` | `name`, optional `parent`; `peg` (+ `name`, `parent`, `x`/`y`) |
| `set_peg_key`, `remove_peg_key` | `peg`, `frame`, `x`, `y`, `angle` (degrees), `scale_x`, `scale_y`, `skew` (degrees), `ease` (`{"kind":"linear"}`, `in`, `out`, `in_out`, `hold`, or `{"kind":"curve","x1","y1","x2","y2"}`) |
| `import_rig`, `export_rig` | `import_rig`: `path` (a `.glb` or `.gltf` with embedded buffers, with its first animation; or an `.fbx`, its node hierarchy in the rest pose only), optional `plane` (`front`, `side`, `top`), `frame` (keys from there at the shot's frame rate): one peg per joint, fitted to the canvas, one undo step; `export_rig`: `peg`, `path` (must end in `.glb`; an existing file is replaced), optional `frame`: the rig under the peg as a GLB skeleton of nodes, pivots and turns (no scale, skew or animation yet), not an undo step |
| `add_deformer`, `set_deformer`, `set_deformer_key`, `remove_deformer_key`, `remove_deformer` | `add_deformer`: `layer`, `kind` (`bone`, `curve`, `envelope`), `points` (`[[x, y], …]` in the layer's drawing pixels: a bone chain's joints, 2 or more; a curve's point, handle, handle, point, …, 3k + 1; an envelope's outline, 3 or more; at most 64), optional `name`, `reach` (pixels, 0: the whole drawing; an envelope: what it holds); `set_deformer`: `layer`, `index`, optional `name`, `reach`, `enabled`, `rest` (new rest points; another count drops the keys); `set_deformer_key`: `layer`, `index`, `frame`, `points` (as many as the rest), optional `ease`; `remove_deformer_key`: `layer`, `index`, `frame`; `remove_deformer`: `layer`, `index`. At most 16 deformers per layer, applied in order before the layer's peg |
| `save_rig_template`, `insert_rig_template`, `swap_from_here` | `save_rig_template`: `peg`, `path` (the peg, every peg below it, the layers hanging from them with their drawings and deformers, and the poses and controllers of those pegs, as a `.toonrig` file; not an undo step); `insert_rig_template`: `path` (puts it in with fresh ids, layers on top, cells cut or padded to the shot, centred on another canvas size; refused whole when the shot has no room; one undo step); `swap_from_here`: `layer`, `frame`, `drawing` (keys the drawing on the frame, held until the layer's next drawing) |
| `add_controller`, `set_controller_stop`, `set_controller_value`, `remove_controller_key`, `remove_controller_stop`, `rename_controller`, `remove_controller` | `add_controller`: `name`; `set_controller_stop`: `index`, `at` (0…1), `pose` (an index in the pose library; the controller keeps a copy); `set_controller_value`: `index`, `frame`, `value` (0…1): keys the blend of the stops either side on every peg and deformer they hold (refused when it has no stops or they fit nothing); `remove_controller_stop`: `index`, `stop` (changing or removing a stop keys every frame the controller has a value on again); `remove_controller_key`: `index`, `frame` (takes the value off the frame with the keys it made there); `rename_controller`: `index`, `name`; `remove_controller`: `index`. At most 128 controllers of 16 stops |
| `save_pose`, `apply_pose`, `rename_pose`, `remove_pose` | `save_pose`: `peg`, `frame`, `name` (the peg and every peg below it, and the deformers of the layers hanging from them, as they are on that frame); `apply_pose`: `index`, `frame` (keys the pose's pegs the shot still has; refused when it has none); `rename_pose`: `index`, `name`; `remove_pose`: `index`. At most 512 poses |
| `set_peg_keys` | `peg`, `keys` (a list of keys with the fields of `set_peg_key`, `frame` first): set them all as one undo step (a recorded take); refused whole when a key is past the end of the shot or the peg would hold more than 10 000 keys |
| `set_layer_vector`, `vector_stroke`, `edit_vector` | `layer`, `vector`; `layer`, `frame`, `color`, `points` (`{x, y, width}`), `tolerance` (px, default 0.6), optional `style` (`cap`: `round` / `flat` / `square`, `join`: `round` / `sharp` / `cut`; round and round when absent); `layer`, `frame`, `edit` (`{"edit":"move_point","stroke","point","x","y"}`, `set_width` with `stroke`, optional `point`, `width`; `smooth` with `stroke`, `strength`, `passes`; `erase_to_crossings` with `stroke`, `x`, `y`; `delete_stroke`; `set_color`; `set_style` with `stroke`, `style`). Each is one undo step |
| `move_peg_keys`, `set_peg_eases`, `remove_peg_keys` | `peg`, `frames` (the keys); `by_frames`, optional `channel` (`x`, `y`, `angle`, `scale_x`, `scale_y`, `skew`) and `by_value`; `ease`. Each is one undo step; a move that would leave the shot or land on a key that is not moving is refused whole |
| `add_peg_for_layer` | `layer`, `name`: a new peg with the layer hung from it, one undo step |
| `set_layer_peg`, `set_layer_depth` | `layer`, `peg` (absent: off the peg); `depth` (0 the drawing plane, above 0 further away) |
| `add_camera_shake`, `remove_camera_shake` | `shake` (`from`, `to`, `amplitude` px, `rotation` degrees, `frequency` per frame, `fade` frames, `seed`); `index` |
| `set_layer_blend`, `set_layer_color`, `set_layer_folder`, `set_folder` | blend mode (24: `normal`, `multiply`, `screen`, `overlay`, `darken`, `lighten`, `add`, `color_dodge`, `color_burn`, `hard_light`, `soft_light`, `difference`, `exclusion`, `linear_burn`, `linear_light`, `vivid_light`, `pin_light`, `hard_mix`, `subtract`, `divide`, `hue`, `saturation`, `colour`, `luminosity`); colour; folder name; folder `visible`, `opacity`, `collapsed` |
| `duplicate_layer`, `merge_down`, `merge_visible`, `flatten` | `layer`; `layer`; none; none (merges bake blend, opacity, pegs, mattes and effects; they refuse locked, hidden or matte-split layers) |
| `copy_layer_properties`, `set_layer_lock_alpha` | `from`, `to` (opacity and keys, blend, colour, folder, peg, depth, effects); `layer`, `lock` |
| `add_tip`, `add_tip_from_image` | `id`, `name`, `width`, `height`, `alpha`; or `id`, `path` |
| `add_effect` | `layer`, `effect` (`enabled`, `kind` with a `type` such as `blur`, `drop_shadow`, `levels`, `mask`, `colour_key`, and its parameters, `keys`, `blend`, `mix`), optional `index` |
| `set_effect`, `edit_effect`, `set_effect_key`, `remove_effect_key` | `layer`, `index`; `effect`; `frame` and `value` (`edit_effect` keys the frame when the effect has keys); `value` optional for `set_effect_key` |
| `move_effect_keys`, `remove_effect_keys` | `layer`, `index` (the effect), `frames`; `move_effect_keys` also `by_frames`, optional `param` (a real-number parameter by name, such as `radius`) and `by_value`; refused whole like the other key moves |
| `enable_effect`, `remove_effect`, `move_effect` | `layer`, `index` (+ `enabled`; `from` / `to` for `move_effect`) |
| `set_opacity_key`, `remove_opacity_key` | `layer`, `frame` (+ `opacity` 0…1) |
| `set_layer_matte` | `layer`, `matte` (`inside` / `outside`; absent: a normal layer) |
| `add_shot`, `duplicate_shot`, `switch_shot`, `rename_shot`, `move_shot`, `remove_shot` | the project's shot list: `add_shot` takes `name`, `length` (default 48), optional `at`; the others take `shot` (its id), with `name` (`duplicate_shot`, `rename_shot`) or `to` (`move_shot`); the shot being edited cannot be removed; one undo step each |
| `nest_shot`, `set_layer_sequence` | `nest_shot`: `shot`, `start` (frame, 0-based), `looped`: a new top layer showing that shot; `set_layer_sequence`: `layer`, `sequence` (`shot`, `start`, `looped`, or null for a normal layer). A shot inside itself is refused |
| `set_layer_guide` | `layer`, `guide` (shown on screen to draw over, left out of every export and render; a video imported as a reference is one) |
| `track_point` | `layer`, `from`, `to` (frames, 0-based), `x`, `y` (the point on frame `from`), optional `options` (`patch` half-size 2–64, `search` 1–256 px, `confidence` 0–1, `stabilise`), `peg` (an existing peg to key; default a new one called `name`, default "Track"): keys the peg with the point's move on each frame until the point is lost; one undo step |
| `set_layer_reference` | `layer`, `reference` (the fill and the wand look at it with `reference: reference_layers`) |
| `set_layer_adjustment` | `layer`, `adjustment` (its effects act on everything below it) |
| `add_layer_mask` | `layer`, `invert` (optional): an empty painted mask; painting goes into it |
| `set_layer_mask` | `layer`, `enabled`, `invert`, `editing` (each optional) |
| `remove_layer_mask` | `layer` |
| `edit_comp` | `edit` with `op`: `from_layers`, `set_enabled` (`enabled`), `add_node` (`kind`, `pos`), `remove_node` (`node`), `link` (`from`, `to`, `input`), `unlink` (`to`, `input`), `move_node` (`node`, `pos`), `set_node` (`node`, `kind`); node kinds `layer` (`layer` id), `effect` (`effect`; light wrap reads input 1 `Background`, displace, matte tone and normal light read their last input `Map`, or the layer they name when it is unlinked), `blend` (`mode`, `opacity`), `mask` (`invert`, `luma`: by brightness), `transform` (`place` with `x`, `y`, `scale_x`, `scale_y`, `angle` in degrees about the frame's middle; `keys` of `frame` and `place`), `colour` (`colour`, straight RGBA), `output` |
| `batch` | `label`, `commands` (at most 256, no batch inside): one undo step; if one fails, the ones before it are undone |
| `add_layer` | `name`, optional `index` |
| `delete_layer` / `rename_layer` / `move_layer` / `set_layer` | `layer` (+ `name`, `from`/`to`, `visible`/`locked`/`opacity`) |
| `set_marker`, `remove_marker` | `frame`, `text` (empty removes it, 500 characters at most); `frame` |
| `set_drawing_name`, `expose_named` | `layer`, `frame`, `name` (names the drawing shown there; names are unique ignoring case); `layer`, `frame`, `name` (show that drawing at the frame, only that frame changes) |
| `edit_swatch` | `palette`, `swatch` (0-based, a shot palette), `rgb`, optional `name`, `update_paint` (default true: paint in the old colour on every unlocked layer takes the new one) |
| `swatch_fill` | `palette`, `swatch` (a shot palette's swatch), `layer`, `frame`, `x`, `y`, optional `options`, `reference`, `all_frames`: fill with the swatch's colour and link the paint to it, so `edit_swatch` with `update_paint` recolours only linked paint |
| `clone_stamp` | `layer`, `frame`, `offset` (source minus destination, pixels), `points` (the path, at most 20 000), optional `source_layer` (another layer's drawing at the same frame), `tip` (`size` 1…1000 px, `hardness` and `opacity` 0…1) |
| `liquify` | `layer`, `frame`, `points` (the path, at most 20 000), `mode` (`push` default, `twirl_left`, `twirl_right`, `pinch`, `bloat`), `brush` (`radius` 2…500 px, `strength` 0…1) |
| `gradient` | `layer`, `frame`, `kind` (`linear` / `radial`), `from`, `to`, `start`, `end` (RGBA), optional `area` and `area_rings` (polygons); optional `stops` (`at` 0…1 and `rgba`, at most 16; with two or more they replace `start` and `end`) |
| `place_capture` | `layer`, `frame`, `path` (a picture file), `hold` (1…64, default 1), optional `new_layer` (a name: a new layer on top takes the picture instead): the picture fitted to the canvas as a new drawing at `frame`, held, the shot lengthened when it runs past the end; one undo step, and nothing changes on an error |
| `clean_scans` | `layer`, `options` (`pegs`: `top` default, `bottom`, `left`, `right`, `none`; `register`, `erase_holes`, `remove_paper` (default true); `paper_tolerance` 0…0.5 (default 0.08); `despeckle` 0…2000 px (default 6)): peg-hole registration and paper clean-up of every drawing of the layer, one undo step; fails, changing nothing, when a sheet's holes are not found |
| `set_working_space` | `profile` (`{"id": "display-p3"}` for a built-in profile: `srgb`, `display-p3`, `adobe-rgb-compat`, `rec2020`, `prophoto-compat`, `linear-srgb`; or `{"file": "path.icc"}`), `convert` (default false: assign, the colour numbers stay; true: every drawing, vector line, swatch and the paper are converted so they look the same); one undo step |
| `set_bit_depth` | `deep` (true: drawings keep 16 bits per channel; false: back to 8, the finer steps are dropped); one undo step |
| `set_proof_setup` | `proof` (a profile as above; presses such as `coated-fogra39`, grey `sgray`), `intent` (`relative` default, `perceptual`, `saturation`, `absolute`), `black_point` (default true), `paper_white`, `gamut_warning`; a view setting, not an undo step |
| `set_palettes` | `palettes`: each a `name` and `swatches` (`name`, `rgb`, optional `alpha` (255 when absent) and `gradient` stops as for `gradient`) |
| `set_length`, `set_fps`, `set_paper`, `set_paper_texture` (`texture`: `kind`, `image`, `scale`, `angle`, `contrast`, `strength`), `set_onion`, `toggle_pin`, `set_light_table`, `purge_unused` | as named |
| `shift_pin` | `index`, `x`, `y` (canvas pixels), `turn` (tenths of a degree): shift and trace a light-table pin; a setting, not an undo step |
| `save_to_library` | `layer`, `from`, `to` (0-based frames, either order), `name`: the drawings and timing of those frames become a drawing-library item with its own copies of the drawings |
| `insert_from_library` | `item`, `layer`, `frame`, `linked` (default false: new copies; true: the layer shows the item's drawings, so editing one changes every linked use); cut at the end of the shot |
| `rename_library_item`, `move_library_item`, `remove_library_item` | `item` (+ `name`; `to`) |
| `save_library_file`, `open_library_file` | `item`, `path` (write a `.toondrawings` file; not an undo step); `path`, `placement` (`fit` default, `actual`, `fill`: drawings from another canvas size are centred) |

Example:

```json
{"cmd":"stroke","layer":0,"frame":0,"brush":{"kind":"ink","size":5},"samples":[{"x":100,"y":60},{"x":160,"y":80,"pressure":1}]}
{"cmd":"extend_hold","layer":0,"frame":0}
{"cmd":"fill","layer":0,"frame":0,"x":125,"y":120,"color":[230,90,70,255]}
```

`tooncraft-cli export` writes `--png <dir>`, `--gif`, `--mp4` (with the soundtrack), `--apng`,
`--prores <file.mov> [--alpha]`, `--prores-layers <dir>` (ProRes 4444 with alpha per layer), `--wav <file>` (the sound mix), `--mouth-sheet <file> [--layer N]` (a mouth sheet; `.dat` writes switch data), `--psd <file> [--frame N]`, `--ora <file> [--frame N]`,
`--layers <dir>` (PNG sequence per layer) or `--levels <dir>` (XDTS sheet and drawing folders).
`tooncraft-cli bench --effects [shot.toon] [--size WxH] [--frames N] [--threads N]` prints the effect
costs recorded in [performance.md](performance.md). `tooncraft-cli import`, `import-layers`, `import-gif`, `import-video`, `import-sheet` and `set-sound` bring work in.

An MCP server on craft-control is planned (see [roadmap.md](roadmap.md)).

## Control channel: driving a running window

Other programs on the same computer (scripts, pipeline tools, agents) can drive an open ToonCraft
window over craft-control's loopback channel. It is **off** until the user turns on Preferences ▸
General ▸ Let other programs control ToonCraft, or the window is launched with
`tooncraft --control <PORT|auto>` (`auto`: port 27310, or the next free one of 16).

- It listens on 127.0.0.1 only, never on the network.
- Each launch makes a random token. It goes into `<settings>/control/<port>.token`, a file only
  this user can read, and every connection's first request must carry it. `TOONCRAFT_CONTROL_TOKEN`
  fixes the token, and `TOONCRAFT_CONTROL_DIR` moves the files. `<settings>` is the folder the
  shortcuts and preferences are in (`TOONCRAFT_CONFIG_DIR` overrides it).
- The window answers requests between frames, at most 32 a frame. A request sees and changes
  exactly what the animator sees: changes are engine commands with the usual undo. A request sent
  while a stroke is half drawn waits until the stroke ends.

One JSON object per line goes each way. A request is `{"token", "id", "method", "params"}`; the
token is only needed on a connection's first line. The reply is `{"id", "ok": true, "result"}` or
`{"id", "ok": false, "error"}`.

| Method | Params | Does |
|---|---|---|
| `shot.info` | | Name, file, size, rate, length, layers, current frame and layer, unsaved, the last undo step |
| `shot.revision` | | `document_id` (the shot's name) and `revision`, the engine's change count: it moves on every change, undo and redo |
| `control.subscribe` | | Answers like `shot.revision`, then sends a `shot.changed` line on this connection each time the revision moves |
| `engine.apply` | one command, as in a command file | Applies it: one undo step |
| `engine.batch` | `commands` (a list), `label` | Applies them all as one undo step, or none of them |
| `script.run` | `source`, `args` (`{name: value}`), `label` | Runs a script ([scripting.md](scripting.md)) as one undo step. Its output and any error are in the result; a failed script changes nothing |
| `edit.undo`, `edit.redo` | | One step |
| `view.go_to` | `frame`, `layer` (from 0) | Moves the current frame and layer |
| `file.save` | | Saves to the shot's file; refused when it has none yet |
| `control.capabilities`, `control.running`, `control.cancel`, `control.pending` | | craft-control's own methods |

From a shell, `tooncraft-cli control` finds the port and the token on its own. It reads the token
from the window's token file, or from `TOONCRAFT_CONTROL_TOKEN`. `--token` works too, but other
users on the machine can see a command line in the process list, so prefer the file or the
variable.

```
tooncraft-cli control shot.info
tooncraft-cli control engine.apply '{"cmd":"add_layer","name":"Rough"}'
tooncraft-cli control script examples/scripts/note_drawings.rhai
```
