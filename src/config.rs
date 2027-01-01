//! Configuration and user-space path management for ClipFloat (100% compatible with v3.x config.json).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const CURRENT_CONFIG_VERSION: u32 = 2;

fn default_legacy_config_version() -> u32 {
    0
}

pub const DEFAULT_IGNORED_APPS: &[&str] = &[
    "keepassxc",
    "1password",
    "bitwarden",
    "enpass",
    "pass",
    "gnome-keyring",
    "seahorse",
];

pub const DEFAULT_TERMINAL_APPS: &[&str] = &[
    "terminator",
    "gnome-terminal",
    "gnome-terminal-server",
    "kitty",
    "alacritty",
    "wezterm",
    "wezterm-gui",
    "konsole",
    "tilix",
    "xterm",
    "uxterm",
    "urxvt",
    "rxvt",
    "st",
    "foot",
    "xfce4-terminal",
    "lxterminal",
    "mate-terminal",
    "sakura",
    "guake",
    "tilda",
    "hyper",
    "tabby",
    "warp-terminal",
    "ghostty",
];

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// Primary hidden ClipFloat directory in user's home: `~/.ClipFloat` (or `$CLIPFLOAT_HOME`).
pub fn get_clipfloat_home() -> PathBuf {
    if let Some(custom) = env::var_os("CLIPFLOAT_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(custom);
    }
    home_dir().join(".ClipFloat")
}

/// Installed binary directory inside hidden `~/.ClipFloat/bin`.
pub fn get_install_bin_dir() -> PathBuf {
    get_clipfloat_home().join("bin")
}

/// Legacy XDG data directory (`~/.local/share/clipfloat`) used by ClipFloat v1.x–v4.0.0.
pub fn get_legacy_data_dir() -> PathBuf {
    let base = env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local").join("share"));
    base.join("clipfloat")
}

pub fn get_data_dir() -> PathBuf {
    let path = get_clipfloat_home();
    let _ = fs::create_dir_all(&path);
    path
}

pub fn get_blobs_dir() -> PathBuf {
    let path = get_data_dir().join("blobs");
    let _ = fs::create_dir_all(&path);
    path
}

pub fn get_emoji_cache_dir() -> PathBuf {
    let path = get_data_dir().join("emoji_cache");
    let _ = fs::create_dir_all(&path);
    path
}

pub fn get_gif_cache_dir() -> PathBuf {
    let path = get_data_dir().join("gif_cache");
    let _ = fs::create_dir_all(&path);
    path
}

pub fn get_config_path() -> PathBuf {
    get_data_dir().join("config.json")
}

pub fn get_db_path() -> PathBuf {
    get_data_dir().join("history.db")
}

pub fn get_socket_path() -> PathBuf {
    if let Some(rt) = env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        let rt_path = PathBuf::from(rt);
        if rt_path.is_dir() {
            return rt_path.join("clipfloat.sock");
        }
    }
    let uid = unsafe { libc::getuid() };
    PathBuf::from(format!("/tmp/clipfloat-{uid}.sock"))
}

