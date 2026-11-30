//! `tooncraft-cli`: every ToonCraft action from the command line.
//!
//! ```text
//! tooncraft-cli new <file.toon> [--size 1920x1080] [--fps 24] [--frames 48] [--name NAME]
//! tooncraft-cli demo <file.toon> [--size 1280x720] [--large [--frames N]]
//! tooncraft-cli import <file.toon> <image>… [--frame N] [--hold N] [--name NAME]
//! tooncraft-cli info <file.toon>
//! tooncraft-cli run <file.toon> <commands.jsonl | -> [--font <file.ttf>]…   apply JSON-lines commands, then save
//! tooncraft-cli run-script <file.toon> <script.rhai> [--arg NAME=VALUE]… [--time-limit SECONDS]   run a script, then save
//! tooncraft-cli batch-script <script.rhai> <file.toon>… [--arg NAME=VALUE]… [--out-dir DIR]   run a script on each shot
//! tooncraft-cli export <file.toon> (--png <dir> | --gif <file> | --ora <file> [--frame N]) [--range A..B] [--transparent]
//! tooncraft-cli export <file.toon> (--webp <file> | --webp-frame <file> [--frame N]) [--lossy [--quality 0-100]] [--range A..B] [--transparent]
//! tooncraft-cli export <file.toon> (--sheet-pdf <file.pdf> | --frames-pdf <file.pdf> [--per-page 1|2|4|6|9|12] [--range A..B]) [--paper a4|letter]
//! tooncraft-cli export <file.toon> (--tga <dir> | --tiff <dir> | --exr-layers <dir> | --scene <dir> | --psd-frames <file> [--psb]) [--range A..B] [--transparent]
//! tooncraft-cli control <method> [PARAMS-JSON | -] [--port N] [--token T]   ask a running ToonCraft window
//! tooncraft-cli control script <script.rhai> [--arg NAME=VALUE]… [--port N]   run a script in it
//! tooncraft-cli check <file.toon>                          interrupted saves, backup, load check
//! tooncraft-cli bench [--json]                             stroke latency, fill, compositing, save
//! tooncraft-cli brush (make <kind> <file> | info <file> | preview <file> <png> [--size WxH] | import-abr <file.abr> <dir>)
//! ```
//! Exit codes: 0 success, 1 failure, 2 usage error.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod bench;
mod brush;
mod control;

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use tooncraft_doc::Project;
use tooncraft_engine::export::{self, ExportOptions};
use tooncraft_engine::{Command, Engine, sheet};

