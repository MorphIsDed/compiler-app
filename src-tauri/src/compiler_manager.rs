use crate::compiler::CompilerStatus;
use crate::path_resolver;
use futures_util::StreamExt;
use reqwest::{header, Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Seek};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use tokio::task;
use zip::ZipArchive;

const METADATA_FILE: &str = "managed-runtime.json";
const INSTALL_EVENT: &str = "compiler-install-progress";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static ACTIVE_LANGUAGE_OPERATIONS: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();

#[derive(Clone, Copy)]
pub(crate) enum CompilerSource {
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
    pub(crate) source: CompilerSource,
}

#[derive(Clone)]
pub struct JavaToolchain {
    pub compiler: ResolvedCompiler,
    pub runtime: ResolvedCompiler,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallProgressPayload {
    language: String,
    stage: String,
    progress: f32,
    message: String,
    indeterminate: bool,
}

#[derive(Clone)]
struct ManagedPackageSpec {
    language: &'static str,
    distribution: &'static str,
    version: String,
    download_url: String,
    sha256: Option<String>,
    strip_first_component: bool,
}

struct DownloadArtifact {
    final_url: String,
    sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManagedRuntimeMetadata<'a> {
    language: &'a str,
    version: &'a str,
    distribution: &'a str,
    source: &'static str,
    download_url: &'a str,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

pub fn get_compiler_status(language: &str) -> Result<CompilerStatus, String> {
    let language = path_resolver::normalize_language(language)?;
    let managed_path = path_resolver::managed_executable_path(&language);
    let system_path = path_resolver::system_executable(&language);
    let managed_installed = managed_path.as_ref().is_some_and(|path| path.exists());
    let available_in_system = system_path.is_some();
    let install_supported = path_resolver::install_supported(&language);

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
        let args = path_resolver::version_args(&language);
        path_resolver::get_version(executable, args)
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

pub async fn install_compiler(
    app_handle: &AppHandle,
    language: &str,
    reinstall: bool,
) -> Result<String, String> {
    let language = path_resolver::normalize_language(language)?;
    let _operation_guard = acquire_language_operation(&language)?;

    emit_progress(
        app_handle,
        &language,
        "preparing",
        0.0,
        format!("Preparing managed {language} installation..."),
        false,
    );

    let client = match build_http_client() {
        Ok(client) => client,
        Err(error) => {
            emit_progress(
                app_handle,
                &language,
                "failed",
                100.0,
                error.clone(),
                false,
            );
            return Err(error);
        }
    };

    let result = match language.as_str() {
        "python" => install_python(app_handle, &client, reinstall).await,
        "java" => install_java(app_handle, &client, reinstall).await,
        "cpp" => install_cpp(app_handle, &client, reinstall).await,
        _ => Err(format!("Unsupported language: {language}")),
    };

    match &result {
        Ok(message) => emit_progress(
            app_handle,
            &language,
            "completed",
            100.0,
            message.clone(),
            false,
        ),
        Err(message) => emit_progress(
            app_handle,
            &language,
            "failed",
            100.0,
            message.clone(),
            false,
        ),
    }

    result
}

pub fn remove_compiler(language: &str) -> Result<String, String> {
    let language = path_resolver::normalize_language(language)?;
    let _operation_guard = acquire_language_operation(&language)?;
    let target_dir = path_resolver::language_dir(&language)?;

    if !target_dir.exists() {
        return Ok(format!("No managed {language} installation was found."));
    }

    fs::remove_dir_all(&target_dir)
        .map_err(|error| format!("Failed to remove managed {language} compiler: {error}"))?;

    Ok(format!(
        "Removed managed {language} compiler from {}.",
        target_dir.display()
    ))
}

pub fn resolve_compiler_for_execution(language: &str) -> Result<ResolvedCompiler, String> {
    let language = path_resolver::normalize_language(language)?;

    if let Some(path) = path_resolver::managed_executable_path(&language).filter(|path| path.exists()) {
        return Ok(ResolvedCompiler {
            executable: path,
            source: CompilerSource::Managed,
        });
    }

    if let Some(path) = path_resolver::system_executable(&language) {
        return Ok(ResolvedCompiler {
            executable: path,
            source: CompilerSource::System,
        });
    }

    match language.as_str() {
        "python" if path_resolver::install_supported(&language) => Err(
            "Python is not installed yet. Use the Install button to download the managed runtime."
                .to_string(),
        ),
        "java" if path_resolver::install_supported(&language) => Err(
            "Java is not installed yet. Use the Install button to download the managed JDK."
                .to_string(),
        ),
        "cpp" if path_resolver::install_supported(&language) => Err(
            "C++ is not installed yet. Use the Install button to download the managed MinGW toolchain."
                .to_string(),
        ),
        "cpp" => Err(
            "No C++ compiler was found. Managed installation is not available on this platform yet, so install g++ or clang++ on your system."
                .to_string(),
        ),
        "java" => Err(
            "No Java compiler was found. Managed installation is not available on this platform yet, so install a JDK on your system."
                .to_string(),
        ),
        _ => Err(format!("Unsupported language: {language}")),
    }
}

pub fn resolve_java_toolchain_for_execution() -> Result<JavaToolchain, String> {
    let compiler = resolve_compiler_for_execution("java")?;
    let runtime = if matches!(compiler.source, CompilerSource::Managed) {
        path_resolver::managed_java_runtime_path()
            .filter(|path| path.exists())
            .map(|path| ResolvedCompiler {
                executable: path,
                source: CompilerSource::Managed,
            })
    } else {
        path_resolver::system_executable("java-runtime").map(|path| ResolvedCompiler {
            executable: path,
            source: CompilerSource::System,
        })
    };

    let runtime = runtime.ok_or_else(|| {
        "Java runtime not found. Install a full JDK/JRE on your system and try again.".to_string()
    })?;

    Ok(JavaToolchain { compiler, runtime })
}

pub fn run_root_dir() -> Result<PathBuf, String> {
    path_resolver::run_root_dir()
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("compiler-app/0.2")
        .build()
        .map_err(|error| format!("Failed to create HTTP client: {error}"))
}

fn acquire_language_operation(language: &str) -> Result<LanguageOperationGuard, String> {
    let mutex = ACTIVE_LANGUAGE_OPERATIONS.get_or_init(|| Mutex::new(std::collections::HashSet::new()));
    let mut active = mutex
        .lock()
        .map_err(|_| "Compiler operation state is unavailable.".to_string())?;

    if !active.insert(language.to_string()) {
        return Err(format!(
            "A compiler operation for {language} is already in progress. Please wait for it to finish."
        ));
    }

    Ok(LanguageOperationGuard {
        language: language.to_string(),
        mutex,
    })
}

struct LanguageOperationGuard {
    language: String,
    mutex: &'static Mutex<std::collections::HashSet<String>>,
}

impl Drop for LanguageOperationGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.mutex.lock() {
            active.remove(&self.language);
        }
    }
}

fn unique_suffix() -> String {
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{sequence}", path_resolver::unique_suffix())
}

async fn install_python(
    app_handle: &AppHandle,
    client: &Client,
    reinstall: bool,
) -> Result<String, String> {
    if !path_resolver::install_supported("python") {
        return Err(
            "Managed Python installation is currently implemented for Windows x64 only."
                .to_string(),
        );
    }

    let spec = python_package_spec()?;
    install_zip_package(app_handle, client, spec, reinstall).await
}

async fn install_java(
    app_handle: &AppHandle,
    client: &Client,
    reinstall: bool,
) -> Result<String, String> {
    if !path_resolver::install_supported("java") {
        return Err(
            "Managed Java installation is currently implemented for Windows x64 only."
                .to_string(),
        );
    }

    let spec = java_package_spec(client).await?;
    install_zip_package(app_handle, client, spec, reinstall).await
}

async fn install_cpp(
    app_handle: &AppHandle,
    client: &Client,
    reinstall: bool,
) -> Result<String, String> {
    if !path_resolver::install_supported("cpp") {
        return Err(
            "Managed C++ installation is currently implemented for Windows x64 only."
                .to_string(),
        );
    }

    let spec = cpp_package_spec(client).await?;
    install_zip_package(app_handle, client, spec, reinstall).await
}

fn python_package_spec() -> Result<ManagedPackageSpec, String> {
    if !path_resolver::install_supported("python") {
        return Err(
            "Managed Python installation is not configured for this platform yet.".to_string(),
        );
    }

    Ok(ManagedPackageSpec {
        language: "python",
        distribution: "CPython Embeddable",
        version: "3.13.13".to_string(),
        download_url: "https://www.python.org/ftp/python/3.13.13/python-3.13.13-embed-amd64.zip"
            .to_string(),
        sha256: Some(
            "8766a8775746235e23cf5aee5027ab1060bb981d93110577adcf3508aa0cbd55".to_string(),
        ),
        strip_first_component: false,
    })
}

async fn java_package_spec(client: &Client) -> Result<ManagedPackageSpec, String> {
    let download_url = "https://api.adoptium.net/v3/binary/latest/21/ga/windows/x64/jdk/hotspot/normal/eclipse?project=jdk".to_string();
    let final_url = resolve_final_url(client, &download_url).await?;
    let sha256 = fetch_checksum_file(client, &(final_url.clone() + ".sha256.txt")).await?;

    Ok(ManagedPackageSpec {
        language: "java",
        distribution: "Temurin JDK",
        version: "21".to_string(),
        download_url,
        sha256: Some(sha256),
        strip_first_component: true,
    })
}

async fn cpp_package_spec(client: &Client) -> Result<ManagedPackageSpec, String> {
    let release = client
        .get("https://api.github.com/repos/brechtsanders/winlibs_mingw/releases/latest")
        .header(header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|error| format!("Failed to query WinLibs releases: {error}"))?
        .error_for_status()
        .map_err(|error| format!("WinLibs release lookup failed: {error}"))?
        .json::<GithubRelease>()
        .await
        .map_err(|error| format!("Failed to decode WinLibs release metadata: {error}"))?;

    let asset = release
        .assets
        .into_iter()
        .find(|asset| {
            asset.name.ends_with(".zip")
                && asset.name.contains("winlibs-x86_64")
                && asset.name.contains("-ucrt-")
                && !asset.name.ends_with(".zip.sha256")
                && !asset.name.ends_with(".zip.sha512")
        })
        .ok_or_else(|| {
            "Could not find a Windows x64 MinGW package in the latest WinLibs release.".to_string()
        })?;

    let digest = asset.digest.as_deref().and_then(|value| value.strip_prefix("sha256:"));

    Ok(ManagedPackageSpec {
        language: "cpp",
        distribution: "MinGW-w64 (WinLibs)",
        version: release.tag_name,
        download_url: asset.browser_download_url,
        sha256: digest.map(str::to_string),
        strip_first_component: true,
    })
}

async fn install_zip_package(
    app_handle: &AppHandle,
    client: &Client,
    spec: ManagedPackageSpec,
    reinstall: bool,
) -> Result<String, String> {
    let install_dir = path_resolver::language_dir(spec.language)?;
    let executable_path = path_resolver::managed_executable_path(spec.language).ok_or_else(|| {
        format!(
            "Managed executable path is not configured for {}.",
            spec.language
        )
    })?;

    if executable_path.exists() && !reinstall {
        return Ok(format!(
            "Managed {} {} is already installed at {}.",
            spec.distribution,
            spec.version,
            install_dir.display()
        ));
    }

    let root_dir = path_resolver::compiler_root_dir()?;
    let unique = unique_suffix();
    let staging_dir = root_dir.join(format!("{}-staging-{unique}", spec.language));
    let archive_path = root_dir.join(format!("{}-download-{unique}.zip", spec.language));

    emit_progress(
        app_handle,
        spec.language,
        "downloading",
        5.0,
        format!("Downloading {} {}...", spec.distribution, spec.version),
        false,
    );

    let artifact = download_to_file_with_progress(
        app_handle,
        client,
        spec.language,
        &spec.download_url,
        &archive_path,
        5.0,
        72.0,
    )
    .await?;

    if let Some(expected_hash) = spec.sha256.as_deref() {
        emit_progress(
            app_handle,
            spec.language,
            "verifying",
            75.0,
            format!("Verifying {} archive checksum...", spec.distribution),
            false,
        );

        if artifact.sha256 != expected_hash.to_lowercase() {
            let _ = fs::remove_file(&archive_path);
            return Err(format!(
                "Downloaded {} archive failed checksum verification.",
                spec.distribution
            ));
        }
    }

    emit_progress(
        app_handle,
        spec.language,
        "extracting",
        82.0,
        format!("Extracting {}...", spec.distribution),
        false,
    );

    let app_handle_clone = app_handle.clone();
    let install_dir_clone = install_dir.clone();
    let staging_dir_clone = staging_dir.clone();
    let archive_path_clone = archive_path.clone();
    let distribution = spec.distribution.to_string();
    let version = spec.version.clone();
    let download_url = artifact.final_url.clone();
    let language = spec.language.to_string();
    let strip_first_component = spec.strip_first_component;

    let install_result = task::spawn_blocking(move || {
        extract_zip_archive(
            &archive_path_clone,
            &staging_dir_clone,
            strip_first_component,
            |progress| {
                emit_progress(
                    &app_handle_clone,
                    &language,
                    "extracting",
                    82.0 + (progress * 16.0),
                    format!("Extracting {} files...", distribution),
                    false,
                );
            },
        )?;

        postprocess_managed_runtime(&language, &staging_dir_clone)?;

        write_runtime_metadata(
            &staging_dir_clone,
            &ManagedRuntimeMetadata {
                language: &language,
                version: &version,
                distribution: &distribution,
                source: "managed",
                download_url: &download_url,
            },
        )?;

        if install_dir_clone.exists() {
            fs::remove_dir_all(&install_dir_clone)
                .map_err(|error| format!("Failed to replace existing installation: {error}"))?;
        }

        fs::rename(&staging_dir_clone, &install_dir_clone)
            .map_err(|error| format!("Failed to finalize installation: {error}"))?;

        fs::remove_file(&archive_path_clone)
            .map_err(|error| format!("Failed to remove downloaded archive: {error}"))?;

        Ok::<(), String>(())
    })
    .await
    .map_err(|error| format!("Installation task failed: {error}"))?;

    if let Err(error) = &install_result {
        let _ = fs::remove_file(&archive_path);
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(error.clone());
    }

    install_result?;

    let detected_version = path_resolver::get_version(&executable_path, path_resolver::version_args(spec.language))
        .unwrap_or_else(|| spec.version.clone());

    let install_summary = match spec.language {
        "cpp" => format!(
            "Installed managed {} {} at {}. C++ execution will now use g++ from the bundled toolchain.",
            spec.distribution,
            detected_version,
            install_dir.display()
        ),
        "java" => format!(
            "Installed managed {} {} at {}. Java execution will now use the bundled JDK.",
            spec.distribution,
            detected_version,
            install_dir.display()
        ),
        _ => format!(
            "Installed managed {} {} at {}.",
            spec.distribution,
            detected_version,
            install_dir.display()
        ),
    };

    Ok(install_summary)
}

fn postprocess_managed_runtime(language: &str, install_dir: &Path) -> Result<(), String> {
    if language != "python" {
        return Ok(());
    }

    let pth_path = fs::read_dir(install_dir)
        .map_err(|error| format!("Failed to inspect managed Python installation: {error}"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with("._pth"))
        })
        .ok_or_else(|| "Managed Python installation is missing its ._pth file.".to_string())?;

