//! Opt-in, read-only LAN feed of the accessory snapshot for the phone app.
//! Runs only when %APPDATA%\Muelle\phone-token.txt holds 16+ characters.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Mutex, PoisonError, Weak};
use std::time::Duration;

use super::Shared;

const PORT: u16 = 47615;

/// Latest controller rows, published by the menu bar's controller watcher.
static CONTROLLERS: Mutex<Vec<serde_json::Value>> = Mutex::new(Vec::new());

pub(crate) fn publish_controllers(rows: Vec<serde_json::Value>) {
    *CONTROLLERS.lock().unwrap_or_else(PoisonError::into_inner) = rows;
}

pub(super) fn serve(shared: Weak<Shared>) {
    let Some(dir) = std::env::var_os("APPDATA") else {
        return;
    };
    let path = std::path::Path::new(&dir)
        .join("Muelle")
        .join("phone-token.txt");
    let Ok(token) = std::fs::read_to_string(path) else {
        return;
    };
    let token = token.trim().to_owned();
    if token.len() < 16 {
        return;
    }
    std::thread::spawn(move || {
        let mut listener = None;
        // Ends when the monitor that owns `shared` is dropped.
        while let Some(shared) = shared.upgrade() {
            if listener.is_none() {
                listener = TcpListener::bind(("0.0.0.0", PORT))
                    .and_then(|l| l.set_nonblocking(true).map(|()| l))
                    .ok();
            }
            if let Some(Ok((stream, _))) = listener.as_ref().map(TcpListener::accept) {
                let snapshot = shared
                    .snapshot
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                if let Ok(mut body) = serde_json::to_value(&*snapshot) {
                    if let Some(devices) = body["devices"].as_array_mut() {
                        let rows = CONTROLLERS.lock().unwrap_or_else(PoisonError::into_inner);
                        devices.extend(rows.iter().cloned());
                    }
                    let _ = reply(stream, &token, &body.to_string());
                }
            } else {
                drop(shared);
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    });
}

fn reply(mut stream: TcpStream, token: &str, body: &str) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let wanted = format!("Authorization: Bearer {token}");
    let mut ok = false;
    for line in BufReader::new((&stream).take(4096)).lines() {
        let line = line?;
        if line.is_empty() {
            break;
        }
        ok |= line == wanted;
    }
    let (status, body) = if ok {
        ("200 OK", body)
    } else {
        ("401 Unauthorized", "")
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