const USAGE: &str = "usage:
  tooncraft-cli new <file.toon> [--size WxH] [--fps N] [--frames N] [--name NAME]
  tooncraft-cli demo <file.toon> [--size WxH] [--large [--frames N]]
  tooncraft-cli import <file.toon> <image>… [--frame N] [--hold N] [--name NAME]
  tooncraft-cli import-video <file.toon> <movie.mp4|.mov> [--frame N] [--from SECONDS] [--every N] [--max N] [--on-top] [--keep-length]
  tooncraft-cli info <file.toon>
  tooncraft-cli run <file.toon> <commands.jsonl | -> [--font <file.ttf>]…   (text commands use the fonts given, by file name)
  tooncraft-cli run-script <file.toon> <script.rhai> [--arg NAME=VALUE]… [--time-limit SECONDS]
  tooncraft-cli batch-script <script.rhai> <file.toon>… [--arg NAME=VALUE]… [--out-dir DIR] [--time-limit SECONDS]
  tooncraft-cli export <file.toon> (--png <dir> | --gif <file> | --ora <file> [--frame N] | …) [--range A..B] [--transparent]
  tooncraft-cli export <file.toon> (--mp4 <file> | --mov <file>) [--codec h264|h265|av1] [--range A..B]
  tooncraft-cli export <file.toon> (--webp <file> | --webp-frame <file> [--frame N]) [--lossy [--quality 0-100]] [--range A..B] [--transparent]
  tooncraft-cli export <file.toon> (--sheet-pdf <file.pdf> | --frames-pdf <file.pdf> [--per-page 1|2|4|6|9|12] [--range A..B]) [--paper a4|letter]
  tooncraft-cli export <file.toon> (--tga <dir> | --tiff <dir> | --exr-layers <dir> | --scene <dir> | --psd-frames <file> [--psb]) [--range A..B] [--transparent]
  tooncraft-cli control <method> [PARAMS-JSON | -] [--port N] [--token T]   (a running window that allows it; methods: control.capabilities)
  tooncraft-cli control script <script.rhai> [--arg NAME=VALUE]… [--port N]
  tooncraft-cli check <file.toon>
  tooncraft-cli (checkout | checkin | release | lock-status) <file.toon> [--artist NAME]   (artist: TOONCRAFT_ARTIST or the account's name)
  tooncraft-cli scrub <file.toon>          step through every frame; time and memory (TOONCRAFT_PAGE_BUDGET_MB)
  tooncraft-cli bench [--json]
  tooncraft-cli bench --effects [--size WxH] [--frames N] [--threads N] [--json]
  tooncraft-cli brush (make <kind> <file.toonbrush> | info <file.toonbrush> | preview <file.toonbrush> <out.png> [--size WxH] | import-abr <file.abr> <dir>)
";

struct Args {
    positional: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse(raw: impl Iterator<Item = String>) -> Args {
        let mut positional = Vec::new();
        let mut flags = Vec::new();
        let mut it = raw.peekable();
        while let Some(a) = it.next() {
            if let Some(name) = a.strip_prefix("--") {
                let takes = matches!(
                    name,
                    "size"
                        | "fps"
                        | "frames"
                        | "name"
                        | "artist"
                        | "png"
                        | "gif"
                        | "ora"
                        | "mp4"
                        | "mov"
                        | "codec"
                        | "apng"
                        | "frame"
                        | "range"
                        | "hold"
                        | "psd"
                        | "levels"
                        | "layers"
                        | "scene"
                        | "prores"
                        | "webp"
                        | "webp-frame"
                        | "tga"
                        | "tiff"
                        | "sheet-pdf"
                        | "paper"
                        | "frames-pdf"
                        | "per-page"
                        | "exr-layers"
                        | "psd-frames"
                        | "quality"
                        | "prores-layers"
                        | "wav"
                        | "mouth-sheet"
                        | "layer"
                        | "threads"
                        | "font"
                        | "arg"
                        | "out-dir"
                        | "time-limit"
                        | "from"
                        | "every"
                        | "max"
                        | "port"
                        | "token"
                );
                let v = if takes { it.next() } else { None };
                flags.push((name.to_string(), v));
            } else {
                positional.push(a);
            }
        }
        Args { positional, flags }
    }

    fn flag(&self, name: &str) -> Option<&str> {
        self.flags.iter().find(|(n, _)| n == name).and_then(|(_, v)| v.as_deref())
    }

    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }

    fn file(&self, i: usize) -> Result<PathBuf, String> {
        self.positional.get(i).map(PathBuf::from).ok_or_else(|| format!("missing file argument\n\n{USAGE}"))
    }
}

fn size(s: Option<&str>, default: (u32, u32)) -> Result<(u32, u32), String> {
    let Some(s) = s else { return Ok(default) };
    let (w, h) = s.split_once(['x', 'X']).ok_or("size is WIDTHxHEIGHT, e.g. 1920x1080")?;
    Ok((w.trim().parse().map_err(|_| "bad width")?, h.trim().parse().map_err(|_| "bad height")?))
}

fn num(s: Option<&str>, default: u32) -> Result<u32, String> {
    s.map(|v| v.parse::<u32>().map_err(|_| format!("not a number: {v}"))).unwrap_or(Ok(default))
}

/// A script's source, `--arg NAME=VALUE` pairs and limits (`--time-limit SECONDS`).
fn script_setup(a: &Args, script: &Path) -> Result<(String, Vec<(String, String)>, tooncraft_script::Limits), String> {
    let limits =
        tooncraft_script::Limits { max_time: std::time::Duration::from_secs(u64::from(num(a.flag("time-limit"), 10)?.clamp(1, 3600))), ..Default::default() };
    let len = std::fs::metadata(script).map_err(|e| format!("{}: {e}", script.display()))?.len();
    if len > limits.max_source_bytes as u64 {
        return Err(format!("{}: a script over {} bytes is not read", script.display(), limits.max_source_bytes));
    }
    let source = std::fs::read_to_string(script).map_err(|e| format!("{}: {e}", script.display()))?;
    let mut args = Vec::new();
    for (_, v) in a.flags.iter().filter(|(n, _)| n == "arg") {
        let v = v.as_deref().ok_or("--arg needs NAME=VALUE")?;
        let (k, v) = v.split_once('=').ok_or_else(|| format!("--arg {v}: write NAME=VALUE"))?;
        args.push((k.to_string(), v.to_string()));
    }
    Ok((source, args, limits))
}

