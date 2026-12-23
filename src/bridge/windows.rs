//! Forward Explorer launches to the running desktop process, independently
//! of the CLI protocol and scoped to this user's application data directory.
use std::sync::mpsc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

use crate::core::{host, paths};

fn pipe_name() -> String {
    use sha2::{Digest, Sha256};
    let profile = paths::app_data_dir().unwrap_or_else(std::env::temp_dir);
    let id = Sha256::digest(profile.as_os_str().as_encoded_bytes());
    format!(r"\\.\pipe\compresso-window-{id:x}")
}

pub fn try_forward_to_running_instance(paths: &[String]) -> bool {
    host::runtime().block_on(async {
        let Ok(mut pipe) = ClientOptions::new().open(pipe_name()) else {
            return false;
        };
        if paths.is_empty()
            && (crate::sys::cli_server::is_background_launch()
                || std::env::args().any(|arg| arg == crate::sys::login_item::OPENED_AT_LOGIN_ARG))
        {
            return true;
        }
        let Ok(mut message) = serde_json::to_vec(paths) else {
            return false;
        };
        message.push(b'\n');
        let send = async {
            pipe.write_all(&message).await?;
            pipe.read_u8().await
        };
        matches!(
            tokio::time::timeout(Duration::from_secs(3), send).await,
            Ok(Ok(1))
        )
    })
}

pub fn start_single_instance_listener() -> Option<mpsc::Receiver<(Vec<String>, bool)>> {
    let _guard = host::runtime().enter();
    let name = pipe_name();
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&name)
        .map_err(|err| log::warn!("Window forwarding unavailable: {err}"))
        .ok()?;
    let (tx, rx) = mpsc::channel();
    host::spawn(async move {
        loop {
            if let Err(err) = server.connect().await {
                log::warn!("Window forwarding stopped: {err}");
                break;
            }
            let connected = server;
            server = match ServerOptions::new()
                .reject_remote_clients(true)
                .create(&name)
            {
                Ok(next) => next,
                Err(err) => {
                    log::warn!("Window forwarding stopped: {err}");
                    break;
                }
            };
            let tx = tx.clone();
            host::spawn(async move {
                let mut pipe = BufReader::new(connected);
                let mut message = String::new();
                let mut read = (&mut pipe).take(1024 * 1024);
                if let Ok(Ok(_)) =
                    tokio::time::timeout(Duration::from_secs(3), read.read_line(&mut message)).await
                {
                    if let Ok(paths) = serde_json::from_str::<Vec<String>>(&message) {
                        if tx.send((paths, true)).is_ok() {
                            let _ = pipe.get_mut().write_u8(1).await;
                        }
                    }
                }
            });
        }
    });
    Some(rx)
}
