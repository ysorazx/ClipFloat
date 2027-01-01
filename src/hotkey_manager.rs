//! Multi-DE user-space hotkey & XDG autostart registration (GNOME, Cinnamon, XFCE, MATE, KDE+).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::{get_install_bin_dir, home_dir};
use crate::x11_bridge::which;

pub const CUSTOM_BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat/";
pub const DUMP_BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat-dump/";
const CINNAMON_TOGGLE_ID: &str = "clipfloat-toggle";
const CINNAMON_DUMP_ID: &str = "clipfloat-dump";

pub const AVAILABLE_HOTKEYS: &[(&str, &str)] = &[
    ("<Super>v", "Win + V  (Windows style)"),
    ("<Control><Alt>v", "Ctrl + Alt + V"),
    ("<Super><Shift>v", "Win + Shift + V"),
    ("<Alt>v", "Alt + V"),
];

pub const AVAILABLE_DUMP_HOTKEYS: &[(&str, &str)] = &[
    ("<Super><Alt>v", "Win + Alt + V  (Recommended)"),
    ("<Control><Shift>d", "Ctrl + Shift + D"),
    ("<Super><Shift>d", "Win + Shift + D"),
    ("<Control><Alt>d", "Ctrl + Alt + D"),
    ("<Control>d", "Ctrl + D  (Overrides terminal EOF)"),
];

pub fn detect_desktop() -> String {
    let raw = format!(
        "{} {}",
        env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        env::var("DESKTOP_SESSION").unwrap_or_default()
    )
    .to_lowercase();
    if raw.contains("cinnamon") {
        "cinnamon".to_string()
    } else if raw.contains("xfce") {
        "xfce".to_string()
    } else if raw.contains("mate") {
        "mate".to_string()
    } else if raw.contains("kde") || raw.contains("plasma") {
        "kde".to_string()
    } else if raw.contains("hyprland") {
        "hyprland".to_string()
    } else if raw.contains("sway") {
        "sway".to_string()
    } else if raw.contains("i3") {
        "i3".to_string()
    } else if raw.contains("gnome")
        || raw.contains("ubuntu")
        || raw.contains("pop")
        || raw.contains("budgie")
        || raw.contains("zorin")
    {
        "gnome".to_string()
    } else {
        let t = raw.trim().to_string();
        if t.is_empty() {
            "unknown".to_string()
        } else {
            t
        }
    }
}

fn run_cmd(prog: &str, args: &[&str]) -> (bool, String) {
    if which(prog).is_none() {
        return (false, format!("{prog} not found"));
    }
    match Command::new(prog).args(args).output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            (out.status.success(), if !stdout.is_empty() { stdout } else { stderr })
        }
        Err(e) => (false, e.to_string()),
    }
}

fn run_gsettings(args: &[&str]) -> (bool, String) {
    run_cmd("gsettings", args)
}

pub fn parse_gvariant_str_list(raw: &str) -> Vec<String> {
    let text = raw.trim();
    if text.is_empty() || text.starts_with("@as") {
        return Vec::new();
    }
    let inner = text.trim_start_matches('[').trim_end_matches(']').trim();
    if inner.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut quote_ch = '\'';
    let mut escape = false;
    for ch in inner.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            continue;
        }
        if in_quote {
            if ch == '\\' {
                escape = true;
            } else if ch == quote_ch {
                in_quote = false;
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(ch);
            }
        } else if ch == '\'' || ch == '"' {
            in_quote = true;
            quote_ch = ch;
        }
    }
    out
}

