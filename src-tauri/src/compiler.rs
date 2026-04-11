use directories::ProjectDirs;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompilerStatus {
    pub language: String,
    pub installed: bool,
    pub install_pending: bool,
    pub available_in_system: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

const APP_DIR: &str = "compiler-app";
const COMPILER_DIR: &str = "compilers";
const RUN_DIR: &str = "runs";
const INSTALL_MARKER: &str = "installed.txt";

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
    let project_dirs = ProjectDirs::from("com", "compiler-app", "Compiler App")
        .ok_or_else(|| "Unable to determine application data directory".to_string())?;
    Ok(project_dirs.data_dir().to_path_buf())
}

fn compiler_store_dir() -> Result<PathBuf, String> {
    let mut path = get_app_data_dir()?;
    path.push(APP_DIR);
    path.push(COMPILER_DIR);
    fs::create_dir_all(&path).map_err(|e| format!("Failed to create compiler directory: {e}"))?;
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
    let candidates: &[&str] = match language {
        "python" => &["python", "python3"],
        "cpp" => &["g++", "clang++"],
        "java" => &["javac"],
        "java-runtime" => &["java"],
        _ => return None,
    };

    candidates.iter().find_map(|exe| find_executable(exe))
}

fn local_install_marker(language: &str) -> Result<PathBuf, String> {
    Ok(language_data_dir(language)?.join(INSTALL_MARKER))
}

fn has_local_install(language: &str) -> bool {
    local_install_marker(language)
        .map(|marker| marker.exists())
        .unwrap_or(false)
}

#[tauri::command]
pub fn get_compiler_status(language: String) -> Result<CompilerStatus, String> {
    let language = language.to_lowercase();
    let available_in_system = language_executable(&language).is_some();
    let install_pending = has_local_install(&language);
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
        install_pending,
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

    let marker = local_dir.join(INSTALL_MARKER);
    if marker.exists() {
        return Ok(format!(
            "A local setup placeholder already exists at {}. Automatic installation is not implemented yet, so please install the {} toolchain on your system and retry.",
            local_dir.display(),
            language
        ));
    }

    fs::write(&marker, format!("{} compiler managed by app", language))
        .map_err(|e| format!("Failed to register local compiler: {e}"))?;

    Ok(format!(
        "Prepared a local compiler workspace at {}. Automatic installation is not implemented yet, so please install the {} toolchain on your system and retry.",
        local_dir.display(),
        language
    ))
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

    type ExecutionResult = Result<std::process::Output, String>;

    let build_command: ExecutionResult = match language.as_str() {
        "python" => {
            let interpreter = language_executable(&language)
                .ok_or_else(|| "Python is not installed or not available in PATH.".to_string())?;
            Command::new(interpreter)
                .arg(&file_path)
                .output()
                .map_err(|e| format!("Execution failed: {e}"))
        }
        "cpp" => {
            let compiler = language_executable(&language)
                .ok_or_else(|| "No C++ compiler was found. Install g++ or clang++ and try again.".to_string())?;
            let exec_name = if cfg!(target_os = "windows") { "temp.exe" } else { "temp" };
            let compile_output = Command::new(&compiler)
                .arg(&file_path)
                .arg("-o")
                .arg(workspace.join(exec_name))
                .output()
                .map_err(|e| format!("Compilation failed: {e}"))?;
            if !compile_output.status.success() {
                let stderr = String::from_utf8_lossy(&compile_output.stderr);
                return Ok(format!("{}", stderr));
            }
            if cfg!(target_os = "windows") {
                Command::new(workspace.join(exec_name))
                    .current_dir(&workspace)
                    .output()
                    .map_err(|e| format!("Execution failed: {e}"))
            } else {
                let run_cmd = format!("./{}", exec_name);
                Command::new("sh")
                    .args(["-c", &run_cmd])
                    .current_dir(&workspace)
                    .output()
                    .map_err(|e| format!("Execution failed: {e}"))
            }
        }
        "java" => {
            let javac = language_executable(&language)
                .ok_or_else(|| "Java compiler not found. Install JDK and try again.".to_string())?;
            let compile_output = Command::new(&javac)
                .arg(&file_path)
                .current_dir(&workspace)
                .output()
                .map_err(|e| format!("Compilation failed: {e}"))?;
            if !compile_output.status.success() {
                let stderr = String::from_utf8_lossy(&compile_output.stderr);
                return Ok(format!("{}", stderr));
            }
            let java_runtime = language_executable("java-runtime")
                .ok_or_else(|| "Java runtime not found. Install JDK or JRE and try again.".to_string())?;
            Command::new(java_runtime)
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
