//! Complete user-space uninstallation for ClipFloat (daemon stop, legacy process kill, footprint cleanup, multi-DE hotkeys).

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::{get_clipfloat_home, get_legacy_data_dir, get_socket_path, home_dir};
use crate::hotkey_manager::unregister_all_desktop_hotkeys;

#[derive(Debug, Clone)]
pub struct UninstallPaths {
    pub bin_dir: PathBuf,
    pub autostart_file: PathBuf,
    pub data_dir: PathBuf,
    pub extra_dirs: Vec<PathBuf>,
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
        let cf_home = get_clipfloat_home();
        let legacy_data = get_legacy_data_dir();
        let mut extra_dirs = Vec::new();
        if legacy_data != cf_home {
            extra_dirs.push(legacy_data);
        }

        let mut socket_paths = vec![get_socket_path()];
        let uid = unsafe { libc::getuid() };
        let tmp_sock = PathBuf::from(format!("/tmp/clipfloat-{uid}.sock"));
        if !socket_paths.contains(&tmp_sock) {
            socket_paths.push(tmp_sock);
        }

        Self {
            bin_dir: home.join(".local").join("bin"),
            autostart_file: config_home.join("autostart").join("clipfloat.desktop"),
            data_dir: cf_home,
            extra_dirs,
            socket_paths,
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

/// Returns `true` if the NUL-split `/proc/<pid>/cmdline` argv belongs to a running
/// ClipFloat daemon/trigger (native Rust v4.x OR legacy Python v1.x/v2.x/v3.x).
pub fn cmdline_is_clipfloat_process(argv: &[String]) -> bool {
    if argv.is_empty() {
        return false;
    }
    let exe_base = Path::new(&argv[0])
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Never touch shells, build tools, editors, or test harnesses
    if matches!(
        exe_base.as_str(),
        "sh" | "bash" | "dash" | "zsh" | "fish" | "cargo" | "rustc" | "git" | "grep" | "rg"
    ) || exe_base.contains("integration_and_stress")
        || exe_base.contains("ui_interactive_test")
    {
        return false;
    }

    if argv.iter().any(|a| a == "--uninstall" || a == "--stop") {
        return false;
    }

    // Native Rust/C ClipFloat daemon or trigger
    if exe_base == "clipfloat-trigger" {
        return true;
    }
    if exe_base == "clipfloat" {
        if argv.len() == 1 {
            return true;
        }
        return argv.iter().skip(1).any(|a| {
            matches!(
                a.as_str(),
                "--daemon" | "--toggle" | "--show" | "--dump" | "--quick-dump" | "--show-dump"
            )
        });
    }

    // Legacy Python ClipFloat (v1.x / v2.x / v3.x): python3 -m clipfloat.main ... or .../clipfloat/main.py
    if exe_base.starts_with("python") {
        for arg in argv.iter().skip(1) {
            if arg == "clipfloat.main"
                || arg.ends_with("/clipfloat/main.py")
                || arg == "clipfloat/main.py"
            {
                return true;
            }
        }
    }

    false
}

fn ancestor_pids() -> HashSet<libc::pid_t> {
    let mut set = HashSet::new();
    let mut cur = std::process::id() as libc::pid_t;
    for _ in 0..64 {
        if cur <= 1 || !set.insert(cur) {
            break;
        }
        let Ok(stat) = fs::read_to_string(format!("/proc/{cur}/stat")) else {
            break;
        };
        let Some(rparen) = stat.rfind(')') else {
            break;
        };
        let rest = stat[rparen + 1..].trim();
        let mut fields = rest.split_whitespace();
        let _state = fields.next();
        let Some(ppid_s) = fields.next() else {
            break;
        };
        let Ok(ppid) = ppid_s.parse::<libc::pid_t>() else {
            break;
        };
        cur = ppid;
    }
    set
}

fn proc_matches_home(pid: libc::pid_t, home: &Path, argv: &[String]) -> bool {
    let home_s = home.to_string_lossy();
    if argv.iter().any(|a| a.contains(home_s.as_ref())) {
        return true;
    }
    if let Ok(env_bytes) = fs::read(format!("/proc/{pid}/environ")) {
        let needle = format!("HOME={home_s}");
        for entry in env_bytes.split(|&b| b == 0) {
            if entry == needle.as_bytes() {
                return true;
            }
        }
    }
    false
}

fn scan_running_clipfloat_pids(home_filter: Option<&Path>) -> Vec<libc::pid_t> {
    let my_uid = unsafe { libc::getuid() };
    let protected = ancestor_pids();
    let mut found = Vec::new();

    let Ok(entries) = fs::read_dir("/proc") else {
        return found;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(name_s) = fname.to_str() else {
            continue;
        };
        let Ok(pid) = name_s.parse::<libc::pid_t>() else {
            continue;
        };
        if pid <= 1 || protected.contains(&pid) {
            continue;
        }
        let proc_dir = entry.path();
        let Ok(meta) = fs::metadata(&proc_dir) else {
            continue;
        };
        if meta.uid() != my_uid {
            continue;
        }
        let Ok(raw_cmd) = fs::read(proc_dir.join("cmdline")) else {
            continue;
        };
        if raw_cmd.is_empty() {
            continue;
        }
        let argv: Vec<String> = raw_cmd
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        if !cmdline_is_clipfloat_process(&argv) {
            continue;
        }
        if let Some(h) = home_filter {
            if !proc_matches_home(pid, h, &argv) {
                continue;
            }
        }
        found.push(pid);
    }
    found
}

/// Gracefully stop and (if stubborn/hung/legacy-broken) SIGTERM -> SIGKILL all ClipFloat daemons.
/// When `scan_proc` is true, scans `/proc` for both Rust `clipfloat --daemon` and legacy Python
/// `clipfloat.main` processes (optionally scoped to `home_filter` for isolated test runs).
pub fn kill_clipfloat_processes(
    socket_paths: &[PathBuf],
    scan_proc: bool,
    home_filter: Option<&Path>,
) -> bool {
    let protected = ancestor_pids();
    let mut stopped_any = false;
    let mut tracked_pids: HashSet<libc::pid_t> = HashSet::new();

    // 1. Graceful IPC stop across all candidate sockets
    for sock in socket_paths {
        if fs::symlink_metadata(sock).is_err() {
            continue;
        }
        if let Some(pid) = send_ipc_to_socket(sock, "status", 400)
            .as_deref()
            .and_then(parse_status_pid)
        {
            if !protected.contains(&pid) {
                tracked_pids.insert(pid);
            }
        }
        if send_ipc_to_socket(sock, "stop", 400).is_some() {
            stopped_any = true;
        }
    }

    // 2. Discover any orphaned, frozen, or legacy Python ClipFloat daemons via /proc
    if scan_proc {
        for pid in scan_running_clipfloat_pids(home_filter) {
            tracked_pids.insert(pid);
        }
    }

    // 3. Wait for graceful shutdown -> escalate to SIGTERM -> escalate to SIGKILL
    let start = Instant::now();
    let mut sent_sigterm = false;
    let mut sent_sigkill = false;

    loop {
        let socks_gone = socket_paths
            .iter()
            .all(|s| fs::symlink_metadata(s).is_err());
        let alive: Vec<libc::pid_t> = tracked_pids
            .iter()
            .copied()
            .filter(|&p| is_pid_alive(p))
            .collect();

        if alive.is_empty() && (socks_gone || !stopped_any) {
            if !tracked_pids.is_empty() {
                stopped_any = true;
            }
            break;
        }

        let elapsed = start.elapsed();
        if !sent_sigterm && elapsed >= Duration::from_millis(900) {
            for &pid in &alive {
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                }
                stopped_any = true;
            }
            sent_sigterm = true;
        } else if !sent_sigkill && elapsed >= Duration::from_millis(1900) {
            for &pid in &alive {
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                }
                stopped_any = true;
            }
            sent_sigkill = true;
        }

        if elapsed >= Duration::from_millis(2400) {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }

    stopped_any
}

fn make_tree_writable(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(md) = fs::symlink_metadata(root) {
        if md.file_type().is_symlink() {
            return;
        }
        let mode = md.permissions().mode();
        if (mode & 0o200) == 0 {
            let _ = fs::set_permissions(root, fs::Permissions::from_mode(mode | 0o200));
        }
        if md.is_dir() {
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.flatten() {
                    make_tree_writable(&entry.path());
                }
            }
        }
    }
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
    perform_uninstall_with_options(paths, stop_running_daemon, false, None)
}

