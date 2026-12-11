//! Completion sound playback via `rodio` (embedded WAV, offline, zero runtime assets).
//!
//! Ported 1:1 from `src-tauri/src/tauri_commands/sound.rs`.

use std::io::Cursor;

use rodio::{Decoder, OutputStream, Sink};

const COMPLETION_SOUND: &[u8] = include_bytes!("../../../src/assets/sounds/chime.wav");

/// Plays the completion sound on a background thread so the audio stream stays alive until done.
pub fn play_completion_sound() {
    std::thread::spawn(|| {
        let result = (|| -> Result<(), String> {
            let (_stream, stream_handle) =
                OutputStream::try_default().map_err(|err| err.to_string())?;
            let sink = Sink::try_new(&stream_handle).map_err(|err| err.to_string())?;
            let source =
                Decoder::new(Cursor::new(COMPLETION_SOUND)).map_err(|err| err.to_string())?;
            sink.append(source);
            sink.sleep_until_end();
            Ok(())
        })();
        if let Err(err) = result {
            log::error!("[sound] Failed to play the completion sound: {}", err);
        }
    });
}
