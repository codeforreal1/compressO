//! Native file + stderr logger for CompressO (`CompressO.log` in `app_log_dir()`).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use time::OffsetDateTime;

use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::core::paths::app_log_dir;

const LOG_FILE_PREFIX: &str = "CompressO_";
const MAX_FILE_SIZE: u64 = 5 * 1024 * 1024;
const KEPT_FILES: usize = 5;

struct FileLogger {
    path: PathBuf,
    file: Mutex<Option<std::fs::File>>,
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "[{}] [{}] [{}] {}\n",
            OffsetDateTime::now_utc(),
            record.level(),
            record.target(),
            record.args()
        );
        if let Ok(mut guard) = self.file.lock() {
            if let Some(ref mut f) = *guard {
                if f.metadata().is_ok_and(|meta| meta.len() >= MAX_FILE_SIZE) {
                    let _ = rotate(&self.path);
                }
                let _ = f.write_all(line.as_bytes());
            }
        }
        #[cfg(not(compresso_release))]
        {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some(ref mut f) = *guard {
                let _ = f.flush();
            }
        }
    }
}

static LOGGER: OnceLock<FileLogger> = OnceLock::new();

pub fn log_file_path() -> Result<PathBuf, String> {
    app_log_dir()
        .map(|d| d.join("CompressO.log"))
        .ok_or_else(|| "Log directory unavailable".to_string())
}

pub fn init_logging() -> Option<PathBuf> {
    let dir = app_log_dir()?;
    let _ = fs::create_dir_all(&dir);
    let log_path = dir.join("CompressO.log");
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok();
    prune_archives(&dir);
    let logger = LOGGER.get_or_init(|| FileLogger {
        path: log_path.clone(),
        file: Mutex::new(file),
    });
    let _ = log::set_logger(logger);
    log::set_max_level(LevelFilter::Info);
    log_panics();
    if let Err(error) = start_crash_reporting() {
        log::warn!("Crash reporting unavailable: {error}");
    }
    log::info!(
        "CompressO {} started (os={}, arch={})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    Some(log_path)
}

// Keep the file descriptor used by the crash handler and CLI valid across
// rotations. Truncate only after the archive has been completely written.
fn rotate(path: &Path) -> std::io::Result<()> {
    let dir = path.parent().unwrap();
    let now = OffsetDateTime::now_utc();
    let name = format!(
        "CompressO_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}-{:09}.log",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
        now.nanosecond()
    );
    let mut archive = File::create_new(dir.join(name))?;
    std::io::copy(&mut File::open(path)?, &mut archive)?;
    archive.sync_data()?;
    // Windows append handles cannot truncate. Keep the crash writer open.
    OpenOptions::new().write(true).open(path)?.set_len(0)?;
    prune_archives(dir);
    Ok(())
}

fn prune_archives(dir: &Path) {
    let mut files: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let stamp = name
                .to_str()?
                .strip_prefix(LOG_FILE_PREFIX)?
                .strip_suffix(".log")?;
            (stamp.len() >= 19
                && stamp
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'_')))
            .then(|| entry.path())
        })
        .collect();
    files.sort();
    for path in files.iter().rev().skip(KEPT_FILES - 1) {
        let _ = fs::remove_file(path);
    }
}

static CRASH_FILE: OnceLock<File> = OnceLock::new();
static SESSION_MARKER: OnceLock<PathBuf> = OnceLock::new();

#[cfg(unix)]
static CRASH_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
#[cfg(windows)]
static CRASH_HANDLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Writes a crash (a panic) to the log, which would otherwise only show in a terminal, before the
/// app ends as it did
pub fn log_panics() {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let report = format!(
            "\n[crash] Rust panic in thread {:?}: {}\n",
            std::thread::current().name(),
            info,
        );
        write_crash_record(report.as_bytes());
        write_crash_record(format!("{}\n", std::backtrace::Backtrace::force_capture()).as_bytes());
        previous_hook(info);
    }));
}

/// Set up a separate append handle so a panic or native fault can write even if the logging
/// plugin cannot flush. A marker lets the next launch identify exits the OS did not report.
pub fn start_crash_reporting() -> Result<(), String> {
    let log_path = log_file_path()?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|err| err.to_string())?;

    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        CRASH_FD.store(file.as_raw_fd(), std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        CRASH_HANDLE.store(
            file.as_raw_handle() as isize,
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    let _ = CRASH_FILE.set(file);

    #[cfg(unix)]
    install_unix_crash_handlers();
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(
            windows_crash_handler,
        ));
    }

    let marker = log_path.with_file_name("CompressO.active-session");
    if let Ok(previous_log) = std::fs::read_to_string(&marker) {
        let previous_log = previous_log.trim();
        log::error!(
            "[crash] Previous run ended without a normal exit. Previous log: {}. If it has no crash entry, the process may have been killed before a handler could run.",
            previous_log,
        );
    }
    std::fs::write(&marker, log_path.to_string_lossy().as_bytes())
        .map_err(|err| err.to_string())?;
    let _ = SESSION_MARKER.set(marker);
    Ok(())
}

