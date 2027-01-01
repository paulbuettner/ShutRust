//! The window.

use eframe::egui;

use crate::Shared;

struct App {
    shared: Shared,
}

pub fn run(shared: Shared, hidden: bool) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_visible(!hidden),
        ..Default::default()
    };
    eframe::run_native("P's Shutdown Timer", options, Box::new(|_cc| Ok(Box::new(App { shared }))))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _ = &self.shared;
        ui.label("todo");
    }
}
