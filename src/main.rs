#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![forbid(unsafe_code)]
use eframe::{self, egui};
use molaris::ui::{Launch, Viewer, app_icon};

fn run(launch: Launch) -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Molaris  ·  Dental CT")
        .with_app_id("Molaris")
        .with_inner_size(launch.size.unwrap_or([1420., 920.]))
        .with_min_inner_size([960., 640.])
        .with_maximized(launch.size.is_none())
        .with_drag_and_drop(true)
        .with_icon(app_icon());
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        renderer: if launch.compat { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    eframe::run_native("Molaris", options, Box::new(move |cc| Ok(Box::new(Viewer::new(cc, launch)))))
}
fn main() {
    // Bound parallel work on a laptop while keeping CPU time for Windows and the UI.
    let _ = rayon::ThreadPoolBuilder::new().num_threads(std::thread::available_parallelism().map_or(4, |n| n.get().min(8))).build_global();
    let launch = Launch::from_env();
    let compat = launch.compat;
    if let Err(e) = run(launch) {
        if !compat
            && let Ok(exe) = std::env::current_exe()
            && std::process::Command::new(exe).args(std::env::args_os().skip(1)).arg("--compat").spawn().is_ok()
        {
            return;
        }
        rfd::MessageDialog::new()
            .set_title("Molaris startup")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Could not open a graphics window.\n{e}"))
            .show();
    }
}
