#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod history;
mod metrics;

use app::HwPulseApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 780.0])
            .with_min_inner_size([860.0, 600.0])
            .with_title("HWPulse — local hardware monitor")
            .with_active(true),
        ..Default::default()
    };

    eframe::run_native(
        "HWPulse",
        options,
        Box::new(|cc| Ok(Box::new(HwPulseApp::new(cc)))),
    )
}
