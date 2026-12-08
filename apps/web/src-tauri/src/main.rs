//! Desktop entry point. Android loads the library and calls `run` itself.

// No console window next to the app's in a Windows release build.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    web_tauri::run();
}