pub fn get_boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GifRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub preview_url: String,
    #[serde(default)]
    pub full_url: String,
    #[serde(default)]
    pub tags: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipFloatConfig {
    pub max_history: i64,
    pub max_pinned: i64,
    pub protect_pinned: bool,
    pub max_item_size_mb: f64,
    pub max_image_cache_mb: f64,
    pub max_gif_cache_mb: f64,
    pub clear_unpinned_on_boot: bool,
    pub deduplicate: bool,
    pub auto_paste: bool,
    pub paste_delay_ms: i64,
    pub window_opacity: f64,
    pub window_width: i32,
    pub window_height: i32,
    pub hotkey: String,
    pub dump_hotkey: String,
    pub dump_separator: String,
    pub dump_order: String,
    pub dump_scope: String,
    pub enable_x11_persistence: bool,
    pub auto_check_updates_on_boot: bool,
    pub auto_update: bool,
    pub anti_screenshot: bool,
    pub block_browser_passwords: bool,
    pub auto_clear_unpinned_enabled: bool,
    pub auto_clear_unpinned_minutes: i64,
    pub clear_unpinned_on_lock: bool,
    pub gif_provider: String,
    pub gif_api_key: String,
    pub gif_paste_mode: String,
    pub recent_emojis: Vec<String>,
    pub recent_kaomojis: Vec<String>,
    pub recent_symbols: Vec<String>,
    pub recent_gifs: Vec<GifRecord>,
    pub favorite_gifs: Vec<GifRecord>,
    pub ignored_apps: Vec<String>,
    pub terminal_apps: Vec<String>,
    pub last_boot_id: String,
    #[serde(default = "default_legacy_config_version")]
    pub config_version: u32,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

impl Default for ClipFloatConfig {
    fn default() -> Self {
        Self {
            max_history: 50,
            max_pinned: 15,
            protect_pinned: true,
            max_item_size_mb: 5.0,
            max_image_cache_mb: 50.0,
            max_gif_cache_mb: 50.0,
            clear_unpinned_on_boot: true,
            deduplicate: true,
            auto_paste: true,
            paste_delay_ms: 90,
            window_opacity: 0.99,
            window_width: 412,
            window_height: 570,
            hotkey: "<Super>v".to_string(),
            dump_hotkey: "<Super><Alt>v".to_string(),
            dump_separator: "\n".to_string(),
            dump_order: "oldest_first".to_string(),
            dump_scope: "all".to_string(),
            enable_x11_persistence: true,
            auto_check_updates_on_boot: true,
            auto_update: true,
            anti_screenshot: false,
            block_browser_passwords: true,
            auto_clear_unpinned_enabled: false,
            auto_clear_unpinned_minutes: 30,
            clear_unpinned_on_lock: false,
            gif_provider: "klipy".to_string(),
            gif_api_key: String::new(),
            gif_paste_mode: "url".to_string(),
            recent_emojis: Vec::new(),
            recent_kaomojis: Vec::new(),
            recent_symbols: Vec::new(),
            recent_gifs: Vec::new(),
            favorite_gifs: Vec::new(),
            ignored_apps: DEFAULT_IGNORED_APPS.iter().map(|s| (*s).to_string()).collect(),
            terminal_apps: DEFAULT_TERMINAL_APPS.iter().map(|s| (*s).to_string()).collect(),
            last_boot_id: String::new(),
            config_version: CURRENT_CONFIG_VERSION,
            path: None,
        }
    }
}

impl ClipFloatConfig {
    pub fn load(path: Option<PathBuf>) -> Self {
        let cfg_path = path.unwrap_or_else(get_config_path);
        if !cfg_path.exists() {
            let mut cfg = Self {
                path: Some(cfg_path.clone()),
                ..Self::default()
            };
            let _ = cfg.save();
            return cfg;
        }
        let text = match fs::read_to_string(&cfg_path) {
            Ok(t) => t,
            Err(_) => {
                return Self {
                    path: Some(cfg_path),
                    ..Self::default()
                }
            }
        };
        let raw: Value = match serde_json::from_str::<Value>(&text) {
            Ok(v) if v.is_object() => v,
            _ => {
                return Self {
                    path: Some(cfg_path),
                    ..Self::default()
                }
            }
        };

        // Try direct deserialize first; if any individual field has corrupt type, fall back to field-by-field recovery.
        let mut cfg = match serde_json::from_value::<Self>(raw.clone()) {
            Ok(c) => c,
            Err(_) => Self::from_value_lenient(&raw),
        };
        cfg.path = Some(cfg_path);
        if cfg.config_version < CURRENT_CONFIG_VERSION {
            cfg.auto_update = true;
            cfg.auto_check_updates_on_boot = true;
            cfg.clear_unpinned_on_boot = true;
            cfg.config_version = CURRENT_CONFIG_VERSION;
            cfg.sanitize();
            let _ = cfg.save();
        } else {
            cfg.sanitize();
        }
        cfg
    }

    pub fn migrate_for_reinstall(path: Option<PathBuf>) -> std::io::Result<Self> {
        let mut cfg = Self::load(path);
        cfg.auto_update = true;
        cfg.auto_check_updates_on_boot = true;
        cfg.clear_unpinned_on_boot = true;
        cfg.config_version = CURRENT_CONFIG_VERSION;
        cfg.save()?;
        Ok(cfg)
    }

    fn from_value_lenient(val: &Value) -> Self {
        let mut cfg = Self::default();
        let Some(obj) = val.as_object() else {
            return cfg;
        };
        let get_i64 = |k: &str, d: i64| obj.get(k).and_then(|v| v.as_i64()).unwrap_or(d);
        let get_f64 = |k: &str, d: f64| obj.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
        let get_bool = |k: &str, d: bool| obj.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
        let get_str = |k: &str, d: &str| {
            obj.get(k)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| d.to_string())
        };
        let get_str_vec = |k: &str, d: Vec<String>| {
            obj.get(k)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or(d)
        };
        let get_gif_vec = |k: &str| {
            obj.get(k)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| serde_json::from_value::<GifRecord>(x.clone()).ok())
                        .collect()
                })
                .unwrap_or_default()
        };

        cfg.max_history = get_i64("max_history", cfg.max_history);
        cfg.max_pinned = get_i64("max_pinned", cfg.max_pinned);
        cfg.protect_pinned = get_bool("protect_pinned", cfg.protect_pinned);
        cfg.max_item_size_mb = get_f64("max_item_size_mb", cfg.max_item_size_mb);
        cfg.max_image_cache_mb = get_f64("max_image_cache_mb", cfg.max_image_cache_mb);
        cfg.max_gif_cache_mb = get_f64("max_gif_cache_mb", cfg.max_gif_cache_mb);
        cfg.clear_unpinned_on_boot = get_bool("clear_unpinned_on_boot", cfg.clear_unpinned_on_boot);
        cfg.deduplicate = get_bool("deduplicate", cfg.deduplicate);
        cfg.auto_paste = get_bool("auto_paste", cfg.auto_paste);
        cfg.paste_delay_ms = get_i64("paste_delay_ms", cfg.paste_delay_ms);
        cfg.window_opacity = get_f64("window_opacity", cfg.window_opacity);
        cfg.window_width = get_i64("window_width", cfg.window_width as i64) as i32;
        cfg.window_height = get_i64("window_height", cfg.window_height as i64) as i32;
        cfg.hotkey = get_str("hotkey", &cfg.hotkey);
        cfg.dump_hotkey = get_str("dump_hotkey", &cfg.dump_hotkey);
        cfg.dump_separator = get_str("dump_separator", &cfg.dump_separator);
        cfg.dump_order = get_str("dump_order", &cfg.dump_order);
        cfg.dump_scope = get_str("dump_scope", &cfg.dump_scope);
        cfg.enable_x11_persistence = get_bool("enable_x11_persistence", cfg.enable_x11_persistence);
        cfg.auto_check_updates_on_boot =
            get_bool("auto_check_updates_on_boot", cfg.auto_check_updates_on_boot);
        cfg.auto_update = get_bool("auto_update", cfg.auto_update);
        cfg.anti_screenshot = get_bool("anti_screenshot", cfg.anti_screenshot);
        cfg.block_browser_passwords =
            get_bool("block_browser_passwords", cfg.block_browser_passwords);
        cfg.auto_clear_unpinned_enabled = get_bool(
            "auto_clear_unpinned_enabled",
            cfg.auto_clear_unpinned_enabled,
        );
        cfg.auto_clear_unpinned_minutes = get_i64(
            "auto_clear_unpinned_minutes",
            cfg.auto_clear_unpinned_minutes,
        );
        cfg.clear_unpinned_on_lock = get_bool("clear_unpinned_on_lock", cfg.clear_unpinned_on_lock);
        cfg.gif_provider = get_str("gif_provider", &cfg.gif_provider);
        cfg.gif_api_key = get_str("gif_api_key", &cfg.gif_api_key);
        cfg.gif_paste_mode = get_str("gif_paste_mode", &cfg.gif_paste_mode);
        cfg.recent_emojis = get_str_vec("recent_emojis", Vec::new());
        cfg.recent_kaomojis = get_str_vec("recent_kaomojis", Vec::new());
        cfg.recent_symbols = get_str_vec("recent_symbols", Vec::new());
        cfg.recent_gifs = get_gif_vec("recent_gifs");
        cfg.favorite_gifs = get_gif_vec("favorite_gifs");
        cfg.ignored_apps = get_str_vec("ignored_apps", cfg.ignored_apps.clone());
        cfg.terminal_apps = get_str_vec("terminal_apps", cfg.terminal_apps.clone());
        cfg.last_boot_id = get_str("last_boot_id", &cfg.last_boot_id);
        cfg.config_version = obj
            .get("config_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        cfg
    }

    pub fn sanitize(&mut self) {
        self.max_history = self.max_history.clamp(0, 10_000);
        self.max_pinned = self.max_pinned.clamp(0, 500);
        self.max_item_size_mb = if self.max_item_size_mb.is_finite() {
            self.max_item_size_mb.clamp(0.5, 100.0)
        } else {
            5.0
        };
        self.max_image_cache_mb = if self.max_image_cache_mb.is_finite() {
            self.max_image_cache_mb.clamp(5.0, 1000.0)
        } else {
            50.0
        };
        self.max_gif_cache_mb = if self.max_gif_cache_mb.is_finite() {
            self.max_gif_cache_mb.clamp(10.0, 500.0)
        } else {
            50.0
        };
        self.auto_clear_unpinned_minutes = self.auto_clear_unpinned_minutes.clamp(1, 480);
        self.paste_delay_ms = self.paste_delay_ms.clamp(20, 500);
        self.window_opacity = if self.window_opacity.is_finite() {
            self.window_opacity.clamp(0.60, 1.0)
        } else {
            0.99
        };
        self.window_width = self.window_width.clamp(320, 680);
        self.window_height = self.window_height.clamp(400, 920);
        if self.dump_order != "oldest_first" && self.dump_order != "newest_first" {
            self.dump_order = "oldest_first".to_string();
        }
        if !matches!(
            self.dump_scope.as_str(),
            "all" | "filtered" | "pinned" | "selected"
        ) {
            self.dump_scope = "all".to_string();
        }
        if self.gif_provider != "klipy" && self.gif_provider != "giphy" {
            self.gif_provider = "klipy".to_string();
        }
        if self.gif_paste_mode != "url" && self.gif_paste_mode != "image" {
            self.gif_paste_mode = "url".to_string();
        }

        dedup_strings(&mut self.recent_emojis, 24);
        dedup_strings(&mut self.recent_kaomojis, 16);
        dedup_strings(&mut self.recent_symbols, 24);

        let mut seen = HashSet::new();
        self.recent_gifs.retain(|g| {
            !g.full_url.is_empty() && seen.insert(g.full_url.clone())
        });
        self.recent_gifs.truncate(60);
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        self.sanitize();
        let cfg_path = self.path.clone().unwrap_or_else(get_config_path);
        self.path = Some(cfg_path.clone());
        if let Some(parent) = cfg_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        let pid = std::process::id();
        let file_name = cfg_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("config.json");
        let tmp = cfg_path.with_file_name(format!(".{file_name}.{pid}.tmp"));
        fs::write(&tmp, body)?;
        fs::rename(&tmp, &cfg_path)?;
        Ok(())
    }

    pub fn save_to(&mut self, path: &Path) -> std::io::Result<()> {
        self.path = Some(path.to_path_buf());
        self.save()
    }

    pub fn record_recent(&mut self, kind: &str, value: &str) {
        let list = match kind {
            "emojis" => &mut self.recent_emojis,
            "kaomojis" => &mut self.recent_kaomojis,
            "symbols" => &mut self.recent_symbols,
            _ => return,
        };
        list.retain(|x| x != value);
        list.insert(0, value.to_string());
        list.truncate(if kind == "kaomojis" { 16 } else { 24 });
        let _ = self.save();
    }

    pub fn record_recent_gif(&mut self, gif: GifRecord) {
        if gif.full_url.is_empty() {
            return;
        }
        self.recent_gifs.retain(|g| g.full_url != gif.full_url);
        self.recent_gifs.insert(0, gif);
        self.recent_gifs.truncate(60);
        let _ = self.save();
    }

    pub fn clear_recent_gifs(&mut self) {
        self.recent_gifs.clear();
        let _ = self.save();
    }

    pub fn clear_recent_emojis(&mut self) {
        self.recent_emojis.clear();
        let _ = self.save();
    }

    pub fn clear_recent_kaomojis(&mut self) {
        self.recent_kaomojis.clear();
        let _ = self.save();
    }

    pub fn clear_recent_symbols(&mut self) {
        self.recent_symbols.clear();
        let _ = self.save();
    }
}

fn dedup_strings(vec: &mut Vec<String>, limit: usize) {
    let mut seen = HashSet::new();
    vec.retain(|s| !s.is_empty() && seen.insert(s.clone()));
    vec.truncate(limit);
}

pub fn decode_escape_separator(sep: &str) -> String {
    sep.replace("\\r\\n", "\r\n")
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\r", "\r")
}

pub fn encode_escape_separator(sep: &str) -> String {
    sep.replace("\r\n", "\\r\\n")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
}

pub fn format_hotkey_label(binding: &str) -> String {
    let parts = binding
        .replace("<Super>", "Win+")
        .replace("<Control>", "Ctrl+")
        .replace("<Alt>", "Alt+")
        .replace("<Shift>", "Shift+");
    if let Some((head, tail)) = parts.rsplit_once('+') {
        format!("{head}+{}", tail.to_uppercase())
    } else {
        parts.to_uppercase()
    }
}
