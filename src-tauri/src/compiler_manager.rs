use crate::compiler::CompilerStatus;
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use tokio::task;
use zip::ZipArchive;

const APP_DIR: &str = "compiler-app";
const COMPILER_DIR: &str = "compilers";
const PYTHON_METADATA_FILE: &str = "managed-python.json";

#[derive(Clone, Copy)]
enum CompilerSource {
    Managed,
    System,
}

impl CompilerSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::System => "system",
        }
    }
}

#[derive(Clone)]
pub struct ResolvedCompiler {
    pub executable: PathBuf,
    source: CompilerSource,
}

#[derive(Clone)]
pub struct JavaToolchain {
    pub compiler: ResolvedCompiler,
    pub runtime: ResolvedCompiler,
}

struct PythonBundleSpec {
    version: &'static str,
    url: &'static str,
    sha256: &'static str,
}

pub fn get_compiler_status(language: &str) -> Result<CompilerStatus, String> {
    let language = normalize_language(language)?;
    let managed_path = managed_executable_path(&language);
    let system_path = system_executable(&language);
    let managed_installed = managed_path.as_ref().is_some_and(|path| path.exists());
    let available_in_system = system_path.is_some();
    let install_supported = install_supported(&language);

    let active = if managed_installed {
        managed_path
            .as_ref()
            .map(|path| (CompilerSource::Managed, path.clone()))
    } else {
        system_path
            .as_ref()
            .map(|path| (CompilerSource::System, path.clone()))
    };

    let version = active.as_ref().and_then(|(_, executable)| {
        let args = version_args(&language);
        get_version(executable, args)
    });

    Ok(CompilerStatus {
        language,
        installed: managed_installed || available_in_system,
        managed_installed,
        available_in_system,
        install_supported,
        active_source: active
            .as_ref()
            .map(|(source, _)| source.as_str().to_string())
            .unwrap_or_else(|| "unavailable".to_string()),
        path: active.map(|(_, path)| path.to_string_lossy().to_string()),
        version,
    })
}

pub async fn install_compiler(language: &str, reinstall: bool) -> Result<String, String> {
    let language = normalize_language(language)?;

    match language.as_str() {
        "python" => install_python(reinstall).await,
        "cpp" | "java" => Err(format!(
            "Managed installation for {language} is not implemented yet. System-installed toolchains will still be used when available."
        )),
        _ => Err(format!("Unsupported language: {language}")),
    }
}

pub fn remove_compiler(language: &str) -> Result<String, String> {
    let language = normalize_language(language)?;
    let target_dir = language_dir(&language)?;

    if !target_dir.exists() {
        return Ok(format!("No managed {language} installation was found."));
    }

    fs::remove_dir_all(&target_dir)
        .map_err(|error| format!("Failed to remove managed {language} compiler: {error}"))?;

    Ok(format!("Removed managed {language} compiler from {}.", target_dir.display()))
}

pub fn resolve_compiler_for_execution(language: &str) -> Result<ResolvedCompiler, String> {
    let language = normalize_language(language)?;

    if let Some(path) = managed_executable_path(&language).filter(|path| path.exists()) {
        return Ok(ResolvedCompiler {
            executable: path,
            source: CompilerSource::Managed,
        });
    }

    if let Some(path) = system_executable(&language) {
        return Ok(ResolvedCompiler {
            executable: path,
            source: CompilerSource::System,
        });
    }

    match language.as_str() {
        "python" if install_supported(&language) => Err(
            "Python is not installed yet. Use the Install button to download the managed runtime."
                .to_string(),
        ),
        "cpp" => Err(
            "No C++ compiler was found. Managed installation is not available yet, so install g++ or clang++ on your system."
                .to_string(),
        ),
        "java" => Err(
            "No Java compiler was found. Managed installation is not available yet, so install a JDK on your system."
                .to_string(),
        ),
        _ => Err(format!("Unsupported language: {language}")),
    }
}

pub fn resolve_java_toolchain_for_execution() -> Result<JavaToolchain, String> {
    let compiler = resolve_compiler_for_execution("java")?;
    let runtime = if matches!(compiler.source, CompilerSource::Managed) {
        managed_java_runtime_path()
            .filter(|path| path.exists())
            .map(|path| ResolvedCompiler {
                executable: path,
                source: CompilerSource::Managed,
            })
    } else {
        system_executable("java-runtime").map(|path| ResolvedCompiler {
            executable: path,
            source: CompilerSource::System,
        })
    };

    let runtime = runtime.ok_or_else(|| {
        "Java runtime not found. Install a full JDK/JRE on your system and try again.".to_string()
    })?;

    Ok(JavaToolchain { compiler, runtime })
}

