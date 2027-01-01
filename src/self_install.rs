//! Pure-Rust user-space self-installer for ClipFloat.
//!
//! Installs ClipFloat cleanly inside hidden `~/.ClipFloat/` (`bin/`, `config.json`, `history.db`,
//! caches, logs), exposes symlinks in `~/.local/bin/`, sets up login autostart & desktop hotkeys,
//! detects and cleanly removes any older v1/v2/v3 Python or v4 Rust installation, and launches the
//! background daemon.

use std::env;
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::config::{
    get_clipfloat_home, get_install_bin_dir, get_legacy_data_dir, get_socket_path, home_dir,
    ClipFloatConfig,
};
use crate::daemon::send_ipc_command;
use crate::hotkey_manager::{
    install_autostart_entry, register_dump_hotkey, register_gnome_hotkey,
};
use crate::uninstall::{perform_uninstall_full, UninstallPaths};
use crate::updater::write_local_version_info;
use crate::{BUILD_GIT_SHA, VERSION};

#[cfg(clipfloat_has_embedded_trigger)]
static EMBEDDED_TRIGGER_BIN: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/embedded_trigger.bin"));

/// Returns `true` when this binary contains an embedded native `clipfloat-trigger` executable
/// (true single-file standalone release build).
pub fn has_embedded_trigger() -> bool {
    #[cfg(clipfloat_has_embedded_trigger)]
    {
        EMBEDDED_TRIGGER_BIN.len() >= 4 && &EMBEDDED_TRIGGER_BIN[..4] == b"\x7fELF"
    }
    #[cfg(not(clipfloat_has_embedded_trigger))]
    {
        false
    }
}

