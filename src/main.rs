#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cache;
mod cleaner;
mod config;
#[cfg(test)]
mod desktop_fixture;
mod gpu;
mod logging;
mod safety;
mod scanner;
mod shortcuts;
#[cfg(test)]
mod tests;
mod ui;
mod updater;
mod window;

use eframe::egui;

fn main() -> eframe::Result {
    run(
        cache::Catalog::system(),
        config::load(),
        "Shader Cache Cleaner",
    )
}
fn run(
    catalog: cache::Catalog,
    preferences: (config::Settings, bool, Option<String>),
    title: &str,
) -> eframe::Result {
    let icon = egui::IconData {
        rgba: include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1050., 720.])
            .with_min_inner_size([820., 530.])
            .with_icon(icon),
        centered: true,
        #[cfg(test)]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, catalog, preferences)))),
    )
}
