// Modified by Longbridge for gpui-fast.
//! Sends the window's `MouseExited` when a drag that left it ends, as macOS does, instead of
//! while the button is still held.
//!
//! A button press starts the server's implicit grab on the window. While it lasts, the window
//! still gets `LeaveNotify` (mode `NotifyNormal`) when the pointer is dragged out of it, and,
//! when the button is released outside, a second `LeaveNotify` with mode `NotifyUngrab` as the
//! grab ends (or nothing, if the drag came back in first). Upstream sends `MouseExited` for the
//! first one, in the middle of the drag, and ignores the second. Here the grabbing window's leave
//! with a button held is held back until the grab ends outside the window, and dropped when the
//! pointer comes back in. Other windows the drag crosses still get theirs at once: the grab's
//! end is only reported to the grabbing window. This follows the core protocol and XInput 2, so
//! it holds on any X server, Xwayland included.
//!
//! Other `NotifyGrab` and `NotifyUngrab` crossings, such as a window manager's passive grab for
//! click to focus, still send nothing.
//!
//! A GPUI window is several X windows: its own, its popups and the input windows over its native
//! surfaces (`fast::composition::x11`), so the grab and the crossings are paired by the GPUI
//! window they belong to. While an XInput 2 grab lasts, the grabbing client also gets the
//! crossings of its other windows, so a drag from the window onto one of its popups, or from a
//! native surface onto the window, enters the window again and is no exit when it ends there.
//! When the grab ends with the pointer in the grabbing window itself, the server sends no
//! crossing at all, so the grab is forgotten as its last button is released inside.

use x11rb::protocol::{xinput, xproto};

use crate::{fast::composition::x11::pointer_window_id, linux::X11Client};

/// The window holding the implicit grab of the last button press, and whether the pointer was
/// dragged out of it, so its `MouseExited` waits for the grab to end.
#[derive(Default)]
pub(crate) struct DraggedOut {
    grab_window: Option<xproto::Window>,
    left: bool,
}

/// The mouse buttons whose press grabs the pointer: left, middle, right, back and forward. The
/// wheel's buttons (4 to 7) are pressed and released at once.
const HELD_BUTTONS: u32 = 0b1110 | 1 << 8 | 1 << 9;

/// Called for an `XinputButtonPress` on X window `x_window`: the press grabs the pointer for
/// its GPUI window, or that window already holds the grab.
pub(crate) fn pressed(dragged_out: &mut DraggedOut, x_window: xproto::Window) {
    let window = Some(pointer_window_id(x_window));
    if dragged_out.grab_window != window {
        *dragged_out = DraggedOut {
            grab_window: window,
            left: false,
        };
    }
}

/// Called for an `XinputButtonRelease`: once its last button is released with the pointer in
/// the grabbing window, the grab ends without a crossing.
pub(crate) fn released(dragged_out: &mut DraggedOut, event: &xinput::ButtonReleaseEvent) {
    let released = 1u32.checked_shl(event.detail).unwrap_or(0);
    let others_held = event
        .button_mask
        .first()
        .is_some_and(|mask| mask & HELD_BUTTONS & !released != 0);
    release(dragged_out, others_held);
}

fn release(dragged_out: &mut DraggedOut, others_held: bool) {
    // Dragged out, the grab's end still sends the grabbing window its `NotifyUngrab` leave.
    if !others_held && !dragged_out.left {
        dragged_out.grab_window = None;
    }
}

/// Whether `event`, an `XinputLeave`, is the pointer leaving the window for good, so the window
/// gets `MouseExited` now. Notes a drag leaving the window on the way, which it holds back.
pub(crate) fn is_exit(client: &X11Client, event: &xinput::LeaveEvent) -> bool {
    let held = event
        .buttons
        .first()
        .is_some_and(|mask| mask & HELD_BUTTONS != 0);
    let mut state = client.0.borrow_mut();
    let window = pointer_window_id(event.event);
    leave(&mut state.fast_dragged_out, window, event.mode, held)
}

fn leave(
    dragged_out: &mut DraggedOut,
    window: xproto::Window,
    mode: xinput::NotifyMode,
    held: bool,
) -> bool {
    let grabbing = dragged_out.grab_window == Some(window);
    match mode {
        xinput::NotifyMode::NORMAL if held && grabbing => {
            dragged_out.left = true;
            false
        }
        xinput::NotifyMode::NORMAL => true,
        xinput::NotifyMode::UNGRAB if grabbing => {
            dragged_out.grab_window = None;
            std::mem::take(&mut dragged_out.left)
        }
        _ => false,
    }
}

