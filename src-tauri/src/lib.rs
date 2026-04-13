mod compiler;
mod compiler_manager;
mod execution_engine;
mod path_resolver;

use compiler::{get_compiler_status, install_compiler, remove_compiler, run_code};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            get_compiler_status,
            install_compiler,
            remove_compiler,
            run_code,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
