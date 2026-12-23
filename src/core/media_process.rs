use crate::core::host::{read_line, AppHandle};
use shared_child::SharedChild;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
};

/// Running processes, killed when the app quits: they are separate processes, so they would keep
/// running otherwise (closing the main window already kills them). Weak, so finished processes are
/// not kept alive.
static RUNNING_PROCESSES: Mutex<Vec<Weak<SharedChild>>> = Mutex::new(Vec::new());

pub(super) fn register_running_process(process: &Arc<SharedChild>) {
    if let Ok(mut processes) = RUNNING_PROCESSES.lock() {
        processes.retain(|process| process.strong_count() > 0);
        processes.push(Arc::downgrade(process));
    }
}

/// Kills every process still running (e.g. compressions), when the app quits
pub fn kill_running_processes() {
    if let Ok(mut processes) = RUNNING_PROCESSES.lock() {
        for process in processes.drain(..).filter_map(|process| process.upgrade()) {
            process.kill().ok();
        }
    }
}

/// Lines of a process's error output kept, logged if it fails (ffmpeg prints why it failed last)
const ERROR_OUTPUT_LINES: usize = 40;

/// The last lines of a process's error output
type ErrorOutputTail = Arc<Mutex<VecDeque<String>>>;

fn keep_error_output_line(tail: &ErrorOutputTail, line: &str) {
    if let Ok(mut lines) = tail.lock() {
        if lines.len() == ERROR_OUTPUT_LINES {
            lines.pop_front();
        }
        lines.push_back(line.trim_end().to_string());
    }
}

/// The command a process runs, for the log: its program's name & arguments
fn describe_command(command: &Command) -> String {
    let program = std::path::Path::new(command.get_program())
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let args = command
        .get_args()
        .map(|arg| arg.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(" ");
    format!("{} {}", program, args)
}

/// Logs a process that failed, with its command & the end of its error output (once read)
async fn log_failed_process(
    command: &str,
    exit_code: Option<u8>,
    tail: &ErrorOutputTail,
    reader: Option<tokio::task::JoinHandle<()>>,
) {
    if let Some(reader) = reader {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), reader).await;
    }
    let output = tail
        .lock()
        .map(|lines| lines.iter().cloned().collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    log::warn!(
        "[media_process] Failed{}: {}\n{}",
        exit_code
            .map(|code| format!(" (exit code {})", code))
            .unwrap_or_default(),
        command,
        output
    );
}

pub type CancelCallback = Arc<dyn Fn() + Send + Sync>;

pub type StdoutCallback = Arc<dyn Fn(usize, String) + Send + Sync>;

pub type StderrCallback = Arc<dyn Fn(usize, String) + Send + Sync>;

pub struct MediaProcessExecutorBuilder {
    app: Option<AppHandle>,
    commands: Vec<Command>,
    cancel_ids: Vec<String>,
    cancel_callback: Option<CancelCallback>,
    stdout_callback: Option<StdoutCallback>,
    stderr_callback: Option<StderrCallback>,
    piped: bool,
    owner_window: Option<String>,
}

