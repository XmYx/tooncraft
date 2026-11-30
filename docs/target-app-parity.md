# ToonCraft vs TVPaint, Harmony, Clip Studio Paint and Procreate Dreams: parity map

> **Last reviewed:** 2026-11-18 · **Last updated:** 2026-11-18 · **Change:** major (full-product map) · **Target:** TVPaint Animation 12 (raster frame-by-frame depth), Toon Boom Harmony 24 Premium (the drawing and animation side, plus the cut-out and rigging basics an animator expects), Clip Studio Paint EX 4 (drawing tools and the animation timeline), Procreate Dreams 1.x (touch-first performance animation)

This is the only file that names the reference products. Every row was written from their public
manuals, feature lists, release notes and tutorial videos, in our own words. No code, strings,
icons, assets or file internals were read (see [AGENTS.md](../AGENTS.md), clean room). Labels
inside ToonCraft are our own ([feature-names.md](feature-names.md)).

The program goal is **90 % parity, measured honestly**. Until this revision the map had 155 rows
written alongside the features, scored 87 % with every row counting the same, and treated a whole
effects package or the exposure sheet as one row each. That number could not measure a 90 % goal.
This revision lists the full products area by area, gives every row an effort size and every area
a weight, and the score below is counted from it.

## Headline

`cargo xtask parity` counts every table below and writes this block; `cargo xtask ci` validates the
rows strictly but only warns when the block is stale (feature PRs flip rows only; a maintainer
refreshes the block with `cargo xtask parity --write` in a separate PR). Numbers here and in
[ROADMAP.md](../ROADMAP.md) are copied from its output, never estimated by hand.

<!-- parity:start -->
| | Value | Kind |
|---|---|---|
| In-scope feature rows | 315 | counted |
| Done / exceeds / partial / missing | 298 / 3 / 13 / 1 | counted |
| Out of scope (not in any denominator) | 4 | counted |
| **Row parity**, (D + X + ½·P) / rows | **97.6 %** | counted |
| **Weighted parity**, area weights × size-weighted rows | **94.7 %** | counted |
| Size-weighted parity over all rows, no area weights | 94.7 % | counted |
| **UI parity**, rows of the reference-layout area | **98.9 %** | counted |

| Area | Weight | Rows | D | X | P | M | Out | Row parity | Effort parity |
|---|---|---|---|---|---|---|---|---|---|
| Brush engine | 9 (9 %) | 29 | 26 | 0 | 3 | 0 | 1 | 95 % | 90 % |
| Paper and textures | 3 (3 %) | 10 | 10 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| Drawing tools | 7 (7 %) | 17 | 17 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| Selection and transform | 5 (5 %) | 14 | 14 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| Colour and paint | 7 (7 %) | 18 | 17 | 0 | 1 | 0 | 0 | 97 % | 93 % |
| Layers | 6 (6 %) | 13 | 13 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| Timeline and exposure sheet | 9 (9 %) | 20 | 18 | 0 | 2 | 0 | 0 | 95 % | 88 % |
| Onion skin and light table | 4 (4 %) | 11 | 11 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| Animation tools | 9 (9 %) | 19 | 16 | 1 | 2 | 0 | 0 | 95 % | 90 % |
| Camera | 4 (4 %) | 8 | 8 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| Effects and compositing | 7 (7 %) | 22 | 22 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| Audio and lip-sync | 4 (4 %) | 14 | 13 | 0 | 1 | 0 | 0 | 96 % | 94 % |
| Import, export and pipeline | 7 (7 %) | 28 | 28 | 0 | 0 | 0 | 1 | 100 % | 100 % |
| Scripting and automation | 4 (4 %) | 7 | 7 | 0 | 0 | 0 | 0 | 100 % | 100 % |
| UI and workspace | 5 (5 %) | 14 | 12 | 1 | 1 | 0 | 0 | 96 % | 94 % |
| UI parity with the reference layout | 5 (5 %) | 47 | 46 | 0 | 1 | 0 | 0 | 99 % | 94 % |
| Tablet and input | 4 (4 %) | 9 | 7 | 0 | 2 | 0 | 1 | 89 % | 90 % |
| Collaboration and review | 2 (2 %) | 5 | 5 | 0 | 0 | 0 | 1 | 100 % | 100 % |
| Stability and performance | 4 (4 %) | 10 | 8 | 1 | 0 | 1 | 0 | 90 % | 75 % |
<!-- parity:end -->

## How to read the map

**Status** per row, checked against the code on `main` (2026-11-18, commit `62978c5`):

| Code | Meaning | Credit |
|---|---|---|
| D | Done: works in ToonCraft today, end to end, and a test covers it | 1 |
| X | Exceeds the references in a way we mean to keep | 1 |
| P | Partial: works with the limit given in the notes | ½ |
| M | Missing | 0 |
| O | Out of scope, with the reason in the notes; left out of every denominator | — |

**Refs** says which reference has the feature in a comparable form: **TV** TVPaint Animation,
**TB** Toon Boom Harmony, **CS** Clip Studio Paint EX, **PD** Procreate Dreams; **all** means all
four. **—** marks a suite rule none of them meets (only used on X rows).

**Size** is the effort to reach parity on that row, in agent hours, rough: **S** up to about 4 h
(weight 1), **M** about 4–12 h (2), **L** about 12–40 h (4), **XL** 40 h or more (8). The
calibration: the merged slices so far (pegs, the effect stack, the sound tracks, the brush library)
each took 4–10 hours for 1–4 rows.

**Scores.** *Row parity* counts every in-scope row the same. *Effort parity* weights each row of an
area by its size, so a missing exposure sheet weighs four times a missing colour-history strip.
*Weighted parity* averages the areas' effort parities with the area weights; an area's weight says
how much an animator coming from the references relies on it and how much of the products' depth
sits in it. Weighted parity is the number the 90 % goal is measured against; row parity is shown
because it is the simpler count.

**Out of scope.** A row is marked O only when matching it is impossible or meaningless for an open,
Rust-only, offline desktop app: a vendor's cloud service, reading a vendor's proprietary native
project files where the legal position is unclear, or a platform the suite does not target.
Everything an animator would expect from a full product stays in the denominator, however large;
that includes vector stroke layers and the deformation rig, which ToonCraft does not have yet.

**Row rules** (enforced by `cargo xtask parity`, a broken row fails CI and names its line): every
table with a `| Feature | Refs | Status | Size | Notes |` header is a feature table; each of its rows
has exactly those five cells, a status from the table above and a size of S, M, L or XL; a feature
name appears once per area; an area with rows has a `Weight:` line; an O row gives its reason.

## Area weights