pub fn format_gvariant_str_list(items: &[String]) -> String {
    if items.is_empty() {
        return "[]".to_string();
    }
    let parts: Vec<String> = items
        .iter()
        .map(|s| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")))
        .collect();
    format!("[{}]", parts.join(", "))
}

pub fn to_xfce_binding(binding: &str) -> String {
    binding.replace("<Control>", "<Primary>")
}

fn register_gnome_custom(
    binding_path: &str,
    name: &str,
    command: &str,
    binding: &str,
) -> (bool, String) {
    let (ok, out) = run_gsettings(&[
        "get",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
    ]);
    if !ok {
        return (false, format!("Cannot read GNOME keybindings: {out}"));
    }
    let mut paths = parse_gvariant_str_list(&out);
    if !paths.iter().any(|p| p == binding_path) {
        paths.push(binding_path.to_string());
        let formatted = format_gvariant_str_list(&paths);
        let (ok_set, err) = run_gsettings(&[
            "set",
            "org.gnome.settings-daemon.plugins.media-keys",
            "custom-keybindings",
            &formatted,
        ]);
        if !ok_set {
            return (false, format!("Failed to register custom keybinding path: {err}"));
        }
    }
    let schema = format!(
        "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{binding_path}"
    );
    for (k, v) in [("name", name), ("command", command), ("binding", binding)] {
        let (ok_k, err_k) = run_gsettings(&["set", &schema, k, v]);
        if !ok_k {
            return (false, format!("Failed to set {k}: {err_k}"));
        }
    }
    (true, format!("Bound {binding} → {command} (GNOME)"))
}

fn register_cinnamon_custom(
    slot_id: &str,
    name: &str,
    command: &str,
    binding: &str,
) -> (bool, String) {
    let (ok, out) = run_gsettings(&["get", "org.cinnamon.desktop.keybindings", "custom-list"]);
    if !ok {
        return (false, format!("Cannot read Cinnamon keybindings: {out}"));
    }
    let mut slots = parse_gvariant_str_list(&out);
    if !slots.iter().any(|s| s == slot_id) {
        slots.push(slot_id.to_string());
        let formatted = format_gvariant_str_list(&slots);
        let (ok_s, err) =
            run_gsettings(&["set", "org.cinnamon.desktop.keybindings", "custom-list", &formatted]);
        if !ok_s {
            return (false, format!("Cinnamon custom-list error: {err}"));
        }
    }
    let schema = format!(
        "org.cinnamon.desktop.keybindings.custom-keybinding:/org/cinnamon/desktop/keybindings/custom-keybindings/{slot_id}/"
    );
    let _ = run_gsettings(&["set", &schema, "name", name]);
    let _ = run_gsettings(&["set", &schema, "command", command]);
    let b_list = format_gvariant_str_list(&[binding.to_string()]);
    let (ok_b, err_b) = run_gsettings(&["set", &schema, "binding", &b_list]);
    if !ok_b {
        return (false, format!("Cinnamon binding error: {err_b}"));
    }
    (true, format!("Bound {binding} → {command} (Cinnamon)"))
}

fn register_xfce_custom(command: &str, binding: &str) -> (bool, String) {
    let xf_key = to_xfce_binding(binding);
    let prop = format!("/commands/custom/{xf_key}");
    let (ok, err) = run_cmd(
        "xfconf-query",
        &[
            "-c",
            "xfce4-keyboard-shortcuts",
            "-p",
            &prop,
            "-n",
            "-t",
            "string",
            "-s",
            command,
        ],
    );
    if !ok {
        return (false, format!("XFCE shortcut error: {err}"));
    }
    (true, format!("Bound {xf_key} → {command} (XFCE)"))
}

fn register_mate_custom(slot: u8, command: &str, binding: &str) -> (bool, String) {
    let key_name = format!("run-command-{slot}");
    let cmd_key = format!("command-{slot}");
    let (ok1, err1) = run_gsettings(&["set", "org.mate.Marco.keybinding-commands", &cmd_key, command]);
    let (ok2, err2) =
        run_gsettings(&["set", "org.mate.Marco.global-keybindings", &key_name, binding]);
    if !(ok1 && ok2) {
        return (
            false,
            format!("MATE shortcut error: {}", if !err1.is_empty() { err1 } else { err2 }),
        );
    }
    (true, format!("Bound {binding} → {command} (MATE)"))
}

pub fn register_gnome_hotkey(binding: &str, command: Option<&str>) -> (bool, String) {
    let default_cmd = get_install_bin_dir()
        .join("clipfloat-trigger")
        .to_string_lossy()
        .to_string();
    let trigger = command.unwrap_or(&default_cmd);
    let full_cmd = if trigger.contains(' ') {
        trigger.to_string()
    } else {
        format!("{trigger} toggle")
    };
    let de = detect_desktop();

    match de.as_str() {
        "cinnamon" => {
            return register_cinnamon_custom(CINNAMON_TOGGLE_ID, "ClipFloat Clipboard", &full_cmd, binding);
        }
        "xfce" => return register_xfce_custom(&full_cmd, binding),
        "mate" => return register_mate_custom(10, &full_cmd, binding),
        _ => {}
    }

    if which("gsettings").is_some() {
        if binding.eq_ignore_ascii_case("<super>v") {
            let (ok, out) =
                run_gsettings(&["get", "org.gnome.shell.keybindings", "toggle-message-tray"]);
            if ok {
                let current = parse_gvariant_str_list(&out);
                let mut updated: Vec<String> = current
                    .iter()
                    .filter(|k| !k.eq_ignore_ascii_case("<super>v"))
                    .cloned()
                    .collect();
                if updated.is_empty() {
                    updated.push("<Super>m".to_string());
                }
                if updated != current {
                    let formatted = format_gvariant_str_list(&updated);
                    let _ = run_gsettings(&[
                        "set",
                        "org.gnome.shell.keybindings",
                        "toggle-message-tray",
                        &formatted,
                    ]);
                }
            }
        }
        let res = register_gnome_custom(CUSTOM_BINDING_PATH, "ClipFloat Clipboard", &full_cmd, binding);
        if res.0 {
            return res;
        }
    }

    (
        false,
        format!(
            "Bind '{full_cmd}' to {binding} in your {} shortcut settings",
            de.to_uppercase()
        ),
    )
}

pub fn register_dump_hotkey(binding: &str, command: Option<&str>) -> (bool, String) {
    let default_cmd = get_install_bin_dir()
        .join("clipfloat-trigger")
        .to_string_lossy()
        .to_string();
    let trigger = command.unwrap_or(&default_cmd);
    let full_cmd = if trigger.contains(' ') {
        trigger.to_string()
    } else {
        format!("{trigger} quick-dump")
    };
    let de = detect_desktop();

    match de.as_str() {
        "cinnamon" => {
            return register_cinnamon_custom(
                CINNAMON_DUMP_ID,
                "ClipFloat Dump All Anywhere",
                &full_cmd,
                binding,
            );
        }
        "xfce" => return register_xfce_custom(&full_cmd, binding),
        "mate" => return register_mate_custom(11, &full_cmd, binding),
        _ => {}
    }

    if which("gsettings").is_some() {
        let res = register_gnome_custom(
            DUMP_BINDING_PATH,
            "ClipFloat Dump All Anywhere",
            &full_cmd,
            binding,
        );
        if res.0 {
            return res;
        }
    }

    (
        false,
        format!(
            "Bind '{full_cmd}' to {binding} in your {} shortcut settings",
            de.to_uppercase()
        ),
    )
}

pub fn unregister_gnome_hotkey() {
    let config_home = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"));
    let _ = unregister_all_desktop_hotkeys(&home_dir(), &config_home);
}

fn clean_ini_clipfloat_sections(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let had_trailing_nl = raw.ends_with('\n');
    let mut out: Vec<&str> = Vec::new();
    let mut in_clipfloat_section = false;
    let mut changed = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
            let sec_inner = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            in_clipfloat_section = sec_inner.contains("clipfloat");
            if in_clipfloat_section {
                changed = true;
                continue;
            }
            out.push(line);
            continue;
        }
        if in_clipfloat_section {
            changed = true;
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if low.contains("clipfloat-trigger")
            || low.contains("clipfloat.desktop")
            || low.contains("clipfloat --")
        {
            changed = true;
            continue;
        }
        out.push(line);
    }

    if !changed {
        return false;
    }
    let mut updated = out.join("\n");
    if had_trailing_nl && !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    fs::write(path, updated).is_ok()
}

