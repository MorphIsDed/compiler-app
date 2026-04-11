mod compiler;

use compiler::{get_compiler_status, install_compiler, run_code};


fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_compiler_status,
            install_compiler,
            run_code,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri");
}