impl MediaProcessExecutorBuilder {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app: Some(app),
            owner_window: None,
            commands: Vec::new(),
            cancel_ids: Vec::new(),
            cancel_callback: None,
            stdout_callback: None,
            stderr_callback: None,
            piped: false,
        }
    }

    /// The plain host uses the same process and cancellation registry.
    pub fn new_plain() -> Self {
        Self {
            app: None,
            owner_window: None,
            commands: Vec::new(),
            cancel_ids: Vec::new(),
            cancel_callback: None,
            stdout_callback: None,
            stderr_callback: None,
            piped: false,
        }
    }

    pub fn command(mut self, cmd: Command) -> Self {
        self.commands.clear();
        self.commands.push(cmd);
        self
    }

    pub fn commands(mut self, cmds: Vec<Command>) -> Self {
        self.commands = cmds;
        self
    }

    pub fn with_cancel_support(
        mut self,
        cancel_ids: Vec<String>,
        cancel_callback: Option<CancelCallback>,
    ) -> Self {
        self.cancel_ids = cancel_ids;
        self.cancel_callback = cancel_callback;
        self
    }

    pub fn with_stdout_callback(mut self, callback: StdoutCallback) -> Self {
        self.stdout_callback = Some(callback);
        self
    }

    pub fn with_stderr_callback(mut self, callback: StderrCallback) -> Self {
        self.stderr_callback = Some(callback);
        self
    }

    /// Window the processes belong to (`None` by default, i.e. detached/headless): when set, they are stopped when it closes
    pub fn owner_window(mut self, label: &str) -> Self {
        self.owner_window = Some(label.to_string());
        self
    }

    pub fn owner_window_opt(mut self, label: Option<&str>) -> Self {
        self.owner_window = label.map(str::to_string);
        self
    }

    pub fn with_piped(mut self) -> Self {
        self.piped = true;
        self
    }

    pub fn build(self) -> Result<MediaProcessExecutor, String> {
        if self.commands.is_empty() {
            return Err("No command provided".to_string());
        }

        // Validate incompatible flag combinations
        if self.piped && self.commands.len() < 2 {
            return Err("Piped mode requires at least 2 commands".to_string());
        }

        Ok(MediaProcessExecutor {
            app: self.app,
            commands: self.commands,
            cancel_ids: self.cancel_ids,
            cancel_callback: self.cancel_callback,
            stdout_callback: self.stdout_callback,
            stderr_callback: self.stderr_callback,
            piped: self.piped,
            owner_window: self.owner_window,
        })
    }
}

pub struct MediaProcessExecutor {
    app: Option<AppHandle>,
    commands: Vec<Command>,
    cancel_ids: Vec<String>,
    cancel_callback: Option<CancelCallback>,
    stdout_callback: Option<StdoutCallback>,
    stderr_callback: Option<StderrCallback>,
    piped: bool,
    owner_window: Option<String>,
}

// Own children from the moment they spawn, including partial pipelines.
// A cancelled/dropped future must never leave a child or a zombie behind.
#[derive(Default)]
struct Children(Vec<Arc<SharedChild>>);

impl Drop for Children {
    fn drop(&mut self) {
        for child in &self.0 {
            let _ = child.kill();
        }
        for child in &self.0 {
            let _ = child.wait();
        }
    }
}

impl MediaProcessExecutor {
    pub async fn spawn_and_wait(self) -> Result<ProcessExitStatus, String> {
        let (_stdout, exit_code) = self.spawn_and_wait_internal(false, None).await?;
        Ok(ProcessExitStatus { exit_code })
    }

    // Preview extraction runs outside the encoder task. Use the same batch
    // flag to cover a cancel between scheduling the preview and spawning it.
    pub(crate) async fn spawn_and_wait_with_flag(
        self,
        flag: Arc<AtomicBool>,
    ) -> Result<ProcessExitStatus, String> {
        let (_, exit_code) = self.spawn_and_wait_internal(false, Some(flag)).await?;
        Ok(ProcessExitStatus { exit_code })
    }

    pub async fn spawn_and_wait_with_output(self) -> Result<ProcessOutput, String> {
        if self.piped {
            return Err(
                "Cannot capture stdout in piped mode. Stdout is consumed for piping between processes."
                    .to_string(),
            );
        }
        let (stdout_opt, exit_code) = self.spawn_and_wait_internal(true, None).await?;
        let stdout = stdout_opt.ok_or("Failed to capture stdout")?;
        Ok(ProcessOutput { stdout, exit_code })
    }

