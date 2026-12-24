mod app;
mod benchmark;
mod drives;
mod metrics;
mod workload;
mod scheduler;
mod controller;
#[cfg(windows)]
mod direct_io;
#[cfg(windows)]
mod iocp;
#[cfg(windows)]
mod storage;
#[cfg(windows)]
mod native_controller;

use app::DiskMarkApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui_viewport(),
        ..Default::default()
    };
    eframe::run_native(
        "RustDiskMark 0.1.0",
        options,
        Box::new(|cc| Ok(Box::new(DiskMarkApp::new(cc)))),
    )
}

fn egui_viewport() -> eframe::egui::ViewportBuilder {
    eframe::egui::ViewportBuilder::default()
        .with_inner_size([780.0, 570.0])
        .with_min_inner_size([650.0, 480.0])
}
