//! Ultra-fast (<1 ms) pure-Rust Unix socket trigger binary for ClipFloat.
//!
//! Commands:
//!   toggle      — Toggle popup at mouse cursor
//!   show        — Show popup at mouse cursor
//!   dump        — Open Dump Everything drawer
//!   quick-dump  — Instantly dump & paste everything (or pop next FIFO Paste Queue item)
//!   paste-next  — Pop & paste next FIFO Paste Queue item
//!   status      — Print daemon status
//!   stop        — Stop daemon

use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

fn build_socket_path() -> PathBuf {
    if let Ok(rt) = env::var("XDG_RUNTIME_DIR") {
        if !rt.is_empty() {
            let p = PathBuf::from(&rt);
            if p.is_dir() {
                return p.join("clipfloat.sock");
            }
        }
    }
    let uid = unsafe { libc::getuid() };
    PathBuf::from(format!("/tmp/clipfloat-{uid}.sock"))
}

fn send_command(sock_path: &PathBuf, cmd: &str) -> Option<String> {
    let mut stream = UnixStream::connect(sock_path).ok()?;
    let timeout = Some(Duration::from_millis(350));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    stream.write_all(format!("{cmd}\n").as_bytes()).ok()?;
    let mut buf = [0u8; 256];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => Some(String::from_utf8_lossy(&buf[..n]).to_string()),
        Ok(_) => Some(String::new()),
        Err(_) => None,
    }
}

fn spawn_daemon(cmd: &str) {
    let bin_path = env::var("CLIPFLOAT_HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join("bin/clipfloat"))
        .filter(|p| p.exists())
        .or_else(|| {
            env::var("HOME")
                .ok()
                .filter(|h| !h.is_empty())
                .map(|h| PathBuf::from(h).join(".ClipFloat/bin/clipfloat"))
                .filter(|p| p.exists())
        })
        .or_else(|| {
            env::var("HOME")
                .ok()
                .filter(|h| !h.is_empty())
                .map(|h| PathBuf::from(h).join(".local/bin/clipfloat"))
                .filter(|p| p.exists())
        })
        .unwrap_or_else(|| PathBuf::from("clipfloat"));

    let flag = match cmd {
        "dump" => "--show-dump",
        "quick-dump" => "--quick-dump",
        _ => "--show",
    };

    let mut c = Command::new(&bin_path);
    c.args(["--daemon", flag])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let _ = c.spawn();
}

fn main() {
    let cmd = env::args()
        .nth(1)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "toggle".to_string());
    let sock_path = build_socket_path();

    if let Some(reply) = send_command(&sock_path, &cmd) {
        if cmd == "status" && !reply.is_empty() {
            print!("{reply}");
        }
        std::process::exit(0);
    }

    if matches!(cmd.as_str(), "toggle" | "show" | "dump" | "quick-dump") {
        spawn_daemon(&cmd);
        std::process::exit(0);
    }

    if cmd == "status" {
        println!("stopped");
        std::process::exit(1);
    }

    std::process::exit(1);
}