| Area | Weight | Why |
|---|---|---|
| Brush engine | 9 | Drawing is most of the working day; TVPaint, Clip Studio and Procreate compete on their brush engines |
| Paper and textures | 3 | Paper look and grain matter, but they are a small part of the products |
| Drawing tools | 7 | Shapes, rulers, symmetry, text, vector strokes: daily use, wide in Clip Studio and Harmony |
| Selection and transform | 5 | Daily for clean-up and re-use of drawings |
| Colour and paint | 7 | Ink-and-paint is half of the traditional pipeline (Harmony's palettes, TVPaint's fill tools) |
| Layers | 6 | Structure of every shot |
| Timeline and exposure sheet | 9 | The core of an animation app: timing, the exposure sheet, scenes |
| Onion skin and light table | 4 | Indispensable, but a contained feature set |
| Animation tools | 9 | Pegs, deformation, cut-out rigs and inbetweening aids: where Harmony's depth sits |
| Camera | 4 | Every shot has one; multiplane and depth are expected |
| Effects and compositing | 7 | Finishing inside the app (TVPaint FX, Harmony's node compositing) |
| Audio and lip-sync | 4 | Needed for dialogue shots; a contained area |
| Import, export and pipeline | 7 | Getting work in and out is a hard requirement in studios |
| UI parity with the reference layout | 5 | How close the screens come to the studio layout in the reference captures |
| Scripting and automation | 4 | Studios automate (TVPaint George, Harmony scripting) |
| UI and workspace | 5 | Workspace quality decides whether people stay |
| Tablet and input | 4 | Pen and touch input quality is felt in every stroke |
| Collaboration and review | 2 | Studio feature; most of it is in Harmony's server |
| Stability and performance | 4 | Everyone depends on it; the references are mature here |

## Readiness by audience

| Audience | Ready? | Why |
|---|---|---|
| Student or hobbyist doing pencil tests and short loops | Preview | Seven brushes with a brush editor, onion skin, light table, holds, sound and MP4 / GIF export work |
| Traditional 2D animator (rough to clean-up) | Preview | Keys and breakdowns, spacing charts, re-timing, pegs, XDTS exchange; no exposure-sheet view, no stroke rulers |
| Ink-and-paint artist | No | Gap-closing fill across frames works; no palette files, linked colour models, lock-transparency or auto-paint |
| Cut-out or rigged character animator | Preview | Pegs with pivots and easing, inverse kinematics, bone, curve and envelope deformers, poses, master controllers, drawing swaps and rig templates shared between shots; no painted deformer weights |
| Compositor finishing shots in the app | Preview | Keyframable effect stack, mattes, colour key, particles, motion blur, a compositing graph and ProRes with alpha; no node view or GPU effects yet |
| Studio pipeline (many shots, many people) | No | Command-line control and XDTS work; one shot per project, no scripting language, no shared asset database |

## Brush engine

Weight: 9

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Pressure to size and opacity | all | D | S | |
| Tilt to dab angle and flattening | TV CS PD | D | S | |
| Speed to size (thin when fast, or thick) | TV CS | D | S | |
| Pen barrel rotation as an input | TV CS | D | S | The Pen rotation input drives any dab property through its curve; read from the tablet on X11 (also Xwayland) and macOS, turned into canvas space under a rotated or mirrored view |
| Response curves for every input and dab property | TV CS PD | D | M | A curve for each of five inputs (pressure, tilt, speed, direction, chance) on size, opacity, flow, scatter and angle |
| Random jitter of size, opacity, angle and scatter | TV CS PD | D | S | The chance input on each property, with quick sliders |
| Colour jitter per dab and per stroke (hue, saturation, value) | TV CS PD | D | S | Hue, saturation and brightness jitter, per dab or once per stroke; replays exactly |
| Stroke smoothing (moving average) | all | D | S | |
| Pulled-string stabiliser with catch-up at the end | TV CS PD | D | S | |
| Built-in families: pencil, ink, airbrush, chalk, eraser, watercolour, smudge | all | D | M | Each with its own coverage rule; the airbrush builds up with flow |
| Opacity and flow without darkening where dabs overlap | TV CS | D | S | |
| Image brush tips | TV CS PD | D | S | Tips stored in the shot |
| Tip shape: hardness, spacing, roundness and angle | all | D | S |  |
| Brush presets as files and a preset folder | all | D | S | `.toonbrush` files |
| Brush library: categories, favourites, recent brushes, search | TV CS PD | D | M | **Ours:** every list and the search work from the keyboard (Ctrl+B) |
| Brush editor panel with a live stroke preview | TV CS PD | D | M | **Ours:** every control, the curve editor included, works from the keyboard; [format](toonbrush-format.md) |
| Wet paint: colour pickup, mixing and dilution | TV CS PD | D | L | Colour pickup and mixing on any brush, water (`dilution`: a thin glaze) and drying (`dry`: the brush runs out along the stroke), in the brush editor's Wet section |
| Watercolour edges: darkening and bleeding | TV CS PD | D | M | Edge pooling and bleeding into the paper, worked out at the end of the stroke from its footprint, in the same undo step; on by default in the watercolour brush |
| Smudge brush | all | D | M | Drags the layer's colour along the stroke; one undo step |
| Blur and soften brush | TV CS PD | D | S | The Blur and Fine blur brushes (the smudge brush at full pickup): each pixel moves towards its neighbourhood's mean |
| Thick paint with depth and lighting (impasto) | TV CS PD | P | L | Brush editor ▸ Thick paint: every dab builds the paint's thickness (more where it is laid over, shaped by grain and dual tips) and the stroke is lit from one side when it ends, with depth, light direction and shine; in `.toonbrush` files (`impasto`, [format](toonbrush-format.md)). Missing: the relief is baked into each stroke at pen-up, so later strokes paint over it instead of building on it; that needs a saved, budgeted height plane per drawing |
| Dual tips (a second tip or texture masking the first) | CS PD | D | M | Brush editor ▸ Dual tip: a round or image second tip, 1 to 8 copies per dab with their own size, scatter and turn, masking the first (both tips, the fainter, or cut out); kept in `.toonbrush` files with its image (`dual`, [format](toonbrush-format.md)) |
| Scatter and spray brushes (many dabs per step) | TV CS PD | D | M | Dabs per step (1 to 32) with position jitter |
| Pattern and ribbon brushes (an image repeated along the stroke) | TV CS | D | M | Tip layout in the brush editor: Pattern lays the image tip end to end, turned along the stroke; Ribbon stretches it along the stroke as one seamless band (`tip_mode`) |
| Animated brushes (a tip that changes per dab or per frame) | TV CS | D | M | An image tip of several cells side by side (`tip_cells`), shown in turn, at random or by timeline frame (`tip_order`) |
| Brush blend modes (paint as multiply, behind, and so on) | TV CS PD | D | S | Behind, only on paint, multiply, screen, overlay, darken, lighten and add |
| Brushes at large sizes stay real time | all | P | M | Every brush up to 1000 px stamps big dabs on several threads: dry, wet (watercolour, smudge, blur) and dual tips, and the watercolour edges at pen-up. Dry brushes stay inside a 60 Hz frame per dab (airbrush 1000 px 5.7 ms, chalk 1000 px 8.6 ms, lightly loaded machine). Wet brushes are measured only on a saturated machine so far (load 30–34 on 24 threads: watercolour 600 px 19.9 ms and 1000 px 36.0 ms a dab, blur 600 px 30.1 ms, watercolour pen-up 50–68 ms); an idle-machine run must show them inside 16.7 ms before this is D ([performance.md](performance.md)) |
| Brush rendering on the GPU | TV CS PD | P | L | **Ours:** a craft-gpu dab path (RFC-0022) with the CPU path kept as the test oracle. `tooncraft-gpu-brush` stamps round dry dabs (hardness, roundness, angle; paint, erase, build-up) in a wgpu compute pass through craft-gpu's job envelope and matches the CPU brush within one level (tested on a real adapter, skipped without one). Missing: the app does not use it for strokes yet |
| Import of Photoshop ABR brushes | CS PD | D | M | Tips and basic settings (spacing, diameter, angle; hardness and roundness of computed tips) from v1, v2 and v6+ files through the shared craft-psd reader, into the brush library or as `.toonbrush` files ([interop](interop.md)) |
| Import of a vendor's own brush packages | CS PD | O | M | Out of scope: the native brush formats of Clip Studio and Procreate are proprietary and undocumented |

## Paper and textures

Weight: 3

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Paper colour | all | D | S | Exported or left out per shot |
| Paper grain that shapes pencil and chalk dabs | TV CS PD | D | S | Hashed grain, so a replay gives the same pixels |
| Visible paper texture under the drawing | TV CS PD | D | S | Any grain (also a grain image) shades the paper colour with its own strength, size, rotation and contrast: one repeating tile on the canvas, the same pixels in exports with the paper; `SetPaperTexture`, saved with the shot |
| Paper and grain library, grain images from files | TV CS PD | D | M | Four built-in grains and tileable grain images saved in the shot |
| Grain scale, rotation and contrast | TV CS | D | S | Per brush in the brush editor (`grain_scale`, `grain_angle`, `grain_contrast` in `.toonbrush` files), and for the paper texture |
| Texture overlay on a layer or a fill | CS PD | D | S | The Texture overlay effect (Effects panel): a built-in grain (paper, canvas weave, speckle, clouds) fixed to the canvas thins the layer's paint in its valleys, so drawings and fills on the layer show it; size, rotation, contrast and amount, keyframable like the other effects |
| Canvas size presets | all | D | S | Eleven video, cinema, square and portrait presets with their frame rates in New Shot and Canvas Size, the aspect ratio shown, and the user's own saved presets |
| Canvas resize and crop with anchors | all | D | S | Drawings move whole pixels, never resampled; one undo step |
| Large canvases (up to 16384 px a side) | TV | D | S | Sparse tiles: empty space costs nothing |
| Field guide and safe areas | TV TB | D | S | A 12-field guide, action-safe and title-safe frames |

## Drawing tools

Weight: 7

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Line, rectangle and ellipse with constraints | all | D | S | Shift: 15° lines, squares, circles |
| Polyline, polygon and curve tools | all | D | S | Shapes tool: click to place points, Backspace removes one, Enter or double-click finishes; curves pass through every point |
| Filled shapes and lasso fill | all | D | S | Outline, filled or both for rectangles, ellipses, polygons and closed curves; the paint bucket's lasso fill; one undo step each |
| Eraser | all | D | S | |
| Eyedropper | all | D | S | |
| Gradient tool (linear, radial) | all | D | S | Gradient tool (G): drag start to end, to transparent or to white, kept inside the selection |
| Symmetry and mirror drawing (axes, radial) | TV CS PD | D | M | Left and right, top and bottom, four ways, radial and mirrored radial (2 to 32 copies) with the axes drawn on the canvas; a mirrored stroke is one undo step and the setting is saved in the shot |
| Stroke rulers: straight, curve, ellipse, concentric | TV TB CS | D | M | Rulers above the canvas: a stroke started near a straight, curve or ellipse ruler follows it, a concentric ruler takes every stroke on the ellipse through its start; handles drag on the canvas or are typed in the Rulers menu; saved with the shot |
| Perspective rulers with vanishing points | TV CS PD | D | M | One, two or three vanishing points; after a few pixels of travel the stroke runs on the line through the closest point in that direction |
| Grid display and snapping strokes to it | TV TB CS | D | S | The field guide draws a grid; shape corners, polyline points and gradient ends snap to it, and with Rulers ▸ Snap strokes to grid lines a freehand stroke started near a grid line runs along it |
| Snap the end of a stroke to a clean line or ellipse when held | CS PD | D | S | Hold to straighten: hold the pen still for half a second and a rough line or loop becomes a clean line or ellipse |
| Text tool | TV TB CS | D | M | Text tool (T): click or Enter at the keyboard pen places a box, type, Ctrl+Enter paints it as one undo step; font, size, alignment, line and letter spacing; shaped through craft-font-catalog, so kerning and joined scripts follow the font; `text` command for scripts (`tooncraft-cli run --font`). Text is pixels once placed |
| Clone stamp | TV CS | D | S | Clone stamp tool (J, with Smudge on the rail): Alt+click sets the source, painting copies from it with a soft round tip (size, hardness, opacity), from this layer or another, aligned or from the source each stroke; reads the source from before the stroke; one undo step (`clone_stamp` command) |
| Reference image viewer with eyedropper | TV CS PD | D | S | Reference Viewer window (Colour panel toggle, `--open reference`): opens a picture beside the canvas (not into the shot), fit, zoom and pan; a click, or the keyboard cross with arrows and Enter, makes the colour under it the current colour |
| Vector stroke layers (strokes kept as editable curves) | TB CS | D | XL | The Layers panel's Vector lines switch: pen strokes on that layer are kept as centre lines with a width per point (`tooncraft-vector`), painted into the drawing's tiles so fill, onion skin and export read them; saved in the shot. Shapes are lines too (rectangles and polygons keep sharp corners), every symmetry copy is a line of its own in the same undo step, Duplicate Drawing, Duplicate Layer and pasted copies keep the lines, and View ▸ Vector Lines draws the centre lines and their points over the canvas with any tool. A pixel edit on a vector drawing (a fill on the same drawing, a transform, liquify) turns it into pixels in the same undo step and says so; the colour layer keeps lines editable |
| Vector line editing: reshape, width, erase to the intersection | TB CS | D | L | Contour tool (Shift+P): drag a line's points on the canvas, Shift+drag to change the width there, and the chosen line's width, smoothing, colour and delete in its options; commands move a point, set a width, smooth, delete, recolour and cut a line back to its crossings (one undo step each); the eraser on a vector layer cuts the line it touches back to its crossings |
| 3D reference models and posable figures | TB CS | D | XL | Layer ▸ Add Posable Figure and Add 3D Model… (also on the layer's right-click menu) make a 3D reference layer (`add_model_layer`): a glTF / GLB, OBJ or STL model, or the built-in posable figure (17 joints), placed in the layered scene with keys (position, depth, pan, tilt, roll, size; `set_model_key`) and posed with pose keys (`set_model_joint`), drawn shaded, as lines or as a silhouette on the canvas and through the camera (3D turns and depth of field too) in exports, the camera look and the Space look. The Layers panel's 3D Reference section sets the look and tint, the placement at the current frame and each joint's bend, twist and swing, from the keyboard too; drawings on the layer go over the model (`--figure`) |

## Selection and transform

Weight: 5

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Lasso and rectangle selection | all | D | S | |
| Ellipse selection | all | D | S | The select tool's Ellipse mode |
| Select by colour with tolerance (magic wand) | all | D | S | Magic Wand mode: tolerance, this drawing or all visible layers, the touching area or that colour everywhere |
| Add, subtract and intersect selections | all | D | S | A mode option, or Shift (add), Alt (subtract) and both (intersect) while dragging; holes and separate parts stay one selection |
| Invert, grow, shrink and feather a selection | all | D | S | Invert (Ctrl+Shift+I), grow and shrink by up to 64 px; Feather in the Select tool's options (up to 64 px) softens the edge, and moving, distorting, erasing, copying and filling the selection blend over it (one undo step each; `feather` in command files) |
| Painted selection masks (quick mask) | TV CS PD | D | M | Select > Quick Mask (Shift+Q): the selection becomes a mask the brushes paint into (the eraser takes away) under a red tint for what is not selected; turning it off traces the painted area back into the selection |
| Move, scale and rotate a selection with a live preview | all | D | S | One undo step |
| Flips and 90° turns | all | D | S | |
| Cut, copy and paste pixels between drawings | all | D | S | |
| Free distort, perspective and skew | all | D | S | Distort: drag four corner handles (perspective), then Apply; skew by degrees; each one undo step |
| Mesh warp | TV CS PD | D | M | Selection options: Mesh Warp puts a grid (1 to 8 cells a side) over the selection; drag its points and Apply bends the pixels, each cell bilinearly, as one undo step (`mesh_warp_selection` command, up to 16 cells a side) |
| Liquify (push, twirl, pinch) | TV CS PD | D | M | Liquify tool (Shift+K, with Smudge on the rail): push, twirl left or right, pinch or bloat under a soft round brush (size, strength), resampled from the drawing as it was before the stroke; one undo step (`liquify` command) |
| Transform across several drawings or layers at once | TV TB CS | D | M | Selection options: All selected cells moves, scales, turns, flips and skews every drawing in the timeline's selected cells (each held drawing once, locked layers left out) as one undo step, from the canvas handles, the typed box, the flip and rotate buttons or the whole-drawing transforms; a `batch` of `transform_selection` commands |
| Resampling choice (nearest, bilinear, bicubic) | TV CS | D | S | For moving, scaling, turning, skewing and distorting a selection |

## Colour and paint

Weight: 7

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Flood fill with tolerance | all | D | S | |
| Close gaps of a set size | all | D | S | |
| Fill reference: current layer or all visible layers | TV TB CS | D | S | |
| Fill under lines (into the antialiasing) | TV TB CS | D | S | |
| Fill every drawing of a layer at once | TV TB | D | S | One undo step. Also: fill, empty areas only, or repaint, and gap presets with the reach shown around the pointer |
| Linked line and paint layers | TB TV CS | D | M | Add Colour Layer (a layer's menu): a layer below that follows the line layer's exposures, so new drawings, holds, re-timing and deleted frames act on both; painting there makes the colour drawing paired with the line drawing, and the bucket sees the lines through the all-visible reference; saved with the shot. No line-only onion and no automatic copy of line regions |
| Paint the same regions across drawings automatically | TV TB | D | L | Paint bucket options: Paint Like This Drawing colours the next drawings (or the selected cells) on the layer like the current one: each enclosed empty area takes the colour the current drawing has most under it (at least 30 % of the area), filled with the bucket's gap and reference settings, as one undo step (`auto_paint` command) |
| Colour swatches | all | D | S | Named palettes kept with the shot, plus the built-in Basic one; swatch names on hover; a swatch's right-click menu (also Shift+F10) uses, edits, renames, duplicates or deletes it, or selects the pixels of its colour |
| Palette files: save, load, import common formats | all | D | S | GIMP .gpl open and save (read through craft-palette), Photoshop .aco open (RGB, HSB, grey) |
| Linked colour styles (change a swatch, every fill using it updates) | TB CS | D | L | A paint-bucket fill made with a colour chosen from a shot palette swatch is linked to it (the filled pixels are kept with the swatch, saved with the shot); Edit Swatch with Update paint then recolours only that linked paint, one undo step, so other paint in the same colour stays; swatches with no links keep the old colour-matching update; Edit Swatch without Update paint forgets the links (that paint keeps the old colour); all links together are capped at 2 M runs, newest kept (`swatch_fill` command) |
| HSV picker with keyboard fields | all | D | S | Hue, saturation and brightness typed from the keyboard, kittest-tested |
| Colour wheel, sliders and harmony modes | TV CS PD | D | S | A hue wheel, and opposite, neighbour, three-way, split-opposite and four-way harmonies to pick from or add to a palette |
| Recent colours | TV CS PD | D | S | The last 16 colours painted with, newest first, in the Colour panel |
| Lock transparency (paint only where there is paint) | all | D | S | Per layer; brushes (also wet ones) only recolour paint, fills are refused |
| Paint behind existing paint | TV CS | D | S | Brush option "Behind" (not for wet brushes); the fill already paints under |
| Recolour line art across drawings | TV TB CS | D | M | Recolour Layer: one colour becomes another in every drawing of the layer, edges keep their softness, one undo step |
| Colour management: working space, profiles, soft proof | TV CS | D | M | Scene ▸ Colour Management: the shot's working space (sRGB, Display P3, wide RGB, Rec. 2020, ROMM RGB, linear sRGB or an ICC file kept with the shot), assigned or converted (drawings, vector lines, swatches, paper; one undo step); the canvas through the display profile (a preference, built in or an ICC file); View ▸ Soft Proof through a press, grey or RGB profile or an ICC file, with rendering intent, black point compensation, paper white and a gamut warning; PNG, TIFF, JPEG and WebP stills and sequences carry the working space's profile (APNG, animated WebP, ORA and EXR are written untagged), imported images are converted from an RGB profile of theirs (`set_working_space`, `set_proof_setup`; craft-cms). Tiles are converted one by one on screen, so the soft proof of semi-transparent overlaps is close, not exact |
| 16-bit colour drawings | TV CS | P | L | Works with the limits below. Scene ▸ Colour Management ▸ 16 bits per channel (`set_bit_depth`, one undo step): drawings keep 16 bits as the 8-bit pixels plus a residual plane (8-bit readers stay exact), saved with the shot and its paging; the pen, pencil, ink, chalk, airbrush and eraser paint at 16 bits (faint glazes add up instead of stalling), 16-bit PNG and TIFF import keeps 16 bits, and PNG, TIFF and EXR sequence exports composite and write 16 bits (Normal layers, opacity, pegs and the camera), at most 2 GiB a frame. Still 8-bit on 16-bit drawings: wet and smudge brushes, fills, effects, blend modes other than Normal and scaled exports (each moves a pixel by less than half an 8-bit step), and the canvas shows 8 bits; the midpoints between two 8-bit values are stored 1/65535 off |

## Layers

Weight: 6

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Animation layers with their own exposures | all | D | S | |
| Add, delete, rename and reorder layers | all | D | S | |
| Layer visibility, lock and opacity | all | D | S | |
| Duplicate a layer | all | D | S | With private copies of its drawings, one undo step |
| Merge down, merge visible and flatten | all | D | S | Rendered through the compositor, so blend, opacity keys, pegs, mattes and effects are baked in |
| Blend modes | all | D | S | 24 modes: the separable ones and hue, saturation, colour, luminosity (W3C formulas) |
| Nested folders with show, lock, fold and opacity | all | D | S | |
| Clipping layers | TV CS PD | D | S | Several clipping layers on one base |
| Colour labels with a layer filter | TV TB | D | S | |
| Painted layer masks | TV TB CS PD | D | M | Add Layer Mask (layer menu or Effects panel): every tool paints into the mask while Paint on Layer Mask is on (paint hides, the eraser brings back, or inverted); the mask follows the layer's transform, can be switched off or removed, one undo step each |
| Adjustment layers acting on everything below | CS PD | D | M | Adjustment Layer: its effect stack acts on everything composited below it, where its drawing has paint (everywhere without one), cut by its mask, with its blend mode and opacity |
| Reference layers chosen per tool | TB CS | D | S | Reference Layer marks layers; the paint bucket and the magic wand each keep their own Look at choice: this layer, all visible layers, or the reference layers (and this one) |
| Layer properties copied between layers | TV CS | D | S | Opacity and keys, blend, colour, folder, peg, depth, effects |

## Timeline and exposure sheet

Weight: 9

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Timeline grid with keys, holds and blanks | all | D | S | |
| Holds: a drawing exposed several frames | all | D | S | |
| Insert and delete frames, in one or all layers | all | D | S | |
| New blank drawing and duplicate drawing | all | D | S | |
| Extend and shorten a hold from the keyboard | TV TB | D | S | Also: keys 1 to 9 in the sheet set the hold, a Hold field in the transport, and Fill Empty Frames |
| Change a hold by dragging its cells | TB CS PD | D | S | |
| Select a range of cells across layers | all | D | S | |
| Cut, copy and paste cells | all | D | S | **Ours:** paste linked or as new drawings, in place or inserting |
| Thumbnails in timeline cells | TV PD | D | S | |
| Drawings kept when no longer exposed | TB | D | S | Purging them is undoable |
| Drawing substitution: expose any existing drawing by name | TV TB CS | D | S | Name a drawing, then show it at any frame of any layer by name; only that frame changes. Also a thumbnail grid of the layer's drawings (a cell's right-click menu, Frame ▸ Swap Drawing) that swaps the whole exposure; Ctrl+Alt+Up and Down swap to the previous or next drawing from the keyboard |
| Vertical exposure sheet view | TV TB | D | L | The timeline's Vertical switch, or the Exposure Sheet layout: layers as columns, frames down the side, the same keys, cell names and right-click menus |
| Frame markers and notes | TV TB | D | S | A note per frame: ruler flags, a list with timecodes, next / previous by keyboard, saved in the shot |
| Play range, loop and ping-pong | all | D | S | Loop, ping-pong, and "Play Selection" for the selected frames; the in and out range shows on the ruler with a handle at each end to drag (arrow keys with a handle focused) |
| Frame rate change and timecode display | all | D | S | Frame rate per shot; the position and the marker list show HH:MM:SS:FF (non-drop-frame) |
| Timeline zoom and scroll | all | D | S | Zoom buttons, Alt+= and Alt+-, Ctrl and the wheel or a pinch; scroll as before |
| Several shots or scenes in one project | TV TB | P | L | Window > Shots lists the project's shots in order: click one to edit it, add (same canvas and frame rate), copy, rename, move and remove shots; each is a whole shot with its own layers, drawings, cameras and sound, saved in the same `.toon` (`shots/<id>.toon` entries; one-shot files are unchanged). `add_shot`, `switch_shot`, `duplicate_shot`, `rename_shot`, `move_shot`, `remove_shot`, one undo step each. Scene menu and a right-click menu on the list run the same commands. Missing: exports take the edited shot only, not the whole project's shots in order |
| Graph editor for keyed values | TB CS PD | P | L | The Curves panel plots each peg value, camera value (centre, zoom, rotation, for the camera being edited), the current layer's opacity and every real-number setting of its effects against frames. Keys drag in time and value (one undo step, Escape cancels), are chosen by click, Shift, a box on empty graph or Ctrl+A, move and go from the keyboard; the wheel zooms around the pointer (Shift: frames, Ctrl: values), the middle button or Alt pans, Fit View or F fits the chosen keys; a peg key's tangents are dragged on the curve and its eases edited in the ease box (`move_peg_keys`, `move_camera_keys`, `move_opacity_keys`, `move_effect_keys`). Missing: tangents for camera, opacity and effect keys, which change on a fixed ease or evenly between keys and have no eases of their own yet |
| Nested sequences (a shot or symbol inside a shot) | TB CS PD | D | L | Shots > Nest … Here puts another shot of the project in the edited one as a layer: from the frame it starts at, the layer shows that shot as its camera films it (through the layer's own peg, opacity, blend mode, effects and the camera), off before its start and after its end, or looped. Shots nest in shots up to four deep, at most 256 nested frames per picture (each made once); a shot inside itself is refused (`nest_shot`, `set_layer_sequence`, also Shots menu commands) and a file that loops anyway stops at the caps; removing a shot clears the layers that showed it. Drawings inside one shot that are reused (symbols) are the drawing library's linked items |
| Record transforms live while playing | PD | D | M | Record Motion (Transform tool option, Timeline menu): a drag on the canvas plays the shot and keys every frame the layer passes, skipped frames filled; the arrow keys record while it plays; one undo step, Escape drops the take; `set_peg_keys` |

## Onion skin and light table

Weight: 4

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Onion skin on and off | all | D | S | |
| Separate before and after counts | all | D | S | |
| Opacity with falloff | all | D | S | |
| Tint colours for before and after | all | D | S | |
| Onion by drawings or by frames | TV TB | D | S | The reach shows in the before and after tints on the timeline ruler; right-click the Onion Skin toggle above the canvas for quick settings |
| Onion on the current layer or on all layers | TV CS | D | S | "Onion skin on every visible layer" in the Onion Skin panel and popover; hidden layers and layers left out of the onion skin stay out (tested on the CPU render) |
| Onion skin as outlines | TV | D | S | Also: hide only the step before |
| Onion settings per layer | TV TB | D | S | Own settings for a layer in the Onion Skin panel (steps, opacity, colours, outlines); an onion toggle in each timeline row leaves a layer out or takes it back; the shot's switch still turns all off |
| Pick the exact relative frames shown | TB CS | D | S | "Exact frames" in the Onion Skin panel: type the offsets (`-4 -2 +2`, up to 16, ±99 frames); also an opacity per step on each side and key drawings only; the ruler shows the picked reach |
| Light table: pin any frame of any layer, with opacity | TB CS | D | S | |
| Shift and trace: move or turn a pinned frame without changing it | TB TV | D | M | Each light-table pin in the Onion Skin panel has Across, Down and Turn fields and Reset Shift; the drawing is untouched (`shift_pin` command, saved in the shot, `--shift-trace`) |

## Animation tools

Weight: 9

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Key, breakdown and inbetween marks with a spacing chart | TV TB | D | S | A dot in the mark's colour on the drawing's cell, named in the cell for screen readers |
| Flip and scrub through drawings | all | D | S | |
| Rolling and flipping between chosen drawings from the keyboard | TV TB | D | S | Choose frames with Ctrl+Alt+Enter, flip round them with Ctrl+Alt+Left and Right (hold to roll); dots on the ruler |
| Re-time a range, with presets and re-timing between keys | TV TB | D | S | **Ours:** non-destructive, one undo step |
| Reverse a range | TV TB | D | S | |
| Cycles (repeat a range of cells) | TV TB | D | S | |
| Pegs: nested parented transforms with pivots | TB | D | L | Move, rotate, scale and skew keys; loops refused; dragged on the canvas with the Transform tool, through any parent pegs |
| Keyed layer transforms with easing | TB CS PD | D | M | Linear, ease, hold or a custom curve per key |
| Motion path on the canvas | TB PD | D | S | |
| Inbetween guides from the spacing chart | — | X | S | **Ours:** new inbetweens placed along the chart, with blended guides on a locked layer |
| Generated inbetween drawings (morphing between keys) | TV TB | D | L | Timing panel > Generate Inbetweens (`generate_inbetweens`): new drawings between two vector keys, placed and posed along the spacing chart, their lines morphed from the keys (nearest lines paired, loops lined up where they start, unpaired lines shrink away or grow in); the results stay editable vector lines, marked as generated (a new run between the same keys replaces them); one undo step. Raster keys are refused with a message (morphing reads lines, not pixels) |
| Cut-out puppets: parts on pegs with drawing swaps | TB | D | L | Parts on pegs (with deformers); Pegs panel ▸ Drawing Swaps lists every part of the selected peg's puppet with its drawings, a click (or Enter) keys that drawing from this frame on (`swap_from_here`, one undo step); rig templates: Save Rig Template writes the selected peg's rig (pegs, layers, drawings, deformers, poses, controllers) to the rig library folder shared by every shot, Insert Rig puts it into a shot with fresh ids as one undo step, centred on another canvas size (`save_rig_template`, `insert_rig_template`) |
| Deformers: bone, curve and envelope on drawings | TB | P | XL | Rigging tool (B): lay a bone chain, a Bézier curve or an envelope on a layer's drawings (click points, or Fit to Drawing), then pose it per frame by dragging its points (a joint swings the bones below it; Shift+drag moves it freely) or typing them; the drawing is bent at render time, before the layer's peg, and its pixels never change; keys ease like peg keys; reach, on/off and delete in the options; `add_deformer`, `set_deformer`, `set_deformer_key`, `remove_deformer_key`, `remove_deformer`, one undo step each; bounded and repaired on load. poses and master controllers key them with the pegs. Not yet: painted weights, a deformer shared by several layers |
| Inverse kinematics on peg chains | TB | D | L | Transform tool ▸ Inverse Kinematics: moving a peg (drag or arrow keys) turns up to eight pegs it hangs from so its pivot follows, only their angles change; one undo step; Escape cancels a drag; the solver is bounded and handles mirrored parents and loops |
| Rig exchange with 3D apps (glTF, GLB, FBX) | TB | P | M | File ▸ Import from Other Apps ▸ Rig from a 3D App… reads a glTF or GLB skeleton (a skin's joints, or every node) with its animation, or an FBX file's node hierarchy in its rest pose (the shared FBX reader reads no skins or animation, so every node, meshes and nulls too, becomes a peg), as pegs: one per joint, hanging as the joints hang, seen from the front, fitted to the canvas and keyed per frame at the shot's frame rate so every joint lands where the 3D app had it (`import_rig`, one undo step, refused whole on a bad file); File ▸ Export ▸ Rig for 3D Apps… writes the selected peg's rig as a GLB skeleton as it stands on the frame (`export_rig`; pivots and turns, not scale or skew). Not yet: FBX animation and skins (the shared FBX reader), exported animation (the shared GLB writer does not write animations; a craft-libs change is prepared, awaiting a decision), side and top views in the UI |
| Master controllers driving poses | TB | D | L | Pegs panel ▸ Controllers: a named slider (0–1) whose stops are poses from the pose library at places on the slider; moving it keys (bakes) the blend of the stops either side on every peg and deformer they hold, on the current frame, as one undo step (a drag keys once at its end; arrow keys or typed values key each change); the value is kept per frame and shown when you come back; changing or removing a stop keys every valued frame again and Remove Value Here takes a value off with its keys, so no stale keys stay; between valued frames the pegs ease key to key (not through middle stops); stops added, removed, renamed; `add_controller`, `set_controller_stop`, `set_controller_value`, `remove_controller_key`, `remove_controller_stop`, `rename_controller`, `remove_controller`; saved with the shot, bounded and repaired on load |
| Pose and template library | TB CS | D | M | Poses: a peg and the pegs below it, with the deformer points of the layers hanging from them, saved under a name with the shot and put back on any frame from the Pegs panel (`save_pose`, `apply_pose`, `rename_pose`, `remove_pose`), one undo step each; poses drive master controllers; poses and controllers travel between shots inside rig templates (the Pegs panel's Rig Library, a folder beside the settings) |
| Rotoscoping on a video layer | TV CS PD | D | M | File > Import Video (MP4 or QuickTime) puts the footage at the bottom as a locked, half-opacity guide layer, one drawing per picture on the shot's frames; guide layers show on screen and in the fill's and eyedropper's view but stay out of every export (Layer > Guide Layer, `set_layer_guide`) |
| Motion tracking of a point in footage | TV TB | D | L | Pegs panel > Track a Point: pick the point on the canvas, then Track Point follows it through the current layer's pictures (footage or drawings) from the current frame, by normalised cross-correlation of a patch with sub-pixel refinement and a moving search window, and keys a new peg with its move (or, stabilising, the opposite move) on every frame; drawings hung from the peg follow the footage. Stops where the point is lost and says so; work is capped before it starts (`track_point`, one undo step) |

## Camera

Weight: 4

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Camera pan, zoom and rotate keys with easing | TV TB PD | D | M | Exports render through the camera |
| Multiplane depth with parallax | TV TB | D | M | |
| Camera shake | TV TB | D | S | Repeatable |
| Camera frame on the canvas, crop to it | all | D | S | |
| Camera path editing on the canvas | TB PD | D | S | The camera centre's path over the shot with a square per key; with the Transform tool a key's square drags to move it and the current frame's cross drags to key the camera there (one undo step, Escape cancels; the camera frame follows); typed values in the Camera panel (`--camera-path`) |
| Depth of field by layer depth | TB | D | M | Focus keys on each camera (Camera panel ▸ Depth of field: focus depth, blur, Focus on Current Layer; `set_camera_focus`), eased between keys: the camera films each layer softened by its distance from the focus, as a lens's circle of confusion grows (measured from the camera's place, so it follows trucks and 3D turns), in exports and the camera look; the Side and Space looks draw the depth in focus. Matte and adjustment layers are not softened |
| Several cameras and camera cuts in a shot | TB | D | M | Camera panel: add, rename and remove cameras (each with its own keys and shakes), pick the one to edit, Cut Here films the shot through it from the current frame; exports and Crop to Camera follow the cuts; cuts show on the timeline ruler; `add_camera`, `set_camera_cut`, a `camera` field on the camera commands |
| Free 3D camera over a layered scene | TB | D | L | Turn keys pan and tilt the camera and set its lens (Camera panel ▸ 3D turn, `set_camera_turn`), eased between keys like the centre and zoom keys; a turned camera films each layer as a card standing at its depth (a projective map per layer, the flat camera's exact affine path while it is not turned), in exports and the camera look; the canvas draws its frame where it meets the drawing plane. The Second View's Space look shows the cards and the camera in 3D from anywhere (drag or arrow keys to orbit, wheel or + and − to come nearer) and Film from Here keys the camera where the view stands (`--second-view space`) |

## Effects and compositing

Weight: 7

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Blurs: soft, motion and zoom | TV TB PD | D | S | |
| Glow, drop shadow and outline | TV TB PD | D | S | |
| Colour adjustments: levels, curves, hue and saturation, tint | all | D | S | |
| Non-destructive effect stack per layer | TV TB | D | M | Reorderable, switchable, saved in the shot |
| Keyframed effect settings | TV TB PD | D | S | |
| Blend mode and strength per effect | TV TB | D | S | |
| Effects in every export | TV TB | D | S | MP4, ProRes, GIF and PNG go through the same compositor |
| Film grain and light wrap | TV TB | D | S | |
| Matte layers (keep inside or outside) | TV TB | D | S | |
| Colour key | TV TB | D | S | Tolerance and soft edge |
| Soft masks from shapes | TV TB PD | D | S | Rectangle, ellipse or a drawn shape (a selection's outline, resampled so keys blend point by point), feathered and keyframable |
| Line thickening and smoothing | TV | D | S | Thicken and thin, and Smooth lines (jagged edges rebuilt smooth) |
| Gradient map, posterise and threshold | TV TB PD | D | S | Gradient map (dark to light colour), posterise (2 to 64 levels), black and white by brightness, and the alpha threshold |
| Motion blur from movement | TV TB | D | M | Motion blur from movement: the layer's drawing averaged over 2–16 points of a shutter up to 2 frames wide, along its peg and camera movement |
| Distortions: ripple, wave, turbulence, displacement | TV TB | D | M | Ripple, wave and turbulence, animated over frames; Displace by layer moves the picture by another layer's colour or brightness |
| Lens looks: vignette, chromatic aberration, flares | TV TB PD | D | S | Vignette, colour fringe and a keyframable lens flare (core, ring, rays, ghosts) that lights a layer even without a drawing |
| Tone and highlight from mattes, lighting from normals | TV TB | D | L | Tone from a matte (shade or highlight where another layer covers the drawing, offset and softened) and Light from normals (from a normal-map layer or the drawing's own rounded shape; direction, height, roundness, colour) |
| Particles (rain, snow, sparks) | TV TB | D | L | Particles: rain, snow, sparks and dust from an emitter rectangle with rate, life, speed, direction, spread, gravity, size and colour; each frame is worked out on its own (up to 20 000 alive), so renders repeat exactly |
| Time effects: trails, frame blending, time remap | TV TB PD | D | M | Trails (up to 16 earlier pictures, fading), Frame blending (mix of the next frame) and Time remap (speed and start, keyable for ramps, reverse and holds) |
| Transitions between cuts | TV TB PD | D | S | Transition effect: a layer comes in or leaves over a number of frames by dissolve, wipe, iris or push; a cut between two layers is one going out as the other comes in |
| Effect presets and saved stacks | TV TB | D | S | Five built-in looks added as one undo step; any layer's stack saved to and opened from a .toonfx file |
| Node compositing graph | TB | D | XL | The shot's compositing graph builds the frame when switched on: layer, colour, effect, blend, mask (by coverage or brightness), keyable transform and output nodes; effects read their background and map pictures from ports; any node can be built on its own for a viewer; saved with the shot, loops refused, memory capped, every edit one undo step (`edit_comp` command). The node view is the compositing-workspace row |

## Audio and lip-sync

Weight: 4

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Import audio files | all | D | S | WAV, AIFF, MP3, AAC / M4A, FLAC, Ogg, Opus through craft-audio |
| Waveform in the timeline | all | D | S | |
| Scrub audio | all | D | S | |
| Several audio tracks and clips | all | D | M | Up to 16 tracks, 64 clips |
| Clip start, trim and fades | TB CS PD | D | S | |
| Volume keys on a clip | TB PD | D | S | |
| Mute and solo tracks | TB PD | D | S | |
| Export the sound mix | TV TB | D | S | WAV; MP4 carries the same mix as AAC |
| Split and duplicate clips | TB CS PD | D | S | Split a clip at the current frame, or copy it to start there; one undo step each |
| Record a voice track from the microphone | TB CS PD | D | M | Sound panel ▸ Record Voice (also File ▸ Record Voice): a take from the chosen microphone (cpal input) starts at the current frame, optionally with the shot playing, is kept as a WAV beside the shot (`<shot> takes/`) and added as a clip on the next free track, one undo step; a level meter while recording; Escape or Cancel Take drops a take; a take stops itself at ten minutes (at the device's rate) or when the device fails, keeping what was recorded; nothing but silence warns about the microphone permission (macOS asks through the bundle's microphone usage text); a take whose clip is refused is deleted, while undoing a clip leaves its take in the folder |
| Mouth-chart lip-sync detection | TB | P | M | Offline, model-free rules on linear-prediction formants, scaled by the voice's pitch so higher voices get the same mouths; checked on synthetic vowels at three voice heights, with noise and in glides, not yet on recorded speech |
| Lip-sync from the typed line of dialogue | TB | D | M | Lip Sync panel ▸ Line of dialogue and Mouths from the Typed Line (`lip_sync_text`): spelling rules give the mouths, spread in order over the voiced frames of the sound, resting in silence, or held a set number of frames without sound; one undo step, edited in the sheet like any timing |
| Lip-sync result as editable exposure keys | TB | D | S | |
| Mouth timing sheets in and out | TB | D | S | Our text sheet and the common switch-data `.dat` |

## Import, export and pipeline

Weight: 7

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Native project save and open | all | D | S | |
| PNG sequence export | all | D | S | |
| GIF export | TV CS PD | D | S | |
| Animated PNG and WebP export | TV CS | D | S | Animated PNG; animated and still WebP, lossless or lossy, with alpha |
| MP4 (H.264) export | all | D | M | Through craft-video and craft-media; no external tools |
| ProRes with alpha | TV TB | D | M | 4444 with alpha, 422 HQ |
| Video export carries the soundtrack | all | D | S | |
| Per-layer PNG sequences | TV TB | D | S | |
| Layered PSD of a frame | TV CS | D | S | Through craft-psd |
| Multi-frame layered PSD and PSB | TV CS | D | S | One file with a group per frame (PSD, or PSB for large canvases) |
| TGA, TIFF and JPEG sequences | TV TB CS | D | S | TGA, TIFF and JPEG sequences through the Export dialog |
| OpenEXR sequences, with layers | TV TB | D | M | Flat RGBA sequences, and Layered OpenEXR Sequence: one file per frame with the composite as the main picture and each visible layer as its own RGBA layer (half float, linear, premultiplied) through craft-exr; tested by reading it back |
| More video codecs: H.265, VP9 or AV1, MOV H.264 | TV CS PD | D | M | Export ▸ Video in Other Codecs and `tooncraft-cli export` with `--mp4` or `--mov` and `--codec` (h264, h265 or av1): H.265 (MP4, MOV), AV1 (MP4) and H.264 in a QuickTime movie, through craft-video's encoders and craft-media's muxer, sound included |
| OpenRaster frame export | TV | D | S | |
| Transparent-background export | all | D | S | PNG, TGA, TIFF, OpenEXR, animated PNG and WebP, ProRes 4444 and OpenRaster without the paper; tested on PNG |
| Export frame range and output size | all | D | S | One Export dialog: whole shot, selected frames, this frame or from–to; full, half or quarter size; GIF loop and sequence digits; remembered per shot |
| Image sequence import | all | D | S | PNG, JPEG, WebP, TIFF, BMP, GIF |
| Animated GIF import | TV PD | D | S | |
| Layers from PSD or OpenRaster | TV CS | D | S | |
| Video file import | TV CS PD | D | M | File ▸ Import Video (`import_video`, `tooncraft-cli import-video`): MP4 / QuickTime, H.264 and H.265 (8-bit) through craft-media and craft-video; a picture per drawing, timed by the movie at the shot's rate; start, every n-th, a cap; under the drawing locked and faded to trace over, the shot grown to fit; one undo step |
| XDTS exposure sheet exchange with drawing folders | TB CS | D | M | |
| Storyboard or animatic as the starting layout | TB | D | S | BoardCraft panels with timings and camera moves ([interop.md](interop.md)) |
| Scanned paper: peg-hole registration and clean-up | TV TB | D | L | Drawing ▸ Clean Up Scans (`clean_scans`, one undo step) on a layer of imported scans: finds the peg holes (a round hole and slots, or any two or three solid dark holes) along a chosen edge, turns and moves every sheet so its holes sit on the first sheet's (within 0.8 px in the tests; a sheet whose holes differ in number or spacing, or that is turned by more than 5°, is refused with the reason), erases the holes, makes the paper transparent (darkness against the paper becomes opacity, the ink's colour is un-mixed from the paper, with a tolerance for grain) and removes specks; a sheet without holes stops it before anything changes. Holes must be darker than the paper (a dark scanner lid); canvases up to 64 megapixels, at most 2 GiB of cleaned sheets per run (stoppable, nothing changes until the end) |
| Camera capture for stop motion and pencil tests | TV | D | M | File ▸ Camera Capture: a live view from a camera (Linux, V4L2, MJPEG or YUYV) or from a watched folder that a tethered camera saves into (every platform), with the previous frame over it at a set opacity; Capture Frame saves the picture among the shot's captures (each new picture from the folder is copied there) and places it as a new drawing at the current frame, held one or two frames, the shot growing as needed, one undo step each (`place_capture`). Cameras on Windows and FreeBSD need the watched folder in this version. The V4L2 path is tested with a stand-in source (pictures, then an unplug that stops capture), not yet on camera hardware |
| Scene export for compositing apps (layers, camera, timing) | TV TB | D | M | Export ▸ Scene for Compositing (`tooncraft-cli export --scene <dir>`): a PNG sequence per visible layer, the sound files, an OpenTimelineIO `scene.otio` (image-sequence clips per layer, sound clips, markers; checked with an OTIO reader) and `scene.json` with the frame rate and size, the layer order, blend modes and depths, the timing (each layer's exposures by drawing), the camera on every frame and each layer's per-frame 2D transform through it, the sound clips' starts and the markers ([scene export](scene-export.md)); it says what it leaves out (a compositing graph, adjustment layers' effect, mattes and clipping) |
| Printed exposure sheets and frames (PDF) | TV TB | D | S | Export ▸ Exposure Sheet to Print (PDF): frame, notes and a column per layer, drawing numbers where they start and hold lines, whole seconds to a page; Frames to Print (PDF): 1 to 12 frames to a page through the camera; A4 or US Letter; `tooncraft-cli export --sheet-pdf` and `--frames-pdf`; through craft-pdf |
| Shot list and edit decisions out (EDL or OTIO) | TB | D | S | OpenTimelineIO: a track per layer, a clip per exposure, gaps and markers |
| Asset library shared between shots | TB CS | D | M | The Asset Library panel over one folder shared between shots and artists (Preferences ▸ General ▸ Asset library folder, such as a network share; the user's own folder by default): drawing items with their timing, sounds, palettes, brushes and whole shots as templates (a rig, a layout of layers), each added from the current shot under a new name (never overwriting another artist's) and used in any shot: inserted into the drawing library, added at the current frame, added as a palette, used as a brush, or opened as a new unsaved shot |
| Reading the references' native project files | all | O | XL | Out of scope: the native project formats of TVPaint, Harmony, Clip Studio and Procreate are proprietary and undocumented; exchange goes through PSD, XDTS and image sequences |

## Scripting and automation

Weight: 4

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Headless command line: create, script, export, check | TV TB | D | M | `tooncraft-cli`; every action is an engine command |
| Replay recorded actions (macros) | TV CS | D | M | Edit ▸ Record Macro keeps every command and stroke (undo takes a step out, redo puts it back) up to 256 steps, saved as a JSON-lines command file; Edit ▸ Play Macro… plays one back as a single undo step that changes nothing when a step fails; the same files run with `tooncraft-cli run` |
| Batch processing of many shots | TV TB | D | S | `tooncraft-cli batch-script <script> <shots…> [--out-dir]` runs a script on every shot, reports each, carries on past a failing shot and fails the batch at the end; tested |
| Embedded scripting language with an object API | TV TB | D | L | Rhai in `tooncraft-script`: commands through `run(#{cmd: …})` and an object API (the shot, layers and pegs as live handles whose property setters are commands), starting on the user's frame and layer, sandboxed with limits, one undo step per run and a full rollback on failure; run from the Script panel in the app and from `tooncraft-cli run-script` ([scripting.md](scripting.md)) |
| Control from other programs over a socket | TB | D | M | craft-control's loopback channel in the window (off until Preferences ▸ General allows it or `--control`; 127.0.0.1 only, a per-launch token in a file only the user reads): shot info, commands, batches as one undo step, scripts, undo and redo, go to, save; `tooncraft-cli control` is the client ([control-protocol.md](control-protocol.md)); `control_tests` drive a real connection |
| Custom tool buttons that run scripts | TV TB | D | S | Every `.rhai` in the scripts folder, and every tool of an enabled plugin, is a button in the Script panel's Tools and plugins list; Add to Palette puts it in a tool palette (`script:` ids, kept through the preferences; a missing script leaves a disabled button); one undo step per run (`plugins_ui_tests`) |
| Plugin interface for effects and tools | TV TB CS | D | L | `plugins/<name>/plugin.json`: tools are sandboxed scripts in the plugin's folder, effects are stacks of the built-in effects as data; off until enabled, checked as hostile input (size, counts, ids, paths inside the folder, effect types); never native code ([scripting.md](scripting.md), `examples/plugins/glow-helpers`). Effects written as new pixel code are not offered: that would need native or GPU plugins, a user decision |

## UI and workspace

Weight: 5

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Dense dark theme and a light theme | all | D | S | |
| Standard panels: tools, tool options, brush, colour, layers, timeline | all | D | S | |
| Dockable panels: move, tab, float | TV TB CS | D | M | Through craft-ui docking: drag a tab onto another stack to tab it or to a panel's side to split, float from the stack menu and move the window by its title, Move To and Reset Panel from the keyboard; the canvas stays docked and a panel dropped on it floats there (`dock_ui_tests`) |
| Saved workspaces | TV TB CS | D | S | Draw, Time, Ink & Paint and Sheet keep their own edits per user (Reset Workspace puts one back); Save Workspace As… keeps named layouts |
| Keyboard shortcuts for every tool | all | D | S | |
| Customisable shortcuts | all | D | S | Through craft-keymap, saved per user |
| Command search | TB CS | D | S | Find Command (Ctrl+Shift+P): by name or by key, keyboard or click, runs like the shortcut |
| Custom tool palettes and radial menus | TV CS PD | D | S | The Tool Palette panel (`--panel palette`): named palettes of any registry commands as buttons, put together from the keyboard (add by search, reorder, remove, rename, delete), kept in the preferences; the radial menu (V, `--open radial`) rings a chosen palette's first 12 commands round the pointer, picked by pointer or arrows and Enter (`tool_palettes_ui_tests`) |
| Second view of the same shot and a navigator | TV TB CS | D | M | The Second View panel draws the same shot with its own pan and zoom (a stroke there is an ordinary undo step), and the Navigator panel shows the whole picture with the main view's frame: click or arrow keys move the main view (`views_ui_tests`, `--panel view2`, `--panel navigator`) |
| Undo history panel | TV CS | D | S | A panel listing every step; click one to go there (undo or redo as needed) |
| Preferences dialog | all | D | S | Edit ▸ Preferences: general, drawing, onion skin, sheet and export tabs, each with Restore Defaults; a damaged settings file gives the defaults |
| Translated interface | all | P | M | Preferences ▸ General ▸ Language picks the interface language (system, English or any built-in catalog), applied at once and kept per user (`language_ui_tests`); craft-i18n catalogs are validated. English is the only shipped language until a ToonCraft catalog lands in craft-i18n |
| Every action reachable from the keyboard | — | D | M | **Ours:** every registry command is found by its own name in Find Command (Ctrl+Shift+P) and runs from there with arrows and Enter, and every panel opens from there by "Show <panel>"; panels and the sheet take F6, controls take Tab. Kittest-tested over the whole registry and every panel (`keyboard_reach_ui_tests`), accessibility check on |
| Screen reader names for the canvas and the timeline | — | X | S | **Ours:** AccessKit nodes for the canvas and every visible cell |

## UI parity with the reference layout

Weight: 5

How close ToonCraft's screens come to the studio layout studied in the Harmony reference captures
(`_reference/harmony`, local only): the rows follow that suite's screens, in our own words. Each
status was checked in the code and a test; a launch option (`--panel`, `--open`, `--layout`,
`--vertical`, `--tool`, with `--screenshot`) shows the state for a side-by-side comparison where one
exists. `cargo xtask parity` reports this area's row parity as the UI parity.

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Main window: tools left, canvas centre, sheet right, colour and properties at the side, timeline below | TB | D | M | Tools left, canvas centre, timeline below, colour and the Tool Properties panel at the side (`--panel tool-properties`: the current tool's settings, also kept in the bar above the canvas); the Sheet workspace puts the exposure sheet down the right (`tool_properties_ui_tests`) |
| Start screen with recent shots and a new-shot form | TB | D | S | With no shot to open: a new-shot form with size presets, the recent shots (missing ones marked), Open… and the demo shot; waits for a recovery offer to be answered; turn it off in Preferences (`--open start` shows it) |
| Named workspaces picked from a bar | TB | D | S | Segments in the top bar (Draw, Time, Ink & Paint, Sheet, Script, Composite; right-click one to reset it or save it as a named workspace); the same and the saved ones in Window ▸ Workspace (`--layout`) |
| Compositing workspace with a node view | TB | P | XL | The Composite workspace (`--layout compositing`) puts the Compositing panel beside the canvas: switch the graph on, build it from the layers, add nodes from a catalogue, pick each input's source (loops greyed out), edit node settings and keys at the frame, and view any node's picture. The node canvas itself waits for the shared node editor (storytold/craft-libs#3337); `comp_view.rs` is the seam that the pin bump wires to it |
| Scripting workspace with a script editor and log | TB | D | L | The Script workspace (`--layout scripting`): the canvas, the Script panel (editor, arguments, Run or Ctrl+Enter, the list of functions and objects, a log with Go to Line on errors, open and save `.rhai` files) and the undo history; `script_ui_tests` |
| Panels that can be closed and added back | TB | D | S | Every panel but the canvas closes from its tab; the Window menu puts it back where it was (`panels_ui_tests`) |
| Many tabs in one stack stay readable | TB | D | S | Every tab shows its panel's glyph and name; a stack narrower than 220 px, or too crowded for whole names, shows glyphs only, each naming its panel on hover and to screen readers |
| Dark theme and a light theme | TB | D | S | Contrast tested |
| Status line: zoom, drawing, tool, frame, pointer position, colour | TB | D | S | Zoom and rotation, tool and layer, drawing, frame, colour, the canvas pixel under the pointer; notices on the right fade after a few seconds (a polite live region) |
| Top menus for play, drawing, scene and windows | TB | D | M | File, Edit, Frame, Layer, Drawing, Play, Scene, View, Window, Help |
| File menu with recent files | TB | D | S | File ▸ Open Recent: the last 12 shots opened or saved, newest first, missing ones marked, Clear Recent Shots |
| Edit menu with selection and transform items | TB | D | S | Undo and redo with names, Preferences, select, invert, grow and shrink, transform submenu |
| View menu: zoom, rotate, mirror, onion, light table, guides, workspaces | TB | D | S | Workspaces are in Window ▸ Workspace |
| Play commands with speed | TB | D | S | Frame menu and the Timeline header: play, step by frame and by drawing, in and out fields, speed, loop, Play Around with its reach |
| A Windows menu listing every panel | TB | D | S | Window: Workspace, every panel with a tick when open, and Reset Panels |
| Tool bar with flyouts for related tools | TB | D | S | The tool rail: select (lasso, rectangle, ellipse, wand), transform (selection, layer peg), draw, smudge, erase, fill, shapes, text, picker and, at the bottom, view (hand, zoom, rotate view); a corner mark on groups; hold, right-click, Menu or Shift+F10 opens the flyout with icon, name and key; the last-used variant is remembered in the preferences; colour chips swap back to the previous colour |
| Top bar with file buttons, undo, workspace picker, transport and frame fields | TB | D | M | One 32 px bar: the menus, the workspace segments, command search and undo/redo; New, Open and Save are in the File menu and on their keys; the transport and the frame, in, out, frame rate and hold fields are in the Timeline header (shot length in its ⋯ menu) |
| Canvas bar: onion, light table, guides, mirror toggles | TB | D | S | Icon toggles above the canvas (onion, light table, field guide, safe areas, mirror, symmetry, rulers) with zoom and rotation; right-click or Shift+F10 on a toggle opens its settings, for onion a slider per step from 5 before to 5 after |
| Brush properties: preset list with previews | TB | D | S | The tool options bar: the tool's glyph and name (its group's tools), a preset dropdown showing the current brush as a stroke and every preset as a stroke, Revert; size, opacity and smoothing as scrub fields (drag the name or bar, or type) |
| Brush editor | TB | D | S | The Brush panel, every control keyboard-reachable |
| Pencil properties: caps and joins | TB | D | S | Size, opacity, smoothing, steady line; on a vector layer the brush options set the next lines' ends (round, flat, square) and corners (round, sharp with a length limit, cut), filled as exact outlines; `edit_vector` `set_style` changes a drawn line (one undo step) |
| Paint bucket properties: modes and gap buttons | TB | D | S | Fill, empty only, repaint; gap presets with a reach ring |
| Select properties: modes, typed position, size and angle | TB | D | S | Lasso, rectangle, ellipse, wand; add, remove, overlap; X, Y, width, height (proportions kept) and angle typed and applied as one step; flips, skew, distort |
| Transform tool properties with typed values | TB | D | M | The Transform tool (Q) drags the current layer's peg on the canvas: move, a corner to scale, a knob to turn, the pivot cross; one peg key per drag, Escape cancels; arrows, [ ] and Page Up / Down nudge; its options type Move X/Y, Rotation, Scale X/Y, or add a peg for a layer without one |
| Contour, text, rigging and morph tool properties | TB | D | L | Text tool properties: font, size, alignment, line and letter spacing; Contour tool (Shift+P, on vector layers): drag a line's points, Shift+drag to change the width there, and the chosen line's width, smoothing, colour and delete in its options, each one undo step; Rigging tool (B): Build and Pose modes, the new deformer's kind, Fit to Drawing, Finish Deformer, the chosen deformer's on/off, reach, Remove Pose Key and Delete, and the chosen point's X and Y; Morph tool (Shift+B, on vector layers): the two keys around the frame, how their lines pair, a Preview slider (or drag across the canvas) showing the morphed lines over the drawing, the inbetween count and spacing, and Generate Inbetweens (`generate_inbetweens`, one undo step) |
| Colour view: palette list, named swatches | TB | D | S | Palettes kept with the shot, named swatches, current and previous colour |
| Colour sliders with opacity | TB | D | S | Hue, saturation, brightness, red, green, blue, the colour's own opacity and the brush's opacity |
| Picker with alpha and a gradient | TB | D | S | A floating Colour Picker window (`--open colour-picker`) as well as the docked one; the colour has its own opacity; palette swatches keep an opacity and can be gradients (stops with colour and opacity), drawn over a checkerboard; choosing a gradient swatch takes the gradient tool, whose stop editor builds one and adds it to the palette (`gradient` and `set_palettes` commands) |
| Timeline layer rows with toggles | TB | D | S | Show, lock and onion toggles in each row on the shared icons (named check boxes, keyboard reachable) and a bar in the label colour; a mark on every cell where the layer's pegs are keyed, named "peg key" for screen readers; the Layers panel rows have a thumbnail of the drawing on this frame and a split add button; the rest in the row's right-click menu |
| Timeline buttons | TB | D | S | One header row: icon transport, loop, Play Around, speed and inline fields; the rest in its ⋯ menu |
| Selected range highlight | TB | D | S | |
| Right-click menu on timeline cells | TB | D | S | Swap drawing, hold for 1 to 8, marks, new and duplicate drawing, insert and remove frames, fill empty frames, cut, copy, paste and paste reversed, go to; every item with its icon and key, disabled ones saying why; Shift+F10 or the Menu key opens it |
| Right-click menu on exposure-sheet cells | TB | D | S | The same menu in the vertical sheet |
| Panel menus (a ☰ button per panel) | TB | D | S | A `⋯` button at the end of every tab strip: the shown panel's own commands (timeline orientation, colour wheel and picker window, onion on/off), then Float, Move To and Close (`shell_chrome_ui_tests`) |
| Vertical exposure sheet | TB | D | M | Layers as columns, frames down the side, the same keys and menus (`--vertical`, `--layout sheet`) |
| Onion skin on the canvas, tinted before and after | TB | D | S | |
| Onion panel with a slider per step | TB | D | S | Also in the onion toggle's popover above the canvas |
| Light table on the canvas | TB | D | S | |
| Camera frame and safe areas | TB | D | S | |
| Separate drawing, reference and perspective views | TB | D | M | The Second View panel has five looks: Shot (every layer), Drawing (the current layer alone), Camera (the camera's rendered picture, filmed off the UI thread), Side (layers as lines at their depth with the camera's view cone; drag or Up/Down moves a layer in depth) and Space (the layers as cards in 3D with the camera, orbited freely) (`--second-view side`, `--second-view space`) |
| Curve editor | TB | D | L | The Curves panel beside the timeline: value buttons, the graph with keys, other values faintly behind, an ease box with handles and typed values (`--panel curves`) |
| Layer properties window | TB | D | S | Inline in the Layers panel and the layer right-click menu |
| Library window for drawings | TB | D | L | The Drawing Library panel: the shot's reusable drawings with thumbnails, names and lengths; add the selected frames, insert as copies or linked, rename, reorder, remove; My Drawings keeps items in the user's folder for every shot |
| Preferences, shortcut editor with search, playback speed | TB | D | S | (`--open preferences`, `--open shortcuts`) |
| Scene settings in one window | TB | D | S | Scene ▸ Scene Settings: size with presets, frame rate, length and duration, loop, ping-pong and speed (`--open scene`) |
| Export dialog with range, size and options | TB | D | S | (`--open export`) |
| Import dialog with options | TB | D | S | After picking images: a new layer, one layer per file name, or the current layer; hold; fit, actual size or fill; premultiplied colours |

## Tablet and input

Weight: 4

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Pen pressure and tilt on X11 and macOS | all | D | S | Shared photocraft-tablet reader, also under Xwayland |
| Pen pressure and tilt on Windows | all | P | S | Windows Ink gives pressure (as touch force), the eraser end and the barrel button; Preferences ▸ Pen ▸ WinTab reads pressure, tilt and rotation through the shared WinTab backend. Built and type-checked for Windows, not yet run on Windows hardware |
| Pen input in Wayland sessions | all | D | M | Rescoped from "Wayland-native windows" by the maintainer (2026-11-24): binding the tablet protocol on winit's connection needs `unsafe`. On a Wayland session with a pen attached (found in the kernel's input device list) the window opens through Xwayland, where the tablet reader gets pressure, tilt, rotation and the eraser end; `TOONCRAFT_NATIVE_WAYLAND=1` keeps the native window |
| Pen eraser end switches tool | TV CS | D | S | |
| Pen side buttons mapped to actions | TV CS | D | S | Preferences ▸ Pen: each side button (sent as a middle or right click on X11 and macOS, the barrel button through the pointer hooks on Windows) runs any command over the canvas while the pen is near, instead of panning or opening the menu |
| Touch gestures: pinch zoom and twist, taps for undo and redo | CS PD | D | S | Pinch and twist; a two-finger tap undoes and a three-finger tap redoes (the stroke the first finger began is dropped) |
| Palm rejection while the pen is near | CS PD | P | S | Touches are ignored while the pen is seen and for 1.2 s after; the pen is seen through the tablet reader (X11, Xwayland, macOS, Windows in WinTab mode). On a Wayland session the window opens through Xwayland when a pen is attached, so the pen is seen there too. With Windows Ink the pen arrives as a touch: while the pointer hooks see the pen, the touch with pen pressure is the pen and draws from its own events, every other touch is a palm (tested with simulated events; not yet run on Windows hardware, and a touch screen that reports finger pressure would defeat it: the shared hooks do not give the pen's pointer id) |
| Global pressure curve and calibration | TV CS PD | D | S | Preferences ▸ Pen (`--open pen`): one curve for every brush, applied to pen and touch pressure (the mouse keeps its own setting); a calibration pad records test strokes and Fit Curve to My Hand makes the hardest press (95th percentile) full pressure |
| End-to-end stroke latency measured | — | D | S | From the input reaching the app to the GPU finishing the frame that shows it: live in the status bar while drawing, and `--bench-latency` (17 ms mean on a 60 Hz display: an upper bound, mostly the wait for the next refresh) ([performance.md](performance.md)); the display's scan-out and the compositor after that need a camera |
| iPad and Android tablet builds | CS PD | O | XL | Out of scope: the suite targets desktop Linux, macOS and Windows |

## Collaboration and review

Weight: 2

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Save new versions | TV TB | D | S | shot_v002, shot_v003 … next to the file |
| Review notes drawn over frames, kept out of exports | TV TB | D | S | Review panel ▸ Review Pen (or `review.pen`): drag on the canvas to draw a note over the current frame, click for a dot, in a chosen colour and width; notes show over the canvas only and are never rendered, exported or thumbnailed; Show Review Notes hides them; clear one frame's or every note; one undo step each (`add_review_note`, `clear_review_notes`); saved with the shot |
| Comments on frames | TB PD | D | M | Review panel: comment on the current frame under your name (Preferences ▸ General ▸ Your name), reply, mark resolved, remove; this frame's or every frame's comments, resolved ones on request; a dot on the timeline ruler on frames with open comments, Next and Previous open comment commands; one undo step each (`add_comment`, `reply_to_comment`, `edit_comment`, `resolve_comment`, `remove_comment`); saved with the shot |
| Review movie with burn-ins (shot, frame, timecode) | TV TB | D | S | An Export dialog option for every frame format and MP4: shot name, frame of total and timecode in a bar along the bottom |
| Check-out and check-in of shots for several artists | TB | D | L | File-based, no server ([check-out](checkout.md)): File ▸ Check Out writes a lock beside the shot (create-new, so one artist gets it) with the artist, machine, time, a token and the shot's fingerprint; someone else's shot opens read-only with a bar (who and since when, Open a Copy, Take Over); Check In saves, keeps a numbered copy and removes the lock, refused when the lock was taken or the file changed; Release; the lock is read again before every save and every half minute; `tooncraft-cli checkout`, `checkin`, `release`, `lock-status`, and the command line will not write someone else's shot |
| Vendor cloud sharing and production-tracking services | TB CS PD | O | L | Out of scope: tied to the vendors' own cloud services |

## Stability and performance

Weight: 4

| Feature | Refs | Status | Size | Notes |
|---|---|---|---|---|
| Unlimited undo within a memory budget | all | D | S | |
| Autosave and crash recovery | TV CS PD | D | S | Written from a copy-on-write snapshot on a background thread |
| Crash-safe saving and hostile-file loading | — | X | S | **Ours:** journaled atomic saves, property-tested loader, deny lints on every crate |
| Real-time playback at the shot's frame rate | all | D | S | |
| Playback cache of composited frames | TV TB | D | M | Rendered ahead of the playhead |
| Effects play back in real time | TV TB | D | M | Up to four frame workers render ahead and make the tiles: a 4-effect stack plays at 24 fps at 1080p (0 dropped) and 4K (2 dropped at the cold start, load ≈ 50) ([performance.md](performance.md)) |
| Large shots stay real time (4K, 240 drawings) | TV TB | D | S | Measured: 24.1 fps, 0 dropped |
| Fast open and save of large shots | all | D | S | 4K 240-drawing shot loads in 0.12 s |
| Memory bounded on very long shots | TV TB | D | M | Drawings page to disk past a memory budget (1 GB by default); 2000-frame 4K shot scrubs at 317 MB peak ([performance.md](performance.md)) |
| Effects rendered on the GPU | TV TB PD | M | L | **Ours:** craft-gpu (RFC-0022) with the CPU path as the oracle. The seam is in place (`tooncraft_fx::accel`): blurs and lookup tables run on an installed accelerator, which is installed only when it matches the CPU on a check set. Nothing runs on the GPU yet: it waits for storytold/craft-libs#3384, whose blur is a true Gaussian and needs a three-box mode to match ToonCraft's blur |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-17 | major | First map, written before the vertical slice; statuses set when the slice landed |
| 2026-11-17 | major | Polish pass and second pass; rows added for the top gaps and interchange |
| 2026-11-17 | minor | Rows flipped by the slices merged on 2026-11-17 (pegs, effects, compositing, sound, lip-sync, folders, timing, canvas tools, BoardCraft layout, brush library, effects performance) |
| 2026-11-18 | major | Full-product map: 18 areas with weights, S/M/L/XL sizes, X and O statuses; every status re-checked against `main` at `62978c5`; weighted parity becomes the headline |
