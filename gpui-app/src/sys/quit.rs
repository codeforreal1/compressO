//! Asks for confirmation before quitting (or closing the main window) while media is being
//! compressed or compressed media is not saved yet, since both would be lost.
//!
//! Port of Tauri's `src-tauri/src/sys/quit.rs`: the confirmation is a **native OS dialog**
//! (rfd), not an in-app modal — quitting can be initiated while the main window is hidden
//! (menu-bar only, tray/Dock quit) or is itself being closed, so an in-window dialog may
//! never be visible. Closing the main window *while session compression runs* detaches
//! cleanly (compression continues in the background) instead of prompting.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::core::host::AppHandle;
use crate::core::{drop_queue, session};
use crate::i18n::t_or;

/// Set once quitting was confirmed, so the quit that follows isn't asked about again
static IS_QUIT_CONFIRMED: AtomicBool = AtomicBool::new(false);
/// Only one confirmation is shown at a time (e.g. ⌘Q pressed twice)
static IS_CONFIRMATION_OPEN: AtomicBool = AtomicBool::new(false);

/// Why quitting needs a confirmation
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitReason {
    /// Quitting cancels the compression
    Compressing,
    /// Quitting discards compressed outputs that are not saved yet
    UnsavedOutput,
    /// Quitting stops compressing the drop zone's queue
    DropQueue,
}

/// When closing the main window, returns the confirmation reason that must keep the window open
/// instead of closing it: closing during active main-window compression detaches cleanly, while
/// unsaved compressed outputs always prompt (even when the tray stays alive in the background), and
/// other reasons (such as an active drop queue) only prompt when closing would quit the app.
pub fn main_window_close_reason(
    is_session_compressing: bool,
    keep_running_without_main: bool,
    reason: Option<QuitReason>,
) -> Option<QuitReason> {
    if is_session_compressing {
        return (!keep_running_without_main).then_some(QuitReason::Compressing);
    }
    match reason {
        Some(QuitReason::UnsavedOutput) => Some(QuitReason::UnsavedOutput),
        Some(r) if !keep_running_without_main => Some(r),
        _ => None,
    }
}

/// Whether the app keeps running (tray) when the main window closes.
pub fn should_keep_running_without_main_window() -> bool {
    #[cfg(target_os = "linux")]
    return crate::app::tray_window::linux::active();
    #[cfg(windows)]
    return crate::app::tray_window::windows::active();
    #[cfg(not(any(windows, target_os = "linux")))]
    true
}

/// Why quitting needs a confirmation first, if it does, given the main window's own state.
pub fn quit_reason_with(main_is_compressing: bool, main_has_unsaved: bool) -> Option<QuitReason> {
    if IS_QUIT_CONFIRMED.load(Ordering::SeqCst) {
        None
    } else if main_is_compressing || session::is_session_compressing() {
        Some(QuitReason::Compressing)
    } else if main_has_unsaved || session::has_session_unsaved_output() {
        Some(QuitReason::UnsavedOutput)
    } else if drop_queue::is_queue_active(&AppHandle::new()) {
        Some(QuitReason::DropQueue)
    } else {
        None
    }
}

/// Global quit reason, for quit initiators that have no
/// main-window state at hand (tray menu/button).
pub fn quit_reason() -> Option<QuitReason> {
    let status = crate::core::compression_status::get_compression_status(AppHandle::new());
    quit_reason_with(
        status.state == crate::core::compression_status::CompressionState::Compressing,
        status.has_unsaved_output,
    )
}

/// Record that the user confirmed quitting, so subsequent close/quit checks pass through.
pub fn mark_quit_confirmed() {
    IS_QUIT_CONFIRMED.store(true, Ordering::SeqCst);
}

pub fn is_quit_confirmed() -> bool {
    IS_QUIT_CONFIRMED.load(Ordering::SeqCst)
}

fn unsaved_cancel_label(go_back: &str, open_app: &str, is_main_visible: bool) -> String {
    if is_main_visible {
        go_back.to_string()
    } else {
        open_app.to_string()
    }
}