fn clean_line_based_hotkey_config(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let had_trailing_nl = raw.ends_with('\n');
    let mut out: Vec<&str> = Vec::new();
    let mut changed = false;
    for line in raw.lines() {
        if line.to_ascii_lowercase().contains("clipfloat") {
            changed = true;
            continue;
        }
        out.push(line);
    }
    if !changed {
        return false;
    }
    let mut updated = out.join("\n");
    if had_trailing_nl && !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    fs::write(path, updated).is_ok()
}

fn clean_xbindkeysrc(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let had_trailing_nl = raw.ends_with('\n');
    let lines: Vec<&str> = raw.lines().collect();
    let mut out: Vec<&str> = Vec::new();
    let mut changed = false;
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.to_ascii_lowercase().contains("clipfloat") {
            changed = true;
            // If this is a command line (non-comment), also consume its paired key line.
            if !trimmed.starts_with('#') && i + 1 < lines.len() {
                let next_trimmed = lines[i + 1].trim();
                if !next_trimmed.is_empty()
                    && !next_trimmed.starts_with('#')
                    && !next_trimmed.starts_with('"')
                {
                    i += 2;
                    continue;
                }
            }
            i += 1;
            continue;
        }
        out.push(line);
        i += 1;
    }
    if !changed {
        return false;
    }
    let mut updated = out.join("\n");
    if had_trailing_nl && !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    fs::write(path, updated).is_ok()
}

