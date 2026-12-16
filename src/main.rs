mod adb;
mod apkmeta;
mod app;
mod flash;
mod i18n;
mod odin;
mod phoneinfo;
mod theme;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Multi Tool")
            .with_app_id("android-multitool")
            .with_inner_size([1220.0, 840.0])
            .with_min_inner_size([1000.0, 680.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "Multi Tool",
        options,
        Box::new(|cc| Ok(Box::new(app::MultiToolApp::new(cc)))),
    )
}
