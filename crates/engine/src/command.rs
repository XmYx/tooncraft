//! The command set: every change to a project, as data (JSON for the CLI and agents).

use serde::{Deserialize, Serialize};
use tooncraft_brush::{Brush, Sample};
use tooncraft_doc::{Cell, Channel, DocError, Ease, Mark, OnionSkin, PegId, PegKey, Pin, Shake, TimingPreset};
use tooncraft_raster::fill::FillOptions;

use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

fn default_fov() -> f32 {
    tooncraft_doc::camera::DEFAULT_FOV
}

/// What the fill bucket looks at to find the area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FillReference {
    /// The drawing being filled only.
    Layer,
    /// Every visible layer (paint under ink on its own layer).
    #[default]
    AllLayers,
    /// The layers marked as references, and the layer itself.
    ReferenceLayers,
}

impl FillReference {
    /// How to render the picture this reference looks at, for `layer`.
    pub fn render_options(self, layer: usize) -> tooncraft_doc::RenderOptions {
        let base = tooncraft_doc::RenderOptions { paper: false, effects: false, guides: true, ..Default::default() };
        match self {
            FillReference::Layer => tooncraft_doc::RenderOptions { only_layer: Some(layer), ..base },
            FillReference::AllLayers => base,
            FillReference::ReferenceLayers => tooncraft_doc::RenderOptions { references_with: Some(layer), ..base },
        }
    }
}

