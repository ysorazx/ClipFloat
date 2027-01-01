//! Complete user-space uninstallation for ClipFloat (daemon stop, footprint cleanup, multi-DE hotkeys).

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::{get_socket_path, home_dir};
use crate::hotkey_manager::unregister_all_desktop_hotkeys;

#[derive(Debug, Clone)]
pub struct UninstallPaths {
    pub bin_dir: PathBuf,
    pub autostart_file: PathBuf,
    pub data_dir: PathBuf,
    pub socket_paths: Vec<PathBuf>,
    pub config_home: PathBuf,
    pub home_dir: PathBuf,
}

impl UninstallPaths {
    pub fn from_env() -> Self {
        let home = home_dir();
        let config_home = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let data_base = env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("share"));

        Self {
            bin_dir: home.join(".local").join("bin"),
            autostart_file: config_home.join("autostart").join("clipfloat.desktop"),
            data_dir: data_base.join("clipfloat"),
            socket_paths: vec![get_socket_path()],
            config_home,
            home_dir: home,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UninstallReport {
    pub daemon_stopped: bool,
    pub removed_files: Vec<PathBuf>,
    pub removed_dirs: Vec<PathBuf>,
    pub cleaned_hotkeys: Vec<String>,
    pub errors: Vec<String>,
}

fn send_ipc_to_socket(sock: &Path, cmd: &str, timeout_ms: u64) -> Option<String> {
    if !sock.exists() {
        return None;
    }
    let mut stream = UnixStream::connect(sock).ok()?;
    let dur = Some(Duration::from_millis(timeout_ms));
    let _ = stream.set_read_timeout(dur);
    let _ = stream.set_write_timeout(dur);
    stream
        .write_all(format!("{}\n", cmd.trim()).as_bytes())
        .ok()?;
    let mut buf = [0u8; 512];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => Some(String::from_utf8_lossy(&buf[..n]).trim().to_string()),
        Ok(_) => Some(String::new()),
        Err(_) => None,
    }
}

fn parse_status_pid(status: &str) -> Option<libc::pid_t> {
    for tok in status.split_whitespace() {
        if let Some(val) = tok.strip_prefix("pid=") {
            if let Ok(pid) = val.parse::<libc::pid_t>() {
                if pid > 0 {
                    return Some(pid);
                }
            }
        }
    }
    None
}

fn is_pid_alive(pid: libc::pid_t) -> bool {
    if pid <= 0 {
        return false;
    }
    let rc = unsafe { libc::kill(pid, 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn remove_file_if_present(path: &Path, report: &mut UninstallReport) {
    if fs::symlink_metadata(path).is_err() {
        return;
    }
    match fs::remove_file(path) {
        Ok(()) => report.removed_files.push(path.to_path_buf()),
        Err(e) => report
            .errors
            .push(format!("failed to remove {}: {e}", path.display())),
    }
}

pub fn perform_uninstall(paths: &UninstallPaths, stop_running_daemon: bool) -> UninstallReport {
    let mut report = UninstallReport::default();

    // 1. Stop any running daemon cleanly via IPC, waiting for both socket & process exit
    if stop_running_daemon {
        let self_pid = std::process::id() as libc::pid_t;
        for sock in &paths.socket_paths {
            if fs::symlink_metadata(sock).is_err() {
                continue;
            }
            let pid_opt = send_ipc_to_socket(sock, "status", 400)
                .as_deref()
                .and_then(parse_status_pid)
                .filter(|&p| p != self_pid);

            let stop_sent = send_ipc_to_socket(sock, "stop", 400).is_some();
            if stop_sent {
                report.daemon_stopped = true;
            }

            let start = Instant::now();
            let mut sent_sigterm = false;
            loop {
                let sock_gone = fs::symlink_metadata(sock).is_err();
                let proc_gone = pid_opt.map(|p| !is_pid_alive(p)).unwrap_or(true);
                if sock_gone && proc_gone {
                    if pid_opt.is_some() {
                        report.daemon_stopped = true;
                    }
                    break;
                }
                let elapsed = start.elapsed();
                if !sent_sigterm && elapsed >= Duration::from_millis(1000) {
                    if let Some(pid) = pid_opt {
                        if is_pid_alive(pid) {
                            unsafe {
                                libc::kill(pid, libc::SIGTERM);
                            }
                            report.daemon_stopped = true;
                        }
                    }
                    sent_sigterm = true;
                }
                if elapsed >= Duration::from_millis(2000) {
                    break;
                }
                thread::sleep(Duration::from_millis(40));
            }
        }
    }

    // 2. Remove installed binaries and any staging .new files (never remove bin_dir itself)
    remove_file_if_present(&paths.bin_dir.join("clipfloat"), &mut report);
    remove_file_if_present(&paths.bin_dir.join("clipfloat-trigger"), &mut report);
    if let Ok(entries) = fs::read_dir(&paths.bin_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_s = name.to_string_lossy();
            if (name_s.starts_with("clipfloat") || name_s.starts_with(".clipfloat"))
                && name_s.ends_with(".new")
            {
                remove_file_if_present(&entry.path(), &mut report);
            }
        }
    }

    // 3. Remove login autostart entry
    remove_file_if_present(&paths.autostart_file, &mut report);

    // 4. Remove data/DB/cache/config/logs/fonts/tray/version directory recursively
    if fs::symlink_metadata(&paths.data_dir).is_ok() {
        match fs::remove_dir_all(&paths.data_dir) {
            Ok(()) => report.removed_dirs.push(paths.data_dir.clone()),
            Err(e) => report
                .errors
                .push(format!("failed to remove {}: {e}", paths.data_dir.display())),
        }
    }

    // 5. Remove any remaining IPC socket files
    for sock in &paths.socket_paths {
        remove_file_if_present(sock, &mut report);
    }

    // 6. Remove registered desktop hotkeys across DEs/WMs
    report.cleaned_hotkeys = unregister_all_desktop_hotkeys(&paths.home_dir, &paths.config_home);

    report
}
