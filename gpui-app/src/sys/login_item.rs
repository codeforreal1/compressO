//! Open-at-login registration (Settings -> General -> "Open at login").
//!
//! Mirrors `tauri_plugin_autostart`'s mechanism (which the Tauri app uses):
//! - macOS: a LaunchAgent plist in `~/Library/LaunchAgents/<label>.plist`
//!   with `RunAtLoad` pointing at this exe + `--autostart`. Pure file
//!   write — no Swift/SMAppService needed to enable or disable.
//! - Windows: `HKCU\...\Run` value.
//! - Linux: `~/.config/autostart/compresso.desktop`.
//!
//! Status is read from the OS each time (like Tauri), so changes made in
//! the system's own login-items UI are reflected. On macOS, a login item
//! switched off in System Settings is reported via
//! `launchctl print-disabled` and surfaced as `needs_approval`.

/// Argument the OS passes when launching via the login item (Tauri parity,
/// `OPENED_AT_LOGIN_ARG`). Also filtered out of argv media ingestion.
pub const OPENED_AT_LOGIN_ARG: &str = "--autostart";

#[derive(Debug, Clone, Copy, Default)]
pub struct LoginItemStatus {
    pub enabled: bool,
    /// Registered but switched off in the OS login-items UI (macOS only):
    /// the user must re-allow it in System Settings.
    pub needs_approval: bool,
}

/// Current OS login-item state.
pub fn status() -> LoginItemStatus {
    #[cfg(target_os = "macos")]
    {
        macos::status()
    }
    #[cfg(target_os = "windows")]
    {
        windows_impl::status()
    }
    #[cfg(target_os = "linux")]
    {
        linux_impl::status()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        LoginItemStatus::default()
    }
}

/// Register or remove the login item. Errors only on real IO failures;
/// best-effort OS registration calls (launchctl) don't fail the toggle —
/// the persisted file/value is the source of truth at next login.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos::set_enabled(enabled)
    }
    #[cfg(target_os = "windows")]
    {
        windows_impl::set_enabled(enabled)
    }
    #[cfg(target_os = "linux")]
    {
        linux_impl::set_enabled(enabled)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = enabled;
        Err("Open at login is not supported on this platform".to_string())
    }
}

fn exe_path() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Could not locate the app executable: {e}"))
}

