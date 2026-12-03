//! UI tests for Drawing ▸ Clean Up Scans: the window opens from the menu and cleans the current
//! layer's scanned drawings in one undo step. The accessibility check is on.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, Queryable};
use tooncraft_doc::{Cell, Project};
use tooncraft_raster::{RgbaImage, Surface};

use crate::app::ToonApp;
use crate::args::Cli;

fn harness() -> Harness<'static, ToonApp> {
    let ctx = egui::Context::default();
    let mut app = ToonApp::with_context(&ctx, Cli::default()).without_autosave();
    // one scanned sheet: cream paper with a grey stroke
    let mut p = Project::new("Scan", 320, 200, 12, 4).unwrap();
    let mut img = RgbaImage::filled(320, 200, [240, 236, 225, 255]);
    for x in 60..260 {
        img.set_pixel(x, 100, [70, 70, 75, 255]);
        img.set_pixel(x, 101, [70, 70, 75, 255]);
    }
    let mut s = Surface::new(320, 200).unwrap();
    s.load_image(&img).unwrap();
    let d = p.add_drawing(Some(s)).unwrap();
    p.layers[0].cells[0] = Cell::Key(d);
    app.engine = tooncraft_engine::Engine::new(p);
    app.layer = 0;
    let mut h = crate::framework::kittest().with_size(vec2(1700.0, 940.0)).with_accessibility_check(true).build_ui_state(
        |ui, app: &mut ToonApp| {
            let ctx = ui.ctx().clone();
            app.tick(&ctx);
            app.draw(ui);
        },
        app,
    );
    h.run();
    h
}

fn alpha(h: &Harness<'static, ToonApp>, x: i64, y: i64) -> u8 {
    let p = &h.state().engine.project;
    p.drawing(p.drawing_at(0, 0).unwrap()).unwrap().pixel(x, y)[3]
}

#[test]
fn clean_up_scans_from_the_drawing_menu_makes_the_paper_transparent() {
    let mut h = harness();
    h.get_by_label("Drawing").click();
    h.run();
    h.get(By::new().label("Clean Up Scans…")).click();
    h.run();
    assert!(h.state().scan_ui.open);
    // this sheet has no peg holes
    h.get(By::new().label("Peg holes along")).click();
    h.run();
    h.get(By::new().label("No peg holes")).click();
    h.run();
    h.get(By::new().label("Clean Up")).click();
    h.run();
    assert_eq!(alpha(&h, 20, 20), 0, "paper is gone");
    assert!(alpha(&h, 150, 100) > 100, "the line stays");
    assert!(!h.state().scan_ui.open);
    assert_eq!(h.state().engine.undo_label(), Some("Clean up scans"));
}

#[test]
fn a_sheet_without_holes_says_so_and_stays_as_it_was() {
    let mut h = harness();
    h.state_mut().scan_ui.open = true;
    h.run();
    h.get(By::new().label("Clean Up")).click();
    h.run();
    assert!(h.state().status.contains("no peg holes"), "{}", h.state().status);
    assert_eq!(alpha(&h, 20, 20), 255);
    assert!(h.state().scan_ui.open);
}
