use crate::compiler_manager;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::task;
use wait_timeout::ChildExt;

const EXECUTION_TIMEOUT: Duration = Duration::from_secs(10);
const COMPILATION_TIMEOUT: Duration = Duration::from_secs(20);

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
    let runtime = compiler_manager::resolve_compiler_for_execution("python")?;
    let file_path = workspace.join("temp.py");
    fs::write(&file_path, code).map_err(|error| format!("Failed to write Python source file: {error}"))?;

    let mut command = Command::new(runtime.executable);
    command.arg(&file_path).current_dir(workspace);

    execute_process(
        &mut command,
        EXECUTION_TIMEOUT,
        format!("Python execution timed out after {} seconds.", EXECUTION_TIMEOUT.as_secs()),
    )
    .map(format_output)
}

fn run_cpp(code: &str, workspace: &Path) -> Result<String, String> {
    let compiler = compiler_manager::resolve_compiler_for_execution("cpp")?;
    let source_path = workspace.join("temp.cpp");
    let executable_path = workspace.join(if cfg!(target_os = "windows") { "temp.exe" } else { "temp" });

    fs::write(&source_path, code).map_err(|error| format!("Failed to write C++ source file: {error}"))?;

    let mut compile_command = Command::new(compiler.executable);
    compile_command
        .arg(&source_path)
        .arg("-o")
        .arg(&executable_path)
        .current_dir(workspace);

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

    execute_process(
        &mut run_command,
        EXECUTION_TIMEOUT,
        format!("C++ program timed out after {} seconds.", EXECUTION_TIMEOUT.as_secs()),
    )
    .map(format_output)
}

fn run_java(code: &str, workspace: &Path) -> Result<String, String> {
    let toolchain = compiler_manager::resolve_java_toolchain_for_execution()?;
    let source_path = workspace.join("Main.java");

    fs::write(&source_path, code).map_err(|error| format!("Failed to write Java source file: {error}"))?;

    let mut compile_command = Command::new(toolchain.compiler.executable);
    compile_command.arg(&source_path).current_dir(workspace);

    let compile_output = execute_process(
        &mut compile_command,
        COMPILATION_TIMEOUT,
        format!("Java compilation timed out after {} seconds.", COMPILATION_TIMEOUT.as_secs()),
    )?;

    if !compile_output.status.success() {
        return Ok(format_output(compile_output));
    }

    let mut run_command = Command::new(toolchain.runtime.executable);
    run_command.arg("Main").current_dir(workspace);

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
    let workspace = compiler_manager::run_root_dir()?.join(format!("{language}-{timestamp}"));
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
