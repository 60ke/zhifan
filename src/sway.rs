// xdg-toplevel cannot position a window. On Sway use its IPC only for this
// process's quick panel, never the separate history window or another client.
use crate::dock::Dock;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

pub fn available() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("SWAYSOCK").is_some()
}
fn request<T: serde::de::DeserializeOwned>(kind: u32, body: &str) -> Result<T> {
    let mut socket =
        UnixStream::connect(std::env::var_os("SWAYSOCK").context("Sway unavailable")?)?;
    socket.set_read_timeout(Some(Duration::from_millis(150)))?;
    socket.set_write_timeout(Some(Duration::from_millis(150)))?;
    socket.write_all(b"i3-ipc")?;
    socket.write_all(&(body.len() as u32).to_ne_bytes())?;
    socket.write_all(&kind.to_ne_bytes())?;
    socket.write_all(body.as_bytes())?;
    let mut header = [0; 14];
    socket.read_exact(&mut header)?;
    ensure!(
        &header[..6] == b"i3-ipc" && header[10..] == kind.to_ne_bytes(),
        "unexpected IPC response"
    );
    let len = u32::from_ne_bytes(header[6..10].try_into()?) as usize;
    ensure!(len <= 1024 * 1024, "oversized IPC response");
    let mut json = vec![0; len];
    socket.read_exact(&mut json)?;
    Ok(serde_json::from_slice(&json)?)
}

#[derive(Deserialize)]
struct Reply {
    success: bool,
}
fn command(action: &str) -> Result<()> {
    let pid = std::process::id();
    let replies: Vec<Reply> = request(
        0,
        &format!(r#"[pid={pid} app_id="^zhifan$" title="^知返$"] {action}"#),
    )?;
    ensure!(
        !replies.is_empty() && replies.iter().all(|r| r.success),
        "Sway 未找到知返面板"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Output {
    focused: bool,
    rect: Rect,
}
#[derive(Deserialize)]
struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

pub fn place(dock: &Dock, show: bool) -> Result<()> {
    let outputs: Vec<Output> = request(3, "")?;
    let rect = outputs
        .into_iter()
        .find(|o| o.focused)
        .context("no focused output")?
        .rect;
    let [dx, dy, width, height] = dock.rect(rect.width as f32, rect.height as f32);
    let (x, y) = (rect.x + dx.round() as i32, rect.y + dy.round() as i32);
    let reveal = if show {
        "move container to workspace current, focus, "
    } else {
        ""
    };
    command(&format!(
        "{reveal}floating enable, border none, resize set {width:.0} px {height:.0} px, move absolute position {x} px {y} px"
    ))
}

pub fn hide() -> Result<()> {
    command("move scratchpad")
}