#[cfg(test)]
mod tests {
    /// Manual verification against the real OS registration (dev label):
    /// `cargo test login_item -- --ignored --nocapture`
    /// Restores the prior state afterwards.
    #[test]
    #[ignore]
    fn enable_disable_roundtrip() {
        let was_enabled = super::status().enabled;
        super::set_enabled(true).expect("enable");
        let after_on = super::status();
        assert!(after_on.enabled, "expected enabled after set_enabled(true)");
        if std::env::var_os("KEEP_ENABLED").is_some() {
            // Manual launchd-chain test: leave the item enabled.
            return;
        }
        super::set_enabled(false).expect("disable");
        let after_off = super::status();
        assert!(!after_off.enabled, "expected disabled after set_enabled(false)");
        if was_enabled {
            super::set_enabled(true).expect("restore");
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{exe_path, LoginItemStatus, OPENED_AT_LOGIN_ARG};
    use std::path::PathBuf;
    use std::process::Command;

    /// Release builds register as the product bundle id; dev builds use
    /// the dev identifier so they never clobber the installed app's item
    /// (mirrors Tauri's com.compresso.app vs com.compresso.dev split).
    fn label() -> &'static str {
        if cfg!(compresso_release) {
            "com.compresso.app"
        } else {
            "com.compresso.dev"
        }
    }

    fn plist_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library/LaunchAgents")
                .join(format!("{}.plist", label())),
        )
    }

    fn uid() -> String {
        Command::new("id")
            .arg("-u")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "0".to_string())
    }

    pub(super) fn status() -> LoginItemStatus {
        let Some(path) = plist_path() else {
            return LoginItemStatus::default();
        };
        if !path.exists() {
            return LoginItemStatus::default();
        }
        // Registered, but off in System Settings -> needs approval.
        let mut needs_approval = false;
        if let Ok(out) = Command::new("launchctl")
            .args(["print-disabled", &format!("gui/{}", uid())])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            needs_approval = text
                .lines()
                .any(|l| l.contains(label()) && l.contains("disabled"));
        }
        LoginItemStatus {
            enabled: !needs_approval,
            needs_approval,
        }
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    /// How launchd should start us: through LaunchServices (`open -a`),
    /// not direct exec. A launchd direct-exec launch crashes in
    /// gpui-fast's AppleEvent handling (SIGABRT in the generic AE
    /// handler on the 'oapp' reopen event, verified via kickstart);
    /// an LS launch through `open` starts cleanly.
    fn program_arguments(exe: &std::path::Path) -> Vec<String> {
        // Inside an .app bundle: open the bundle root. Bare binary
        // (dev builds): open -a accepts the executable path too.
        let target = exe
            .ancestors()
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().ends_with(".app"))
            })
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| exe.to_path_buf());
        vec![
            "/usr/bin/open".to_string(),
            "-a".to_string(),
            target.to_string_lossy().to_string(),
            "--args".to_string(),
            OPENED_AT_LOGIN_ARG.to_string(),
        ]
    }

    pub(super) fn set_enabled(enabled: bool) -> Result<(), String> {
        let Some(path) = plist_path() else {
            return Err("Could not locate the home directory".to_string());
        };
        if enabled {
            let exe = exe_path()?;
            let program_args = program_arguments(&exe)
                .iter()
                .map(|a| format!("<string>{}</string>", xml_escape(a)))
                .collect::<String>();
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\">\n<dict>\n\
                 \t<key>Label</key>\n\t<string>{label}</string>\n\
                 \t<key>AssociatedBundleIdentifiers</key>\n\t<array>\n\
                 \t\t<string>{label}</string>\n\
                 \t</array>\n\
                 \t<key>ProgramArguments</key>\n\t<array>{program_args}</array>\n\
                 \t<key>RunAtLoad</key>\n\t<true/>\n\
                 </dict>\n</plist>\n",
                label = label(),
                program_args = program_args,
            );
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Could not create LaunchAgents folder: {e}"))?;
            }
            std::fs::write(&path, plist)
                .map_err(|e| format!("Could not write the login item: {e}"))?;
            // Plist only, like tauri-plugin-autostart: it takes effect
            // at next login. Deliberately no `launchctl bootstrap` —
            // that would launch a second instance right now (which
            // crashes in gpui-fast's AppleEvent handling when an
            // instance is already running; single-instance forwarding
            // in `app::run` covers the login-launch case instead).
        } else {
            let target = format!("gui/{}/{}", uid(), label());
            let _ = Command::new("launchctl")
                .args(["bootout", &target])
                .status();
            if path.exists() {
                std::fs::remove_file(&path)
                    .map_err(|e| format!("Could not remove the login item: {e}"))?;
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::{exe_path, LoginItemStatus, OPENED_AT_LOGIN_ARG};
    use std::io::ErrorKind;
    use winreg::{enums::HKEY_CURRENT_USER, enums::KEY_SET_VALUE, RegKey};

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "CompressO";

    pub(super) fn status() -> LoginItemStatus {
        // Settings reads this at startup and on every open. Spawning reg.exe
        // here can block the Windows UI thread for several seconds.
        let enabled = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(KEY)
            .and_then(|key| key.get_raw_value(VALUE_NAME))
            .is_ok();
        LoginItemStatus {
            enabled,
            needs_approval: false,
        }
    }

    pub(super) fn set_enabled(enabled: bool) -> Result<(), String> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        if enabled {
            let exe = exe_path()?;
            let data = format!("\"{}\" {}", exe.display(), OPENED_AT_LOGIN_ARG);
            user.create_subkey_with_flags(KEY, KEY_SET_VALUE)
                .and_then(|(key, _)| key.set_value(VALUE_NAME, &data))
                .map_err(|e| format!("Could not register open at login: {e}"))
        } else {
            match user
                .open_subkey_with_flags(KEY, KEY_SET_VALUE)
                .and_then(|key| key.delete_value(VALUE_NAME))
            {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use super::{exe_path, LoginItemStatus, OPENED_AT_LOGIN_ARG};
    use std::path::PathBuf;

    fn autostart_file() -> Option<PathBuf> {
        let base = match std::env::var_os("XDG_CONFIG_HOME") {
            Some(v) if !v.is_empty() => PathBuf::from(v),
            _ => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
        };
        Some(base.join("autostart").join("compresso.desktop"))
    }

    pub(super) fn status() -> LoginItemStatus {
        let Some(path) = autostart_file() else {
            return LoginItemStatus::default();
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            return LoginItemStatus::default();
        };
        // Disabled in the desktop file itself (GNOME/kde autostart editors
        // flip these instead of deleting the file).
        let disabled = content.lines().any(|l| {
            let line = l.trim().to_lowercase().replace(' ', "");
            line == "hidden=true" || line == "x-gnome-autostart-enabled=false"
        });
        LoginItemStatus {
            enabled: !disabled,
            needs_approval: false,
        }
    }

    pub(super) fn set_enabled(enabled: bool) -> Result<(), String> {
        let Some(path) = autostart_file() else {
            return Err("Could not locate the home directory".to_string());
        };
        if enabled {
            // AppImage mounts disappear when the process exits.
            let exe = match std::env::var_os("APPIMAGE") {
                Some(path) => std::path::PathBuf::from(path),
                None => exe_path()?,
            };
            let exe_str = exe.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
            let content = format!(
                "[Desktop Entry]\nType=Application\nName=CompressO\nExec=\"{exe_str}\" {arg}\nHidden=false\nX-GNOME-Autostart-enabled=true\nNoDisplay=false\n",
                arg = OPENED_AT_LOGIN_ARG,
            );
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Could not create autostart folder: {e}"))?;
            }
            std::fs::write(&path, content)
                .map_err(|e| format!("Could not write the autostart entry: {e}"))?;
        } else if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("Could not remove the autostart entry: {e}"))?;
        }
        Ok(())
    }
}