/// Run a script on a shot, printing its output; its error (with the place) fails the command.
fn run_script(e: &mut Engine, script: &Path, source: &str, args: &[(String, String)], limits: &tooncraft_script::Limits) -> Result<(), String> {
    let label = script.file_stem().and_then(|s| s.to_str()).unwrap_or("Script");
    let r = tooncraft_script::run(e, source, label, args, limits);
    for line in &r.output {
        println!("{line}");
    }
    match r.error {
        Some(err) => Err(format!("{}: {err} (nothing was changed)", script.display())),
        None => {
            println!("{}: {} commands in {} ms", script.display(), r.commands, r.elapsed.as_millis());
            Ok(())
        }
    }
}

/// The artist the command line acts as: `TOONCRAFT_ARTIST`, else the account's name.
fn artist() -> String {
    ["TOONCRAFT_ARTIST", "USER", "USERNAME"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty())).unwrap_or_default()
}

/// Refuse to write a shot someone else has checked out (see `docs/checkout.md`).
fn writable(path: &Path) -> Result<(), String> {
    use tooncraft_format::lock;
    match lock::read(path) {
        Ok(Some(l)) if !(l.artist == artist().trim() && l.machine == lock::machine_name()) => {
            Err(format!("{}: checked out by {} on {} since {}", path.display(), l.artist, l.machine, l.since.format("%Y-%m-%d %H:%M UTC")))
        }
        Ok(_) => Ok(()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn save(path: &Path, e: &Engine) -> Result<(), String> {
    writable(path)?;
    let r = tooncraft_format::save(path, &e.project).map_err(|e| e.to_string())?;
    // the holder's lock records the file as saved, so a later check-in from the app still works
    if let Ok(Some(l)) = tooncraft_format::lock::read(path)
        && l.artist == artist().trim()
        && l.machine == tooncraft_format::lock::machine_name()
    {
        tooncraft_format::lock::note_save(path, &l.token).map_err(|e| e.to_string())?;
    }
    println!("saved {} ({} bytes)", path.display(), r.bytes);
    Ok(())
}

fn load(path: &Path) -> Result<Engine, String> {
    if let tooncraft_format::FileState::Interrupted { backup } = tooncraft_format::check(path) {
        return Err(match backup {
            Some(b) => format!("the last save of {} was interrupted; the previous version is {}", path.display(), b.display()),
            None => format!("the last save of {} was interrupted and there is no backup", path.display()),
        });
    }
    let budget = std::env::var("TOONCRAFT_PAGE_BUDGET_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(|mb| mb << 20)
        .unwrap_or(tooncraft_engine::paging::DEFAULT_PAGE_BUDGET);
    Engine::open_paged(path, budget).map_err(|e| format!("{}: {e}", path.display()))
}

fn info(e: &Engine) -> serde_json::Value {
    let p = &e.project;
    serde_json::json!({
        "name": p.name,
        "size": [p.width(), p.height()],
        "fps": p.fps(),
        "frames": p.length(),
        "drawings": p.drawing_count(),
        "unused_drawings": p.unused_drawings().len(),
        "pixel_bytes": p.memory_bytes(),
        "layers": p.layers.iter().rev().map(|l| serde_json::json!({
            "name": l.name, "visible": l.visible, "locked": l.locked, "opacity": l.opacity, "sheet": sheet(&l.cells),
            "peg": l.peg.and_then(|id| p.peg(id)).map(|g| g.name.clone()), "depth": l.depth,
            "folder": l.folder, "clip": l.clip, "effectively_locked": p.is_locked(l),
        })).collect::<Vec<_>>(),
        "pegs": p.pegs.iter().map(|g| serde_json::json!({
            "id": g.id, "name": g.name, "parent": g.parent, "pivot": [g.pivot.0, g.pivot.1],
            "keys": g.keys.iter().map(|k| k.frame + 1).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "camera_shakes": p.camera.shakes.len(),
        "marks": p.marks.iter().map(|(d, m)| serde_json::json!({ "drawing": d, "mark": m })).collect::<Vec<_>>(),
        "folders": p.folders.iter().map(|f| serde_json::json!({
            "name": f.name, "parent": f.parent, "visible": f.visible, "locked": f.locked, "collapsed": f.collapsed, "color": f.color,
        })).collect::<Vec<_>>(),
    })
}

fn range(a: &Args, p: &Project) -> Result<ExportOptions, String> {
    let mut o = ExportOptions::whole(p);
    if let Some(r) = a.flag("range") {
        let (s, e) = r.split_once("..").ok_or("range is A..B (1-based, inclusive)")?;
        let s: u32 = s.parse().map_err(|_| "bad range start")?;
        let e: u32 = e.parse().map_err(|_| "bad range end")?;
        if s == 0 || e < s {
            return Err("range is A..B with 1 ≤ A ≤ B".into());
        }
        o.start = s - 1;
        o.end = e;
    }
    if a.has("transparent") {
        o.paper = false;
    }
    Ok(o)
}

/// `--paper a4|letter` (A4 when not given).
fn print_paper(a: &Args) -> Result<tooncraft_interop::sheet_pdf::Paper, String> {
    match a.flag("paper").unwrap_or("a4") {
        "a4" | "A4" => Ok(tooncraft_interop::sheet_pdf::Paper::A4),
        "letter" | "Letter" => Ok(tooncraft_interop::sheet_pdf::Paper::Letter),
        other => Err(format!("unknown paper {other:?}: use a4 or letter")),
    }
}

fn webp_options(a: &Args) -> Result<export::WebpOptions, String> {
    let quality = num(a.flag("quality"), 80)?;
    if quality > 100 {
        return Err("--quality is 0 to 100".into());
    }
    Ok(export::WebpOptions { lossless: !a.has("lossy"), quality: quality as u8 })
}

fn run() -> Result<(), String> {
    let a = Args::parse(std::env::args().skip(1));
    if a.has("version") {
        println!("tooncraft-cli {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let cmd = a.positional.first().cloned().unwrap_or_default();
    let rest = Args { positional: a.positional.iter().skip(1).cloned().collect(), flags: a.flags.clone() };
    match cmd.as_str() {
        "new" => {
            let (w, h) = size(rest.flag("size"), (1920, 1080))?;
            let p = Project::new(rest.flag("name").unwrap_or("Shot"), w, h, num(rest.flag("fps"), 24)?, num(rest.flag("frames"), 48)?)
                .map_err(|e| e.to_string())?;
            save(&rest.file(0)?, &Engine::new(p))
        }
        "demo" => {
            let (w, h) = size(rest.flag("size"), (1280, 720))?;
            let e = if rest.has("large") {
                // 4K unless a size is given
                let (w, h) = if rest.flag("size").is_some() { (w, h) } else { (3840, 2160) };
                tooncraft_engine::demo::large(w, h, num(rest.flag("frames"), 240)?).map_err(|e| e.to_string())?
            } else {
                tooncraft_engine::demo::demo(w, h).map_err(|e| e.to_string())?
            };
            save(&rest.file(0)?, &e)
        }
        "scrub" => {
            // step through every frame as playback does (read the drawings shown, page the rest)
            // and report time and memory: the long-shot measurement in docs/performance.md
            let t0 = std::time::Instant::now();
            let mut e = load(&rest.file(0)?)?;
            let load_s = t0.elapsed().as_secs_f64();
            let len = e.project.length();
            let t1 = std::time::Instant::now();
            let mut worst = 0f64;
            for f in 0..len {
                let tf = std::time::Instant::now();
                for li in 0..e.project.layers.len() {
                    if let Some(d) = e.project.drawing_at(li, f) {
                        let _ = e.project.drawing(d).map(|s| s.tile_count());
                    }
                }
                e.page(f).map_err(|e| e.to_string())?;
                worst = worst.max(tf.elapsed().as_secs_f64());
            }
            let scrub_s = t1.elapsed().as_secs_f64();
            let peak = std::fs::read_to_string("/proc/self/status").ok().and_then(|s| {
                s.lines().find(|l| l.starts_with("VmHWM")).map(|l| l.split_whitespace().nth(1).unwrap_or("0").parse::<u64>().unwrap_or(0) / 1024)
            });
            println!(
                "{}",
                serde_json::json!({
                    "frames": len, "drawings": e.project.drawing_count(), "load_s": load_s,
                    "scrub_ms_per_frame": scrub_s * 1000.0 / len.max(1) as f64, "scrub_worst_ms": worst * 1000.0,
                    "resident_mb": e.project.memory_bytes() >> 20, "paged_drawings": e.project.paged_count(),
                    "page_file_mb": e.paged_bytes() >> 20, "page_budget_mb": e.page_budget >> 20, "peak_rss_mb": peak,
                })
            );
            Ok(())
        }
        "info" => {
            let e = load(&rest.file(0)?)?;
            println!("{}", serde_json::to_string_pretty(&info(&e)).map_err(|e| e.to_string())?);
            Ok(())
        }
        "run" => {
            let path = rest.file(0)?;
            let mut e = load(&path)?;
            // fonts for text commands, named by their file name without the extension
            for (_, f) in rest.flags.iter().filter(|(n, _)| n == "font") {
                let f = f.as_deref().ok_or("--font needs a font file")?;
                let len = std::fs::metadata(f).map_err(|e| format!("{f}: {e}"))?.len();
                if len > 64 << 20 {
                    return Err(format!("{f}: a font file over 64 MB is not read"));
                }
                let bytes = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
                let name = Path::new(f).file_stem().and_then(|s| s.to_str()).unwrap_or("font").to_string();
                if !e.fonts.add(&name, std::sync::Arc::new(bytes), 0) {
                    return Err(format!("{f}: not a font file ToonCraft can read"));
                }
            }
            let src = rest.positional.get(1).ok_or("run needs a command file (or - for stdin)")?;
            let reader: Box<dyn BufRead> = if src == "-" {
                Box::new(std::io::BufReader::new(std::io::stdin()))
            } else {
                Box::new(std::io::BufReader::new(std::fs::File::open(src).map_err(|e| format!("{src}: {e}"))?))
            };
            for (n, line) in reader.lines().enumerate() {
                let line = line.map_err(|e| e.to_string())?;
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let c: Command = serde_json::from_str(t).map_err(|e| format!("line {}: {e}", n + 1))?;
                match t.get(..60) {
                    Some(head) => println!("{}: {head}…", n + 1),
                    None => println!("{}: {t}", n + 1),
                }
                e.apply(c).map_err(|err| format!("line {}: {err}", n + 1))?;
                if t.contains("\"undo\"") {
                    e.undo().ok();
                }
            }
            save(&path, &e)
        }
        "control" => control::run(&rest),
        "run-script" => {
            let path = rest.file(0)?;
            let script = rest.file(1)?;
            let (source, args, limits) = script_setup(&rest, &script)?;
            let mut e = load(&path)?;
            run_script(&mut e, &script, &source, &args, &limits)?;
            save(&path, &e)
        }
        "batch-script" => {
            let script = rest.file(0)?;
            let shots = rest.positional.get(1..).unwrap_or_default();
            if shots.is_empty() {
                return Err(format!("batch-script needs one or more shots\n\n{USAGE}"));
            }
            let (source, args, limits) = script_setup(&rest, &script)?;
            let out_dir = rest.flag("out-dir").map(PathBuf::from);
            if let Some(d) = &out_dir {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            let mut failed = 0;
            for shot in shots {
                let shot = PathBuf::from(shot);
                println!("== {}", shot.display());
                let done = load(&shot).and_then(|mut e| {
                    run_script(&mut e, &script, &source, &args, &limits)?;
                    let to = match (&out_dir, shot.file_name()) {
                        (Some(d), Some(n)) => d.join(n),
                        _ => shot.clone(),
                    };
                    save(&to, &e)
                });
                if let Err(err) = done {
                    eprintln!("{}: {err}", shot.display());
                    failed += 1;
                }
            }
            if failed > 0 { Err(format!("{failed} of {} shots failed", shots.len())) } else { Ok(()) }
        }
        "export" => {
            let e = load(&rest.file(0)?)?;
            let o = range(&rest, &e.project)?;
            let progress = |f: u32| eprint!("\rframe {}/{}", f + 1, o.end);
            if let Some(dir) = rest.flag("png") {
                let files = export::png_sequence(&e.project, Path::new(dir), "frame", o, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {} PNG files to {dir}", files.len());
            } else if let Some(file) = rest.flag("gif") {
                export::gif(&e.project, Path::new(file), o, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {file}");
            } else if let Some((file, container)) =
                rest.flag("mp4").map(|f| (f, export::Container::Mp4)).or_else(|| rest.flag("mov").map(|f| (f, export::Container::Mov)))
            {
                let codec = match rest.flag("codec").unwrap_or("h264") {
                    "h264" => export::VideoCodec::H264,
                    "h265" | "hevc" => export::VideoCodec::Hevc,
                    "av1" => export::VideoCodec::Av1,
                    other => return Err(format!("--codec is h264, h265 or av1, not “{other}”")),
                };
                export::video(&e.project, Path::new(file), o, codec, container, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {file}");
            } else if let Some(file) = rest.flag("apng") {
                export::apng(&e.project, Path::new(file), o, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {file}");
            } else if let Some(file) = rest.flag("psd") {
                let frame = num(rest.flag("frame"), 1)?.max(1) - 1;
                let bytes = tooncraft_interop::psd::export_frame(&e.project, frame).map_err(|e| e.to_string())?;
                std::fs::write(file, bytes).map_err(|e| format!("{file}: {e}"))?;
                println!("wrote {file}");
            } else if let Some(file) = rest.flag("frames-pdf") {
                let paper = print_paper(&rest)?;
                let per_page = num(rest.flag("per-page"), 4)?;
                let labels = tooncraft_interop::sheet_pdf::Labels::default();
                let bytes = tooncraft_interop::sheet_pdf::frames(&e.project, paper, o.start, o.end, per_page, epaint_default_fonts::UBUNTU_LIGHT, &labels)
                    .map_err(|e| e.to_string())?;
                std::fs::write(file, bytes).map_err(|e| format!("{file}: {e}"))?;
                println!("wrote {file} ({} frames, {per_page} to a page)", o.end - o.start);
            } else if let Some(file) = rest.flag("sheet-pdf") {
                let paper = print_paper(&rest)?;
                let labels = tooncraft_interop::sheet_pdf::Labels::default();
                let bytes = tooncraft_interop::sheet_pdf::export(&e.project, paper, epaint_default_fonts::UBUNTU_LIGHT, &labels).map_err(|e| e.to_string())?;
                std::fs::write(file, bytes).map_err(|e| format!("{file}: {e}"))?;
                let (_, _, pages) = tooncraft_interop::sheet_pdf::layout(&e.project, paper);
                println!("wrote {file} ({pages} pages)");
            } else if let Some(dir) = rest.flag("levels") {
                let files = tooncraft_interop::levels::export(&e.project, Path::new(dir)).map_err(|e| e.to_string())?;
                println!("wrote an XDTS sheet and {} drawings to {dir}", files.len().saturating_sub(1));
            } else if let Some(dir) = rest.flag("scene") {
                let files = tooncraft_interop::scene::export(&e.project, Path::new(dir), o.start, o.end, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote a scene for compositing ({} files) to {dir}", files.len());
            } else if let Some(dir) = rest.flag("layers") {
                let files = tooncraft_interop::layer_sequences::export(&e.project, Path::new(dir), o.start, o.end, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {} PNG files to {dir}", files.len());
            } else if let Some(file) = rest.flag("mouth-sheet") {
                let layer = num(rest.flag("layer"), 1)?.max(1) as usize - 1;
                let text = tooncraft_engine::lipsync::sheet_text(&e.project, layer, file.ends_with(".dat"))?;
                std::fs::write(file, text).map_err(|e| format!("{file}: {e}"))?;
                println!("wrote the mouth timing of layer {} to {file}", layer + 1);
            } else if let Some(file) = rest.flag("wav") {
                tooncraft_engine::audio::export_wav(&e.project, Path::new(file), o.start, o.end)?;
                println!("wrote the sound mix to {file}");
            } else if let Some(dir) = rest.flag("prores-layers") {
                let files = tooncraft_interop::prores::export_layer_movs(&e.project, Path::new(dir), o.start, o.end).map_err(|e| e.to_string())?;
                println!("wrote {} ProRes 4444 movies to {dir}", files.len());
            } else if let Some(file) = rest.flag("prores") {
                tooncraft_interop::prores::export_mov(&e.project, Path::new(file), o.start, o.end, rest.has("alpha")).map_err(|e| e.to_string())?;
                println!("wrote {file}");
            } else if let Some(file) = rest.flag("webp") {
                export::webp_animated(&e.project, Path::new(file), o, webp_options(&rest)?, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {file}");
            } else if let Some(file) = rest.flag("webp-frame") {
                let frame = num(rest.flag("frame"), 1)?.max(1) - 1;
                export::webp_frame(&e.project, frame, Path::new(file), webp_options(&rest)?, o.paper).map_err(|e| e.to_string())?;
                println!("wrote {file}");
            } else if let Some(dir) = rest.flag("tga") {
                let files = export::tga_sequence(&e.project, Path::new(dir), "frame", o, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {} TGA files to {dir}", files.len());
            } else if let Some(dir) = rest.flag("tiff") {
                let files = export::tiff_sequence(&e.project, Path::new(dir), "frame", o, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {} TIFF files to {dir}", files.len());
            } else if let Some(dir) = rest.flag("exr-layers") {
                let files = export::exr_layered_sequence(&e.project, Path::new(dir), "frame", o, progress).map_err(|e| e.to_string())?;
                eprintln!();
                println!("wrote {} layered OpenEXR files to {dir}", files.len());
            } else if let Some(file) = rest.flag("psd-frames") {
                let bytes = tooncraft_interop::psd::export_frames(&e.project, o.start, o.end, rest.has("psb")).map_err(|e| e.to_string())?;
                std::fs::write(file, bytes).map_err(|e| format!("{file}: {e}"))?;
                println!("wrote {file} ({} frames, one layer group each)", o.end - o.start);
            } else if let Some(file) = rest.flag("ora") {
                let frame = num(rest.flag("frame"), 1)?.max(1) - 1;
                export::ora_frame(&e.project, frame, Path::new(file)).map_err(|e| e.to_string())?;
                println!("wrote {file}");
            } else {
                return Err(format!(
                    "export needs --png, --gif, --mp4, --mov, --apng, --prores, --prores-layers, --wav, --mouth-sheet, --psd, --layers, --scene, --levels or --ora\n\n{USAGE}"
                ));
            }
            Ok(())
        }
        "import" => {
            let path = rest.file(0)?;
            let mut e = load(&path)?;
            let images: Vec<String> = rest.positional.iter().skip(1).cloned().collect();
            if images.is_empty() {
                return Err(format!("import needs image files\n\n{USAGE}"));
            }
            let frame = num(rest.flag("frame"), 1)?.max(1) - 1;
            let hold = num(rest.flag("hold"), 1)?;
            let name = rest.flag("name").unwrap_or("Imported").to_string();
            e.apply(Command::ImportImages { paths: images, frame, hold, name, options: Default::default() }).map_err(|e| e.to_string())?;
            save(&path, &e)
        }
        "import-video" => {
            let path = rest.file(0)?;
            let mut e = load(&path)?;
            let src = rest.positional.get(1).cloned().ok_or_else(|| format!("import-video needs a movie file\n\n{USAGE}"))?;
            let frame = num(rest.flag("frame"), 1)?.max(1) - 1;
            let from_seconds = match rest.flag("from") {
                Some(s) => s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| format!("--from takes seconds, not “{s}”"))?,
                None => 0.0,
            };
            let options = tooncraft_engine::VideoImport {
                from_seconds,
                every: num(rest.flag("every"), 1)?.max(1),
                max_frames: num(rest.flag("max"), 0)?,
                reference: !rest.has("on-top"),
                grow: !rest.has("keep-length"),
            };
            e.apply(Command::ImportVideo { path: src, frame, options }).map_err(|e| e.to_string())?;
            save(&path, &e)
        }
        "import-layers" | "import-gif" | "import-sheet" | "set-sound" => {
            let path = rest.file(0)?;
            let mut e = load(&path)?;
            let src = rest.positional.get(1).cloned().ok_or_else(|| format!("{cmd} needs a source file\n\n{USAGE}"))?;
            let frame = num(rest.flag("frame"), 1)?.max(1) - 1;
            let c = match cmd.as_str() {
                "import-layers" => Command::ImportLayers { path: src, frame },
                "import-gif" => Command::ImportGif { path: src, frame },
                "import-sheet" => Command::ImportSheet { path: src },
                _ => Command::SetSound { path: Some(src), offset: frame as i32 },
            };
            e.apply(c).map_err(|e| e.to_string())?;
            save(&path, &e)
        }
        "lock-status" => {
            let path = rest.file(0)?;
            match tooncraft_format::lock::read(&path).map_err(|e| e.to_string())? {
                Some(l) => println!("checked out by {} on {} since {}", l.artist, l.machine, l.since.format("%Y-%m-%d %H:%M UTC")),
                None => println!("not checked out"),
            }
            Ok(())
        }
        "checkout" => {
            let path = rest.file(0)?;
            let who = rest.flag("artist").map(str::to_string).unwrap_or_else(artist);
            let l = tooncraft_format::lock::check_out(&path, &who, &tooncraft_format::lock::machine_name()).map_err(|e| e.to_string())?;
            println!("checked out {} for {} on {}", path.display(), l.artist, l.machine);
            Ok(())
        }
        "checkin" | "release" => {
            let path = rest.file(0)?;
            let who = rest.flag("artist").map(str::to_string).unwrap_or_else(artist);
            let l = tooncraft_format::lock::read(&path).map_err(|e| e.to_string())?.ok_or("the shot is not checked out")?;
            if l.artist != who.trim() || l.machine != tooncraft_format::lock::machine_name() {
                return Err(format!("checked out by {} on {}, not by {} here", l.artist, l.machine, who.trim()));
            }
            if cmd == "checkin" {
                // the shot on disk is the version checked in: it must load, and a numbered copy is kept
                load(&path)?;
                let copy = tooncraft_format::next_version_path(&path);
                let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                craft_atomic::atomic_write(&copy, &bytes).map_err(|e| format!("{}: {e}", copy.display()))?;
                println!("kept {}", copy.display());
            }
            tooncraft_format::lock::release(&path, &l.token).map_err(|e| e.to_string())?;
            println!("{} {}", if cmd == "checkin" { "checked in" } else { "released" }, path.display());
            Ok(())
        }
        "check" => {
            let path = rest.file(0)?;
            match tooncraft_format::check(&path) {
                tooncraft_format::FileState::Clean => println!("no interrupted save"),
                tooncraft_format::FileState::Recovered => println!("an interrupted save had completed; the stale journal was removed"),
                tooncraft_format::FileState::Interrupted { backup } => {
                    return Err(format!("the last save was interrupted; backup: {}", backup.map(|b| b.display().to_string()).unwrap_or_else(|| "none".into())));
                }
            }
            let e = load(&path)?;
            println!("loads fine: {} layers, {} drawings, {} frames", e.project.layers.len(), e.project.drawing_count(), e.project.length());
            Ok(())
        }
        "bench" if a.has("effects") => {
            let (w, h) = match a.flag("size") {
                Some(s) => {
                    let (w, h) = s.split_once('x').ok_or("--size needs WxH")?;
                    (w.parse::<u32>().map_err(|_| "bad width")?, h.parse::<u32>().map_err(|_| "bad height")?)
                }
                None => (1920, 1080),
            };
            if let Some(t) = a.flag("threads") {
                tooncraft_fx::set_max_threads(t.parse::<usize>().map_err(|_| "--threads needs a number")?);
            }
            let file = a.positional.get(1).map(std::path::Path::new);
            bench::effects(a.has("json"), w.clamp(16, 8192), h.clamp(16, 8192), num(a.flag("frames"), 240)?.clamp(1, 2400), file)
        }
        "bench" => bench::run(a.has("json")),
        "brush" => brush::run(&rest.positional, rest.flag("name"), size(rest.flag("size"), (320, 96))?),
        "" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command “{other}”\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.contains("usage:") => {
            eprintln!("tooncraft-cli: {e}");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("tooncraft-cli: {e}");
            ExitCode::FAILURE
        }
    }
}
