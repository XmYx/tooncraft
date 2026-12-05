# ToonCraft user guide

This guide walks through ToonCraft by task: what to click, where it lives and what to expect. It
covers version 0.4.1. Where a feature has a limit, the guide says so; the full per-feature record,
with every limit, is [target-app-parity.md](target-app-parity.md).

Every command named here can also be found by name in **Find Command** (Ctrl+Shift+P), and every
key can be changed in **Help ▸ Keyboard Shortcuts**.

- [Getting started](#getting-started)
- [Drawing](#drawing)
- [Timeline and exposure sheet](#timeline-and-exposure-sheet)
- [Onion skin and light table](#onion-skin-and-light-table)
- [Timing, inbetweens and the graph editor](#timing-inbetweens-and-the-graph-editor)
- [Shots and nested sequences](#shots-and-nested-sequences)
- [Pegs, rigging and deformers](#pegs-rigging-and-deformers)
- [Camera, 3D camera and depth of field](#camera-3d-camera-and-depth-of-field)
- [Colour, ink and paint](#colour-ink-and-paint)
- [Effects and compositing](#effects-and-compositing)
- [Footage: rotoscoping, tracking, scans and camera capture](#footage-rotoscoping-tracking-scans-and-camera-capture)
- [Audio and lip-sync](#audio-and-lip-sync)
- [Export](#export)
- [Collaboration and review](#collaboration-and-review)
- [Scripting and automation](#scripting-and-automation)
- [Saving and safety](#saving-and-safety)

## Getting started

Install a release from the [releases page](https://github.com/XmYx/tooncraft/releases) (see the
[README](../README.md#install)) or build it from source, then start ToonCraft. The start screen
lists recent shots; **File ▸ New Shot…** (Ctrl+N) asks for the canvas size and frame rate.
To look around without making anything, start with the built-in demo shot:

```bash
tooncraft --demo
```

### The window

![The Draw workspace with the demo shot](images/tooncraft-draw.png)

- **Top bar:** the menus (File, Edit, Frame, Layer, Drawing, Play, Scene, View, Window, Help), Save
  and Export buttons, the workspace picker, Find Command and undo / redo.
- **Tool rail** on the left. Tools come in groups; hold or right-click a tool to open its flyout,
  which shows each variant with its key and remembers the last one used.
- **Tool options bar** above the canvas, with stroke-preview presets and fields you drag or type.
  The same settings are in the **Tool Properties** panel.
- **Canvas header:** icon toggles for onion skin, light table, field guide, safe areas, mirror,
  symmetry, rulers and the camera frame. Right-click a toggle for its settings. **View Options**
  beside them holds the overlays: Show Overlays (Shift+O) for all of them at once, Dim Outside the
  Camera, Thirds, Centre Mark, Pixel Grid (from 800 % zoom), Transparency Checker in place of the
  paper, and the backdrop behind it. On the right are Fit, 100 %, zoom out and in, the zoom (a menu
  with steps and a typed value), the view's rotation, and **Canvas Only** (Shift+F11), which hides
  everything but the canvas and this header. Full Screen is F11. The same switches are in
  **View ▸ Overlays**.
- **Timeline** at the bottom, with the transport, loop and speed controls in its header.
- **Panels** on the right, in tab stacks. A new window shows Colour, Brush and Brush Library above
  Layers, Onion Skin and Camera; every other panel opens from the **Window** menu or Find Command,
  in its own place. Drag a tab onto another stack to tab it or onto a side to
  split. The panel menu, from the button at the end of each tab strip or a right-click on a tab,
  holds the shown panel's own commands and Reset Panel, then Float, Move Panel To and Close. In a
  narrow stack the tabs shrink to their first letters before the rest move into the overflow menu.

### The look

ToonCraft takes its look from the Craft suite theme, as the other ArtCraft apps do: `craft.artcraft`
in dark by default. **Preferences ▸ Appearance** picks any suite theme, Dark or Light, and high
contrast, which raises every colour to the higher minimums. Onion skins, the playhead, holds and
cell marks take their colours from the theme, so they stay readable in every theme. `--theme`,
`--light` and `--high-contrast` choose the look for one run.

### Workspaces

Workspaces are saved panel layouts. Pick one in the top bar:

| Workspace | For |
|---|---|
| Draw | a big canvas, colour and brushes on the right, the timeline below |
| Time | a tall timeline with the timing, peg and camera panels in front |
| Ink & Paint | the canvas, colour and layers, a short timeline |
| Sheet | the exposure sheet down the right side, layers as columns |
| Composite | the canvas as the viewer, the compositing graph and effects beside it |
| Script | the script editor and its log beside the canvas, with the undo history |

Each workspace keeps your changes to it. **Window ▸ Workspace** has Reset Workspace and Save
Workspace As….

### Right-click and the keyboard

The canvas, a selection, timeline cells, the ruler, layer rows, tools, panel tabs, swatches, brush
presets and library items all have right-click menus. Items that do not apply stay in the menu and
say why. The Menu key or Shift+F10 opens the menu of the focused control.

Everything works from the keyboard: F6 moves between the canvas and the exposure sheet, Tab moves
between controls, and the keyboard pen draws on the canvas. Every control is named for screen
readers.

## Drawing

### Tools

| Key | Tool | Key | Tool |
|---|---|---|---|
| P | Pencil | F | Paint bucket |
| N | Ink pen | I | Colour picker |
| A | Airbrush | S | Select (lasso, rectangle) |
| C | Chalk | U | Shapes (line, rectangle, ellipse) |
| W | Watercolour | G | Gradient |
| K | Smudge | T | Text |
| E | Eraser | Q | Transform layer |
| Shift+P | Contour | B | Rigging |
| Shift+B | Morph | Shift+K | Liquify |
| J | Clone stamp | H, Z, R | Hand, zoom view, rotate view |

[ and ] change the brush size. V opens the radial menu. M mirrors the view; Ctrl+[ and Ctrl+]
rotate it, Ctrl+0 fits the shot to the window.

### Brushes

The **Brushes** panel lists built-in and saved brushes by category, with favourites, recent brushes
and a search (Ctrl+B). The **brush editor** in the Brush panel shows a live stroke preview and has:

- **Dynamics:** a response curve for each input (pressure, tilt, speed, direction, chance) on size,
  opacity, flow, scatter and angle.
- **Tip:** round or from an image, with roundness, angle and jitter; image tips can be laid as a
  pattern or a ribbon along the stroke, or animated (several cells shown in turn).
- **Grain:** built-in grains or your own tileable image.
- **Wet mixing**, and watercolour edges that pool and bleed at the end of the stroke.
- **Dual tip:** a second tip, 1 to 8 copies per dab, masking the first.
- **Thick paint:** each dab builds up paint, and the stroke is lit from one side when you lift the
  pen. Limit: the relief is baked into each stroke when it ends, so a later stroke paints over it
  rather than building on it.

![The brush editor's Dual tip section, with the chalk using a second tip](images/tooncraft-dual-tip.png)

Brushes are saved as `.toonbrush` files ([format](toonbrush-format.md)); `.abr` brush files can be
imported ([interop](interop.md)).

Strokes never darken where dabs overlap. Smoothing and the **steady line** stabilizer (a pulled
string) help with long, calm lines. Pen pressure, tilt and the eraser end work on Linux (X11, and
Xwayland when a pen is attached under Wayland), macOS and Windows. Limit: on Windows, pressure
through Windows Ink and the WinTab option are built and tested with simulated input, not yet on
Windows hardware.

### Drawing aids

The canvas header toggles the **field guide**, **safe areas**, **mirror** and **symmetry**
(left / right, top / bottom, four ways, radial). **Rulers** (straight, curve, ellipse, concentric)
and one-, two- and three-point **perspective** rulers guide strokes that start near them.

### Selection and shapes

The Select tool makes lasso and rectangle selections that you move, scale, rotate and flip on the
canvas. Its options also offer **Mesh Warp**, **Quick Mask** (Shift+Q, paint the selection) and
**All selected cells**, which transforms every drawing in the timeline's selected cells at once.
The Shapes tool draws lines, rectangles and ellipses.

### Vector lines

Turn on **Vector lines** for a layer in the Layers panel and pen strokes on it are kept as editable
centre lines with a width per point. The **Contour** tool (Shift+P) reshapes them: drag a line's
points, Shift+drag to change its width there, and set the chosen line's width, smoothing and colour
in its options. Fill, onion skin and export see vector lines like any drawing.

### 16-bit drawings

**Scene ▸ Colour Management ▸ 16 bits per channel** keeps drawings at 16 bits, so faint glazes add
up instead of stalling. The pencil, ink, chalk, airbrush, eraser and pen paint at 16 bits, and PNG,
TIFF and EXR sequence exports write 16 bits. Limit: wet and smudge brushes, fills, effects, blend
modes other than Normal and scaled exports still work at 8 bits, and the canvas shows 8 bits.

## Timeline and exposure sheet

![The Time workspace: a tall timeline and the Timing panel](images/tooncraft-time.png)

Each layer is a row of cells. A **key** cell starts a drawing; the following cells **hold** it until
the next key or a **blank**.

| Action | How |
|---|---|
| Play / stop | Enter |
| Previous / next frame | , and . |
| Previous / next drawing | Ctrl+Left, Ctrl+Right |
| New drawing / duplicate drawing | Shift+N, Shift+D |
| Hold one frame longer / shorter | = and -, or keys 1 to 9 in the sheet |
| Insert frame / delete frame | Insert, Shift+Delete |
| Change a hold | drag the drawing's cells |
| Swap the drawing shown here | Ctrl+Alt+Up and Down, or the cell's right-click menu ▸ Swap Drawing |

Select a range of cells across layers to cut, copy and paste them (linked or as new drawings, in
place or inserting), reverse them or repeat them as a cycle. **Re-time** a layer or a range on 1s to
4s without losing drawings. Drawings that are no longer exposed are kept until you purge them.

The loop range has a handle at each end on the ruler. The timeline header has loop, ping-pong, Play
Selection and speed, with frame, in, out, fps and hold fields. Markers hold a note per frame and
show as flags on the ruler; the position shows as timecode. Zoom the timeline with Alt+= and Alt+-
or Ctrl and the wheel. Thumbnails of the drawings can be shown in the cells.

| The Sheet workspace | Right-click on a timeline cell |
|---|---|
| ![The exposure sheet down the right side, layers as columns](images/tooncraft-sheet.png) | ![The cell menu: Swap Drawing, Hold For, Mark As, frame edits, cut, copy and paste, Go To](images/tooncraft-cell-menu.png) |

The **Sheet** workspace (or the timeline's Vertical switch) shows the same timeline as an exposure
sheet: layers as columns, frames down the page, with the same keys and menus.

### Layers

Layers have blend modes, opacity, folders, label colours, lock, lock transparency and clipping to the
layer below. A layer's right-click menu adds a layer mask, makes it an adjustment layer (its effects
act on everything below), a reference layer (seen by the paint bucket and the magic wand) or a guide
layer (shown on screen, never exported).

## Onion skin and light table

O turns the onion skin on and off. Right-click its toggle above the canvas for quick settings:

![The onion skin settings: opacity per step from −5 to +5, before and after colours](images/tooncraft-onion.png)

- Before and after counts, tints and falloff, with an opacity for each step from −5 to +5.
- By drawings or by frames; on the current layer or on every visible layer.
- Outlines instead of the full drawing, or hide only the step before.
- **Exact frames:** type the offsets you want, such as `-4 -2 +2`.
- Own settings per layer in the Onion Skin panel; each timeline row has a toggle to leave the layer
  out.

The **light table** pins any frame of any layer under the drawing (Shift+L pins the current one).
Each pin has its own opacity, and Across, Down and Turn fields shift it without changing the
drawing (shift and trace).

## Timing, inbetweens and the graph editor

The **Timing** panel marks drawings as key, breakdown or inbetween, holds a spacing chart, and
places new inbetweens along the chart (**Add Inbetweens**), with blended guides on a locked layer.
Choose frames with Ctrl+Alt+Enter and flip round them with Ctrl+Alt+Left and Right (hold to roll).

**Generate Inbetweens** (Timing panel, or the Morph tool, Shift+B, which previews first) makes new
drawings between two *vector* keys: their lines are paired and morphed, placed along the spacing
chart, and stay editable lines. Running it again between the same keys replaces them. It needs
keys drawn on a vector layer (see [Drawing](#vector-lines)); raster keys are refused with a message.

The **Curves** panel is the graph editor. It plots every peg value, the camera's centre, zoom and
rotation, the current layer's opacity and every number setting of its effects against frames. Drag
keys in time and value, box-select them, zoom with the wheel (Shift: frames, Ctrl: values), fit the
view with F, and drag a peg key's tangents on the curve. Limit: only peg keys have tangents and eases
of their own; camera, opacity and effect keys change on a fixed ease or evenly between keys.

![The Curves panel showing camera keys](images/tooncraft-graph-editor.png)

## Shots and nested sequences

A project can hold several shots. **Window ▸ Shots** lists them in order: click one to edit it;
add, copy, rename, move and remove shots there or from the Scene menu. Each shot has its own layers,
drawings, cameras and sound, and all of them are saved in the same `.toon` file. Limit: exports take
the shot being edited, not every shot of the project in order.

**Nest … Here** in the Shots panel puts another shot of the project into the edited one as a layer,
from the current frame, shown as its camera films it, once or looped. Shots nest up to four deep.

## Pegs, rigging and deformers

![The Rigging tool in Pose mode: a bone chain fitted to the ball and posed, bending the drawing](images/tooncraft-rig.png)

### Pegs

A **peg** is a keyed transform that layers hang from: move, rotate, scale and skew keys, a pivot,
and ease per key (linear, ease, hold or a custom curve). Pegs hang from pegs. **Layer ▸ Add Peg**
adds one; the **Transform** tool (Q) drags it on the canvas and its motion path shows there.

- **Inverse kinematics:** Transform tool ▸ Inverse Kinematics turns up to eight pegs above the one
  you move so its pivot follows.
- **Record Motion:** a drag on the canvas plays the shot and keys the layer on every frame it
  passes.

### Deformers

The **Rigging** tool (B) lays a **bone chain**, a **curve** or an **envelope** on a layer's
drawings: click points, or use **Fit to Drawing**. Pose it per frame by dragging its points; a joint
swings the bones below it, Shift+drag moves a point freely. The drawing is bent when it is drawn and
its pixels never change. Limit: there are no painted weights yet, and a deformer belongs to one
layer.

### Poses, controllers and cut-out puppets

In the **Pegs** panel:

- **Poses** save a peg, the pegs below it and their deformers under a name, to put back on any frame.
- **Controllers** are named sliders whose stops are poses; moving one keys the blend of the poses on
  either side.
- **Drawing Swaps** lists each part of a puppet with its drawings; a click keys that drawing from
  this frame on.
- **Rig Library:** Save Rig Template keeps a whole rig (pegs, layers, drawings, deformers, poses,
  controllers) in a folder every shot can use, and Insert Rig puts it into another shot.

![The Pegs panel with two saved poses and a controller between them](images/tooncraft-poses.png)

### Rigs from and for 3D apps

**File ▸ Import from Other Apps ▸ Rig from a 3D App…** reads a glTF or GLB skeleton, with its
animation, as pegs; **File ▸ Export ▸ Rig for 3D Apps…** writes a peg rig as a GLB skeleton as it
stands on the current frame. Limits: FBX files come in as their node hierarchy in the rest pose,
without skins or animation; the exported GLB has no animation.

## Camera, 3D camera and depth of field

The **Camera** panel keys the camera's pan, zoom and rotation with easing, adds a repeatable shake,
and shows the camera frame on the canvas. It is in sections that fold: Cameras and cuts, Position
and zoom, Shake, 3D turn, Depth of field, Keys and Output. **Previous** and **Next Camera Key** step
through the camera's keys of every kind, and Keys lists each keyed frame with the kinds on it.
Output states the shot's size, frame rate and length, with a button to **Scene Settings**, where
they are changed. With the Transform tool, the camera's path is drawn on the canvas and its keys
drag there. Exports render through the camera while **Export through the camera** is on (the Export
dialog has the same switch); off, they show the whole canvas. Safe areas, thirds and the centre
mark follow the camera frame.

- **Several cameras:** add cameras in the Camera panel and use **Cut Here** to film the shot through
  another camera from the current frame. Cuts show on the timeline ruler.
- **Multiplane depth:** give layers a depth and the camera moves them with parallax.
- **3D turn:** turn keys pan and tilt the camera and set its lens. A turned camera films each layer
  as a card standing at its depth.
- **Depth of field:** focus keys per camera (focus depth, blur, **Focus on Current Layer**) soften
  each layer by its distance from the focus, in exports and the camera look. Matte and adjustment
  layers are not softened.

The **Second View** panel shows the same shot in another look: Shot, Drawing, Camera (the rendered
picture), Side (layers as lines at their depth, with the camera's view cone; drag to move a layer in
depth) and Space (the layers as cards in 3D, orbited freely; **Film from Here** puts the camera where
the view stands).

![The 3D camera: layers spread in depth and the camera turned, its frame on the canvas, the Space look and the 3D turn fields beside it](images/tooncraft-camera-3d.png)

### 3D references

**Layer ▸ Add Posable Figure** adds a figure you pose joint by joint (bend, twist, swing), and
**Add 3D Model…** loads a model, both as a drawing guide drawn shaded, as lines or as a silhouette.

## Colour, ink and paint

- **Paint bucket** (F) with gap closing and spread under lines, on the line layer or a paint layer
  underneath; it can fill every drawing of the layer at once.
- **Colour layers:** Add Colour Layer (a layer's menu) makes a layer below that follows the line
  layer's exposures, so new drawings, holds and re-timing act on both.
- **Colour** panel: an HSV picker, swatches, gradient swatches and the eyedropper (I).
  **Recolour Layer** changes one colour to another in every drawing of the layer.
- **Colour management:** Scene ▸ Colour Management sets the shot's working space (sRGB, Display P3,
  Rec. 2020 and others, or an ICC file), the display profile is a preference, and **View ▸ Soft
  Proof** previews through a print or other profile with a gamut warning.

## Effects and compositing

Each layer has an **effect stack** in the Effects panel: blurs, glow, drop shadow, outline, colour
adjustments, grain, light wrap, mattes, colour key, soft masks, line thickening, distortions, lens
looks, particles, lighting from normals, time effects (trails, frame blending, time remap) and
transitions. Effects reorder, switch off and key; five built-in looks can be added in one step, and
any stack can be saved to a `.toonfx` file. Every export goes through the same compositor.

For more control, the **Composite** workspace edits the shot's **compositing graph** in the
Compositing panel: switch the graph on, **Build From Layers**, add layer, colour, effect, blend, mask
and transform nodes from a catalogue, pick each input's source, key settings at the frame, and view
any node's picture on the canvas.

![The Composite workspace: the compositing graph built from the layers with a glow and a transform node](images/tooncraft-compositing.png)

Limit: the graph is edited as a list of nodes with their inputs. A drawn node canvas, with wires
between boxes, is not in this version. Effects run on the processor; the GPU path is prepared but
not used yet.

## Footage: rotoscoping, tracking, scans and camera capture

- **Rotoscoping:** File ▸ Import Video (MP4 or QuickTime, H.264 or H.265) puts the footage at the
  bottom as a locked, half-opacity **guide layer** that stays out of every export.
- **Motion tracking:** Pegs panel ▸ Track a Point. Pick a point on the canvas; Track Point follows it
  through the layer's pictures and keys a new peg with its move, or the opposite move to stabilise.
  Drawings hung from that peg follow the footage.
- **Scanned paper:** Drawing ▸ Clean Up Scans lines every sheet of a layer of scans up by its peg
  holes and cleans the paper. Sheets whose holes differ, or that are turned by more than 5°, are
  refused with the reason.
- **Camera capture** for stop motion and pencil tests: File ▸ Camera Capture shows a live view with
  the previous frame over it; Capture Frame places the picture as a new drawing. Limits: a live
  camera works on Linux (V4L2); on other systems use **Watch a Folder**, where a tethered camera
  saves its pictures. The live path has been tested with a stand-in source, not yet on camera
  hardware.

## Audio and lip-sync

- **File ▸ Import Sound…** reads WAV, AIFF, MP3, AAC / M4A, FLAC, Ogg and Opus. The waveform shows
  in the timeline and scrubs frame by frame.
- The **Sound** panel has up to 16 tracks and 64 clips, with start, trim, fades, volume keys, split,
  mute and solo. **Export Sound Mix** writes a WAV; MP4 exports carry the same mix.
- **Record Voice** (Sound panel or File menu) records a take from the microphone at the current
  frame, optionally while the shot plays, and adds it as a clip. Takes are kept as WAV files beside
  the shot.
- The **Lip Sync** panel turns a voice into mouth drawings on a mouth chart. **Mouths from the Typed
  Line** spreads the mouths of a typed line of dialogue over the voiced frames of the sound.
  **Detect Mouths from Sound** works from the sound alone. Either result is ordinary timing you edit
  in the sheet. Limit: detection from sound has been checked on synthetic voices, not yet on
  recorded speech; check its result by eye.

## Export

**File ▸ Export…** (or the Export button on the top bar) opens one dialog for every format, grouped
by kind, with the frame range (whole shot, the loop range, selected frames, this frame or from–to),
the size (full down to an eighth), whether the camera films it, and a quality for JPEG and lossy
WebP. An export that renders a range of frames runs behind a progress window that counts the
frames; **Cancel Export** stops it before the next frame (PSD, PSB and ProRes are written in one
piece and cannot be stopped part way). The shot is not edited while an export runs. **File ▸ Export
Again** (Ctrl+Shift+E) repeats the last export to the same place. The formats:

- **Video:** MP4 (H.264 with AAC sound), H.265, AV1 and QuickTime MOV, ProRes 4444 with alpha and
  ProRes 422 HQ.
- **Animated:** GIF, animated PNG, animated WebP.
- **Sequences:** PNG, TGA, TIFF, JPEG and OpenEXR (flat or layered), and a PNG sequence per layer.
- **Layered stills:** PSD or PSB (one group per frame), OpenRaster.
- **Print:** the exposure sheet and frames as PDF.
- **Scene for Compositing:** a PNG sequence per layer, the sound files, the camera on every frame
  and the timing as `scene.json` and an OpenTimelineIO `scene.otio`
  ([scene export](scene-export.md)). It says what it leaves out.

Transparent formats can be written without the paper. A review movie can carry burn-ins (shot,
frame and timecode). Everything is built in; no external tools are needed. To and from other apps:
layered PSD / PSB and OpenRaster in and out, XDTS exposure sheets with their drawings, image
sequences, animated GIFs and BoardCraft boards as the starting layout ([interop](interop.md)).

## Collaboration and review

- **Review** panel: comment on the current frame under your name (Preferences ▸ General ▸ Your
  name), reply and mark comments resolved. Frames with open comments get a dot on the ruler.
- **Review Pen:** draw notes over a frame. Notes show on the canvas only and are never exported.
- **Check-out and check-in:** for shots in a shared folder (a network share or a synced folder).
  File ▸ Check Out puts a lock beside the shot; anyone else opens it read-only, with Open a Copy and
  Take Over. File ▸ Check In saves, keeps a numbered copy and removes the lock. There is no server
  ([check-out](checkout.md)).
- **Asset Library** panel: drawings with their timing, sounds, palettes, brushes and whole shots as
  templates, in one folder shared between shots and artists (Preferences ▸ General ▸ Asset library
  folder).

![The Review panel with a comment, a reply and a note drawn over the frame](images/tooncraft-review.png)

## Scripting and automation

Scripts are written in [Rhai](https://rhai.rs). The **Script** workspace has the editor and its
log beside the canvas: Run (F5, or Ctrl+Enter in the editor) runs the script on the open shot as one
undo step, and a failed script changes nothing. Scripts reach the shot, its layers and pegs as
objects, and every engine command.

![The Script workspace: the script editor, its log and the undo history beside the canvas](images/tooncraft-script.png)

- **Tool scripts:** every `.rhai` file in the `scripts` folder next to the preferences becomes a
  button in the Script panel's **Tools and plugins** list; **Add to Palette** puts it in a tool
  palette, and one of nine slots gives it a key (Alt+1 to Alt+9).
- **Plugins:** a folder with a `plugin.json` adds tool scripts and effect stacks. A plugin does
  nothing until you enable it, and it can never run native code.
- **Macros:** Edit ▸ Record Macro keeps your commands and strokes; Play Macro… plays them back as
  one undo step.
- **Other programs:** with Preferences ▸ General ▸ Let other programs control ToonCraft (or
  `tooncraft --control auto`), scripts and tools on the same computer drive the open window over a
  loopback channel guarded by a token ([control protocol](control-protocol.md)).
- **Command line:** `tooncraft-cli` creates, runs command files and scripts on, checks and exports
  shots without a window, including over many shots at once with `batch-script`.

See [scripting.md](scripting.md) for the language, the object API and the sandbox, and
`examples/scripts` and `examples/plugins` in the repository for samples.

## Saving and safety

- Saves are journaled and atomic, with a backup: a failed save leaves the previous file intact.
- **Save New Version** (Ctrl+Alt+S) writes `shot_v002`, `shot_v003` … next to the file.
- Autosave runs in the background; after a crash ToonCraft offers to recover.
- Undo is unlimited within a memory budget; **Undo History** shows every step.
- Long shots page their drawings to disk past a memory budget (1 GB by default).

The file format is described in [file-format.md](file-format.md).
