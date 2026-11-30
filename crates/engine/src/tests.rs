use super::*;
use crate::export::{ExportOptions, apng, gif, mp4, ora_frame, png_sequence};
use tooncraft_brush::BrushKind;

fn engine() -> Engine {
    Engine::new(Project::new("Test", 320, 240, 12, 8).unwrap())
}

fn circle(cx: f32, cy: f32, r: f32) -> Vec<Sample> {
    (0..=72)
        .map(|i| {
            let a = i as f32 / 72.0 * std::f32::consts::TAU;
            Sample::at(cx + a.cos() * r, cy + a.sin() * r, 1.0, i as f64 * 0.01)
        })
        .collect()
}

fn ink() -> Brush {
    Brush { size: 4.0, smoothing: tooncraft_brush::Smoothing { average: 0.0, ..Default::default() }, ..Brush::preset(BrushKind::Ink) }
}

fn scratch(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("tooncraft-{name}-{}", std::process::id()))
}

#[test]
fn stroke_on_blank_cell_makes_a_drawing_and_undoes_cleanly() {
    let mut e = engine();
    let before = e.project.clone();
    e.apply(Command::Stroke { layer: 0, frame: 2, brush: ink(), samples: circle(100.0, 100.0, 40.0) }).unwrap();
    assert!(e.project.drawing_at(0, 2).is_some());
    assert_eq!(sheet(&e.project.layers[0].cells), "..#.....");
    assert!(e.is_dirty());
    e.undo().unwrap();
    assert_eq!(e.project, before);
    e.redo().unwrap();
    assert!(e.project.drawing_at(0, 2).is_some_and(|d| !e.project.drawing(d).is_some_and(|s| s.is_empty())));
}

#[test]
fn live_stroke_and_cancel() {
    let mut e = engine();
    e.begin_stroke(0, 0, ink()).unwrap();
    assert_eq!(e.begin_stroke(0, 0, ink()), Err(EngineError::Busy));
    for s in circle(50.0, 50.0, 20.0) {
        e.stroke_to(s).unwrap();
    }
    assert!(e.undo().is_err(), "no undo while drawing");
    e.cancel_stroke();
    assert_eq!(e.project.drawing_at(0, 0), None);
    assert_eq!(e.project.drawing_count(), 0);
}

#[test]
fn fill_with_gap_closing_inside_a_drawn_circle() {
    let mut e = engine();
    let mut pts = circle(160.0, 120.0, 60.0);
    pts.truncate(70);
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: pts }).unwrap();
    let red = [220, 30, 30, 255];
    e.apply(Command::Fill {
        layer: 0,
        frame: 0,
        x: 160,
        y: 120,
        color: red,
        options: FillOptions { gap: 6, ..Default::default() },
        reference: FillReference::Layer,
    })
    .unwrap();
    assert_eq!(e.pick_color(0, 160, 120), red);
    assert_ne!(e.pick_color(0, 10, 10), red, "the fill did not leak through the gap");
    assert_eq!(e.undo_label(), Some("Fill"));
}

#[test]
fn paint_under_ink_on_its_own_layer() {
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(160.0, 120.0, 50.0) }).unwrap();
    e.apply(Command::AddLayer { name: "Paint".into(), index: Some(0) }).unwrap();
    e.apply(Command::Fill {
        layer: 0,
        frame: 0,
        x: 160,
        y: 120,
        color: [40, 90, 200, 255],
        options: FillOptions::default(),
        reference: FillReference::AllLayers,
    })
    .unwrap();
    assert!(e.project.drawing_at(0, 0).is_some());
    assert_eq!(e.pick_color(0, 160, 120), [40, 90, 200, 255]);
    assert_eq!(e.project.layers[1].name, "Layer 1");
}

#[test]
fn timeline_commands() {
    let mut e = engine();
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    e.apply(Command::ExtendHold { layer: 0, frame: 0 }).unwrap();
    e.apply(Command::DuplicateDrawing { layer: 0, frame: 1 }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#-#.....");
    assert_ne!(e.project.drawing_at(0, 0), e.project.drawing_at(0, 2));
    e.apply(Command::InsertFrame { layer: None, frame: 1 }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#--#....");
    e.apply(Command::Retime { layer: 0, from: 0, to: 7, step: 3 }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#--#--..");
    e.apply(Command::ShortenHold { layer: 0, frame: 4 }).unwrap();
    e.apply(Command::DeleteFrame { layer: None, frame: 0 }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#-#-....");
    e.apply(Command::ClearCell { layer: 0, frame: 2 }).unwrap();
    assert_eq!(e.project.unused_drawings().len(), 1);
    e.apply(Command::PurgeUnused).unwrap();
    assert_eq!(e.project.drawing_count(), 1);
    for _ in 0..9 {
        e.undo().unwrap();
    }
    assert_eq!(sheet(&e.project.layers[0].cells), "........");
    assert!(e.undo().is_err());
}

#[test]
fn locked_layers_refuse_edits() {
    let mut e = engine();
    e.apply(Command::SetLayer { layer: 0, visible: None, locked: Some(true), opacity: None }).unwrap();
    assert!(matches!(e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(5.0, 5.0, 3.0) }), Err(EngineError::Locked(_))));
    assert!(e.apply(Command::NewDrawing { layer: 0, frame: 0 }).is_err());
    assert!(e.apply(Command::Stroke { layer: 9, frame: 0, brush: ink(), samples: vec![] }).is_err());
}

#[test]
fn undo_budget_drops_oldest_steps() {
    let mut e = engine();
    e.undo_budget = 3 * tooncraft_raster::TILE_BYTES as u64;
    for i in 0..10 {
        e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(20.0 + i as f32 * 25.0, 100.0, 8.0) }).unwrap();
    }
    assert!(e.undo_len() < 10);
    assert!(e.history_bytes() <= e.undo_budget || e.undo_len() == 1);
}

#[test]
fn length_and_fps_undo() {
    let mut e = engine();
    e.apply(Command::NewDrawing { layer: 0, frame: 7 }).unwrap();
    e.apply(Command::SetLength { frames: 4 }).unwrap();
    e.apply(Command::SetFps { fps: 24 }).unwrap();
    e.undo().unwrap();
    e.undo().unwrap();
    assert_eq!((e.project.length(), e.project.fps()), (8, 12));
    assert!(e.project.drawing_at(0, 7).is_some());
}

#[test]
fn exports_write_files() {
    let mut e = engine();
    for f in 0..4u32 {
        e.apply(Command::Stroke { layer: 0, frame: f, brush: ink(), samples: circle(60.0 + f as f32 * 40.0, 120.0, 30.0) }).unwrap();
    }
    let dir = scratch("export");
    let o = ExportOptions { start: 0, end: 4, paper: true, ..Default::default() };
    let files = png_sequence(&e.project, &dir.join("png"), "shot", o, |_| {}).unwrap();
    assert_eq!(files.len(), 4);
    assert!(files[0].ends_with("shot_0001.png"));
    gif(&e.project, &dir.join("shot.gif"), o, |_| {}).unwrap();
    let bytes = std::fs::read(dir.join("shot.gif")).unwrap();
    assert!(craft_gif::sniff(&bytes));
    ora_frame(&e.project, 1, &dir.join("frame.ora")).unwrap();
    assert!(craft_ora::is_ora(&std::fs::read(dir.join("frame.ora")).unwrap()));
    assert!(png_sequence(&e.project, &dir, "x", ExportOptions { start: 3, end: 2, paper: true, ..Default::default() }, |_| {}).is_err());
    mp4(&e.project, &dir.join("shot.mp4"), o, |_| {}).unwrap();
    let bytes = std::fs::read(dir.join("shot.mp4")).unwrap();
    let file = craft_media::isobmff::open(&bytes[..]).unwrap();
    assert_eq!(file.tracks.len(), 1);
    assert_eq!(file.tracks[0].samples.len(), 4, "one H.264 sample per frame");
    apng(&e.project, &dir.join("shot.png"), ExportOptions { paper: false, ..o }, |_| {}).unwrap();
    let a = std::fs::read(dir.join("shot.png")).unwrap();
    assert!(a.windows(4).any(|w| w == b"acTL"), "animated PNG");
}

fn drawn_shot() -> Engine {
    let mut e = engine();
    for f in [0u32, 1, 2] {
        e.apply(Command::Stroke { layer: 0, frame: f, brush: ink(), samples: circle(60.0 + f as f32 * 40.0, 120.0, 30.0) }).unwrap();
    }
    // frame 4 holds frame 3's drawing, so an animation can merge the two
    e.apply(Command::ExtendHold { layer: 0, frame: 2 }).unwrap();
    e
}

fn rendered(e: &Engine, f: u32, paper: bool) -> Vec<u8> {
    tooncraft_doc::render_camera(&e.project, f, tooncraft_doc::RenderOptions { paper, ..Default::default() }).to_straight()
}

#[test]
fn webp_stills_and_animations_decode_back() {
    use crate::export::{WebpOptions, frame_delays_ms, webp_animated, webp_frame};
    let e = drawn_shot();
    let dir = scratch("webp");
    std::fs::create_dir_all(&dir).unwrap();
    // a still, with and without the paper (alpha), lossless: every pixel comes back
    for paper in [true, false] {
        let path = dir.join(format!("still-{paper}.webp"));
        webp_frame(&e.project, 1, &path, WebpOptions::default(), paper).unwrap();
        let img = craft_image_codecs::decode(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((img.width(), img.height()), (320, 240));
        let got = img.to_rgba8();
        let want = rendered(&e, 1, paper);
        assert_eq!(got.len(), want.len());
        // fully transparent pixels may lose their colour; compare what is visible
        assert!(
            got.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0).all(|(a, b)| a[3] == b[3] && (a[3] == 0 || a == b)),
            "lossless still, paper {paper}"
        );
    }
    assert!(webp_frame(&e.project, 8, &dir.join("x.webp"), WebpOptions::default(), true).is_err());
    // timing: the delays add up to the shot's length exactly
    assert_eq!(frame_delays_ms(24, 24).iter().sum::<u32>(), 1000);
    assert_eq!(frame_delays_ms(12, 4).iter().sum::<u32>(), 333);
    assert!(frame_delays_ms(1000, 10).iter().all(|d| *d >= 1));
    // lossless animation: the held frame is merged into the one before it
    let o = ExportOptions { start: 0, end: 4, paper: false, ..Default::default() };
    let path = dir.join("anim.webp");
    webp_animated(&e.project, &path, o, WebpOptions::default(), |_| {}).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(craft_image_codecs::webp_is_animated(&bytes));
    let frames = craft_image_codecs::decode_webp_frames(&bytes, &craft_image_codecs::DecodeOptions::default()).unwrap();
    assert_eq!(frames.len(), 3, "frames 3 and 4 are the same picture");
    assert_eq!(frames.iter().map(|f| f.delay_ms).sum::<u32>(), 333);
    for (i, f) in frames.iter().enumerate() {
        let got = f.image.to_rgba8();
        let want = rendered(&e, i as u32, false);
        assert!(got.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0).all(|(a, b)| a[3] == b[3] && (a[3] == 0 || a == b)), "frame {i}");
    }
    // lossy animation with the paper: close to the render, and much smaller than lossless
    let lossy = dir.join("lossy.webp");
    webp_animated(&e.project, &lossy, ExportOptions { paper: true, ..o }, WebpOptions { lossless: false, quality: 90 }, |_| {}).unwrap();
    let bytes = std::fs::read(&lossy).unwrap();
    let frames = craft_image_codecs::decode_webp_frames(&bytes, &craft_image_codecs::DecodeOptions::default()).unwrap();
    assert_eq!(frames.len(), 3);
    let (got, want) = (frames[1].image.to_rgba8(), rendered(&e, 1, true));
    let err: u64 = got.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0).map(|(a, b)| (0..3).map(|c| a[c].abs_diff(b[c]) as u64).sum::<u64>()).sum();
    assert!(err as f64 / (got.len() / 4) as f64 / 3.0 < 6.0, "mean error {}", err as f64 / (got.len() / 4) as f64 / 3.0);
    assert!(
        webp_animated(&e.project, &dir.join("bad.webp"), ExportOptions { start: 5, end: 2, paper: true, ..Default::default() }, WebpOptions::default(), |_| {})
            .is_err()
    );
}

