//! Application state, menus, shortcuts, files, autosave and crash recovery.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use tooncraft_brush::{Brush, BrushKind, Sample};
use tooncraft_doc::Project;
use tooncraft_engine::playback::Playback;
use tooncraft_engine::{Command, Engine, FillReference};
use tooncraft_raster::fill::FillOptions;

use crate::args::Cli;
use crate::dock::{Pane, Workspace};
use crate::textures::TileTextures;
use crate::view::View;

/// Canvas tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Pencil,
    Ink,
    Airbrush,
    Chalk,
    Eraser,
    Watercolour,
    Smudge,
    Fill,
    Picker,
    Select,
    Shape,
    Gradient,
    /// Copy pixels from a point set with Alt+click.
    Clone,
    /// Reshape vector lines: move points, change widths.
    Contour,
    /// Lay deformers (bones, curves, envelopes) on drawings and pose them.
    Rig,
    /// Preview and generate the lines morphed between two vector keys.
    Morph,
    /// Push, twirl, pinch or bloat pixels.
    Liquify,
    Hand,
    /// Move, scale and turn the current layer's peg on the canvas.
    Transform,
    Text,
    /// Click to zoom the view in (Alt+click out), drag left and right to zoom smoothly.
    Zoom,
    /// Drag around the view's centre to turn the view (not the drawing).
    RotateView,
}

/// How the select tool draws a new selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
    Lasso,
    Rectangle,
    Ellipse,
    /// Click an area: pixels like the one clicked.
    Wand,
}

/// A transform being dragged: the selection before it and what kind of drag it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Xform {
    pub base: Vec<(f32, f32)>,
    /// The selection's other rings when the drag began.
    pub base_rings: Vec<Vec<(f32, f32)>>,
    pub kind: XformKind,
    pub start: (f32, f32),
    pub applied: bool,
    /// The current numbers: (dx, dy, scale, angle).
    pub now: (f32, f32, f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XformKind {
    Move,
    Scale,
    Rotate,
}

impl Tool {
    pub const ALL: [Tool; 22] = [
        Tool::Pencil,
        Tool::Ink,
        Tool::Airbrush,
        Tool::Chalk,
        Tool::Eraser,
        Tool::Watercolour,
        Tool::Smudge,
        Tool::Fill,
        Tool::Picker,
        Tool::Select,
        Tool::Shape,
        Tool::Gradient,
        Tool::Clone,
        Tool::Contour,
        Tool::Rig,
        Tool::Morph,
        Tool::Liquify,
        Tool::Hand,
        Tool::Transform,
        Tool::Text,
        Tool::Zoom,
        Tool::RotateView,
    ];

    pub fn brush(self) -> Option<BrushKind> {
        Some(match self {
            Tool::Pencil => BrushKind::Pencil,
            Tool::Ink => BrushKind::Ink,
            Tool::Airbrush => BrushKind::Airbrush,
            Tool::Chalk => BrushKind::Chalk,
            Tool::Eraser => BrushKind::Eraser,
            Tool::Watercolour => BrushKind::Watercolour,
            Tool::Smudge => BrushKind::Smudge,
            _ => return None,
        })
    }

    pub fn label(self) -> String {
        match self {
            Tool::Pencil => tl!("Pencil"),
            Tool::Ink => tl!("Ink pen"),
            Tool::Airbrush => tl!("Airbrush"),
            Tool::Chalk => tl!("Chalk"),
            Tool::Eraser => tl!("Eraser"),
            Tool::Watercolour => tl!("Watercolour"),
            Tool::Smudge => tl!("Smudge"),
            Tool::Fill => tl!("Paint bucket"),
            Tool::Picker => tl!("Colour picker"),
            Tool::Select => tl!("Select"),
            Tool::Shape => tl!("Shapes"),
            Tool::Gradient => tl!("Gradient"),
            Tool::Clone => tl!("Clone stamp"),
            Tool::Contour => tl!("Contour"),
            Tool::Rig => tl!("Rigging"),
            Tool::Morph => tl!("Morph"),
            Tool::Liquify => tl!("Liquify"),
            Tool::Hand => tl!("Hand"),
            Tool::Transform => tl!("Transform layer"),
            Tool::Text => tl!("Text"),
            Tool::Zoom => tl!("Zoom view"),
            Tool::RotateView => tl!("Rotate view"),
        }
        .to_string()
    }

    /// Command id suffix (`tool.<id>`) in the shortcut catalog.
    pub fn id(self) -> &'static str {
        match self {
            Tool::Pencil => "pencil",
            Tool::Ink => "ink",
            Tool::Airbrush => "airbrush",
            Tool::Chalk => "chalk",
            Tool::Eraser => "eraser",
            Tool::Watercolour => "watercolour",
            Tool::Smudge => "smudge",
            Tool::Fill => "fill",
            Tool::Picker => "picker",
            Tool::Select => "select",
            Tool::Shape => "shape",
            Tool::Gradient => "gradient",
            Tool::Clone => "clone",
            Tool::Contour => "contour",
            Tool::Rig => "rig",
            Tool::Morph => "morph",
            Tool::Liquify => "liquify",
            Tool::Hand => "hand",
            Tool::Transform => "transform",
            Tool::Text => "text",
            Tool::Zoom => "zoom",
            Tool::RotateView => "rotate_view",
        }
    }
}

fn brush_index(k: BrushKind) -> usize {
    BrushKind::ALL.iter().position(|b| *b == k).unwrap_or(0)
}

/// Timing statistics shown in the status bar and printed by `--bench-playback`.
#[derive(Default)]
pub struct Stats {
    /// CPU time of the last UI frame, ms.
    pub frame_ms: f64,
    /// Last time from the first pen sample of a frame to its tiles being uploaded, ms.
    pub stroke_ms: f64,
    /// Animation frames shown in the last second of playback.
    pub playback_fps: f64,
    shown: Vec<f64>,
    last_shown: Option<u32>,
    pub frame_times: Vec<f64>,
    pub dropped: u64,
    /// Animation frames shown since playback started.
    pub shown_total: u64,
    /// Wall-clock time between UI frames during playback, ms.
    pub intervals: Vec<f64>,
    last_frame_at: Option<f64>,
}

/// A recovery copy found at start-up, offered to the user.
pub struct RecoveryOffer {
    pub path: PathBuf,
    pub when: String,
}

/// The "New shot" dialog's fields.
#[derive(Clone)]
pub struct NewShot {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: u32,
}

impl Default for NewShot {
    fn default() -> Self {
        Self { name: tl!("Shot").to_string(), width: 1920, height: 1080, fps: 24, frames: 48 }
    }
}

/// A pen moved by the keyboard (canvas focused): arrows move, Enter puts it down / lifts it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyboardPen {
    pub x: f32,
    pub y: f32,
    pub down: bool,
}

pub struct ToonApp {
    pub engine: Engine,
    pub path: Option<PathBuf>,
    pub frame: u32,
    pub layer: usize,
    pub tool: Tool,
    pub brushes: [Brush; BrushKind::ALL.len()],
    /// Straight RGBA drawing colour.
    pub color: [u8; 4],
    pub swatches: Vec<[u8; 3]>,
    /// The Colour panel's palette, harmony, wheel and recolour settings.
    pub colour: crate::colour_tools::State,
    /// Colours painted with, newest first.
    pub recent: Vec<[u8; 3]>,
    pub fill: FillOptions,
    pub fill_reference: FillReference,
    /// Pressure used for a mouse (no pen).
    pub mouse_pressure: f32,
    pub view: View,
    pub view_fitted: bool,
    /// The Second View panel's look and its own pan and zoom.
    pub view2: crate::views::SecondView,
    pub playback: Playback,
    pub clock: Instant,
    pub textures: TileTextures,
    pub workspace: Workspace,
    pub library: crate::brush_library::State,
    pub status: String,
    pub stats: Stats,
    pub keyboard_pen: Option<KeyboardPen>,
    pub stroke_start: Option<Instant>,
    /// The touch drawing the current stroke when the pen arrives as touches (Windows Ink): the
    /// stroke follows that touch's own events, not the pointer (which may be following a palm).
    pub ink_touch: Option<u64>,
    pub light_theme: bool,
    /// The suite theme, mode and contrast egui was last styled with (`sync_theme`).
    pub theme_applied: Option<(String, bool, bool)>,
    pub renaming: Option<(usize, String)>,
    /// What the open right-click menu acts on, and a rename typed from a menu.
    pub menus: crate::menu_commands::State,
    pub new_shot: Option<NewShot>,
    /// Preferences and their window.
    pub preferences: crate::preferences::State,
    /// Recent shots (File ▸ Open Recent, the start window).
    pub recent_files: crate::start_screen::Recent,
    /// The Script panel: the editor, its arguments and the log.
    pub script: crate::script_panel::State,
    /// The control channel, while other programs may control ToonCraft.
    pub control: Option<crate::control::Channel>,
    /// What the channel was last started for (`None`: off).
    pub control_wanted: Option<craft_control::auth::Listen>,
    /// `--control`: a port, or 0 for the usual one.
    pub control_port: Option<u16>,
    /// Tool scripts and plugins from the user's folders.
    pub plugins: crate::plugins_ui::State,
    pub start: crate::start_screen::Start,
    /// The Scene Settings window, while open.
    pub scene_form: Option<crate::scene_menus::SceneForm>,
    /// The Export dialog, and its last choices per shot.
    pub export_dialog: Option<crate::export_dialog::Dialog>,
    /// Paper and frames per page for the next printed sheet or frames.
    pub print: (tooncraft_interop::sheet_pdf::Paper, u32),
    pub export_memory: crate::export_dialog::Memory,
    /// Find Command.
    pub find: crate::command_search::State,
    /// Shot size and rate presets (built-in and the user's own).
    pub scene_presets: crate::scene_presets::State,
    /// The import options, after images were picked.
    pub import_dialog: Option<crate::import_dialog::Dialog>,
    /// File ▸ Import Video's window, while it is open.
    pub video_dialog: Option<crate::video_dialog::Dialog>,
    /// The canvas pixel under the pointer, for the status line.
    pub pointer: Option<(i64, i64)>,
    /// Frames chosen for flipping (in order of the shot, at most [`MAX_FLIP`]).
    pub flip: Vec<u32>,
    pub show_shortcuts: bool,
    pub show_about: bool,
    /// Help ▸ Icon Reference: every glyph, off and on.
    pub show_icons: bool,
    pub confirm_close: bool,
    /// New, Open or Open Recent waiting for an answer about unsaved changes.
    pub pending_replace: Option<crate::unsaved::Replace>,
    /// Move the keyboard focus to the question's Save button on its next frame.
    pub replace_focus: bool,
    close_confirmed: bool,
    pub recovery: Option<RecoveryOffer>,
    autosave_dir: Option<PathBuf>,
    autosave_busy: Arc<AtomicBool>,
    autosave_at: Instant,
    autosaved_changes: u64,
    screenshot: Option<PathBuf>,
    frames_until_shot: u32,
    shot_done: Arc<AtomicBool>,
    bench: Option<(f64, f64)>,
    bench_done: bool,
    /// End-to-end stroke latency (input to the GPU finishing the frame that shows it).
    pub latency: crate::latency::Latency,
    /// Waits on the GPU device so the latency callbacks run when its work is done.
    /// `Some(None)` once starting it failed (not tried again).
    latency_poller: Option<Option<crate::latency::Poller>>,
    /// `--bench-latency`: its length in seconds, when it began and the samples fed so far.
    bench_latency: Option<(f64, Option<Instant>, u64)>,
    pub canvas_focus_request: bool,
    /// Timeline scroll offset (frames, layers).
    pub timeline_scroll: egui::Vec2,
    /// Timeline zoom, timecode switch and the marker note being typed.
    pub tl: crate::timeline_extras::State,
    /// The Compositing panel's viewer.
    pub comp_ui: crate::comp_panel::CompUi,
    /// The other corner of the exposure-sheet selection (layer, frame); the current cell is the
    /// first corner. `None`: just the current cell.
    pub sel_anchor: Option<(usize, u32)>,
    /// Copied cells, one row per layer (bottom first).
    pub cell_clipboard: Option<Vec<Vec<tooncraft_doc::Cell>>>,
    pub tablet: crate::tablet::Tablet,
    /// Touch gestures (two-finger tap undoes, three-finger tap redoes) and palm rejection.
    pub touch: tooncraft_engine::touch::Touch,
    /// The canvas selection (canvas pixels), on the current drawing.
    pub selection: Option<Vec<(f32, f32)>>,
    pub select_mode: SelectMode,
    /// Points of a selection being drawn.
    pub selecting: Vec<(f32, f32)>,
    pub xform: Option<Xform>,
    /// Several rings, combine modes, wand, grow, skew, distort, resampling.
    pub sel: crate::selection_tools::State,
    /// Copied pixels: straight RGBA, size, and where they came from.
    pub pixel_clipboard: Option<(Vec<u8>, u32, u32, (f32, f32))>,
    pub sound: crate::sound::Sound,
    /// Voice takes from the microphone.
    pub mic: crate::mic::Mic,
    pub keys: crate::keys::Keys,
    /// Show the camera frame on the canvas.
    pub show_camera: bool,
    /// A camera key being dragged on the canvas (see `camera_path`).
    pub camera_drag: Option<crate::camera_path::CameraDrag>,
    /// The camera the Camera panel and the camera path edit (0: the main camera).
    pub camera_edit: usize,
    pub peg_ui: crate::pegs::PegUi,
    /// The rig library folder and its templates (Pegs panel).
    pub rigs: crate::rig_library::RigLibrary,
    /// Bend failures already reported (see `Project::bend_failures`).
    pub bend_failures_seen: u64,
    pub transform_ui: crate::peg_transform::TransformUi,
    /// Record motion: armed, and the take in progress.
    pub recorder: crate::motion_record::Recorder,
    pub curve_ui: crate::curves::CurveUi,
    pub layer_ui: crate::layer_tree::LayerUi,
    pub timing_ui: crate::timing_panel::TimingUi,
    pub canvas_ui: crate::canvas_tools::CanvasUi,
    /// The built-in workspaces and their kept edits.
    pub workspaces: crate::workspaces::Workspaces,
    /// The tool rail's own state (the transform-selection variant).
    pub rail: crate::tool_rail::State,
    pub shape: tooncraft_engine::shapes::ShapeKind,
    /// A shape being dragged: (from, to) in canvas pixels.
    pub shape_drag: Option<((f32, f32), (f32, f32))>,
    /// Shape modes, lasso fill, gradient, symmetry, hold to straighten, grid snapping.
    pub aids: crate::draw_aids::DrawAids,
    /// The Camera Capture window and its live source.
    pub camera: crate::camera_capture::CameraUi,
    /// The open shot's check-out (see [`crate::checkout`]).
    pub checkout: crate::checkout::Checkout,
    /// The Clean Up Scans window.
    pub scan_ui: crate::scan_ui::ScanUi,
    /// The review pen and the Review panel's state.
    pub review: crate::review_ui::ReviewUi,
    /// The Asset Library panel's state.
    pub assets: crate::asset_library::Assets,
    /// Colour management on the canvas: the display profile, soft proofing.
    pub colour_view: crate::colour_manage::ColourView,
    /// Paint-bucket clicks fill the point in every drawing of the layer.
    pub fill_every_frame: bool,
    /// Bigger timeline cells with drawing thumbnails.
    pub thumbnails: bool,
    pub thumbs: std::collections::HashMap<tooncraft_doc::DrawingId, (u64, egui::TextureHandle)>,
    /// CPU composite used while a layer with a blend mode is visible: (key, surface).
    pub blend_cache: crate::frame_cache::FrameCache,
    last_frame: u32,
    /// Where the last stroke ended (canvas pixels), for Shift+click straight lines.
    pub last_stroke_end: Option<(f32, f32)>,
}

