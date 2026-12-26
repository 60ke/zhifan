// One graphical client per data directory. MCP clients never take this lock.
// The datagram protocol carries a window choice and optional desktop activation token, never clipboard data or input events.
use super::Launch;
use anyhow::{Result, ensure};
use std::{
    fs::{File, TryLockError},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::UnixDatagram,
    },
    path::Path,
    time::Duration,
};

const MAX_TOKEN: usize = 4096;

pub struct Request {
    pub mode: Launch,
    pub token: Option<String>,
}
impl Request {
    pub fn new(mode: Launch) -> Self {
        let token = std::env::var("XDG_ACTIVATION_TOKEN")
            .ok()
            .filter(|v| valid(v));
        Self { mode, token }
    }
    fn encode(&self) -> Vec<u8> {
        let mut data = vec![self.mode as u8];
        if let Some(token) = &self.token {
            data.extend_from_slice(token.as_bytes());
        }
        data
    }
    fn decode(data: &[u8]) -> Option<Self> {
        let (id, bytes) = data.split_first()?;
        let mode = match *id {
            0 => Launch::Panel,
            1 => Launch::History,
            2 => Launch::Summon,
            _ => return None,
        };
        let token = std::str::from_utf8(bytes).ok()?;
        if token.is_empty() {
            Some(Self { mode, token: None })
        } else if valid(token) {
            Some(Self {
                mode,
                token: Some(token.into()),
            })
        } else {
            None
        }
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_TOKEN && !s.chars().any(char::is_control)
}

pub fn acquire(
    database: &Path,
    request: &Request,
) -> Result<Option<async_channel::Receiver<Request>>> {
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(database.with_file_name("desktop.lock"))?;
    let path = database.with_file_name("desktop.sock");
    match lock.try_lock() {
        Err(TryLockError::WouldBlock) => {
            let client = UnixDatagram::unbound()?;
            client.set_write_timeout(Some(Duration::from_millis(200)))?;
            let data = request.encode();
            for retry in 0..10 {
                match client.send_to(&data, &path) {
                    Ok(_) => return Ok(None),
                    Err(e) if retry == 9 => return Err(e.into()),
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
            unreachable!()
        }
        Err(TryLockError::Error(e)) => return Err(e.into()),
        Ok(()) => {}
    }
    if let Ok(info) = path.symlink_metadata() {
        ensure!(info.file_type().is_socket(), "已有同名非套接字文件");
        std::fs::remove_file(&path)?;
    }
    let socket = UnixDatagram::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let (tx, rx) = async_channel::bounded(8);
    std::thread::spawn(move || {
        let _lock = lock;
        let mut message = [0; MAX_TOKEN + 2];
        while let Ok(size) = socket.recv(&mut message) {
            let Some(request) = Request::decode(&message[..size]) else {
                continue;
            };
            if tx.send_blocking(request).is_err() {
                break;
            }
        }
    });
    Ok(Some(rx))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_protocol() {
        for mode in [Launch::Panel, Launch::History, Launch::Summon] {
            for token in [
                None,
                Some("launcher-123".to_string()),
                Some("x".repeat(MAX_TOKEN)),
            ] {
                let request = Request { mode, token };
                let received = Request::decode(&request.encode()).unwrap();
                assert!(received.mode == request.mode);
                assert_eq!(received.token, request.token);
            }
        }
        for bad in [
            &[][..],
            &[3],
            &[1, 0],
            &[0, 255],
            &[2, 10],
            &[1; MAX_TOKEN + 2],
        ] {
            assert!(Request::decode(bad).is_none());
        }
    }
}
