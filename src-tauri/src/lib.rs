mod commands;
mod core;
mod error;

use std::sync::Mutex;

use core::CoreManager;

pub fn run() {
    tauri::Builder::default()
        .manage(Mutex::new(CoreManager::default()))
        .invoke_handler(tauri::generate_handler![
            commands::get_core_status,
            commands::simulate_core_transition
        ])
        .run(tauri::generate_context!())
        .expect("failed to run ClashZ");
}