/// Called for an `XinputEnter` with mode `NotifyNormal` on X window `x_window`: a drag that left
/// its GPUI window came back.
pub(crate) fn entered(dragged_out: &mut DraggedOut, x_window: xproto::Window) {
    if dragged_out.grab_window == Some(pointer_window_id(x_window)) {
        dragged_out.left = false;
    }
}

/// Called for an exit from X window `x_window` in place of upstream's clearing of
/// `mouse_focused_window`: a drag's exit comes as its grab ends, after another window the drag
/// went to may have taken it.
pub(crate) fn exited(mouse_focused_window: &mut Option<xproto::Window>, x_window: xproto::Window) {
    if *mouse_focused_window == Some(pointer_window_id(x_window)) {
        *mouse_focused_window = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{DraggedOut, entered, exited, leave, pressed, release};
    use x11rb::protocol::xinput::NotifyMode;

    const WINDOW: u32 = 7;
    const OTHER: u32 = 8;

    #[test]
    fn a_leave_without_a_button_held_exits() {
        let mut dragged_out = DraggedOut::default();
        assert!(leave(&mut dragged_out, WINDOW, NotifyMode::NORMAL, false));
        pressed(&mut dragged_out, WINDOW);
        assert!(leave(&mut dragged_out, WINDOW, NotifyMode::NORMAL, false));
    }

    #[test]
    fn a_drag_out_exits_when_the_grab_ends() {
        let mut dragged_out = DraggedOut::default();
        pressed(&mut dragged_out, WINDOW);
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::NORMAL, true));
        assert!(leave(&mut dragged_out, WINDOW, NotifyMode::UNGRAB, false));
        // The grab ending is only an exit once.
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::UNGRAB, false));
    }

    #[test]
    fn a_drag_out_and_back_in_does_not_exit() {
        let mut dragged_out = DraggedOut::default();
        pressed(&mut dragged_out, WINDOW);
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::NORMAL, true));
        entered(&mut dragged_out, WINDOW);
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::UNGRAB, false));
    }

    #[test]
    fn a_drag_across_another_window_exits_that_window_at_once() {
        let mut dragged_out = DraggedOut::default();
        pressed(&mut dragged_out, WINDOW);
        assert!(leave(&mut dragged_out, OTHER, NotifyMode::NORMAL, true));
    }

    #[test]
    fn other_grabs_do_not_exit() {
        let mut dragged_out = DraggedOut::default();
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::GRAB, false));
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::UNGRAB, false));
        pressed(&mut dragged_out, WINDOW);
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::GRAB, false));
        assert!(!leave(
            &mut dragged_out,
            WINDOW,
            NotifyMode::WHILE_GRABBED,
            false
        ));
    }

    #[test]
    fn a_click_inside_ends_the_grab() {
        // The grab ends with the pointer in the window: no crossing comes. A later drag that
        // crosses the window without a grab of its own (a press on the root window nobody
        // selects) exits it at once.
        let mut dragged_out = DraggedOut::default();
        pressed(&mut dragged_out, WINDOW);
        release(&mut dragged_out, false);
        assert!(leave(&mut dragged_out, WINDOW, NotifyMode::NORMAL, true));
    }

    #[test]
    fn a_release_with_another_button_held_keeps_the_grab() {
        let mut dragged_out = DraggedOut::default();
        pressed(&mut dragged_out, WINDOW);
        release(&mut dragged_out, true);
        assert!(!leave(&mut dragged_out, WINDOW, NotifyMode::NORMAL, true));
        // Dragged out, the last release keeps it for the grab's end.
        release(&mut dragged_out, false);
        assert!(leave(&mut dragged_out, WINDOW, NotifyMode::UNGRAB, false));
    }

    #[test]
    fn an_exit_leaves_the_window_the_drag_went_to_focused() {
        let mut focused = Some(OTHER);
        exited(&mut focused, WINDOW);
        assert_eq!(focused, Some(OTHER));
        exited(&mut focused, OTHER);
        assert_eq!(focused, None);
    }
}
