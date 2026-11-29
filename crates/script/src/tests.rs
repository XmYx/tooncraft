use super::*;
use tooncraft_engine::Engine;

fn shot() -> Engine {
    let mut p = Project::new("Walk", 64, 48, 12, 8).unwrap();
    p.add_layer("Ink", 1).unwrap();
    p.markers.insert(2, "contact".into());
    Engine::new(p)
}

fn go(e: &mut Engine, src: &str) -> Report {
    run(e, src, "Script", &[("count".into(), "3".into())], &Limits::default())
}

#[test]
fn commands_reads_and_one_undo_step() {
    let mut e = shot();
    let r = go(
        &mut e,
        r#"
        let n = parse_int(ARGS.count);
        for f in 0..n { run(#{cmd: "new_drawing", layer: 1, frame: f * 2}); }
        print(`${name()} ${width()}x${height()} @ ${fps()} fps, ${length()} frames, ${layer_count()} layers`);
        print(layer_name(1) + " " + layer_visible(1) + " " + layer_locked(1));
        print(note(2) + " / " + note(3));
        print(drawing_at(1, 0) != () && drawing_at(1, 2) != ());
        let ls = layers();
        print(`${shot().length} ${ls.len()} ${ls[1].name} ${ls[1].index} ${ls[0].opacity}`);
        "#,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.commands, 3);
    assert_eq!(r.output, ["Walk 64x48 @ 12 fps, 8 frames, 2 layers", "Ink true false", "contact / ", "true", "8 2 Ink 1 1.0"]);
    assert!(e.project.layers[1].drawing_at(4).is_some());
    assert_eq!(e.undo_label(), Some("Script"), "the run is one step");
    e.undo().unwrap();
    assert!(e.project.layers[1].drawing_at(0).is_none(), "and undoing it takes every command back");
    assert!(!e.can_undo());
}

#[test]
fn a_failing_script_changes_nothing_and_says_where() {
    let mut e = shot();
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    let before = e.project.clone();
    let r = go(&mut e, "run(#{cmd: \"new_drawing\", layer: 1, frame: 1});\n\nrun(#{cmd: \"no_such_command\"});");
    let err = r.error.unwrap();
    assert_eq!(err.line, Some(3), "{err}");
    assert!(err.message.contains("not a command"), "{err}");
    assert_eq!(e.project, before, "the first command is rolled back");
    assert_eq!(e.undo_label(), Some("New drawing").or(e.undo_label()), "history as it was");
    assert_eq!(e.undo_len(), 1);
    // a command the engine refuses is an error too
    let r = go(&mut e, "run(#{cmd: \"new_drawing\", layer: 99, frame: 0});");
    assert!(r.error.is_some());
    assert_eq!(e.project, before);
    // a parse error
    let r = go(&mut e, "let x = ;");
    assert!(r.error.unwrap().line.is_some());
}

#[test]
fn a_caught_error_keeps_the_rest() {
    let mut e = shot();
    let r = go(
        &mut e,
        r#"try { run(#{cmd: "new_drawing", layer: 99, frame: 0}); } catch (err) { print("refused"); } run(#{cmd: "new_drawing", layer: 1, frame: 5});"#,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output, ["refused"]);
    assert!(e.project.layers[1].drawing_at(5).is_some());
}

#[test]
fn limits_stop_hostile_scripts() {
    let mut e = shot();
    let before = e.project.clone();
    let tight = Limits { max_operations: 100_000, max_time: Duration::from_secs(2), max_commands: 5, max_output_lines: 3, ..Limits::default() };
    let cases = [
        "loop {}",
        "fn f(x) { f(x + 1) } f(0);",
        "let s = \"x\"; loop { s += s; }",
        "let a = []; loop { a.push(1); }",
        "for f in 0..100 { run(#{cmd: \"new_drawing\", layer: 1, frame: f % 8}); }",
        "eval(\"1\")",
        "import \"x\" as y;",
    ];
    for src in cases {
        let r = run(&mut e, src, "Script", &[], &tight);
        assert!(r.error.is_some(), "{src} must stop");
        assert_eq!(e.project, before, "{src} changed the shot");
    }
    let r = run(&mut e, "for i in 0..10 { print(i); }", "Script", &[], &tight);
    assert_eq!(r.output.len(), 4, "three lines and a note that more were dropped");
    let big = "x".repeat(tight.max_source_bytes + 1);
    assert!(run(&mut e, &big, "Script", &[], &tight).error.is_some());
}

#[test]
fn a_script_that_changes_nothing_adds_no_step() {
    let mut e = shot();
    e.apply(Command::NewDrawing { layer: 0, frame: 0 }).unwrap();
    e.undo().unwrap();
    assert!(e.can_redo());
    let r = go(&mut e, "print(length());");
    assert_eq!(r.error, None);
    assert!(e.can_redo(), "redo survives a read-only script");
    assert!(!e.can_undo());
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]
    #[test]
    fn any_text_is_refused_or_run_without_panicking(src in "\\PC{0,200}") {
        let mut e = shot();
        let tight = Limits { max_operations: 20_000, max_time: Duration::from_millis(200), ..Limits::default() };
        let _ = run(&mut e, &src, "Script", &[], &tight);
    }
}

#[test]
fn objects_read_live_and_their_setters_are_commands() {
    let mut e = shot();
    let r = go(
        &mut e,
        r#"
        let s = shot();
        let ink = s.layer(1);
        print(`${s.name} ${s.width}x${s.height} ${s.fps} ${s.length} ${s.layers.len()}`);
        ink.name = "Line";
        ink.opacity = 0.5;
        ink.blend = "multiply";
        ink.locked = true;
        ink.locked = false;
        ink.new_drawing(0);
        ink.expose(0, 3);
        ink.new_drawing(5);
        print(`${ink.name} ${ink.opacity} ${ink.blend} ${ink.index} ${ink.drawing_at(2) != ()} ${ink.drawing_at(3) == ()}`);
        let x = ink.exposures();
        print(`${x.len()} ${x[0].frame} ${x[0].length} ${x[1].frame}`);
        let bg = s.add_layer("Paper");
        bg.move_to(0);
        print(`${ink.index} ${bg.index} ${s.layer_named("Paper") == bg} ${s.layer_named("nope")}`);
        let p = s.add_peg("Body");
        ink.hang_from(p);
        p.set_key(4, #{x: 10, angle: 15.0});
        print(`${ink.peg.name} ${p.keys} ${p.at(4).x} ${p.at(4).angle} ${p.at(4).scale_x}`);
        s.set_note(1, "hit");
        print(`${s.note(1)} ${s.layers[2]}`);
        s.length = 12;
        print(s.length);
        "#,
    );
    assert_eq!(r.error, None, "{:?}", r.output);
    assert_eq!(r.output, ["Walk 64x48 12 8 2", "Line 0.5 multiply 1 true true", "2 0 3 5", "2 0 true ", "Body 1 10.0 15.0 1.0", "hit Layer \"Line\"", "12"]);
    assert_eq!(e.project.layers[2].name, "Line");
    assert_eq!(e.project.length(), 12);
    assert_eq!(e.undo_len(), 1, "every setter of the run is one undo step");
    e.undo().unwrap();
    assert_eq!(e.project.layers.len(), 2);
    assert_eq!(e.project.layers[1].name, "Ink");
}

#[test]
fn objects_refuse_bad_values_and_deleted_layers() {
    let mut e = shot();
    let before = e.project.clone();
    for src in [
        "shot().layer(1).opacity = 2.0;",
        "shot().layer(1).opacity = 0.0 / 0.0;",
        "shot().layer(1).blend = \"glow\";",
        "shot().layer(9);",
        "shot().layer(-1);",
        "let l = shot().layer(1); l.delete(); print(l.name);",
        "shot().layer(1).new_drawing(-3);",
        "let p = shot().add_peg(\"P\"); p.set_key(0, #{wobble: 1});",
        "let p = shot().add_peg(\"P\"); p.set_key(0, #{x: \"far\"});",
        "shot().frame = 99;",
    ] {
        let r = go(&mut e, src);
        assert!(r.error.is_some(), "{src} must fail");
        assert_eq!(e.project, before, "{src} changed the shot");
    }
    // a deleted layer prints as such instead of failing
    let r = go(&mut e, "let l = shot().layer(1); l.delete(); print(l);");
    assert_eq!(r.output, ["Layer (deleted)"]);
}

#[test]
fn a_script_starts_where_the_user_is_and_can_move_them() {
    let mut e = shot();
    let here = Context { frame: 3, layer: 1 };
    let r = run_at(&mut e, "print(`${shot().frame} ${shot().layer.name} ${current_frame()}`);", "Script", &[], &Limits::default(), here);
    assert_eq!(r.output, ["3 Ink 3"]);
    assert_eq!(r.moved_to, None, "reading does not move the user");
    let r = run_at(&mut e, "let s = shot(); s.frame = 6; s.layer = s.layer(0);", "Script", &[], &Limits::default(), here);
    assert_eq!(r.error, None);
    assert_eq!(r.moved_to, Some(Context { frame: 6, layer: 0 }));
    let r = run_at(&mut e, "go_to(7); select_layer(0); throw \"no\";", "Script", &[], &Limits::default(), here);
    assert_eq!(r.moved_to, None, "a failed run does not move the user");
}

#[test]
fn where_the_user_is_left_is_clamped_to_the_shot_the_run_left() {
    let mut e = shot();
    let here = Context { frame: 0, layer: 0 };
    let r = run_at(&mut e, "select_layer(1); shot().layer(1).delete();", "Script", &[], &Limits::default(), here);
    assert_eq!(r.error, None);
    assert_eq!(r.moved_to, Some(Context { frame: 0, layer: 0 }), "the selected layer was deleted");
    let mut e = shot();
    let r = run_at(&mut e, "go_to(7); let s = shot(); s.length = 4;", "Script", &[], &Limits::default(), here);
    assert_eq!(r.error, None);
    assert_eq!(r.moved_to, Some(Context { frame: 3, layer: 0 }), "the shot got shorter after the move");
}

#[test]
fn the_released_shot_map_reads_still_work() {
    // 0.2.0 scripts read shot() as a map whose layers was a count
    let mut e = shot();
    let r = go(
        &mut e,
        r#"let s = shot(); print(`${s["name"]} ${s["width"]} ${s["fps"]} ${s["length"]} ${s["layers"]}`); for i in 0..shot()["layers"] { print(layer_name(i)); }"#,
    );
    assert_eq!(r.error, None);
    assert_eq!(r.output, ["Walk 64 12 8 2", "Layer 1", "Ink"]);
    assert!(go(&mut e, r#"shot()["nope"]"#).error.is_some());
}

#[test]
fn more_setters_and_lookups() {
    let mut e = shot();
    let r = go(
        &mut e,
        r#"
        let s = shot();
        s.fps = 24;
        let ink = s.layer(1);
        ink.depth = 2;
        ink.visible = false;
        ink.new_drawing(1);
        ink.clear(1);
        let a = s.add_peg("Arm");
        let b = s.add_peg("Hand");
        ink.hang_from(b);
        ink.hang_from(());
        print(`${s.fps} ${ink.depth} ${ink.visible} ${ink.drawing_at(1) == ()} ${ink.peg == ()} ${s.peg_named("Arm") == a} ${s.peg_named("Leg") == ()} ${b.parent == ()}`);
        "#,
    );
    assert_eq!(r.error, None, "{:?}", r.output);
    assert_eq!(r.output, ["24 2.0 false true true true true true"]);
    assert!(go(&mut e, "select_layer(5);").error.is_some(), "no layer 5");
    // setters count against the command limit like run()
    let tight = Limits { max_commands: 3, ..Limits::default() };
    let before = e.project.clone();
    let r = run(&mut e, "let l = shot().layer(1); for i in 0..10 { l.name = `n${i}`; }", "Script", &[], &tight);
    assert!(r.error.unwrap().message.contains("more than 3 commands"));
    assert_eq!(e.project, before);
    let tight = Limits { max_operations: 2_000, ..Limits::default() };
    let r = run(&mut e, "let l = shot().layer(1); loop { l.visible = l.visible; }", "Script", &[], &tight);
    assert!(r.error.is_some());
    assert_eq!(e.project, before);
}