/// One change to a project. `layer` is a layer index (0 = bottom), `frame` is 0-based.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Paint a stroke (a new drawing is made on a blank cell).
    Stroke {
        layer: usize,
        frame: u32,
        brush: Brush,
        samples: Vec<Sample>,
    },
    /// Paint-bucket fill from a point.
    Fill {
        layer: usize,
        frame: u32,
        x: u32,
        y: u32,
        /// Straight RGBA.
        color: [u8; 4],
        #[serde(default)]
        options: FillOptions,
        #[serde(default)]
        reference: FillReference,
    },
    /// Paint the drawings at `frames` on `layer` like the drawing at `from`: each enclosed empty
    /// region takes the colour the reference drawing has most under it. One undo step.
    AutoPaint {
        layer: usize,
        from: u32,
        frames: Vec<u32>,
        #[serde(default)]
        options: FillOptions,
        #[serde(default)]
        reference: FillReference,
    },
    /// Fill with swatch `swatch` of the shot's palette `palette`, and link the paint to the
    /// swatch so editing it later recolours this paint (and not other paint of that colour).
    /// `all_frames`: the same point in every drawing on the layer.
    SwatchFill {
        palette: usize,
        swatch: usize,
        layer: usize,
        frame: u32,
        x: u32,
        y: u32,
        #[serde(default)]
        options: FillOptions,
        #[serde(default)]
        reference: FillReference,
        #[serde(default)]
        all_frames: bool,
    },
    /// Fill the same point in every drawing exposed on the layer (one undo step).
    FillAllFrames {
        layer: usize,
        x: u32,
        y: u32,
        color: [u8; 4],
        #[serde(default)]
        options: FillOptions,
        #[serde(default)]
        reference: FillReference,
    },
    /// A line, rectangle or ellipse drawn with the brush between two corners (`constrain`:
    /// 15° lines, squares, circles).
    Shape {
        layer: usize,
        frame: u32,
        brush: Brush,
        shape: crate::shapes::ShapeKind,
        from: (f32, f32),
        to: (f32, f32),
        #[serde(default)]
        constrain: bool,
    },
    /// A polyline, polygon or smooth curve through `points`: outlined with the brush, filled
    /// with straight RGBA `fill`, or both (lasso fill is `outline: false` with a fill).
    PathShape {
        layer: usize,
        frame: u32,
        brush: Brush,
        points: Vec<(f32, f32)>,
        #[serde(default)]
        closed: bool,
        #[serde(default)]
        curve: bool,
        #[serde(default = "yes")]
        outline: bool,
        #[serde(default)]
        fill: Option<[u8; 4]>,
    },
    /// A linear or radial gradient from `from` to `to`, inside `area` when given.
    Gradient {
        layer: usize,
        frame: u32,
        #[serde(default)]
        kind: crate::drawing::GradientKind,
        from: (f32, f32),
        to: (f32, f32),
        start: [u8; 4],
        end: [u8; 4],
        #[serde(default)]
        area: Option<Vec<(f32, f32)>>,
        /// More rings of the selection (holes, other parts), with `area`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        area_rings: Vec<Vec<(f32, f32)>>,
        /// A gradient swatch's stops; two or more replace `start` and `end`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stops: Vec<tooncraft_doc::palette::Stop>,
        /// Soft edge, pixels (0: hard). See [`tooncraft_raster::select::feather`].
        #[serde(default, skip_serializing_if = "is_hard")]
        feather: f32,
    },
    /// Liquify along `points`: push, twirl, pinch or bloat the pixels under a soft brush.
    Liquify {
        layer: usize,
        frame: u32,
        #[serde(default)]
        mode: crate::liquify::LiquifyMode,
        #[serde(default)]
        brush: crate::liquify::LiquifyBrush,
        points: Vec<(f32, f32)>,
    },
    /// The clone stamp along `points`: each pixel takes the one at `offset` (source minus
    /// destination) on `source_layer` (this layer when absent) at the same frame.
    CloneStamp {
        layer: usize,
        frame: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_layer: Option<usize>,
        offset: (f32, f32),
        #[serde(default)]
        tip: crate::clone::CloneTip,
        points: Vec<(f32, f32)>,
    },
    /// Give a layer its own onion-skin settings (`None`: back to the shot's). A setting, not an
    /// undo step.
    SetLayerOnion {
        layer: usize,
        #[serde(default)]
        onion: Option<OnionSkin>,
    },
    /// Replace the shot's named colour palettes (a setting, not an undo step).
    SetPalettes {
        palettes: Vec<tooncraft_doc::palette::Palette>,
    },
    /// Change a swatch of the shot's palette `palette` (0-based): its colour, and its name when
    /// given. `update_paint` (default true): paint in the old colour on every unlocked layer takes
    /// the new one, opacity kept. One undo step.
    EditSwatch {
        palette: usize,
        swatch: usize,
        rgb: [u8; 3],
        #[serde(default)]
        name: Option<String>,
        #[serde(default = "yes")]
        update_paint: bool,
    },
    /// Save the layer's cells `from..=to` (0-based frames, either order) as a drawing-library item
    /// called `name`, with its own copies of the drawings. One undo step.
    SaveToLibrary {
        layer: usize,
        from: u32,
        to: u32,
        name: String,
    },
    /// Put library item `item` on the layer from `frame` on, over the cells there (cut at the end of
    /// the shot). `linked`: the layer shows the item's own drawings, so drawing on one changes the
    /// item and every linked use; otherwise the layer gets new copies. One undo step.
    InsertFromLibrary {
        item: usize,
        layer: usize,
        frame: u32,
        #[serde(default)]
        linked: bool,
    },
    RenameLibraryItem {
        item: usize,
        name: String,
    },
    /// Remove a library item (its drawings go with Purge Unused unless a linked layer shows them).
    RemoveLibraryItem {
        item: usize,
    },
    MoveLibraryItem {
        item: usize,
        to: usize,
    },
    /// Write library item `item` to `path` as a drawing file (`.toondrawings`) to use in other
    /// shots. Not an undo step.
    SaveLibraryFile {
        item: usize,
        path: String,
    },
    /// Add the drawing file at `path` to the library; drawings made for another canvas size are
    /// centred as `placement` says (default: fit). One undo step.
    OpenLibraryFile {
        path: String,
        #[serde(default)]
        placement: crate::import::Placement,
    },
    /// In every drawing of the layer, give the pixels close to `from` (within `tolerance` per
    /// channel) the colour `to`, keeping their opacity (antialiased edges stay soft). One undo
    /// step.
    RecolourLayer {
        layer: usize,
        from: [u8; 3],
        to: [u8; 3],
        #[serde(default = "recolour_tolerance")]
        tolerance: u8,
    },
    /// Clean up the scanned drawings of `layer` (one undo step): find the peg holes along an
    /// edge and line every sheet up with the first, erase the holes, make the paper transparent
    /// and remove specks (see `crate::scan`).
    CleanScans {
        layer: usize,
        #[serde(default)]
        options: crate::scan::ScanCleanup,
    },
    /// Symmetry drawing for the following strokes (a setting, not an undo step).
    SetSymmetry {
        symmetry: tooncraft_doc::symmetry::Symmetry,
    },
    /// Stroke rulers and grid snapping for the following strokes (a setting, not an undo step).
    SetRulers {
        rulers: tooncraft_doc::rulers::Rulers,
    },
    /// The shot's working space (one undo step): `{"id": "display-p3"}` for a built-in profile or
    /// `{"file": "monitor.icc"}` for an ICC file. `convert` converts every colour of the shot so
    /// it looks the same; without it the colour numbers are kept and read in the new space.
    SetWorkingSpace {
        profile: tooncraft_doc::colour::ProfileChoice,
        #[serde(default)]
        convert: bool,
    },
    /// Drawings with 16 bits per channel (`deep`), or 8 (one undo step). Going to 8 keeps every
    /// colour's 8-bit value and drops the finer steps.
    SetBitDepth {
        deep: bool,
    },
    /// The soft-proof setup: the profile simulated, the rendering intent, black point
    /// compensation, paper white and the gamut warning (a view setting, not an undo step).
    SetProofSetup {
        proof: tooncraft_doc::colour::ProfileChoice,
        #[serde(default)]
        intent: tooncraft_doc::colour::RenderIntent,
        #[serde(default = "yes")]
        black_point: bool,
        #[serde(default)]
        paper_white: bool,
        #[serde(default)]
        gamut_warning: bool,
    },
    /// Paint text into the drawing (one undo step): `x`, `y` is the anchor at the top of the
    /// first line (its left edge, centre or right edge by the alignment).
    Text {
        layer: usize,
        frame: u32,
        text: String,
        x: f32,
        y: f32,
        #[serde(default)]
        style: crate::text::TextStyle,
    },
    /// Add a colour layer just below `layer` that follows its exposures (line and colour art in
    /// one drawing). One undo step.
    AddColourLayer {
        layer: usize,
    },
    /// Make `layer` follow the line layer `line`'s exposures, or stop following (`None`).
    SetColourOf {
        layer: usize,
        #[serde(default)]
        line: Option<usize>,
    },
    /// Start a new, empty drawing at the frame.
    NewDrawing {
        layer: usize,
        frame: u32,
    },
    /// Copy the drawing at the frame into a new drawing on the next frame (later frames move).
    DuplicateDrawing {
        layer: usize,
        frame: u32,
    },
    /// Insert a frame (one layer, or all when `layer` is absent).
    InsertFrame {
        #[serde(default)]
        layer: Option<usize>,
        frame: u32,
    },
    /// Delete a frame (one layer, or all when `layer` is absent).
    DeleteFrame {
        #[serde(default)]
        layer: Option<usize>,
        frame: u32,
    },
    /// Show the drawing at the frame one frame longer.
    ExtendHold {
        layer: usize,
        frame: u32,
    },
    /// Show the drawing at the frame for exactly `length` frames (later frames move).
    SetExposure {
        layer: usize,
        frame: u32,
        length: u32,
    },
    /// Show the drawing at the frame one frame shorter.
    ShortenHold {
        layer: usize,
        frame: u32,
    },
    /// Show another drawing (or nothing) for the whole exposure at the frame.
    SwapDrawing {
        layer: usize,
        frame: u32,
        #[serde(default)]
        drawing: Option<tooncraft_doc::DrawingId>,
    },
    /// Hold each drawing of the layer over the empty frames after it.
    FillEmpty {
        layer: usize,
    },
    /// Make the frame blank (the drawing stays in the library).
    ClearCell {
        layer: usize,
        frame: u32,
    },
    /// Expose every drawing in `from..=to` for `step` frames.
    Retime {
        layer: usize,
        from: u32,
        to: u32,
        step: u32,
    },
    /// Paste a block of cells: `block[0]` goes to `layer`, `block[1]` to the layer above, and so
    /// on, starting at `frame`. `insert` moves later cells right; `duplicate` pastes independent
    /// copies of the drawings instead of more exposures of the same ones.
    PasteCells {
        layer: usize,
        frame: u32,
        block: Vec<Vec<Cell>>,
        #[serde(default)]
        insert: bool,
        #[serde(default)]
        duplicate: bool,
    },
    /// Blank `from..=to` on the layers (or remove those frames when `shift`).
    ClearRange {
        layers: Vec<usize>,
        from: u32,
        to: u32,
        #[serde(default)]
        shift: bool,
    },
    /// Play `from..=to` backwards.
    Reverse {
        layer: usize,
        from: u32,
        to: u32,
    },
    /// Repeat `from..=to` `times` more times after itself.
    Cycle {
        layer: usize,
        from: u32,
        to: u32,
        times: u32,
    },
    /// A captured picture (the file at `path`, from a camera or a watched folder) as a new
    /// drawing on `layer` at `frame`, held `hold` frames; the shot grows when it runs past the
    /// end. With `new_layer`, a layer of that name is added on top and used instead (for a
    /// locked current layer). One undo step; on an error nothing changes.
    PlaceCapture {
        layer: usize,
        frame: u32,
        path: String,
        #[serde(default = "one_frame")]
        hold: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_layer: Option<String>,
    },
    /// Images (PNG, JPEG, WebP, TIFF …) as drawings, one per `hold` frames from `frame`: on a new
    /// layer, one layer per file name, or an existing layer, placed as `options` says (by default
    /// centred and scaled down to fit the canvas).
    ImportImages {
        paths: Vec<String>,
        frame: u32,
        #[serde(default = "one_frame")]
        hold: u32,
        name: String,
        #[serde(default)]
        options: crate::import::ImportOptions,
    },
    /// Use a sound file (WAV, AIFF, MP3, AAC/M4A, FLAC, Ogg …) as the shot's soundtrack, starting at
    /// `offset` frames; no `path` removes it.
    SetSound {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        offset: i32,
    },
    /// Set (or replace) the camera key at `frame`: centre `x`, `y` in canvas pixels, `zoom` (1 =
    /// whole canvas), `angle` in degrees. The camera is switched on. `camera`: which camera (0,
    /// the default, is the main one).
    SetCameraKey {
        frame: u32,
        x: f32,
        y: f32,
        zoom: f32,
        angle: f32,
        #[serde(default)]
        camera: usize,
    },
    /// Set (or replace) the camera's 3D turn at `frame`: `pan` turns it right (degrees), `tilt` up,
    /// `fov` its lens in degrees across the width (53.13, the default, is the flat camera's). The
    /// camera is switched on; a turned camera films each layer as a card at its depth.
    SetCameraTurn {
        frame: u32,
        #[serde(default)]
        pan: f32,
        #[serde(default)]
        tilt: f32,
        #[serde(default = "default_fov")]
        fov: f32,
        #[serde(default)]
        camera: usize,
    },
    /// Set (or replace) the camera's depth of field at `frame`: layers at `depth` are sharp and
    /// the rest blur with their distance from it, up to `blur` pixels for the far distance (0:
    /// sharp). The camera is switched on.
    SetCameraFocus {
        frame: u32,
        #[serde(default)]
        depth: f32,
        #[serde(default)]
        blur: f32,
        #[serde(default)]
        camera: usize,
    },
    /// Remove the camera's focus key at `frame`.
    RemoveCameraFocus {
        frame: u32,
        #[serde(default)]
        camera: usize,
    },
    /// Remove the camera's turn key at `frame`.
    RemoveCameraTurn {
        frame: u32,
        #[serde(default)]
        camera: usize,
    },
    /// Remove the camera key at `frame`.
    RemoveCameraKey {
        frame: u32,
        #[serde(default)]
        camera: usize,
    },
    /// Render exports through the camera, or not.
    SetCamera {
        enabled: bool,
        #[serde(default)]
        camera: usize,
    },
    /// A new camera besides the main one, switched on; `from`: start as a copy of that camera.
    AddCamera {
        name: String,
        #[serde(default)]
        from: Option<usize>,
    },
    RenameCamera {
        camera: usize,
        name: String,
    },
    /// Remove a camera besides the main one; cuts to it go, later cameras move down one.
    RemoveCamera {
        camera: usize,
    },
    /// From `frame` on, film through `camera` (replaces a cut at that frame).
    SetCameraCut {
        frame: u32,
        camera: usize,
    },
    RemoveCameraCut {
        frame: u32,
    },
    /// Add a peg (pivot at the canvas centre), optionally hanging from `parent`.
    AddPeg {
        name: String,
        #[serde(default)]
        parent: Option<PegId>,
    },
    /// Follow the point (`x`, `y`) of `layer`'s pictures from frame `from` to `to` and key `peg`
    /// (a new peg called `name` when left out) with its move, so drawings hung from the peg
    /// follow the footage; `options.stabilise` keys the opposite move. Stops where the point is
    /// lost. One undo step.
    TrackPoint {
        layer: usize,
        from: u32,
        to: u32,
        x: f32,
        y: f32,
        #[serde(default)]
        options: crate::track::TrackOptions,
        #[serde(default)]
        peg: Option<PegId>,
        #[serde(default = "track_name")]
        name: String,
    },
    /// Add a peg and hang `layer` from it, as one undo step.
    AddPegForLayer {
        layer: usize,
        name: String,
    },
    /// Remove a peg: its layers come off it and its child pegs hang from its parent.
    DeletePeg {
        peg: PegId,
    },
    RenamePeg {
        peg: PegId,
        name: String,
    },
    /// Hang a peg from another peg, or from nothing (`None`). Loops are refused.
    SetPegParent {
        peg: PegId,
        #[serde(default)]
        parent: Option<PegId>,
    },
    /// The canvas point the peg rotates and scales about.
    SetPegPivot {
        peg: PegId,
        x: f32,
        y: f32,
    },
    /// Set (or replace) a peg key: move by `x`, `y`, rotate `angle` degrees clockwise, scale,
    /// skew (degrees), and the ease towards the next key.
    SetPegKey {
        peg: PegId,
        frame: u32,
        #[serde(default)]
        x: f32,
        #[serde(default)]
        y: f32,
        #[serde(default)]
        angle: f32,
        #[serde(default = "unit")]
        scale_x: f32,
        #[serde(default = "unit")]
        scale_y: f32,
        #[serde(default)]
        skew: f32,
        #[serde(default)]
        ease: Ease,
    },
    /// Set (or replace) several keys of one peg as one undo step: a recorded take. Refused whole
    /// when a key lies past the end of the shot or there are more than a peg can hold.
    SetPegKeys {
        peg: PegId,
        keys: Vec<PegKey>,
    },
    RemovePegKey {
        peg: PegId,
        frame: u32,
    },
    /// Bring a skeleton made in a 3D app (glTF, GLB or FBX) in as pegs: one per joint, hanging
    /// as the joints hang, seen from `plane`, fitted to the canvas and keyed from `frame` on at
    /// the shot's frame rate. One undo step.
    ImportRig {
        path: String,
        #[serde(default)]
        plane: crate::rig_exchange::Plane,
        #[serde(default)]
        frame: u32,
    },
    /// Write the rig under `peg` as a GLB skeleton for 3D apps: one node per peg, as the pegs
    /// stand at `frame`. Not an undo step.
    ExportRig {
        peg: PegId,
        path: String,
        #[serde(default)]
        frame: u32,
    },
    /// Lay a deformer on a layer's drawings: `points` are its rest shape in drawing pixels (bone:
    /// the joints of a chain; curve: point, handle, handle, point, …; envelope: a closed outline).
    AddDeformer {
        layer: usize,
        kind: tooncraft_doc::deform::DeformKind,
        points: Vec<(f32, f32)>,
        #[serde(default)]
        name: Option<String>,
        /// How far it pulls (pixels); 0 or none: the whole drawing (an envelope: what it holds).
        #[serde(default)]
        reach: Option<f32>,
    },
    RemoveDeformer {
        layer: usize,
        index: usize,
    },
    /// Change a deformer's settings; a new `rest` with another point count drops its keys.
    SetDeformer {
        layer: usize,
        index: usize,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        reach: Option<f32>,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        rest: Option<Vec<(f32, f32)>>,
    },
    /// Pose a deformer at `frame`: where each of its points goes (as many as its rest has).
    SetDeformerKey {
        layer: usize,
        index: usize,
        frame: u32,
        points: Vec<(f32, f32)>,
        #[serde(default)]
        ease: Ease,
    },
    RemoveDeformerKey {
        layer: usize,
        index: usize,
        frame: u32,
    },
    /// Write the rig under `peg` (the peg, every peg below it, the layers hanging from them with
    /// their drawings and deformers, and the poses and controllers of those pegs) to `path` as a
    /// rig template (`.toonrig`). Not an undo step.
    SaveRigTemplate {
        peg: PegId,
        path: String,
    },
    /// Put the rig template at `path` into the shot: its pegs, layers (on top), drawings, poses
    /// and controllers, with fresh ids; one undo step.
    InsertRigTemplate {
        path: String,
    },
    /// A new master controller (a slider driving the rig between poses), with no stops yet.
    AddController {
        name: String,
    },
    RemoveController {
        index: usize,
    },
    RenameController {
        index: usize,
        name: String,
    },
    /// At value `at` (0…1) controller `index` takes pose `pose` of the pose library (a copy).
    SetControllerStop {
        index: usize,
        at: f32,
        pose: usize,
    },
    RemoveControllerStop {
        index: usize,
        stop: usize,
    },
    /// Take controller `index`'s value off `frame`, with the keys it made there on every peg and
    /// deformer its stops name (one undo step).
    RemoveControllerKey {
        index: usize,
        frame: u32,
    },
    /// Set controller `index` to `value` (0…1) at `frame`: keys every peg and deformer its stops
    /// name with the blend of the stops either side, as one undo step.
    SetControllerValue {
        index: usize,
        frame: u32,
        value: f32,
    },
    /// Keep the pose of `peg` and every peg below it at `frame` under `name` (the pose library).
    SavePose {
        peg: PegId,
        frame: u32,
        name: String,
    },
    /// Key the pegs of pose `index` at `frame` as they were saved (pegs the shot no longer has
    /// are skipped; refused when it has none of them).
    ApplyPose {
        index: usize,
        frame: u32,
    },
    RenamePose {
        index: usize,
        name: String,
    },
    RemovePose {
        index: usize,
    },
    /// Move several keys of one peg together (the curve editor's drag): by `by_frames` in time
    /// and, with a `channel`, by `by_value` in that value. Refused whole when a key would leave
    /// the shot or land on a key that is not moving.
    MovePegKeys {
        peg: PegId,
        frames: Vec<u32>,
        #[serde(default)]
        by_frames: i64,
        #[serde(default)]
        channel: Option<Channel>,
        #[serde(default)]
        by_value: f32,
    },
    /// Give several keys of one peg the same ease towards their next key.
    SetPegEases {
        peg: PegId,
        frames: Vec<u32>,
        ease: Ease,
    },
    /// Remove several keys of one peg.
    RemovePegKeys {
        peg: PegId,
        frames: Vec<u32>,
    },
    /// Hang a layer from a peg, or take it off (`None`). Its pixels do not change.
    SetLayerPeg {
        layer: usize,
        #[serde(default)]
        peg: Option<PegId>,
    },
    /// Keep the strokes drawn on a layer as editable vector lines (or not, for new drawings).
    SetLayerVector {
        layer: usize,
        vector: bool,
    },
    /// Add a vector stroke through `points` (x, y, width) to the drawing at a vector layer's
    /// frame (a new drawing on a blank cell); points closer than `tolerance` px to the line are
    /// dropped.
    VectorStroke {
        layer: usize,
        frame: u32,
        color: [u8; 4],
        points: Vec<tooncraft_vector::VPoint>,
        #[serde(default = "vector_tolerance")]
        tolerance: f32,
        /// Ends and corners (round and round when absent).
        #[serde(default, skip_serializing_if = "tooncraft_vector::LineStyle::is_round")]
        style: tooncraft_vector::LineStyle,
    },
    /// Change one stroke of a vector drawing: move a point, its width, smooth, erase to the
    /// crossings, delete, recolour.
    EditVector {
        layer: usize,
        frame: u32,
        edit: crate::vector::VectorEdit,
    },
    /// The layer's distance from the drawing plane for the multiplane camera (negative: nearer).
    SetLayerDepth {
        layer: usize,
        depth: f32,
    },
    /// Add a camera shake.
    AddCameraShake {
        shake: Shake,
        #[serde(default)]
        camera: usize,
    },
    /// Remove the camera shake at `index`.
    RemoveCameraShake {
        index: usize,
        #[serde(default)]
        camera: usize,
    },
    /// Add an image brush tip (grey mask; dark is ink) under `id`, replacing a tip with that id.
    AddTip {
        id: u64,
        name: String,
        width: u32,
        height: u32,
        alpha: Vec<u8>,
    },
    /// Add a brush tip from an image file (scaled down to 1024 px at most) under `id`.
    AddTipFromImage {
        id: u64,
        path: String,
    },
    /// Add a grain image from an image file (light is a peak, dark a valley; scaled down to
    /// 1024 px at most) under `id`. Brushes use it with `grain_kind: "image"` and `grain_image: id`.
    AddGrainFromImage {
        id: u64,
        path: String,
    },
    /// The layers of a PSD / PSB or OpenRaster file, as new layers with a drawing at `frame`.
    ImportLayers {
        path: String,
        frame: u32,
    },
    /// An animated GIF as a new layer from `frame`, timed by its delays.
    ImportGif {
        path: String,
        frame: u32,
    },
    /// The pictures of a video file (MP4 or QuickTime, H.264 or H.265) as a new layer from
    /// `frame`: each picture a drawing at the shot frame its time falls on, held until the next,
    /// scaled to fit the canvas; `options` choose the start, a step and a cap, and whether the
    /// layer goes to the bottom locked and faded, as a reference for rotoscoping.
    ImportVideo {
        path: String,
        #[serde(default)]
        frame: u32,
        #[serde(default)]
        options: crate::interchange::VideoImport,
    },
    /// An XDTS exposure sheet and its drawing folders, one new layer per track.
    ImportSheet {
        path: String,
    },
    /// A BoardCraft board or animatic (`.boardcraft`) as the layout, from `frame`: every panel a
    /// drawing on a locked reference layer at the bottom, held for its duration and marked as a
    /// key, scaled to fit the canvas; with `camera`, the panels' camera keys become camera keys.
    /// The shot grows to fit the board.
    ImportBoards {
        path: String,
        #[serde(default)]
        frame: u32,
        #[serde(default = "yes")]
        camera: bool,
    },
    /// Move a sound clip (the first by default) to start at `offset` frames.
    MoveSound {
        offset: i32,
        #[serde(default)]
        index: usize,
    },
    /// Add a sound file as a new clip on audio track `track` (0 is the first), starting at
    /// frame `offset`.
    AddSound {
        path: String,
        #[serde(default)]
        offset: i32,
        #[serde(default)]
        track: u32,
    },
    RemoveSound {
        index: usize,
    },
    /// Change a sound clip: its track, start frame, the seconds skipped at the start of the file
    /// (`trim_start`), the seconds played (`length`; `to_end` plays to the end of the file),
    /// fades in seconds, volume (gain 0…4) and mute.
    /// Cut a sound clip in two at a shot frame.
    SplitSound {
        index: usize,
        frame: i32,
    },
    /// A copy of a sound clip starting at a shot frame.
    DuplicateSound {
        index: usize,
        offset: i32,
    },
    SetSoundClip {
        index: usize,
        #[serde(default)]
        track: Option<u32>,
        #[serde(default)]
        offset: Option<i32>,
        #[serde(default)]
        trim_start: Option<f64>,
        #[serde(default)]
        length: Option<f64>,
        #[serde(default)]
        to_end: bool,
        #[serde(default)]
        fade_in: Option<f64>,
        #[serde(default)]
        fade_out: Option<f64>,
        #[serde(default)]
        volume: Option<f32>,
        #[serde(default)]
        muted: Option<bool>,
    },
    /// Key a clip's volume (gain 0…4) at a shot frame.
    SetVolumeKey {
        index: usize,
        frame: u32,
        gain: f32,
    },
    RemoveVolumeKey {
        index: usize,
        frame: u32,
    },
    /// Use `drawing` for `mouth` in the layer's mouth chart (`None`: forget that mouth).
    SetMouth {
        layer: usize,
        mouth: tooncraft_lipsync::Mouth,
        #[serde(default)]
        drawing: Option<tooncraft_doc::DrawingId>,
    },
    /// Detect mouths from the shot's sound and key the chart's drawings on the layer from
    /// `from` (one undo step; edit the keys afterwards as usual).
    LipSync {
        layer: usize,
        #[serde(default)]
        from: u32,
        #[serde(default)]
        settings: tooncraft_lipsync::Settings,
    },
    /// Key the mouths of a typed line of dialogue on the layer from `from`: laid over the voiced
    /// frames of the shot's sound, or (with no sound) `settings.min_hold` frames per shape.
    LipSyncText {
        layer: usize,
        #[serde(default)]
        from: u32,
        text: String,
        #[serde(default)]
        settings: tooncraft_lipsync::Settings,
    },
    /// Key a mouth timing sheet (ToonCraft mouth sheet or switch data) on the layer from `from`.
    ImportMouthSheet {
        layer: usize,
        path: String,
        #[serde(default)]
        from: u32,
    },
    /// An audio track's name, mute, solo and volume.
    SetAudioTrack {
        track: u32,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        muted: Option<bool>,
        #[serde(default)]
        solo: Option<bool>,
        #[serde(default)]
        volume: Option<f32>,
    },
    /// Move / scale / rotate (radians) / flip (negative scale) the pixels inside `polygon`, about
    /// the centre of its bounding box.
    TransformSelection {
        layer: usize,
        frame: u32,
        polygon: Vec<(f32, f32)>,
        /// More rings of the selection (holes, other parts); even-odd with `polygon`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rings: Vec<Vec<(f32, f32)>>,
        #[serde(default)]
        dx: f32,
        #[serde(default)]
        dy: f32,
        #[serde(default = "unit")]
        scale_x: f32,
        #[serde(default = "unit")]
        scale_y: f32,
        #[serde(default)]
        angle: f32,
        /// Skew along x and y (radians), applied before the scale and turn.
        #[serde(default)]
        skew_x: f32,
        #[serde(default)]
        skew_y: f32,
        #[serde(default)]
        resample: tooncraft_raster::select::Resample,
        /// Soft edge, pixels (0: hard). See [`tooncraft_raster::select::feather`].
        #[serde(default, skip_serializing_if = "is_hard")]
        feather: f32,
    },
    /// Distort the pixels inside `polygon` so the corners of its box land on `corners`
    /// (top-left, top-right, bottom-right, bottom-left): free distort and perspective.
    DistortSelection {
        layer: usize,
        frame: u32,
        polygon: Vec<(f32, f32)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rings: Vec<Vec<(f32, f32)>>,
        corners: [(f32, f32); 4],
        #[serde(default)]
        resample: tooncraft_raster::select::Resample,
        /// Soft edge, pixels (0: hard). See [`tooncraft_raster::select::feather`].
        #[serde(default, skip_serializing_if = "is_hard")]
        feather: f32,
    },
    /// Warp the pixels inside `polygon` with a grid of `cols` × `rows` cells over its box:
    /// `points` ((cols + 1) × (rows + 1), row by row) are where the grid's points go.
    MeshWarpSelection {
        layer: usize,
        frame: u32,
        polygon: Vec<(f32, f32)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rings: Vec<Vec<(f32, f32)>>,
        cols: u32,
        rows: u32,
        points: Vec<(f32, f32)>,
        #[serde(default)]
        resample: tooncraft_raster::select::Resample,
        #[serde(default, skip_serializing_if = "is_hard")]
        feather: f32,
    },
    /// Erase the pixels inside `polygon`.
    ClearSelection {
        layer: usize,
        frame: u32,
        polygon: Vec<(f32, f32)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rings: Vec<Vec<(f32, f32)>>,
        /// Soft edge, pixels (0: hard). See [`tooncraft_raster::select::feather`].
        #[serde(default, skip_serializing_if = "is_hard")]
        feather: f32,
    },
    /// Paste straight-RGBA pixels with their top-left at (x, y) (a new drawing on a blank cell).
    PastePixels {
        layer: usize,
        frame: u32,
        x: f32,
        y: f32,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// Erase all pixels of the drawing at the frame.
    ClearDrawing {
        layer: usize,
        frame: u32,
    },
    AddLayer {
        name: String,
        #[serde(default)]
        index: Option<usize>,
    },
    DeleteLayer {
        layer: usize,
    },
    /// A new 3D reference layer at `index` (default: on top) named `name`: the model file at
    /// `path` (glTF / GLB, OBJ or STL), or the built-in posable figure without one. It starts
    /// centred on the canvas, 0.6 of its height tall.
    AddModelLayer {
        name: String,
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Place a 3D reference layer's model at `frame` (adds or replaces the key there): its centre
    /// at canvas `x`, `y` at `depth`, turned by `pan`, `tilt` and `roll` (degrees), `size` canvas
    /// pixels across.
    SetModelKey {
        layer: usize,
        frame: u32,
        x: f32,
        y: f32,
        #[serde(default)]
        depth: f32,
        #[serde(default)]
        pan: f32,
        #[serde(default)]
        tilt: f32,
        #[serde(default)]
        roll: f32,
        size: f32,
    },
    /// Remove a model's placement key at `frame` (its last key stays).
    RemoveModelKey {
        layer: usize,
        frame: u32,
    },
    /// Turn one of the posable figure's joints at `frame` (degrees): `bend`, `twist` along the
    /// limb, `swing` to the side. Keys the pose there.
    SetModelJoint {
        layer: usize,
        frame: u32,
        joint: tooncraft_doc::model3d::Joint,
        #[serde(default)]
        bend: f32,
        #[serde(default)]
        twist: f32,
        #[serde(default)]
        swing: f32,
    },
    /// Remove the figure's pose key at `frame`.
    RemoveModelPose {
        layer: usize,
        frame: u32,
    },
    /// How a model is drawn (`shaded`, `lines`, `silhouette`) and its tint (straight RGB).
    SetModelLook {
        layer: usize,
        #[serde(default)]
        look: Option<tooncraft_doc::model3d::ModelLook>,
        #[serde(default)]
        tint: Option<[u8; 3]>,
    },
    RenameLayer {
        layer: usize,
        name: String,
    },
    MoveLayer {
        from: usize,
        to: usize,
    },
    SetLayer {
        layer: usize,
        #[serde(default)]
        visible: Option<bool>,
        #[serde(default)]
        locked: Option<bool>,
        #[serde(default)]
        opacity: Option<f32>,
    },
    /// How the layer combines with the layers below.
    SetLayerBlend {
        layer: usize,
        blend: tooncraft_doc::BlendMode,
    },
    /// Lock a layer's transparency: strokes only recolour paint that is already there.
    SetLayerLockAlpha {
        layer: usize,
        lock: bool,
    },
    /// A copy of the layer (with its own drawings) just above it.
    DuplicateLayer {
        layer: usize,
    },
    /// Merge the layer into the one below it (blend mode, opacity and effects baked in).
    MergeDown {
        layer: usize,
    },
    /// Merge every visible layer into one.
    MergeVisible,
    /// Merge every visible layer into one and remove the hidden ones.
    Flatten,
    /// Copy opacity (and keys), blend mode, label colour, folder, peg, depth and effects from
    /// one layer to another.
    CopyLayerProperties {
        from: usize,
        to: usize,
    },
    /// The layer's label colour (`None`: no colour).
    SetLayerColor {
        layer: usize,
        #[serde(default)]
        color: Option<[u8; 3]>,
    },
    /// Put the layer in a folder (made if missing), or take it out (`None`).
    SetLayerFolder {
        layer: usize,
        #[serde(default)]
        folder: Option<String>,
    },
    /// A folder's visibility, opacity or collapsed state.
    SetFolder {
        name: String,
        #[serde(default)]
        visible: Option<bool>,
        #[serde(default)]
        opacity: Option<f32>,
        #[serde(default)]
        collapsed: Option<bool>,
    },
    /// Change the canvas size; `anchor` (0…1 each way, default the centre) says which part of
    /// the picture stays put. Drawings are moved, never resampled.
    ResizeCanvas {
        width: u32,
        height: u32,
        #[serde(default = "centre")]
        anchor: (f32, f32),
    },
    /// Crop the canvas to the rectangle at (`x`, `y`) of `width`×`height` pixels.
    CropCanvas {
        x: i64,
        y: i64,
        width: u32,
        height: u32,
    },
    /// Mark the drawing at the frame as a key, breakdown or inbetween (`None`: no mark).
    SetMark {
        layer: usize,
        frame: u32,
        #[serde(default)]
        mark: Option<Mark>,
    },
    /// Name the drawing shown at the frame, so it can be exposed again by name (an empty name
    /// removes it).
    SetDrawingName {
        layer: usize,
        frame: u32,
        name: String,
    },
    /// A cut-out swap: key `drawing` at the frame, so it shows from here until the layer's next
    /// drawing (the frames it held before now hold this one).
    SwapFromHere {
        layer: usize,
        frame: u32,
        drawing: tooncraft_doc::DrawingId,
    },
    /// Show the drawing called `name` at the frame (a substitution: only this frame changes),
    /// on any layer.
    ExposeNamed {
        layer: usize,
        frame: u32,
        name: String,
    },
    /// Put a note on a frame (an empty `text` removes the marker).
    SetMarker {
        frame: u32,
        text: String,
    },
    /// Remove the marker on a frame.
    RemoveMarker {
        frame: u32,
    },
    /// Comment on a frame as `author` (the app sends the name set in its preferences).
    AddComment {
        frame: u32,
        author: String,
        text: String,
    },
    /// Answer a comment.
    ReplyToComment {
        id: u64,
        author: String,
        text: String,
    },
    /// Change the text of a comment.
    EditComment {
        id: u64,
        text: String,
    },
    /// Mark a comment dealt with (or open again).
    ResolveComment {
        id: u64,
        resolved: bool,
    },
    RemoveComment {
        id: u64,
    },
    /// Draw a review note over a frame: a stroke through `points` (canvas pixels). Review notes
    /// show over the canvas only; they are never part of the picture or of an export.
    AddReviewNote {
        frame: u32,
        points: Vec<(f32, f32)>,
        colour: [u8; 4],
        width: f32,
    },
    /// Remove the review notes over a frame, or over every frame (`frame: null`).
    ClearReviewNotes {
        frame: Option<u32>,
    },
    /// Re-time `from..=to` with a timing preset (each drawing held as the preset says).
    ApplyTiming {
        layer: usize,
        from: u32,
        to: u32,
        preset: TimingPreset,
    },
    /// Re-space the drawings between keys and breakdowns in `from..=to` along a spacing chart;
    /// the keys and breakdowns keep their frames.
    RetimeBetweenKeys {
        layer: usize,
        from: u32,
        to: u32,
        #[serde(default)]
        ease: Ease,
    },
    /// Add `count` new, empty inbetween drawings between the drawing at `frame` and the next one,
    /// placed along the spacing chart for `ease`; with `guides`, a guide layer above shows each
    /// one as a blend of the two drawings, weighted by where it falls.
    AddInbetweens {
        layer: usize,
        frame: u32,
        count: u32,
        #[serde(default)]
        ease: Ease,
        #[serde(default = "yes")]
        guides: bool,
    },
    /// Fill `count` new inbetweens between the vector key at or before `frame` and the next key
    /// with lines morphed from the two keys, placed and posed along the spacing chart for `ease`.
    /// Generated inbetweens are marked: they are never taken for keys, and a new run between the
    /// same keys replaces them. Blank frames between the keys come to hold the drawing before.
    GenerateInbetweens {
        layer: usize,
        frame: u32,
        count: u32,
        #[serde(default)]
        ease: Ease,
    },
    /// Clip the layer to the layer below (it shows only where that layer has paint), or not.
    SetLayerClip {
        layer: usize,
        clip: bool,
    },
    /// Lock a folder (and everything in it) against drawing and re-timing.
    SetFolderLock {
        name: String,
        locked: bool,
    },
    /// Put a folder in another folder, or at the top (`None`). Loops are refused.
    SetFolderParent {
        name: String,
        #[serde(default)]
        parent: Option<String>,
    },
    /// A folder's label colour (`None`: no colour).
    SetFolderColor {
        name: String,
        #[serde(default)]
        color: Option<[u8; 3]>,
    },
    /// Rename a folder (its layers and folders follow).
    RenameFolder {
        name: String,
        to: String,
    },
    /// A new folder (empty folders are kept until a layer leaves the last one in it), optionally
    /// inside `parent`, holding `layers`.
    AddFolder {
        name: String,
        #[serde(default)]
        parent: Option<String>,
        #[serde(default)]
        layers: Vec<usize>,
    },
    SetLength {
        frames: u32,
    },
    SetFps {
        fps: u32,
    },
    /// Remove drawings no cell shows.
    PurgeUnused,
    /// Settings (not undo steps).
    SetOnion {
        onion: OnionSkin,
    },
    TogglePin {
        layer: usize,
        frame: u32,
    },
    /// Shift and trace: show light-table pin `index` moved by `(x, y)` canvas pixels and turned
    /// by `turn` tenths of a degree, without changing its drawing.
    ShiftPin {
        index: usize,
        #[serde(default)]
        x: i32,
        #[serde(default)]
        y: i32,
        #[serde(default)]
        turn: i32,
    },
    SetLightTable {
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        opacity: Option<f32>,
    },
    SetPaper {
        color: [u8; 3],
    },
    /// The visible paper texture under the drawing (strength 0 switches it off). A setting like
    /// the paper colour: saved with the shot, outside the undo history.
    SetPaperTexture {
        texture: tooncraft_doc::PaperTexture,
    },
    /// Add an effect to the layer's stack at `index` (default: last, so it runs after the others).
    /// Append several effects (a preset or a saved stack) as one undo step.
    AddEffects {
        layer: usize,
        effects: Vec<tooncraft_fx::Effect>,
    },
    AddEffect {
        layer: usize,
        effect: tooncraft_fx::Effect,
        #[serde(default)]
        index: Option<usize>,
    },
    /// Replace the effect at `index` (parameters, keys and switch).
    SetEffect {
        layer: usize,
        index: usize,
        effect: tooncraft_fx::Effect,
    },
    /// Change an effect's parameters as seen at `frame`: a key there when it has keys, otherwise
    /// the effect itself.
    EditEffect {
        layer: usize,
        index: usize,
        frame: u32,
        value: tooncraft_fx::EffectKind,
    },
    /// Key an effect at `frame` with `value`, or with the parameters it shows there.
    SetEffectKey {
        layer: usize,
        index: usize,
        frame: u32,
        #[serde(default)]
        value: Option<tooncraft_fx::EffectKind>,
    },
    RemoveEffectKey {
        layer: usize,
        index: usize,
        frame: u32,
    },
    /// Move several keys of an effect together in time, adding `by_value` to the real-number
    /// parameter `param` (by name, see [`crate::effect_params`]) when one is given. Refused whole.
    MoveEffectKeys {
        layer: usize,
        index: usize,
        frames: Vec<u32>,
        #[serde(default)]
        by_frames: i64,
        #[serde(default)]
        param: Option<String>,
        #[serde(default)]
        by_value: f32,
    },
    RemoveEffectKeys {
        layer: usize,
        index: usize,
        frames: Vec<u32>,
    },
    /// Switch an effect on or off.
    EnableEffect {
        layer: usize,
        index: usize,
        enabled: bool,
    },
    RemoveEffect {
        layer: usize,
        index: usize,
    },
    /// Move an effect within the stack.
    MoveEffect {
        layer: usize,
        from: usize,
        to: usize,
    },
    /// Key the layer's opacity (0…1) at `frame`.
    SetOpacityKey {
        layer: usize,
        frame: u32,
        opacity: f32,
    },
    RemoveOpacityKey {
        layer: usize,
        frame: u32,
    },
    /// Move several opacity keys of a layer together (the graph editor's drag): by `by_frames` in
    /// time and by `by_value` in opacity. Refused whole when a key would leave the shot or land on
    /// a key that is not moving.
    MoveOpacityKeys {
        layer: usize,
        frames: Vec<u32>,
        #[serde(default)]
        by_frames: i64,
        #[serde(default)]
        by_value: f32,
    },
    RemoveOpacityKeys {
        layer: usize,
        frames: Vec<u32>,
    },
    /// Move several keys of a camera together, as [`Command::MoveOpacityKeys`] does, changing
    /// `value` by `by_value` when one is given.
    MoveCameraKeys {
        #[serde(default)]
        camera: usize,
        frames: Vec<u32>,
        #[serde(default)]
        by_frames: i64,
        #[serde(default)]
        value: Option<tooncraft_doc::CameraValue>,
        #[serde(default)]
        by_value: f32,
    },
    RemoveCameraKeys {
        #[serde(default)]
        camera: usize,
        frames: Vec<u32>,
    },
    /// Make the layer a matte for the layers right below it (`inside` / `outside`), or a normal
    /// layer again (`None`).
    SetLayerMatte {
        layer: usize,
        #[serde(default)]
        matte: Option<tooncraft_doc::Matte>,
    },
    /// Mark the layer as a reference for the fill bucket and the magic wand (when they look at
    /// reference layers), or not.
    SetLayerReference {
        layer: usize,
        reference: bool,
    },
    /// Add a new shot (one empty layer, this shot's canvas and frame rate) to the project's shot
    /// list, at position `at` (the end when left out). The edited shot does not change.
    AddShot {
        name: String,
        #[serde(default = "shot_length")]
        length: u32,
        #[serde(default)]
        at: Option<usize>,
    },
    /// Add a copy of a shot right after it.
    DuplicateShot {
        shot: tooncraft_doc::shots::ShotId,
        name: String,
    },
    /// Edit another shot of the project.
    SwitchShot {
        shot: tooncraft_doc::shots::ShotId,
    },
    /// Remove a shot that is not being edited.
    RemoveShot {
        shot: tooncraft_doc::shots::ShotId,
    },
    RenameShot {
        shot: tooncraft_doc::shots::ShotId,
        name: String,
    },
    /// Move a shot to position `to` in the shot list.
    MoveShot {
        shot: tooncraft_doc::shots::ShotId,
        to: usize,
    },
    /// A new layer at the top showing another shot of the project (a nested sequence) from
    /// frame `start`; refused when the shot would end up inside itself.
    NestShot {
        shot: tooncraft_doc::shots::ShotId,
        #[serde(default)]
        start: u32,
        #[serde(default)]
        looped: bool,
    },
    /// Change where a nested-sequence layer starts and whether it loops (`sequence: null`
    /// makes it a normal layer again).
    SetLayerSequence {
        layer: usize,
        #[serde(default)]
        sequence: Option<tooncraft_doc::shots::Sequence>,
    },
    /// Make the layer a guide (shown on screen to draw over, left out of every export), or not.
    SetLayerGuide {
        layer: usize,
        guide: bool,
    },
    /// Make the layer an adjustment layer (its effects act on everything below it) or a normal
    /// layer again.
    SetLayerAdjustment {
        layer: usize,
        adjustment: bool,
    },
    /// Give the layer an empty painted mask (paint in it hides the layer; `invert`: paint shows
    /// it) and start painting into it.
    AddLayerMask {
        layer: usize,
        #[serde(default)]
        invert: bool,
    },
    /// Change the layer's mask: on or off, inverted, and whether painting goes into it.
    SetLayerMask {
        layer: usize,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default)]
        invert: Option<bool>,
        #[serde(default)]
        editing: Option<bool>,
    },
    /// Remove the layer's mask (its drawing stays until unused drawings are purged; undo brings
    /// the mask back).
    RemoveLayerMask {
        layer: usize,
    },
    /// One edit of the shot's compositing graph (one undo step).
    EditComp {
        edit: CompEdit,
    },
    /// Several commands as one undo step called `label` (at most [`MAX_BATCH`], none of them a
    /// batch). When one fails, the ones before it are undone and the error is returned, so the
    /// project is as it was.
    Batch {
        label: String,
        commands: Vec<Command>,
    },
}

