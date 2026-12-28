pub mod hotkey;
pub mod paste;
pub mod ui;

use std::path::Path;
use std::process::Command;

pub fn open_accessibility_settings() {}

pub fn open_folder(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    let _ = Command::new("explorer").arg(path).spawn();
}