    let contents = fs::read_to_string(&pth_path)
        .map_err(|error| format!("Failed to read {}: {error}", pth_path.display()))?;

    let lib_dir = install_dir.join("Lib");
    let site_packages = lib_dir.join("site-packages");
    fs::create_dir_all(&site_packages).map_err(|error| {
        format!(
            "Failed to prepare Python site-packages directory {}: {error}",
            site_packages.display()
        )
    })?;

    let mut lines = contents.lines().map(str::to_string).collect::<Vec<_>>();
    if !lines.iter().any(|line| line == "Lib") {
        lines.push("Lib".to_string());
    }
    if !lines.iter().any(|line| line == "Lib/site-packages") {
        lines.push("Lib/site-packages".to_string());
    }
    if !lines.iter().any(|line| line.trim() == "import site") {
        lines.push("import site".to_string());
    }
    let updated = format!("{}\n", lines.join("\n"));

    fs::write(&pth_path, updated)
        .map_err(|error| format!("Failed to update {}: {error}", pth_path.display()))
}

async fn download_to_file_with_progress(
    app_handle: &AppHandle,
    client: &Client,
    language: &str,
    url: &str,
    target_path: &Path,
    progress_start: f32,
    progress_end: f32,
) -> Result<DownloadArtifact, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Failed to start download: {error}"))?;

    if response.status() != StatusCode::OK {
        return Err(format!(
            "Download failed with status {}.",
            response.status()
        ));
    }

    let final_url = response.url().to_string();
    let total_bytes = response.content_length();
    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(target_path)
        .await
        .map_err(|error| format!("Failed to create download file {}: {error}", target_path.display()))?;
    let mut hasher = Sha256::new();
    let mut downloaded_bytes = 0u64;

    while let Some(next_chunk) = stream.next().await {
        let chunk = next_chunk.map_err(|error| format!("Failed during download: {error}"))?;
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("Failed to write download chunk: {error}"))?;
        hasher.update(&chunk);
        downloaded_bytes += chunk.len() as u64;

        let (progress, indeterminate) = match total_bytes {
            Some(total) if total > 0 => {
                let ratio = (downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0);
                (
                    progress_start + ((progress_end - progress_start) * ratio),
                    false,
                )
            }
            _ => (progress_start, true),
        };

        emit_progress(
            app_handle,
            language,
            "downloading",
            progress,
            match total_bytes {
                Some(total) if total > 0 => format!(
                    "Downloading... {:.1} MB / {:.1} MB",
                    downloaded_bytes as f32 / 1_048_576.0,
                    total as f32 / 1_048_576.0
                ),
                _ => format!("Downloading... {:.1} MB", downloaded_bytes as f32 / 1_048_576.0),
            },
            indeterminate,
        );
    }

    file.flush()
        .await
        .map_err(|error| format!("Failed to flush downloaded file: {error}"))?;

    Ok(DownloadArtifact {
        final_url,
        sha256: format!("{:x}", hasher.finalize()),
    })
}