/// Where recovery copies go: `TOONCRAFT_AUTOSAVE_DIR`, else the platform's per-user state folder.
pub fn autosave_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("TOONCRAFT_AUTOSAVE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let home = |v: &str| std::env::var_os(v).filter(|d| !d.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "windows") {
        home("LOCALAPPDATA").map(|d| d.join("ToonCraft").join("Autosave"))
    } else if cfg!(target_os = "macos") {
        home("HOME").map(|d| d.join("Library/Application Support/ToonCraft/Autosave"))
    } else {
        home("XDG_STATE_HOME").or_else(|| home("HOME").map(|h| h.join(".local/state"))).map(|d| d.join("tooncraft/autosave"))
    }
}

impl ToonApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cli: Cli) -> Self {
        if let Err(e) = crate::framework::install(&cc.egui_ctx) {
            log::warn!("{e}");
        }
        #[allow(unused_mut)]
        let mut app = Self::with_context(&cc.egui_ctx, cli);
        #[cfg(target_os = "windows")]
        if app.preferences.prefs.wintab {
            app.tablet.start_wintab(cc);
        }
        app
    }

    /// Build the app on a context (also used by the UI tests).
    pub fn with_context(ctx: &egui::Context, cli: Cli) -> Self {
        crate::i18n::set_language(None);
        crate::framework::install_headless(ctx);
        crate::i18n::install_fonts(ctx);
        crate::theme::apply(ctx, cli.light);
        let mut status = String::new();
        let (engine, path) = if cli.demo {
            match tooncraft_engine::demo::demo(1280, 720) {
                Ok(e) => (e, None),
                Err(e) => {
                    status = e.to_string();
                    (Engine::new(blank_project()), None)
                }
            }
        } else if let Some(p) = &cli.file {
            match open_checked(p) {
                Ok(e) => (e, Some(p.clone())),
                Err(e) => {
                    status = e;
                    (Engine::new(blank_project()), None)
                }
            }
        } else {
            (Engine::new(blank_project()), None)
        };
        let brushes = BrushKind::ALL.map(Brush::preset);
        let mut app = Self {
            frame: cli.frame.unwrap_or(0).min(engine.project.length().saturating_sub(1)),
            layer: engine.project.layers.len().saturating_sub(1),
            engine,
            path,
            tool: Tool::Pencil,
            brushes,
            color: [28, 26, 40, 255],
            recent: Vec::new(),
            colour: crate::colour_tools::State::new(),
            swatches: vec![
                [28, 26, 40],
                [90, 86, 110],
                [246, 243, 236],
                [232, 92, 70],
                [242, 168, 60],
                [246, 214, 92],
                [96, 176, 104],
                [64, 148, 200],
                [52, 84, 168],
                [142, 92, 176],
                [214, 128, 160],
                [140, 104, 76],
            ],
            fill: FillOptions::default(),
            fill_reference: FillReference::AllLayers,
            mouse_pressure: 0.75,
            view: View::default(),
            view_fitted: false,
            view2: Default::default(),
            playback: Playback::default(),
            clock: Instant::now(),
            textures: TileTextures::default(),
            workspace: Workspace::default(),
            library: crate::brush_library::State::new(crate::panels::preset_dir()),
            status,
            stats: Stats::default(),
            keyboard_pen: None,
            stroke_start: None,
            ink_touch: None,
            light_theme: cli.light,
            theme_applied: None,
            renaming: None,
            menus: Default::default(),
            new_shot: None,
            scene_form: None,
            preferences: crate::preferences::State::new(!cfg!(test) && cli.screenshot.is_none()),
            recent_files: crate::start_screen::Recent::new(
                !cfg!(test) && cli.screenshot.is_none() && cli.bench_playback.is_none() && cli.bench_latency.is_none(),
            ),
            start: Default::default(),
            export_dialog: None,
            print: (tooncraft_interop::sheet_pdf::Paper::A4, 4),
            export_memory: Default::default(),
            find: Default::default(),
            script: Default::default(),
            control: None,
            control_wanted: None,
            control_port: cli.control,
            // screenshots read the folders only from a settings folder given on purpose
            plugins: crate::plugins_ui::State::new(!cfg!(test) && (cli.screenshot.is_none() || std::env::var_os("TOONCRAFT_CONFIG_DIR").is_some())),
            import_dialog: None,
            video_dialog: None,
            scene_presets: crate::scene_presets::State::new(!cfg!(test) && cli.screenshot.is_none()),
            flip: Vec::new(),
            pointer: None,
            show_shortcuts: false,
            show_about: false,
            show_icons: false,
            confirm_close: false,
            pending_replace: None,
            replace_focus: false,
            close_confirmed: false,
            recovery: None,
            autosave_dir: if cli.screenshot.is_some() || cli.bench_playback.is_some() || cli.bench_latency.is_some() { None } else { autosave_dir() },
            autosave_busy: Arc::new(AtomicBool::new(false)),
            autosave_at: Instant::now(),
            autosaved_changes: 0,
            screenshot: cli.screenshot.clone(),
            frames_until_shot: 8,
            shot_done: Arc::new(AtomicBool::new(false)),
            bench: cli.bench_playback.map(|s| (s, 0.0)),
            bench_done: false,
            latency: Default::default(),
            latency_poller: None,
            bench_latency: cli.bench_latency,
            canvas_focus_request: false,
            timeline_scroll: egui::Vec2::ZERO,
            tl: Default::default(),
            comp_ui: Default::default(),
            sel_anchor: None,
            cell_clipboard: None,
            last_stroke_end: None,
            sound: crate::sound::Sound::default(),
            mic: crate::mic::Mic::default(),
            keys: crate::keys::Keys::new(!cfg!(test) && cli.screenshot.is_none()),
            show_camera: true,
            camera_drag: None,
            camera_edit: 0,
            peg_ui: Default::default(),
            rigs: Default::default(),
            bend_failures_seen: 0,
            transform_ui: Default::default(),
            recorder: Default::default(),
            curve_ui: Default::default(),
            layer_ui: Default::default(),
            timing_ui: Default::default(),
            canvas_ui: crate::canvas_tools::CanvasUi::new(!cfg!(test) && cli.screenshot.is_none()),
            workspaces: crate::workspaces::Workspaces::new(!cfg!(test) && cli.screenshot.is_none()),
            rail: crate::tool_rail::State::default(),
            shape: tooncraft_engine::shapes::ShapeKind::Line,
            shape_drag: None,
            aids: crate::draw_aids::DrawAids::default(),
            camera: Default::default(),
            checkout: crate::checkout::Checkout::default(),
            scan_ui: Default::default(),
            review: crate::review_ui::ReviewUi::default(),
            assets: crate::asset_library::Assets::default(),
            colour_view: Default::default(),
            fill_every_frame: false,
            thumbnails: false,
            thumbs: std::collections::HashMap::new(),
            blend_cache: Default::default(),
            selection: None,
            select_mode: SelectMode::Lasso,
            sel: crate::selection_tools::State::new(),
            selecting: Vec::new(),
            xform: None,
            pixel_clipboard: None,
            last_frame: 0,
            touch: Default::default(),
            tablet: if cfg!(test) { crate::tablet::Tablet::default() } else { crate::tablet::Tablet::start(ctx) },
        };
        if let Some(name) = &cli.panel {
            app.workspace.raise(Pane::from_name(name));
        }
        if let Some(look) = cli.second_view.as_deref().and_then(crate::views::Look::from_id) {
            app.view2.look = look;
            app.workspace.raise(Pane::SecondView);
        }
        crate::text_tool::register_fonts(&mut app);
        if let Some(t) = cli.tool.as_deref().and_then(|n| Tool::ALL.into_iter().find(|t| t.id() == n)) {
            app.tool = t;
        }
        match cli.open.as_deref() {
            Some("preferences") => app.preferences.open = true,
            Some("camera") => app.camera.open = true,
            Some("scans") => app.scan_ui.open = true,
            Some("colour") => app.colour_view.open = true,
            Some("pen") => {
                app.preferences.open = true;
                app.preferences.tab = crate::preferences::Tab::Pen;
            }
            Some("export") => crate::export_dialog::open(&mut app, "mp4"),
            Some("print-frames") => crate::export_dialog::open(&mut app, "frames-pdf"),
            Some("script-tools") => {
                app.workspace.raise(Pane::Script);
                app.plugins.open_at_start = true;
            }
            Some("shortcuts") => app.show_shortcuts = true,
            Some("find") => app.find.open = true,
            Some("new-shot") => app.new_shot = Some(app.new_shot_defaults()),
            Some("scene") => crate::scene_menus::open_settings(&mut app),
            Some("canvas-size") => app.canvas_ui.resize = Some((app.engine.project.width(), app.engine.project.height(), (1, 1))),
            Some("colour-picker") => app.colour.window = true,
            Some("reference") => app.colour.viewer.open = true,
            Some("icons") => app.show_icons = true,
            Some("import-video") => app.video_dialog = Some(crate::video_dialog::Dialog::new(None)),
            Some("radial") => crate::tool_palettes::open_radial(&mut app, ctx),
            _ => {}
        }
        if cli.demo && cli.screenshot.is_some() {
            app.engine.project.onion.before = 2;
            app.engine.project.onion.after = 2;
        }
        if let Some((a, b)) = cli.select {
            let last = app.engine.project.length().saturating_sub(1);
            app.sel_anchor = Some((app.layer, a.min(last)));
            app.frame = b.min(last);
        }
        if let Some((a, b)) = cli.loop_range {
            let len = app.engine.project.length();
            app.tl.range = crate::timeline_ruler::moved(Some((a, b)), crate::timeline_ruler::End::In, a.min(b) as i64, len);
        }
        crate::preferences::apply_live(&mut app);
        crate::preferences::apply_tool_defaults(&mut app);
        // `--light`, `--theme` and `--high-contrast` choose the look for this run
        app.light_theme |= cli.light;
        if let Some(t) = &cli.theme {
            app.preferences.prefs.theme = t.clone();
        }
        app.preferences.prefs.high_contrast |= cli.high_contrast;
        app.sync_theme(ctx);
        app.thumbnails = cli.thumbnails || app.preferences.prefs.thumbnails;
        // launch options win over the preferences
        if let Some(kind) = cli.layout.as_deref().and_then(crate::workspaces::Kind::from_name) {
            crate::workspaces::show_preset(&mut app, kind);
        } else if let Some(edit) = app.workspaces.edit(crate::workspaces::Kind::Draw).cloned() {
            // Draw as the user left it last time
            app.workspace.layout = edit.layout;
            app.tl.vertical = edit.vertical;
        }
        if cli.vertical {
            app.tl.vertical = true;
        }
        if cli.layout.is_some()
            && let Some(name) = &cli.panel
        {
            app.workspace.raise(Pane::from_name(name));
        }
        // a shot opened at launch: someone else's check-out makes it read-only
        crate::checkout::opened(&mut app);
        if cli.review {
            let f = app.frame;
            let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
            let ring: Vec<(f32, f32)> = (0..=40)
                .map(|i| {
                    let a = i as f32 / 40.0 * std::f32::consts::TAU;
                    (w * 0.5 + a.cos() * w * 0.12, h * 0.45 + a.sin() * h * 0.16)
                })
                .collect();
            app.run(Command::AddReviewNote { frame: f, points: ring, colour: [235, 40, 60, 255], width: 4.0 });
            app.run(Command::AddReviewNote { frame: f, points: vec![(w * 0.62, h * 0.3), (w * 0.75, h * 0.2)], colour: [235, 40, 60, 255], width: 4.0 });
            app.run(Command::AddComment {
                frame: f,
                author: tl!("Director").to_owned(),
                text: tl!("Hold the blink two frames longer, and open the eyes wider here.").to_owned(),
            });
            if let Some(id) = app.engine.project.review.comments.last().map(|c| c.id) {
                app.run(Command::ReplyToComment { id, author: tl!("Animator").to_owned(), text: tl!("Done in the next take.").to_owned() });
            }
            app.run(Command::AddComment { frame: f, author: tl!("Lead").to_owned(), text: tl!("The arc of the hand looks good.").to_owned() });
            app.workspace.raise(Pane::Review);
        }
        if cli.poses {
            let layer = app.layer;
            app.run(Command::AddPegForLayer { layer, name: tl!("Body").to_owned() });
            if let Some(body) = app.engine.project.pegs.last().map(|p| p.id) {
                app.run(Command::AddPeg { name: tl!("Head").to_owned(), parent: Some(body) });
                let key = |peg, x: f32, angle: f32| Command::SetPegKey {
                    peg,
                    frame: 0,
                    x,
                    y: 0.0,
                    angle,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    skew: 0.0,
                    ease: tooncraft_doc::Ease::Linear,
                };
                app.run(key(body, 0.0, 0.0));
                app.run(Command::SavePose { peg: body, frame: 0, name: tl!("Stand").to_owned() });
                app.run(key(body, 60.0, -12.0));
                app.run(Command::SavePose { peg: body, frame: 0, name: tl!("Lean").to_owned() });
                app.peg_ui.selected = Some(body);
                app.peg_ui.pose = Some(1);
                // a controller leaning from one pose to the other, half way on this frame
                app.run(Command::AddController { name: tl!("Lean").to_owned() });
                app.run(Command::SetControllerStop { index: 0, at: 0.0, pose: 0 });
                app.run(Command::SetControllerStop { index: 0, at: 1.0, pose: 1 });
                app.run(Command::SetControllerValue { index: 0, frame: app.frame, value: 0.5 });
                app.peg_ui.controller = Some(0);
            }
            app.workspace.raise(Pane::Pegs);
        }
        if cli.record_motion {
            let layer = app.layer;
            app.run(Command::AddPegForLayer { layer, name: tl!("Peg 1").to_owned() });
            app.tool = Tool::Transform;
            crate::motion_record::set_armed(&mut app, true);
        }
        if cli.ik {
            let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
            let mut parent = None;
            for (name, x) in [(tl!("Shoulder"), 0.3), (tl!("Elbow"), 0.45), (tl!("Hand"), 0.6)] {
                app.run(Command::AddPeg { name: name.to_owned(), parent });
                if let Some(id) = app.engine.project.pegs.last().map(|p| p.id) {
                    app.run(Command::SetPegPivot { peg: id, x: w * x, y: h * 0.4 });
                    parent = Some(id);
                }
            }
            if let Some(hand) = parent {
                let layer = app.layer;
                app.run(Command::SetLayerPeg { layer, peg: Some(hand) });
                if let Some(at) = tooncraft_doc::peg::pivot_on_canvas(&app.engine.project.pegs, hand, 0) {
                    let keys = tooncraft_doc::ik::solve(&app.engine.project.pegs, hand, 0, (at.0 - w * 0.05, at.1 + h * 0.2), 2);
                    let commands = keys.into_iter().map(|(peg, k)| crate::peg_transform::key_command(peg, k)).collect();
                    app.run(Command::Batch { label: "Move with IK".into(), commands });
                }
                app.peg_ui.selected = Some(hand);
            }
            app.tool = Tool::Transform;
            app.transform_ui.ik = true;
        }
        if cli.rig {
            app.tool = Tool::Rig;
            let kind = tooncraft_doc::deform::DeformKind::Bone;
            if let Some(points) = crate::rig_tool::fit_points(&app, kind) {
                let (layer, frame) = (app.layer, app.frame);
                let mut posed = points.clone();
                // the far half swings down by 40° about the middle joint
                if let (Some(&m), Some(e)) = (points.get(1), posed.get_mut(2)) {
                    let (s, c) = 40f32.to_radians().sin_cos();
                    let (dx, dy) = (e.0 - m.0, e.1 - m.1);
                    *e = (m.0 + dx * c - dy * s, m.1 + dx * s + dy * c);
                }
                app.run(Command::AddDeformer { layer, kind, points, name: Some(tl!("Arm").to_owned()), reach: None });
                app.run(Command::SetDeformerKey { layer, index: 0, frame, points: posed, ease: Default::default() });
                app.aids.rig.layer = Some(layer);
                app.aids.rig.chosen = Some(0);
                app.aids.rig.point = Some(2);
            }
        }
        if cli.cameras {
            let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
            let half = app.engine.project.length() / 2;
            app.run(Command::SetCameraKey { frame: 0, x: w * 0.5, y: h * 0.5, zoom: 1.0, angle: 0.0, camera: 0 });
            app.run(Command::AddCamera { name: tl!("Close").to_owned(), from: None });
            app.run(Command::SetCameraKey { frame: 0, x: w * 0.3, y: h * 0.6, zoom: 2.2, angle: 0.0, camera: 1 });
            app.run(Command::SetCameraCut { frame: half, camera: 1 });
            app.camera_edit = 1;
            if cli.frame.is_none() {
                app.frame = half;
            }
            app.workspace.raise(Pane::Camera);
        }
        if cli.camera_curves {
            let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
            let last = app.engine.project.length().saturating_sub(1);
            for (frame, x, zoom) in [(0, 0.4, 1.0), (last / 3, 0.55, 1.6), (last, 0.45, 1.2)] {
                app.run(Command::SetCameraKey { frame, x: w * x, y: h * 0.5, zoom, angle: 0.0, camera: 0 });
            }
            app.curve_ui.source = crate::curves::Source::Camera;
            app.workspace.raise(Pane::Curves);
        }
        if cli.light_table {
            let layer = app.layer;
            app.run(Command::TogglePin { layer, frame: 0 });
            app.run(Command::SetLightTable { enabled: Some(true), opacity: Some(0.3) });
            if cli.shift_trace {
                app.run(Command::ShiftPin { index: 0, x: 60, y: 24, turn: 120 });
                app.workspace.raise(Pane::Onion);
            }
        }
        if cli.camera_path {
            let (w, h) = (app.engine.project.width() as f32, app.engine.project.height() as f32);
            let last = app.engine.project.length().saturating_sub(1);
            app.run(Command::SetCameraKey { frame: 0, x: w * 0.35, y: h * 0.45, zoom: 1.6, angle: 0.0, camera: 0 });
            app.run(Command::SetCameraKey { frame: last / 2, x: w * 0.5, y: h * 0.35, zoom: 1.4, angle: 0.0, camera: 0 });
            app.run(Command::SetCameraKey { frame: last, x: w * 0.65, y: h * 0.55, zoom: 1.2, angle: -6.0, camera: 0 });
            app.tool = Tool::Transform;
        }
        if cli.camera_3d {
            // the bottom layer farthest back, each layer above it nearer; the camera turned a little
            // and focused on the nearest layer
            let n = app.engine.project.layers.len();
            for layer in 0..n {
                app.run(Command::SetLayerDepth { layer, depth: (n - 1 - layer) as f32 * 0.6 });
            }
            app.run(Command::SetCameraTurn { frame: 0, pan: 6.0, tilt: -4.0, fov: tooncraft_doc::camera::DEFAULT_FOV, camera: 0 });
            // depth of field on the top (nearest) layer: the layers behind it soften
            app.run(Command::SetCameraFocus { frame: 0, depth: 0.0, blur: 10.0, camera: 0 });
            app.workspace.raise(Pane::Camera);
        }
        if cli.figure {
            crate::model_ui::demo(&mut app);
        }
        app.aids.vector_lines = cli.vector_lines;
        crate::colour_manage::display_from_prefs(&mut app);
        if cli.soft_proof {
            crate::colour_manage::demo(&mut app);
        }
        if cli.dual_tip {
            crate::brush_editor::launch_dual(&mut app, ctx);
        }
        if cli.impasto {
            crate::brush_editor::launch_impasto(&mut app, ctx);
        }
        if cli.rulers {
            crate::rulers_ui::demo(&mut app);
        }
        if !cli.fx.is_empty() {
            crate::effects_panel::launch(&mut app, &cli.fx);
        }
        if let Some(ids) = &cli.comp {
            crate::comp_panel::launch(&mut app, ids);
        }
        if let Some(target) = cli.context_menu.as_deref() {
            crate::context_menus::prepare_launch(&mut app, target);
        }
        if let Some(p) = app.path.clone() {
            crate::start_screen::note(&mut app, &p);
        }
        if crate::start_screen::wanted_at_launch(&cli, app.preferences.prefs.start_screen) {
            crate::start_screen::show(&mut app);
        }
        app.offer_recovery();
        app
    }

    /// Autosave into `dir` and look there for a recovery copy, as at launch (UI tests).
    #[cfg(test)]
    pub fn with_autosave_dir(mut self, dir: PathBuf) -> Self {
        self.autosave_dir = Some(dir);
        self.offer_recovery();
        self
    }

    /// No autosave and no recovery offer (UI tests).
    #[cfg(test)]
    pub fn without_autosave(mut self) -> Self {
        self.autosave_dir = None;
        self.recovery = None;
        self
    }

    /// The New Shot dialog's starting values, from the preferences.
    pub fn new_shot_defaults(&self) -> NewShot {
        let p = &self.preferences.prefs;
        NewShot { width: p.width, height: p.height, fps: p.fps, frames: p.frames, ..NewShot::default() }
    }

    /// The New Shot form: name, size presets, width, height, frame rate and length.
    pub fn new_shot_fields(&mut self, ui: &mut egui::Ui, salt: &str, n: &mut NewShot) {
        egui::Grid::new(salt).num_columns(2).show(ui, |ui| {
            let l = ui.label(tl!("Name"));
            ui.text_edit_singleline(&mut n.name).labelled_by(l.id);
            ui.end_row();
            ui.label(tl!("Size"));
            ui.vertical(|ui| {
                crate::scene_presets::picker(&mut self.scene_presets, ui, salt, &mut n.width, &mut n.height, Some(&mut n.fps));
            });
            ui.end_row();
            let l = ui.label(tl!("Width"));
            ui.add(egui::DragValue::new(&mut n.width).range(1..=tooncraft_raster::MAX_SIDE)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tl!("Height"));
            ui.add(egui::DragValue::new(&mut n.height).range(1..=tooncraft_raster::MAX_SIDE)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tl!("Frames per second"));
            ui.add(egui::DragValue::new(&mut n.fps).range(tooncraft_doc::MIN_FPS..=tooncraft_doc::MAX_FPS)).labelled_by(l.id);
            ui.end_row();
            let l = ui.label(tl!("Frames"));
            ui.add(egui::DragValue::new(&mut n.frames).range(1..=tooncraft_doc::MAX_FRAMES)).labelled_by(l.id);
            ui.end_row();
        });
    }

    /// Replace the shot with a new one made from `n`; false (and a status message) when it is invalid.
    pub fn create_shot(&mut self, n: &NewShot) -> bool {
        match Project::new(&n.name, n.width, n.height, n.fps, n.frames) {
            Ok(p) => {
                self.replace_engine(Engine::new(p), None);
                crate::preferences::apply_to_new_shot(self);
                crate::preferences::apply_live(self);
                true
            }
            Err(e) => {
                self.status = e.to_string();
                false
            }
        }
    }

    pub fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    pub fn brush(&self) -> Brush {
        let kind = self.tool.brush().unwrap_or(BrushKind::Pencil);
        Brush { color: self.color, ..self.brushes[brush_index(kind)] }
    }

    pub fn brush_mut(&mut self, kind: BrushKind) -> &mut Brush {
        &mut self.brushes[brush_index(kind)]
    }

    pub fn set_status(&mut self, s: impl Into<String>) {
        self.status = s.into();
    }

    /// Say so when the last edit turned a vector drawing's lines into pixels.
    pub fn note_lines_to_pixels(&mut self) {
        if self.engine.take_lines_to_pixels() {
            self.set_status(tl!("This drawing's vector lines are pixels now (Undo brings the lines back)"));
        }
    }

    fn autosave_key(&self) -> String {
        // the project's name, not the edited shot's: switching shots keeps the same recovery copy
        tooncraft_format::autosave::key_for(self.path.as_deref(), self.engine.project.project_name())
    }

    fn offer_recovery(&mut self) {
        let Some(dir) = &self.autosave_dir else { return };
        let key = self.autosave_key();
        if let Some((path, when)) = tooncraft_format::autosave::find(dir, &key)
            && tooncraft_format::autosave::newer_than_document(when, self.path.as_deref())
        {
            let when: chrono::DateTime<chrono::Local> = when.into();
            self.recovery = Some(RecoveryOffer { path, when: when.format("%Y-%m-%d %H:%M").to_string() });
        }
    }

    /// Apply a command, reporting errors in the status bar. Returns success.
    pub fn run(&mut self, cmd: Command) -> bool {
        let painted = match &cmd {
            Command::Stroke { brush, .. } | Command::Shape { brush, .. } => Some(brush.color),
            Command::Fill { color, .. } | Command::FillAllFrames { color, .. } => Some(*color),
            _ => None,
        };
        match self.engine.apply(cmd) {
            Ok(()) => {
                if let Some(c) = painted {
                    crate::history_panel::note_colour(&mut self.recent, c);
                }
                self.note_lines_to_pixels();
                true
            }
            Err(e) => {
                self.set_status(e.to_string());
                false
            }
        }
    }

    pub fn clamp_selection(&mut self) {
        self.frame = self.frame.min(self.engine.project.length().saturating_sub(1));
        self.layer = self.layer.min(self.engine.project.layers.len().saturating_sub(1));
    }

    pub fn undo(&mut self) {
        let label = self.engine.undo_label().map(str::to_string);
        match self.engine.undo() {
            Ok(()) => self.set_status(tlf!("Undid {action}", action = label.unwrap_or_default())),
            Err(e) => self.set_status(e.to_string()),
        }
        self.clamp_selection();
    }

    pub fn redo(&mut self) {
        let label = self.engine.redo_label().map(str::to_string);
        match self.engine.redo() {
            Ok(()) => self.set_status(tlf!("Redid {action}", action = label.unwrap_or_default())),
            Err(e) => self.set_status(e.to_string()),
        }
        self.clamp_selection();
    }

    /// The selected block: (first layer, last layer, first frame, last frame).
    pub fn selection(&self) -> (usize, usize, u32, u32) {
        let (al, af) = self.sel_anchor.unwrap_or((self.layer, self.frame));
        (al.min(self.layer), al.max(self.layer), af.min(self.frame), af.max(self.frame))
    }

    pub fn has_range(&self) -> bool {
        self.sel_anchor.is_some_and(|a| a != (self.layer, self.frame))
    }

    pub fn copy_cells(&mut self) {
        let (l0, l1, f0, f1) = self.selection();
        let block: Vec<Vec<tooncraft_doc::Cell>> = (l0..=l1).filter_map(|l| self.engine.project.layers.get(l)).map(|l| l.copy_cells(f0, f1)).collect();
        let n = f1 - f0 + 1;
        self.cell_clipboard = Some(block);
        self.set_status(tlf!("Copied {frames} frames from {layers} layers", frames = n, layers = l1 - l0 + 1));
    }

    pub fn cut_cells(&mut self) {
        self.copy_cells();
        let (l0, l1, f0, f1) = self.selection();
        self.run(Command::ClearRange { layers: (l0..=l1).collect(), from: f0, to: f1, shift: false });
    }

    pub fn paste_cells(&mut self, insert: bool, duplicate: bool) {
        let Some(block) = self.cell_clipboard.clone() else {
            self.set_status(tl!("Nothing copied yet"));
            return;
        };
        let (l0, _, f0, _) = self.selection();
        let n = block.first().map(|r| r.len()).unwrap_or(0) as u32;
        if self.run(Command::PasteCells { layer: l0, frame: f0, block, insert, duplicate }) {
            self.sel_anchor = Some((l0, f0));
            self.layer = l0;
            self.frame = (f0 + n.saturating_sub(1)).min(self.engine.project.length().saturating_sub(1));
            self.set_status(tl!("Pasted"));
        }
    }

    pub fn delete_selection(&mut self, shift: bool) {
        let (l0, l1, f0, f1) = self.selection();
        self.run(Command::ClearRange { layers: (l0..=l1).collect(), from: f0, to: f1, shift });
        if shift {
            self.sel_anchor = None;
            self.frame = f0;
        }
    }

    /// Apply a transform to the selection (one undo step) and move the outline with it.
    pub fn transform_selection(&mut self, dx: f32, dy: f32, scale: (f32, f32), angle: f32) {
        let Some(poly) = self.selection.clone() else { return };
        let (layer, frame, rings, resample) = (self.layer, self.frame, crate::selection_tools::extra_rings(self), self.sel.resample);
        let cmd = Command::TransformSelection {
            layer,
            frame,
            polygon: poly.clone(),
            rings,
            dx,
            dy,
            scale_x: scale.0,
            scale_y: scale.1,
            angle,
            skew_x: 0.0,
            skew_y: 0.0,
            resample,
            feather: self.sel.feather,
        };
        if crate::selection_tools::run_transform(self, cmd, None) {
            let t = tooncraft_engine::select::affine(&poly, dx, dy, scale.0, scale.1, angle);
            crate::selection_tools::map_rings(self, |p| t.apply(p.0, p.1));
        }
    }

    pub fn delete_selected_pixels(&mut self) {
        if let Some(poly) = self.selection.clone() {
            let (layer, frame, rings) = (self.layer, self.frame, crate::selection_tools::extra_rings(self));
            self.run(Command::ClearSelection { layer, frame, polygon: poly, rings, feather: self.sel.feather });
        }
    }

    pub fn select_all(&mut self) {
        let (w, h) = (self.engine.project.width() as f32, self.engine.project.height() as f32);
        crate::selection_tools::set_rings(self, vec![vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]]);
        self.tool = Tool::Select;
    }

    pub fn copy_pixels(&mut self, cut: bool) {
        let Some(mask) = crate::selection_tools::soft_mask(self) else { return };
        let Some(s) = self.engine.project.drawing_at(self.layer, self.frame).and_then(|d| self.engine.project.drawing(d)) else { return };
        let img = tooncraft_raster::select::copy(s, &mask);
        self.pixel_clipboard = Some((img.to_straight(), img.width, img.height, (mask.x as f32, mask.y as f32)));
        if cut {
            self.delete_selected_pixels();
        }
        self.set_status(if cut { tl!("Cut") } else { tl!("Copied") });
    }

    pub fn paste_pixels(&mut self) {
        let Some((rgba, w, h, (x, y))) = self.pixel_clipboard.clone() else { return };
        let (layer, frame) = (self.layer, self.frame);
        if self.run(Command::PastePixels { layer, frame, x, y, width: w, height: h, rgba }) {
            let (w, h) = (w as f32, h as f32);
            crate::selection_tools::set_rings(self, vec![vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]]);
            self.tool = Tool::Select;
        }
    }

    pub fn save_new_version(&mut self) {
        match self.path.clone() {
            Some(p) => {
                let next = tooncraft_format::next_version_path(&p);
                self.save_to(&next);
            }
            None => {
                self.save_as();
            }
        }
    }

    /// A reference image: one picture under the drawing for the whole shot, locked and faded.
    pub fn import_reference(&mut self) {
        let Some(file) = rfd::FileDialog::new().add_filter(tl!("Images"), &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"]).pick_file() else {
            return;
        };
        self.add_reference(&file.to_string_lossy());
    }

    /// Add `path` as a reference layer at the bottom (see [`Self::import_reference`]).
    pub fn add_reference(&mut self, path: &str) -> bool {
        let hold = self.engine.project.length();
        if !self.run(Command::ImportImages { paths: vec![path.to_string()], frame: 0, hold, name: tl!("Reference").to_string(), options: Default::default() }) {
            return false;
        }
        let top = self.engine.project.layers.len().saturating_sub(1);
        let ok = self.run(Command::MoveLayer { from: top, to: 0 })
            && self.run(Command::SetLayer { layer: 0, visible: None, locked: Some(true), opacity: Some(0.5) });
        self.layer = 0;
        self.set_status(tl!("Reference image added under the drawing, locked"));
        ok
    }

    pub fn import_images(&mut self) {
        let Some(files) = rfd::FileDialog::new().add_filter(tl!("Images"), &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp", "gif"]).pick_files() else {
            return;
        };
        let paths: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
        // the options come next, then the import
        self.import_dialog = Some(crate::import_dialog::Dialog::new(paths));
    }

    pub fn go_to(&mut self, frame: i64) {
        let len = self.engine.project.length() as i64;
        self.frame = frame.rem_euclid(len.max(1)) as u32;
    }

    /// Show the next (or previous) of the layer's drawings in the current exposure, in the order
    /// they first appear; round and round. A blank frame has nothing to swap.
    pub fn swap_step(&mut self, forward: bool) {
        let (layer, frame) = (self.layer, self.frame);
        let Some(current) = self.engine.project.layers.get(layer).and_then(|l| l.drawing_at(frame)) else {
            self.set_status(tl!("No drawing here to swap"));
            return;
        };
        let all = crate::context_menus::layer_drawings(self, layer);
        let Some(i) = all.iter().position(|d| *d == current) else { return };
        if all.len() < 2 {
            self.set_status(tl!("The layer has no other drawing"));
            return;
        }
        let j = if forward { (i + 1) % all.len() } else { (i + all.len() - 1) % all.len() };
        let drawing = Some(all[j]);
        if self.run(Command::SwapDrawing { layer, frame, drawing }) {
            self.set_status(tlf!("Now showing drawing {id}", id = all[j].0));
        }
    }

    /// A cut-out swap from the keyboard: key the layer's next (or previous) drawing on this
    /// frame, held until the layer's next drawing (`swap_from_here`).
    pub fn swap_from_here(&mut self, forward: bool) {
        let (layer, frame) = (self.layer, self.frame);
        let all = crate::context_menus::layer_drawings(self, layer);
        if all.is_empty() {
            self.set_status(tl!("The layer has no drawing to swap in"));
            return;
        }
        let current = self.engine.project.layers.get(layer).and_then(|l| l.drawing_at(frame));
        let j = match current.and_then(|c| all.iter().position(|d| *d == c)) {
            Some(i) if forward => (i + 1) % all.len(),
            Some(i) => (i + all.len() - 1) % all.len(),
            None => 0,
        };
        let Some(&drawing) = all.get(j) else { return };
        if Some(drawing) == current {
            self.set_status(tl!("The layer has no other drawing"));
            return;
        }
        if self.run(Command::SwapFromHere { layer, frame, drawing }) {
            self.set_status(tlf!("Drawing {id} from frame {frame}", id = drawing.0, frame = frame + 1));
        }
    }

    /// Add the current frame to the flip set, or take it out.
    pub fn toggle_flip(&mut self) {
        let f = self.frame;
        if let Some(i) = self.flip.iter().position(|x| *x == f) {
            self.flip.remove(i);
            self.set_status(tlf!("Frame {n} taken out of the flip set", n = f + 1));
        } else if self.flip.len() < MAX_FLIP {
            self.flip.push(f);
            self.flip.sort_unstable();
            self.set_status(tlf!("Frame {n} added to the flip set ({count} frames)", n = f + 1, count = self.flip.len()));
        } else {
            self.set_status(tlf!("The flip set holds at most {n} frames", n = MAX_FLIP));
        }
    }

    /// Flip to the next (or previous) chosen frame, round and round; hold the key to roll.
    pub fn flip_step(&mut self, forward: bool) {
        let len = self.engine.project.length();
        self.flip.retain(|f| *f < len);
        if self.flip.is_empty() {
            self.set_status(tl!("Choose frames to flip first (Ctrl+Alt+Enter on each)"));
            return;
        }
        let f = self.frame;
        let next = if forward {
            self.flip.iter().copied().find(|x| *x > f).unwrap_or(self.flip[0])
        } else {
            self.flip.iter().rev().copied().find(|x| *x < f).unwrap_or(self.flip[self.flip.len() - 1])
        };
        self.playback.stop();
        self.frame = next;
    }

    /// Go to the next (or previous) drawing marked as a key on the current layer.
    pub fn step_key(&mut self, forward: bool) {
        let p = &self.engine.project;
        let Some(l) = p.layers.get(self.layer) else { return };
        let is_key = |f: u32| match l.cells.get(f as usize) {
            Some(tooncraft_doc::Cell::Key(d)) => p.marks.get(d) == Some(&tooncraft_doc::Mark::Key),
            _ => false,
        };
        let here = l.exposure_start(self.frame).unwrap_or(self.frame);
        let target = if forward { (self.frame + 1..p.length()).find(|f| is_key(*f)) } else { (0..here).rev().find(|f| is_key(*f)) };
        match target {
            Some(f) => {
                self.playback.stop();
                self.frame = f;
            }
            None => self.set_status(tl!("No other key drawing on this layer; mark keys from a cell's right-click menu")),
        }
    }

    /// Make the layer above (or below) in the list the current one.
    pub fn step_layer(&mut self, up: bool) {
        let rows = crate::layer_tree::rows(self);
        if let Some(i) = rows.iter().position(|&l| l == self.layer) {
            // rows run top layer first
            let j = if up { i.checked_sub(1) } else { (i + 1 < rows.len()).then_some(i + 1) };
            if let Some(l) = j.and_then(|j| rows.get(j)) {
                self.layer = *l;
            }
        }
    }

    /// Go to the start of the next (or previous) drawing on the current layer, past its holds.
    pub fn step_drawing(&mut self, forward: bool) {
        let Some(l) = self.engine.project.layers.get(self.layer) else { return };
        let here = l.exposure_start(self.frame);
        let len = self.engine.project.length();
        let target = if forward {
            (self.frame + 1..len).find(|f| matches!(l.cells.get(*f as usize), Some(tooncraft_doc::Cell::Key(_))))
        } else {
            here.filter(|s| *s < self.frame)
                .or_else(|| (0..here.unwrap_or(self.frame)).rev().find(|f| matches!(l.cells.get(*f as usize), Some(tooncraft_doc::Cell::Key(_)))))
        };
        match target {
            Some(f) => {
                self.playback.stop();
                self.frame = f;
            }
            None => self.set_status(if forward { tl!("No later drawing on this layer") } else { tl!("No earlier drawing on this layer") }),
        }
    }

    pub fn toggle_play(&mut self) {
        if self.playback.playing {
            self.playback.stop();
            self.sound.stop();
        } else {
            let (start, end) = crate::timeline_extras::play_span(self);
            crate::timeline_extras::play_range(self, self.frame, start, end);
        }
    }

    pub fn sound_offset(&self) -> i32 {
        // the mix starts at frame 0 (see `Sound::sync`)
        0
    }

    pub fn import_sound(&mut self) {
        let Some(f) = rfd::FileDialog::new().add_filter(tl!("Sound"), &["wav", "aif", "aiff", "mp3", "m4a", "aac", "flac", "ogg", "opus"]).pick_file() else {
            return;
        };
        // a new clip on the next free track (the first one when the shot has no sound)
        let track = self.engine.project.sounds.iter().map(|s| s.track + 1).max().unwrap_or(0);
        if self.run(Command::AddSound { path: f.to_string_lossy().into_owned(), offset: 0, track }) {
            self.set_status(tlf!("Sound {file} added", file = f.display()));
        }
    }

    // ----- files -----

    pub fn replace_engine(&mut self, engine: Engine, path: Option<PathBuf>) {
        self.engine = engine;
        self.recorder.forget();
        self.camera_drag = None;
        self.path = path;
        self.frame = 0;
        self.layer = self.engine.project.layers.len().saturating_sub(1);
        self.textures.clear();
        self.view_fitted = false;
        self.playback.stop();
        self.autosaved_changes = 0;
        crate::checkout::opened(self);
    }

    pub fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(p) => self.save_to(&p),
            None => self.save_as(),
        }
    }

    pub fn save_as(&mut self) -> bool {
        let name = format!("{}.{}", self.engine.project.name, tooncraft_format::EXTENSION);
        let Some(mut p) = rfd::FileDialog::new().add_filter(tl!("ToonCraft shot"), &[tooncraft_format::EXTENSION]).set_file_name(name).save_file() else {
            return false;
        };
        if p.extension().is_none() {
            p.set_extension(tooncraft_format::EXTENSION);
        }
        self.save_to(&p)
    }

    pub fn save_to(&mut self, p: &Path) -> bool {
        if !crate::checkout::may_save(self, p) {
            return false;
        }
        let old_key = self.autosave_key();
        let before = self.path.clone();
        match tooncraft_format::save(p, &self.engine.project) {
            Ok(r) => {
                self.engine.mark_saved();
                self.path = Some(p.to_path_buf());
                crate::start_screen::note(self, p);
                if let Some(dir) = &self.autosave_dir {
                    tooncraft_format::autosave::discard(dir, &old_key);
                    tooncraft_format::autosave::discard(dir, &self.autosave_key());
                }
                self.set_status(tlf!("Saved {file} ({size} KB)", file = p.display(), size = r.bytes / 1024));
                crate::checkout::saved(self, before.as_deref());
                true
            }
            Err(e) => {
                self.set_status(tlf!("Could not save: {error}", error = e));
                false
            }
        }
    }

    pub fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter(tl!("ToonCraft shot"), &[tooncraft_format::EXTENSION]).pick_file() {
            self.open(&p);
        }
    }

    /// Open a copy of the shot at `p` as a new shot that has not been saved anywhere yet.
    pub fn open_template(&mut self, p: &Path) {
        match open_checked(p) {
            Ok(e) => {
                self.replace_engine(e, None);
                self.set_status(tlf!("New shot from {file}", file = p.display()));
            }
            Err(e) => self.set_status(e),
        }
    }

    pub fn open(&mut self, p: &Path) {
        match open_checked(p) {
            Ok(e) => {
                self.replace_engine(e, Some(p.to_path_buf()));
                self.set_status(tlf!("Opened {file}", file = p.display()));
                crate::start_screen::note(self, p);
                self.offer_recovery();
            }
            Err(e) => self.set_status(e),
        }
    }

    /// Export as `kind` with `o` (range, size, paper, loop, digits): asks where, then writes.
    /// The words printed on sheets and frames, translated.
    fn print_labels() -> tooncraft_interop::sheet_pdf::Labels {
        tooncraft_interop::sheet_pdf::Labels { frame: tl!("Frame").to_string(), notes: tl!("Notes").to_string(), frames: tl!("frames").to_string() }
    }

    /// The face sheets and frames are printed in: the app's own.
    fn print_face(&self) -> Result<&tooncraft_engine::text::Face, String> {
        self.engine.fonts.get("Ubuntu Light").ok_or_else(|| tl!("No font to print with").to_string())
    }

    /// The exposure sheet as a PDF to print.
    pub fn sheet_pdf(&self, paper: tooncraft_interop::sheet_pdf::Paper) -> Result<Vec<u8>, String> {
        let face = self.print_face()?;
        tooncraft_interop::sheet_pdf::export(&self.engine.project, paper, face.data(), &Self::print_labels()).map_err(|e| e.to_string())
    }

    /// Frames `start..end` as a PDF to print, on the paper and as many to a page as last chosen.
    pub fn frames_pdf(&self, start: u32, end: u32) -> Result<Vec<u8>, String> {
        let face = self.print_face()?;
        let (paper, per_page) = self.print;
        tooncraft_interop::sheet_pdf::frames(&self.engine.project, paper, start, end, per_page, face.data(), &Self::print_labels()).map_err(|e| e.to_string())
    }

    pub fn export_with(&mut self, kind: &str, o: tooncraft_engine::export::ExportOptions) {
        use tooncraft_engine::export;
        let name = self.engine.project.name.clone();
        let result = match kind {
            "png" => rfd::FileDialog::new().set_title(tl!("Folder for the PNG frames")).pick_folder().map(|d| {
                export::png_sequence(&self.engine.project, &d, &name, o, |_| {})
                    .map(|f| tlf!("Exported {count} frames to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "mp4" => rfd::FileDialog::new()
                .add_filter("MP4", &["mp4"])
                .set_file_name(format!("{name}.mp4"))
                .save_file()
                .map(|f| export::mp4(&self.engine.project, &f, o, |_| {}).map(|_| tlf!("Exported {file}", file = f.display())).map_err(|e| e.to_string())),
            "mp4-hevc" | "mp4-av1" | "mov" => {
                use export::{Container, VideoCodec};
                let (codec, container, ext) = match kind {
                    "mp4-hevc" => (VideoCodec::Hevc, Container::Mp4, "mp4"),
                    "mp4-av1" => (VideoCodec::Av1, Container::Mp4, "mp4"),
                    _ => (VideoCodec::H264, Container::Mov, "mov"),
                };
                rfd::FileDialog::new().add_filter(ext.to_uppercase(), &[ext]).set_file_name(format!("{name}.{ext}")).save_file().map(|f| {
                    export::video(&self.engine.project, &f, o, codec, container, |_| {})
                        .map(|_| tlf!("Exported {file}", file = f.display()))
                        .map_err(|e| e.to_string())
                })
            }
            "apng" => rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name(format!("{name}.png"))
                .save_file()
                .map(|f| export::apng(&self.engine.project, &f, o, |_| {}).map(|_| tlf!("Exported {file}", file = f.display())).map_err(|e| e.to_string())),
            "webp" | "webp-lossy" => rfd::FileDialog::new().add_filter("WebP", &["webp"]).set_file_name(format!("{name}.webp")).save_file().map(|f| {
                let opt = export::WebpOptions { lossless: kind == "webp", quality: 80 };
                export::webp_animated(&self.engine.project, &f, o, opt, |_| {}).map(|_| tlf!("Exported {file}", file = f.display())).map_err(|e| e.to_string())
            }),
            "webp-frame" => {
                rfd::FileDialog::new().add_filter("WebP", &["webp"]).set_file_name(format!("{name}-{}.webp", self.frame + 1)).save_file().map(|f| {
                    export::webp_frame(&self.engine.project, self.frame, &f, export::WebpOptions::default(), o.paper)
                        .map(|_| tlf!("Exported {file}", file = f.display()))
                        .map_err(|e| e.to_string())
                })
            }
            "tga" => rfd::FileDialog::new().set_title(tl!("Folder for the TGA frames")).pick_folder().map(|d| {
                export::tga_sequence(&self.engine.project, &d, &name, o, |_| {})
                    .map(|f| tlf!("Exported {count} frames to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "otio" => rfd::FileDialog::new().add_filter("OpenTimelineIO", &["otio"]).set_file_name(format!("{name}.otio")).save_file().map(|f| {
                craft_atomic::atomic_write(&f, tooncraft_interop::otio::to_json(&self.engine.project).as_bytes())
                    .map(|_| tlf!("Exported {file}", file = f.display()))
                    .map_err(|e| e.to_string())
            }),
            "sheet-pdf" => rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{name} sheet.pdf")).save_file().map(|f| {
                self.sheet_pdf(self.print.0)
                    .and_then(|bytes| craft_atomic::atomic_write(&f, &bytes).map_err(|e| e.to_string()))
                    .map(|_| tlf!("Exported {file}", file = f.display()))
            }),
            "frames-pdf" => rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{name} frames.pdf")).save_file().map(|f| {
                self.frames_pdf(o.start, o.end)
                    .and_then(|bytes| craft_atomic::atomic_write(&f, &bytes).map_err(|e| e.to_string()))
                    .map(|_| tlf!("Exported {file}", file = f.display()))
            }),
            "jpeg" => rfd::FileDialog::new().set_title(tl!("Folder for the JPEG frames")).pick_folder().map(|d| {
                export::jpeg_sequence(&self.engine.project, &d, &name, o, 90, |_| {})
                    .map(|f| tlf!("Exported {count} frames to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "exr" => rfd::FileDialog::new().set_title(tl!("Folder for the OpenEXR frames")).pick_folder().map(|d| {
                export::exr_sequence(&self.engine.project, &d, &name, o, |_| {})
                    .map(|f| tlf!("Exported {count} frames to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "exr-layers" => rfd::FileDialog::new().set_title(tl!("Folder for the layered OpenEXR frames")).pick_folder().map(|d| {
                export::exr_layered_sequence(&self.engine.project, &d, &name, o, |_| {})
                    .map(|f| tlf!("Exported {count} frames to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "tiff" => rfd::FileDialog::new().set_title(tl!("Folder for the TIFF frames")).pick_folder().map(|d| {
                export::tiff_sequence(&self.engine.project, &d, &name, o, |_| {})
                    .map(|f| tlf!("Exported {count} frames to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "psd-frames" | "psb-frames" => {
                let ext = if kind == "psb-frames" { "psb" } else { "psd" };
                rfd::FileDialog::new().add_filter("PSD", &[ext]).set_file_name(format!("{name}.{ext}")).save_file().map(|f| {
                    tooncraft_interop::psd::export_frames(&self.engine.project, o.start, o.end, kind == "psb-frames")
                        .map_err(|e| e.to_string())
                        .and_then(|b| std::fs::write(&f, b).map_err(|e| e.to_string()))
                        .map(|_| tlf!("Exported {file}", file = f.display()))
                })
            }
            "prores4444" | "prores422" => rfd::FileDialog::new().add_filter("MOV", &["mov"]).set_file_name(format!("{name}.mov")).save_file().map(|f| {
                tooncraft_interop::prores::export_mov(&self.engine.project, &f, o.start, o.end, kind == "prores4444")
                    .map(|_| tlf!("Exported {file}", file = f.display()))
                    .map_err(|e| e.to_string())
            }),
            "layers" => rfd::FileDialog::new().set_title(tl!("Folder for the layer sequences")).pick_folder().map(|d| {
                tooncraft_interop::layer_sequences::export(&self.engine.project, &d, o.start, o.end, |_| {})
                    .map(|f| tlf!("Exported {count} files to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "scene" => rfd::FileDialog::new().set_title(tl!("Folder for the scene")).pick_folder().map(|d| {
                tooncraft_interop::scene::export(&self.engine.project, &d, o.start, o.end, |_| {})
                    .map(|f| tlf!("Exported the scene, {count} files, to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "levels" => rfd::FileDialog::new().set_title(tl!("Folder for the exposure sheet and drawings")).pick_folder().map(|d| {
                tooncraft_interop::levels::export(&self.engine.project, &d)
                    .map(|f| tlf!("Exported {count} files to {folder}", count = f.len(), folder = d.display()))
                    .map_err(|e| e.to_string())
            }),
            "psd" => rfd::FileDialog::new().add_filter("PSD", &["psd"]).set_file_name(format!("{name}-{}.psd", self.frame + 1)).save_file().map(|f| {
                tooncraft_interop::psd::export_frame(&self.engine.project, self.frame)
                    .map_err(|e| e.to_string())
                    .and_then(|b| std::fs::write(&f, b).map_err(|e| e.to_string()))
                    .map(|_| tlf!("Exported {file}", file = f.display()))
            }),
            "gif" => rfd::FileDialog::new()
                .add_filter("GIF", &["gif"])
                .set_file_name(format!("{name}.gif"))
                .save_file()
                .map(|f| export::gif(&self.engine.project, &f, o, |_| {}).map(|_| tlf!("Exported {file}", file = f.display())).map_err(|e| e.to_string())),
            _ => rfd::FileDialog::new().add_filter("OpenRaster", &["ora"]).set_file_name(format!("{name}-{}.ora", self.frame + 1)).save_file().map(|f| {
                export::ora_frame(&self.engine.project, self.frame, &f).map(|_| tlf!("Exported {file}", file = f.display())).map_err(|e| e.to_string())
            }),
        };
        match result {
            Some(Ok(s)) => self.set_status(s),
            Some(Err(e)) => self.set_status(tlf!("Export failed: {error}", error = e)),
            None => {}
        }
    }

    fn autosave_tick(&mut self) {
        let Some(dir) = self.autosave_dir.clone() else { return };
        if !self.engine.is_dirty() || self.engine.changes() == self.autosaved_changes || self.engine.is_stroking() {
            return;
        }
        if self.autosave_at.elapsed().as_secs() < self.preferences.prefs.autosave_seconds as u64 || self.autosave_busy.load(Ordering::SeqCst) {
            return;
        }
        // Copy-on-write snapshot: tiles are shared, so this is a pointer copy.
        let snapshot = self.engine.project.clone();
        let key = self.autosave_key();
        let busy = self.autosave_busy.clone();
        busy.store(true, Ordering::SeqCst);
        self.autosave_at = Instant::now();
        self.autosaved_changes = self.engine.changes();
        let spawned = std::thread::Builder::new().name("autosave".into()).spawn(move || {
            if let Err(e) = tooncraft_format::autosave::write(&dir, &key, &snapshot) {
                log::warn!("autosave failed: {e}");
            }
            busy.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() {
            self.autosave_busy.store(false, Ordering::SeqCst);
        }
    }

    // ----- per-frame -----

    /// Per-frame logic outside drawing: playback clock, autosave.
    pub fn tick(&mut self, ctx: &egui::Context) {
        crate::control::sync(self, ctx);
        crate::control::serve(self, ctx);
        // WinTab's queued pen packets (Windows, WinTab mode); nothing elsewhere
        let focused = ctx.input(|i| i.focused);
        self.tablet.poll(focused);
        // a deformer pose that cannot be bent shows its drawing straight: say so once per failure
        let bends = self.engine.project.bend_failures();
        if bends > self.bend_failures_seen {
            self.bend_failures_seen = bends;
            self.set_status(tl!("A deformer could not bend this drawing (its points are too far out): it is shown straight"));
        }
        // long shots: drawings far from the playhead go to the page file
        if !self.engine.is_stroking()
            && let Err(e) = self.engine.page(self.frame)
        {
            self.set_status(e.to_string());
        }
        if self.playback.playing {
            let now = self.now();
            if let Some(l) = self.stats.last_frame_at {
                self.stats.intervals.push((now - l) * 1000.0);
            }
            self.stats.last_frame_at = Some(now);
            let f = self.playback.frame(now, self.engine.project.fps());
            if self.stats.last_shown.is_some_and(|l| l != f) || self.stats.last_shown.is_none() {
                if let Some(l) = self.stats.last_shown {
                    let len = self.engine.project.length().max(1);
                    let step = (f + len - l) % len;
                    self.stats.dropped += step.saturating_sub(1) as u64;
                }
                self.stats.shown.push(now);
                self.stats.shown_total += 1;
                self.stats.last_shown = Some(f);
            }
            self.stats.shown.retain(|t| now - t <= 1.0);
            self.stats.playback_fps = self.stats.shown.len() as f64;
            self.frame = f;
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.playback.until_next(now, self.engine.project.fps())));
        } else {
            self.stats.last_shown = None;
        }
        crate::motion_record::tick(self, ctx);
        crate::camera_path::settle(self);
        self.autosave_tick();
        crate::checkout::tick(self);
        // Sound: decode when the soundtrack changed, follow playback, scrub on frame changes.
        crate::mic::tick(self, ctx);
        self.sound.sync(&self.engine.project);
        let (offset, fps) = (self.sound_offset(), self.engine.project.fps());
        if self.playback.playing {
            self.sound.follow(self.frame as f64, offset, fps);
        } else if self.frame != self.last_frame {
            self.sound.scrub(self.frame, offset, fps);
        }
        self.last_frame = self.frame;
        let now = self.now();
        if let Some((secs, started)) = &mut self.bench {
            if *started == 0.0 {
                *started = now;
                self.playback.play(now, 0, 0, self.engine.project.length());
                self.stats.dropped = 0;
                self.stats.shown_total = 0;
                self.stats.frame_times.clear();
                self.stats.intervals.clear();
            } else if now - *started > *secs && !self.bench_done {
                self.bench_done = true;
                let mut t = self.stats.frame_times.clone();
                t.sort_by(|a, b| a.total_cmp(b));
                let pct = |p: f64| t.get(((t.len().max(1) - 1) as f64 * p) as usize).copied().unwrap_or(0.0);
                let mean = t.iter().sum::<f64>() / t.len().max(1) as f64;
                println!(
                    "playback: {} UI frames in {:.1} s ({:.0} redraws/s); UI frame CPU time mean {:.2} ms, median {:.2} ms, 99th percentile {:.2} ms, max {:.2} ms; shot at {} fps, {} animation frames shown ({:.1} per second), {} dropped",
                    t.len(),
                    secs,
                    t.len() as f64 / *secs,
                    mean,
                    pct(0.5),
                    pct(0.99),
                    t.last().copied().unwrap_or(0.0),
                    self.engine.project.fps(),
                    self.stats.shown_total,
                    self.stats.shown_total as f64 / *secs,
                    self.stats.dropped
                );
                if !self.blend_cache.is_empty() {
                    println!(
                        "frame cache: {} frames rendered ahead by the worker, {} in the UI thread ({:.1} ms each), {} cached; turning frames into tiles {:.1} ms per frame",
                        self.blend_cache.rendered_ahead,
                        self.blend_cache.rendered_here,
                        self.blend_cache.render_ms / self.blend_cache.rendered_here.max(1) as f64,
                        self.blend_cache.len(),
                        self.blend_cache.tiles_ms / (self.blend_cache.rendered_here + self.blend_cache.rendered_ahead).max(1) as f64
                    );
                }
                let mut iv = self.stats.intervals.clone();
                iv.sort_by(|a, b| a.total_cmp(b));
                let ip = |p: f64| iv.get(((iv.len().max(1) - 1) as f64 * p) as usize).copied().unwrap_or(0.0);
                println!(
                    "redraw interval: median {:.1} ms, 99th percentile {:.1} ms, max {:.1} ms (gaps longer than one shot frame drop frames)",
                    ip(0.5),
                    ip(0.99),
                    iv.last().copied().unwrap_or(0.0)
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }

    /// `--bench-latency`: one stroke sample a frame along a circle on the current layer, timed
    /// like pen input, then the figures and quit.
    fn bench_latency_step(&mut self, ctx: &egui::Context) {
        let Some((secs, started, fed)) = self.bench_latency else { return };
        ctx.request_repaint();
        let now = Instant::now();
        let started = match started {
            Some(t) => t,
            None => {
                self.latency.clear();
                now
            }
        };
        if now.duration_since(started).as_secs_f64() > secs {
            if self.engine.is_stroking() {
                let _ = self.engine.end_stroke();
            }
            let s = self.latency.summary().unwrap_or_default();
            println!(
                "latency: {} stroke samples in {secs:.1} s, each from reaching the app to the GPU finishing the frame that shows it: mean {:.2} ms, median {:.2} ms, 99th percentile {:.2} ms",
                s.count, s.mean, s.median, s.p99
            );
            self.bench_latency = None;
            // the bench's strokes are not the user's work: quit without asking to save
            self.close_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let (w, h) = (self.engine.project.width() as f32, self.engine.project.height() as f32);
        let t = fed as f32 * 0.05;
        let sample = Sample {
            x: w * 0.5 + (t.cos() * 0.3 * w),
            y: h * 0.5 + (t.sin() * 0.3 * h),
            pressure: 0.6 + 0.3 * (t * 3.0).sin(),
            time: fed as f64 / 60.0,
            ..Sample::default()
        };
        // a new stroke every two seconds, so each stays an ordinary size
        if fed % 120 == 0 && self.engine.is_stroking() {
            let _ = self.engine.end_stroke();
        }
        if !self.engine.is_stroking() && self.engine.begin_stroke(self.layer, self.frame, self.brush()).is_err() {
            return;
        }
        self.latency.input(now);
        let _ = self.engine.stroke_to(sample);
        self.bench_latency = Some((secs, Some(started), fed + 1));
    }

    /// Styles egui from the suite theme, mode and contrast the user picked, when they changed.
    pub fn sync_theme(&mut self, ctx: &egui::Context) {
        let p = &self.preferences.prefs;
        let want = (p.theme.clone(), self.light_theme, p.high_contrast);
        if self.theme_applied.as_ref() != Some(&want) {
            crate::theme::set_theme(&want.0, want.2);
            crate::theme::apply(ctx, want.1);
            self.theme_applied = Some(want);
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let t0 = Instant::now();
        let ctx = ui.ctx().clone();
        self.sync_theme(&ctx);
        crate::colour_manage::update_look(self);
        self.textures.begin_frame();
        crate::framework::return_window_escape(&ctx);
        self.shortcuts(&ctx);
        crate::context_menus::frame(self, &ctx);
        egui::Panel::top("top-bar").exact_size(crate::top_bar::HEIGHT).show(ui, |ui| crate::top_bar::show(self, ui));
        egui::Panel::top("tool-options").min_size(crate::tool_options::HEIGHT).show(ui, |ui| crate::tool_options::show(self, ui));
        egui::Panel::bottom("status").show(ui, |ui| crate::status_strip::show(self, ui));
        egui::Panel::left("tools").exact_size(crate::tool_rail::WIDTH).resizable(false).show(ui, |ui| crate::tool_rail::show(self, ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| crate::dock::show(self, ui));
        self.dialogs(&ctx);
        self.textures.end_frame();
        self.screenshot_step(&ctx);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.stats.frame_ms = ms;
        if self.playback.playing {
            self.stats.frame_times.push(ms);
            if self.stats.frame_times.len() > 100_000 {
                self.stats.frame_times.drain(..50_000);
            }
        }
    }

    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(tl!("File"), |ui| {
                crate::menus::context(ui, self, &["file.new", "file.open"]);
                crate::start_screen::menu(self, ui);
                ui.separator();
                crate::menus::context(
                    ui,
                    self,
                    &["file.save", "file.save_as", "file.save_version", crate::menus::SEP, "file.import_images", "file.import_video", "camera.open"],
                );
                ui.menu_button(tl!("Import from Other Apps"), |ui| {
                    crate::menus::item(ui, self, "rig.import_3d");
                    if ui.button(tl!("Layers from PSD or OpenRaster…")).clicked()
                        && let Some(f) = rfd::FileDialog::new().add_filter(tl!("Layered images"), &["psd", "psb", "ora"]).pick_file()
                    {
                        let frame = self.frame;
                        if self.run(Command::ImportLayers { path: f.to_string_lossy().into_owned(), frame }) {
                            self.set_status(tlf!("Imported layers from {file}", file = f.display()));
                        }
                    }
                    if ui.button(tl!("Animated GIF…")).clicked()
                        && let Some(f) = rfd::FileDialog::new().add_filter("GIF", &["gif"]).pick_file()
                    {
                        let frame = self.frame;
                        self.run(Command::ImportGif { path: f.to_string_lossy().into_owned(), frame });
                    }
                    if ui.button(tl!("XDTS Exposure Sheet with Drawings…")).clicked()
                        && let Some(f) = rfd::FileDialog::new().add_filter("XDTS", &["xdts"]).pick_file()
                    {
                        self.run(Command::ImportSheet { path: f.to_string_lossy().into_owned() });
                    }
                    crate::pipeline::import_items(self, ui);
                });
                crate::menus::context(ui, self, &["file.import_sound", "file.remove_sound", "file.export"]);
                ui.menu_button(tl!("Export"), |ui| {
                    crate::menus::item(ui, self, "rig.export_3d");
                    if ui.button(tl!("Video (MP4, H.264)…")).clicked() {
                        crate::export_dialog::open(self, "mp4");
                    }
                    ui.menu_button(tl!("Video in Other Codecs"), |ui| {
                        for (kind, label) in [("mp4-hevc", tl!("MP4, H.265…")), ("mp4-av1", tl!("MP4, AV1…")), ("mov", tl!("QuickTime MOV, H.264…"))] {
                            if ui.button(label).clicked() {
                                crate::export_dialog::open(self, kind);
                            }
                        }
                    });
                    if ui.button(tl!("Animated PNG…")).clicked() {
                        crate::export_dialog::open(self, "apng");
                    }
                    if ui.button(tl!("Animated WebP…")).clicked() {
                        crate::export_dialog::open(self, "webp");
                    }
                    if ui.button(tl!("Animated WebP, Lossy…")).clicked() {
                        crate::export_dialog::open(self, "webp-lossy");
                    }
                    if ui.button(tl!("WebP Image, Current Frame…")).clicked() {
                        crate::export_dialog::open(self, "webp-frame");
                    }
                    ui.separator();
                    if ui.button(tl!("ProRes 4444 with Alpha (MOV)…")).clicked() {
                        crate::export_dialog::open(self, "prores4444");
                    }
                    if ui.button(tl!("ProRes 422 HQ (MOV)…")).clicked() {
                        crate::export_dialog::open(self, "prores422");
                    }
                    if ui.button(tl!("PNG Sequence per Layer…")).clicked() {
                        crate::export_dialog::open(self, "layers");
                    }
                    if ui.button(tl!("Scene for Compositing…")).clicked() {
                        crate::export_dialog::open(self, "scene");
                    }
                    if ui.button(tl!("Layered PSD, Current Frame…")).clicked() {
                        crate::export_dialog::open(self, "psd");
                    }
                    if ui.button(tl!("Layered PSD, All Frames…")).clicked() {
                        crate::export_dialog::open(self, "psd-frames");
                    }
                    if ui.button(tl!("Layered PSB, All Frames…")).clicked() {
                        crate::export_dialog::open(self, "psb-frames");
                    }
                    if ui.button(tl!("TGA Sequence…")).clicked() {
                        crate::export_dialog::open(self, "tga");
                    }
                    if ui
                        .button(tl!("Edit Decisions (OpenTimelineIO)…"))
                        .on_hover_text(tl!("A track per layer and a clip per exposure, for editing and pipeline tools"))
                        .clicked()
                    {
                        let o = tooncraft_engine::export::ExportOptions::whole(&self.engine.project);
                        self.export_with("otio", o);
                    }
                    if ui.button(tl!("Exposure Sheet to Print (PDF)…")).clicked() {
                        crate::export_dialog::open(self, "sheet-pdf");
                    }
                    if ui.button(tl!("Frames to Print (PDF)…")).clicked() {
                        crate::export_dialog::open(self, "frames-pdf");
                    }
                    if ui.button(tl!("JPEG Sequence…")).clicked() {
                        crate::export_dialog::open(self, "jpeg");
                    }
                    if ui.button(tl!("OpenEXR Sequence…")).clicked() {
                        crate::export_dialog::open(self, "exr");
                    }
                    if ui.button(tl!("Layered OpenEXR Sequence…")).clicked() {
                        crate::export_dialog::open(self, "exr-layers");
                    }
                    if ui.button(tl!("TIFF Sequence…")).clicked() {
                        crate::export_dialog::open(self, "tiff");
                    }
                    if ui.button(tl!("XDTS Exposure Sheet with Drawings…")).clicked() {
                        crate::export_dialog::open(self, "levels");
                    }
                    if ui.button(tl!("PNG Sequence…")).clicked() {
                        crate::export_dialog::open(self, "png");
                    }
                    if ui.button(tl!("Animated GIF…")).clicked() {
                        crate::export_dialog::open(self, "gif");
                    }
                    if ui.button(tl!("OpenRaster, Current Frame…")).clicked() {
                        crate::export_dialog::open(self, "ora");
                    }
                });
                ui.separator();
                crate::menus::item(ui, self, "file.quit");
            });
            ui.menu_button(tl!("Edit"), |ui| {
                crate::menus::context(
                    ui,
                    self,
                    &[
                        "edit.preferences",
                        crate::menus::SEP,
                        "edit.undo",
                        "edit.redo",
                        "edit.history",
                        crate::menus::SEP,
                        "edit.record_macro",
                        "edit.play_macro",
                        crate::menus::SEP,
                        "edit.cut",
                        "edit.copy",
                        "edit.paste",
                        crate::menus::SEP,
                        "edit.select_all",
                        "edit.deselect",
                        "select.invert",
                        "select.grow",
                        "select.shrink",
                    ],
                );
                ui.menu_button(tl!("Transform Selection"), |ui| {
                    crate::menus::context(
                        ui,
                        self,
                        &["select.flip_h", "select.flip_v", "select.rotate_cw", "select.rotate_ccw", "select.scale_half", "select.scale_double"],
                    );
                });
                crate::menus::context(ui, self, &["select.erase", crate::menus::SEP, "edit.clear_drawing", "edit.purge_unused"]);
            });
            ui.menu_button(tl!("Frame"), |ui| crate::timeline::frame_menu(self, ui));
            ui.menu_button(tl!("Layer"), |ui| crate::panels::layer_menu(self, ui));
            ui.menu_button(tl!("Drawing"), |ui| crate::scene_menus::drawing_menu(self, ui));
            ui.menu_button(tl!("Play"), |ui| crate::scene_menus::play_menu(self, ui));
            ui.menu_button(tl!("Scene"), |ui| crate::scene_menus::scene_menu(self, ui));
            ui.menu_button(tl!("View"), |ui| {
                crate::menus::context(
                    ui,
                    self,
                    &[
                        "view.zoom_in",
                        "view.zoom_out",
                        "view.fit",
                        "view.actual_size",
                        crate::menus::SEP,
                        "view.rotate_left",
                        "view.rotate_right",
                        "view.reset_rotation",
                        "view.mirror",
                        crate::menus::SEP,
                        "view.onion",
                        "view.light_table",
                        "view.vector_lines",
                        "view.soft_proof",
                        crate::menus::SEP,
                        "view.light_theme",
                    ],
                );
                crate::canvas_tools::view_menu(self, ui);
                crate::menus::item(ui, self, "view.reset_panels");
            });
            ui.menu_button(tl!("Window"), |ui| crate::dock::window_menu(self, ui));
            ui.menu_button(tl!("Help"), |ui| {
                crate::menus::context(ui, self, &["app.find_command", "help.shortcuts", "help.icons", "help.about"]);
            });
        });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        // commands picked in Find Command run through the registry, like their menu items
        for id in std::mem::take(&mut self.find.pending) {
            crate::command_search::run(self, ctx, &id);
        }
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let cmd_shift = |k| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, k);
        // Shift variants first: egui matches Ctrl+S logically, so it would also eat Ctrl+Shift+S.
        let save_version = ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::ALT, Key::S)));
        if save_version {
            crate::commands::try_run(self, ctx, "file.save_version");
        }
        let (save_as, save, open, redo, undo, new) = ctx.input_mut(|i| {
            let save_as = i.consume_shortcut(&cmd_shift(Key::S));
            let save = i.consume_shortcut(&cmd(Key::S));
            let open = i.consume_shortcut(&cmd(Key::O));
            let redo = i.consume_shortcut(&cmd_shift(Key::Z)) || i.consume_shortcut(&cmd(Key::Y));
            let undo = i.consume_shortcut(&cmd(Key::Z));
            (save_as, save, open, redo, undo, i.consume_shortcut(&cmd(Key::N)))
        });
        let run = |app: &mut Self, on: bool, id: &str| {
            if on {
                crate::commands::try_run(app, ctx, id);
            }
        };
        run(self, save_as, "file.save_as");
        run(self, save && !save_as, "file.save");
        run(self, open, "file.open");
        run(self, new, "file.new");
        run(self, undo, "edit.undo");
        run(self, redo, "edit.redo");
        let (zoom_in, zoom_out, fit, actual, rot_l, rot_r) = ctx.input_mut(|i| {
            (
                i.consume_shortcut(&cmd(Key::Equals)) || i.consume_shortcut(&cmd(Key::Plus)),
                i.consume_shortcut(&cmd(Key::Minus)),
                i.consume_shortcut(&cmd(Key::Num0)),
                i.consume_shortcut(&cmd(Key::Num1)),
                i.consume_shortcut(&cmd(Key::OpenBracket)),
                i.consume_shortcut(&cmd(Key::CloseBracket)),
            )
        });
        run(self, zoom_in, "view.zoom_in");
        run(self, zoom_out, "view.zoom_out");
        run(self, fit, "view.fit");
        run(self, actual, "view.actual_size");
        run(self, rot_l, "view.rotate_left");
        run(self, rot_r, "view.rotate_right");
        // F6 moves focus between the canvas and the exposure sheet.
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F6)) {
            let to = if ctx.memory(|m| m.focused()) == Some(crate::canvas::canvas_id()) {
                // a closed timeline comes back first, so the focus has somewhere to go
                if !self.workspace.is_open(Pane::Timeline) {
                    self.workspace.raise(Pane::Timeline);
                }
                crate::timeline::grid_id()
            } else {
                crate::canvas::canvas_id()
            };
            ctx.memory_mut(|m| m.request_focus(to));
        }
        // Single keys only when no text field or focused grid/canvas takes the keyboard.
        let focus = ctx.memory(|m| m.focused());
        let own_focus = focus.is_some_and(|f| crate::views::is_drawing_view(f) || crate::views::owns_keys(f) || f == crate::timeline::grid_id());
        // Copy / cut / paste of exposure-sheet cells (egui turns Ctrl+C/X/V into these events).
        if focus == Some(crate::timeline::grid_id()) || (focus.is_none() && !ctx.egui_wants_keyboard_input()) {
            let (copy, cut, paste, shift) = ctx.input(|i| {
                let mut r = (false, false, false, i.modifiers.shift);
                for e in &i.events {
                    match e {
                        egui::Event::Copy => r.0 = true,
                        egui::Event::Cut => r.1 = true,
                        egui::Event::Paste(_) => r.2 = true,
                        _ => {}
                    }
                }
                r
            });
            if copy {
                self.copy_cells();
            }
            if cut {
                self.cut_cells();
            }
            if paste {
                self.paste_cells(shift, false);
            }
        } else if focus.is_some_and(crate::views::is_drawing_view) {
            let (copy, cut, paste) = ctx.input(|i| {
                let mut r = (false, false, false);
                for e in &i.events {
                    match e {
                        egui::Event::Copy => r.0 = true,
                        egui::Event::Cut => r.1 = true,
                        egui::Event::Paste(_) => r.2 = true,
                        _ => {}
                    }
                }
                r
            });
            if copy {
                self.copy_pixels(false);
            }
            if cut {
                self.copy_pixels(true);
            }
            if paste {
                self.paste_pixels();
            }
        }
        if self.selection.is_some()
            && !self.engine.is_stroking()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(Key::Escape))
            && focus != Some(crate::timeline::grid_id())
        {
            self.selection = None;
        }
        // the Curves graph uses Ctrl+A to choose every key
        // (a text field keeps its own Ctrl+A: the key is only taken when no text field has focus)
        if focus != Some(crate::curves::graph_id()) && !ctx.egui_wants_keyboard_input() && ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::A))) {
            crate::commands::try_run(self, ctx, "edit.select_all");
        }
        // Alt+arrows pan the canvas from the keyboard.
        if focus.is_none() || focus == Some(crate::canvas::canvas_id()) {
            let d = ctx.input_mut(|i| {
                let mut d = egui::Vec2::ZERO;
                for (k, v) in [
                    (Key::ArrowLeft, egui::vec2(60.0, 0.0)),
                    (Key::ArrowRight, egui::vec2(-60.0, 0.0)),
                    (Key::ArrowUp, egui::vec2(0.0, 60.0)),
                    (Key::ArrowDown, egui::vec2(0.0, -60.0)),
                ] {
                    if i.consume_key(Modifiers::ALT, k) {
                        d += v;
                    }
                }
                d
            });
            self.view.pan += d;
        }
        if (ctx.egui_wants_keyboard_input() && !own_focus)
            || (focus.is_some() && !own_focus)
            || self.new_shot.is_some()
            || self.renaming.is_some()
            || self.export_dialog.is_some()
            || self.preferences.open
            || self.start.open
            || self.scene_form.is_some()
            || self.pending_replace.is_some()
        {
            return;
        }
        let plain = |i: &egui::InputState, k| i.modifiers.is_none() && i.key_pressed(k);
        // Remappable commands (craft-keymap); Enter stays with the canvas's keyboard pen.
        let canvas_focused = focus.is_some_and(crate::views::is_drawing_view);
        // the camera and side looks and the navigator take +, − and the arrows themselves
        let view_keys = focus.is_some_and(crate::views::owns_keys);
        // the Transform tool has no keyboard pen, so there Enter plays (record motion's keys)
        let pen_keys = canvas_focused && self.tool != Tool::Transform;
        // while a polyline is being placed, Enter finishes it and Backspace removes a point
        let placing = !self.aids.path.is_empty();
        crate::draw_aids::path_keys(self, ctx);
        let hits: Vec<String> = if self.keys.recording.is_some() {
            Vec::new()
        } else {
            self.keys.dispatch_filtered(ctx, |id| {
                !(placing && id == "frame.play")
                    && !(view_keys && (id == "frame.hold_more" || id == "frame.hold_less"))
                    && !(pen_keys && (id == "frame.play" || (id == "frame.clear" && self.keyboard_pen.is_some_and(|p| p.down))))
                    // the Transform tool turns the peg with [ and ] on the focused canvas
                    && !(canvas_focused && self.tool == Tool::Transform && (id == "brush.smaller" || id == "brush.bigger"))
            })
        };
        let arrows = ctx.input(|i| {
            [
                plain(i, Key::ArrowLeft) && !own_focus,
                plain(i, Key::ArrowRight) && !own_focus,
                plain(i, Key::ArrowUp) && !own_focus,
                plain(i, Key::ArrowDown) && !own_focus,
                plain(i, Key::Backspace),
                plain(i, Key::Plus) && !view_keys,
            ]
        });
        // plain arrows, Backspace and + are fixed second keys of registry commands
        let mut ids = hits;
        for (on, id) in [(arrows[0], "frame.prev"), (arrows[1], "frame.next"), (arrows[5], "frame.hold_more"), (arrows[4] && !placing, "frame.clear")] {
            if on && !ids.iter().any(|h| h == id) {
                ids.push(id.to_string());
            }
        }
        for id in &ids {
            if id == "frame.clear" {
                // With the sheet focused, Delete clears cells even under a pixel selection; while the
                // keyboard pen is down on the canvas, Delete belongs to the pen.
                let (layer, frame) = (self.layer, self.frame);
                if self.selection.is_some() && focus != Some(crate::timeline::grid_id()) {
                    self.delete_selected_pixels();
                } else if !own_focus_is_canvas_pen(self) {
                    if self.has_range() {
                        self.delete_selection(false);
                    } else {
                        self.run(Command::ClearCell { layer, frame });
                    }
                }
            } else {
                crate::commands::try_run(self, ctx, id);
            }
        }
        if arrows[2] {
            self.layer = (self.layer + 1).min(self.engine.project.layers.len().saturating_sub(1));
        }
        if arrows[3] {
            self.layer = self.layer.saturating_sub(1);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        crate::command_search::window(self, ctx);
        crate::icons::reference_window(ctx, &mut self.show_icons);
        crate::import_dialog::window(self, ctx);
        crate::video_dialog::window(self, ctx);
        crate::export_dialog::window(self, ctx);
        crate::colour_tools::picker_window(self, ctx);
        crate::reference_viewer::window(self, ctx);
        crate::preferences::window(self, ctx);
        crate::scene_menus::window(self, ctx);
        crate::unsaved::window(self, ctx);
        crate::canvas_tools::dialog(self, ctx);
        crate::camera_capture::window(self, ctx);
        crate::scan_ui::window(self, ctx);
        crate::colour_manage::window(self, ctx);
        crate::tool_palettes::radial(self, ctx);
        if let Some(offer) = &self.recovery {
            let (path, when) = (offer.path.clone(), offer.when.clone());
            let mut decided = None;
            egui::Window::new(tl!("Recover unsaved work")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(
                ctx,
                |ui| {
                    ui.label(tlf!("ToonCraft found a recovery copy from {when} that is newer than the shot. Open it?", when = when));
                    ui.horizontal(|ui| {
                        if ui.button(tl!("Recover")).clicked() {
                            decided = Some(true);
                        }
                        if ui.button(tl!("Discard")).clicked() {
                            decided = Some(false);
                        }
                    });
                },
            );
            match decided {
                Some(true) => {
                    match tooncraft_format::load(&path) {
                        Ok(p) => {
                            let doc = self.path.clone();
                            self.replace_engine(Engine::new(p), doc);
                            self.engine.touch();
                            // the recovered work is what the user wanted: no start window over it
                            self.start.open = false;
                            self.set_status(tl!("Recovered; save to keep it"));
                        }
                        Err(e) => self.set_status(e.to_string()),
                    }
                    self.recovery = None;
                }
                Some(false) => {
                    if let Some(dir) = &self.autosave_dir {
                        let key = self.autosave_key();
                        tooncraft_format::autosave::discard(dir, &key);
                    }
                    self.recovery = None;
                }
                None => {}
            }
        }
        if let Some(mut n) = self.new_shot.take() {
            let mut keep = true;
            egui::Window::new(tl!("New shot")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                self.new_shot_fields(ui, "new-shot", &mut n);
                ui.horizontal(|ui| {
                    if ui.button(tl!("Create")).clicked() && self.create_shot(&n) {
                        keep = false;
                    }
                    if ui.button(tl!("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        keep = false;
                    }
                });
            });
            if keep {
                self.new_shot = Some(n);
            }
        }
        crate::start_screen::window(self, ctx);
        if self.show_shortcuts {
            let mut open = true;
            if self.keys.record(ctx) {
                let msg = self.keys.taken.clone().unwrap_or_else(|| tl!("Shortcut changed").to_string());
                self.set_status(msg);
            }
            egui::Window::new(tl!("Keyboard shortcuts")).open(&mut open).collapsible(false).default_height(520.0).show(ctx, |ui| {
                ui.label(tl!("Choose Change, then press the new key. Escape cancels."));
                ui.horizontal(|ui| {
                    let l = ui.label(tl!("Find"));
                    ui.add(egui::TextEdit::singleline(&mut self.keys.filter).hint_text(tl!("a command or a key, like Ctrl+Z")).desired_width(220.0))
                        .labelled_by(l.id);
                });
                if let Some(t) = &self.keys.taken {
                    ui.colored_label(ui.visuals().warn_fg_color, t);
                }
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    egui::Grid::new("keys").num_columns(4).striped(true).show(ui, |ui| {
                        let shown: Vec<&str> = crate::keys::ids().filter(|id| self.keys.matches(id)).collect();
                        for id in shown {
                            let id = &id;
                            ui.label(crate::keys::label(id));
                            let recording = self.keys.recording.as_deref() == Some(*id);
                            ui.label(if recording { tl!("Press a key…").to_string() } else { self.keys.text(id) });
                            if ui.button(tlf!("Change {what}", what = crate::keys::label(id))).clicked() {
                                self.keys.recording = Some(id.to_string());
                            }
                            if ui.button(tlf!("Reset {what}", what = crate::keys::label(id))).clicked() {
                                self.keys.reset(id);
                            }
                            ui.end_row();
                        }
                    });
                    ui.separator();
                    egui::Grid::new("fixed-keys").num_columns(2).striped(true).show(ui, |ui| {
                        for (k, what) in shortcut_table() {
                            ui.label(k);
                            ui.label(what);
                            ui.end_row();
                        }
                    });
                });
                if ui.button(tl!("Reset All Shortcuts")).clicked() {
                    self.keys.reset_all();
                }
            });
            if !open || (self.keys.recording.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
                self.show_shortcuts = false;
                self.keys.recording = None;
            }
        }
        if self.show_about {
            let mut open = true;
            egui::Window::new(tl!("About ToonCraft")).open(&mut open).collapsible(false).show(ctx, |ui| {
                ui.label(crate::args::version());
                ui.label(tl!("Hand-drawn, frame-by-frame animation. Part of the ArtCraft Crafting Apps."));
                ui.label(tl!("Licensed under the MIT License or the Apache License 2.0."));
            });
            if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.show_about = false;
            }
        }
        if self.confirm_close {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.confirm_close = false;
                return;
            }
            egui::Window::new(tl!("Unsaved changes")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label(tl!("Save the shot before quitting?"));
                ui.horizontal(|ui| {
                    if ui.button(tl!("Save")).clicked() && self.save() {
                        self.close_confirmed = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button(tl!("Don’t Save")).clicked() {
                        self.close_confirmed = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button(tl!("Cancel")).clicked() {
                        self.confirm_close = false;
                    }
                });
            });
        }
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        if self.shot_done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
        if self.frames_until_shot > 0 {
            self.frames_until_shot -= 1;
            if self.frames_until_shot == 0 {
                let done = self.shot_done.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let mut rgba = tooncraft_raster::RgbaImage::transparent(img.size[0] as u32, img.size[1] as u32);
                    rgba.data = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    let result =
                        tooncraft_format::encode_png(&rgba).map_err(|e| e.to_string()).and_then(|png| std::fs::write(&path, png).map_err(|e| e.to_string()));
                    match result {
                        Ok(()) => println!("screenshot written to {}", path.display()),
                        Err(e) => eprintln!("screenshot failed: {e}"),
                    }
                    done.store(true, Ordering::SeqCst);
                })));
            }
        }
    }
}

fn own_focus_is_canvas_pen(app: &ToonApp) -> bool {
    app.keyboard_pen.is_some_and(|p| p.down)
}

fn blank_project() -> Project {
    Project::blank(tl!("Shot"))
}

/// Open a file after checking for an interrupted save.
fn open_checked(p: &Path) -> Result<Engine, String> {
    match tooncraft_format::check(p) {
        tooncraft_format::FileState::Interrupted { backup: Some(b) } => {
            return tooncraft_format::load(&b)
                .map(|proj| {
                    let mut e = Engine::new(proj);
                    e.touch();
                    e
                })
                .map_err(|e| tlf!("The last save was interrupted and the backup does not open: {error}", error = e));
        }
        tooncraft_format::FileState::Interrupted { backup: None } => {
            return Err(tl!("The last save of this shot was interrupted and there is no backup.").to_string());
        }
        _ => {}
    }
    // TOONCRAFT_PAGE_BUDGET_MB overrides the default page budget (measurements, small machines)
    let budget = std::env::var("TOONCRAFT_PAGE_BUDGET_MB").ok().and_then(|v| v.parse::<u64>().ok()).map(|mb| mb << 20);
    let budget = budget.unwrap_or(tooncraft_engine::paging::DEFAULT_PAGE_BUDGET);
    Engine::open_paged(p, budget).map_err(|e| tlf!("Could not open {file}: {error}", file = p.display(), error = e))
}

/// Most frames in the flip set.
pub const MAX_FLIP: usize = 32;

pub fn shortcut_table() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    for (k, what) in [
        ("Enter", tl!("Play / stop")),
        (", / .", tl!("Previous / next frame")),
        ("Left / Right", tl!("Previous / next frame (timeline: move)")),
        ("Up / Down", tl!("Layer above / below")),
        ("Home / End", tl!("First / last frame")),
        ("Shift+N", tl!("New drawing")),
        ("Shift+D", tl!("Duplicate drawing")),
        ("Insert", tl!("Insert frame")),
        ("Shift+Delete", tl!("Delete frame")),
        ("+ / −", tl!("Hold one frame longer / shorter")),
        ("Delete", tl!("Clear frame")),
        ("O", tl!("Onion skin on / off")),
        ("Shift+L", tl!("Pin frame to the light table")),
        ("[ / ]", tl!("Smaller / bigger brush")),
        ("M", tl!("Mirror view")),
        ("Ctrl+[ / Ctrl+]", tl!("Rotate view")),
        ("Ctrl+0 / Ctrl+1", tl!("Fit / actual size")),
        ("Ctrl+= / Ctrl+-", tl!("Zoom in / out")),
        ("Space + drag, Alt+arrows", tl!("Pan")),
        ("Shift+click", tl!("Straight line from the last stroke")),
        ("S, Ctrl+A", tl!("Select tool, select all")),
        ("Select tool: drag inside / corners / top knob", tl!("Move / scale / rotate the selection")),
        ("Canvas focused with a selection: arrows", tl!("Nudge the selection (Shift: 10 px)")),
        ("Shift+arrows, Shift+click (sheet)", tl!("Select frames")),
        ("Ctrl+C / Ctrl+X / Ctrl+V", tl!("Copy / cut / paste frames")),
        ("Ctrl+Shift+V", tl!("Paste frames, moving later frames right")),
        ("Ctrl+Alt+S", tl!("Save new version")),
        ("Alt + click", tl!("Pick colour")),
        ("Canvas focused: arrows, Enter", tl!("Keyboard pen: move, put down / lift")),
        ("Ctrl+Z / Ctrl+Shift+Z", tl!("Undo / redo")),
        ("Ctrl+S / Ctrl+Shift+S", tl!("Save / save as")),
        ("F6", tl!("Next panel")),
    ] {
        v.push((k.to_string(), what.to_string()));
    }
    v
}

impl ToonApp {
    /// Closing with unsaved work asks first (screenshots and benchmarks close on their own):
    /// holds the window and opens the Unsaved Changes prompt. The runtime owns the window's close
    /// request (`framework.rs`).
    pub(crate) fn wants_to_hold_close(&mut self) -> bool {
        let hold = self.engine.is_dirty() && !self.close_confirmed && self.screenshot.is_none() && self.bench.is_none();
        if hold {
            self.confirm_close = true;
        }
        hold
    }
}

impl eframe::App for ToonApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        self.close_path(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, _raw_input: &mut egui::RawInput) {
        self.before_input(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        crate::framework::before_ui(ui.ctx(), frame);
        // the frame before this one has been submitted: time its stroke input to the GPU's done
        let gpu = frame.wgpu_render_state().map(|r| (r.queue.clone(), r.device.clone()));
        let register = gpu.as_ref().map(|(q, _)| {
            let q = q.clone();
            move |f: crate::latency::Done| q.on_submitted_work_done(f)
        });
        let registered = self.latency.frame(register.as_ref().map(|r| r as &dyn Fn(crate::latency::Done)));
        if registered && let Some((_, device)) = gpu {
            let poller = self.latency_poller.get_or_insert_with(|| {
                crate::latency::Poller::start(move || {
                    let _ = device.poll(eframe::wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(1)) });
                })
            });
            if let Some(p) = poller {
                p.wake();
            }
        }
        self.bench_latency_step(ui.ctx());
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        // the active workspace keeps the panel changes made since the last switch
        if let Err(e) = crate::workspaces::keep_current(self) {
            log::warn!("workspace not kept: {e}");
        }
    }
}
