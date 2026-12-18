// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod areas;
mod embedded;
mod guide;
mod layouts;
mod log;
mod settings;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PoE2 Act Decoder")
            .with_inner_size([1200.0, 760.0])
            .with_min_inner_size([500.0, 300.0]),
        ..Default::default()
    };
    eframe::run_native("PoE2 Act Decoder", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