/// Most commands in one [`Command::Batch`].
pub const MAX_BATCH: usize = 256;

fn centre() -> (f32, f32) {
    (0.5, 0.5)
}

fn yes() -> bool {
    true
}

/// A feather too small to soften anything (left out of saved command files).
fn is_hard(f: &f32) -> bool {
    f.is_nan() || *f < 0.5
}

fn unit() -> f32 {
    1.0
}

fn one_frame() -> u32 {
    1
}

fn layers_entry(e: &Engine, label: &str) -> Entry {
    Entry { label: label.into(), parts: vec![Part::Layers(e.project.layers.clone())] }
}

/// Run `edit` on the layers, recording one undo step; on error the layers are restored.
fn edit_layers(e: &mut Engine, label: &str, edit: impl FnOnce(&mut Engine) -> Result<()>) -> Result<()> {
    let entry = layers_entry(e, label);
    match edit(e) {
        Ok(()) => {
            e.push(entry);
            Ok(())
        }
        Err(err) => {
            entry.swap(&mut e.project);
            Err(err)
        }
    }
}

/// Change layer `layer`'s model as one undo step (an error leaves it as it was).
fn edit_model(e: &mut Engine, layer: usize, label: &str, edit: impl FnOnce(&mut tooncraft_doc::model3d::ModelLayer) -> Result<()>) -> Result<()> {
    if e.project.layers.get(layer).is_some_and(|l| l.model.is_none()) {
        return Err(EngineError::NotAModel(layer));
    }
    edit_layers(e, label, |e| {
        let m = e.project.layer_mut(layer)?.model.as_mut().ok_or(EngineError::NotAModel(layer))?;
        edit(m)
    })
}