fn normalize_language(language: &str) -> Result<String, String> {
    match language.to_lowercase().as_str() {
        "python" => Ok("python".to_string()),
        "cpp" => Ok("cpp".to_string()),
        "java" => Ok("java".to_string()),
        _ => Err(format!("Unsupported language: {language}")),
    }
}

fn install_supported(language: &str) -> bool {
    language == "python" && cfg!(target_os = "windows")
}

fn app_root_dir() -> Result<PathBuf, String> {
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

pub fn run_root_dir() -> Result<PathBuf, String> {
    let path = app_root_dir()?.join("runs");
    fs::create_dir_all(&path)
        .map_err(|error| format!("Failed to create run directory {}: {error}", path.display()))?;
    Ok(path)
}

fn compiler_root_dir() -> Result<PathBuf, String> {
    let path = app_root_dir()?.join(COMPILER_DIR);
    fs::create_dir_all(&path).map_err(|error| {
        format!(
            "Failed to create compiler root directory {}: {error}",
            path.display()
        )
    })?;
    Ok(path)
}

fn language_dir(language: &str) -> Result<PathBuf, String> {
    Ok(compiler_root_dir()?.join(language))
}

fn version_args(language: &str) -> &'static [&'static str] {
    match language {
        "python" | "cpp" => &["--version"],
        "java" => &["-version"],
        _ => &["--version"],
    }
}

