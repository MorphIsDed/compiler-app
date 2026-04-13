use crate::compiler_manager;
use crate::compiler_manager::CompilerSource;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::task;
use wait_timeout::ChildExt;

const EXECUTION_TIMEOUT: Duration = Duration::from_secs(10);
const COMPILATION_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_SOURCE_BYTES: usize = 256 * 1024;
static RUN_COUNTER: AtomicU64 = AtomicU64::new(0);

pub async fn run_code(language: String, code: String) -> Result<String, String> {
    task::spawn_blocking(move || run_code_blocking(&language, &code))
        .await
        .map_err(|error| format!("Execution task failed: {error}"))?
}

fn run_code_blocking(language: &str, code: &str) -> Result<String, String> {
    let workspace = create_run_workspace(language)?;
    let result = execute_in_workspace(language, code, &workspace);
    let cleanup = fs::remove_dir_all(&workspace);

    if let Err(error) = cleanup {
        eprintln!("Failed to remove workspace {}: {error}", workspace.display());
    }

    result
}

fn execute_in_workspace(language: &str, code: &str, workspace: &Path) -> Result<String, String> {
    match language {
        "python" => run_python(code, workspace),
        "cpp" => run_cpp(code, workspace),
        "java" => run_java(code, workspace),
        _ => Err(format!("Unsupported language: {language}")),
    }
}

fn run_python(code: &str, workspace: &Path) -> Result<String, String> {
    validate_source_size(code)?;
    let runtime = compiler_manager::resolve_compiler_for_execution("python")?;
    let file_path = workspace.join("temp.py");
    fs::write(&file_path, code).map_err(|error| format!("Failed to write Python source file: {error}"))?;

    let mut command = Command::new(&runtime.executable);
    command.arg(&file_path).current_dir(workspace);
    configure_runtime_environment(&mut command, &runtime);

    execute_process(
        &mut command,
        EXECUTION_TIMEOUT,
        format!("Python execution timed out after {} seconds.", EXECUTION_TIMEOUT.as_secs()),
    )
    .map(format_output)
}

fn run_cpp(code: &str, workspace: &Path) -> Result<String, String> {
    validate_source_size(code)?;
    let compiler = compiler_manager::resolve_compiler_for_execution("cpp")?;
    let source_path = workspace.join("temp.cpp");
    let executable_path = workspace.join(if cfg!(target_os = "windows") { "temp.exe" } else { "temp" });

    fs::write(&source_path, code).map_err(|error| format!("Failed to write C++ source file: {error}"))?;

    let mut compile_command = Command::new(&compiler.executable);
    compile_command
        .arg(&source_path)
        .arg("-o")
        .arg(&executable_path)
        .current_dir(workspace);
    configure_runtime_environment(&mut compile_command, &compiler);

    let compile_output = execute_process(
        &mut compile_command,
        COMPILATION_TIMEOUT,
        format!("C++ compilation timed out after {} seconds.", COMPILATION_TIMEOUT.as_secs()),
    )?;

    if !compile_output.status.success() {
        return Ok(format_output(compile_output));
    }

    let mut run_command = Command::new(&executable_path);
    run_command.current_dir(workspace);
    configure_runtime_environment(&mut run_command, &compiler);

    execute_process(
        &mut run_command,
        EXECUTION_TIMEOUT,
        format!("C++ program timed out after {} seconds.", EXECUTION_TIMEOUT.as_secs()),
    )
    .map(format_output)
}

fn run_java(code: &str, workspace: &Path) -> Result<String, String> {
    validate_source_size(code)?;
    let toolchain = compiler_manager::resolve_java_toolchain_for_execution()?;
    let source_path = workspace.join("Main.java");

    fs::write(&source_path, code).map_err(|error| format!("Failed to write Java source file: {error}"))?;

    let mut compile_command = Command::new(&toolchain.compiler.executable);
    compile_command.arg(&source_path).current_dir(workspace);
    configure_runtime_environment(&mut compile_command, &toolchain.compiler);

    let compile_output = execute_process(
        &mut compile_command,
        COMPILATION_TIMEOUT,
        format!("Java compilation timed out after {} seconds.", COMPILATION_TIMEOUT.as_secs()),
    )?;

    if !compile_output.status.success() {
        return Ok(format_output(compile_output));
    }

    let mut run_command = Command::new(&toolchain.runtime.executable);
    run_command.arg("Main").current_dir(workspace);
    configure_runtime_environment(&mut run_command, &toolchain.runtime);

    execute_process(
        &mut run_command,
        EXECUTION_TIMEOUT,
        format!("Java execution timed out after {} seconds.", EXECUTION_TIMEOUT.as_secs()),
    )
    .map(format_output)
}

fn create_run_workspace(language: &str) -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("Failed to generate run workspace timestamp: {error}"))?
        .as_millis();
    let sequence = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let workspace = compiler_manager::run_root_dir()?.join(format!(
        "{language}-{}-{timestamp}-{sequence}",
        std::process::id()
    ));
    fs::create_dir_all(&workspace)
        .map_err(|error| format!("Failed to create run workspace {}: {error}", workspace.display()))?;
    Ok(workspace)
}

fn execute_process(
    command: &mut Command,
    timeout: Duration,
    timeout_message: String,
) -> Result<Output, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Failed to start process: {error}"))?;

    let status = child
        .wait_timeout(timeout)
        .map_err(|error| format!("Failed while waiting for process: {error}"))?;

    match status {
        Some(_) => child
            .wait_with_output()
            .map_err(|error| format!("Failed to collect process output: {error}")),
        None => {
            child
                .kill()
                .map_err(|error| format!("Failed to terminate timed out process: {error}"))?;
            let _ = child.wait();
            Err(timeout_message)
        }
    }
}

fn validate_source_size(code: &str) -> Result<(), String> {
    if code.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "Source is too large to run in the desktop executor. Limit is {} KB.",
            MAX_SOURCE_BYTES / 1024
        ));
    }

    Ok(())
}

fn format_output(output: Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    match (stdout.is_empty(), stderr.is_empty()) {
        (false, false) => format!("{stdout}\n{stderr}"),
        (false, true) => stdout,
        (true, false) => stderr,
        (true, true) => output
            .status
            .code()
            .map(|code| format!("Process exited with code {code}."))
            .unwrap_or_else(|| "Process finished without output.".to_string()),
    }
}

fn configure_runtime_environment(command: &mut Command, runtime: &compiler_manager::ResolvedCompiler) {
    if !matches!(runtime.source, CompilerSource::Managed) {
        return;
    }

    let Some(bin_dir) = runtime.executable.parent() else {
        return;
    };

    prepend_path(command, bin_dir);

    if runtime
        .executable
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| matches!(name, "java.exe" | "javac.exe"))
    {
        if let Some(java_home) = bin_dir.parent() {
            command.env("JAVA_HOME", java_home);
        }
    }
}

fn prepend_path(command: &mut Command, directory: &Path) {
    let key = if cfg!(target_os = "windows") { "Path" } else { "PATH" };
    let separator = if cfg!(target_os = "windows") { ";" } else { ":" };
    let current = env::var_os(key).unwrap_or_default();
    let mut combined = directory.as_os_str().to_os_string();

    if !current.is_empty() {
        combined.push(separator);
        combined.push(current);
    }

    command.env(key, combined);
}