fn shot_length() -> u32 {
    48
}

/// A change to the shot list, as one undo step holding the whole project before it (drawing
/// tiles are shared, so this is cheap).
fn shots(e: &mut Engine, label: &str, f: impl FnOnce(&mut tooncraft_doc::Project) -> std::result::Result<(), DocError>) -> Result<()> {
    if e.is_stroking() {
        return Err(EngineError::Busy);
    }
    let before = Box::new(e.project.clone());
    if let Err(x) = f(&mut e.project) {
        e.project = *before;
        return Err(x.into());
    }
    e.push(Entry { label: label.into(), parts: vec![Part::Whole(before)] });
    Ok(())
}

fn reframe(e: &mut Engine, label: &str, width: u32, height: u32, dx: i64, dy: i64) -> Result<()> {
    if e.is_stroking() {
        return Err(EngineError::Busy);
    }
    let before = Box::new(e.project.clone());
    e.project.reframe(width, height, dx, dy)?;
    e.push(Entry { label: label.into(), parts: vec![Part::Whole(before)] });
    Ok(())
}

fn folder_mut<'a>(p: &'a mut tooncraft_doc::Project, name: &str) -> std::result::Result<&'a mut tooncraft_doc::Folder, DocError> {
    p.folders.iter_mut().find(|f| f.name == name).ok_or_else(|| DocError::NoFolder(name.to_string()))
}

/// Run `edit` on the project's folders as one undo step; on error they are restored.
fn folders(e: &mut Engine, label: &str, edit: impl FnOnce(&mut tooncraft_doc::Project) -> std::result::Result<(), DocError>) -> Result<()> {
    let before = e.project.folders.clone();
    match edit(&mut e.project) {
        Ok(()) => {
            e.push(Entry { label: label.into(), parts: vec![Part::Folders(before)] });
            Ok(())
        }
        Err(err) => {
            e.project.folders = before;
            Err(err.into())
        }
    }
}

/// Run `edit` on the shot's cameras and cuts as one undo step when it returns `true` (a change);
/// on error they are restored.
fn cameras(e: &mut Engine, label: &str, edit: impl FnOnce(&mut tooncraft_doc::Project) -> std::result::Result<bool, DocError>) -> Result<()> {
    let before = (e.project.camera.clone(), e.project.cameras.clone(), e.project.camera_cuts.clone());
    match edit(&mut e.project) {
        Ok(changed) => {
            if changed {
                e.push(Entry { label: label.into(), parts: vec![Part::Cameras(before.0, before.1, before.2)] });
            }
            Ok(())
        }
        Err(err) => {
            (e.project.camera, e.project.cameras, e.project.camera_cuts) = before;
            Err(err.into())
        }
    }
}

/// The name of the peg a track makes when none is given.
fn track_name() -> String {
    "Track".into()
}

/// Run `edit` on the project's pegs as one undo step; on error the pegs are restored.
fn pegs(e: &mut Engine, label: &str, edit: impl FnOnce(&mut tooncraft_doc::Project) -> std::result::Result<(), DocError>) -> Result<()> {
    let before = e.project.pegs.clone();
    match edit(&mut e.project) {
        Ok(()) => {
            e.push(Entry { label: label.into(), parts: vec![Part::Pegs(before)] });
            Ok(())
        }
        Err(err) => {
            e.project.pegs = before;
            Err(err.into())
        }
    }
}

/// Key `pose` (its pegs and deformers) at `frame` as one undo step, and with `drive` also record
/// that controller's value there. Refused when the pose fits nothing in the shot.
fn put_pose(e: &mut Engine, label: &str, pose: &tooncraft_doc::pose::Pose, frame: u32, drive: Option<(usize, f32)>) -> Result<()> {
    let before = vec![Part::Pegs(e.project.pegs.clone()), Part::Layers(e.project.layers.clone()), Part::Controllers(e.project.controllers.clone())];
    let n = pose.apply(&mut e.project.pegs, frame) + pose.apply_deformers(&mut e.project.layers, frame);
    let driven = match drive {
        Some((i, v)) => e.project.controllers.get_mut(i).is_some_and(|c| c.set_key(frame, v)),
        None => true,
    };
    if n == 0 || !driven {
        Entry { label: label.into(), parts: before }.swap(&mut e.project);
        return Err(DocError::PoseFitsNoPeg.into());
    }
    e.push(Entry { label: label.into(), parts: before });
    Ok(())
}

/// Change controller `index`'s stops with `edit`, then key every frame the controller has a value
/// on again with the new blend, so no key made from the old stops is left behind. One undo step;
/// nothing changes on an error.
fn edit_stops(
    e: &mut Engine,
    label: &str,
    index: usize,
    edit: impl FnOnce(&mut tooncraft_doc::controller::Controller) -> std::result::Result<(), DocError>,
) -> Result<()> {
    let before = vec![Part::Pegs(e.project.pegs.clone()), Part::Layers(e.project.layers.clone()), Part::Controllers(e.project.controllers.clone())];
    let done = (|| -> Result<()> {
        let c = e.project.controllers.get_mut(index).ok_or(DocError::NoSuchController(index))?;
        edit(c)?;
        let c = c.clone();
        for (frame, value) in &c.keys {
            if let Some(pose) = c.blend(*value) {
                pose.apply(&mut e.project.pegs, *frame);
                pose.apply_deformers(&mut e.project.layers, *frame);
            }
        }
        Ok(())
    })();
    match done {
        Ok(()) => {
            e.push(Entry { label: label.into(), parts: before });
            Ok(())
        }
        Err(err) => {
            Entry { label: String::new(), parts: before }.swap(&mut e.project);
            Err(err)
        }
    }
}

fn controllers(
    e: &mut Engine,
    label: &str,
    edit: impl FnOnce(&mut Vec<tooncraft_doc::controller::Controller>) -> std::result::Result<(), DocError>,
) -> Result<()> {
    let before = e.project.controllers.clone();
    match edit(&mut e.project.controllers) {
        Ok(()) => {
            e.push(Entry { label: label.into(), parts: vec![Part::Controllers(before)] });
            Ok(())
        }
        Err(err) => {
            e.project.controllers = before;
            Err(err.into())
        }
    }
}

fn vector_tolerance() -> f32 {
    0.6
}

fn recolour_tolerance() -> u8 {
    24
}

fn frame_ok(e: &Engine, frame: u32) -> Result<()> {
    if frame >= e.project.length() { Err(DocError::NoFrame(frame).into()) } else { Ok(()) }
}

fn add_tip(e: &mut Engine, id: u64, tip: tooncraft_brush::Tip) -> Result<()> {
    if e.project.tips.len() >= 256 && !e.project.tips.contains_key(&id) {
        return Err(DocError::TooManyDrawings.into());
    }
    let old = e.project.tips.insert(id, std::sync::Arc::new(tip));
    e.push(Entry { label: "Brush tip".into(), parts: vec![Part::Tip { id, tip: old }] });
    Ok(())
}

