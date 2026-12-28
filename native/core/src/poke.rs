//! Tell the open app, the hub and the menu bar that something changed. No polling anywhere.

use crate::store::data_dir;
use std::{io::Read, os::unix::net::{UnixListener, UnixStream}, path::PathBuf, process::{Command, Stdio}};

fn sock(who: &str) -> PathBuf {
    data_dir().join(format!("{who}.sock"))
}

/// Best effort by design: nobody listening is the normal case.
pub fn poke() {
    for who in ["app", "hub"] {
        UnixStream::connect(sock(who)).ok();
    }
    bar();
}

pub fn bar() {
    let bin = "/opt/homebrew/bin/sketchybar";
    if std::env::var_os("TDX_DIR").is_none() && std::path::Path::new(bin).exists() {
        Command::new(bin).args(["--trigger", "teauxdeaux"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    }
}

/// Block this thread, calling `f` on every poke with whatever text came with it.
/// Returns immediately if another copy already owns the socket.
pub fn listen(who: &str, mut f: impl FnMut(String)) -> std::io::Result<()> {
    let path = sock(who);
    if UnixStream::connect(&path).is_ok() {
        return Err(std::io::ErrorKind::AddrInUse.into());
    }
    std::fs::remove_file(&path).ok();
    for c in UnixListener::bind(&path)?.incoming().flatten() {
        c.set_read_timeout(Some(std::time::Duration::from_millis(300))).ok();
        let mut s = String::new();
        c.take(4096).read_to_string(&mut s).ok();
        f(s);
    }
    Ok(())
}

/// Send the running app a command such as "show" or "open <id>". False if it isn't running.
pub fn tell_app(msg: &str) -> bool {
    use std::io::Write;
    UnixStream::connect(sock("app")).is_ok_and(|mut s| s.write_all(msg.as_bytes()).is_ok())
}