pub fn unregister_all_desktop_hotkeys(home_dir: &Path, config_home: &Path) -> Vec<String> {
    let mut cleaned = Vec::new();

    if which("gsettings").is_some() {
        // 1. GNOME custom keybindings
        let (ok, out) = run_gsettings(&[
            "get",
            "org.gnome.settings-daemon.plugins.media-keys",
            "custom-keybindings",
        ]);
        if ok {
            let paths = parse_gvariant_str_list(&out);
            let filtered: Vec<String> = paths
                .iter()
                .filter(|p| {
                    p.as_str() != CUSTOM_BINDING_PATH
                        && p.as_str() != DUMP_BINDING_PATH
                        && !p.contains("/clipfloat")
                })
                .cloned()
                .collect();
            if filtered.len() != paths.len() {
                let formatted = format_gvariant_str_list(&filtered);
                let (ok_set, _) = run_gsettings(&[
                    "set",
                    "org.gnome.settings-daemon.plugins.media-keys",
                    "custom-keybindings",
                    &formatted,
                ]);
                if ok_set {
                    cleaned.push("gnome:custom-keybindings".to_string());
                }
            }
        }
        for binding_path in [CUSTOM_BINDING_PATH, DUMP_BINDING_PATH] {
            let schema = format!(
                "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{binding_path}"
            );
            for key in ["name", "command", "binding"] {
                let _ = run_gsettings(&["reset", &schema, key]);
            }
        }

        // 2. Cinnamon custom keybindings
        let (ok_c, out_c) =
            run_gsettings(&["get", "org.cinnamon.desktop.keybindings", "custom-list"]);
        if ok_c {
            let slots = parse_gvariant_str_list(&out_c);
            let filtered: Vec<String> = slots
                .iter()
                .filter(|s| {
                    s.as_str() != CINNAMON_TOGGLE_ID
                        && s.as_str() != CINNAMON_DUMP_ID
                        && !s.contains("clipfloat")
                })
                .cloned()
                .collect();
            if filtered.len() != slots.len() {
                let formatted = format_gvariant_str_list(&filtered);
                let (ok_set, _) = run_gsettings(&[
                    "set",
                    "org.cinnamon.desktop.keybindings",
                    "custom-list",
                    &formatted,
                ]);
                if ok_set {
                    cleaned.push("cinnamon:custom-list".to_string());
                }
            }
        }
        for slot_id in [CINNAMON_TOGGLE_ID, CINNAMON_DUMP_ID] {
            let schema = format!(
                "org.cinnamon.desktop.keybindings.custom-keybinding:/org/cinnamon/desktop/keybindings/custom-keybindings/{slot_id}/"
            );
            for key in ["name", "command", "binding"] {
                let _ = run_gsettings(&["reset", &schema, key]);
            }
        }

        // 3. MATE Marco keybindings (command-1..=12)
        for slot in 1..=12u8 {
            let cmd_key = format!("command-{slot}");
            let run_key = format!("run-command-{slot}");
            let (ok_m, out_m) =
                run_gsettings(&["get", "org.mate.Marco.keybinding-commands", &cmd_key]);
            if ok_m && out_m.to_ascii_lowercase().contains("clipfloat") {
                let (r1, _) =
                    run_gsettings(&["reset", "org.mate.Marco.keybinding-commands", &cmd_key]);
                let (r2, _) =
                    run_gsettings(&["reset", "org.mate.Marco.global-keybindings", &run_key]);
                if r1 || r2 {
                    cleaned.push(format!("mate:{cmd_key}"));
                }
            }
        }
    }

    // 4. XFCE shortcuts via xfconf-query
    if which("xfconf-query").is_some() {
        let (ok_x, out_x) = run_cmd(
            "xfconf-query",
            &["-c", "xfce4-keyboard-shortcuts", "-p", "/commands/custom", "-l", "-v"],
        );
        if ok_x {
            for line in out_x.lines() {
                let mut parts = line.split_whitespace();
                let Some(prop) = parts.next() else {
                    continue;
                };
                if !prop.starts_with("/commands/custom/") {
                    continue;
                }
                if line.to_ascii_lowercase().contains("clipfloat") {
                    let (ok_r, _) = run_cmd(
                        "xfconf-query",
                        &["-c", "xfce4-keyboard-shortcuts", "-p", prop, "-r"],
                    );
                    if ok_r {
                        cleaned.push(format!("xfce:{prop}"));
                    }
                }
            }
        }
    }

    // 5. KDE INI configs (strict [Section] boundary tracking, only if file exists)
    for kde_file in ["kglobalshortcutsrc", "khotkeysrc"] {
        let path = config_home.join(kde_file);
        if clean_ini_clipfloat_sections(&path) {
            cleaned.push(format!("kde:{}", path.display()));
        }
    }

    // 6. Hyprland, Sway, i3 configs (only if file exists)
    for wm_rel in ["hypr/hyprland.conf", "sway/config", "i3/config"] {
        let path = config_home.join(wm_rel);
        if clean_line_based_hotkey_config(&path) {
            cleaned.push(format!("wm:{}", path.display()));
        }
    }

    // 7. xbindkeys (only if file exists)
    let xbind_path = home_dir.join(".xbindkeysrc");
    if clean_xbindkeysrc(&xbind_path) {
        cleaned.push(format!("xbindkeys:{}", xbind_path.display()));
    }

    cleaned
}

pub fn install_autostart_entry(daemon_cmd: Option<&str>) -> std::io::Result<PathBuf> {
    let autostart_dir = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("autostart");
    fs::create_dir_all(&autostart_dir)?;
    let desktop_file = autostart_dir.join("clipfloat.desktop");
    let default_exec = format!(
        "{} --daemon",
        get_install_bin_dir().join("clipfloat").to_string_lossy()
    );
    let exec_cmd = daemon_cmd.unwrap_or(&default_exec);
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=ClipFloat\n\
         Comment=Floating Windows-style clipboard manager\n\
         Exec={exec_cmd}\n\
         Icon=edit-paste\n\
         Terminal=false\n\
         Categories=Utility;\n\
         X-GNOME-Autostart-enabled=true\n\
         X-GNOME-Autostart-Delay=2\n"
    );
    fs::write(&desktop_file, content)?;
    Ok(desktop_file)
}
