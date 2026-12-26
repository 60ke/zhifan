// One graphical client per data directory. MCP clients never take this lock.
// The datagram protocol carries only a window choice, never clipboard data or input events.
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

pub fn acquire(database: &Path, history: bool) -> Result<Option<async_channel::Receiver<bool>>> {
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
            for retry in 0..10 {
                match client.send_to(&[u8::from(history)], &path) {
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
        let mut message = [0; 2];
        while let Ok(size) = socket.recv(&mut message) {
            if size == 1 && message[0] <= 1 && tx.send_blocking(message[0] == 1).is_err() {
                break;
            }
        }
    });
    Ok(Some(rx))
}