#[test]
fn tga_and_tiff_sequences_decode_back() {
    use crate::export::{tga_sequence, tiff_sequence};
    let e = drawn_shot();
    let dir = scratch("tga-tiff");
    for paper in [true, false] {
        let o = ExportOptions { start: 1, end: 4, paper, ..Default::default() };
        let tga = tga_sequence(&e.project, &dir.join(format!("tga-{paper}")), "shot", o, |_| {}).unwrap();
        let tif = tiff_sequence(&e.project, &dir.join(format!("tif-{paper}")), "shot", o, |_| {}).unwrap();
        assert_eq!(tga.len(), 3);
        assert!(tga[0].ends_with("shot_0002.tga") && tif[2].ends_with("shot_0004.tif"));
        for (i, f) in (1..4u32).enumerate() {
            let want = rendered(&e, f, paper);
            let pic = craft_tga::decode(&std::fs::read(&tga[i]).unwrap(), &craft_tga::Limits::default()).unwrap();
            assert_eq!((pic.width, pic.height), (320, 240));
            assert_eq!(pic.has_alpha, !paper);
            assert!(
                pic.rgba.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0).all(|(a, b)| a[3] == b[3] && (a[3] == 0 || a == b)),
                "TGA frame {f}, paper {paper}"
            );
            let img = craft_image_codecs::decode(&std::fs::read(&tif[i]).unwrap()).unwrap();
            let got = img.to_rgba8();
            assert!(
                got.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0).all(|(a, b)| a[3] == b[3] && (a[3] == 0 || a == b)),
                "TIFF frame {f}, paper {paper}"
            );
        }
    }
    assert!(tga_sequence(&e.project, &dir, "x", ExportOptions { start: 3, end: 2, paper: true, ..Default::default() }, |_| {}).is_err());
    assert!(tiff_sequence(&e.project, &dir, "x", ExportOptions { start: 0, end: 99, paper: true, ..Default::default() }, |_| {}).is_err());
}

#[test]
fn commands_are_json() {
    let c: Command =
        serde_json::from_str(r#"{"cmd":"stroke","layer":0,"frame":1,"brush":{"kind":"ink","size":6},"samples":[{"x":1,"y":2},{"x":30,"y":40,"pressure":1}]}"#)
            .unwrap();
    let mut e = engine();
    e.apply(c).unwrap();
    assert!(e.project.drawing_at(0, 1).is_some());
    let back = serde_json::to_string(&Command::Retime { layer: 0, from: 0, to: 3, step: 2 }).unwrap();
    assert_eq!(back, r#"{"cmd":"retime","layer":0,"from":0,"to":3,"step":2}"#);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(40))]
    /// Random command sequences never panic, and undoing everything gives the start state back.
    #[test]
    fn random_commands_undo_to_the_start(ops in proptest::collection::vec((0u8..20, 0usize..3, 0u32..10, 0u32..10), 1..30)) {
        let mut e = engine();
        let start = e.project.clone();
        for (op, layer, a, b) in ops {
            let cmd = match op {
                0 => Command::Stroke { layer, frame: a, brush: ink(), samples: circle(a as f32 * 30.0, b as f32 * 20.0, 12.0) },
                1 => Command::Fill { layer, frame: a, x: a * 31, y: b * 23, color: [1, 2, 3, 255], options: FillOptions::default(), reference: FillReference::AllLayers },
                2 => Command::NewDrawing { layer, frame: a },
                3 => Command::DuplicateDrawing { layer, frame: a },
                4 => Command::InsertFrame { layer: Some(layer), frame: a },
                5 => Command::DeleteFrame { layer: None, frame: a },
                6 => Command::ExtendHold { layer, frame: a },
                7 => Command::ShortenHold { layer, frame: a },
                8 => Command::Retime { layer, from: a.min(b), to: a.max(b), step: b % 4 + 1 },
                9 => Command::AddLayer { name: "x".into(), index: Some(layer) },
                10 => Command::DeleteLayer { layer },
                11 => Command::MoveLayer { from: layer, to: a as usize },
                12 => Command::ClearDrawing { layer, frame: a },
                14 => Command::AddPeg { name: "p".into(), parent: (b > 4).then_some(tooncraft_doc::PegId(a as u64)) },
                15 => Command::SetPegKey { peg: tooncraft_doc::PegId(layer as u64 + 1), frame: a, x: b as f32 * 9.0, y: 0.0, angle: a as f32 * 20.0, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: tooncraft_doc::Ease::Linear },
                16 => Command::SetLayerPeg { layer, peg: Some(tooncraft_doc::PegId(b as u64)) },
                17 => Command::SetPegParent { peg: tooncraft_doc::PegId(a as u64), parent: Some(tooncraft_doc::PegId(b as u64)) },
                18 => Command::DeletePeg { peg: tooncraft_doc::PegId(a as u64) },
                19 => Command::AddCameraShake { shake: tooncraft_doc::Shake { from: a, to: b, amplitude: 5.0, rotation: 1.0, frequency: 0.3, fade: 1, seed: a }, camera: 0 },
                _ => Command::PurgeUnused,
            };
            let _ = e.apply(cmd);
        }
        while e.undo().is_ok() {}
        proptest::prop_assert_eq!(&e.project.layers, &start.layers);
        proptest::prop_assert_eq!(&e.project.pegs, &start.pegs);
        proptest::prop_assert_eq!(&e.project.camera, &start.camera);
        for f in 0..8 {
            proptest::prop_assert_eq!(tooncraft_doc::render_frame(&e.project, f, RenderOptions::default()), tooncraft_doc::render_frame(&start, f, RenderOptions::default()));
        }
    }
}

#[test]
fn paste_clear_reverse_cycle_commands() {
    use tooncraft_doc::Cell;
    let mut e = engine();
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    e.apply(Command::NewDrawing { layer: 0, frame: 1 }).unwrap();
    e.apply(Command::ExtendHold { layer: 0, frame: 1 }).unwrap();
    let block = vec![e.project.layers[0].copy_cells(0, 2)];
    e.apply(Command::PasteCells { layer: 0, frame: 4, block: block.clone(), insert: false, duplicate: false }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "##-.##-.");
    assert_eq!(e.project.drawing_count(), 2, "linked paste shares drawings");
    e.apply(Command::PasteCells { layer: 0, frame: 4, block, insert: false, duplicate: true }).unwrap();
    assert_eq!(e.project.drawing_count(), 4, "duplicate paste copies drawings");
    e.undo().unwrap();
    assert_eq!(e.project.drawing_count(), 2);
    e.apply(Command::Reverse { layer: 0, from: 0, to: 2 }).unwrap();
    assert_eq!(e.project.layers[0].cells[0], Cell::Key(tooncraft_doc::DrawingId(2)));
    e.apply(Command::ClearRange { layers: vec![0], from: 4, to: 7, shift: false }).unwrap();
    e.apply(Command::Cycle { layer: 0, from: 0, to: 2, times: 1 }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#-##-#..");
    e.apply(Command::ClearRange { layers: vec![0], from: 0, to: 2, shift: true }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#-#.....");
    for _ in 0..4 {
        e.undo().unwrap();
    }
    assert_eq!(sheet(&e.project.layers[0].cells), "##-.##-.");
}

#[test]
fn import_image_sequence() {
    let dir = scratch("import");
    std::fs::create_dir_all(&dir).unwrap();
    let mut paths = Vec::new();
    for i in 0..3u32 {
        let mut img = tooncraft_raster::RgbaImage::transparent(640, 100);
        for x in 0..640 {
            for y in 46..54 {
                img.set_pixel(x, y, [0, 0, 0, 255]);
            }
        }
        img.set_pixel(i, 0, [255, 0, 0, 255]);
        let p = dir.join(format!("rough_{i}.png"));
        std::fs::write(&p, tooncraft_format::encode_png(&img).unwrap()).unwrap();
        paths.push(p.to_string_lossy().into_owned());
    }
    let mut e = engine();
    e.apply(Command::ImportImages { paths: paths.clone(), frame: 1, hold: 2, name: "Roughs".into(), options: Default::default() }).unwrap();
    let l = e.project.layers.last().unwrap();
    assert_eq!(l.name, "Roughs");
    assert_eq!(sheet(&l.cells), ".#-#-#-.");
    // 640 wide on a 320-wide canvas: scaled to fit, centred
    assert_eq!(e.pick_color(1, 160, 120), [0, 0, 0, 255], "the band lands mid-canvas");
    assert_ne!(e.pick_color(1, 160, 60), [0, 0, 0, 255]);
    paths.push(dir.join("missing.png").to_string_lossy().into_owned());
    let before = e.project.clone();
    assert!(matches!(e.apply(Command::ImportImages { paths, frame: 0, hold: 1, name: "x".into(), options: Default::default() }), Err(EngineError::Import(_))));
    assert_eq!(e.project, before, "a failed import changes nothing");
    e.undo().unwrap();
    assert_eq!(e.project.layers.len(), 1);
}

#[test]
fn set_exposure_is_one_undo_step() {
    let mut e = engine();
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    e.apply(Command::NewDrawing { layer: 0, frame: 1 }).unwrap();
    e.apply(Command::SetExposure { layer: 0, frame: 0, length: 4 }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#---#...");
    e.undo().unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "##......");
}

#[test]
fn large_demo_is_sparse() {
    let e = crate::demo::large(1920, 1080, 12).unwrap();
    assert_eq!(e.project.drawing_count(), 13);
    // a line drawing on a 1080p canvas uses a fraction of a full frame's memory
    let full = 1920u64 * 1080 * 4;
    assert!(e.project.memory_bytes() / 13 < full / 4, "{} bytes per drawing", e.project.memory_bytes() / 13);
}

#[test]
fn soundtrack_round_trip_and_mp4_with_audio() {
    let dir = scratch("sound");
    std::fs::create_dir_all(&dir).unwrap();
    let rate = 48_000u32;
    let tone: Vec<f32> = (0..rate).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5).collect();
    let wav = craft_audio::encode(
        &craft_audio::AudioBuffer { sample_rate: rate, channels: vec![tone.clone(), tone] },
        &craft_audio::EncodeOptions::new(craft_audio::EncodeFormat::Wav),
    )
    .unwrap();
    let path = dir.join("line.wav");
    std::fs::write(&path, &wav).unwrap();
    let mut e = engine();
    e.apply(Command::SetSound { path: Some(path.to_string_lossy().into_owned()), offset: 2 }).unwrap();
    let pcm = crate::audio::decode_all(&e.project).unwrap().remove(0);
    assert_eq!((pcm.rate, pcm.channels.len(), pcm.frames()), (rate, 2, rate as usize));
    let seg = crate::audio::mix_project(&e.project, 0, 4).unwrap().unwrap();
    assert_eq!(seg.frames(), rate as usize / 3);
    assert_eq!(seg.channels[0][0], 0.0, "silence before the sound starts at frame 2");
    e.apply(Command::MoveSound { offset: 0, index: 0 }).unwrap();
    e.undo().unwrap();
    assert_eq!(e.project.sounds[0].offset, 2);
    // a second clip on another track, trimmed, faded and keyed
    e.apply(Command::AddSound { path: path.to_string_lossy().into_owned(), offset: 6, track: 1 }).unwrap();
    let cmd: Command = serde_json::from_str(r#"{"cmd":"set_sound_clip","index":1,"trim_start":0.25,"length":0.5,"fade_in":0.1,"volume":0.5}"#).unwrap();
    e.apply(cmd).unwrap();
    e.apply(Command::SetVolumeKey { index: 1, frame: 6, gain: 0.0 }).unwrap();
    e.apply(Command::SetAudioTrack { track: 1, name: Some("Voice".into()), muted: None, solo: Some(true), volume: None }).unwrap();
    assert_eq!(e.project.audio_tracks.len(), 2);
    assert!(e.apply(Command::RemoveVolumeKey { index: 1, frame: 99 }).is_err());
    assert!(e.apply(Command::SetAudioTrack { track: 99, name: None, muted: None, solo: None, volume: None }).is_err());
    // round trip through the file
    let bytes = tooncraft_format::to_bytes(&e.project).unwrap();
    let back = tooncraft_format::from_bytes(&bytes).unwrap();
    assert_eq!((back.sounds.clone(), back.audio_tracks.clone()), (e.project.sounds.clone(), e.project.audio_tracks.clone()));
    // the mix as WAV
    let mixed = crate::audio::mix_project(&e.project, 0, e.project.length()).unwrap().unwrap();
    let wav = crate::audio::wav(&mixed).unwrap();
    let (_, back) = craft_audio::decode_with(&wav, Some("wav"), &craft_audio::DecodeOptions::default()).unwrap();
    assert_eq!(back.channels.len(), 2);
    e.apply(Command::RemoveSound { index: 1 }).unwrap();
    assert_eq!(e.project.sounds.len(), 1);
    // video with sound
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(100.0, 100.0, 30.0) }).unwrap();
    let mp4 = dir.join("talk.mp4");
    crate::export::mp4(&e.project, &mp4, crate::export::ExportOptions::whole(&e.project), |_| {}).unwrap();
    let data = std::fs::read(&mp4).unwrap();
    let file = craft_media::isobmff::open(&data[..]).unwrap();
    assert_eq!(file.tracks.len(), 2, "video and sound");
    assert!(e.apply(Command::SetSound { path: Some(dir.join("nope.wav").to_string_lossy().into_owned()), offset: 0 }).is_err());
    e.apply(Command::SetSound { path: None, offset: 0 }).unwrap();
    assert!(e.project.sounds.is_empty());
}

#[test]
fn selection_commands() {
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: Brush { size: 20.0, ..ink() }, samples: circle(60.0, 60.0, 20.0) }).unwrap();
    let sq = vec![(20.0, 20.0), (100.0, 20.0), (100.0, 100.0), (20.0, 100.0)];
    let before = e.pick_color(0, 60, 40);
    e.apply(Command::TransformSelection {
        layer: 0,
        frame: 0,
        polygon: sq.clone(),
        rings: Vec::new(),
        dx: 150.0,
        dy: 40.0,
        scale_x: 1.0,
        scale_y: 1.0,
        angle: 0.0,
        skew_x: 0.0,
        skew_y: 0.0,
        resample: Default::default(),
        feather: 0.0,
    })
    .unwrap();
    assert_eq!(e.pick_color(0, 210, 80), before, "the ring moved by (150, 40)");
    assert_ne!(e.pick_color(0, 60, 40), before);
    e.undo().unwrap();
    assert_eq!(e.pick_color(0, 60, 40), before);
    e.apply(Command::ClearSelection { layer: 0, frame: 0, polygon: sq, rings: Vec::new(), feather: 0.0 }).unwrap();
    assert!(e.project.drawing(e.project.drawing_at(0, 0).unwrap()).unwrap().is_empty());
    e.apply(Command::PastePixels { layer: 0, frame: 3, x: 10.0, y: 10.0, width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 255] }).unwrap();
    assert_eq!(e.pick_color(3, 10, 10), [255, 0, 0, 255]);
    assert!(e.apply(Command::PastePixels { layer: 0, frame: 3, x: 0.0, y: 0.0, width: 5, height: 5, rgba: vec![0; 3] }).is_err());
}