/// Extract the embedded native `clipfloat-trigger` binary to `dest` (`0o755`, atomic rename).
/// Returns `Ok(true)` if embedded binary was written, `Ok(false)` if not embedded in this build.
pub fn extract_embedded_trigger(dest: &Path) -> Result<bool, String> {
    #[cfg(clipfloat_has_embedded_trigger)]
    {
        if EMBEDDED_TRIGGER_BIN.len() < 4 || &EMBEDDED_TRIGGER_BIN[..4] != b"\x7fELF" {
            return Ok(false);
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let fname = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("clipfloat-trigger");
        let tmp = dest.with_file_name(format!(".{fname}.{}.new", std::process::id()));
        fs::write(&tmp, EMBEDDED_TRIGGER_BIN).map_err(|e| e.to_string())?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
        Ok(true)
    }
    #[cfg(not(clipfloat_has_embedded_trigger))]
    {
        let _ = dest;
        Ok(false)
    }
}

/// Target location of the installed ClipFloat binary inside hidden `~/.ClipFloat/bin/clipfloat`.
pub fn installed_binary_path() -> PathBuf {
    get_install_bin_dir().join("clipfloat")
}

/// Returns `true` if `exe` (default `std::env::current_exe()`) is already running from the
/// installed `~/.ClipFloat/bin/clipfloat` location (following symlinks like `~/.local/bin/clipfloat`).
pub fn is_running_from_installed_location(exe: Option<&Path>) -> bool {
    let cur = match exe {
        Some(p) => p.to_path_buf(),
        None => match env::current_exe() {
            Ok(p) => p,
            Err(_) => return true,
        },
    };
    let target = installed_binary_path();
    if cur == target {
        return true;
    }
    match (fs::canonicalize(&cur), fs::canonicalize(&target)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Refresh clean symlinks in `~/.local/bin/` pointing into `~/.ClipFloat/bin/`.
pub fn ensure_local_bin_symlinks(install_bin_dir: &Path, local_bin_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(local_bin_dir).map_err(|e| e.to_string())?;
    for name in ["clipfloat", "clipfloat-trigger"] {
        let target = install_bin_dir.join(name);
        if !target.exists() {
            continue;
        }
        let link = local_bin_dir.join(name);
        if fs::symlink_metadata(&link).is_ok() {
            // Skip if link already resolves to the exact target
            if let Ok(existing_target) = fs::read_link(&link) {
                if existing_target == target {
                    continue;
                }
            }
            let _ = fs::remove_file(&link);
        }
        symlink(&target, &link)
            .map_err(|e| format!("failed to link {} -> {}: {e}", link.display(), target.display()))?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct InstallPaths {
    pub home_dir: PathBuf,
    pub config_home: PathBuf,
    pub clipfloat_home: PathBuf,
    pub install_bin_dir: PathBuf,
    pub local_bin_dir: PathBuf,
    pub legacy_data_dir: PathBuf,
    pub autostart_file: PathBuf,
    pub socket_paths: Vec<PathBuf>,
}

impl InstallPaths {
    pub fn from_env() -> Self {
        let home = home_dir();
        let config_home = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let cf_home = get_clipfloat_home();
        let install_bin_dir = cf_home.join("bin");
        let local_bin_dir = home.join(".local").join("bin");
        let legacy_data_dir = get_legacy_data_dir();
        let autostart_file = config_home.join("autostart").join("clipfloat.desktop");

        let mut socket_paths = vec![get_socket_path()];
        let uid = unsafe { libc::getuid() };
        let tmp_sock = PathBuf::from(format!("/tmp/clipfloat-{uid}.sock"));
        if !socket_paths.contains(&tmp_sock) {
            socket_paths.push(tmp_sock);
        }

        Self {
            home_dir: home,
            config_home,
            clipfloat_home: cf_home,
            install_bin_dir,
            local_bin_dir,
            legacy_data_dir,
            autostart_file,
            socket_paths,
        }
    }

    pub fn for_isolated_home(home: &Path, runtime_sock: PathBuf) -> Self {
        let config_home = home.join(".config");
        let clipfloat_home = home.join(".ClipFloat");
        let install_bin_dir = clipfloat_home.join("bin");
        let local_bin_dir = home.join(".local").join("bin");
        let legacy_data_dir = home.join(".local").join("share").join("clipfloat");
        let autostart_file = config_home.join("autostart").join("clipfloat.desktop");
        Self {
            home_dir: home.to_path_buf(),
            config_home,
            clipfloat_home,
            install_bin_dir,
            local_bin_dir,
            legacy_data_dir,
            autostart_file,
            socket_paths: vec![runtime_sock],
        }
    }

    fn to_uninstall_paths(&self) -> UninstallPaths {
        let mut extra_dirs = Vec::new();
        if self.legacy_data_dir != self.clipfloat_home {
            extra_dirs.push(self.legacy_data_dir.clone());
        }
        UninstallPaths {
            bin_dir: self.local_bin_dir.clone(),
            autostart_file: self.autostart_file.clone(),
            data_dir: self.clipfloat_home.clone(),
            extra_dirs,
            socket_paths: self.socket_paths.clone(),
            config_home: self.config_home.clone(),
            home_dir: self.home_dir.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ExistingInstallInfo {
    pub found: bool,
    pub is_legacy_python: bool,
    pub version: Option<String>,
    pub summary: String,
}

fn read_version_json_version(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get("version")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn file_has_shebang(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    use std::io::Read;
    let mut buf = [0u8; 2];
    matches!(f.read(&mut buf), Ok(2)) && &buf == b"#!"
}

/// Inspect the user's home directory for any existing ClipFloat installation (v1/v2/v3 Python or v4 Rust).
pub fn detect_existing_install(paths: &InstallPaths) -> ExistingInstallInfo {
    let mut info = ExistingInstallInfo::default();
    let mut reasons: Vec<&str> = Vec::new();

    if paths.legacy_data_dir.join("app").is_dir() || paths.legacy_data_dir.join("venv").is_dir() {
        info.is_legacy_python = true;
        reasons.push("legacy Python app");
    }
    let local_bin_cf = paths.local_bin_dir.join("clipfloat");
    if fs::symlink_metadata(&local_bin_cf).is_ok() {
        if local_bin_cf.is_file() && !fs::symlink_metadata(&local_bin_cf).map(|m| m.file_type().is_symlink()).unwrap_or(false) && file_has_shebang(&local_bin_cf) {
            info.is_legacy_python = true;
            reasons.push("legacy Python launcher");
        } else {
            reasons.push("existing binary");
        }
    }
    if paths.install_bin_dir.join("clipfloat").exists() {
        reasons.push("~/.ClipFloat install");
    } else if paths.clipfloat_home.exists() {
        reasons.push("~/.ClipFloat data");
    }
    if paths.legacy_data_dir.exists() && !info.is_legacy_python {
        reasons.push("legacy ~/.local/share/clipfloat");
    }
    if paths.autostart_file.exists() {
        reasons.push("autostart entry");
    }
    if paths.home_dir.join(".cargo/bin/clipfloat").exists() {
        reasons.push("~/.cargo/bin copy");
    }

    if reasons.is_empty() {
        return info;
    }

    info.found = true;
    info.version = read_version_json_version(&paths.clipfloat_home.join(".version.json"))
        .or_else(|| read_version_json_version(&paths.legacy_data_dir.join(".version.json")))
        .or_else(|| read_version_json_version(&paths.legacy_data_dir.join("app/.version.json")));

    info.summary = if info.is_legacy_python {
        match &info.version {
            Some(v) => format!("Replaces legacy Python ClipFloat v{v} (clean wipe & upgrade)"),
            None => "Replaces legacy Python ClipFloat (clean wipe & upgrade)".to_string(),
        }
    } else if let Some(ref v) = info.version {
        format!("Replaces existing ClipFloat v{v} (clean upgrade into ~/.ClipFloat)")
    } else {
        "Replaces existing ClipFloat installation cleanly into ~/.ClipFloat".to_string()
    };

    info
}

#[derive(Debug, Clone)]
pub struct SelfInstallOptions {
    pub source_exe: Option<PathBuf>,
    pub keep_data: bool,
    pub start_daemon: bool,
    pub register_hotkeys: bool,
    pub scan_proc: bool,
    pub home_filter: Option<PathBuf>,
    pub paths: InstallPaths,
}

impl Default for SelfInstallOptions {
    fn default() -> Self {
        Self {
            source_exe: None,
            keep_data: false,
            start_daemon: true,
            register_hotkeys: true,
            scan_proc: true,
            home_filter: None,
            paths: InstallPaths::from_env(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstallProgress {
    /// 0..4 step index (0=clean, 1=install bins, 2=config/hotkeys, 3=start daemon)
    pub step_index: usize,
    /// Overall fraction 0.0..=1.0
    pub fraction: f64,
    /// Short live status line for the UI
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct SelfInstallReport {
    pub clipfloat_home: PathBuf,
    pub installed_bin: PathBuf,
    pub installed_trigger: PathBuf,
    pub used_embedded_trigger: bool,
    pub autostart_file: PathBuf,
    pub hotkey_registered: bool,
    pub hotkey_message: String,
    pub dump_hotkey_registered: bool,
    pub dump_hotkey_message: String,
    pub daemon_running: bool,
    pub daemon_status: String,
    pub initial_open_count: u64,
    pub replaced_existing: bool,
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn atomic_install_file(src: &Path, dst: &Path, mode: u32) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let fname = dst
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("clipfloat");
    let tmp = dst.with_file_name(format!(".{fname}.{}.new", std::process::id()));
    fs::copy(src, &tmp).map_err(|e| format!("copy to {} failed: {e}", tmp.display()))?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))
        .map_err(|e| format!("chmod {} failed: {e}", tmp.display()))?;
    fs::rename(&tmp, dst).map_err(|e| format!("rename to {} failed: {e}", dst.display()))?;
    Ok(())
}

fn write_trigger_fallback_script(dest: &Path, clipfloat_bin: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let script = format!(
        "#!/bin/sh\n\
         CMD=\"${{1:-toggle}}\"\n\
         case \"$CMD\" in\n\
           toggle|show|dump|quick-dump|paste-next|status|stop) exec \"{}\" \"--$CMD\" ;;\n\
           *) exec \"{}\" --toggle ;;\n\
         esac\n",
        clipfloat_bin.display(),
        clipfloat_bin.display()
    );
    let tmp = dest.with_file_name(format!(".clipfloat-trigger.{}.new", std::process::id()));
    fs::write(&tmp, script).map_err(|e| e.to_string())?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
    Ok(())
}

fn write_autostart_for_paths(paths: &InstallPaths) -> Result<PathBuf, String> {
    if paths.home_dir == home_dir()
        && paths.clipfloat_home == get_clipfloat_home()
        && paths.autostart_file
            == env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home_dir().join(".config"))
                .join("autostart/clipfloat.desktop")
    {
        let exec_cmd = format!("{} --daemon", paths.install_bin_dir.join("clipfloat").display());
        return install_autostart_entry(Some(&exec_cmd)).map_err(|e| e.to_string());
    }
    if let Some(parent) = paths.autostart_file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bin = paths.install_bin_dir.join("clipfloat");
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=ClipFloat\n\
         Comment=Floating Liquid-Graphite Clipboard Manager\n\
         Exec={} --daemon\n\
         Icon=edit-paste\n\
         Terminal=false\n\
         Categories=Utility;\n\
         StartupNotify=false\n\
         X-GNOME-Autostart-enabled=true\n",
        bin.display()
    );
    fs::write(&paths.autostart_file, content).map_err(|e| e.to_string())?;
    Ok(paths.autostart_file.clone())
}

fn spawn_installed_daemon(paths: &InstallPaths) -> (bool, String, u64) {
    let exe = paths.install_bin_dir.join("clipfloat");
    let log_path = paths.clipfloat_home.join("daemon.log");
    let Ok(log_file) = OpenOptions::new().create(true).append(true).open(&log_path) else {
        return (false, format!("cannot open {}", log_path.display()), 0);
    };
    let Ok(log_err) = log_file.try_clone() else {
        return (false, "cannot clone daemon.log handle".to_string(), 0);
    };

    let mut cmd = Command::new(&exe);
    cmd.arg("--daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err));
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }

    if let Err(e) = cmd.spawn() {
        return (false, format!("failed to spawn {}: {e}", exe.display()), 0);
    }

    for _ in 0..45 {
        thread::sleep(Duration::from_millis(100));
        if let Some(st) = send_ipc_command("status", 250) {
            if st.starts_with("running") {
                let open_cnt = send_ipc_command("open-count", 200)
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                return (true, st, open_cnt);
            }
        }
    }
    (
        false,
        format!("daemon did not report ready (check {})", log_path.display()),
        0,
    )
}

/// Run the full ClipFloat user-space self-installation into hidden `~/.ClipFloat/`.
pub fn run_self_install<F>(
    opts: &SelfInstallOptions,
    mut on_progress: F,
) -> Result<SelfInstallReport, String>
where
    F: FnMut(InstallProgress),
{
    let paths = &opts.paths;
    let source_exe = match &opts.source_exe {
        Some(p) => p.clone(),
        None => env::current_exe().map_err(|e| format!("cannot locate current executable: {e}"))?,
    };
    if !source_exe.is_file() {
        return Err(format!(
            "source executable does not exist: {}",
            source_exe.display()
        ));
    }

    // Stage the running binary (and any sibling trigger) into /tmp FIRST so self-reinstalling
    // from `~/.ClipFloat/bin/clipfloat` still succeeds cleanly after wiping ~/.ClipFloat!
    let stage_root = PathBuf::from(format!("/tmp/clipfloat-selfinst-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_root);
    fs::create_dir_all(&stage_root).map_err(|e| format!("failed to create staging dir: {e}"))?;

    let staged_main = stage_root.join("clipfloat");
    fs::copy(&source_exe, &staged_main)
        .map_err(|e| format!("failed to stage executable: {e}"))?;

    let sibling_trigger = source_exe
        .parent()
        .map(|p| p.join("clipfloat-trigger"))
        .filter(|p| p.is_file());
    let staged_sibling_trigger = if let Some(ref st) = sibling_trigger {
        let dst = stage_root.join("clipfloat-trigger");
        if fs::copy(st, &dst).is_ok() {
            Some(dst)
        } else {
            None
        }
    } else {
        None
    };

    // Optional --keep-data backup BEFORE wiping old installation
    let data_backup = stage_root.join("preserved_data");
    if opts.keep_data {
        let src_data = if paths.clipfloat_home.join("history.db").exists()
            || paths.clipfloat_home.join("config.json").exists()
        {
            Some(paths.clipfloat_home.clone())
        } else if paths.legacy_data_dir.join("history.db").exists()
            || paths.legacy_data_dir.join("config.json").exists()
        {
            Some(paths.legacy_data_dir.clone())
        } else {
            None
        };

        if let Some(src) = src_data {
            let _ = fs::create_dir_all(&data_backup);
            for fname in ["history.db", "history.db-wal", "history.db-shm", "config.json"] {
                let p = src.join(fname);
                if p.is_file() {
                    let _ = fs::copy(&p, data_backup.join(fname));
                }
            }
            let blobs_src = src.join("blobs");
            if blobs_src.is_dir() {
                let _ = copy_dir_recursive(&blobs_src, &data_backup.join("blobs"));
            }
        }
    }

    // ── Step 0: Detect, kill running processes & cleanly wipe older installations ──
    let existing = detect_existing_install(paths);
    on_progress(InstallProgress {
        step_index: 0,
        fraction: 0.14,
        message: if existing.found {
            "Stopping old ClipFloat processes & cleaning previous install...".to_string()
        } else {
            "Preparing clean installation environment...".to_string()
        },
    });

    let uninst_paths = paths.to_uninstall_paths();
    let _ = perform_uninstall_full(
        &uninst_paths,
        true,
        opts.scan_proc,
        opts.home_filter.as_deref(),
        opts.register_hotkeys,
    );

    // ── Step 1: Create hidden ~/.ClipFloat/ & install binaries + ~/.local/bin symlinks ──
    on_progress(InstallProgress {
        step_index: 1,
        fraction: 0.42,
        message: "Installing ClipFloat into hidden ~/.ClipFloat/...".to_string(),
    });

    fs::create_dir_all(&paths.install_bin_dir)
        .map_err(|e| format!("failed to create {}: {e}", paths.install_bin_dir.display()))?;

    // Restore preserved data if --keep-data was requested
    if opts.keep_data && data_backup.is_dir() {
        for fname in ["history.db", "history.db-wal", "history.db-shm", "config.json"] {
            let src = data_backup.join(fname);
            if src.is_file() {
                let _ = fs::copy(&src, paths.clipfloat_home.join(fname));
            }
        }
        let blobs_bak = data_backup.join("blobs");
        if blobs_bak.is_dir() {
            let _ = copy_dir_recursive(&blobs_bak, &paths.clipfloat_home.join("blobs"));
        }
    }

    let dst_main = paths.install_bin_dir.join("clipfloat");
    let dst_trig = paths.install_bin_dir.join("clipfloat-trigger");
    atomic_install_file(&staged_main, &dst_main, 0o755)?;

    let mut used_embedded = false;
    if extract_embedded_trigger(&dst_trig)? {
        used_embedded = true;
    } else if let Some(ref st) = staged_sibling_trigger {
        atomic_install_file(st, &dst_trig, 0o755)?;
    } else {
        write_trigger_fallback_script(&dst_trig, &dst_main)?;
    }

    ensure_local_bin_symlinks(&paths.install_bin_dir, &paths.local_bin_dir)?;
    write_local_version_info(VERSION, BUILD_GIT_SHA, Some(&paths.clipfloat_home));

    // Clean staging directory right away
    let _ = fs::remove_dir_all(&stage_root);

    // ── Step 2: Write config defaults, login autostart & desktop hotkeys ──
    on_progress(InstallProgress {
        step_index: 2,
        fraction: 0.72,
        message: "Configuring defaults, autostart & Super + V shortcut...".to_string(),
    });

    let cfg = ClipFloatConfig::migrate_for_reinstall(Some(paths.clipfloat_home.join("config.json")))
        .map_err(|e| format!("failed to write config.json: {e}"))?;

    let autostart_file = write_autostart_for_paths(paths)?;

    let (hotkey_registered, hotkey_message, dump_hotkey_registered, dump_hotkey_message) =
        if opts.register_hotkeys {
            let trig_cmd = paths
                .install_bin_dir
                .join("clipfloat-trigger")
                .to_string_lossy()
                .to_string();
            let (ok1, msg1) = register_gnome_hotkey(&cfg.hotkey, Some(&trig_cmd));
            let (ok2, msg2) = register_dump_hotkey(&cfg.dump_hotkey, Some(&trig_cmd));
            (ok1, msg1, ok2, msg2)
        } else {
            (
                false,
                "Skipped hotkey registration".to_string(),
                false,
                "Skipped dump hotkey registration".to_string(),
            )
        };

    // ── Step 3: Launch background daemon & verify live IPC ──
    let (daemon_running, daemon_status, initial_open_count) = if opts.start_daemon {
        on_progress(InstallProgress {
            step_index: 3,
            fraction: 0.90,
            message: "Starting ClipFloat background service...".to_string(),
        });
        spawn_installed_daemon(paths)
    } else {
        (false, "skipped (--no-start)".to_string(), 0)
    };

    on_progress(InstallProgress {
        step_index: 4,
        fraction: 1.0,
        message: "ClipFloat is installed and ready!".to_string(),
    });

    Ok(SelfInstallReport {
        clipfloat_home: paths.clipfloat_home.clone(),
        installed_bin: dst_main,
        installed_trigger: dst_trig,
        used_embedded_trigger: used_embedded,
        autostart_file,
        hotkey_registered,
        hotkey_message,
        dump_hotkey_registered,
        dump_hotkey_message,
        daemon_running,
        daemon_status,
        initial_open_count,
        replaced_existing: existing.found,
    })
}
