# Scene export for compositing

**File ▸ Export… ▸ Scene for Compositing** (or `tooncraft-cli export shot.toon --scene <dir> [--range A..B]`)
writes everything a compositing application needs to rebuild the shot from its parts:

```text
<dir>/scene.json             how the parts go together (below)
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
| `camera` | One entry per exported frame while any camera moves: `frame`, `camera` (its name), `x`, `y` (the canvas point at the centre of the picture), `zoom`, `angle` (degrees). Empty when the camera rests |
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
| `transforms` | While a camera moves, one entry per frame: `matrix` `[a, b, c, d, tx, ty]` maps canvas pixels to output pixels (`x' = a·x + b·y + tx`, `y' = c·x + d·y + ty`); `x`, `y`, `scale` and `rotation` are the same map as the output position of the canvas centre, a uniform scale and a rotation in degrees; `hidden` marks a frame where the layer is behind the camera |

Placing each layer's picture through its `transforms` (or untransformed when there are none) and
compositing the layers bottom first with their blend modes gives the picture ToonCraft's camera
films. Layers deeper than the drawing plane move less than the camera, as in ToonCraft's
multiplane view.