pub(crate) fn apply(e: &mut Engine, cmd: Command) -> Result<()> {
    match cmd {
        Command::Stroke { layer, frame, brush, samples } => {
            e.begin_stroke(layer, frame, brush)?;
            for s in samples.into_iter().take(1_000_000) {
                e.stroke_to(s)?;
            }
            e.end_stroke()
        }
        Command::Fill { layer, frame, x, y, color, options, reference } => {
            frame_ok(e, frame)?;
            e.fill(layer, frame, x, y, color, options, reference).map(|_| ())
        }
        Command::AutoPaint { layer, from, frames, options, reference } => {
            frame_ok(e, from)?;
            let frames: Vec<u32> = frames.into_iter().filter(|f| *f < e.project.length()).take(4 * crate::auto_paint::MAX_AUTO_DRAWINGS).collect();
            crate::auto_paint::auto_paint(e, layer, from, &frames, options, reference).map(|_| ())
        }
        Command::SwatchFill { palette, swatch, layer, frame, x, y, options, reference, all_frames } => {
            frame_ok(e, frame)?;
            crate::drawing::swatch_fill(e, (palette, swatch), layer, frame, (x, y), options, reference, all_frames)
        }
        Command::FillAllFrames { layer, x, y, color, options, reference } => e.fill_all(layer, x, y, color, options, reference).map(|_| ()),
        Command::Shape { layer, frame, brush, shape, from, to, constrain } => {
            let samples = crate::shapes::samples(shape, from, to, constrain, 1.0);
            let brush = tooncraft_brush::Brush { smoothing: tooncraft_brush::Smoothing { average: 0.0, string: 0.0, catch_up: true }, ..brush };
            let corners = shape == crate::shapes::ShapeKind::Rectangle;
            crate::vector::with_corners(e, layer, corners, |e| apply(e, Command::Stroke { layer, frame, brush, samples }))?;
            if let Some(top) = e.undo.last_mut() {
                top.label = "Shape".into();
            }
            Ok(())
        }
        Command::PathShape { layer, frame, brush, points, closed, curve, outline, fill } => {
            crate::vector::with_corners(e, layer, !curve, |e| crate::drawing::path_shape(e, layer, frame, brush, &points, closed, curve, outline, fill))
        }
        Command::Gradient { layer, frame, kind, from, to, start, end, area, area_rings, stops, feather } => {
            frame_ok(e, frame)?;
            let stops = tooncraft_doc::palette::sanitize_stops(stops);
            let stops = if stops.is_empty() {
                vec![tooncraft_doc::palette::Stop { at: 0.0, rgba: start }, tooncraft_doc::palette::Stop { at: 1.0, rgba: end }]
            } else {
                stops
            };
            crate::drawing::gradient(e, layer, frame, kind, from, to, &stops, area.as_deref(), &area_rings, feather)
        }
        Command::Liquify { layer, frame, mode, brush, points } => {
            frame_ok(e, frame)?;
            crate::liquify::liquify(e, layer, frame, mode, brush, &points)
        }
        Command::CloneStamp { layer, frame, source_layer, offset, tip, points } => {
            frame_ok(e, frame)?;
            crate::clone::clone_stamp(e, layer, frame, source_layer, offset, tip, &points)
        }
        Command::SetLayerOnion { layer, onion } => {
            e.project.layer_mut(layer)?.onion = onion.map(OnionSkin::sanitized);
            e.touch();
            Ok(())
        }
        Command::SetPalettes { palettes } => {
            e.project.palettes = tooncraft_doc::palette::sanitize_all(palettes);
            e.touch();
            Ok(())
        }
        Command::EditSwatch { palette, swatch, rgb, name, update_paint } => crate::drawing::edit_swatch(e, palette, swatch, rgb, name, update_paint),
        Command::SaveToLibrary { layer, from, to, name } => crate::drawing_library::save(e, layer, from, to, &name),
        Command::InsertFromLibrary { item, layer, frame, linked } => crate::drawing_library::insert(e, item, layer, frame, linked),
        Command::RenameLibraryItem { item, name } => crate::drawing_library::rename(e, item, &name),
        Command::RemoveLibraryItem { item } => crate::drawing_library::remove(e, item),
        Command::MoveLibraryItem { item, to } => crate::drawing_library::move_item(e, item, to),
        Command::SaveLibraryFile { item, path } => crate::drawing_library::save_file(e, item, &path),
        Command::OpenLibraryFile { path, placement } => crate::drawing_library::open_file(e, &path, placement),
        Command::RecolourLayer { layer, from, to, tolerance } => crate::drawing::recolour(e, layer, from, to, tolerance),
        Command::CleanScans { layer, options } => crate::scan::clean_scans(e, layer, options),
        Command::SetSymmetry { symmetry } => {
            e.project.symmetry = symmetry.sanitized();
            e.touch();
            Ok(())
        }
        Command::SetRulers { rulers } => {
            e.project.rulers = rulers.sanitized();
            e.touch();
            Ok(())
        }
        Command::SetWorkingSpace { profile, convert } => crate::colour::set_working_space(e, profile, convert),
        Command::SetBitDepth { deep } => crate::colour::set_bit_depth(e, deep),
        Command::SetProofSetup { proof, intent, black_point, paper_white, gamut_warning } => {
            crate::colour::set_proof(e, proof, intent, black_point, paper_white, gamut_warning)
        }
        Command::Text { layer, frame, text, x, y, style } => {
            frame_ok(e, frame)?;
            crate::text::paint_text(e, layer, frame, &text, (x, y), &style)
        }
        Command::NewDrawing { layer, frame } => {
            e.check_unlocked(layer)?;
            if let Some(l) = e.project.layers.get(layer).filter(|l| l.sequence.is_some()) {
                return Err(EngineError::NestedLayer(l.name.clone()));
            }
            frame_ok(e, frame)?;
            let before = Part::Layers(e.project.layers.clone());
            let id = e.project.add_drawing(None)?;
            e.project.layer_mut(layer)?.set_key(frame, id);
            e.push(Entry { label: "New drawing".into(), parts: vec![Part::Drawing { id, surface: None }, before] });
            Ok(())
        }
        Command::DuplicateDrawing { layer, frame } => {
            e.check_unlocked(layer)?;
            frame_ok(e, frame)?;
            let src = e.project.drawing_at(layer, frame).ok_or(EngineError::NoDrawing(frame))?;
            let copy = e.project.drawing(src).cloned().ok_or(EngineError::NoDrawing(frame))?;
            let before = Part::Layers(e.project.layers.clone());
            let id = e.project.add_drawing(Some(copy))?;
            let len = e.project.length();
            let l = e.project.layer_mut(layer)?;
            let (_, end) = l.exposure_range(frame).unwrap_or((frame, frame + 1));
            if end < len {
                l.insert_frame(end);
                l.set_key(end, id);
            } else if frame + 1 < len {
                l.set_key(frame + 1, id);
            } else {
                l.set_key(frame, id);
            }
            let mut parts = vec![Part::Drawing { id, surface: None }, before];
            // a vector drawing's copy keeps its lines
            if let Some(v) = e.project.vectors.get(&src).cloned() {
                e.project.vectors.insert(id, v);
                parts.push(Part::Vector { id, strokes: None });
            }
            e.push(Entry { label: "Duplicate drawing".into(), parts });
            Ok(())
        }
        Command::InsertFrame { layer, frame } => edit_layers(e, "Insert frame", |e| {
            frame_ok(e, frame)?;
            let locked: Vec<bool> = e.project.layers.iter().map(|l| e.project.is_locked(l)).collect();
            for (i, l) in e.project.layers.iter_mut().enumerate() {
                if layer.is_none_or(|t| t == i) && !locked.get(i).copied().unwrap_or(true) {
                    l.insert_frame(frame);
                }
            }
            Ok(())
        }),
        Command::DeleteFrame { layer, frame } => edit_layers(e, "Delete frame", |e| {
            frame_ok(e, frame)?;
            let locked: Vec<bool> = e.project.layers.iter().map(|l| e.project.is_locked(l)).collect();
            for (i, l) in e.project.layers.iter_mut().enumerate() {
                if layer.is_none_or(|t| t == i) && !locked.get(i).copied().unwrap_or(true) {
                    l.delete_frame(frame);
                }
            }
            Ok(())
        }),
        Command::ExtendHold { layer, frame } => edit_layers(e, "Extend hold", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.extend_hold(frame).map_err(DocError::from)?;
            Ok(())
        }),
        Command::SetExposure { layer, frame, length } => edit_layers(e, "Change hold", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.set_exposure_length(frame, length).map_err(DocError::from)?;
            Ok(())
        }),
        Command::ShortenHold { layer, frame } => edit_layers(e, "Shorten hold", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.shorten_hold(frame).map_err(DocError::from)?;
            Ok(())
        }),
        Command::SwapDrawing { layer, frame, drawing } => edit_layers(e, "Swap drawing", |e| {
            e.check_unlocked(layer)?;
            frame_ok(e, frame)?;
            if let Some(d) = drawing
                && e.project.drawing(d).is_none()
            {
                return Err(DocError::NoDrawingId(d.0).into());
            }
            e.project.layer_mut(layer)?.swap(frame, drawing);
            Ok(())
        }),
        Command::FillEmpty { layer } => edit_layers(e, "Fill empty frames", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.fill_empty();
            Ok(())
        }),
        Command::ClearCell { layer, frame } => edit_layers(e, "Clear frame", |e| {
            e.check_unlocked(layer)?;
            frame_ok(e, frame)?;
            e.project.layer_mut(layer)?.clear(frame);
            Ok(())
        }),
        Command::Retime { layer, from, to, step } => edit_layers(e, "Re-time", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.retime(from, to, step).map_err(DocError::from)?;
            Ok(())
        }),
        Command::PasteCells { layer, frame, block, insert, duplicate } => {
            frame_ok(e, frame)?;
            if block.len() > tooncraft_doc::MAX_LAYERS || block.iter().any(|r| r.len() > tooncraft_doc::MAX_FRAMES as usize) {
                return Err(DocError::TooLong.into());
            }
            for i in 0..block.len() {
                e.check_unlocked(layer + i)?;
            }
            let mut parts = vec![Part::Layers(e.project.layers.clone())];
            let mut block = block;
            if duplicate {
                let mut map = std::collections::BTreeMap::new();
                for row in &mut block {
                    for c in row.iter_mut() {
                        if let Cell::Key(d) = *c {
                            let new = match map.get(&d) {
                                Some(n) => *n,
                                None => {
                                    let Some(src) = e.project.drawing(d).cloned() else { continue };
                                    let n = e.project.add_drawing(Some(src))?;
                                    parts.insert(0, Part::Drawing { id: n, surface: None });
                                    // a vector drawing's copy keeps its lines
                                    if let Some(v) = e.project.vectors.get(&d).cloned() {
                                        e.project.vectors.insert(n, v);
                                        parts.insert(0, Part::Vector { id: n, strokes: None });
                                    }
                                    map.insert(d, n);
                                    n
                                }
                            };
                            *c = Cell::Key(new);
                        }
                    }
                }
            }
            for (i, row) in block.iter().enumerate() {
                let ok: Vec<Cell> = row
                    .iter()
                    .map(|c| match c {
                        Cell::Key(d) if e.project.drawing(*d).is_none() => Cell::Blank,
                        c => *c,
                    })
                    .collect();
                e.project.layer_mut(layer + i)?.paste_cells(frame, &ok, insert);
            }
            e.push(Entry { label: "Paste frames".into(), parts });
            Ok(())
        }
        Command::ClearRange { layers, from, to, shift } => edit_layers(e, if shift { "Delete frames" } else { "Clear frames" }, |e| {
            for l in layers {
                e.check_unlocked(l)?;
                e.project.layer_mut(l)?.clear_range(from, to, shift);
            }
            Ok(())
        }),
        Command::Reverse { layer, from, to } => edit_layers(e, "Reverse", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.reverse_range(from, to).map_err(DocError::from)?;
            Ok(())
        }),
        Command::Cycle { layer, from, to, times } => edit_layers(e, "Cycle", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.cycle(from, to, times).map_err(DocError::from)?;
            Ok(())
        }),
        Command::PlaceCapture { layer, frame, path, hold, new_layer } => crate::capture::place_capture(e, layer, frame, &path, hold, new_layer.as_deref()),
        Command::ImportImages { paths, frame, hold, name, options } => crate::import::images(e, &paths, frame, hold.clamp(1, 64), &name, &options),
        Command::TransformSelection { layer, frame, polygon, rings, dx, dy, scale_x, scale_y, angle, skew_x, skew_y, resample, feather } => {
            crate::select::transform(e, layer, frame, (&polygon, &rings, feather), (dx, dy, scale_x, scale_y, angle), (skew_x, skew_y), resample)
        }
        Command::DistortSelection { layer, frame, polygon, rings, corners, resample, feather } => {
            crate::select::distort(e, layer, frame, (&polygon, &rings, feather), corners, resample)
        }
        Command::MeshWarpSelection { layer, frame, polygon, rings, cols, rows, points, resample, feather } => {
            crate::select::mesh_warp(e, layer, frame, (&polygon, &rings, feather), cols, rows, &points, resample)
        }
        Command::ClearSelection { layer, frame, polygon, rings, feather } => crate::select::clear(e, layer, frame, (&polygon, &rings, feather)),
        Command::PastePixels { layer, frame, x, y, width, height, rgba } => crate::select::paste(e, layer, frame, (x, y), width, height, &rgba),
        Command::SetSound { path, offset } => crate::audio::set(e, path.as_deref(), offset),
        Command::SetCameraKey { frame, x, y, zoom, angle, camera } => {
            frame_ok(e, frame)?;
            let (w, h) = (e.project.width(), e.project.height());
            cameras(e, "Camera key", |p| {
                let c = p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?;
                c.set(tooncraft_doc::CameraKey { frame, x, y, zoom, angle }.sanitized(w, h));
                c.enabled = true;
                Ok(true)
            })
        }
        Command::SetCameraTurn { frame, pan, tilt, fov, camera } => {
            frame_ok(e, frame)?;
            cameras(e, "Camera turn", |p| {
                let c = p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?;
                if !c.set_turn(tooncraft_doc::TurnKey { frame, pan, tilt, fov }.sanitized()) {
                    return Err(DocError::TooMany("camera turn keys"));
                }
                c.enabled = true;
                Ok(true)
            })
        }
        Command::SetCameraFocus { frame, depth, blur, camera } => {
            frame_ok(e, frame)?;
            cameras(e, "Camera focus", |p| {
                let c = p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?;
                if !c.set_focus(tooncraft_doc::FocusKey { frame, depth, blur }.sanitized()) {
                    return Err(DocError::TooMany("camera focus keys"));
                }
                c.enabled = true;
                Ok(true)
            })
        }
        Command::RemoveCameraFocus { frame, camera } => {
            cameras(e, "Remove camera focus", |p| Ok(p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?.remove_focus(frame)))
        }
        Command::RemoveCameraTurn { frame, camera } => {
            cameras(e, "Remove camera turn", |p| Ok(p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?.remove_turn(frame)))
        }
        Command::RemoveCameraKey { frame, camera } => {
            cameras(e, "Remove camera key", |p| Ok(p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?.remove(frame)))
        }
        Command::SetCamera { enabled, camera } => cameras(e, "Camera", |p| {
            p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?.enabled = enabled;
            Ok(true)
        }),
        Command::AddCamera { name, from } => cameras(e, "Add camera", |p| {
            if p.cameras.len() >= tooncraft_doc::camera::MAX_CAMERAS {
                return Err(DocError::TooManyCameras);
            }
            let camera = match from {
                Some(i) => p.camera_by_index(i).cloned().ok_or(DocError::NoSuchCamera(i))?,
                None => tooncraft_doc::Camera::default(),
            };
            let name = name.trim().chars().take(tooncraft_doc::camera::MAX_CAMERA_NAME).collect();
            p.cameras.push(tooncraft_doc::ShotCamera { name, camera: tooncraft_doc::Camera { enabled: true, ..camera } });
            Ok(true)
        }),
        Command::RenameCamera { camera, name } => cameras(e, "Rename camera", |p| {
            let c = camera.checked_sub(1).and_then(|i| p.cameras.get_mut(i)).ok_or(DocError::NoSuchCamera(camera))?;
            c.name = name.trim().chars().take(tooncraft_doc::camera::MAX_CAMERA_NAME).collect();
            Ok(true)
        }),
        Command::RemoveCamera { camera } => cameras(e, "Remove camera", |p| {
            let i = camera.checked_sub(1).filter(|i| *i < p.cameras.len()).ok_or(DocError::NoSuchCamera(camera))?;
            p.cameras.remove(i);
            p.camera_cuts.retain(|c| c.camera != camera);
            for c in &mut p.camera_cuts {
                if c.camera > camera {
                    c.camera -= 1;
                }
            }
            Ok(true)
        }),
        Command::SetCameraCut { frame, camera } => {
            frame_ok(e, frame)?;
            cameras(e, "Camera cut", |p| {
                if camera >= p.camera_count() {
                    return Err(DocError::NoSuchCamera(camera));
                }
                match p.camera_cuts.binary_search_by_key(&frame, |c| c.frame) {
                    Ok(i) => p.camera_cuts[i].camera = camera,
                    Err(_) if p.camera_cuts.len() >= tooncraft_doc::camera::MAX_CUTS => return Err(DocError::TooManyCuts),
                    Err(i) => p.camera_cuts.insert(i, tooncraft_doc::CameraCut { frame, camera }),
                }
                Ok(true)
            })
        }
        Command::RemoveCameraCut { frame } => cameras(e, "Remove camera cut", |p| {
            let before = p.camera_cuts.len();
            p.camera_cuts.retain(|c| c.frame != frame);
            Ok(p.camera_cuts.len() != before)
        }),
        Command::AddPeg { name, parent } => pegs(e, "Add peg", |p| p.add_peg(&name, parent).map(|_| ())),
        Command::TrackPoint { layer, from, to, x, y, options, peg, name } => crate::track::run(e, layer, from, to, x, y, options, peg, &name).map(|_| ()),
        Command::AddPegForLayer { layer, name } => {
            e.project.layer(layer)?;
            let parts = vec![Part::Layers(e.project.layers.clone()), Part::Pegs(e.project.pegs.clone())];
            let id = e.project.add_peg(&name, None)?;
            e.project.layer_mut(layer)?.peg = Some(id);
            e.push(Entry { label: "Add peg for layer".into(), parts });
            Ok(())
        }
        Command::DeletePeg { peg } => {
            let parts = vec![Part::Layers(e.project.layers.clone()), Part::Pegs(e.project.pegs.clone())];
            e.project.delete_peg(peg)?;
            e.push(Entry { label: "Delete peg".into(), parts });
            Ok(())
        }
        Command::RenamePeg { peg, name } => pegs(e, "Rename peg", |p| {
            p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?.name = name.chars().take(200).collect();
            Ok(())
        }),
        Command::SetPegParent { peg, parent } => pegs(e, "Peg parent", |p| p.set_peg_parent(peg, parent)),
        Command::SetPegPivot { peg, x, y } => pegs(e, "Peg pivot", |p| {
            let f = |v: f32| if v.is_finite() { v.clamp(-1.0e6, 1.0e6) } else { 0.0 };
            p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?.pivot = (f(x), f(y));
            Ok(())
        }),
        Command::SetPegKey { peg, frame, x, y, angle, scale_x, scale_y, skew, ease } => {
            frame_ok(e, frame)?;
            pegs(e, "Peg key", |p| {
                p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?.set_key(PegKey { frame, x, y, angle, scale_x, scale_y, skew, ease });
                Ok(())
            })
        }
        Command::ImportRig { path, plane, frame } => {
            frame_ok(e, frame)?;
            let left = (e.project.length() - frame) as usize;
            let sk = crate::rig_exchange::read_skeleton(std::path::Path::new(&path), e.project.fps() as f64, left)?;
            let place = crate::rig_exchange::Placement::fit(&sk, plane, (e.project.width(), e.project.height()));
            let before = e.project.pegs.clone();
            match crate::rig_exchange::pegs_from_skeleton(&mut e.project, &sk, plane, place, frame) {
                Ok(_) => {
                    e.push(Entry { label: "Import rig".into(), parts: vec![Part::Pegs(before)] });
                    Ok(())
                }
                Err(err) => {
                    e.project.pegs = before;
                    Err(err)
                }
            }
        }
        Command::ExportRig { peg, path, frame } => {
            frame_ok(e, frame)?;
            if !std::path::Path::new(&path).extension().is_some_and(|x| x.eq_ignore_ascii_case("glb")) {
                return Err(EngineError::Import(format!("{path}: a rig for 3D apps is written as a .glb file")));
            }
            let sk = crate::rig_exchange::skeleton_from_pegs(&e.project, peg, frame, frame).ok_or(DocError::NoPeg(peg.0))?;
            let bytes = crate::rig_exchange::skeleton_glb(&sk)?;
            craft_atomic::atomic_write(std::path::Path::new(&path), &bytes).map_err(|err| EngineError::Import(format!("{path}: {err}")))?;
            Ok(())
        }
        Command::AddDeformer { layer, kind, points, name, reach } => edit_layers(e, "Add deformer", |e| {
            let n = points.len();
            let l = e.project.layer_mut(layer)?;
            if l.deformers.len() >= tooncraft_doc::deform::MAX_DEFORMERS {
                return Err(DocError::TooManyDeformers.into());
            }
            let label = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("{} {}", kind.label(), l.deformers.len() + 1));
            let mut d = tooncraft_doc::deform::Deformer::new(&label, kind, points).ok_or(DocError::DeformerPoints(kind.label(), n))?;
            d.reach = reach.unwrap_or(0.0);
            l.deformers.push(d.sanitized());
            tooncraft_doc::deform::give_ids(&mut l.deformers);
            Ok(())
        }),
        Command::RemoveDeformer { layer, index } => edit_layers(e, "Remove deformer", |e| {
            let l = e.project.layer_mut(layer)?;
            if index >= l.deformers.len() {
                return Err(DocError::NoSuchDeformer(index).into());
            }
            l.deformers.remove(index);
            Ok(())
        }),
        Command::SetDeformer { layer, index, name, reach, enabled, rest } => edit_layers(e, "Deformer settings", |e| {
            let d = e.project.layer_mut(layer)?.deformers.get_mut(index).ok_or(DocError::NoSuchDeformer(index))?;
            if let Some(n) = name {
                d.name = n;
            }
            if let Some(r) = reach {
                d.reach = r;
            }
            if let Some(v) = enabled {
                d.enabled = v;
            }
            if let Some(r) = rest {
                if !d.kind.fits(r.len()) {
                    return Err(DocError::DeformerPoints(d.kind.label(), r.len()).into());
                }
                d.rest = r;
            }
            *d = d.clone().sanitized();
            Ok(())
        }),
        Command::SetDeformerKey { layer, index, frame, points, ease } => {
            frame_ok(e, frame)?;
            edit_layers(e, "Pose deformer", |e| {
                let d = e.project.layer_mut(layer)?.deformers.get_mut(index).ok_or(DocError::NoSuchDeformer(index))?;
                let n = points.len();
                if n != d.rest.len() {
                    return Err(DocError::DeformerPoints(d.kind.label(), n).into());
                }
                if !d.set_key(frame, points, ease) {
                    return Err(DocError::TooManyDeformerKeys.into());
                }
                Ok(())
            })
        }
        Command::RemoveDeformerKey { layer, index, frame } => edit_layers(e, "Remove deformer key", |e| {
            let d = e.project.layer_mut(layer)?.deformers.get_mut(index).ok_or(DocError::NoSuchDeformer(index))?;
            if !d.remove_key(frame) { Err(DocError::NoKey(frame).into()) } else { Ok(()) }
        }),
        Command::SaveRigTemplate { peg, path } => crate::rig::save_template(e, peg, &path),
        Command::InsertRigTemplate { path } => {
            let t = crate::rig::read_template(&path)?;
            crate::rig::insert(e, t)
        }
        Command::AddController { name } => {
            if e.project.controllers.len() >= tooncraft_doc::controller::MAX_CONTROLLERS {
                return Err(DocError::TooManyControllers.into());
            }
            let before = Part::Controllers(e.project.controllers.clone());
            let n = e.project.controllers.len() + 1;
            let name = if name.trim().is_empty() { format!("Controller {n}") } else { name };
            e.project.controllers.push(tooncraft_doc::controller::Controller::new(&name));
            e.push(Entry { label: "Add controller".into(), parts: vec![before] });
            Ok(())
        }
        Command::RemoveController { index } => controllers(e, "Remove controller", |c| {
            if index >= c.len() {
                return Err(DocError::NoSuchController(index));
            }
            c.remove(index);
            Ok(())
        }),
        Command::RenameController { index, name } => controllers(e, "Rename controller", |c| {
            let k = c.get_mut(index).ok_or(DocError::NoSuchController(index))?;
            k.name = name;
            *k = k.clone().sanitized();
            Ok(())
        }),
        Command::SetControllerStop { index, at, pose } => {
            let p = e.project.poses.get(pose).cloned().ok_or(DocError::NoSuchPose(pose))?;
            edit_stops(e, "Controller stop", index, |k| if k.set_stop(at, p) { Ok(()) } else { Err(DocError::TooManyStops) })
        }
        Command::RemoveControllerStop { index, stop } => edit_stops(e, "Remove controller stop", index, |k| {
            if stop >= k.stops.len() {
                return Err(DocError::NoSuchStop(stop));
            }
            k.stops.remove(stop);
            Ok(())
        }),
        Command::RemoveControllerKey { index, frame } => {
            let before = vec![Part::Pegs(e.project.pegs.clone()), Part::Layers(e.project.layers.clone()), Part::Controllers(e.project.controllers.clone())];
            let c = e.project.controllers.get_mut(index).ok_or(DocError::NoSuchController(index))?;
            let n = c.keys.len();
            c.keys.retain(|k| k.0 != frame);
            if c.keys.len() == n {
                return Err(DocError::NoKey(frame).into());
            }
            let driven = c.stops.clone();
            for s in &driven {
                for (id, _) in &s.pose.keys {
                    if let Some(p) = e.project.peg_mut(*id) {
                        p.keys.retain(|k| k.frame != frame);
                    }
                }
                for d in &s.pose.deformers {
                    if let Some(def) = e.project.layers.iter_mut().find(|l| l.id == d.layer).and_then(|l| l.deformers.iter_mut().find(|x| x.id == d.deformer)) {
                        def.remove_key(frame);
                    }
                }
            }
            e.push(Entry { label: "Remove controller key".into(), parts: before });
            Ok(())
        }
        Command::SetControllerValue { index, frame, value } => {
            frame_ok(e, frame)?;
            let c = e.project.controllers.get(index).ok_or(DocError::NoSuchController(index))?;
            let pose = c.blend(value).ok_or(DocError::NoStops)?;
            put_pose(e, "Set controller", &pose, frame, Some((index, value)))
        }
        Command::SavePose { peg, frame, name } => {
            frame_ok(e, frame)?;
            if e.project.poses.len() >= tooncraft_doc::pose::MAX_POSES {
                return Err(DocError::TooManyPoses.into());
            }
            let pose = tooncraft_doc::pose::Pose::capture_rig(&e.project.pegs, &e.project.layers, peg, frame, &name).ok_or(DocError::NoPeg(peg.0))?;
            let before = Part::Poses(e.project.poses.clone());
            e.project.poses.push(pose);
            e.push(Entry { label: "Save pose".into(), parts: vec![before] });
            Ok(())
        }
        Command::ApplyPose { index, frame } => {
            frame_ok(e, frame)?;
            let pose = e.project.poses.get(index).cloned().ok_or(DocError::NoSuchPose(index))?;
            put_pose(e, "Apply pose", &pose, frame, None)
        }
        Command::RenamePose { index, name } => {
            let before = Part::Poses(e.project.poses.clone());
            let pose = e.project.poses.get_mut(index).ok_or(DocError::NoSuchPose(index))?;
            pose.name = name.trim().chars().take(tooncraft_doc::pose::MAX_POSE_NAME).collect();
            e.push(Entry { label: "Rename pose".into(), parts: vec![before] });
            Ok(())
        }
        Command::RemovePose { index } => {
            if index >= e.project.poses.len() {
                return Err(DocError::NoSuchPose(index).into());
            }
            let before = Part::Poses(e.project.poses.clone());
            e.project.poses.remove(index);
            e.push(Entry { label: "Remove pose".into(), parts: vec![before] });
            Ok(())
        }
        Command::SetPegKeys { peg, keys } => {
            if keys.len() > tooncraft_doc::peg::MAX_PEG_KEYS {
                return Err(DocError::TooManyPegKeys.into());
            }
            if let Some(k) = keys.iter().find(|k| k.frame >= e.project.length()) {
                return Err(DocError::NoFrame(k.frame).into());
            }
            if keys.is_empty() {
                return Ok(());
            }
            pegs(e, "Record motion", |p| {
                let pg = p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?;
                let new = keys.iter().filter(|k| !pg.has_key(k.frame)).map(|k| k.frame).collect::<std::collections::BTreeSet<_>>().len();
                if pg.keys.len() + new > tooncraft_doc::peg::MAX_PEG_KEYS {
                    return Err(DocError::TooManyPegKeys);
                }
                for k in keys {
                    pg.set_key(k);
                }
                Ok(())
            })
        }
        Command::RemovePegKey { peg, frame } => pegs(e, "Remove peg key", |p| {
            p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?.remove_key(frame);
            Ok(())
        }),
        Command::MovePegKeys { peg, frames, by_frames, channel, by_value } => {
            let last = e.project.length().saturating_sub(1);
            let label = if by_frames == 0 && channel.is_some() { "Change key values" } else { "Move keys" };
            pegs(e, label, |p| {
                p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?.move_keys(&frames, by_frames, channel, by_value, last)?;
                Ok(())
            })
        }
        Command::SetPegEases { peg, frames, ease } => pegs(e, "Ease keys", |p| {
            p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?.set_eases(&frames, ease);
            Ok(())
        }),
        Command::RemovePegKeys { peg, frames } => pegs(e, "Remove peg keys", |p| {
            let pg = p.peg_mut(peg).ok_or(DocError::NoPeg(peg.0))?;
            for f in frames.iter().take(tooncraft_doc::peg::MAX_PEG_KEYS) {
                pg.remove_key(*f);
            }
            Ok(())
        }),
        Command::SetLayerPeg { layer, peg } => edit_layers(e, "Layer peg", |e| {
            if let Some(id) = peg
                && e.project.peg(id).is_none()
            {
                return Err(DocError::NoPeg(id.0).into());
            }
            e.project.layer_mut(layer)?.peg = peg;
            Ok(())
        }),
        Command::SetLayerVector { layer, vector } => edit_layers(e, "Vector layer", |e| {
            e.project.layer_mut(layer)?.vector = vector;
            Ok(())
        }),
        Command::VectorStroke { layer, frame, color, points, tolerance, style } => crate::vector::add_stroke(e, layer, frame, color, &points, tolerance, style),
        Command::EditVector { layer, frame, edit } => crate::vector::edit(e, layer, frame, edit),
        Command::SetLayerDepth { layer, depth } => edit_layers(e, "Layer depth", |e| {
            let d = if depth.is_finite() { depth.clamp(tooncraft_doc::camera::MIN_DEPTH, tooncraft_doc::camera::MAX_DEPTH) } else { 0.0 };
            e.project.layer_mut(layer)?.depth = d;
            Ok(())
        }),
        Command::AddCameraShake { shake, camera } => {
            let c = e.project.camera_by_index(camera).ok_or(DocError::NoSuchCamera(camera))?;
            if c.shakes.len() >= tooncraft_doc::camera::MAX_SHAKES {
                return Err(EngineError::Limit("camera shakes"));
            }
            cameras(e, "Camera shake", |p| {
                let c = p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?;
                c.shakes.push(shake.sanitized());
                c.enabled = true;
                Ok(true)
            })
        }
        Command::RemoveCameraShake { index, camera } => {
            let c = e.project.camera_by_index(camera).ok_or(DocError::NoSuchCamera(camera))?;
            if index >= c.shakes.len() {
                return Err(EngineError::Limit("camera shake index"));
            }
            cameras(e, "Remove camera shake", |p| {
                p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?.shakes.remove(index);
                Ok(true)
            })
        }
        Command::AddTip { id, name, width, height, alpha } => {
            let tip = tooncraft_brush::Tip::new(&name, width, height, alpha).ok_or(tooncraft_raster::RasterError::BadImage { got: 0, want: 1 })?;
            add_tip(e, id, tip)
        }
        Command::AddGrainFromImage { id, path } => {
            let tip = crate::preset::grain_from_image(&path).map_err(EngineError::Import)?;
            add_tip(e, id, tip)
        }
        Command::AddTipFromImage { id, path } => {
            let tip = crate::preset::tip_from_image(&path).map_err(EngineError::Import)?;
            add_tip(e, id, tip)
        }
        Command::ImportLayers { path, frame } => crate::interchange::layers(e, &path, frame),
        Command::ImportGif { path, frame } => crate::interchange::gif(e, &path, frame),
        Command::ImportVideo { path, frame, options } => crate::interchange::video(e, &path, frame, &options),
        Command::ImportSheet { path } => crate::interchange::sheet(e, &path),
        Command::ImportBoards { path, frame, camera } => crate::boards::import(e, &path, frame, camera),
        Command::MoveSound { offset, index } => crate::audio::edit(e, index, "Move sound", |c| {
            c.offset = offset;
            true
        }),
        Command::AddSound { path, offset, track } => crate::audio::add(e, &path, offset, track),
        Command::RemoveSound { index } => crate::audio::remove(e, index),
        Command::SplitSound { index, frame } => crate::audio::split(e, index, frame),
        Command::DuplicateSound { index, offset } => crate::audio::duplicate(e, index, offset),
        Command::SetSoundClip { index, track, offset, trim_start, length, to_end, fade_in, fade_out, volume, muted } => {
            crate::audio::edit(e, index, "Sound clip", |c| {
                if let Some(v) = track {
                    c.track = v;
                }
                if let Some(v) = offset {
                    c.offset = v;
                }
                if let Some(v) = trim_start {
                    c.trim_start = v;
                }
                if let Some(v) = length {
                    c.length = Some(v);
                }
                if to_end {
                    c.length = None;
                }
                if let Some(v) = fade_in {
                    c.fade_in = v;
                }
                if let Some(v) = fade_out {
                    c.fade_out = v;
                }
                if let Some(v) = volume {
                    c.volume = v;
                }
                if let Some(v) = muted {
                    c.muted = v;
                }
                true
            })
        }
        Command::SetVolumeKey { index, frame, gain } => crate::audio::edit(e, index, "Volume key", |c| c.set_volume_key(frame, gain)),
        Command::RemoveVolumeKey { index, frame } => crate::audio::edit(e, index, "Remove volume key", |c| {
            let n = c.volume_keys.len();
            c.volume_keys.retain(|k| k.frame != frame);
            c.volume_keys.len() != n
        }),
        Command::SetMouth { layer, mouth, drawing } => edit_layers(e, "Mouth chart", |e| {
            if let Some(d) = drawing
                && e.project.drawing(d).is_none()
            {
                return Err(EngineError::Import(format!("there is no drawing {}", d.0)));
            }
            let l = e.project.layer_mut(layer)?;
            match drawing {
                Some(d) => {
                    l.mouth_chart.insert(mouth, d);
                }
                None => {
                    l.mouth_chart.remove(&mouth);
                }
            }
            Ok(())
        }),
        Command::LipSync { layer, from, settings } => crate::lipsync::detect(e, layer, from, settings).map(|_| ()),
        Command::LipSyncText { layer, from, text, settings } => crate::lipsync::from_text(e, layer, from, &text, settings).map(|_| ()),
        Command::ImportMouthSheet { layer, path, from } => crate::lipsync::import(e, layer, &path, from).map(|_| ()),
        Command::SetAudioTrack { track, name, muted, solo, volume } => crate::audio::set_track(e, track, |t| {
            if let Some(v) = name {
                t.name = v;
            }
            if let Some(v) = muted {
                t.muted = v;
            }
            if let Some(v) = solo {
                t.solo = v;
            }
            if let Some(v) = volume {
                t.volume = v;
            }
        }),
        Command::ClearDrawing { layer, frame } => {
            e.check_unlocked(layer)?;
            let d = e.project.drawing_at(layer, frame).ok_or(EngineError::NoDrawing(frame))?;
            let s = e.project.drawing_mut(d).ok_or(EngineError::NoDrawing(frame))?;
            let indices: Vec<u32> = s.tiles().map(|(i, _)| i).collect();
            let mut tiles = Vec::with_capacity(indices.len());
            for i in indices {
                if let Ok(old) = s.swap_tile(i, None) {
                    tiles.push((i, old));
                }
            }
            e.push(Entry { label: "Clear drawing".into(), parts: vec![Part::Tiles { drawing: d, tiles }] });
            Ok(())
        }
        Command::AddColourLayer { layer } => edit_layers(e, "Add colour layer", |e| {
            let l = e.project.layer(layer)?;
            if l.colour_of.is_some() {
                return Err(EngineError::Import("a colour layer cannot have a colour layer of its own".into()));
            }
            let (id, name) = (l.id, format!("{} colour", l.name));
            let at = e.project.add_layer(&name, layer)?;
            e.project.layer_mut(at)?.colour_of = Some(id);
            Ok(())
        }),
        Command::SetColourOf { layer, line } => edit_layers(e, "Link colour layer", |e| {
            let id = match line {
                Some(li) if li == layer => return Err(EngineError::Import("a layer cannot colour itself".into())),
                Some(li) => {
                    let l = e.project.layer(li)?;
                    if l.colour_of.is_some() {
                        return Err(EngineError::Import("the line layer is itself a colour layer".into()));
                    }
                    Some(l.id)
                }
                None => None,
            };
            let c = e.project.layer_mut(layer)?;
            c.colour_of = id;
            if id.is_some() {
                // drawings already on the layer are not the colour of any line drawing
                c.colour_pairs.clear();
            }
            Ok(())
        }),
        Command::AddLayer { name, index } => edit_layers(e, "Add layer", |e| {
            let at = index.unwrap_or(e.project.layers.len());
            e.project.add_layer(&name, at)?;
            Ok(())
        }),
        Command::AddModelLayer { name, path, index } => {
            use tooncraft_doc::model3d::{MAX_SHOT_MODEL_TRIANGLES, ModelLayer, ModelSource};
            let source = match path {
                Some(path) => {
                    let mesh = tooncraft_interop::model::read_model_file(std::path::Path::new(&path)).map_err(|err| EngineError::Import(err.to_string()))?;
                    ModelSource::Mesh(std::sync::Arc::new(mesh))
                }
                None => ModelSource::Figure,
            };
            let adds = match &source {
                ModelSource::Mesh(m) => m.triangles.len(),
                ModelSource::Figure => 0,
            };
            if crate::layerops::model_triangles(&e.project) + adds > MAX_SHOT_MODEL_TRIANGLES {
                return Err(EngineError::ModelsTooLarge);
            }
            let (w, h) = (e.project.width(), e.project.height());
            edit_layers(e, "Add 3D reference", |e| {
                let at = index.unwrap_or(e.project.layers.len());
                let li = e.project.add_layer(&name, at)?;
                e.project.layer_mut(li)?.model = Some(ModelLayer::new(source, w, h));
                Ok(())
            })
        }
        Command::SetModelKey { layer, frame, x, y, depth, pan, tilt, roll, size } => {
            frame_ok(e, frame)?;
            let (w, h) = (e.project.width(), e.project.height());
            edit_model(e, layer, "Place model", |m| {
                m.set_key(tooncraft_doc::model3d::ModelKey { frame, x, y, depth, pan, tilt, roll, size }.sanitized(w, h));
                Ok(())
            })
        }
        Command::RemoveModelKey { layer, frame } => edit_model(e, layer, "Remove model key", |m| {
            m.remove_key(frame);
            Ok(())
        }),
        Command::SetModelJoint { layer, frame, joint, bend, twist, swing } => {
            frame_ok(e, frame)?;
            edit_model(e, layer, "Pose figure", |m| {
                if !matches!(m.source, tooncraft_doc::model3d::ModelSource::Figure) {
                    return Err(EngineError::NotAFigure);
                }
                m.set_joint(frame, joint, [bend, twist, swing]);
                Ok(())
            })
        }
        Command::RemoveModelPose { layer, frame } => edit_model(e, layer, "Remove pose key", |m| {
            m.remove_pose(frame);
            Ok(())
        }),
        Command::SetModelLook { layer, look, tint } => edit_model(e, layer, "Model look", |m| {
            if let Some(l) = look {
                m.look = l;
            }
            if let Some(t) = tint {
                m.tint = t;
            }
            Ok(())
        }),
        Command::DeleteLayer { layer } => edit_layers(e, "Delete layer", |e| {
            e.project.delete_layer(layer)?;
            Ok(())
        }),
        Command::RenameLayer { layer, name } => edit_layers(e, "Rename layer", |e| {
            e.project.layer_mut(layer)?.name = name.chars().take(200).collect();
            Ok(())
        }),
        Command::MoveLayer { from, to } => edit_layers(e, "Move layer", |e| {
            e.project.move_layer(from, to)?;
            Ok(())
        }),
        Command::SetLayer { layer, visible, locked, opacity } => edit_layers(e, "Layer settings", |e| {
            let l = e.project.layer_mut(layer)?;
            if let Some(v) = visible {
                l.visible = v;
            }
            if let Some(v) = locked {
                l.locked = v;
            }
            if let Some(o) = opacity.filter(|o| o.is_finite()) {
                l.opacity = o.clamp(0.0, 1.0);
            }
            Ok(())
        }),
        Command::SetLayerBlend { layer, blend } => edit_layers(e, "Blend mode", |e| {
            e.project.layer_mut(layer)?.blend = blend;
            Ok(())
        }),
        Command::SetLayerLockAlpha { layer, lock } => edit_layers(e, "Lock transparency", |e| {
            e.project.layer_mut(layer)?.lock_alpha = lock;
            Ok(())
        }),
        Command::DuplicateLayer { layer } => crate::layerops::duplicate(e, layer),
        Command::MergeDown { layer } => crate::layerops::merge(e, crate::layerops::Merge::Down(layer)),
        Command::MergeVisible => crate::layerops::merge(e, crate::layerops::Merge::Visible),
        Command::Flatten => crate::layerops::merge(e, crate::layerops::Merge::Flatten),
        Command::CopyLayerProperties { from, to } => edit_layers(e, "Copy layer properties", |e| crate::layerops::copy_properties(e, from, to)),
        Command::SetLayerColor { layer, color } => edit_layers(e, "Layer colour", |e| {
            e.project.layer_mut(layer)?.color = color;
            Ok(())
        }),
        Command::SetLayerFolder { layer, folder } => {
            let parts = vec![Part::Folders(e.project.folders.clone()), Part::Layers(e.project.layers.clone())];
            let folder = folder.map(|f| f.chars().take(200).collect::<String>()).filter(|f| !f.trim().is_empty());
            e.project.layer_mut(layer)?.folder = folder.clone();
            if let Some(name) = folder
                && !e.project.folders.iter().any(|f| f.name == name)
            {
                if e.project.folders.len() >= 512 {
                    return Err(DocError::TooManyLayers.into());
                }
                e.project.folders.push(tooncraft_doc::Folder::new(&name));
            }
            // drop folders nobody is in (directly or through folders in them)
            e.project.prune_folders();
            e.push(Entry { label: "Layer folder".into(), parts });
            Ok(())
        }
        Command::SetFolder { name, visible, opacity, collapsed } => {
            let before = Part::Folders(e.project.folders.clone());
            let f = folder_mut(&mut e.project, &name)?;
            if let Some(v) = visible {
                f.visible = v;
            }
            if let Some(o) = opacity.filter(|o| o.is_finite()) {
                f.opacity = o.clamp(0.0, 1.0);
            }
            if let Some(c) = collapsed {
                f.collapsed = c;
            }
            e.push(Entry { label: "Folder".into(), parts: vec![before] });
            Ok(())
        }
        Command::ResizeCanvas { width, height, anchor } => {
            let a = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
            let dx = ((width as f64 - e.project.width() as f64) * a(anchor.0) as f64).round() as i64;
            let dy = ((height as f64 - e.project.height() as f64) * a(anchor.1) as f64).round() as i64;
            reframe(e, "Canvas size", width, height, dx, dy)
        }
        Command::CropCanvas { x, y, width, height } => reframe(e, "Crop canvas", width, height, -x, -y),
        Command::SetMark { layer, frame, mark } => {
            frame_ok(e, frame)?;
            let d = e.project.drawing_at(layer, frame).ok_or(EngineError::NoDrawing(frame))?;
            let before = Part::Marks(e.project.marks.clone());
            match mark {
                Some(m) => e.project.marks.insert(d, m),
                None => e.project.marks.remove(&d),
            };
            e.push(Entry { label: "Mark drawing".into(), parts: vec![before] });
            Ok(())
        }
        Command::SetDrawingName { layer, frame, name } => {
            frame_ok(e, frame)?;
            let d = e.project.drawing_at(layer, frame).ok_or(EngineError::NoDrawing(frame))?;
            let before = Part::Names(e.project.drawing_names.clone());
            e.project.set_drawing_name(d, &name)?;
            e.push(Entry { label: "Name drawing".into(), parts: vec![before] });
            Ok(())
        }
        Command::SwapFromHere { layer, frame, drawing }
            if e.project.layers.get(layer).and_then(|l| l.cells.get(frame as usize)) == Some(&Cell::Key(drawing)) =>
        {
            // already keyed here: nothing to do, and no empty undo step
            Ok(())
        }
        Command::SwapFromHere { layer, frame, drawing } => edit_layers(e, "Swap drawing", |e| {
            e.check_unlocked(layer)?;
            frame_ok(e, frame)?;
            if e.project.drawing(drawing).is_none() {
                return Err(DocError::NoDrawingId(drawing.0).into());
            }
            e.project.layer_mut(layer)?.set_key(frame, drawing);
            Ok(())
        }),
        Command::ExposeNamed { layer, frame, name } => edit_layers(e, "Expose drawing", |e| {
            e.check_unlocked(layer)?;
            frame_ok(e, frame)?;
            let id = e.project.drawing_by_name(&name).ok_or_else(|| DocError::NoDrawingNamed(name.clone()))?;
            let len = e.project.length();
            let l = e.project.layer_mut(layer)?;
            let next_is_hold = frame + 1 < len && matches!(l.cells.get(frame as usize + 1), Some(Cell::Hold));
            let old = l.drawing_at(frame);
            l.set_key(frame, id);
            // only this frame changes: the rest of the hold it cut keeps showing the old drawing
            if next_is_hold && let Some(old) = old.filter(|o| *o != id) {
                l.set_key(frame + 1, old);
            }
            Ok(())
        }),
        Command::SetMarker { frame, text } => {
            let before = Part::Markers(e.project.markers.clone());
            e.project.set_marker(frame, &text)?; // refuses before changing anything
            e.push(Entry { label: "Marker".into(), parts: vec![before] });
            Ok(())
        }
        Command::RemoveMarker { frame } => {
            if !e.project.markers.contains_key(&frame) {
                return Ok(());
            }
            let before = Part::Markers(e.project.markers.clone());
            e.project.markers.remove(&frame);
            e.push(Entry { label: "Remove marker".into(), parts: vec![before] });
            Ok(())
        }
        Command::AddComment { frame, author, text } => {
            frame_ok(e, frame)?;
            crate::review::add_comment(e, frame, &author, &text)
        }
        Command::ReplyToComment { id, author, text } => crate::review::reply(e, id, &author, &text),
        Command::EditComment { id, text } => crate::review::edit(e, id, &text),
        Command::ResolveComment { id, resolved } => crate::review::resolve(e, id, resolved),
        Command::RemoveComment { id } => crate::review::remove(e, id),
        Command::AddReviewNote { frame, points, colour, width } => {
            frame_ok(e, frame)?;
            crate::review::add_note(e, frame, points, colour, width)
        }
        Command::ClearReviewNotes { frame } => crate::review::clear_notes(e, frame),
        Command::ApplyTiming { layer, from, to, preset } => edit_layers(e, "Timing preset", |e| {
            e.check_unlocked(layer)?;
            e.project.layer_mut(layer)?.apply_timing(from, to, &preset).map_err(DocError::from)?;
            Ok(())
        }),
        Command::RetimeBetweenKeys { layer, from, to, ease } => edit_layers(e, "Re-time between keys", |e| {
            e.check_unlocked(layer)?;
            let marks = e.project.marks.clone();
            let anchor = |d| marks.get(&d).is_some_and(|m: &Mark| m.is_anchor());
            e.project.layer_mut(layer)?.retime_between_anchors(from, to, anchor, ease).map_err(DocError::from)?;
            Ok(())
        }),
        Command::AddInbetweens { layer, frame, count, ease, guides } => crate::inbetween::add(e, layer, frame, count, ease, guides),
        Command::GenerateInbetweens { layer, frame, count, ease } => crate::inbetween::generate(e, layer, frame, count, ease),
        Command::SetLayerClip { layer, clip } => edit_layers(e, "Clipping", |e| {
            e.project.layer_mut(layer)?.clip = clip;
            Ok(())
        }),
        Command::SetFolderLock { name, locked } => folders(e, "Lock folder", |p| {
            folder_mut(p, &name)?.locked = locked;
            Ok(())
        }),
        Command::SetFolderColor { name, color } => folders(e, "Folder colour", |p| {
            folder_mut(p, &name)?.color = color;
            Ok(())
        }),
        Command::SetFolderParent { name, parent } => folders(e, "Folder parent", |p| {
            folder_mut(p, &name)?;
            if let Some(q) = &parent {
                if p.folder(q).is_none() {
                    return Err(DocError::NoFolder(q.clone()));
                }
                if p.folder_would_loop(&name, q) {
                    return Err(DocError::FolderLoop);
                }
            }
            folder_mut(p, &name)?.parent = parent;
            Ok(())
        }),
        Command::RenameFolder { name, to } => {
            let to: String = to.chars().take(200).collect();
            if to.trim().is_empty() || e.project.folder(&to).is_some() {
                return Err(DocError::FolderName(to).into());
            }
            let parts = vec![Part::Folders(e.project.folders.clone()), Part::Layers(e.project.layers.clone())];
            folder_mut(&mut e.project, &name)?.name = to.clone();
            for f in &mut e.project.folders {
                if f.parent.as_deref() == Some(name.as_str()) {
                    f.parent = Some(to.clone());
                }
            }
            for l in &mut e.project.layers {
                if l.folder.as_deref() == Some(name.as_str()) {
                    l.folder = Some(to.clone());
                }
            }
            e.push(Entry { label: "Rename folder".into(), parts });
            Ok(())
        }
        Command::AddFolder { name, parent, layers } => {
            let name: String = name.chars().take(200).collect();
            if name.trim().is_empty() || e.project.folder(&name).is_some() {
                return Err(DocError::FolderName(name).into());
            }
            if e.project.folders.len() >= tooncraft_doc::MAX_FOLDERS {
                return Err(EngineError::Limit("folders"));
            }
            if let Some(q) = &parent {
                if e.project.folder(q).is_none() {
                    return Err(DocError::NoFolder(q.clone()).into());
                }
                if e.project.folder_depth(q) + 1 >= tooncraft_doc::MAX_FOLDER_DEPTH {
                    return Err(DocError::FolderLoop.into());
                }
            }
            for &l in &layers {
                e.project.layer(l)?;
            }
            let parts = vec![Part::Folders(e.project.folders.clone()), Part::Layers(e.project.layers.clone())];
            e.project.folders.push(tooncraft_doc::Folder { parent, ..tooncraft_doc::Folder::new(&name) });
            for l in layers {
                e.project.layer_mut(l)?.folder = Some(name.clone());
            }
            e.push(Entry { label: "New folder".into(), parts });
            Ok(())
        }
        Command::SetLength { frames } => {
            let before = Part::Length { length: e.project.length(), layers: e.project.layers.clone() };
            e.project.set_length(frames)?;
            e.push(Entry { label: "Shot length".into(), parts: vec![before] });
            Ok(())
        }
        Command::SetFps { fps } => {
            let before = Part::Fps(e.project.fps());
            e.project.set_fps(fps)?;
            e.push(Entry { label: "Frame rate".into(), parts: vec![before] });
            Ok(())
        }
        Command::PurgeUnused => {
            let mut parts = vec![Part::Marks(e.project.marks.clone())];
            let unused = e.project.unused_drawings();
            e.project.marks.retain(|d, _| !unused.contains(d));
            for id in e.project.unused_drawings() {
                let s = e.project.swap_drawing(id, None);
                parts.push(Part::Drawing { id, surface: s });
                // its vector lines go with it
                if let Some(v) = e.project.vectors.remove(&id) {
                    parts.push(Part::Vector { id, strokes: Some(v) });
                }
            }
            e.push(Entry { label: "Purge unused drawings".into(), parts });
            Ok(())
        }
        Command::SetOnion { onion } => {
            e.project.onion = onion.sanitized();
            e.touch();
            Ok(())
        }
        Command::TogglePin { layer, frame } => {
            frame_ok(e, frame)?;
            let id = e.project.layer(layer)?.id;
            e.project.light_table.toggle(Pin::new(id, frame));
            e.touch();
            Ok(())
        }
        Command::ShiftPin { index, x, y, turn } => {
            let pin = e.project.light_table.pins.get_mut(index).ok_or(DocError::NoSuchPin(index))?;
            pin.shift = tooncraft_doc::PinShift { x, y, turn }.sanitized();
            e.touch();
            Ok(())
        }
        Command::SetLightTable { enabled, opacity } => {
            if let Some(v) = enabled {
                e.project.light_table.enabled = v;
            }
            if let Some(o) = opacity.filter(|o| o.is_finite()) {
                e.project.light_table.opacity = o.clamp(0.0, 1.0);
            }
            e.touch();
            Ok(())
        }
        Command::SetPaper { color } => {
            e.project.paper.color = color;
            e.touch();
            Ok(())
        }
        Command::SetPaperTexture { texture } => {
            let texture = texture.sanitized();
            if let Some(i) = texture.image.filter(|i| !e.project.tips.contains_key(i)) {
                return Err(EngineError::NoGrainImage(i));
            }
            e.project.paper.texture = texture;
            e.touch();
            Ok(())
        }
        Command::AddEffect { layer, effect, index } => crate::effects::add(e, layer, effect, index),
        Command::AddEffects { layer, effects } => crate::effects::add_all(e, layer, effects),
        Command::SetEffect { layer, index, effect } => crate::effects::edit(e, layer, index, "Effect", |fx| {
            *fx = effect.sanitized();
            true
        }),
        Command::EditEffect { layer, index, frame, value } => crate::effects::edit(e, layer, index, "Effect settings", |fx| fx.edit(frame, value)),
        Command::SetEffectKey { layer, index, frame, value } => crate::effects::edit(e, layer, index, "Effect key", |fx| {
            let v = value.unwrap_or_else(|| fx.at(frame));
            fx.set_key(frame, v)
        }),
        Command::RemoveEffectKey { layer, index, frame } => crate::effects::edit(e, layer, index, "Remove effect key", |fx| fx.remove_key(frame)),
        Command::MoveEffectKeys { layer, index, frames, by_frames, param, by_value } => {
            let last = e.project.length().saturating_sub(1);
            let label = if by_frames == 0 { "Change key values" } else { "Move keys" };
            let mut outcome = Ok(());
            let r = crate::effects::edit(e, layer, index, label, |fx| {
                outcome = crate::effect_params::move_keys(fx, &frames, by_frames, param.as_deref(), by_value, last);
                outcome.is_ok()
            });
            outcome.and(r)
        }
        Command::RemoveEffectKeys { layer, index, frames } => crate::effects::edit(e, layer, index, "Remove effect keys", |fx| {
            let set: std::collections::BTreeSet<u32> = frames.iter().copied().take(tooncraft_fx::MAX_KEYS).collect();
            let before = fx.keys.len();
            fx.keys.retain(|k| !set.contains(&k.frame));
            fx.keys.len() != before
        }),
        Command::EnableEffect { layer, index, enabled } => crate::effects::edit(e, layer, index, "Effect on / off", |fx| {
            fx.enabled = enabled;
            true
        }),
        Command::RemoveEffect { layer, index } => crate::effects::remove(e, layer, index),
        Command::MoveEffect { layer, from, to } => crate::effects::move_to(e, layer, from, to),
        Command::SetOpacityKey { layer, frame, opacity } => edit_layers(e, "Opacity key", |e| {
            frame_ok(e, frame)?;
            if e.project.layer_mut(layer)?.set_opacity_key(frame, opacity) { Ok(()) } else { Err(EngineError::EffectMismatch) }
        }),
        Command::RemoveOpacityKey { layer, frame } => edit_layers(e, "Remove opacity key", |e| {
            let l = e.project.layer_mut(layer)?;
            let n = l.opacity_keys.len();
            l.opacity_keys.retain(|k| k.frame != frame);
            if l.opacity_keys.len() == n { Err(EngineError::NoEffect(frame as usize)) } else { Ok(()) }
        }),
        Command::MoveOpacityKeys { layer, frames, by_frames, by_value } => {
            let last = e.project.length().saturating_sub(1);
            let label = if by_frames == 0 { "Change key values" } else { "Move keys" };
            edit_layers(e, label, |e| {
                e.project.layer_mut(layer)?.move_opacity_keys(&frames, by_frames, by_value, last)?;
                Ok(())
            })
        }
        Command::RemoveOpacityKeys { layer, frames } => edit_layers(e, "Remove opacity keys", |e| {
            if e.project.layer_mut(layer)?.remove_opacity_keys(&frames) == 0 {
                Err(DocError::NoKey(frames.first().copied().unwrap_or(0)).into())
            } else {
                Ok(())
            }
        }),
        Command::MoveCameraKeys { camera, frames, by_frames, value, by_value } => {
            let last = e.project.length().saturating_sub(1);
            let (w, h) = (e.project.width(), e.project.height());
            let label = if by_frames == 0 && value.is_some() { "Change key values" } else { "Move keys" };
            cameras(e, label, |p| {
                p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?.move_keys(&frames, by_frames, value, by_value, last, (w, h))?;
                Ok(true)
            })
        }
        Command::RemoveCameraKeys { camera, frames } => {
            cameras(e, "Remove camera keys", |p| Ok(p.camera_by_index_mut(camera).ok_or(DocError::NoSuchCamera(camera))?.remove_keys(&frames) > 0))
        }
        Command::SetLayerMatte { layer, matte } => edit_layers(e, "Matte", |e| {
            e.project.layer_mut(layer)?.matte = matte;
            Ok(())
        }),
        Command::AddShot { name, length, at } => shots(e, "Add shot", |p| p.add_shot(&name, length, at).map(|_| ())),
        Command::DuplicateShot { shot, name } => shots(e, "Duplicate shot", |p| p.duplicate_shot(shot, &name).map(|_| ())),
        Command::SwitchShot { shot } => {
            if shot == e.project.shot_id {
                return Ok(());
            }
            shots(e, "Switch shot", |p| p.switch_shot(shot))
        }
        Command::RemoveShot { shot } => shots(e, "Remove shot", |p| p.remove_shot(shot).map(|_| ())),
        Command::RenameShot { shot, name } => shots(e, "Rename shot", |p| p.rename_shot(shot, &name)),
        Command::MoveShot { shot, to } => shots(e, "Move shot", |p| p.move_shot(shot, to)),
        Command::NestShot { shot, start, looped } => {
            let name = e.project.shot(shot).map(|s| s.name.clone()).ok_or(DocError::NoShot(shot.0))?;
            if e.project.nesting_loops(shot) {
                return Err(EngineError::NestLoop);
            }
            let start = start.min(e.project.length().saturating_sub(1));
            edit_layers(e, "Nest shot", |e| {
                let li = e.project.add_layer(&name, e.project.layers.len())?;
                e.project.layer_mut(li)?.sequence = Some(tooncraft_doc::shots::Sequence { shot, start, looped });
                Ok(())
            })
        }
        Command::SetLayerSequence { layer, sequence } => {
            let last = e.project.length().saturating_sub(1);
            let sequence = sequence.map(|s| tooncraft_doc::shots::Sequence { start: s.start.min(last), ..s });
            if let Some(s) = sequence {
                e.project.shot(s.shot).ok_or(DocError::NoShot(s.shot.0))?;
                if e.project.nesting_loops(s.shot) {
                    return Err(EngineError::NestLoop);
                }
            }
            edit_layers(e, "Nested shot", |e| {
                e.project.layer_mut(layer)?.sequence = sequence;
                Ok(())
            })
        }
        Command::SetLayerGuide { layer, guide } => edit_layers(e, "Guide layer", |e| {
            e.project.layer_mut(layer)?.guide = guide;
            Ok(())
        }),
        Command::SetLayerReference { layer, reference } => edit_layers(e, "Reference layer", |e| {
            e.project.layer_mut(layer)?.reference = reference;
            Ok(())
        }),
        Command::SetLayerAdjustment { layer, adjustment } => edit_layers(e, "Adjustment layer", |e| {
            e.project.layer_mut(layer)?.adjustment = adjustment;
            Ok(())
        }),
        Command::AddLayerMask { layer, invert } => crate::layerops::add_mask(e, layer, invert),
        Command::SetLayerMask { layer, enabled, invert, editing } => edit_layers(e, "Layer mask", |e| {
            let m = e.project.layer_mut(layer)?.mask.as_mut().ok_or(EngineError::NoMask)?;
            m.enabled = enabled.unwrap_or(m.enabled);
            m.invert = invert.unwrap_or(m.invert);
            m.editing = editing.unwrap_or(m.editing);
            Ok(())
        }),
        Command::RemoveLayerMask { layer } => edit_layers(e, "Remove layer mask", |e| {
            e.project.layer_mut(layer)?.mask.take().ok_or(EngineError::NoMask)?;
            Ok(())
        }),
        Command::EditComp { edit } => edit_comp(e, edit),
        Command::Batch { label, commands } => batch(e, &label, commands),
    }
}