fn get_version(executable: &Path, args: &[&str]) -> Option<String> {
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

fn managed_executable_path(language: &str) -> Option<PathBuf> {
    let dir = language_dir(language).ok()?;

    match language {
        "python" => Some(dir.join(if cfg!(target_os = "windows") {
            "python.exe"
        } else {
            "python"
        })),
        "cpp" => None,
        "java" => Some(dir.join(if cfg!(target_os = "windows") {
            "bin\\javac.exe"
        } else {
            "bin/javac"
        })),
        _ => None,
    }
}

fn managed_java_runtime_path() -> Option<PathBuf> {
    let dir = language_dir("java").ok()?;
    Some(dir.join(if cfg!(target_os = "windows") {
        "bin\\java.exe"
    } else {
        "bin/java"
    }))
}

fn system_executable(language: &str) -> Option<PathBuf> {
    let candidates: &[&str] = match language {
        "python" => &["python", "python3"],
        "cpp" => &["g++", "clang++"],
        "java" => &["javac"],
        "java-runtime" => &["java"],
        _ => return None,
    };

    candidates.iter().find_map(|candidate| find_executable(candidate))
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

async fn install_python(reinstall: bool) -> Result<String, String> {
    if !cfg!(target_os = "windows") {
        return Err(
            "Managed Python installation is currently implemented for Windows only. System Python will still be used when available."
                .to_string(),
        );
    }

    let spec = python_bundle_for_current_target()?;
    let install_dir = language_dir("python")?;
    let staging_dir = compiler_root_dir()?.join("python-staging");

    if install_dir.join("python.exe").exists() && !reinstall {
        return Ok(format!(
            "Managed Python {} is already installed at {}.",
            spec.version,
            install_dir.display()
        ));
    }

    if staging_dir.exists() {
        fs::remove_dir_all(&staging_dir)
            .map_err(|error| format!("Failed to clear Python staging directory: {error}"))?;
    }

    let response = reqwest::get(spec.url)
        .await
        .map_err(|error| format!("Failed to download Python bundle: {error}"))?;

    if response.status() != StatusCode::OK {
        return Err(format!(
            "Python download failed with status {}.",
            response.status()
        ));
    }

    let archive_bytes = response
        .bytes()
        .await
        .map_err(|error| format!("Failed to read downloaded Python bundle: {error}"))?
        .to_vec();

    let install_dir_clone = install_dir.clone();
    let staging_dir_clone = staging_dir.clone();
    let version = spec.version.to_string();
    let url = spec.url.to_string();
    let sha256 = spec.sha256.to_string();

    task::spawn_blocking(move || {
        verify_sha256(&archive_bytes, &sha256)?;
        extract_embedded_python(&archive_bytes, &staging_dir_clone)?;
        write_python_metadata(&staging_dir_clone, &version, &url)?;

        if install_dir_clone.exists() {
            fs::remove_dir_all(&install_dir_clone)
                .map_err(|error| format!("Failed to replace existing Python installation: {error}"))?;
        }

        fs::rename(&staging_dir_clone, &install_dir_clone)
            .map_err(|error| format!("Failed to finalize Python installation: {error}"))?;

        Ok::<(), String>(())
    })
    .await
    .map_err(|error| format!("Python installation task failed: {error}"))??;

    Ok(format!(
        "Installed managed Python {} at {}.",
        spec.version,
        install_dir.display()
    ))
}

fn python_bundle_for_current_target() -> Result<PythonBundleSpec, String> {
    #[cfg(target_os = "windows")]
    {
        match env::consts::ARCH {
            "x86_64" => Ok(PythonBundleSpec {
                version: "3.13.13",
                url: "https://www.python.org/ftp/python/3.13.13/python-3.13.13-embed-amd64.zip",
                sha256: "8766a8775746235e23cf5aee5027ab1060bb981d93110577adcf3508aa0cbd55",
            }),
            _ => Err(format!(
                "Managed Python installation is not configured for architecture {} yet.",
                env::consts::ARCH
            )),
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("Managed Python installation is currently only available on Windows.".to_string())
    }
}

fn verify_sha256(bytes: &[u8], expected_hash: &str) -> Result<(), String> {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual_hash = format!("{:x}", hasher.finalize());

    if actual_hash != expected_hash.to_lowercase() {
        return Err(format!(
            "Downloaded Python archive failed checksum verification. Expected {expected_hash}, got {actual_hash}."
        ));
    }

    Ok(())
}

fn extract_embedded_python(bytes: &[u8], target_dir: &Path) -> Result<(), String> {
    if target_dir.exists() {
        fs::remove_dir_all(target_dir)
            .map_err(|error| format!("Failed to clear Python staging directory: {error}"))?;
    }

    fs::create_dir_all(target_dir)
        .map_err(|error| format!("Failed to create Python staging directory: {error}"))?;

    let reader = Cursor::new(bytes);
    let mut archive =
        ZipArchive::new(reader).map_err(|error| format!("Failed to open Python archive: {error}"))?;

    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|error| format!("Failed to read Python archive entry: {error}"))?;

        let enclosed_name = file.enclosed_name().ok_or_else(|| {
            format!("Python archive contained an unsafe path: {}", file.name())
        })?;
        let destination = target_dir.join(enclosed_name);

        if file.name().ends_with('/') {
            fs::create_dir_all(&destination).map_err(|error| {
                format!(
                    "Failed to create extracted directory {}: {error}",
                    destination.display()
                )
            })?;
            continue;
        }

        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "Failed to create extracted file directory {}: {error}",
                    parent.display()
                )
            })?;
        }

        let mut out_file = fs::File::create(&destination).map_err(|error| {
            format!(
                "Failed to create extracted file {}: {error}",
                destination.display()
            )
        })?;

        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer)
            .map_err(|error| format!("Failed to read archive contents: {error}"))?;
        out_file
            .write_all(&buffer)
            .map_err(|error| format!("Failed to write extracted file: {error}"))?;
    }

    let pth_file = target_dir.join("python313._pth");
    if pth_file.exists() {
        let contents = fs::read_to_string(&pth_file)
            .map_err(|error| format!("Failed to read {}: {error}", pth_file.display()))?;
        if !contents.contains("import site") {
            let mut normalized = contents
                .lines()
                .filter(|line| !line.trim_start().starts_with('#'))
                .map(str::to_string)
                .collect::<Vec<_>>();
            normalized.push("import site".to_string());
            fs::write(&pth_file, format!("{}\n", normalized.join("\n"))).map_err(|error| {
                format!("Failed to update embedded Python path file {}: {error}", pth_file.display())
            })?;
        }
    }

    let python_exe = target_dir.join("python.exe");
    if !python_exe.exists() {
        return Err("Managed Python archive extracted successfully, but python.exe was not found.".to_string());
    }

    Ok(())
}

fn write_python_metadata(target_dir: &Path, version: &str, url: &str) -> Result<(), String> {
    let metadata = serde_json::json!({
        "language": "python",
        "version": version,
        "source": "managed",
        "downloadUrl": url,
    });

    fs::write(
        target_dir.join(PYTHON_METADATA_FILE),
        serde_json::to_vec_pretty(&metadata)
            .map_err(|error| format!("Failed to serialize Python metadata: {error}"))?,
    )
    .map_err(|error| format!("Failed to write Python metadata: {error}"))
}
