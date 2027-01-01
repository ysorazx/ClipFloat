//! CLI entrypoint for ClipFloat (pure Rust v4.0.0).

use std::env;
use std::fs::{self, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use clipfloat::config::{get_data_dir, get_install_bin_dir, ClipFloatConfig};
use clipfloat::daemon::{run_daemon, send_ipc_command};
use clipfloat::hotkey_manager::{
    install_autostart_entry, register_dump_hotkey, register_gnome_hotkey,
};
use clipfloat::self_install::{
    extract_embedded_trigger, is_running_from_installed_location, run_self_install,
    SelfInstallOptions,
};
use clipfloat::ui_installer::run_installer_ui;
use clipfloat::uninstall::{
    kill_clipfloat_processes, perform_uninstall_with_options, UninstallPaths,
};
use clipfloat::updater::{apply_https_update, check_for_updates};
use clipfloat::VERSION;

fn print_help() {
    println!(
        "ClipFloat {VERSION} — Floating Liquid-Graphite clipboard & expression panel for Linux.\n\n\
         USAGE:\n  clipfloat [OPTIONS]\n\n\
         OPTIONS:\n  \
           --version, -V               Show version\n  \
           --install-gui, --setup-ui   Open the guided Liquid-Graphite setup popup\n  \
           --install, --self-install   Install cleanly into ~/.ClipFloat (CLI mode)\n  \
           --keep-data                 Preserve existing history/config during --install\n  \
           --no-start                  Skip starting daemon during --install\n  \
           --daemon                    Run background clipboard daemon\n  \
           --start                     Start background daemon detached\n  \
           --toggle                    Toggle popup at mouse cursor (default when installed)\n  \
           --show                      Show popup at mouse cursor\n  \
           --dump                      Open Dump Everything drawer\n  \
           --quick-dump                Instantly dump & paste (or pop next FIFO Paste Queue item)\n  \
           --paste-next                Pop and paste the next item from the Paste Queue\n  \
           --status                    Show daemon status\n  \
           --stop                      Stop running daemon\n  \
           --restart                   Restart running daemon cleanly\n  \
           --check-update              Check GitHub (HTTPS, no SSH) for updates\n  \
           --update                    Download & install latest ClipFloat over HTTPS\n  \
           --migrate-config            Migrate existing config.json to current defaults\n  \
           --uninstall                 Stop daemon and remove ClipFloat from this user account\n  \
           --setup-hotkey [BINDING]    Register desktop popup hotkey (e.g. '<Super>v')\n  \
           --setup-dump-hotkey [BIND]  Register global Quick-Dump hotkey (e.g. '<Super><Alt>v')\n  \
           --setup-autostart           Write ~/.config/autostart/clipfloat.desktop\n  \
           --show-dump                 Used with --daemon to open Dump drawer on launch\n  \
           --help, -h                  Show this help"
    );
}

fn start_detached(post_update: bool) -> i32 {
    if let Some(existing) = send_ipc_command("status", 300) {
        if existing.starts_with("running") {
            println!("{existing}");
            return 0;
        }
    }

    let log_path = get_data_dir().join("daemon.log");
    if let Ok(md) = fs::metadata(&log_path) {
        if md.len() > 512 * 1024 {
            let _ = fs::rename(&log_path, log_path.with_extension("log.old"));
        }
    }

    let log_file = match OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("failed to open {}: {e}", log_path.display());
            return 1;
        }
    };
    let log_err = match log_file.try_clone() {
        Ok(f) => f,
        Err(_) => return 1,
    };

    let installed = get_install_bin_dir().join("clipfloat");
    let exe = if installed.is_file() {
        installed
    } else {
        env::current_exe().unwrap_or_else(|_| get_install_bin_dir().join("clipfloat"))
    };

    let mut cmd = Command::new(&exe);
    cmd.arg("--daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err));
    if post_update {
        cmd.env("CLIPFLOAT_POST_UPDATE", "1");
    }
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }

    if let Err(e) = cmd.spawn() {
        eprintln!("failed to spawn {}: {e}", exe.display());
        return 1;
    }

    for _ in 0..40 {
        thread::sleep(Duration::from_millis(100));
        if let Some(st) = send_ipc_command("status", 250) {
            if st.starts_with("running") {
                println!("{st}");
                return 0;
            }
        }
    }
    eprintln!("failed to start daemon (check {})", log_path.display());
    1
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut flag_install_gui = false;
    let mut flag_install_cli = false;
    let mut flag_keep_data = false;
    let mut flag_no_start = false;
    let mut extract_trigger_path: Option<PathBuf> = None;
    let mut flag_daemon = false;
    let mut flag_start = false;
    let mut flag_toggle = false;
    let mut flag_show = false;
    let mut flag_dump = false;
    let mut flag_quick_dump = false;
    let mut flag_paste_next = false;
    let mut flag_status = false;
    let mut flag_stop = false;
    let mut flag_restart = false;
    let mut flag_check_update = false;
    let mut flag_update = false;
    let mut flag_migrate_config = false;
    let mut flag_uninstall = false;
    let mut flag_post_update = false;
    let mut flag_setup_autostart = false;
    let mut flag_show_dump = false;
    let mut setup_hotkey: Option<Option<String>> = None;
    let mut setup_dump_hotkey: Option<Option<String>> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--version" | "-V" => {
                println!("ClipFloat {VERSION}");
                return;
            }
            "--help" | "-h" => {
                print_help();
                return;
            }
            "--install-gui" | "--setup-ui" => flag_install_gui = true,
            "--install" | "--self-install" => flag_install_cli = true,
            "--keep-data" => flag_keep_data = true,
            "--no-start" => flag_no_start = true,
            "--extract-trigger" => {
                if i + 1 < args.len() {
                    extract_trigger_path = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                } else {
                    eprintln!("--extract-trigger requires a destination path");
                    std::process::exit(2);
                }
            }
            "--daemon" => flag_daemon = true,
            "--start" => flag_start = true,
            "--toggle" => flag_toggle = true,
            "--show" => flag_show = true,
            "--dump" => flag_dump = true,
            "--quick-dump" => flag_quick_dump = true,
            "--paste-next" => flag_paste_next = true,
            "--status" => flag_status = true,
            "--stop" => flag_stop = true,
            "--restart" => flag_restart = true,
            "--check-update" => flag_check_update = true,
            "--update" => flag_update = true,
            "--migrate-config" => flag_migrate_config = true,
            "--uninstall" => flag_uninstall = true,
            "--post-update" => flag_post_update = true,
            "--setup-autostart" => flag_setup_autostart = true,
            "--show-dump" => flag_show_dump = true,
            "--setup-hotkey" => {
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    setup_hotkey = Some(Some(args[i + 1].clone()));
                    i += 1;
                } else {
                    setup_hotkey = Some(None);
                }
            }
            "--setup-dump-hotkey" => {
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    setup_dump_hotkey = Some(Some(args[i + 1].clone()));
                    i += 1;
                } else {
                    setup_dump_hotkey = Some(None);
                }
            }
            unknown => {
                eprintln!("Unknown argument: {unknown}");
                print_help();
                std::process::exit(2);
            }
        }
        i += 1;
    }

    if let Some(dest) = extract_trigger_path {
        match extract_embedded_trigger(&dest) {
            Ok(true) => std::process::exit(0),
            Ok(false) => {
                eprintln!("This build does not contain an embedded clipfloat-trigger binary.");
                std::process::exit(1);
            }
            Err(e) => {
                eprintln!("Failed to extract clipfloat-trigger: {e}");
                std::process::exit(1);
            }
        }
    }

    if flag_install_gui {
        std::process::exit(run_installer_ui(flag_keep_data));
    }

    if flag_install_cli {
        let mut opts = SelfInstallOptions::default();
        opts.keep_data = flag_keep_data;
        opts.start_daemon = !flag_no_start
            && (env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some());
        // Inside an isolated custom HOME (e.g. test sandbox), avoid mutating the real desktop gsettings
        if let Some(home_env) = env::var_os("HOME").map(PathBuf::from) {
            let uid = unsafe { libc::getuid() };
            let real_home = unsafe {
                let pw = libc::getpwuid(uid);
                if pw.is_null() || (*pw).pw_dir.is_null() {
                    None
                } else {
                    Some(PathBuf::from(
                        std::ffi::CStr::from_ptr((*pw).pw_dir)
                            .to_string_lossy()
                            .into_owned(),
                    ))
                }
            };
            if let Some(rh) = real_home {
                if home_env != rh {
                    opts.register_hotkeys = false;
                    opts.home_filter = Some(home_env);
                }
            }
        }
        match run_self_install(&opts, |p| println!("[{}/4] {}", p.step_index.min(4), p.message)) {
            Ok(rep) => {
                println!(
                    "ClipFloat v{VERSION} installed into {}",
                    rep.clipfloat_home.display()
                );
                println!("  Shortcut   : Super (Win) + V  (or Super + Alt + V for Dump)");
                println!("  Autostart  : {}", rep.autostart_file.display());
                if rep.daemon_running {
                    println!("  Daemon     : {}", rep.daemon_status);
                }
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("Installation failed: {e}");
                std::process::exit(1);
            }
        }
    }

    if let Some(opt_bind) = setup_hotkey {
        let mut cfg = ClipFloatConfig::load(None);
        let binding = opt_bind.unwrap_or_else(|| cfg.hotkey.clone());
        cfg.hotkey = binding.clone();
        let _ = cfg.save();
        let (ok, msg) = register_gnome_hotkey(&binding, None);
        println!("{msg}");
        std::process::exit(if ok { 0 } else { 1 });
    }

    if let Some(opt_bind) = setup_dump_hotkey {
        let mut cfg = ClipFloatConfig::load(None);
        let binding = opt_bind.unwrap_or_else(|| cfg.dump_hotkey.clone());
        cfg.dump_hotkey = binding.clone();
        let _ = cfg.save();
        let (ok, msg) = register_dump_hotkey(&binding, None);
        println!("{msg}");
        std::process::exit(if ok { 0 } else { 1 });
    }

    if flag_setup_autostart {
        match install_autostart_entry(None) {
            Ok(p) => {
                println!("Installed autostart entry: {}", p.display());
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("Failed to install autostart entry: {e}");
                std::process::exit(1);
            }
        }
    }

    if flag_migrate_config {
        match ClipFloatConfig::migrate_for_reinstall(None) {
            Ok(cfg) => {
                println!(
                    "Migrated ClipFloat config (v{}, auto_update={}, clear_unpinned_on_boot={}).",
                    cfg.config_version, cfg.auto_update, cfg.clear_unpinned_on_boot
                );
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("Failed to migrate config: {e}");
                std::process::exit(1);
            }
        }
    }

    if flag_uninstall {
        let paths = UninstallPaths::from_env();
        let report = perform_uninstall_with_options(&paths, true, true, None);
        println!(
            "Uninstalled ClipFloat (daemon_stopped={}, removed_files={}, removed_dirs={}, cleaned_hotkeys={}).",
            report.daemon_stopped,
            report.removed_files.len(),
            report.removed_dirs.len(),
            report.cleaned_hotkeys.len()
        );
        for err in &report.errors {
            eprintln!("Warning: {err}");
        }
        std::process::exit(if report.errors.is_empty() { 0 } else { 1 });
    }

    if flag_status {
        if let Some(resp) = send_ipc_command("status", 500) {
            if !resp.is_empty() {
                println!("{resp}");
                std::process::exit(0);
            }
        }
        println!("stopped");
        std::process::exit(1);
    }

    if flag_check_update {
        let res = check_for_updates(10);
        if !res.ok {
            println!("Update check failed: {}", res.error);
            std::process::exit(1);
        }
        let local_s = if res.local_commit.is_empty() {
            "unknown".to_string()
        } else {
            res.local_commit.chars().take(7).collect()
        };
        let remote_s: String = res.remote_commit.chars().take(7).collect();
        if res.update_available {
            println!(
                "Update available! Local: v{} ({local_s}) -> Remote: {remote_s} ({})",
                res.local_version, res.remote_message
            );
        } else {
            println!("Up to date: v{} ({remote_s})", res.local_version);
        }
        std::process::exit(0);
    }

    if flag_update {
        println!("Downloading & verifying latest ClipFloat over HTTPS...");
        let (ok, msg) = apply_https_update("", None, None, None);
        println!("{msg}");
        if !ok {
            std::process::exit(1);
        }
        let _ = ClipFloatConfig::migrate_for_reinstall(None);
        let paths = UninstallPaths::from_env();
        let _ = kill_clipfloat_processes(&paths.socket_paths, true, None);
        flag_post_update = true;
        flag_start = true;
    }

    if flag_restart {
        let paths = UninstallPaths::from_env();
        let _ = kill_clipfloat_processes(&paths.socket_paths, true, None);
        flag_start = true;
    }

    if flag_stop {
        let resp = send_ipc_command("stop", 500).unwrap_or_else(|| "not running".to_string());
        println!("{resp}");
        std::process::exit(0);
    }

    if flag_start {
        std::process::exit(start_detached(flag_post_update));
    }

    if flag_paste_next {
        if send_ipc_command("paste-next", 500).is_some() {
            std::process::exit(0);
        }
        println!("daemon not running");
        std::process::exit(1);
    }

    if flag_quick_dump && !flag_daemon {
        if send_ipc_command("quick-dump", 500).is_some() {
            std::process::exit(0);
        }
        std::process::exit(run_daemon(false, false, true));
    }

    if flag_toggle {
        if send_ipc_command("toggle", 500).is_some() {
            std::process::exit(0);
        }
        std::process::exit(run_daemon(true, false, false));
    }

    if flag_dump {
        if send_ipc_command("dump", 500).is_some() {
            std::process::exit(0);
        }
        std::process::exit(run_daemon(false, true, false));
    }

    if flag_show && !flag_daemon {
        if send_ipc_command("show", 500).is_some() {
            std::process::exit(0);
        }
        std::process::exit(run_daemon(true, false, false));
    }

    if flag_daemon {
        if flag_post_update {
            env::set_var("CLIPFLOAT_POST_UPDATE", "1");
        }
        std::process::exit(run_daemon(flag_show, flag_show_dump, flag_quick_dump));
    }

    // Zero-argument launch from outside ~/.ClipFloat/bin/clipfloat -> launch the guided
    // Liquid-Graphite Self-Installer Popup automatically!
    if args.is_empty() && !is_running_from_installed_location(None) {
        if env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some() {
            std::process::exit(run_installer_ui(false));
        } else {
            println!(
                "ClipFloat {VERSION} is not installed in ~/.ClipFloat yet.\n\
                 Run '{} --install' to install from the terminal, or run inside a desktop session for the setup popup.",
                env::args().next().unwrap_or_else(|| "clipfloat".to_string())
            );
            std::process::exit(0);
        }
    }

    if send_ipc_command("toggle", 500).is_some() {
        std::process::exit(0);
    }
    std::process::exit(run_daemon(true, false, false));
}
