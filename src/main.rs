//! Airfetch: cross-platform video & audio downloader (a yt-dlp front end).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod core;
mod ui;

use core::manager::{Core, Paths};

fn main() -> eframe::Result {
    if cfg!(target_os = "macos") {
        // Drop decrypted-cookie temp files a crash may have left behind.
        core::cookies::cleanup_orphaned_cookie_files();
    }
    let shared = Core::new(Paths::system());

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Airfetch")
        .with_app_id(core::platform::BUNDLE_ID)
        .with_inner_size([1000.0, 680.0])
        .with_min_inner_size([820.0, 520.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../build/icon.png")) {
        viewport = viewport.with_icon(icon);
    }
    if cfg!(target_os = "macos") {
        // Hidden title bar with the traffic lights over the toolbar.
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false)
            .with_transparent(std::env::var_os("AIRFETCH_NO_BLUR").is_none());
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Airfetch", options, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, shared)))))
}
