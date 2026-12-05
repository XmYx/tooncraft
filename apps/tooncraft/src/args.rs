//! Command-line arguments.

use std::path::PathBuf;

pub const USAGE: &str = "Usage: tooncraft [OPTIONS] [FILE.toon]

Options:
  --demo                     open the built-in demo shot
  --frame <N>                start on frame N (1-based)
  --screenshot <PNG>         render the window once to PNG and quit
  --panel <NAME>             bring a panel to the front (timeline, layers, brush, colour, onion, camera,
                             pegs, library, effects, sound, lipsync, timing, history, drawings,
                             curves, palette, view2, navigator, tool-properties, script, review, assets,
                             compositing)
  --open <NAME>              open a window: preferences, export, shortcuts, find, new-shot, canvas-size,
                             start, scene, colour-picker, colour, camera, scans, reference, icons, radial,
                             import-video,
                             pen, print-frames, script-tools
  --second-view <LOOK>       show the second view in a look: shot, drawing, camera, side, space
  --layout <NAME>            start in a layout: drawing, timing, ink-paint, sheet, scripting, compositing
  --vertical                 show the exposure sheet down the page
  --control <PORT|auto>      let other programs control this window over 127.0.0.1 (docs/control-protocol.md)
  --tool <NAME>              start with a tool (pencil, ink, fill, gradient, select, shape …)
  --bench-playback <SECONDS> play the shot for SECONDS, print frame timing and quit
  --bench-latency <SECONDS>  draw a stroke for SECONDS, one sample a frame, print the time from each
                             sample to the GPU finishing the frame that shows it, and quit
  --select <A..B>            start with frames A to B (1-based) of the top layer selected
  --loop <A..B>              start with the loop range on frames A to B (1-based)
  --review                   comments with a reply and review notes on the current frame, the Review panel raised
  --poses                    a peg rig with two saved poses and a controller between them, the Pegs panel raised
  --record-motion            hang the layer from a peg, pick the Transform tool and arm record motion
  --ik                       an arm of three pegs, the layer on the hand, Transform with IK on
  --rig                      a bone chain fitted to the drawing and posed bent, the Rigging tool
  --cameras                  a second, closer camera cut in halfway, the Camera panel raised
  --camera-curves            camera keys in the Curves panel (the graph editor)
  --light-table              pin frame 1 of the top layer to the light table and show it
  --camera-path              key a camera move and pick the Transform tool (the camera path)
  --shift-trace              as --light-table, with the pin shifted and turned (shift and trace)
  --rulers                   start with a straight ruler and two-point perspective rulers on
  --vector-lines             show View ▸ Vector Lines (the centre lines of vector drawings)
  --figure                   add a posed figure layer (a 3D reference)
  --camera-3d                spread the layers in depth, turn the camera in 3D, focus near
  --soft-proof               soft proofing on the canvas with the gamut warning (View ▸ Soft Proof)
  --dual-tip                 give the chalk a dual tip and open the brush editor's Dual tip section
  --impasto                  give the ink thick paint, draw three strokes with it and open its section
  --thumbnails               start with drawing thumbnails in the timeline
  --light                    light mode
  --theme ID                 suite theme for this run (craft.artcraft, craft.graphite, ...)
  --high-contrast            high contrast for this run
  --fx <IDS>                 add effects to the current layer (comma-separated ids such as lens_flare,
                             drawn_mask, displace; see Effects ▸ Add effect)
  --comp <IDS>               build the compositing graph from the layers, then put these nodes before
                             its output and view the last (comma-separated catalogue ids such as
                             effect:glow, transform, mask-luma; see Compositing ▸ Add node)
  --context-menu <TARGET>    open a right-click menu (for screenshots): canvas, selection, cell, ruler,
                             layer, tool, tab, swatch, brush, library, onion, view (the canvas header's
                             View Options)
  -h, --help                 print this help
  -V, --version              print the version
";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cli {
    pub demo: bool,
    pub frame: Option<u32>,
    pub screenshot: Option<PathBuf>,
    pub panel: Option<String>,
    /// The second view's look at start (`--second-view side`), with the panel in front.
    pub second_view: Option<String>,
    pub bench_playback: Option<f64>,
    /// `--bench-latency`: seconds, when it began, samples fed.
    pub bench_latency: Option<(f64, Option<std::time::Instant>, u64)>,
    pub light: bool,
    /// The suite theme for this run (`--theme`), over the preferences.
    pub theme: Option<String>,
    pub high_contrast: bool,
    pub light_table: bool,
    pub ik: bool,
    pub rig: bool,
    pub camera_curves: bool,
    pub cameras: bool,
    pub poses: bool,
    pub review: bool,
    pub record_motion: bool,
    pub camera_path: bool,
    pub shift_trace: bool,
    pub select: Option<(u32, u32)>,
    pub thumbnails: bool,
    pub file: Option<PathBuf>,
    /// A window to open at start (for screenshots of dialogs).
    pub open: Option<String>,
    pub layout: Option<String>,
    pub vertical: bool,
    pub tool: Option<String>,
    pub rulers: bool,
    pub vector_lines: bool,
    /// Spread the layers in depth and key a turned camera (screenshots of the 3D camera).
    pub camera_3d: bool,
    /// Add a posed figure layer at start (screenshots of 3D references).
    pub figure: bool,
    pub soft_proof: bool,
    pub dual_tip: bool,
    pub impasto: bool,
    /// Effect ids added to the current layer at launch (screenshots).
    pub fx: Vec<String>,
    /// Compositing nodes chained before the output at launch (screenshots); empty: no graph.
    pub comp: Option<Vec<String>>,
    /// A right-click menu to open at start (for screenshots of the menus).
    pub context_menu: Option<String>,
    /// The loop (in and out) range, 0-based, for screenshots of the ruler.
    pub loop_range: Option<(u32, u32)>,
    /// `--control <PORT|auto>`: let other programs control this window (0: the usual port).
    pub control: Option<u16>,
}

