//! One Sidelight at a time. The copy running listens on a port of this computer's own (written to `relaunch.port`
//! in the data folder); a second start finds it there, asks it to show its window, and quits.
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;

const SHOW: &[u8] = b"show";

fn port_file() -> PathBuf {
    crate::defaults::get_data_path().join("relaunch.port")
}

/// What the single-instance lock is held on: Sidelight's name on Windows and Linux; on the Mac a file in the data
/// folder, so a test copy with a data folder of its own can run beside the real one.
pub(crate) fn lock_name() -> String {
    if cfg!(target_os = "macos") {
        let lock = crate::defaults::get_data_path().join("single-instance.lock");
        lock.to_string_lossy().into_owned()
    } else {
        crate::APP_NAME.to_string()
    }
}

/// Asks the copy already running to show its window.
pub(crate) fn wake_running_copy() -> Result<(), String> {
    let port = std::fs::read_to_string(port_file()).map_err(|e| format!("read port: {e}"))?;
    let port: u16 = port
        .trim()
        .parse()
        .map_err(|e| format!("parse port: {e}"))?;
    let mut running =
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(|e| format!("connect: {e}"))?;
    running
        .write_all(SHOW)
        .map_err(|e| format!("send signal: {e}"))
}

/// Listens for later starts on a thread of its own, calling `show` for each.
pub(crate) fn listen(show: impl Fn() + Send + 'static) -> Result<(), String> {
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| format!("bind listener: {e}"))?;
    let address = listener
        .local_addr()
        .map_err(|e| format!("resolve listener addr: {e}"))?;
    std::fs::write(port_file(), address.port().to_string())
        .map_err(|e| format!("write port: {e}"))?;
    std::thread::spawn(move || {
        for caller in listener.incoming() {
            let mut caller = match caller {
                Ok(caller) => caller,
                Err(e) => {
                    log::warn!("Relaunch listener stopped: {e}");
                    return;
                }
            };
            let mut said = [0; 16];
            match caller.read(&mut said) {
                Ok(n) if said[..n].starts_with(SHOW) && n > 0 => show(),
                Ok(_) => {}
                Err(e) => log::warn!("Failed to read relaunch signal: {e}"),
            }
        }
    });
    Ok(())
}