#[test]
fn camera_keys_undo_and_exports_use_them() {
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: Brush { size: 30.0, ..ink() }, samples: circle(40.0, 40.0, 10.0) }).unwrap();
    let plain = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    e.apply(Command::SetCameraKey { frame: 0, x: 40.0, y: 40.0, zoom: 4.0, angle: 0.0, camera: 0 }).unwrap();
    assert!(e.project.camera.enabled);
    let cam = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    assert_ne!(plain, cam);
    assert!(cam.pixel(160, 120 - 40)[3] == 255 && cam.pixel(160, 120 - 40)[0] < 100, "the ring fills the view");
    e.apply(Command::RemoveCameraKey { frame: 0, camera: 0 }).unwrap();
    assert!(e.project.camera.keys.is_empty());
    e.undo().unwrap();
    e.undo().unwrap();
    assert!(e.project.camera.keys.is_empty() && !e.project.camera.enabled);
}

#[test]
fn camera_turns_film_layers_as_cards_and_undo() {
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: Brush { size: 30.0, ..ink() }, samples: circle(160.0, 120.0, 20.0) }).unwrap();
    let flat = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    // a straight turn key switches the camera on and films the same picture
    e.apply(Command::SetCameraTurn { frame: 0, pan: 0.0, tilt: 0.0, fov: tooncraft_doc::camera::DEFAULT_FOV, camera: 0 }).unwrap();
    assert!(e.project.camera.enabled && e.project.camera.active());
    assert_eq!(tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default()), flat);
    // panning right moves the ring left
    e.apply(Command::SetCameraTurn { frame: 0, pan: 12.0, tilt: 0.0, fov: tooncraft_doc::camera::DEFAULT_FOV, camera: 0 }).unwrap();
    let turned = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    let ink_x = |img: &tooncraft_raster::RgbaImage| {
        let (mut sum, mut n) = (0u64, 0u64);
        for y in 0..img.height {
            for x in 0..img.width {
                if img.pixel(x, y)[0] < 100 {
                    sum += x as u64;
                    n += 1;
                }
            }
        }
        sum as f64 / n.max(1) as f64
    };
    assert!(ink_x(&turned) < ink_x(&flat) - 20.0, "{} {}", ink_x(&turned), ink_x(&flat));
    // hostile values are kept in range; the command line form reads with defaults
    e.apply(Command::SetCameraTurn { frame: 0, pan: f32::NAN, tilt: 500.0, fov: 0.0, camera: 0 }).unwrap();
    let k = e.project.camera.turns[0];
    assert_eq!((k.pan, k.tilt, k.fov), (0.0, tooncraft_doc::camera::MAX_TILT, tooncraft_doc::camera::MIN_FOV));
    let c: Command = serde_json::from_str(r#"{"cmd":"set_camera_turn","frame":0,"pan":4}"#).unwrap();
    assert_eq!(c, Command::SetCameraTurn { frame: 0, pan: 4.0, tilt: 0.0, fov: tooncraft_doc::camera::DEFAULT_FOV, camera: 0 });
    assert!(e.apply(Command::SetCameraTurn { frame: 0, pan: 0.0, tilt: 0.0, fov: 50.0, camera: 9 }).is_err());
    e.apply(Command::RemoveCameraTurn { frame: 0, camera: 0 }).unwrap();
    assert!(e.project.camera.turns.is_empty());
    // a full set of turn keys refuses another and records no undo step
    let full = e.project.clone();
    e.project.camera.turns =
        (0..tooncraft_doc::camera::MAX_TURN_KEYS as u32).map(|f| tooncraft_doc::TurnKey { frame: f + 10, ..tooncraft_doc::TurnKey::straight(0) }).collect();
    let undo = e.undo_len();
    assert!(e.apply(Command::SetCameraTurn { frame: 1, pan: 1.0, tilt: 0.0, fov: 50.0, camera: 0 }).is_err());
    assert_eq!(e.undo_len(), undo);
    assert_eq!(e.project.camera.turns.len(), tooncraft_doc::camera::MAX_TURN_KEYS);
    e.project = full;
    for _ in 0..4 {
        e.undo().unwrap();
    }
    assert!(e.project.camera.turns.is_empty() && !e.project.camera.enabled);
}

#[test]
fn camera_focus_keys_blur_exports_and_undo() {
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: Brush { size: 30.0, ..ink() }, samples: circle(160.0, 120.0, 20.0) }).unwrap();
    e.apply(Command::SetLayerDepth { layer: 0, depth: 3.0 }).unwrap();
    // the camera on with a key at rest: the same picture as the flat frame, sharp
    e.apply(Command::SetCameraFocus { frame: 0, depth: 3.0, blur: 16.0, camera: 0 }).unwrap();
    assert!(e.project.camera.enabled);
    let sharp = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    e.apply(Command::SetCameraFocus { frame: 0, depth: 0.0, blur: 16.0, camera: 0 }).unwrap();
    let soft = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    let grey = |img: &tooncraft_raster::RgbaImage| img.data.chunks(4).filter(|p| p[0] > 40 && p[0] < 200).count();
    assert!(grey(&soft) > grey(&sharp) + 50, "{} {}", grey(&sharp), grey(&soft));
    let c: Command = serde_json::from_str(r#"{"cmd":"set_camera_focus","frame":0,"depth":1}"#).unwrap();
    assert_eq!(c, Command::SetCameraFocus { frame: 0, depth: 1.0, blur: 0.0, camera: 0 });
    e.apply(Command::SetCameraFocus { frame: 0, depth: f32::NAN, blur: f32::INFINITY, camera: 0 }).unwrap();
    assert_eq!(e.project.camera.focus[0].blur, 0.0, "a non-finite blur is no blur");
    e.apply(Command::RemoveCameraFocus { frame: 0, camera: 0 }).unwrap();
    assert!(e.project.camera.focus.is_empty());
    for _ in 0..4 {
        e.undo().unwrap();
    }
    assert!(e.project.camera.focus.is_empty() && !e.project.camera.enabled);
}

