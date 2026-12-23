use super::*;
use std::io::Read;
use wayland_client::{
    delegate_noop, event_created_child,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_seat::WlSeat},
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_device,
    ext_data_control_manager_v1::ExtDataControlManagerV1 as ExtManager,
    ext_data_control_offer_v1 as ext_offer,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_device,
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1 as WlrManager,
    zwlr_data_control_offer_v1 as wlr_offer,
};

#[derive(Default)]
struct State {
    ready: bool,
    finished: bool,
    pending: Option<(&'static str, UnixStream)>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore ExtManager);
delegate_noop!(State: ignore WlrManager);

type Formats = std::sync::Mutex<Vec<String>>;
// Both protocols deliver MIME offers followed by a selection event. Never read PRIMARY.
macro_rules! data_control {
    ($device:ident, $dev:ident, $offer:ident, $obj:ident) => {
        impl Dispatch<$offer::$obj, Formats> for State {
            fn event(_: &mut Self, _: &$offer::$obj, event: $offer::Event, formats: &Formats,
                _: &Connection, _: &QueueHandle<Self>) {
                if let $offer::Event::Offer { mime_type } = event {
                    formats.lock().unwrap().push(mime_type);
                }
            }
        }
        impl Dispatch<$device::$dev, ()> for State {
            event_created_child!(State, $device::$dev, [
                $device::EVT_DATA_OFFER_OPCODE => ($offer::$obj, Formats::default())
            ]);
            fn event(state: &mut Self, _: &$device::$dev, event: $device::Event, _: &(),
                _: &Connection, _: &QueueHandle<Self>) {
                match event {
                    $device::Event::Finished => state.finished = true,
                    $device::Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
                    $device::Event::Selection { id } => {
                        state.pending = None;
                        let Some(offer) = id else { return };
                        if state.ready {
                            let formats = offer.data::<Formats>().unwrap().lock().unwrap();
                            if let (Some(mime), Ok((read, write))) = (media_type(&formats), UnixStream::pair()) {
                                offer.receive(mime.into(), write.as_fd());
                                state.pending = Some((mime, read));
                            }
                        }
                        offer.destroy();
                    }
                    _ => {}
                }
            }
        }
    }
}

data_control!(
    ext_device,
    ExtDataControlDeviceV1,
    ext_offer,
    ExtDataControlOfferV1
);
data_control!(
    wlr_device,
    ZwlrDataControlDeviceV1,
    wlr_offer,
    ZwlrDataControlOfferV1
);

pub(super) fn run(stop: Option<UnixStream>) -> Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    if let Ok(manager) = globals.bind::<ExtManager, _, _>(&handle, 1..=1, ()) {
        if stop.is_some() {
            manager.get_data_device(&seat, &handle, ());
        }
    } else {
        let manager: WlrManager = globals.bind(&handle, 1..=1, ())?;
        if stop.is_some() {
            manager.get_data_device(&seat, &handle, ());
        }
    }
    let Some(stop) = stop else { return Ok(()) };
    // Ignore the initial snapshot, including anything copied while disabled.
    let mut state = State::default();
    queue.roundtrip(&mut state)?;
    state.ready = true;
    loop {
        queue.dispatch_pending(&mut state)?;
        ensure!(!state.finished, "clipboard device stopped");
        queue.flush()?;
        if let Some((mime, mut socket)) = state.pending.take() {
            if let Ok(data) = receive(&mut socket, &stop) {
                let _ = ingest(mime, &data, &stop);
            }
        }
        if let Some(guard) = queue.prepare_read() {
            if !wait(&conn, &stop, None)? {
                return Ok(());
            }
            guard.read()?;
        }
    }
}

fn receive(socket: &mut UnixStream, stop: &UnixStream) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let mut chunk = [0; 16384];
    let timeout = Timespec {
        tv_sec: 3,
        tv_nsec: 0,
    };
    while wait(socket, stop, Some(&timeout))? {
        let n = socket.read(&mut chunk)?;
        if n == 0 {
            return Ok(data);
        }
        ensure!(data.len() + n <= LIMIT, "clipboard payload too large");
        data.extend_from_slice(&chunk[..n]);
    }
    anyhow::bail!("clipboard disabled")
}
