<p align="center">
  <img src="assets/app-icon/tooncraft.svg" width="128" alt="ToonCraft icon">
</p>

<h1 align="center">ToonCraft</h1>

<p align="center"><b>Hand-drawn, frame-by-frame animation.</b></p>

<p align="center">
Open-source 2D animation in pure Rust: draw with pressure-sensitive pencils, inks and paint on a
GPU canvas, time your drawings on an exposure sheet, flip with onion skin and a light table, rig
and bend them, film them through a 2D or 3D camera, add sound and lip-sync, composite and export.
One of the ArtCraft Crafting Apps, next to AniCraft (vector animation), BoardCraft (storyboards) and FilmCraft (editing).
</p>

<p align="center">
  <img alt="Status: pre-alpha" src="https://img.shields.io/badge/status-pre--alpha-orange">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-b7410e">
</p>

![The Draw workspace: the tool rail, the tool options bar with a stroke preview, the canvas with onion skin, the Timeline with its icon transport, and the Colour and Layers panels](docs/images/tooncraft-draw.png)

[Install](#install) · [What it does](#what-it-does) · [User guide](docs/guide.md) ·
[Build from source](#build-from-source) · [Agents and CLI](#agents-and-cli) · [Docs](#documentation) ·
[License](#license-and-credits)

## Install

Download the file for your system from the [latest release](https://github.com/XmYx/tooncraft/releases/latest).
Each release lists its files with their SHA-256 sums in `SHA256SUMS.txt`.

| System | Files |
|---|---|
| Linux (x86_64, aarch64) | `.AppImage` (any distribution: make it executable and run it), `.deb`, `.rpm`, `.flatpak`, `.pkg.tar.zst` and a plain `.tar.gz`; riscv64 as `.deb`, `.rpm` and `.tar.gz` |
| Windows (x64, arm64) | `.msi` installer, or a portable `.zip` |
| macOS | `.dmg`: drag ToonCraft to Applications |
| FreeBSD (x86_64, aarch64) | `.tar.gz` (needs `pkg install libxkbcommon libX11 mesa-libs vulkan-loader alsa-lib`) |

**macOS:** the app is not notarized (it is ad-hoc signed), so the first
time you open it macOS refuses. Right-click (or Control-click) ToonCraft in Applications, choose
**Open**, then **Open** again in the dialog; after that it opens normally. On macOS versions that
show no Open button there, open System Settings ▸ Privacy & Security and click **Open Anyway** next
to the message about ToonCraft.

## What it does

The [user guide](docs/guide.md) explains each of these by task.

- **Look like the suite:** ToonCraft shares the ArtCraft apps' theme, dock and controls. It is
  `craft.artcraft` in dark by default, and Preferences ▸ Appearance switches to any suite theme,
  light mode or high contrast.
- **Draw:** pencil, ink pen, airbrush, chalk, watercolour, smudge and eraser with pen pressure and
  tilt, a brush editor with response curves, grain, wet mixing, dual tips and thick paint;
  smoothing and a steady-line stabilizer; rulers, perspective and symmetry; selections, mesh warp,
  liquify and 16-bit drawings.
- **Time it:** an exposure sheet with keys, holds and blanks (across the page or down it), drag to
  hold, re-time on 1s to 4s, copy and paste, reverse and cycles; onion skin and a light table; key,
  breakdown and inbetween marks with spacing charts; generated inbetweens between vector keys; a
  graph editor for keyed values.
- **Structure it:** several shots in one project, a shot nested as a layer of another, layer
  folders, masks, adjustment, reference and guide layers.
- **Rig it:** pegs with pivots and easing, inverse kinematics, bone, curve and envelope deformers,
  poses, master controllers, cut-out drawing swaps, a rig library, and rigs from and for 3D apps
  (glTF, GLB).
- **Film it:** keyed cameras with shake, several cameras with cuts, multiplane depth, a camera
  turned in 3D, depth of field, 3D reference figures and models, and side and 3D views of the scene.
- **Finish it:** paint bucket with gap closing, colour layers, colour management and soft proof;
  a per-layer effect stack and a compositing graph.
- **Bring things in:** rotoscope over video, track a point onto a peg, register scanned paper by its
  peg holes, capture frames from a camera.
- **Sound:** tracks and clips with fades and volume keys, voice recording from the microphone, and
  lip-sync from a sound or a typed line of dialogue.
- **Send it out:** MP4, H.265, AV1, MOV, ProRes 4444 with alpha, GIF, animated PNG and WebP, image
  and OpenEXR sequences, layered PSD / PSB and OpenRaster, XDTS exposure sheets, printed sheets as
  PDF, and a scene export (layers, camera, timing) for compositing apps; all built in, no external
  tools ([interop](docs/interop.md)).
- **Work together:** comments and drawn review notes on frames, check-out and check-in of shots in a
  shared folder, and an asset library shared between shots and artists.
- **Automate it:** Rhai scripts in the app, script buttons and sandboxed plugins, macros, a
  loopback control channel for other programs, and a headless command line.
- **Safe and yours:** journaled atomic saves, autosave with crash recovery, unlimited undo; open
  source, offline, no account, no watermark. Every control is named for screen readers and
  everything works from the keyboard.

Some features have limits in this version, stated in the guide: for example, exports take one shot
at a time, the compositing graph is edited as a node list rather than a drawn node canvas, and
lip-sync detection from sound has not yet been checked on recorded speech. The full record is
[docs/target-app-parity.md](docs/target-app-parity.md).

| Time workspace | Sheet workspace |
|---|---|
| ![The Time workspace: a tall timeline with the loop range on the ruler, and the Timing panel](docs/images/tooncraft-time.png) | ![The Sheet workspace: the exposure sheet down the right side, layers as columns](docs/images/tooncraft-sheet.png) |
| **Rigging:** a bone chain bends the drawing | **3D camera:** layers in depth, the camera turned |
| ![The Rigging tool with a bone chain fitted to the drawing and posed bent](docs/images/tooncraft-rig.png) | ![The camera turned in 3D over layers spread in depth, with the Space look](docs/images/tooncraft-camera-3d.png) |
| **Compositing graph** | **Graph editor** |
| ![The Composite workspace with the compositing graph built from the layers](docs/images/tooncraft-compositing.png) | ![The Curves panel with camera keys](docs/images/tooncraft-graph-editor.png) |
| **Right-click on a timeline cell** | **Onion skin settings** (right-click the onion toggle) |
| ![The cell menu: Swap Drawing, Hold For and Mark As, frame edits, cut, copy and paste, Go To](docs/images/tooncraft-cell-menu.png) | ![The onion popover: opacity per step from −5 to +5, before and after colours](docs/images/tooncraft-onion.png) |
| **A tool group's flyout** (hold or right-click a tool) | **Script workspace** |
| ![The draw tools' flyout with their keys, Reset Tool Settings and Shortcut…](docs/images/tooncraft-tool-flyout.png) | ![The Script workspace: the script editor, its log and the undo history](docs/images/tooncraft-script.png) |

## Build from source

Rust 1.95 or newer (through [rustup](https://rustup.rs)). On Linux, install the development
packages first (Debian and Ubuntu names):

```bash
sudo apt install libasound2-dev libxkbcommon-dev libwayland-dev libx11-dev libxrandr-dev libxi-dev libgl1-mesa-dev
cargo run --release -p tooncraft -- --demo
```

Set `CRAFT_FONTS_DIR` to the absolute path of a [craft-fonts](https://github.com/storytold/craft-fonts)
checkout to build with the interface fonts; without it the app uses egui's built-in fonts.
`cargo run -p tooncraft -- --help` lists the command-line options. `cargo xtask ci` runs every
check (fmt, clippy, tests, layering, assets, progress, parity, strings, licences); see
[CONTRIBUTING.md](CONTRIBUTING.md).

## Agents and CLI

```bash
cargo run -p tooncraft-cli -- demo shot.toon
cargo run -p tooncraft-cli -- run shot.toon commands.jsonl
cargo run -p tooncraft-cli -- run-script shot.toon examples/scripts/number_layers.rhai
cargo run -p tooncraft-cli -- export shot.toon --mp4 shot.mp4
cargo run -p tooncraft-cli -- control shot.info      # drive an open window (tooncraft --control auto)
```

Every action is an engine command ([docs/control-protocol.md](docs/control-protocol.md),
[docs/scripting.md](docs/scripting.md)).

## Documentation

- [User guide](docs/guide.md): how to use ToonCraft, task by task
- [Scripting](docs/scripting.md) · [Commands and the control channel](docs/control-protocol.md) ·
  [Check-out and check-in](docs/checkout.md) · [Scene export](docs/scene-export.md) ·
  [Working with other apps](docs/interop.md) · [File format](docs/file-format.md) ·
  [Brush files](docs/toonbrush-format.md)
- [ROADMAP.md](ROADMAP.md) · [docs/roadmap.md](docs/roadmap.md) · [docs/gaps.md](docs/gaps.md) ·
  [docs/target-app-parity.md](docs/target-app-parity.md) · [docs/performance.md](docs/performance.md) ·
  [docs/architecture.md](docs/architecture.md)

## License and credits

MIT OR Apache-2.0 ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)); see
[NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md). ToonCraft is a clean-room project and is not
affiliated with any other animation software vendor.