#[test]
fn model_layers_are_added_placed_posed_and_undone() {
    use tooncraft_doc::model3d::{Joint, ModelLook, ModelSource};
    let mut e = engine();
    let n = e.project.layers.len();
    e.apply(Command::AddModelLayer { name: "Figure".into(), path: None, index: None }).unwrap();
    assert_eq!(e.project.layers.len(), n + 1);
    let li = n;
    assert!(matches!(e.project.layers[li].model.as_ref().map(|m| &m.source), Some(ModelSource::Figure)));
    let ink = |e: &Engine| {
        tooncraft_doc::render_frame(&e.project, 0, RenderOptions { paper: false, ..Default::default() }).data.chunks(4).filter(|p| p[3] > 0).count()
    };
    let shown = ink(&e);
    assert!(shown > 1000, "{shown}");
    // placed smaller on frame 0, posed on frame 4
    e.apply(Command::SetModelKey { layer: li, frame: 0, x: 100.0, y: 100.0, depth: 0.0, pan: 30.0, tilt: 0.0, roll: 0.0, size: 60.0 }).unwrap();
    assert!(ink(&e) < shown);
    e.apply(Command::SetModelJoint { layer: li, frame: 4, joint: Joint::LeftElbow, bend: 90.0, twist: 0.0, swing: 0.0 }).unwrap();
    assert_eq!(e.project.layers[li].model.as_ref().unwrap().pose_at(4)[&Joint::LeftElbow], [90.0, 0.0, 0.0]);
    e.apply(Command::SetModelLook { layer: li, look: Some(ModelLook::Silhouette), tint: Some([10, 20, 30]) }).unwrap();
    assert_eq!(e.project.layers[li].model.as_ref().unwrap().look, ModelLook::Silhouette);
    // commands read from a command file
    let c: Command = serde_json::from_str(r#"{"cmd":"set_model_joint","layer":1,"frame":2,"joint":"right_knee","bend":45}"#).unwrap();
    assert_eq!(c, Command::SetModelJoint { layer: 1, frame: 2, joint: Joint::RightKnee, bend: 45.0, twist: 0.0, swing: 0.0 });
    // wrong layers and files are errors that change nothing
    assert_eq!(
        e.apply(Command::SetModelKey { layer: 0, frame: 0, x: 0.0, y: 0.0, depth: 0.0, pan: 0.0, tilt: 0.0, roll: 0.0, size: 1.0 }),
        Err(EngineError::NotAModel(0))
    );
    assert!(matches!(e.apply(Command::AddModelLayer { name: "x".into(), path: Some("/nonexistent/x.glb".into()), index: None }), Err(EngineError::Import(_))));
    assert_eq!(e.project.layers.len(), n + 1);
    // add, place, pose, look: four undo steps
    for _ in 0..4 {
        e.undo().unwrap();
    }
    assert_eq!(e.project.layers.len(), n);
}

#[test]
fn a_mesh_model_comes_from_a_file_and_the_shot_keeps_it() {
    let dir = std::env::temp_dir().join(format!("tooncraft-model-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(dir.clone());
    let path = dir.join("cube.obj");
    std::fs::write(&path, "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 5 1 4 8\n").unwrap();
    let mut e = engine();
    e.apply(Command::AddModelLayer { name: "Cube".into(), path: Some(path.display().to_string()), index: Some(0) }).unwrap();
    let m = e.project.layers[0].model.clone().unwrap();
    assert!(matches!(&m.source, tooncraft_doc::model3d::ModelSource::Mesh(mesh) if mesh.triangles.len() == 12));
    assert_eq!(
        e.apply(Command::SetModelJoint { layer: 0, frame: 0, joint: tooncraft_doc::model3d::Joint::Head, bend: 1.0, twist: 0.0, swing: 0.0 }),
        Err(EngineError::NotAFigure)
    );
    // a copy that would pass the shot's triangle budget is refused, and a file past it loads
    // without the extra meshes
    let big = tooncraft_doc::model3d::Mesh3d {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        triangles: vec![[0, 1, 2]; tooncraft_doc::model3d::MAX_MODEL_TRIANGLES],
        colours: vec![[9, 9, 9]; tooncraft_doc::model3d::MAX_MODEL_TRIANGLES],
    };
    let mut heavy = e.project.clone();
    let mut layers = heavy.layers.clone();
    for _ in 0..2 {
        let mut l = layers[0].clone();
        l.model = Some(tooncraft_doc::model3d::ModelLayer::new(tooncraft_doc::model3d::ModelSource::Mesh(std::sync::Arc::new(big.clone())), 320, 240));
        layers.push(l);
    }
    heavy.layers = layers;
    let mut he = Engine::new(heavy.clone());
    let top = he.project.layers.len() - 1;
    assert_eq!(he.apply(Command::DuplicateLayer { layer: top }), Err(EngineError::ModelsTooLarge));
    // saved and opened again, the model is the same
    let file = dir.join("shot.toon");
    tooncraft_format::save(&file, &e.project).unwrap();
    let back = tooncraft_format::load(&file).unwrap();
    assert_eq!(back.layers[0].model.as_ref(), Some(&m));
}

#[test]
fn shapes_and_fill_all_frames() {
    let mut e = engine();
    for f in [0u32, 2, 4] {
        e.apply(Command::Shape {
            layer: 0,
            frame: f,
            brush: ink(),
            shape: crate::shapes::ShapeKind::Ellipse,
            from: (100.0, 60.0),
            to: (220.0, 180.0),
            constrain: false,
        })
        .unwrap();
    }
    assert_eq!(e.undo_label(), Some("Shape"));
    e.apply(Command::ExtendHold { layer: 0, frame: 0 }).unwrap();
    let red = [200, 20, 20, 255];
    e.apply(Command::FillAllFrames { layer: 0, x: 160, y: 120, color: red, options: FillOptions::default(), reference: FillReference::Layer }).unwrap();
    for f in [0u32, 1, 3, 5] {
        assert_eq!(e.pick_color(f, 160, 120), red, "frame {f}");
    }
    e.undo().unwrap();
    assert_ne!(e.pick_color(5, 160, 120), red, "one undo step clears every frame's fill");
}

#[test]
fn layer_blend_colour_and_folders() {
    let mut e = engine();
    e.apply(Command::AddLayer { name: "Shade".into(), index: None }).unwrap();
    e.apply(Command::SetLayerBlend { layer: 1, blend: tooncraft_doc::BlendMode::Multiply }).unwrap();
    e.apply(Command::SetLayerColor { layer: 1, color: Some([200, 50, 50]) }).unwrap();
    e.apply(Command::SetLayerFolder { layer: 1, folder: Some("Character".into()) }).unwrap();
    e.apply(Command::SetLayerFolder { layer: 0, folder: Some("Character".into()) }).unwrap();
    assert_eq!(e.project.folders.len(), 1);
    e.apply(Command::SetFolder { name: "Character".into(), visible: Some(false), opacity: None, collapsed: Some(true) }).unwrap();
    assert!(!e.project.effective(&e.project.layers[0]).0);
    e.apply(Command::SetLayerFolder { layer: 0, folder: None }).unwrap();
    e.apply(Command::SetLayerFolder { layer: 1, folder: None }).unwrap();
    assert!(e.project.folders.is_empty(), "empty folders go away");
    let bytes = tooncraft_format::to_bytes(&e.project).unwrap();
    assert_eq!(tooncraft_format::from_bytes(&bytes).unwrap(), e.project);
    for _ in 0..7 {
        e.undo().unwrap();
    }
    assert_eq!(e.project.layers[1].blend, tooncraft_doc::BlendMode::Normal);
    assert!(e.project.folders.is_empty() && e.project.layers[1].color.is_none());
}

#[test]
fn image_tip_strokes_and_undo() {
    let mut e = engine();
    let alpha = vec![255u8; 8 * 8];
    e.apply(Command::AddTip { id: 1, name: "square".into(), width: 8, height: 8, alpha }).unwrap();
    let brush = Brush { tip: Some(1), size: 20.0, ..ink() };
    e.apply(Command::Stroke { layer: 0, frame: 0, brush, samples: vec![Sample::at(100.0, 100.0, 1.0, 0.0)] }).unwrap();
    // a square tip covers the corner a round dab would miss
    assert_eq!(e.pick_color(0, 92, 92), [24, 22, 30, 255]);
    let bytes = tooncraft_format::to_bytes(&e.project).unwrap();
    assert_eq!(tooncraft_format::from_bytes(&bytes).unwrap().tips, e.project.tips);
    e.undo().unwrap();
    e.undo().unwrap();
    assert!(e.project.tips.is_empty());
}

#[test]
fn grain_images_come_from_files_and_survive_save_undo_and_commands() {
    let dir = scratch("grain");
    std::fs::create_dir_all(&dir).unwrap();
    // a 2 px stripe image: light stripes are peaks
    let mut img = tooncraft_raster::RgbaImage::transparent(8, 8);
    for y in 0..8 {
        for x in 0..8 {
            let v = if x % 2 == 0 { 255 } else { 0 };
            img.set_pixel(x, y, [v, v, v, 255]);
        }
    }
    let path = dir.join("stripes.png");
    std::fs::write(&path, tooncraft_format::encode_png(&img).unwrap()).unwrap();
    let mut e = engine();
    e.apply(Command::AddGrainFromImage { id: 3, path: path.to_string_lossy().into_owned() }).unwrap();
    assert_eq!(e.project.tips.get(&3).map(|t| (t.width, t.height)), Some((8, 8)));
    // the command file can say everything about the brush in JSON, including the new settings
    let brush: Brush = serde_json::from_str(
        r#"{"kind":"chalk","size":26,"grain":1.0,"grain_kind":"image","grain_image":3,"grain_scale":1.0,"hardness":1.0,"roundness":0.5,"angle":30,
            "dynamics":{"response":{"size":{"pressure":{"amount":0.5,"curve":[[0,0],[0.5,0.8],[1,1]]}},"scatter":{"random":{"amount":0.2}}}},
            "smoothing":{"average":0.0}}"#,
    )
    .unwrap();
    assert_eq!(brush.grain_image, Some(3));
    let samples: Vec<Sample> = (0..30).map(|i| Sample::at(60.0 + i as f32 * 2.0, 100.0, 0.3, i as f64 * 0.01)).collect();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush, samples: samples.clone() }).unwrap();
    let drawn = |e: &Engine, x: u32| 255 - e.pick_color(0, x, 100)[0];
    let (even, odd): (u32, u32) = (60..110).fold((0, 0), |(a, b), x| if x % 2 == 0 { (a + drawn(&e, x) as u32, b) } else { (a, b + drawn(&e, x) as u32) });
    // light pressure reveals only the peaks: the even (light) columns are inked, the odd ones are not
    assert!(even > odd * 3, "peaks {even} valleys {odd}");
    // the grain image is saved with the shot
    let bytes = tooncraft_format::to_bytes(&e.project).unwrap();
    assert_eq!(tooncraft_format::from_bytes(&bytes).unwrap().tips, e.project.tips);
    // wet strokes are one undo step too
    let before = e.project.clone();
    let wet = Brush { kind: BrushKind::Smudge, size: 30.0, ..Brush::preset(BrushKind::Smudge) };
    e.apply(Command::Stroke {
        layer: 0,
        frame: 0,
        brush: wet,
        samples: (0..20).map(|i| Sample::at(70.0 + i as f32 * 3.0, 100.0, 1.0, i as f64 * 0.01)).collect(),
    })
    .unwrap();
    assert_ne!(e.project, before);
    e.undo().unwrap();
    assert_eq!(e.project, before);
    assert!(e.apply(Command::AddGrainFromImage { id: 4, path: dir.join("missing.png").to_string_lossy().into_owned() }).is_err());
}