/// One edit of the compositing graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum CompEdit {
    /// Replace the graph with one that matches the layer stack, switched on.
    FromLayers,
    /// Switch the graph on or off.
    SetEnabled {
        enabled: bool,
    },
    AddNode {
        kind: tooncraft_doc::comp::NodeKind,
        #[serde(default)]
        pos: [f32; 2],
    },
    RemoveNode {
        node: u64,
    },
    /// Link an output to an input (it replaces any link into that input).
    Link {
        from: u64,
        to: u64,
        input: usize,
    },
    Unlink {
        to: u64,
        input: usize,
    },
    MoveNode {
        node: u64,
        pos: [f32; 2],
    },
    /// Change what a node does (its settings).
    SetNode {
        node: u64,
        kind: tooncraft_doc::comp::NodeKind,
    },
}

fn edit_comp(e: &mut Engine, edit: CompEdit) -> Result<()> {
    let before = e.project.comp.clone();
    let fresh = matches!(edit, CompEdit::FromLayers).then(|| tooncraft_doc::comp::CompGraph::from_layers(&e.project));
    let g = &mut e.project.comp;
    let label = match edit {
        CompEdit::FromLayers => {
            if let Some(f) = fresh {
                *g = f;
            }
            "Compositing graph from layers"
        }
        CompEdit::SetEnabled { enabled } => {
            g.enabled = enabled;
            "Compositing graph on or off"
        }
        CompEdit::AddNode { kind, pos } => {
            g.add(kind, pos)?;
            "Add node"
        }
        CompEdit::RemoveNode { node } => {
            g.remove(node)?;
            "Remove node"
        }
        CompEdit::Link { from, to, input } => {
            g.link(tooncraft_doc::comp::CompLink { from, to, input })?;
            "Link nodes"
        }
        CompEdit::Unlink { to, input } => {
            g.unlink(to, input);
            "Unlink nodes"
        }
        CompEdit::MoveNode { node, pos } => {
            g.place(node, pos)?;
            "Move node"
        }
        CompEdit::SetNode { node, kind } => {
            g.set_kind(node, kind)?;
            "Node settings"
        }
    };
    if e.project.comp != before {
        e.push(Entry { label: label.into(), parts: vec![Part::Comp(Box::new(before))] });
    }
    Ok(())
}