pub fn perform_uninstall_with_options(
    paths: &UninstallPaths,
    stop_running_daemon: bool,
    scan_proc: bool,
    home_filter: Option<&Path>,
) -> UninstallReport {
    perform_uninstall_full(
        paths,
        stop_running_daemon,
        scan_proc,
        home_filter,
        home_filter.is_none(),
    )
}

pub fn perform_uninstall_full(
    paths: &UninstallPaths,
    stop_running_daemon: bool,
    scan_proc: bool,
    home_filter: Option<&Path>,
    clean_desktop_hotkeys: bool,
) -> UninstallReport {
    let mut report = UninstallReport::default();

    // 1. Stop any running ClipFloat daemon (IPC + optional /proc sweep for legacy Python & stubborn daemons)
    if stop_running_daemon {
        report.daemon_stopped =
            kill_clipfloat_processes(&paths.socket_paths, scan_proc, home_filter);
    }

    // 2. Remove installed binaries, staging .new files, and any stale ~/.cargo/bin copies (never remove bin_dir itself)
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
    let cargo_bin = paths.home_dir.join(".cargo").join("bin");
    remove_file_if_present(&cargo_bin.join("clipfloat"), &mut report);
    remove_file_if_present(&cargo_bin.join("clipfloat-trigger"), &mut report);

    // 3. Remove login autostart entry
    remove_file_if_present(&paths.autostart_file, &mut report);

    // 4. Remove ~/.ClipFloat (and any legacy ~/.local/share/clipfloat) recursively
    let mut dirs_to_wipe: Vec<&PathBuf> = vec![&paths.data_dir];
    for extra in &paths.extra_dirs {
        if extra != &paths.data_dir {
            dirs_to_wipe.push(extra);
        }
    }
    for dir in dirs_to_wipe {
        if fs::symlink_metadata(dir).is_ok() {
            make_tree_writable(dir);
            match fs::remove_dir_all(dir) {
                Ok(()) => report.removed_dirs.push(dir.clone()),
                Err(e) => report
                    .errors
                    .push(format!("failed to remove {}: {e}", dir.display())),
            }
        }
    }

    // 5. Remove any remaining IPC socket files
    for sock in &paths.socket_paths {
        remove_file_if_present(sock, &mut report);
    }

    // 6. Remove registered desktop hotkeys across DEs/WMs (skipped in isolated home-scoped runs)
    if clean_desktop_hotkeys {
        report.cleaned_hotkeys = unregister_all_desktop_hotkeys(&paths.home_dir, &paths.config_home);
    }

    report
}