#[test]
fn interchange_round_trips_through_other_apps_formats() {
    let dir = scratch("interop");
    std::fs::create_dir_all(&dir).unwrap();
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: Brush { size: 12.0, ..ink() }, samples: circle(100.0, 100.0, 40.0) }).unwrap();
    e.apply(Command::ExtendHold { layer: 0, frame: 0 }).unwrap();
    e.apply(Command::Stroke { layer: 0, frame: 3, brush: Brush { size: 12.0, ..ink() }, samples: circle(200.0, 120.0, 40.0) }).unwrap();
    e.apply(Command::RenameLayer { layer: 0, name: "Ink".into() }).unwrap();
    // PSD out and back in
    let psd = dir.join("frame.psd");
    std::fs::write(&psd, tooncraft_interop::psd::export_frame(&e.project, 0).unwrap()).unwrap();
    let mut b = engine();
    b.apply(Command::ImportLayers { path: psd.to_string_lossy().into_owned(), frame: 0 }).unwrap();
    assert!(b.project.layers.iter().any(|l| l.name == "Ink"));
    assert_eq!(b.pick_color(0, 140, 100), e.pick_color(0, 140, 100), "the ring came back where it was");
    // OpenRaster out and back in
    let ora = dir.join("frame.ora");
    crate::export::ora_frame(&e.project, 3, &ora).unwrap();
    let mut c = engine();
    c.apply(Command::ImportLayers { path: ora.to_string_lossy().into_owned(), frame: 2 }).unwrap();
    assert_eq!(c.pick_color(2, 240, 120), e.pick_color(3, 240, 120));
    // XDTS sheet + drawing folders out and back in: same timing
    let files = tooncraft_interop::levels::export(&e.project, &dir.join("sheet")).unwrap();
    let mut d = engine();
    d.apply(Command::ImportSheet { path: files[0].to_string_lossy().into_owned() }).unwrap();
    let ink = d.project.layers.iter().find(|l| l.name == "Ink").unwrap();
    assert_eq!(sheet(&ink.cells), sheet(&e.project.layers[0].cells));
    // GIF out and back in
    let g = dir.join("shot.gif");
    crate::export::gif(&e.project, &g, crate::export::ExportOptions::whole(&e.project), |_| {}).unwrap();
    let mut f = engine();
    f.apply(Command::ImportGif { path: g.to_string_lossy().into_owned(), frame: 0 }).unwrap();
    assert_eq!(f.project.layers.len(), 2);
    assert!(f.project.drawing_count() >= 2);
    // a damaged file changes nothing
    std::fs::write(&psd, b"8BPS broken").unwrap();
    let before = b.project.clone();
    assert!(b.apply(Command::ImportLayers { path: psd.to_string_lossy().into_owned(), frame: 0 }).is_err());
    assert_eq!(b.project, before);
}

#[test]
fn pegs_move_layers_undo_save_and_fill_in_local_space() {
    use tooncraft_doc::{Ease, PegId};
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(60.0, 60.0, 20.0) }).unwrap();
    e.apply(Command::ExtendHold { layer: 0, frame: 0 }).unwrap();
    e.apply(Command::ExtendHold { layer: 0, frame: 0 }).unwrap();
    let before = e.project.clone();
    e.apply(Command::AddPeg { name: "Body".into(), parent: None }).unwrap();
    let body = PegId(1);
    e.apply(Command::SetLayerPeg { layer: 0, peg: Some(body) }).unwrap();
    let key = |frame, x| Command::SetPegKey { peg: body, frame, x, y: 0.0, angle: 0.0, scale_x: 1.0, scale_y: 1.0, skew: 0.0, ease: Ease::Linear };
    e.apply(key(0, 0.0)).unwrap();
    e.apply(key(2, 100.0)).unwrap();
    let dark = |c: [u8; 4]| c[0] < 128;
    assert!(dark(e.pick_color(0, 40, 60)), "the ring at rest on frame 1");
    assert!(dark(e.pick_color(2, 140, 60)), "moved 100 px by frame 3");
    assert!(!dark(e.pick_color(2, 40, 60)));
    // a fill clicked in the drawing's own space lands inside the moved ring
    e.apply(Command::Fill { layer: 0, frame: 2, x: 60, y: 60, color: [200, 0, 0, 255], options: FillOptions::default(), reference: FillReference::AllLayers })
        .unwrap();
    assert_eq!(e.pick_color(2, 160, 60), [200, 0, 0, 255]);
    // nesting, loops refused, file round-trip
    e.apply(Command::AddPeg { name: "Arm".into(), parent: Some(body) }).unwrap();
    assert!(e.apply(Command::SetPegParent { peg: body, parent: Some(PegId(2)) }).is_err(), "no loops");
    assert!(e.apply(Command::SetLayerPeg { layer: 0, peg: Some(PegId(9)) }).is_err());
    e.apply(Command::SetLayerDepth { layer: 0, depth: 2.0 }).unwrap();
    e.apply(Command::AddCameraShake {
        shake: tooncraft_doc::Shake { from: 0, to: 5, amplitude: 4.0, rotation: 0.0, frequency: 0.4, fade: 0, seed: 3 },
        camera: 0,
    })
    .unwrap();
    let bytes = tooncraft_format::to_bytes(&e.project).unwrap();
    assert_eq!(tooncraft_format::from_bytes(&bytes).unwrap(), e.project);
    let json = serde_json::to_string(&key(1, 5.0)).unwrap();
    assert!(json.contains(r#""cmd":"set_peg_key""#) && json.contains(r#""ease":{"kind":"linear"}"#), "{json}");
    for _ in 0..8 {
        e.undo().unwrap();
    }
    assert_eq!(e.project, before, "eight successful commands, eight undo steps");
    assert_eq!(e.project.layers[0].peg, None);
}

#[test]
fn nested_folders_lock_clip_and_round_trip() {
    let mut e = engine();
    e.apply(Command::AddLayer { name: "Shade".into(), index: None }).unwrap();
    let before = e.project.clone();
    e.apply(Command::AddFolder { name: "Character".into(), parent: None, layers: vec![] }).unwrap();
    e.apply(Command::AddFolder { name: "Head".into(), parent: Some("Character".into()), layers: vec![0, 1] }).unwrap();
    assert!(e.apply(Command::AddFolder { name: "Head".into(), parent: None, layers: vec![] }).is_err(), "names are unique");
    assert!(e.apply(Command::SetFolderParent { name: "Character".into(), parent: Some("Head".into()) }).is_err(), "no loops");
    e.apply(Command::SetFolderLock { name: "Character".into(), locked: true }).unwrap();
    let err = e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(50.0, 50.0, 10.0) });
    assert!(matches!(err, Err(EngineError::Locked(_))), "locked through the outer folder: {err:?}");
    e.apply(Command::InsertFrame { layer: None, frame: 0 }).unwrap();
    assert_eq!(e.project.layers[0].cells, before.layers[0].cells, "insert skips locked layers");
    e.apply(Command::SetFolderLock { name: "Character".into(), locked: false }).unwrap();
    e.apply(Command::SetLayerClip { layer: 1, clip: true }).unwrap();
    e.apply(Command::SetFolderColor { name: "Head".into(), color: Some([200, 40, 40]) }).unwrap();
    e.apply(Command::RenameFolder { name: "Character".into(), to: "Hero".into() }).unwrap();
    assert_eq!(e.project.folder("Head").and_then(|f| f.parent.clone()).as_deref(), Some("Hero"));
    let bytes = tooncraft_format::to_bytes(&e.project).unwrap();
    assert_eq!(tooncraft_format::from_bytes(&bytes).unwrap(), e.project);
    // taking the layers out drops the now-empty folders
    e.apply(Command::SetLayerFolder { layer: 0, folder: None }).unwrap();
    e.apply(Command::SetLayerFolder { layer: 1, folder: None }).unwrap();
    assert!(e.project.folders.is_empty());
    while e.project != before && e.undo().is_ok() {}
    assert_eq!(e.project, before);
}

