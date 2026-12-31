"""Configuration and paths management for ClipFloat (100% user-space)."""

from __future__ import annotations

import json
import os
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional


DEFAULT_IGNORED_APPS = [
    "keepassxc",
    "1password",
    "bitwarden",
    "enpass",
    "pass",
    "gnome-keyring",
    "seahorse",
]

DEFAULT_TERMINAL_APPS = [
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
]


def get_data_dir() -> Path:
    xdg_data = os.environ.get("XDG_DATA_HOME")
    base = Path(xdg_data) if xdg_data else Path.home() / ".local" / "share"
    path = base / "clipfloat"
    path.mkdir(parents=True, exist_ok=True)
    return path


def get_blobs_dir() -> Path:
    path = get_data_dir() / "blobs"
    path.mkdir(parents=True, exist_ok=True)
    return path


def get_emoji_cache_dir() -> Path:
    path = get_data_dir() / "emoji_cache"
    path.mkdir(parents=True, exist_ok=True)
    return path


def get_gif_cache_dir() -> Path:
    path = get_data_dir() / "gif_cache"
    path.mkdir(parents=True, exist_ok=True)
    return path


def get_config_path() -> Path:
    return get_data_dir() / "config.json"


def get_db_path() -> Path:
    return get_data_dir() / "history.db"


def get_socket_path() -> str:
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    if runtime and os.path.isdir(runtime) and os.access(runtime, os.W_OK):
        return os.path.join(runtime, "clipfloat.sock")
    return f"/tmp/clipfloat-{os.getuid()}.sock"


def get_boot_id() -> str:
    try:
        return Path("/proc/sys/kernel/random/boot_id").read_text().strip()
    except OSError:
        return ""


