pub mod hotkey;
pub mod paste;
pub mod ui;

use std::path::Path;
use std::process::Command;

pub fn open_accessibility_settings() {
    hotkey::is_accessibility_trusted(true);
    let _ = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

pub fn open_folder(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    let _ = Command::new("open").arg(path).spawn();
}