async fn resolve_final_url(client: &Client, url: &str) -> Result<String, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Failed to resolve package URL: {error}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Package lookup failed with status {}.",
            response.status()
        ));
    }

    Ok(response.url().to_string())
}

async fn fetch_checksum_file(client: &Client, checksum_url: &str) -> Result<String, String> {
    let text = client
        .get(checksum_url)
        .send()
        .await
        .map_err(|error| format!("Failed to download checksum file: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Checksum download failed: {error}"))?
        .text()
        .await
        .map_err(|error| format!("Failed to read checksum file: {error}"))?;

    text.split_whitespace()
        .next()
        .map(|value| value.to_lowercase())
        .ok_or_else(|| "Checksum file did not contain a hash.".to_string())
}

fn extract_zip_archive<F>(
    archive_path: &Path,
    target_dir: &Path,
    strip_first_component: bool,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(f32),
{
    if target_dir.exists() {
        fs::remove_dir_all(target_dir)
            .map_err(|error| format!("Failed to clear extraction directory: {error}"))?;
    }
    fs::create_dir_all(target_dir)
        .map_err(|error| format!("Failed to create extraction directory: {error}"))?;

    let file = fs::File::open(archive_path)
        .map_err(|error| format!("Failed to open archive {}: {error}", archive_path.display()))?;
    extract_zip_reader(file, target_dir, strip_first_component, &mut on_progress)
}

fn extract_zip_reader<F, R>(
    reader: R,
    target_dir: &Path,
    strip_first_component: bool,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(f32),
    R: Read + Seek,
{
    let mut archive =
        ZipArchive::new(reader).map_err(|error| format!("Failed to open zip archive: {error}"))?;
    let entry_count = archive.len().max(1);

    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|error| format!("Failed to read archive entry: {error}"))?;
        let enclosed_name = file.enclosed_name().ok_or_else(|| {
            format!("Archive contained an unsafe path: {}", file.name())
        })?;

        let relative_path = normalize_archive_path(&enclosed_name, strip_first_component);
        let Some(relative_path) = relative_path else {
            on_progress((index + 1) as f32 / entry_count as f32);
            continue;
        };

        let destination = target_dir.join(relative_path);

        if file.is_dir() {
            fs::create_dir_all(&destination).map_err(|error| {
                format!(
                    "Failed to create extracted directory {}: {error}",
                    destination.display()
                )
            })?;
            on_progress((index + 1) as f32 / entry_count as f32);
            continue;
        }

        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "Failed to create extracted directory {}: {error}",
                    parent.display()
                )
            })?;
        }

        let mut output = fs::File::create(&destination).map_err(|error| {
            format!(
                "Failed to create extracted file {}: {error}",
                destination.display()
            )
        })?;
        std::io::copy(&mut file, &mut output)
            .map_err(|error| format!("Failed to extract {}: {error}", destination.display()))?;

        on_progress((index + 1) as f32 / entry_count as f32);
    }

    Ok(())
}

fn normalize_archive_path(path: &Path, strip_first_component: bool) -> Option<PathBuf> {
    let mut components = path.components();
    if strip_first_component {
        components.next()?;
    }

    let mut normalized = PathBuf::new();
    for component in components {
        match component {
            Component::Normal(segment) => normalized.push(segment),
            Component::CurDir => {}
            _ => return None,
        }
    }

    if normalized.as_os_str().is_empty() {
        None
    } else {
        Some(normalized)
    }
}

fn write_runtime_metadata(
    target_dir: &Path,
    metadata: &ManagedRuntimeMetadata<'_>,
) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(metadata)
        .map_err(|error| format!("Failed to serialize metadata: {error}"))?;
    fs::write(target_dir.join(METADATA_FILE), bytes)
        .map_err(|error| format!("Failed to write metadata file: {error}"))
}

fn emit_progress(
    app_handle: &AppHandle,
    language: &str,
    stage: &str,
    progress: f32,
    message: String,
    indeterminate: bool,
) {
    let _ = app_handle.emit(
        INSTALL_EVENT,
        InstallProgressPayload {
            language: language.to_string(),
            stage: stage.to_string(),
            progress,
            message,
            indeterminate,
        },
    );
}
