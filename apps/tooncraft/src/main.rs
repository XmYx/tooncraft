//! ToonCraft desktop app: hand-drawn, frame-by-frame animation.
//!
//! Usage: `tooncraft [--demo] [--frame N] [--screenshot <file.png>] [--bench-playback <s>] [file.toon]`;
//! `--help` prints the options.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]
#![forbid(unsafe_code)]

#[macro_use]
mod i18n;
mod app;
mod args;
mod asset_library;
#[cfg(test)]
mod asset_library_ui_tests;
#[cfg(test)]
mod auto_paint_ui_tests;
mod brush_editor;
mod brush_library;
mod brush_presets;
mod camera_capture;
mod camera_path;
#[cfg(test)]
mod camera_path_ui_tests;
#[cfg(test)]
mod camera_ui_tests;
#[cfg(test)]
mod cameras_ui_tests;
mod canvas;
mod canvas_header;
mod canvas_tools;
mod checkout;
#[cfg(test)]
mod checkout_ui_tests;
mod clone_tool;
#[cfg(test)]
mod clone_ui_tests;
mod color;
mod colour_layers_ui;
#[cfg(test)]
mod colour_layers_ui_tests;
mod colour_manage;
#[cfg(test)]
mod colour_manage_ui_tests;
mod colour_tools;
#[cfg(test)]
mod colour_ui_tests;
mod command_search;
mod commands;
mod comp_panel;
#[cfg(test)]
mod comp_ui_tests;
mod comp_view;
mod context_menus;
#[cfg(test)]
mod context_menus_ui_tests;
mod contour_tool;
#[cfg(test)]
mod contour_ui_tests;
mod control;
#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod controllers_ui_tests;
mod curves;
#[cfg(test)]
mod curves_ui_tests;
mod display_session;
mod dock;
#[cfg(test)]
mod dock_ui_tests;
mod draw_aids;
#[cfg(test)]
mod drawaids_ui_tests;
mod drawing_library;
#[cfg(test)]
mod drawing_library_ui_tests;
mod effects_panel;
mod export_dialog;
mod frame_cache;
mod framework;
#[cfg(test)]
mod fx_ui_tests;
#[cfg(test)]
mod gaps_ui_tests;
#[cfg(test)]
mod gradient_swatch_ui_tests;
#[cfg(test)]
mod guidance_ui_tests;
mod history_panel;
#[cfg(test)]
mod history_ui_tests;
mod icons;
#[cfg(test)]
mod ik_ui_tests;
mod import_dialog;
#[cfg(test)]
mod keyboard_reach_ui_tests;
mod keys;
#[cfg(test)]
mod language_ui_tests;
mod latency;
mod layer_fx;
mod layer_ops;
mod layer_tree;
mod layers_list;
#[cfg(test)]
mod linked_style_ui_tests;
mod lipsync_panel;
mod liquify_tool;
#[cfg(test)]
mod liquify_ui_tests;
mod macro_ui;
mod menu_actions;
#[cfg(test)]
mod menu_actions_tests;
mod menu_commands;
mod menus;
#[cfg(test)]
mod menus_ui_tests;
#[cfg(test)]
mod mesh_warp_ui_tests;
mod mic;
#[cfg(test)]
mod mic_ui_tests;
mod model_ui;
#[cfg(test)]
mod model_ui_tests;
mod morph_tool;
#[cfg(test)]
mod morph_ui_tests;
mod motion_record;
#[cfg(test)]
mod motion_record_ui_tests;
#[cfg(test)]
mod multi_transform_ui_tests;
mod onion_popover;
mod panel_chrome;
mod panel_views;
mod panels;
#[cfg(test)]
mod panels_ui_tests;
mod peg_transform;
#[cfg(test)]
mod peg_transform_ui_tests;
mod pegs;
#[cfg(test)]
mod pen_ui_tests;
mod pipeline;
mod plugins_ui;
#[cfg(test)]
mod plugins_ui_tests;
#[cfg(test)]
mod poses_ui_tests;
mod preferences;
mod quick_mask;
#[cfg(test)]
mod quick_mask_ui_tests;
mod reference_viewer;
#[cfg(test)]
mod reference_viewer_ui_tests;
mod render;
mod review_ui;
#[cfg(test)]
mod review_ui_tests;
mod rig_exchange_ui;
mod rig_library;
#[cfg(test)]
mod rig_library_ui_tests;
mod rig_tool;
#[cfg(test)]
mod rig_ui_tests;
mod rulers_ui;
#[cfg(test)]
mod rulers_ui_tests;
mod scan_ui;
#[cfg(test)]
mod scan_ui_tests;
mod scene_menus;
mod scene_presets;
#[cfg(test)]
mod scene_ui_tests;
mod script_panel;
#[cfg(test)]
mod script_ui_tests;
mod selection_tools;
#[cfg(test)]
mod selection_ui_tests;
mod sheet;
#[cfg(test)]
mod shell_chrome_ui_tests;
#[cfg(test)]
mod shell_ui_tests;
mod shots_panel;
#[cfg(test)]
mod shots_ui_tests;
mod sound;
mod sound_panel;
#[cfg(test)]
mod space_ui_tests;
mod start_screen;
mod status_strip;
#[cfg(test)]
mod swatch_ui_tests;
mod tablet;
#[cfg(test)]
mod tc3_anim_ui_tests;
#[cfg(test)]
mod tcqol_camera_ui_tests;
#[cfg(test)]
mod tcqol_layout_ui_tests;
#[cfg(test)]
mod tcqol_menus_ui_tests;
#[cfg(test)]
mod tcqol_panels_ui_tests;
#[cfg(test)]
mod tcqol_render_ui_tests;
#[cfg(test)]
mod tcqol_tools_ui_tests;
#[cfg(test)]
mod tcqol_view_ui_tests;
#[cfg(test)]
mod tcui_time_ui_tests;
mod text_tool;
#[cfg(test)]
mod text_ui_tests;
mod textures;
mod theme;
mod timeline;
mod timeline_extras;
mod timeline_header;
mod timeline_rows;
#[cfg(test)]
mod timeline_rows_ui_tests;
mod timeline_ruler;
#[cfg(test)]
mod timeline_ui_tests;
mod timing_panel;
mod tool_options;
mod tool_palettes;
#[cfg(test)]
mod tool_palettes_ui_tests;
#[cfg(test)]
mod tool_properties_ui_tests;
mod tool_rail;
mod top_bar;
#[cfg(test)]
mod touch_ui_tests;
#[cfg(test)]
mod track_ui_tests;
#[cfg(test)]
mod ui_tests;
mod unsaved;
#[cfg(test)]
mod unsaved_ui_tests;
#[cfg(test)]
mod vector_layers_ui_tests;
#[cfg(test)]
mod vector_ui_tests;
mod video_dialog;
mod view;
mod view_options;
mod views;
#[cfg(test)]
mod views_ui_tests;
mod workspaces;

use args::{Cli, Launch};

/// Reverse-DNS app id: Linux `.desktop` file, hicolor icon name and Wayland app id.
pub const APP_ID: &str = "ai.storyteller.tooncraft";

fn main() -> eframe::Result {
    let cli: Cli = match args::parse(std::env::args().skip(1)) {
        Ok(Launch::Run(cli)) => *cli,
        Ok(Launch::Print(text)) => {
            print!("{text}");
            return Ok(());
        }
        Err(e) => {
            eprintln!("tooncraft: {e}\n\n{}", args::USAGE);
            std::process::exit(2);
        }
    };
    let size = if cli.screenshot.is_some() { [1600.0, 1000.0] } else { [1500.0, 940.0] };
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("ToonCraft").with_app_id(APP_ID).with_inner_size(size).with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    // a pen on a Wayland session works only through Xwayland (see display_session.rs)
    #[cfg(target_os = "linux")]
    if display_session::choose_xwayland() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    eframe::run_native("ToonCraft", options, Box::new(move |cc| Ok(Box::new(app::ToonApp::new(cc, cli)))))
}
