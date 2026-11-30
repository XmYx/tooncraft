# Scene export for compositing

**File ▸ Export… ▸ Scene for Compositing** (or `tooncraft-cli export shot.toon --scene <dir> [--range A..B]`)
writes everything a compositing application needs to rebuild the shot from its parts:

```text
<dir>/scene.json             how the parts go together (below)
<dir>/scene.otio             the same as an OpenTimelineIO timeline (below)
<dir>/<Layer>/<Layer>_0001.png one picture per frame for every visible layer
<dir>/sound/<n>-<clip>       each sound file once, as it was imported
```

The layer pictures are the same as **PNG Sequence per Layer**: transparent, in canvas space, with the
layer's pegs, effects and opacity baked in. The camera is *not* baked in; `scene.json` carries it.

## `scene.json`

All frame numbers are 1-based, as the exposure sheet shows them.

| Field | Meaning |
|---|---|
| `format`, `version` | `"tooncraft-scene"`, `1` |
| `name`, `width`, `height`, `fps` | The shot; the output picture has the canvas size |
| `start`, `frames` | The first exported frame and how many follow |
| `layers` | Bottom first, see below |
| `camera` | One entry per exported frame while any camera moves: `frame`, `camera` (its name), `x`, `y` (the canvas point at the centre of the picture), `zoom`, `angle` (degrees), and `turn` (`pan`, `tilt`, `fov` in degrees) on frames where the camera turns in 3D. Empty when the camera rests |
| `sounds` | `file`, `start_frame` (may be before the first frame), `track`, `trim_start` and `length` (seconds), `volume`, `muted` |
| `markers` | `frame`, `text` |

Each layer:

| Field | Meaning |
|---|---|
| `name`, `folder` | The layer's name and its picture folder (made safe for the file system) |
| `pattern` | The picture of a frame: the `#` run is the zero-padded frame number |
| `blend` | `normal`, `multiply`, `screen`, `overlay`, … (the layer's blend mode, not baked in) |
| `depth` | Distance behind the drawing plane for the multiplane camera (0 is on the plane) |
| `opacity_baked` | Always `true`: the pictures already carry the layer's opacity |
| `exposures` | The timing: `frame`, `length` and `drawing` (its name, or `D<id>`) for every exposure |
| `transforms` | While a camera moves, one entry per frame: `matrix` `[a, b, c, d, tx, ty]` maps canvas pixels to output pixels (`x' = a·x + b·y + tx`, `y' = c·x + d·y + ty`); `x`, `y`, `scale` and `rotation` are the same map as the output position of the canvas centre, a uniform scale and a rotation in degrees; `hidden` marks a frame where the layer is behind the camera; on a frame where the camera turns in 3D, `perspective` `[m0 … m8]` is the exact map (`x' = (m0·x + m1·y + m2) / w`, `y' = (m3·x + m4·y + m5) / w`, `w = m6·x + m7·y + m8`, behind the camera where `w` < 0.01) and `matrix` is the flat camera's |

| `limitations` | What the scene does not reproduce in this shot (see below), in words |

Placing each layer's picture through its `transforms` (or untransformed when there are none) and
compositing the layers bottom first with their blend modes rebuilds the shot's layer stack as
ToonCraft's camera films it. Layers deeper than the drawing plane move less than the camera, as in
ToonCraft's multiplane view. A frame filmed by a camera that is switched off has no camera move.

## What the scene leaves out

Each layer is rendered on its own, so the scene does not reproduce:

- a compositing graph (when the shot builds its picture with one);
- an adjustment layer's effect on the layers below it;
- mattes, layer masks and clipping to the layer below (each layer's own, unmasked picture is
  exported);
- the camera's 3D turns in `matrix` (an app that reads only the 2×3 matrix sees the flat camera;
  `perspective` has the exact map on those frames);
- depth of field (the layer pictures are sharp);
- a 3D reference layer's model re-filmed by the camera's moves (it is drawn as the flat camera sees
  it and moved like a flat layer).

`limitations` lists each of these that the shot uses. A layer may not be named `sound`,
`scene.json` or `scene.otio` (the export refuses before writing anything). A failed export leaves
the pictures written so far and no `scene.json`.

## `scene.otio`

The same scene as an [OpenTimelineIO](https://opentimeline.io/) timeline, written from OTIO's
published JSON schema, so editing and compositing applications that read OTIO can open it: one video
track per layer, bottom first, whose clip is the layer's picture sequence
(`ImageSequenceReference`: `<folder>/<folder>_####.png`), one audio track per sound clip
(`ExternalReference` to the file in `sound/`, placed and trimmed), and the markers on the stack.
Each layer clip's `metadata.tooncraft` carries its blend mode, depth and per-frame `transforms`
(matrix and hidden flag); the timeline's carries the picture size and the limitations. The test
suite reads it back with craft-timeline's OTIO reader.
