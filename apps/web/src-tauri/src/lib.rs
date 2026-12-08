//! The web app in a native window: the desktop binary and the Android library
//! both start it through [`run`].

/// Opens the app's window on the built site and runs until it closes.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    if let Err(err) = builder.run(tauri::generate_context!()) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
