use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tauri::api::path::app_data_dir;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompilerStatus {
    pub language: String,
    pub installed: bool,
    pub available_in_system: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

const APP_DIR: &str = "compiler-app";
const COMPILER_DIR: &str = "compilers";
const RUN_DIR: &str = "runs";

fn find_executable(executable: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let result = Command::new("where").arg(executable).output();
    #[cfg(not(target_os = "windows"))]
    let result = Command::new("which").arg(executable).output();

    result.ok().and_then(|output| {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout).lines().next()?.trim().to_string();
            Some(PathBuf::from(path))
        } else {
            None
        }
    })
}

fn get_version(executable: &Path, args: &[&str]) -> Option<String> {
    Command::new(executable)
        .args(args)
        .output()
        .ok()
        .and_then(|output| {
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                let err = String::from_utf8_lossy(&output.stderr);
                let text = if raw.trim().is_empty() { err } else { raw };
                Some(text.lines().next().unwrap_or_default().to_string())
            } else {
                None
            }
        })
}

fn get_app_data_dir() -> Result<PathBuf, String> {
    app_data_dir().ok_or_else(|| "Unable to determine app data directory".to_string())
}

fn compiler_store_dir() -> Result<PathBuf, String> {
    let mut path = get_app_data_dir()?;
    path.push(APP_DIR);
    path.push(COMPILER_DIR);
    Ok(path)
}

fn run_workspace_dir() -> Result<PathBuf, String> {
    let mut dir = get_app_data_dir()?;
    dir.push(APP_DIR);
    dir.push(RUN_DIR);
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create run directory: {e}"))?;
    Ok(dir)
}

fn language_data_dir(language: &str) -> Result<PathBuf, String> {
    let mut dir = compiler_store_dir()?;
    dir.push(language);
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create compiler data directory: {e}"))?;
    Ok(dir)
}

fn language_executable(language: &str) -> Option<PathBuf> {
    let candidates = match language {
        "python" => ["python", "python3"],
        "cpp" => ["g++", "clang++"],
        "java" => ["javac"],
        _ => return None,
    };

    candidates.iter().find_map(|exe| find_executable(exe)).map(|path| path)
}

#[tauri::command]
pub fn get_compiler_status(language: String) -> Result<CompilerStatus, String> {
    let language = language.to_lowercase();
    let available_in_system = language_executable(&language).is_some();
    let local_dir = language_data_dir(&language).ok();
    let local_path = local_dir.and_then(|dir| {
        let path = match language.as_str() {
            "python" => dir.join(if cfg!(target_os = "windows") { "python.exe" } else { "python" }),
            "cpp" => dir.join(if cfg!(target_os = "windows") { "g++.exe" } else { "g++" }),
            "java" => dir.join(if cfg!(target_os = "windows") { "javac.exe" } else { "javac" }),
            _ => return None,
        };
        if path.exists() { Some(path) } else { None }
    });

    let installed = available_in_system || local_path.is_some();
    let path = local_path
        .or_else(|| language_executable(&language))
        .map(|path| path.to_string_lossy().to_string());

    let version = path.as_ref().and_then(|p| {
        let path = Path::new(p);
        let args = match language.as_str() {
            "python" => ["--version"],
            "cpp" => ["--version"],
            "java" => ["-version"],
            _ => ["--version"],
        };
        get_version(path, &args)
    });

    Ok(CompilerStatus {
        language,
        installed,
        available_in_system,
        path,
        version,
    })
}

#[tauri::command]
pub fn install_compiler(language: String) -> Result<String, String> {
    let language = language.to_lowercase();
    let available_in_system = language_executable(&language).is_some();

    let local_dir = language_data_dir(&language)?;

    if available_in_system {
        return Ok(format!("{} compiler already available on this machine.", language));
    }

    let marker = local_dir.join("installed.txt");
    fs::write(&marker, format!("{} compiler managed by app", language))
        .map_err(|e| format!("Failed to register local compiler: {e}"))?;

    Ok(format!("Compiler directory prepared at {}. Download/install flow is pending.", local_dir.display()))
}

#[tauri::command]
pub fn run_code(language: String, code: String) -> Result<String, String> {
    let language = language.to_lowercase();
    let workspace = run_workspace_dir()?;
    let file_name = match language.as_str() {
        "python" => "temp.py",
        "cpp" => "temp.cpp",
        "java" => "Main.java",
        _ => return Err(format!("Unsupported language: {language}")),
    };

    let file_path = workspace.join(file_name);
    fs::write(&file_path, code)
        .map_err(|e| format!("Failed to write source file: {e}"))?;

    let build_command = match language.as_str() {
        "python" => Command::new(language_executable(&language).unwrap_or_else(|| PathBuf::from("python"))).arg(&file_path).output(),
        "cpp" => {
            let compiler = language_executable(&language).unwrap_or_else(|| PathBuf::from("g++"));
            let exec_name = if cfg!(target_os = "windows") { "temp.exe" } else { "temp" };
            let compile = Command::new(&compiler)
                .arg(&file_path)
                .arg("-o")
                .arg(workspace.join(exec_name))
                .output();
            let compile_output = compile.map_err(|e| format!("Compilation failed: {e}"))?;
            if !compile_output.status.success() {
                let stderr = String::from_utf8_lossy(&compile_output.stderr);
                return Ok(format!("{}", stderr));
            }
            if cfg!(target_os = "windows") {
                Command::new(workspace.join(exec_name)).current_dir(&workspace).output()
            } else {
                let run_cmd = format!("./{}", exec_name);
                Command::new("sh")
                    .args(["-c", &run_cmd])
                    .current_dir(&workspace)
                    .output()
            }
            .map_err(|e| format!("Execution failed: {e}"))
        }
        "java" => {
            let javac = language_executable(&language).unwrap_or_else(|| PathBuf::from("javac"));
            let compile = Command::new(&javac)
                .arg(&file_path)
                .current_dir(&workspace)
                .output();
            let compile_output = compile.map_err(|e| format!("Compilation failed: {e}"))?;
            if !compile_output.status.success() {
                let stderr = String::from_utf8_lossy(&compile_output.stderr);
                return Ok(format!("{}", stderr));
            }
            Command::new(language_executable("java").unwrap_or_else(|| PathBuf::from("java")))
                .arg("Main")
                .current_dir(&workspace)
                .output()
                .map_err(|e| format!("Execution failed: {e}"))
        }
        _ => return Err(format!("Unsupported language: {language}")),
    };

    let output = build_command.map_err(|e| format!("Execution failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(format!("{}{}{}", stdout, if stderr.is_empty() { "" } else { "\n" }, stderr))
}
