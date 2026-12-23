use super::*;
use clipboard_rs::{Clipboard, ClipboardContext};
use x11rb::{
    connection::Connection,
    protocol::{
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::ConnectionExt as _,
        Event,
    },
};

// clipboard-rs owns a helper thread. Reuse one reader across toggles.
static READER: LazyLock<std::sync::Mutex<Option<ClipboardContext>>> =
    LazyLock::new(|| std::sync::Mutex::new(None));

pub(super) fn run(stop: Option<UnixStream>) -> Result<()> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let version = conn.xfixes_query_version(5, 0)?.reply()?;
    ensure!(
        version.major_version >= 1,
        "XFixes selection events unavailable"
    );
    let selection = conn.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    let Some(stop) = stop else { return Ok(()) };
    conn.xfixes_select_selection_input(root, selection, SelectionEventMask::SET_SELECTION_OWNER)?
        .check()?;
    let mut reader = READER.lock().unwrap();
    if reader.is_none() {
        *reader = Some(ClipboardContext::new().map_err(|e| anyhow::anyhow!("{e}"))?);
    }
    let reader = reader.as_ref().unwrap();
    loop {
        let mut latest = None;
        while let Some(event) = conn.poll_for_event()? {
            if let Event::XfixesSelectionNotify(e) = event {
                latest = Some(e.owner);
            }
        }
        if cancelled(&stop) {
            return Ok(());
        }
        if let Some(owner) = latest.filter(|id| *id != 0) {
            let Ok(formats) = reader.available_formats() else {
                continue;
            };
            let Some(mime) = media_type(&formats) else {
                continue;
            };
            let Ok(data) = reader.get_buffer(mime) else {
                continue;
            };
            if conn.get_selection_owner(selection)?.reply()?.owner == owner {
                let _ = ingest(mime, &data, &stop);
            }
            continue;
        }
        if !wait(conn.stream(), &stop, None)? {
            return Ok(());
        }
    }
}
