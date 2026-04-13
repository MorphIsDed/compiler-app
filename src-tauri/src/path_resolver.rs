use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const APP_DIR: &str = "compiler-app";
const COMPILER_DIR: &str = "compilers";
const RUNS_DIR: &str = "runs";

static SYSTEM_EXECUTABLE_CACHE: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();
static UNIQUE_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn normalize_language(language: &str) -> Result<String, String> {
    match language.to_lowercase().as_str() {
        "python" => Ok("python".to_string()),
        "cpp" => Ok("cpp".to_string()),
        "java" => Ok("java".to_string()),
        _ => Err(format!("Unsupported language: {language}")),
    }
}

pub fn install_supported(language: &str) -> bool {
    cfg!(target_os = "windows")
        && env::consts::ARCH == "x86_64"
        && matches!(language, "python" | "java" | "cpp")
}

pub fn app_root_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        let base = env::var_os("APPDATA")
            .ok_or_else(|| "APPDATA is not available in this environment.".to_string())?;
        let path = PathBuf::from(base).join(APP_DIR);
        fs::create_dir_all(&path).map_err(|error| {
            format!("Failed to create application data directory {}: {error}", path.display())
        })?;
        return Ok(path);
    }

    #[cfg(not(target_os = "windows"))]
    {
        let base =
            env::var_os("HOME").ok_or_else(|| "HOME is not available in this environment.".to_string())?;
        let path = PathBuf::from(base).join(format!(".{APP_DIR}"));
        fs::create_dir_all(&path).map_err(|error| {
            format!("Failed to create application data directory {}: {error}", path.display())
        })?;
        Ok(path)
    }
}

pub fn compiler_root_dir() -> Result<PathBuf, String> {
    let path = app_root_dir()?.join(COMPILER_DIR);
    fs::create_dir_all(&path).map_err(|error| {
        format!(
            "Failed to create compiler root directory {}: {error}",
            path.display()
        )
    })?;
    Ok(path)
}

pub fn language_dir(language: &str) -> Result<PathBuf, String> {
    Ok(compiler_root_dir()?.join(language))
}

pub fn run_root_dir() -> Result<PathBuf, String> {
    let path = app_root_dir()?.join(RUNS_DIR);
    fs::create_dir_all(&path)
        .map_err(|error| format!("Failed to create run directory {}: {error}", path.display()))?;
    Ok(path)
}

pub fn managed_executable_path(language: &str) -> Option<PathBuf> {
    let dir = language_dir(language).ok()?;

    match language {
        "python" => Some(dir.join(if cfg!(target_os = "windows") {
            "python.exe"
        } else {
            "python"
        })),
        "cpp" => Some(dir.join(if cfg!(target_os = "windows") {
            "bin\\g++.exe"
        } else {
            "bin/g++"
        })),
        "java" => Some(dir.join(if cfg!(target_os = "windows") {
            "bin\\javac.exe"
        } else {
            "bin/javac"
        })),
        _ => None,
    }
}

pub fn managed_java_runtime_path() -> Option<PathBuf> {
    let dir = language_dir("java").ok()?;
    Some(dir.join(if cfg!(target_os = "windows") {
        "bin\\java.exe"
    } else {
        "bin/java"
    }))
}

pub fn system_executable(language: &str) -> Option<PathBuf> {
    let cache = SYSTEM_EXECUTABLE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(locked) = cache.lock() {
        if let Some(cached) = locked.get(language) {
            return cached.clone();
        }
    }

    let candidates: &[&str] = match language {
        "python" => &["python", "python3"],
        "cpp" => &["g++", "clang++"],
        "java" => &["javac"],
        "java-runtime" => &["java"],
        _ => return None,
    };

    let resolved = candidates.iter().find_map(|candidate| find_executable(candidate));

    if let Ok(mut locked) = cache.lock() {
        locked.insert(language.to_string(), resolved.clone());
    }

    resolved
}

pub fn version_args(language: &str) -> &'static [&'static str] {
    match language {
        "python" | "cpp" => &["--version"],
        "java" => &["-version"],
        _ => &["--version"],
    }
}

pub fn get_version(executable: &Path, args: &[&str]) -> Option<String> {
    Command::new(executable)
        .args(args)
        .output()
        .ok()
        .and_then(|output| {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                let text = if stdout.trim().is_empty() { stderr } else { stdout };
                Some(text.lines().next().unwrap_or_default().to_string())
            } else {
                None
            }
        })
}

pub fn unique_suffix() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let sequence = UNIQUE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{sequence}", std::process::id(), millis)
}

fn find_executable(executable: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let output = Command::new("where").arg(executable).output().ok()?;
    #[cfg(not(target_os = "windows"))]
    let output = Command::new("which").arg(executable).output().ok()?;

    if !output.status.success() {
        return None;
    }

    let first_match = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()?
        .trim()
        .to_string();

    Some(PathBuf::from(first_match))
}
