//! Native OS services (Tauri-free port of `src-tauri/src/sys/`).

#[allow(dead_code)]
pub mod cli_install;
#[allow(dead_code)]
pub mod cli_ops;
#[allow(dead_code)]
pub mod cli_server;
#[allow(dead_code)]
pub mod cli_settings;
#[allow(dead_code)]
pub mod clipboard_watch;
#[allow(dead_code)]
pub mod dock;
#[allow(dead_code)]
pub mod fs;
#[allow(dead_code)]
pub mod fs_ops;
#[allow(dead_code)]
pub mod history;
#[allow(dead_code)]
pub mod keep_awake;
pub mod login_item;
#[allow(dead_code)]
pub mod logging;
#[allow(dead_code)]
pub mod output_registry;
#[allow(dead_code)]
pub mod presets_bridge;
#[allow(dead_code)]
pub mod quit;
#[allow(dead_code)]
pub mod sound;
pub mod updater;
#[allow(dead_code)]
pub mod watch_folders;
#[allow(dead_code)]
pub mod watch_folders_bridge;