#[test]
fn marks_presets_smart_retime_and_inbetween_guides() {
    use tooncraft_doc::{Ease, Mark, TimingPreset};
    let mut e = Engine::new(Project::new("Test", 320, 240, 12, 13).unwrap());
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(60.0, 60.0, 20.0) }).unwrap();
    e.apply(Command::Stroke { layer: 0, frame: 12, brush: ink(), samples: circle(260.0, 60.0, 20.0) }).unwrap();
    let before = e.project.clone();
    e.apply(Command::SetMark { layer: 0, frame: 0, mark: Some(Mark::Key) }).unwrap();
    e.apply(Command::SetMark { layer: 0, frame: 12, mark: Some(Mark::Key) }).unwrap();
    assert!(e.apply(Command::SetMark { layer: 0, frame: 5, mark: Some(Mark::Key) }).is_err(), "no drawing at frame 6");
    // three inbetweens on an even chart, with guides on a new layer above
    e.apply(Command::AddInbetweens { layer: 0, frame: 0, count: 3, ease: Ease::Linear, guides: true }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#--#--#--#--#");
    assert_eq!(e.project.layers.len(), 2);
    let g = &e.project.layers[1];
    assert!(g.locked && g.name.ends_with("guides"));
    let mid = e.project.drawing(g.drawing_at(6).unwrap()).unwrap();
    assert!(mid.pixel(40, 60)[3] > 0 && mid.pixel(240, 60)[3] > 0, "the guide at the middle shows both drawings");
    assert!(mid.pixel(40, 60)[3] < 200, "each at half strength");
    // smart re-time with a slow start keeps the keys
    e.apply(Command::RetimeBetweenKeys { layer: 0, from: 0, to: 12, ease: Ease::In }).unwrap();
    let s = sheet(&e.project.layers[0].cells);
    assert!(s.starts_with('#') && s.ends_with('#') && s.matches('#').count() == 5, "{s}");
    assert_ne!(s, "#--#--#--#--#");
    // a preset over the whole range
    e.apply(Command::ApplyTiming { layer: 0, from: 0, to: 12, preset: TimingPreset::Even { frames: 2 } }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#-#-#-#-#-...");
    let bytes = tooncraft_format::to_bytes(&e.project).unwrap();
    assert_eq!(tooncraft_format::from_bytes(&bytes).unwrap(), e.project);
    let json = serde_json::to_string(&Command::ApplyTiming { layer: 0, from: 0, to: 3, preset: TimingPreset::SlowStart }).unwrap();
    assert!(json.contains(r#""preset":{"kind":"slow_start"}"#), "{json}");
    for _ in 0..5 {
        e.undo().unwrap();
    }
    assert_eq!(e.project, before);
}

#[test]
fn canvas_resize_and_crop_move_drawings_without_resampling() {
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(60.0, 60.0, 20.0) }).unwrap();
    e.apply(Command::AddPeg { name: "P".into(), parent: None }).unwrap();
    e.apply(Command::SetCameraKey { frame: 0, x: 160.0, y: 120.0, zoom: 1.0, angle: 0.0, camera: 0 }).unwrap();
    let before = e.project.clone();
    let at = |e: &Engine, x, y| e.pick_color(0, x, y);
    let ring = at(&e, 40, 60);
    // grow to the right and down, keeping the top left in place
    e.apply(Command::ResizeCanvas { width: 640, height: 480, anchor: (0.0, 0.0) }).unwrap();
    assert_eq!((e.project.width(), e.project.height()), (640, 480));
    assert_eq!(at(&e, 40, 60), ring, "pixels are moved, not resampled");
    e.undo().unwrap();
    // centred: everything moves by half the growth, pivots and camera keys too
    e.apply(Command::ResizeCanvas { width: 420, height: 240, anchor: (0.5, 0.5) }).unwrap();
    assert_eq!(at(&e, 90, 60), ring);
    assert_eq!(e.project.pegs[0].pivot, (210.0, 120.0));
    assert_eq!(e.project.camera.keys[0].x, 210.0);
    e.undo().unwrap();
    assert_eq!(e.project, before);
    e.apply(Command::CropCanvas { x: 30, y: 30, width: 100, height: 80 }).unwrap();
    assert_eq!(at(&e, 10, 30), ring);
    assert!(e.apply(Command::CropCanvas { x: 0, y: 0, width: 0, height: 10 }).is_err());
    e.undo().unwrap();
    assert_eq!(e.project, before, "undo brings the cut paint back");
}

#[test]
fn boardcraft_board_becomes_a_layout() {
    let dir = scratch("board");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("boats.boardcraft");
    std::fs::write(&path, tooncraft_interop::boards::demo().unwrap()).unwrap();
    // a 128×64 shot: the 64×32 board scales up ×2
    let mut e = Engine::new(Project::new("Test", 128, 64, 12, 4).unwrap());
    let before = e.project.clone();
    e.apply(Command::ImportBoards { path: path.to_string_lossy().into_owned(), frame: 0, camera: true }).unwrap();
    let p = &e.project;
    assert_eq!(p.length(), 12, "the shot grew to the board's 12 frames");
    let b = &p.layers[0];
    assert!(b.locked && b.name.starts_with("Boards"));
    assert_eq!(sheet(&b.cells), "#-----#---#-");
    assert!(b.cells.iter().filter_map(|c| c.key()).all(|d| p.marks.get(&d) == Some(&tooncraft_doc::Mark::Key)));
    let first = p.drawing(b.drawing_at(0).unwrap()).unwrap();
    assert_eq!(first.pixel(10, 10), [200, 0, 0, 255], "scaled ×2: board pixel (5, 5) lands at (10, 10)");
    assert!(p.camera.enabled);
    assert_eq!(p.camera.keys.len(), 2);
    let k = p.camera.keys[1];
    assert_eq!((k.frame, k.x, k.y, k.zoom, k.angle), (5, 32.0, 32.0, 2.0, 10.0));
    e.undo().unwrap();
    assert_eq!(e.project, before);
    assert!(e.apply(Command::ImportBoards { path: dir.join("missing.boardcraft").to_string_lossy().into_owned(), frame: 0, camera: true }).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_scale_loop_and_digits() {
    let e = Engine::new(tooncraft_doc::Project::new("Scale", 64, 48, 12, 3).unwrap());
    let dir = std::env::temp_dir().join(format!("tooncraft-scale-{}", std::process::id()));
    let o = ExportOptions { start: 0, end: 3, paper: true, scale: 2, loop_forever: false, digits: 6, burn_in: false };
    assert_eq!(o.size(&e.project), (32, 24));
    let files = png_sequence(&e.project, &dir, "s", o, |_| {}).unwrap();
    assert!(files[0].ends_with("s_000001.png"), "{:?}", files[0]);
    let png = std::fs::read(&files[0]).unwrap();
    let be = |i: usize| u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]);
    assert_eq!((be(16), be(20)), (32, 24), "the IHDR size is half the canvas");
    gif(&e.project, &dir.join("once.gif"), o, |_| {}).unwrap();
    let bytes = std::fs::read(dir.join("once.gif")).unwrap();
    assert!(!bytes.windows(11).any(|w| w == b"NETSCAPE2.0"), "a GIF that plays once has no loop block");
    // hostile values are refused before anything is written
    assert!(png_sequence(&e.project, &dir, "x", ExportOptions { scale: 0, ..o }, |_| {}).is_err());
    assert!(png_sequence(&e.project, &dir, "x", ExportOptions { scale: 99, ..o }, |_| {}).is_err());
    assert!(png_sequence(&e.project, &dir, "x", ExportOptions { digits: 200, ..o }, |_| {}).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn jpeg_and_exr_sequences_and_transparent_png() {
    use crate::export::{ExportOptions, exr_sequence, jpeg_sequence, png_sequence};
    let mut e = Engine::new(tooncraft_doc::Project::new("Seq", 32, 24, 12, 2).unwrap());
    e.apply(Command::Fill { layer: 0, frame: 0, x: 2, y: 2, color: [200, 30, 30, 255], options: Default::default(), reference: Default::default() }).unwrap();
    e.apply(Command::NewDrawing { layer: 0, frame: 1 }).unwrap();
    let dir = std::env::temp_dir().join(format!("tooncraft-seq-{}", std::process::id()));
    let o = ExportOptions { start: 0, end: 2, paper: false, ..Default::default() };
    let j = jpeg_sequence(&e.project, &dir, "j", o, 85, |_| {}).unwrap();
    assert_eq!(j.len(), 2);
    assert_eq!(&std::fs::read(&j[0]).unwrap()[..2], &[0xFF, 0xD8], "a JPEG");
    let x = exr_sequence(&e.project, &dir, "x", o, |_| {}).unwrap();
    assert_eq!(&std::fs::read(&x[0]).unwrap()[..4], &[0x76, 0x2F, 0x31, 0x01], "an OpenEXR file");
    // without the paper, an empty frame is fully transparent in the PNG
    let p = png_sequence(&e.project, &dir, "p", o, |_| {}).unwrap();
    let img = craft_image_codecs::decode(&std::fs::read(&p[1]).unwrap()).unwrap();
    let rgba = img.to_rgba8();
    assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0), "transparent background");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn burn_ins_mark_the_bottom_of_exported_frames() {
    use crate::export::{ExportOptions, png_sequence};
    let e = Engine::new(tooncraft_doc::Project::new("Review", 320, 180, 24, 2).unwrap());
    let dir = std::env::temp_dir().join(format!("tooncraft-burn-{}", std::process::id()));
    let o = ExportOptions { start: 0, end: 1, paper: true, burn_in: true, ..Default::default() };
    let f = png_sequence(&e.project, &dir, "b", o, |_| {}).unwrap();
    let img = craft_image_codecs::decode(&std::fs::read(&f[0]).unwrap()).unwrap().to_rgba8();
    let px = |x: usize, y: usize| {
        let i = (y * 320 + x) * 4;
        [img[i], img[i + 1], img[i + 2]]
    };
    assert!(px(200, 176)[0] < 150, "the bottom bar is dark");
    assert!(px(200, 20)[0] > 200, "the paper above is untouched");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_options_by_name_into_a_layer_and_placement() {
    use crate::import::{ImportOptions, Placement, sequence_name};
    assert_eq!(sequence_name("/a/walk_0001.png"), "walk");
    assert_eq!(sequence_name("run-12.tif"), "run");
    assert_eq!(sequence_name("0001.png"), "0001", "a name of digits only stays");
    let dir = std::env::temp_dir().join(format!("tooncraft-import-opts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, w: u32, h: u32, c: [u8; 4]| {
        let img = tooncraft_raster::RgbaImage::filled(w, h, tooncraft_raster::premultiply(c));
        let p = dir.join(name);
        std::fs::write(&p, tooncraft_format::encode_png(&img).unwrap()).unwrap();
        p.to_string_lossy().into_owned()
    };
    let files = vec![write("walk_01.png", 8, 8, [255, 0, 0, 255]), write("walk_02.png", 8, 8, [255, 0, 0, 255]), write("run_01.png", 8, 8, [0, 0, 255, 255])];
    let mut e = Engine::new(tooncraft_doc::Project::new("Imp", 64, 32, 12, 6).unwrap());
    // one layer per file name
    e.apply(Command::ImportImages {
        paths: files.clone(),
        frame: 0,
        hold: 1,
        name: "x".into(),
        options: ImportOptions { by_name: true, ..Default::default() },
    })
    .unwrap();
    let names: Vec<&str> = e.project.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Layer 1", "walk", "run"]);
    assert!(e.project.drawing_at(1, 1).is_some() && e.project.drawing_at(2, 1).is_none());
    e.undo().unwrap();
    assert_eq!(e.project.layers.len(), 1, "one undo step");
    // into the current layer, from frame 2
    e.apply(Command::ImportImages {
        paths: files[..1].to_vec(),
        frame: 2,
        hold: 2,
        name: "x".into(),
        options: ImportOptions { into_layer: Some(0), ..Default::default() },
    })
    .unwrap();
    assert_eq!(e.project.layers.len(), 1);
    assert_eq!(e.project.layers[0].exposure_range(2), Some((2, 4)));
    // placement: fill covers the canvas; actual leaves the rest empty
    let mut f = Engine::new(tooncraft_doc::Project::new("Fill", 64, 32, 12, 2).unwrap());
    f.apply(Command::ImportImages {
        paths: files[2..].to_vec(),
        frame: 0,
        hold: 1,
        name: "x".into(),
        options: ImportOptions { placement: Placement::Fill, ..Default::default() },
    })
    .unwrap();
    assert_eq!(f.pick_color(0, 1, 1)[..3], [0, 0, 255], "fill reaches the corner");
    let mut a = Engine::new(tooncraft_doc::Project::new("Actual", 64, 32, 12, 2).unwrap());
    a.apply(Command::ImportImages {
        paths: files[2..].to_vec(),
        frame: 0,
        hold: 1,
        name: "x".into(),
        options: ImportOptions { placement: Placement::Actual, ..Default::default() },
    })
    .unwrap();
    assert_ne!(a.pick_color(0, 1, 1)[..3], [0, 0, 255], "actual size leaves the corner");
    assert_eq!(a.pick_color(0, 32, 16)[..3], [0, 0, 255], "and sits in the middle");
    // a locked layer refuses, nothing changes
    e.apply(Command::SetLayer { layer: 0, visible: None, locked: Some(true), opacity: None }).unwrap();
    assert!(
        e.apply(Command::ImportImages {
            paths: files.clone(),
            frame: 0,
            hold: 1,
            name: "x".into(),
            options: ImportOptions { into_layer: Some(0), ..Default::default() }
        })
        .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Removes a test's folder when the test ends, also when it fails.
pub(crate) struct Gone(std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn video_export_in_every_codec_and_container() {
    use crate::export::{Container, VideoCodec, video};
    let dir = scratch("codecs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _gone = Gone(dir.clone());
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: ink(), samples: circle(100.0, 100.0, 40.0) }).unwrap();
    let mut o = ExportOptions::whole(&e.project);
    o.end = 4;
    for (codec, container, name, want) in [
        (VideoCodec::H264, Container::Mov, "a.mov", "h264"),
        (VideoCodec::Hevc, Container::Mp4, "b.mp4", "hevc"),
        (VideoCodec::Hevc, Container::Mov, "c.mov", "hevc"),
        (VideoCodec::Av1, Container::Mp4, "d.mp4", "av1"),
    ] {
        let path = dir.join(name);
        video(&e.project, &path, o, codec, container, |_| {}).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let file = craft_media::isobmff::open(bytes.as_slice()).unwrap();
        assert_eq!(file.is_quicktime, container == Container::Mov, "{name}");
        let t = file.track_of_kind(craft_media::isobmff::TrackKind::Video).unwrap();
        let t = &file.tracks[t];
        assert_eq!(t.codec().map(|c| c.name()), Some(want), "{name}");
        assert_eq!(t.samples.len(), 4, "{name}");
        assert!(t.samples[0].is_sync, "{name} starts on a key picture");
        assert!(t.samples.iter().all(|s| s.size > 0), "{name}");
    }
    // AV1 has no QuickTime mapping: an error, and no file
    let path = dir.join("e.mov");
    assert!(video(&e.project, &path, o, VideoCodec::Av1, Container::Mov, |_| {}).is_err());
    assert!(!path.exists());
}

/// An empty folder for one test, and the guard that removes it.
pub(crate) fn scratch_dir(name: &str) -> (std::path::PathBuf, Gone) {
    let d = scratch(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    (d.clone(), Gone(d))
}

/// A 6-frame shot whose frame `i` has a black square at `x = 20 + 40 i`, written as an MP4.
fn moving_square_movie(dir: &std::path::Path) -> String {
    let mut e = Engine::new(Project::new("Square", 320, 240, 12, 6).unwrap());
    for i in 0..6u32 {
        let x = 20 + 40 * i;
        let mut img = tooncraft_raster::RgbaImage::transparent(320, 240);
        for y in 100..140 {
            for xx in x..x + 30 {
                img.set_pixel(xx, y, [0, 0, 0, 255]);
            }
        }
        let mut s = tooncraft_raster::Surface::new(320, 240).unwrap();
        s.load_image(&img).unwrap();
        let id = e.project.add_drawing(Some(s)).unwrap();
        e.project.layers[0].cells[i as usize] = tooncraft_doc::Cell::Key(id);
    }
    let path = dir.join("square.mp4");
    mp4(&e.project, &path, ExportOptions::whole(&e.project), |_| {}).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn import_video_as_a_reference_layer() {
    let (dir, _gone) = scratch_dir("video");
    let movie = moving_square_movie(&dir);
    let mut e = Engine::new(Project::new("Roto", 320, 240, 24, 4).unwrap());
    let before = e.project.clone();
    e.apply(Command::ImportVideo { path: movie.clone(), frame: 0, options: Default::default() }).unwrap();
    // 12 fps video into a 24 fps shot: every picture held two frames; the shot grows to fit
    assert_eq!(e.project.length(), 12);
    let l = &e.project.layers[0];
    assert_eq!(l.name, "square");
    assert!(l.locked && (l.opacity - 0.5).abs() < 1e-6, "a locked, faded reference at the bottom");
    assert!(l.guide, "a guide: drawn over on screen, left out of exports");
    let export = tooncraft_doc::render_camera(&e.project, 2, tooncraft_doc::RenderOptions { paper: false, ..Default::default() });
    assert!(export.opaque_bounds().is_none(), "the video is not in the export");
    assert_eq!(sheet(&l.cells), "#-#-#-#-#-#-");
    // each picture is the right one: the square moves 40 px a picture
    for i in 0..6u32 {
        let f = i * 2;
        assert!(e.pick_color(f, 20 + 40 * i + 15, 120)[0] < 170, "picture {i} has its square (black at half opacity)");
        if i > 0 {
            assert!(e.pick_color(f, 20 + 40 * (i - 1) + 5, 120)[0] > 220, "picture {i} is not the one before");
        }
    }
    e.undo().unwrap();
    assert_eq!(e.project, before, "one undo step takes it all back");
}

#[test]
fn import_part_of_a_video_on_a_layer_on_top() {
    let (dir, _gone) = scratch_dir("video-part");
    let movie = moving_square_movie(&dir);
    let mut e = engine(); // 12 fps, 8 frames
    let options = crate::VideoImport { from_seconds: 1.0 / 12.0, every: 2, max_frames: 2, reference: false, grow: false };
    e.apply(Command::ImportVideo { path: movie, frame: 3, options }).unwrap();
    let l = e.project.layers.last().unwrap();
    assert!(!l.locked);
    // pictures 1 and 3, each held for two frames (every 2nd picture of a 12 fps video)
    assert_eq!(sheet(&l.cells), "...#-#-.");
    assert!(e.pick_color(3, 60 + 15, 120)[0] < 60);
    assert!(e.pick_color(5, 140 + 15, 120)[0] < 60);
    assert_eq!(e.project.length(), 8, "without grow the shot keeps its length");
}

#[test]
fn a_bad_video_changes_nothing() {
    let (dir, _gone) = scratch_dir("video-bad");
    let mut e = engine();
    let before = e.project.clone();
    let junk = dir.join("junk.mp4");
    std::fs::write(&junk, b"\0\0\0\x18ftypisom not really a movie").unwrap();
    let missing = dir.join("missing.mp4");
    for p in [junk, missing] {
        assert!(matches!(
            e.apply(Command::ImportVideo { path: p.to_string_lossy().into_owned(), frame: 0, options: Default::default() }),
            Err(EngineError::Import(_))
        ));
    }
    let movie = moving_square_movie(&dir);
    // past the end of the video, and past the shot's end
    let late = crate::VideoImport { from_seconds: 60.0, ..Default::default() };
    assert!(e.apply(Command::ImportVideo { path: movie.clone(), frame: 0, options: late }).is_err());
    assert!(e.apply(Command::ImportVideo { path: movie, frame: 8, options: Default::default() }).is_err());
    assert_eq!(e.project, before);
}

#[test]
fn import_video_command_reads_from_json() {
    let c: Command = serde_json::from_str(r#"{"cmd":"import_video","path":"a.mp4"}"#).unwrap();
    assert_eq!(c, Command::ImportVideo { path: "a.mp4".into(), frame: 0, options: Default::default() });
    let c: Command = serde_json::from_str(r#"{"cmd":"import_video","path":"a.mp4","frame":2,"options":{"every":2,"reference":false}}"#).unwrap();
    let Command::ImportVideo { frame, options, .. } = c else { panic!("not a video import") };
    assert_eq!((frame, options.every, options.reference, options.grow), (2, 2, false, true));
}

#[test]
fn video_import_is_capped_by_memory_and_count() {
    use crate::interchange::video_fit;
    assert_eq!(video_fit(320, 240), crate::import::MAX_IMPORT, "small canvases stop at the drawing cap");
    assert_eq!(video_fit(1920, 1080), (crate::MAX_VIDEO_BYTES / (1920 * 1080 * 4)) as usize);
    assert_eq!(video_fit(16384, 16384), 2);
    assert!(video_fit(0, 0) <= crate::import::MAX_IMPORT);
    // a cap below the video's length keeps that many pictures, no more
    let (dir, _gone) = scratch_dir("video-cap");
    let movie = moving_square_movie(&dir);
    let mut e = engine();
    e.apply(Command::ImportVideo { path: movie, frame: 0, options: crate::VideoImport { max_frames: 1, ..Default::default() } }).unwrap();
    assert_eq!(sheet(&e.project.layers[0].cells), "#.......");
}

#[test]
fn a_full_shot_refuses_a_video_without_changing() {
    let (dir, _gone) = scratch_dir("video-full");
    let movie = moving_square_movie(&dir);
    // 2 frames: the import would grow the shot to 6 before adding its layer
    let mut e = Engine::new(Project::new("Full", 320, 240, 12, 2).unwrap());
    while e.project.layers.len() < tooncraft_doc::MAX_LAYERS {
        let n = e.project.layers.len();
        e.project.add_layer("x", n).unwrap();
    }
    let before = e.project.clone();
    let undo = e.undo_label().map(str::to_owned);
    let r = e.apply(Command::ImportVideo { path: movie, frame: 0, options: Default::default() });
    assert!(r.is_err(), "no room for another layer");
    assert_eq!(e.project.length(), 2, "the shot did not grow");
    assert_eq!(e.project, before, "nothing changed");
    assert_eq!(e.undo_label().map(str::to_owned), undo, "and no undo step was added");
}

#[test]
fn paper_texture_command_sets_saves_and_refuses_a_missing_image() {
    let mut e = engine();
    let cmd: Command =
        serde_json::from_str(r#"{"cmd":"set_paper_texture","texture":{"kind":"canvas","scale":4,"angle":15,"contrast":1.5,"strength":0.6}}"#).unwrap();
    e.apply(cmd).unwrap();
    let t = e.project.paper.texture;
    assert_eq!((t.kind, t.strength), (tooncraft_brush::GrainKind::Canvas, 0.6));
    assert!(e.is_dirty(), "a setting change is unsaved work");
    let back = tooncraft_format::from_bytes(&tooncraft_format::to_bytes(&e.project).unwrap()).unwrap();
    assert_eq!(back.paper.texture, t, "saved with the shot");
    // an image that is not in the tip table is refused and changes nothing
    let missing = tooncraft_doc::PaperTexture { kind: tooncraft_brush::GrainKind::Image, image: Some(77), ..t };
    assert_eq!(e.apply(Command::SetPaperTexture { texture: missing }), Err(EngineError::NoGrainImage(77)));
    assert_eq!(e.project.paper.texture, t);
    // hostile numbers are clamped
    e.apply(Command::SetPaperTexture { texture: tooncraft_doc::PaperTexture { strength: 9.0, scale: f32::NAN, ..t } }).unwrap();
    assert_eq!((e.project.paper.texture.strength, e.project.paper.texture.scale), (1.0, 3.0));
    // a file without a texture loads with plain paper
    let plain = tooncraft_format::from_bytes(&tooncraft_format::to_bytes(&engine().project).unwrap()).unwrap();
    assert!(plain.paper.texture.is_off());
}

#[test]
fn shift_pin_moves_a_pin_as_a_setting_and_refuses_a_missing_one() {
    let mut e = engine();
    e.apply(Command::TogglePin { layer: 0, frame: 3 }).unwrap();
    e.apply(Command::ShiftPin { index: 0, x: 40, y: -9, turn: -450 }).unwrap();
    let s = e.project.light_table.pins[0].shift;
    assert_eq!((s.x, s.y, s.turn), (40, -9, 3150), "turns wrap into one revolution");
    assert_eq!(e.undo_label(), None, "a light-table setting is not an undo step");
    assert!(e.apply(Command::ShiftPin { index: 1, x: 0, y: 0, turn: 0 }).is_err());
    // hostile numbers are capped, and the command reads from a JSON line
    let c: Command = serde_json::from_str(r#"{"cmd":"shift_pin","index":0,"x":2147483647}"#).unwrap();
    e.apply(c).unwrap();
    assert_eq!(e.project.light_table.pins[0].shift.x, tooncraft_doc::MAX_PIN_SHIFT);
    assert_eq!(e.project.light_table.pins[0].shift.turn, 0);
}

#[test]
fn a_typed_line_keys_mouths_without_sound() {
    let mut e = Engine::new(tooncraft_doc::Project::new("Talk", 64, 48, 12, 12).unwrap());
    let mut ids = Vec::new();
    for f in 0..3 {
        e.apply(Command::NewDrawing { layer: 0, frame: f }).unwrap();
        ids.push(e.project.drawing_at(0, f).unwrap());
    }
    use tooncraft_lipsync::Mouth;
    for (m, d) in [(Mouth::Rest, ids[0]), (Mouth::Closed, ids[1]), (Mouth::Open, ids[2])] {
        e.apply(Command::SetMouth { layer: 0, mouth: m, drawing: Some(d) }).unwrap();
    }
    let c: Command = serde_json::from_str(r#"{"cmd":"lip_sync_text","layer":0,"text":"Mama!","settings":{"min_hold":2}}"#).unwrap();
    e.apply(c).unwrap();
    let at = |f| e.project.drawing_at(0, f);
    // m a m a on twos, then rest
    let want = [ids[1], ids[1], ids[2], ids[2], ids[1], ids[1], ids[2], ids[2], ids[0], ids[0]];
    for (f, d) in want.iter().enumerate() {
        assert_eq!(at(f as u32), Some(*d), "frame {f}");
    }
    assert_eq!(e.undo_label(), Some("Lip sync from dialogue"));
    // nothing to say, or no chart, is an error that changes nothing
    let before = e.project.clone();
    assert!(e.apply(Command::LipSyncText { layer: 0, from: 0, text: "123 ...".into(), settings: Default::default() }).is_err());
    e.apply(Command::AddLayer { name: "Plain".into(), index: None }).unwrap();
    let before2 = e.project.clone();
    assert!(e.apply(Command::LipSyncText { layer: 1, from: 0, text: "hello".into(), settings: Default::default() }).is_err());
    assert_eq!(e.project, before2);
    assert_ne!(before, before2);
}

#[test]
fn an_animated_tip_shows_the_cell_of_the_frame_drawn_on() {
    let mut e = engine();
    // two 8×8 cells: the first a full square, the second only its left column
    let mut alpha = vec![0u8; 16 * 8];
    for y in 0..8 {
        for x in 0..8 {
            alpha[y * 16 + x] = 255;
        }
        alpha[y * 16 + 8] = 255;
    }
    e.apply(Command::AddTip { id: 5, name: "two".into(), width: 16, height: 8, alpha }).unwrap();
    let brush = tooncraft_brush::Brush {
        tip: Some(5),
        tip_cells: 2,
        tip_order: tooncraft_brush::TipOrder::Frame,
        size: 30.0,
        ..tooncraft_brush::Brush::preset(tooncraft_brush::BrushKind::Ink)
    };
    let dot = vec![Sample::at(60.0, 60.0, 1.0, 0.0)];
    let cmd = |frame| Command::Stroke { layer: 0, frame, brush, samples: dot.clone() };
    e.apply(cmd(0)).unwrap();
    e.apply(cmd(1)).unwrap();
    let inked = |f: u32| {
        let d = e.project.drawing_at(0, f).unwrap();
        e.project.drawing(d).unwrap().tiles().map(|(_, t)| t.bytes().as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count()).sum::<usize>()
    };
    assert!(inked(0) > inked(1) * 3, "frame 1 shows the full cell, frame 2 the thin one: {} vs {}", inked(0), inked(1));
}

#[test]
fn layered_exr_holds_the_composite_and_each_visible_layer() {
    use crate::export::{ExportOptions, exr_layered_sequence};
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("tooncraft-exr-layers-{}", std::process::id()));
    let _gone = Gone(dir.clone());
    let mut e = Engine::new(tooncraft_doc::Project::new("Layers", 32, 24, 12, 1).unwrap());
    e.apply(Command::Fill { layer: 0, frame: 0, x: 2, y: 2, color: [200, 30, 30, 255], options: Default::default(), reference: Default::default() }).unwrap();
    // two more layers with the same awkward name, the top one hidden
    for _ in 0..2 {
        let n = e.project.layers.len();
        e.project.add_layer("ink.lines", n).unwrap();
    }
    e.project.layers[2].visible = false;
    let base = e.project.layers[0].name.replace('.', "_");
    let o = ExportOptions { start: 0, end: 1, paper: false, ..Default::default() };
    let files = exr_layered_sequence(&e.project, &dir, "c", o, |_| {}).unwrap();
    assert_eq!(files.len(), 1);
    let bytes = std::fs::read(&files[0]).unwrap();
    let part = craft_exr::decode::decode_part(&bytes, 0, &|_| true, &craft_exr::decode::Limits::default()).unwrap();
    let mut names: Vec<&str> = part.channels.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    let mut want = vec!["A".to_string(), "B".into(), "G".into(), "R".into()];
    for l in [base.as_str(), "ink_lines"] {
        want.extend(["A", "B", "G", "R"].map(|c| format!("{l}.{c}")));
    }
    want.sort_unstable();
    assert_eq!(names, want, "the main picture and the two visible layers, the hidden one left out");
    let value = |name: &str, i: usize| match &part.channels.iter().find(|c| c.name == name).unwrap().samples {
        craft_exr::decode::Samples::F16(v) => v[i].to_f32(),
        _ => panic!("half floats"),
    };
    // red 200 in sRGB is about 0.58 in linear light, opaque
    assert!((value("R", 5) - 0.578).abs() < 0.01, "linear red, got {}", value("R", 5));
    assert!((value(&format!("{base}.A"), 5) - 1.0).abs() < 1e-3);
    assert_eq!(value("ink_lines.A", 5), 0.0, "the empty layer is transparent");
    // an impossible size is refused before anything is written
    let many = ExportOptions { start: 0, end: 1, paper: false, ..Default::default() };
    let mut big = tooncraft_doc::Project::new("Big", 4096, 4096, 12, 1).unwrap();
    for i in 0..4 {
        big.add_layer("x", i).unwrap();
    }
    assert!(exr_layered_sequence(&big, &dir.join("big"), "b", many, |_| {}).is_err());
    assert!(!dir.join("big").exists());
}

#[test]
fn a_texture_overlay_shows_on_a_filled_layer_in_the_picture() {
    let mut e = engine();
    // a closed shape, filled: a flat colour until the layer has a texture
    e.apply(Command::Stroke {
        layer: 0,
        frame: 0,
        brush: tooncraft_brush::Brush { size: 4.0, ..tooncraft_brush::Brush::preset(BrushKind::Ink) },
        samples: circle(160.0, 120.0, 80.0),
    })
    .unwrap();
    e.apply(Command::Fill { layer: 0, frame: 0, x: 160, y: 120, color: [200, 60, 60, 255], options: Default::default(), reference: Default::default() })
        .unwrap();
    let flat = tooncraft_doc::render_frame(&e.project, 0, tooncraft_doc::RenderOptions::default());
    let cmd: Command = serde_json::from_str(
        r#"{"cmd":"add_effect","layer":0,"effect":{"kind":{"type":"texture","kind":"canvas","scale":3,"angle":10,"contrast":1.5,"amount":0.8}}}"#,
    )
    .unwrap();
    e.apply(cmd).unwrap();
    let textured = tooncraft_doc::render_frame(&e.project, 0, tooncraft_doc::RenderOptions::default());
    let inside = |img: &tooncraft_raster::RgbaImage| (140..180).map(|x| img.pixel(x, 120)).collect::<std::collections::BTreeSet<_>>();
    assert!(inside(&flat).len() <= 2, "the fill is flat: {:?}", inside(&flat));
    assert!(inside(&textured).len() > 8, "the weave shows in the fill");
    // one undo step takes it off again
    e.undo().unwrap();
    assert_eq!(tooncraft_doc::render_frame(&e.project, 0, tooncraft_doc::RenderOptions::default()), flat);
}

#[test]
fn turn_keys_survive_save_and_load_and_effects_film_through_a_turned_camera() {
    let mut e = engine();
    e.apply(Command::Stroke { layer: 0, frame: 0, brush: Brush { size: 30.0, ..ink() }, samples: circle(160.0, 120.0, 20.0) }).unwrap();
    e.apply(Command::SetCameraTurn { frame: 0, pan: 10.0, tilt: -5.0, fov: 60.0, camera: 0 }).unwrap();
    e.apply(Command::SetCameraTurn { frame: 6, pan: -10.0, tilt: 0.0, fov: 45.0, camera: 0 }).unwrap();
    let dir = std::env::temp_dir().join(format!("tooncraft-turns-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(dir.clone());
    let file = dir.join("turns.toon");
    tooncraft_format::save(&file, &e.project).unwrap();
    let back = tooncraft_format::load(&file).unwrap();
    assert_eq!(back.camera.turns, e.project.camera.turns);
    assert_eq!(tooncraft_doc::render_camera(&back, 3, RenderOptions::default()), tooncraft_doc::render_camera(&e.project, 3, RenderOptions::default()));
    // a layer effect runs on the projected picture: a blur softens the turned ring
    let plain = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    e.project.layers[0].effects = vec![tooncraft_fx::Effect::new(tooncraft_fx::EffectKind::Blur { radius: 6.0 })];
    let blurred = tooncraft_doc::render_camera(&e.project, 0, RenderOptions::default());
    let soft = |img: &tooncraft_raster::RgbaImage| img.data.chunks(4).filter(|p| p[0] > 40 && p[0] < 200).count();
    assert!(soft(&blurred) > soft(&plain) + 50, "{} {}", soft(&plain), soft(&blurred));
}

/// A two-layer shot whose bottom layer ("Footage") is a guide.
fn shot_with_a_guide() -> Project {
    let mut p = Project::new("Guides", 32, 24, 12, 3).unwrap();
    p.layers[0].name = "Footage".into();
    let d = p.add_drawing(None).unwrap();
    p.drawing_mut(d).unwrap().tile_mut(0).unwrap().bytes_mut()[0..4].copy_from_slice(&[255, 0, 0, 255]);
    p.layers[0].set_key(0, d);
    p.layers[0].guide = true;
    p.add_layer("Ink", 1).unwrap();
    let e = p.add_drawing(None).unwrap();
    p.drawing_mut(e).unwrap().tile_mut(0).unwrap().bytes_mut()[8..12].copy_from_slice(&[0, 0, 255, 255]);
    p.layers[1].set_key(0, e);
    p
}

#[test]
fn guide_layers_are_not_in_layered_exports() {
    let p = shot_with_a_guide();
    let (dir, _gone) = scratch_dir("guides");
    // OpenRaster: the file's layers, read back
    let path = dir.join("frame.ora");
    ora_frame(&p, 0, &path).unwrap();
    let layers = tooncraft_interop::ora::import(&std::fs::read(&path).unwrap()).unwrap();
    let names: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
    assert!(names.contains(&"Ink") && !names.contains(&"Footage"), "{names:?}");
    assert!(layers.iter().all(|l| l.image.data[0..4] == [0, 0, 0, 0]), "no guide pixels in any layer");
    // Photoshop: one frame and the frame groups
    for bytes in [tooncraft_interop::psd::export_frame(&p, 0).unwrap(), tooncraft_interop::psd::export_frames(&p, 0, 2, false).unwrap()] {
        let layers = tooncraft_interop::psd::import(&bytes, 4096).unwrap();
        let names: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
        assert!(names.iter().any(|n| n.contains("Ink")) && !names.iter().any(|n| n.contains("Footage")), "{names:?}");
    }
    // exposure sheets and per-layer files
    assert!(!tooncraft_interop::xdts::export(&p).contains("Footage"));
    assert!(!tooncraft_interop::otio::to_json(&p).contains("Footage"));
    let files = tooncraft_interop::layer_sequences::export(&p, &dir, 0, 1, |_| {}).unwrap();
    assert!(files.iter().all(|f| !f.to_string_lossy().contains("Footage")) && !files.is_empty(), "{files:?}");
}