@dataclass
class ClipFloatConfig:
    max_history: int = 50  # 0 means unlimited
    max_pinned: int = 15  # 0 means unlimited
    protect_pinned: bool = True
    max_item_size_mb: float = 5.0
    max_image_cache_mb: float = 50.0
    max_gif_cache_mb: float = 50.0
    clear_unpinned_on_boot: bool = False
    deduplicate: bool = True
    auto_paste: bool = True
    paste_delay_ms: int = 90
    window_opacity: float = 0.99
    window_width: int = 412
    window_height: int = 570
    hotkey: str = "<Super>v"
    dump_hotkey: str = "<Super><Alt>v"
    dump_separator: str = "\n"
    dump_order: str = "oldest_first"  # "oldest_first" | "newest_first"
    dump_scope: str = "all"  # "all" | "filtered" | "pinned" | "selected"
    enable_x11_persistence: bool = True
    auto_check_updates_on_boot: bool = True
    auto_update: bool = False
    anti_screenshot: bool = False
    block_browser_passwords: bool = True
    auto_clear_unpinned_enabled: bool = False
    auto_clear_unpinned_minutes: int = 30
    clear_unpinned_on_lock: bool = False
    gif_provider: str = "klipy"  # "klipy" | "giphy"
    gif_api_key: str = ""
    gif_paste_mode: str = "url"  # "url" | "image"
    recent_emojis: List[str] = field(default_factory=list)
    recent_kaomojis: List[str] = field(default_factory=list)
    recent_symbols: List[str] = field(default_factory=list)
    recent_gifs: List[Dict[str, Any]] = field(default_factory=list)
    favorite_gifs: List[Dict[str, Any]] = field(default_factory=list)
    ignored_apps: List[str] = field(default_factory=lambda: list(DEFAULT_IGNORED_APPS))
    terminal_apps: List[str] = field(default_factory=lambda: list(DEFAULT_TERMINAL_APPS))
    last_boot_id: str = ""
    _path: Optional[Path] = field(default=None, repr=False, compare=False)

    @classmethod
    def load(cls, path: Path | None = None) -> "ClipFloatConfig":
        cfg_path = path or get_config_path()
        if not cfg_path.exists():
            cfg = cls(_path=cfg_path)
            cfg.save(cfg_path)
            return cfg
        try:
            raw = json.loads(cfg_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return cls(_path=cfg_path)
        if not isinstance(raw, dict):
            return cls(_path=cfg_path)

        valid_fields = {k for k in cls.__dataclass_fields__.keys() if not k.startswith("_")}
        filtered = {k: v for k, v in raw.items() if k in valid_fields}
        try:
            cfg = cls(**filtered, _path=cfg_path)
            cfg.sanitize()
            return cfg
        except Exception:
            return cls(_path=cfg_path)

    def sanitize(self) -> None:
        def _int(val: Any, default: int, lo: int, hi: int) -> int:
            try:
                return max(lo, min(int(val), hi))
            except (TypeError, ValueError):
                return default

        def _flt(val: Any, default: float, lo: float, hi: float) -> float:
            try:
                f = float(val)
                if f != f:  # NaN check
                    return default
                return max(lo, min(f, hi))
            except (TypeError, ValueError):
                return default

        self.max_history = _int(self.max_history, 50, 0, 10000)
        self.max_pinned = _int(self.max_pinned, 15, 0, 500)
        self.max_item_size_mb = _flt(self.max_item_size_mb, 5.0, 0.5, 100.0)
        self.max_image_cache_mb = _flt(self.max_image_cache_mb, 50.0, 5.0, 1000.0)
        self.max_gif_cache_mb = _flt(self.max_gif_cache_mb, 50.0, 10.0, 500.0)
        self.auto_clear_unpinned_minutes = _int(self.auto_clear_unpinned_minutes, 30, 1, 480)
        self.paste_delay_ms = _int(self.paste_delay_ms, 90, 20, 500)
        self.window_opacity = _flt(self.window_opacity, 0.99, 0.60, 1.0)
        self.window_width = _int(self.window_width, 412, 320, 680)
        self.window_height = _int(self.window_height, 570, 400, 920)
        if not isinstance(self.ignored_apps, list):
            self.ignored_apps = list(DEFAULT_IGNORED_APPS)
        if not isinstance(self.terminal_apps, list):
            self.terminal_apps = list(DEFAULT_TERMINAL_APPS)
        if not isinstance(self.recent_emojis, list):
            self.recent_emojis = []
        if not isinstance(self.recent_kaomojis, list):
            self.recent_kaomojis = []
        if not isinstance(self.recent_symbols, list):
            self.recent_symbols = []
        if not isinstance(self.recent_gifs, list):
            self.recent_gifs = []
        if not isinstance(self.favorite_gifs, list):
            self.favorite_gifs = []
        if self.dump_order not in ("oldest_first", "newest_first"):
            self.dump_order = "oldest_first"
        if self.dump_scope not in ("all", "filtered", "pinned", "selected"):
            self.dump_scope = "all"
        if self.gif_provider not in ("klipy", "giphy"):
            self.gif_provider = "klipy"
        if self.gif_paste_mode not in ("url", "image"):
            self.gif_paste_mode = "url"
        self.recent_emojis = list(dict.fromkeys(str(x) for x in self.recent_emojis if x))[:24]
        self.recent_kaomojis = list(dict.fromkeys(str(x) for x in self.recent_kaomojis if x))[:16]
        self.recent_symbols = list(dict.fromkeys(str(x) for x in self.recent_symbols if x))[:24]
        # Deduplicate recent GIFs by full_url (keep newest first, cap at 60)
        seen_gif_urls = set()
        dedup_gifs = []
        for g in self.recent_gifs:
            if not isinstance(g, dict):
                continue
            url = str(g.get("full_url") or "")
            if url and url not in seen_gif_urls:
                seen_gif_urls.add(url)
                dedup_gifs.append(g)
        self.recent_gifs = dedup_gifs[:60]

    def record_recent(self, kind: str, value: str) -> None:
        attr = f"recent_{kind}"
        cur = list(getattr(self, attr, []))
        cur = [x for x in cur if x != value]
        cur.insert(0, value)
        setattr(self, attr, cur[:24])
        self.save()

    def record_recent_gif(self, gif_dict: Dict[str, Any]) -> None:
        url = str(gif_dict.get("full_url") or "")
        if not url:
            return
        self.recent_gifs = [g for g in self.recent_gifs if g.get("full_url") != url]
        self.recent_gifs.insert(0, dict(gif_dict))
        self.recent_gifs = self.recent_gifs[:60]
        self.save()

    def clear_recent_gifs(self) -> None:
        self.recent_gifs = []
        self.save()

    def clear_recent_emojis(self) -> None:
        self.recent_emojis = []
        self.save()

    def clear_recent_kaomojis(self) -> None:
        self.recent_kaomojis = []
        self.save()

    def clear_recent_symbols(self) -> None:
        self.recent_symbols = []
        self.save()

    def save(self, path: Path | None = None) -> None:
        self.sanitize()
        cfg_path = path or self._path or get_config_path()
        self._path = cfg_path
        cfg_path.parent.mkdir(parents=True, exist_ok=True)
        payload = {k: v for k, v in asdict(self).items() if not k.startswith("_")}
        tmp = cfg_path.parent / f".{cfg_path.name}.{os.getpid()}.tmp"
        tmp.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
        tmp.replace(cfg_path)


def decode_escape_separator(sep: str) -> str:
    """Convert user-typed escape sequences like '\\n' or '\\t' into real characters."""
    return (
        sep.replace("\\r\\n", "\r\n")
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\r", "\r")
    )


def encode_escape_separator(sep: str) -> str:
    """Display separator escapes cleanly inside an input field."""
    return (
        sep.replace("\r\n", "\\r\\n")
        .replace("\n", "\\n")
        .replace("\t", "\\t")
        .replace("\r", "\\r")
    )


def format_hotkey_label(binding: str) -> str:
    """Human-readable label for a GNOME accelerator like '<Super><Alt>v' -> 'Win+Alt+V'."""
    parts = (
        binding.replace("<Super>", "Win+")
        .replace("<Control>", "Ctrl+")
        .replace("<Alt>", "Alt+")
        .replace("<Shift>", "Shift+")
    )
    if "+" in parts:
        head, tail = parts.rsplit("+", 1)
        return f"{head}+{tail.upper()}"
    return parts.upper()
