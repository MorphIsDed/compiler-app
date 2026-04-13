use crate::compiler_manager;
use crate::execution_engine;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompilerStatus {
    pub language: String,
    pub installed: bool,
    pub managed_installed: bool,
    pub available_in_system: bool,
    pub install_supported: bool,
    pub active_source: String,
    pub path: Option<String>,
    pub version: Option<String>,
}

#[tauri::command]
pub fn get_compiler_status(language: String) -> Result<CompilerStatus, String> {
    compiler_manager::get_compiler_status(&language)
}

#[tauri::command]
pub async fn install_compiler(
    app_handle: tauri::AppHandle,
    language: String,
    reinstall: Option<bool>,
) -> Result<String, String> {
    compiler_manager::install_compiler(&app_handle, &language, reinstall.unwrap_or(false)).await
}

#[tauri::command]
pub fn remove_compiler(language: String) -> Result<String, String> {
    compiler_manager::remove_compiler(&language)
}

#[tauri::command]
pub async fn run_code(language: String, code: String) -> Result<String, String> {
    execution_engine::run_code(language, code).await
}
