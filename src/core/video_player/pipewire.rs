//! Optional Linux audio output. A connected daemon might have no active sink,
//! so require a real buffer request before selecting PipeWire for playback.
use super::{AudioRenderer, AUDIO_SAMPLE_RATE};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::Duration;

unsafe extern "C" {
    fn compresso_pw_open(
        rate: u32,
        render: unsafe extern "C" fn(*mut c_void, *mut f32, usize),
        user: *mut c_void,
    ) -> *mut c_void;
    fn compresso_pw_close(stream: *mut c_void);
}

struct Callback {
    renderer: AudioRenderer,
    ready: Option<SyncSender<()>>,
}

unsafe extern "C" fn render(user: *mut c_void, samples: *mut f32, count: usize) {
    // SAFETY: The loop serializes process events. The mapped buffer contains
    // count interleaved f32 samples and is requeued after we return.
    let callback = unsafe { &mut *user.cast::<Callback>() };
    let out = unsafe { std::slice::from_raw_parts_mut(samples, count) };
    callback.renderer.fill(out);
    if let Some(ready) = callback.ready.take() {
        let _ = ready.try_send(());
    }
}

pub(super) struct Stream {
    handle: NonNull<c_void>,
    callback: NonNull<Callback>,
}

impl Stream {
    pub(super) fn open(renderer: AudioRenderer) -> Option<Self> {
        let (ready, started) = sync_channel(1);
        let callback = NonNull::from(Box::leak(Box::new(Callback {
            renderer,
            ready: Some(ready),
        })));
        // SAFETY: The loop gets exclusive access to the stable allocation.
        // On failure no thread is running. On success Drop joins it first.
        let handle =
            unsafe { compresso_pw_open(AUDIO_SAMPLE_RATE, render, callback.as_ptr().cast()) };
        let Some(handle) = NonNull::new(handle) else {
            unsafe { drop(Box::from_raw(callback.as_ptr())) };
            return None;
        };
        let stream = Self { handle, callback };
        started.recv_timeout(Duration::from_millis(400)).ok()?;
        Some(stream)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: No callback can run after close returns.
        unsafe {
            compresso_pw_close(self.handle.as_ptr());
            drop(Box::from_raw(self.callback.as_ptr()));
        }
    }
}