    async fn spawn_and_wait_internal(
        mut self,
        capture_stdout: bool,
        flag: Option<Arc<AtomicBool>>,
    ) -> Result<(Option<String>, u8), String> {
        super::compression_job::include_batch(&mut self.cancel_ids);
        let mut children = Children::default();
        let processes = &mut children.0;
        let cancelled = flag.unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let live = Arc::new(Mutex::new(Vec::<Arc<SharedChild>>::new()));
        let _cancel_guard = if self.cancel_ids.is_empty() {
            None
        } else {
            let live = live.clone();
            let cancelled = cancelled.clone();
            Some(crate::core::host::watch_cancel(
                self.app.as_ref(),
                &self.cancel_ids,
                move || {
                    cancelled.store(true, Ordering::SeqCst);
                    for child in live.lock().unwrap().iter() {
                        let _ = child.kill();
                    }
                },
            ))
        };
        let captured_stdout = Arc::new(Mutex::new(None));
        let command_descriptions: Vec<String> =
            self.commands.iter().map(describe_command).collect();
        let last = self.commands.len() - 1;
        let mut pipe = None;
        for (idx, mut cmd) in self.commands.into_iter().enumerate() {
            super::compression_job::check()?;
            if cancelled.load(Ordering::SeqCst) {
                return Err("CANCELLED".into());
            }
            if self.piped {
                if let Some(stdout) = pipe.take() {
                    cmd.stdin(stdout);
                }
                if idx < last {
                    cmd.stdout(std::process::Stdio::piped());
                }
            }
            let child = Arc::new(SharedChild::spawn(&mut cmd).map_err(|e| e.to_string())?);
            processes.push(child.clone());
            register_running_process(&child);
            live.lock().unwrap().push(child.clone());
            // Covers cancellation between the pre-spawn check and registration.
            if cancelled.load(Ordering::SeqCst) {
                return Err("CANCELLED".into());
            }
            if self.piped && idx < last {
                pipe = Some(child.take_stdout().ok_or("Missing pipeline stdout")?);
            }
        }
        let callback_index = if self.piped { last } else { 0 };
        let mut error_outputs: Vec<(ErrorOutputTail, Option<tokio::task::JoinHandle<()>>)> =
            Vec::new();
        for (idx, proc) in processes.iter().enumerate() {
            let proc_clone = proc.clone();
            let callback_clone = self.stderr_callback.clone();
            let tail: ErrorOutputTail = Arc::new(Mutex::new(VecDeque::new()));
            let tail_clone = tail.clone();
            let reader = tokio::task::spawn_blocking(move || {
                if let Some(stderr) = proc_clone.take_stderr() {
                    let mut reader = BufReader::new(stderr);
                    loop {
                        let mut buf: Vec<u8> = Vec::new();
                        match read_line(&mut reader, &mut buf) {
                            Ok(n) => {
                                if n == 0 {
                                    break;
                                }
                                if let Ok(val) = std::str::from_utf8(&buf) {
                                    #[cfg(debug_assertions)]
                                    log::debug!("[media:process {}] stderr: {:?}", idx, val);
                                    keep_error_output_line(&tail_clone, val);

                                    if let Some(ref callback) = callback_clone {
                                        callback(idx, val.to_string());
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
            });
            error_outputs.push((tail, Some(reader)));
        }

        let mut wait_handles: Vec<tokio::task::JoinHandle<u8>> = Vec::new();

        if self.stdout_callback.is_some() {
            if let Some(proc) = processes.get(callback_index) {
                let proc = proc.clone();
                let callback = self.stdout_callback.clone().unwrap();

                let handle = tokio::task::spawn_blocking(move || {
                    if let Some(stdout) = proc.take_stdout() {
                        let mut reader = BufReader::new(stdout);
                        loop {
                            let mut buf: Vec<u8> = Vec::new();
                            match read_line(&mut reader, &mut buf) {
                                Ok(n) => {
                                    if n == 0 {
                                        break;
                                    }
                                    if let Ok(output) = std::str::from_utf8(&buf) {
                                        #[cfg(debug_assertions)]
                                        log::debug!("[stdout:process 0] {:?}", output);
                                        callback(callback_index, output.to_string());
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                    }

                    match proc.wait() {
                        Ok(status) if status.success() => 0u8,
                        _ => 1u8,
                    }
                });
                wait_handles.push(handle);
            }
        }

        if capture_stdout {
            if let Some(proc) = processes.last() {
                let proc = proc.clone();
                let captured_stdout_clone = captured_stdout.clone();
                let handle = tokio::task::spawn_blocking(move || {
                    let mut json_str = String::new();
                    if let Some(stdout) = proc.take_stdout() {
                        let reader = std::io::BufReader::new(stdout);
                        for line in reader.lines().map_while(Result::ok) {
                            json_str.push_str(&line);
                        }
                    }
                    let mut captured = captured_stdout_clone.lock().unwrap();
                    *captured = Some(json_str);

                    match proc.wait() {
                        Ok(status) if status.success() => 0u8,
                        _ => 1u8,
                    }
                });
                wait_handles.push(handle);
            }
        }

        for (idx, proc) in processes.iter().enumerate() {
            let has_handle = (capture_stdout && idx == last)
                || (self.stdout_callback.is_some() && idx == callback_index);
            if !has_handle {
                let proc = proc.clone();
                let handle = tokio::task::spawn_blocking(move || match proc.wait() {
                    Ok(status) if status.success() => 0u8,
                    _ => 1u8,
                });
                wait_handles.push(handle);
            }
        }

        // Wait for ALL processes to complete and check for errors
        let mut final_exit_code = 0u8;
        for handle in wait_handles {
            match handle.await {
                Ok(code) => {
                    if code != 0 {
                        final_exit_code = code;
                    }
                }
                Err(e) => {
                    return Err(format!("Process execution failed: {}", e));
                }
            }
        }

        // All children have been waited on. The drop guard handles early returns.
        processes.clear();
        if cancelled.load(Ordering::SeqCst) {
            for (_, reader) in error_outputs {
                if let Some(reader) = reader {
                    let _ = reader.await;
                }
            }
            if let Some(ref callback) = self.cancel_callback {
                callback();
            }
            return Err("CANCELLED".to_string());
        }

        if final_exit_code != 0 {
            for (idx, (tail, reader)) in error_outputs.into_iter().enumerate() {
                let command = command_descriptions
                    .get(idx)
                    .map(String::as_str)
                    .unwrap_or("");
                log_failed_process(command, Some(final_exit_code), &tail, reader).await;
            }
        }

        if self.piped && final_exit_code != 0 {
            return Err("Piped process chain failed".into());
        }
        let stdout = if capture_stdout {
            let captured = captured_stdout.lock().unwrap();
            captured.clone()
        } else {
            None
        };

        Ok((stdout, final_exit_code))
    }
}

pub struct ProcessExitStatus {
    exit_code: u8,
}

impl ProcessExitStatus {
    pub fn success(&self) -> bool {
        self.exit_code == 0
    }

    pub fn code(&self) -> u8 {
        self.exit_code
    }
}

pub struct ProcessOutput {
    pub stdout: String,
    exit_code: u8,
}

impl ProcessOutput {
    pub fn success(&self) -> bool {
        self.exit_code == 0
    }

    pub fn code(&self) -> u8 {
        self.exit_code
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancel_running_audio_video_and_piped_children() {
        use crate::core::{host, tool_bundle};
        for (source, piped) in [
            ("sine=frequency=440", false),
            ("testsrc2=size=64x64", false),
            ("testsrc2=size=64x64", true),
        ] {
            let Ok(mut producer) = tool_bundle::command_plain("ffmpeg") else {
                return;
            };
            let id = nanoid::nanoid!();
            producer.args([
                "-v",
                "error",
                "-re",
                "-f",
                "lavfi",
                "-i",
                source,
                "-t",
                "5",
                "-progress",
                "pipe:2",
            ]);
            let mut builder = MediaProcessExecutorBuilder::new_plain()
                .with_cancel_support(vec![id.clone()], None)
                .with_stderr_callback(Arc::new(move |_, line| {
                    if line.starts_with("progress=") {
                        host::trigger_cancel(std::slice::from_ref(&id));
                    }
                }));
            if piped {
                producer.args(["-f", "yuv4mpegpipe", "pipe:1"]);
                let mut consumer = tool_bundle::command_plain("ffmpeg").unwrap();
                consumer.args(["-v", "error", "-i", "pipe:0", "-f", "null", "-"]);
                builder = builder.commands(vec![producer, consumer]).with_piped();
            } else {
                producer.args(["-f", "null", "-"]);
                builder = builder.command(producer);
            }
            let result = builder.build().unwrap().spawn_and_wait().await;
            assert!(
                matches!(result, Err(ref e) if e=="CANCELLED"),
                "{source} piped={piped}"
            );
        }
    }
}