/// Apply `commands` as one undo step; on an error, undo the ones applied and return it.
fn batch(e: &mut Engine, label: &str, commands: Vec<Command>) -> Result<()> {
    if commands.len() > MAX_BATCH {
        return Err(EngineError::Import(format!("a batch holds at most {MAX_BATCH} commands")));
    }
    if commands.iter().any(|c| matches!(c, Command::Batch { .. })) {
        return Err(EngineError::Import("a batch cannot hold another batch".into()));
    }
    let before = e.undo.len();
    // kept aside: a batch that changes nothing, or fails, leaves the redo steps as they were
    let redo = std::mem::take(&mut e.redo);
    for c in commands {
        if let Err(err) = apply(e, c) {
            let n = e.undo.len().saturating_sub(before);
            if n > 0 {
                crate::drawing::merge_last(e, n, label);
                e.undo()?;
            }
            e.redo = redo;
            return Err(err);
        }
    }
    let n = e.undo.len().saturating_sub(before);
    if n > 0 {
        crate::drawing::merge_last(e, n, label);
    } else {
        e.redo = redo;
    }
    Ok(())
}

/// Cells of a layer as a compact string (`#` key, `-` hold, `.` blank), for tests and the CLI.
pub fn sheet(cells: &[Cell]) -> String {
    cells
        .iter()
        .map(|c| match c {
            Cell::Key(_) => '#',
            Cell::Hold => '-',
            Cell::Blank => '.',
        })
        .collect()
}