pub fn finish_crash_reporting() {
    log::info!("App exiting normally");
    if let Some(marker) = SESSION_MARKER.get() {
        if let Err(err) = std::fs::remove_file(marker) {
            log::error!("Could not clear the active-session marker: {}", err);
        }
    }
    log::logger().flush();
}

fn write_crash_record(bytes: &[u8]) {
    if let Some(file) = CRASH_FILE.get() {
        let _ = (&*file).write_all(bytes);
        let _ = file.sync_data();
    } else {
        let _ = std::io::stderr().write_all(bytes);
    }
}

#[cfg(unix)]
fn install_unix_crash_handlers() {
    for signal in [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGABRT,
    ] {
        unsafe {
            libc::signal(
                signal,
                unix_crash_handler as *const () as libc::sighandler_t,
            );
        }
    }
}

#[cfg(unix)]
extern "C" fn unix_crash_handler(signal: libc::c_int) {
    let fd = CRASH_FD.load(std::sync::atomic::Ordering::Relaxed);
    if fd >= 0 {
        let mut message =
            *b"\n[crash] Fatal native signal 00. See the system crash report for a stack trace.\n";
        let signal = signal as u8;
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        const SIGNAL_START: usize = b"\n[crash] Fatal native signal ".len();
        message[SIGNAL_START] = HEX[(signal >> 4) as usize];
        message[SIGNAL_START + 1] = HEX[(signal & 0xF) as usize];
        unsafe {
            libc::write(fd, message.as_ptr().cast(), message.len());
            libc::fsync(fd);
        }
    }
    unsafe {
        libc::signal(signal as libc::c_int, libc::SIG_DFL);
        let mut mask = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        libc::sigemptyset(mask.as_mut_ptr());
        libc::sigaddset(mask.as_mut_ptr(), signal as libc::c_int);
        libc::sigprocmask(libc::SIG_UNBLOCK, mask.as_ptr(), std::ptr::null_mut());
        libc::raise(signal as libc::c_int);
        libc::_exit(128 + signal as libc::c_int);
    }
}

#[cfg(windows)]
unsafe extern "system" fn windows_crash_handler(
    exception: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
    use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH;
    let handle = CRASH_HANDLE.load(std::sync::atomic::Ordering::Relaxed);
    if handle != 0 && !exception.is_null() {
        let record = (*exception).ExceptionRecord;
        if !record.is_null() {
            let mut message = *b"\n[crash] Unhandled Windows exception 0x00000000 at 0x0000000000000000. See Windows crash reports for a stack trace.\n";
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            const CODE_START: usize = b"\n[crash] Unhandled Windows exception 0x".len();
            const ADDRESS_START: usize =
                b"\n[crash] Unhandled Windows exception 0x00000000 at 0x".len();
            let code = (*record).ExceptionCode as u32;
            let address = (*record).ExceptionAddress as usize;
            for index in 0..8 {
                message[CODE_START + index] = HEX[((code >> ((7 - index) * 4)) & 0xF) as usize];
            }
            for index in 0..16 {
                let shift = (15 - index) * 4;
                let digit = if shift < usize::BITS as usize {
                    (address >> shift) & 0xF
                } else {
                    0
                };
                message[ADDRESS_START + index] = HEX[digit];
            }
            let mut written = 0;
            windows_sys::Win32::Storage::FileSystem::WriteFile(
                handle as _,
                message.as_ptr(),
                message.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            );
            windows_sys::Win32::Storage::FileSystem::FlushFileBuffers(handle as _);
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

#[test]
fn rotation_keeps_live_handles_and_only_prunes_old_archives() {
    let dir = std::env::temp_dir().join(format!("compresso-logs-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("CompressO.log");
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .unwrap();
    let other = dir.join("CompressO_notes.log");
    fs::write(&other, "keep").unwrap();
    for n in 0..7 {
        writeln!(file, "{n}").unwrap();
        rotate(&path).unwrap();
    }
    writeln!(file, "live").unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "live\n");
    assert_eq!(fs::read_to_string(other).unwrap(), "keep");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), KEPT_FILES + 1);
    fs::remove_dir_all(dir).unwrap();
}