/// The windows `--open` knows.
pub const OPEN_NAMES: [&str; 19] = [
    "preferences",
    "export",
    "shortcuts",
    "find",
    "new-shot",
    "canvas-size",
    "start",
    "scene",
    "colour-picker",
    "camera",
    "scans",
    "colour",
    "reference",
    "icons",
    "radial",
    "import-video",
    "pen",
    "print-frames",
    "script-tools",
];
/// The right-click menus `--context-menu` knows.
pub const CONTEXT_MENU_NAMES: [&str; 12] = ["canvas", "selection", "cell", "ruler", "layer", "tool", "tab", "swatch", "brush", "library", "onion", "view"];
/// The layouts `--layout` knows.
pub const LAYOUT_NAMES: [&str; 6] = ["drawing", "timing", "ink-paint", "sheet", "scripting", "compositing"];

#[derive(Debug, PartialEq)]
pub enum Launch {
    /// Boxed: the options are large next to the text of `Print`.
    Run(Box<Cli>),
    Print(String),
}

/// `ToonCraft <version>`, plus the commit and date `packaging/common.sh` exports for release builds.
pub fn version() -> String {
    let mut v = format!("ToonCraft {}", env!("CARGO_PKG_VERSION"));
    if let Some(sha) = option_env!("TOONCRAFT_BUILD_SHA").filter(|s| !s.is_empty()) {
        v.push_str(&format!(" ({})", sha.get(..12).unwrap_or(sha)));
    }
    if let Some(date) = option_env!("TOONCRAFT_BUILD_DATE").filter(|s| !s.is_empty()) {
        v.push_str(&format!(" {date}"));
    }
    v.push('\n');
    v
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Launch, String> {
    let mut cli = Cli::default();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => return Ok(Launch::Print(USAGE.to_string())),
            "-V" | "--version" => return Ok(Launch::Print(version())),
            "--demo" => cli.demo = true,
            "--light" => cli.light = true,
            "--theme" => cli.theme = Some(it.next().ok_or("--theme needs a theme id")?.chars().take(64).collect()),
            "--high-contrast" => cli.high_contrast = true,
            "--light-table" => cli.light_table = true,
            "--ik" => cli.ik = true,
            "--rig" => cli.rig = true,
            "--camera-curves" => cli.camera_curves = true,
            "--cameras" => cli.cameras = true,
            "--poses" => cli.poses = true,
            "--review" => cli.review = true,
            "--record-motion" => cli.record_motion = true,
            "--camera-path" => cli.camera_path = true,
            "--shift-trace" => (cli.light_table, cli.shift_trace) = (true, true),
            "--rulers" => cli.rulers = true,
            "--vector-lines" => cli.vector_lines = true,
            "--camera-3d" => cli.camera_3d = true,
            "--figure" => cli.figure = true,
            "--soft-proof" => cli.soft_proof = true,
            "--dual-tip" => cli.dual_tip = true,
            "--impasto" => cli.impasto = true,
            "--thumbnails" => cli.thumbnails = true,
            "--select" => {
                let v = it.next().ok_or("--select needs A..B")?;
                let (a, b) = v.split_once("..").ok_or("--select needs A..B")?;
                let a: u32 = a.parse().map_err(|_| "--select: bad start")?;
                let b: u32 = b.parse().map_err(|_| "--select: bad end")?;
                cli.select = Some((a.max(1) - 1, b.max(1) - 1));
            }
            "--loop" => {
                let v = it.next().ok_or("--loop needs A..B")?;
                let (a, b) = v.split_once("..").ok_or("--loop needs A..B")?;
                let a: u32 = a.parse().map_err(|_| "--loop: bad start")?;
                let b: u32 = b.parse().map_err(|_| "--loop: bad end")?;
                cli.loop_range = Some((a.max(1) - 1, b.max(1) - 1));
            }
            "--frame" => {
                let v = it.next().ok_or("--frame needs a number")?;
                let n: u32 = v.parse().map_err(|_| format!("--frame: not a number: {v}"))?;
                cli.frame = Some(n.max(1) - 1);
            }
            "--screenshot" => cli.screenshot = Some(PathBuf::from(it.next().ok_or("--screenshot needs a file")?)),
            "--panel" => cli.panel = Some(it.next().ok_or("--panel needs a name")?),
            "--second-view" => {
                let v = it.next().ok_or("--second-view needs a look")?;
                if crate::views::Look::from_id(&v).is_none() {
                    return Err(format!("--second-view: unknown look {v} (shot, drawing, camera, side or space)"));
                }
                cli.second_view = Some(v);
            }
            "--open" => {
                let v = it.next().ok_or("--open needs a window name")?;
                if !OPEN_NAMES.contains(&v.as_str()) {
                    return Err(format!("--open: unknown window {v} (one of {})", OPEN_NAMES.join(", ")));
                }
                cli.open = Some(v);
            }
            "--layout" => {
                let v = it.next().ok_or("--layout needs a name")?;
                if !LAYOUT_NAMES.contains(&v.as_str()) {
                    return Err(format!("--layout: unknown layout {v} (one of {})", LAYOUT_NAMES.join(", ")));
                }
                cli.layout = Some(v);
            }
            "--vertical" => cli.vertical = true,
            "--control" => {
                let v = it.next().ok_or("--control needs a port or auto")?;
                cli.control = Some(if v == "auto" { 0 } else { v.parse().map_err(|_| format!("--control: {v} is not a port or auto"))? });
            }
            "--comp" => cli.comp = Some(it.next().ok_or("--comp needs node ids")?.split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect()),
            "--fx" => cli.fx.extend(it.next().ok_or("--fx needs effect ids")?.split(',').map(|v| v.trim().to_string()).filter(|v| !v.is_empty())),
            "--context-menu" => {
                let v = it.next().ok_or("--context-menu needs a target")?;
                if !CONTEXT_MENU_NAMES.contains(&v.as_str()) {
                    return Err(format!("--context-menu: unknown target {v} (one of {})", CONTEXT_MENU_NAMES.join(", ")));
                }
                cli.context_menu = Some(v);
            }
            "--tool" => cli.tool = Some(it.next().ok_or("--tool needs a name")?),
            "--bench-playback" => {
                let v = it.next().ok_or("--bench-playback needs seconds")?;
                let s: f64 = v.parse().map_err(|_| format!("--bench-playback: not a number: {v}"))?;
                cli.bench_playback = Some(s.clamp(1.0, 600.0));
            }
            "--bench-latency" => {
                let v = it.next().ok_or("--bench-latency needs seconds")?;
                let s: f64 = v.parse().map_err(|_| format!("--bench-latency: not a number: {v}"))?;
                cli.bench_latency = Some((s.clamp(1.0, 600.0), None, 0));
            }
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            _ => {
                if cli.file.is_some() {
                    return Err("only one file can be opened".into());
                }
                cli.file = Some(PathBuf::from(a));
            }
        }
    }
    Ok(Launch::Run(Box::new(cli)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        let s = |v: &[&str]| parse(v.iter().map(|s| s.to_string()));
        assert_eq!(s(&["--demo", "--frame", "3"]), Ok(Launch::Run(Box::new(Cli { demo: true, frame: Some(2), ..Default::default() }))));
        assert!(s(&["--nope"]).is_err());
        assert!(s(&["a.toon", "b.toon"]).is_err());
        assert!(matches!(s(&["--help"]), Ok(Launch::Print(_))));
        assert_eq!(
            s(&["--open", "preferences", "--layout", "sheet", "--vertical"]),
            Ok(Launch::Run(Box::new(Cli { open: Some("preferences".into()), layout: Some("sheet".into()), vertical: true, ..Default::default() })))
        );
        assert!(s(&["--open", "nope"]).is_err());
        assert_eq!(s(&["--bench-latency", "4"]), Ok(Launch::Run(Box::new(Cli { bench_latency: Some((4.0, None, 0)), ..Default::default() }))));
        assert!(s(&["--bench-latency", "x"]).is_err());
        assert_eq!(s(&["--loop", "3..9"]), Ok(Launch::Run(Box::new(Cli { loop_range: Some((2, 8)), ..Default::default() }))));
        assert!(s(&["--loop", "x"]).is_err());
        assert!(s(&["--layout", "nope"]).is_err());
        assert!(s(&["--open"]).is_err());
        assert_eq!(s(&["--context-menu", "cell"]), Ok(Launch::Run(Box::new(Cli { context_menu: Some("cell".into()), ..Default::default() }))));
        assert!(s(&["--context-menu", "nope"]).is_err());
        assert!(s(&["--context-menu"]).is_err());
        assert_eq!(
            s(&["--fx", "lens_flare, drawn_mask"]),
            Ok(Launch::Run(Box::new(Cli { fx: vec!["lens_flare".into(), "drawn_mask".into()], ..Default::default() })))
        );
        assert!(s(&["--fx"]).is_err());
        assert_eq!(
            s(&["--comp", "effect:glow, transform"]),
            Ok(Launch::Run(Box::new(Cli { comp: Some(vec!["effect:glow".into(), "transform".into()]), ..Default::default() })))
        );
        assert!(s(&["--comp"]).is_err());
    }
}