/// Texts for the native quit-confirmation dialog.
pub struct QuitDialogTexts {
    pub title: String,
    pub message: String,
    pub quit_label: String,
    pub cancel_label: String,
}

pub fn quit_dialog_texts(reason: QuitReason, is_main_visible: bool) -> QuitDialogTexts {
    let (title, message, cancel_label) = match reason {
        QuitReason::Compressing => (
            t_or("native.compressingTitle", "Compression in progress"),
            t_or(
                "native.compressingMessage",
                "Media is still being compressed. Quitting now will cancel the compression.",
            ),
            t_or("native.continueCompressing", "Continue Compressing").to_string(),
        ),
        QuitReason::UnsavedOutput => (
            t_or("native.unsavedTitle", "Media not saved"),
            t_or(
                "native.unsavedMessage",
                "Your compressed media is not saved yet. Quitting now will discard it.",
            ),
            unsaved_cancel_label(
                t_or("native.goBack", "Go Back"),
                t_or("native.openMainApp", "Open App"),
                is_main_visible,
            ),
        ),
        QuitReason::DropQueue => (
            t_or("native.compressingTitle", "Compression in progress"),
            t_or(
                "native.dropQueueMessage",
                "Media in the drop zone is still being compressed. Quitting now will stop it.",
            ),
            t_or("native.continueCompressing", "Continue Compressing").to_string(),
        ),
    };
    QuitDialogTexts {
        title: title.to_string(),
        message: message.to_string(),
        quit_label: t_or("native.quit", "Quit").to_string(),
        cancel_label,
    }
}

/// Shows the native confirmation dialog and returns whether the user chose to quit.
///
/// Uses rfd's **async** dialog: on macOS it presents as a sheet modal
/// (`beginSheetModalForWindow`) attached to a window, so GPUI's main loop
/// keeps running (compression progress, animations) while the dialog is up —
/// unlike the synchronous `runModal`, which blocks the main thread and
/// freezes the whole app. Only one dialog is shown at a time; a second
/// request while one is open reports `false` (cancelled).
pub async fn show_quit_dialog_async(texts: &QuitDialogTexts) -> bool {
    if IS_CONFIRMATION_OPEN.swap(true, Ordering::SeqCst) {
        return false;
    }
    let result = rfd::AsyncMessageDialog::new()
        .set_title(texts.title.clone())
        .set_description(texts.message.clone())
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            texts.quit_label.clone(),
            texts.cancel_label.clone(),
        ))
        .show()
        .await;
    IS_CONFIRMATION_OPEN.store(false, Ordering::SeqCst);
    // Custom buttons report `Custom(label)`, not `Ok` (rfd/macOS mapping).
    matches!(result, rfd::MessageDialogResult::Ok)
        || result == rfd::MessageDialogResult::Custom(texts.quit_label.clone())
}

#[cfg(test)]
mod tests {
    use super::{main_window_close_reason, unsaved_cancel_label, QuitReason};

    #[test]
    fn unsaved_quit_cancel_label_adapts_to_main_window_visibility() {
        assert_eq!(unsaved_cancel_label("Go Back", "Open App", true), "Go Back");
        assert_eq!(unsaved_cancel_label("Go Back", "Open App", false), "Open App");
    }

    #[test]
    fn main_window_close_detaches_while_compressing_and_prompts_when_unsaved() {
        assert!(matches!(
            main_window_close_reason(true, false, None),
            Some(QuitReason::Compressing)
        ));
        assert!(main_window_close_reason(true, true, Some(QuitReason::Compressing)).is_none());
        assert!(matches!(
            main_window_close_reason(false, true, Some(QuitReason::UnsavedOutput)),
            Some(QuitReason::UnsavedOutput)
        ));
        assert!(main_window_close_reason(false, true, Some(QuitReason::DropQueue)).is_none());
        assert!(matches!(
            main_window_close_reason(false, false, Some(QuitReason::DropQueue))
            , Some(QuitReason::DropQueue)
        ));
        assert!(main_window_close_reason(false, false, None).is_none());
        assert!(matches!(
            main_window_close_reason(false, false, Some(QuitReason::UnsavedOutput)),
            Some(QuitReason::UnsavedOutput)
        ));
    }
}
