"""Content classifier and color/URL/code/file detector for clipboard items."""

from __future__ import annotations

import base64
import colorsys
import json
import math
import os
import re
import urllib.parse
from collections import Counter
from typing import Optional, Tuple

HEX_COLOR_RE = re.compile(r"^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$")
RGB_COLOR_RE = re.compile(
    r"^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})(?:\s*,\s*([01](?:\.\d+)?|\.\d+))?\s*\)$",
    re.IGNORECASE,
)
HSL_COLOR_RE = re.compile(
    r"^hsla?\(\s*(\d{1,3})(?:deg)?\s*,\s*(\d{1,3})%\s*,\s*(\d{1,3})%(?:\s*,\s*([01](?:\.\d+)?|\.\d+))?\s*\)$",
    re.IGNORECASE,
)
URL_RE = re.compile(r"^(?:https?|ftp|ssh)://\S+$", re.IGNORECASE)
SSH_SCP_URL_RE = re.compile(
    r"^[A-Za-z0-9._-]+@[A-Za-z0-9.-]+(?:\.[A-Za-z]{2,}|\d+):[^\s]+$"
)
FILE_URI_RE = re.compile(r"^file:///[^\r\n]+$", re.IGNORECASE)

IMAGE_FILE_EXTENSIONS = frozenset(
    {
        ".png",
        ".jpg",
        ".jpeg",
        ".webp",
        ".gif",
        ".bmp",
        ".tif",
        ".tiff",
        ".ico",
        ".jfif",
        ".pbm",
        ".pgm",
        ".ppm",
        ".xbm",
        ".xpm",
        ".avif",
        ".heic",
        ".heif",
    }
)

FILE_MANAGER_APP_TOKENS = (
    "nautilus",
    "dolphin",
    "thunar",
    "nemo",
    "pcmanfm",
    "caja",
    "spacefm",
    "krusader",
    "doublecmd",
    "konqueror",
    "ranger",
    "yazi",
)

MEDIA_VIEWER_APP_TOKENS = (
    "eog",
    "loupe",
    "gwenview",
    "ristretto",
    "nomacs",
    "feh",
    "sxiv",
    "nsxiv",
    "qimgv",
    "viewnior",
    "xviewer",
    "eom",
    "shotwell",
    "gthumb",
    "geeqie",
    "mirage",
    "pix",
    "imv",
    "swayimg",
    "phototonic",
    "lximage",
    "qview",
    "digikam",
    "oculante",
    "koko",
    "gimp",
    "krita",
    "inkscape",
    "darktable",
    "rawtherapee",
    "vlc",
    "mpv",
    "totem",
    "celluloid",
    "haruna",
    "smplayer",
    "image-viewer",
    "eye-of",
    "nautiluspreviewer",
    "sushi",
)

CODE_PATTERNS = [
    re.compile(r"^\s*(?:#include|import\s+\w|from\s+\w+\s+import|def\s+\w+\(|class\s+\w+|fn\s+\w+|func\s+\w+|public\s+|private\s+|const\s+\w+\s*=|let\s+\w+\s*=|var\s+\w+\s*=|export\s+|SELECT\s+.+\s+FROM\s+)", re.MULTILINE),
    re.compile(r"^\s*(?:git|docker|kubectl|gcc|g\+\+|clang|make|cmake|cargo|npm|pip3?|python3?|chmod|chown|curl|ssh|scp|rsync|grep|awk|sed|find|systemctl|xprop|gsettings)\s+", re.MULTILINE),
    re.compile(r"(?:=>|->|::|!==|===|\{\s*\n|\n\s*\}|;\s*$)", re.MULTILINE),
]

BROWSER_APP_TOKENS = (
    "firefox",
    "zen",
    "navigator",
    "chrome",
    "chromium",
    "brave",
    "vivaldi",
    "opera",
    "edge",
    "librewolf",
    "waterfox",
    "floorp",
    "epiphany",
    "falkon",
)

SENSITIVE_TITLE_KEYWORDS = (
    "about:logins",
    "logins and passwords",
    "passwords —",
    "passwords - ",
    "password manager",
    "google password manager",
    "saved passwords",
    "bitwarden",
    "1password",
    "proton pass",
    "lastpass",
    "dashlane",
    "nordpass",
    "keeper vault",
    "vaultwarden",
    "keeweb",
    "enpass",
    "roboform",
    "icloud passwords",
)

_EXPLICIT_SECRET_PATTERNS = (
    re.compile(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----"),
    re.compile(r"^(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}$"),
    re.compile(r"^github_pat_[A-Za-z0-9_]{20,}$"),
    re.compile(r"^glpat-[A-Za-z0-9_-]{20,}$"),
    re.compile(r"^sk(?:_live|_test|-proj|-ant)-[A-Za-z0-9_-]{16,}$"),
    re.compile(r"^xox[baprs]-[A-Za-z0-9-]{16,}$"),
    re.compile(r"^AKIA[0-9A-Z]{16}$"),
    re.compile(r"^AIzaSy[0-9A-Za-z_-]{33}$"),
)

_HEX_OR_UUID_RE = re.compile(r"^[0-9a-fA-F-]+$")
_SIMPLE_EMAIL_RE = re.compile(r"^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$")
_VERSION_RE = re.compile(r"^v?\d+\.\d+(?:\.\d+)?(?:[-+][A-Za-z0-9.-]+)?$")
_DOMAIN_OR_HOST_PATH_RE = re.compile(
    r"^(?:localhost|[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+)(?::\d{1,5})?(?:/\S*)?$"
)
_DOCKER_TAG_RE = re.compile(r"^[a-z0-9][a-z0-9._/-]*:[A-Za-z0-9._-]{1,64}$")
_ISO_DATETIME_RE = re.compile(
    r"^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?$",
    re.IGNORECASE,
)
_REPO_OR_RELPATH_RE = re.compile(
    r"^(?:@[A-Za-z0-9._-]+/[A-Za-z0-9._-]+(?:@[A-Za-z0-9._+-]+)?|"
    r"[A-Za-z0-9._-]+/[A-Za-z0-9._-]+(?:\.[A-Za-z0-9]{1,8}|:[A-Za-z0-9._-]+)?)$"
)
_KNOWN_BENIGN_EXTS = (
    ".git",
    ".py",
    ".js",
    ".ts",
    ".tsx",
    ".jsx",
    ".c",
    ".h",
    ".cpp",
    ".hpp",
    ".rs",
    ".go",
    ".java",
    ".md",
    ".txt",
    ".json",
    ".yaml",
    ".yml",
    ".toml",
    ".ini",
    ".cfg",
    ".conf",
    ".sh",
    ".zsh",
    ".bash",
    ".pdf",
    ".png",
    ".jpg",
    ".jpeg",
    ".webp",
    ".gif",
    ".svg",
    ".bmp",
    ".zip",
    ".tar",
    ".gz",
    ".xz",
    ".html",
    ".css",
    ".sql",
    ".db",
    ".log",
    ".csv",
)


def is_browser_app(source_app: str) -> bool:
    low = (source_app or "").lower()
    return any(tok in low for tok in BROWSER_APP_TOKENS)


def is_file_manager_app(source_app: str) -> bool:
    low = (source_app or "").lower()
    return any(tok in low for tok in FILE_MANAGER_APP_TOKENS)


def is_media_viewer_app(source_app: str) -> bool:
    low = (source_app or "").lower()
    return any(tok in low for tok in MEDIA_VIEWER_APP_TOKENS)


def is_image_file_path(path: str) -> bool:
    if not path:
        return False
    _, ext = os.path.splitext(path.strip())
    return ext.lower() in IMAGE_FILE_EXTENSIONS


def git_ssh_to_https_url(text: str) -> str:
    """Convert SCP-style Git SSH URL (git@github.com:user/repo.git) to browsable HTTPS URL."""
    s = (text or "").strip()
    if SSH_SCP_URL_RE.match(s):
        user_host, repo_path = s.split(":", 1)
        host = user_host.split("@", 1)[1]
        repo_path = repo_path.lstrip("/")
        if repo_path.endswith(".git"):
            repo_path = repo_path[:-4]
        return f"https://{host}/{repo_path}"
    if s.lower().startswith("ssh://"):
        parsed = urllib.parse.urlparse(s)
        if parsed.hostname:
            repo_path = parsed.path.lstrip("/")
            if repo_path.endswith(".git"):
                repo_path = repo_path[:-4]
            return f"https://{parsed.hostname}/{repo_path}"
    return s


def is_sensitive_window_title(title: str) -> bool:
    """Detect browser password manager pages and web vaults from X11 window titles."""
    low = (title or "").strip().lower()
    if not low:
        return False
    return any(kw in low for kw in SENSITIVE_TITLE_KEYWORDS)


def _shannon_entropy(s: str) -> float:
    if not s:
        return 0.0
    counts = Counter(s)
    n = len(s)
    return -sum((c / n) * math.log2(c / n) for c in counts.values())


def looks_like_password_or_secret(text: str, from_browser: bool = False) -> bool:
    """Detect private keys, API tokens, and generated passwords with low false positives."""
    s = (text or "").strip()
    if not s:
        return False

    for pat in _EXPLICIT_SECRET_PATTERNS:
        if pat.search(s):
            return True

    # Generated passwords are single tokens without whitespace
    if len(s) < 8 or len(s) > 64 or any(ch.isspace() for ch in s):
        return False

    # Exclude common benign structured tokens (URLs, SSH/Git SCP URLs, paths, domains, Docker tags, dates)
    if "://" in s or s.startswith(("/", "~/", "./", "../")) or parse_color_hex(s) is not None:
        return False
    if (
        _HEX_OR_UUID_RE.match(s)
        or _SIMPLE_EMAIL_RE.match(s)
        or _VERSION_RE.match(s)
        or SSH_SCP_URL_RE.match(s)
        or _DOMAIN_OR_HOST_PATH_RE.match(s)
        or _DOCKER_TAG_RE.match(s)
        or _ISO_DATETIME_RE.match(s)
    ):
        return False
    if _REPO_OR_RELPATH_RE.match(s):
        low = s.lower()
        if low.endswith(_KNOWN_BENIGN_EXTS) or s.startswith("@"):
            return False
        # Exclude owner/repo or remote/branch unless segments show random digit-scattering
        seg_transitions = sum(
            1 for a, b in zip(s, s[1:]) if a.isdigit() != b.isdigit()
        )
        if seg_transitions <= 2:
            return False
    if any(tok in s for tok in ("()", "[]", "{}", "->", "=>", "::", "==", "!=", ";")):
        return False
    # Exclude normal file paths / filenames with extensions like report_2026.pdf
    if "/" in s and s.count("/") >= 2:
        return False

    has_upper = any(c.isupper() for c in s)
    has_lower = any(c.islower() for c in s)
    has_digit = any(c.isdigit() for c in s)
    has_symbol = any(not c.isalnum() for c in s)
    classes = int(has_upper) + int(has_lower) + int(has_digit) + int(has_symbol)

    if classes < 3:
        return False

    entropy = _shannon_entropy(s)

    # Strong 4-class generated password (any app, e.g. k9#Tm2!vQ8xP4$nR)
    if classes == 4 and len(s) >= 10 and entropy >= 3.2:
        return True

    # Browser-copied 3-class generated password (e.g. Xy7mP9qR2vK8wL4z or pass-9#kM2!zQ)
    if from_browser and len(s) >= 12 and entropy >= 3.5:
        if has_symbol:
            # Exclude snake_case / kebab-case identifiers with only '_' or '-' and a trailing number
            non_ident_syms = [c for c in s if not c.isalnum() and c not in ("_", "-", ".")]
            if non_ident_syms:
                return True
        # Mixed upper + lower + scattered digits (at least 2 separate digit/non-digit transitions inside)
        if has_upper and has_lower and has_digit:
            transitions = sum(
                1 for a, b in zip(s, s[1:]) if a.isdigit() != b.isdigit()
            )
            if transitions >= 3:
                return True

    return False


def parse_color_hex(text: str) -> Optional[str]:
    """Return a normalized '#RRGGBB' hex string if text represents a CSS color."""
    s = text.strip()
    if not s or len(s) > 48:
        return None

    if HEX_COLOR_RE.match(s):
        body = s[1:]
        if len(body) in (3, 4):
            r, g, b = body[0] * 2, body[1] * 2, body[2] * 2
            return f"#{r}{g}{b}".upper()
        return f"#{body[:6]}".upper()

    m = RGB_COLOR_RE.match(s)
    if m:
        r, g, b = int(m.group(1)), int(m.group(2)), int(m.group(3))
        if max(r, g, b) <= 255:
            return f"#{r:02X}{g:02X}{b:02X}"

    m = HSL_COLOR_RE.match(s)
    if m:
        h, sat, light = int(m.group(1)), int(m.group(2)), int(m.group(3))
        if h <= 360 and sat <= 100 and light <= 100:
            r_f, g_f, b_f = colorsys.hls_to_rgb(h / 360.0, light / 100.0, sat / 100.0)
            return f"#{int(round(r_f * 255)):02X}{int(round(g_f * 255)):02X}{int(round(b_f * 255)):02X}"

    return None


def classify_text(text: str) -> str:
    """Classify text content into 'color', 'url', 'file', 'code', or 'text'."""
    stripped = text.strip()
    if not stripped:
        return "text"

    if parse_color_hex(stripped) is not None:
        return "color"

    lines = stripped.splitlines()
    if len(lines) == 1:
        if URL_RE.match(stripped) or SSH_SCP_URL_RE.match(stripped):
            return "url"
        if FILE_URI_RE.match(stripped):
            return "file"
        if stripped.startswith(("/", "~/")) and " " not in stripped and len(stripped) < 260:
            expanded = os.path.expanduser(stripped)
            if os.path.exists(expanded):
                return "file"

    if all(FILE_URI_RE.match(line.strip()) for line in lines if line.strip()):
        return "file"

    code_score = 0
    for idx, pat in enumerate(CODE_PATTERNS):
        if pat.search(stripped):
            code_score += 1
            # Shell / compiler CLI commands (pattern index 1) are always code on 1 line
            if idx == 1:
                return "code"
    if code_score >= 1 and (len(lines) >= 2 or any(ch in stripped for ch in ("(", "{", ";", "|", "&&", "==", "->"))):
        return "code"
    if len(lines) >= 3:
        indented = sum(1 for ln in lines if ln.startswith(("  ", "\t")))
        if indented >= 2 and any(ch in stripped for ch in ("{", "}", ";", "():", "=>", "def ", "return ")):
            return "code"

    return "text"


def make_preview(text: str, max_lines: int = 3, max_chars: int = 240) -> str:
    """Build a compact preview string for a clipboard card."""
    lines = text.splitlines()
    if not lines:
        return ""
    clipped_lines = []
    for line in lines[:max_lines]:
        cleaned = line.rstrip()
        if len(cleaned) > 100:
            cleaned = cleaned[:97] + "..."
        clipped_lines.append(cleaned)
    preview = "\n".join(clipped_lines)
    if len(preview) > max_chars:
        preview = preview[: max_chars - 3] + "..."
    elif len(lines) > max_lines:
        preview += " …"
    return preview


def format_size(num_bytes: int) -> str:
    if num_bytes < 1024:
        return f"{num_bytes} B"
    if num_bytes < 1024 * 1024:
        return f"{num_bytes / 1024:.1f} KB"
    return f"{num_bytes / (1024 * 1024):.2f} MB"


def format_relative_time(timestamp: float, now: float) -> str:
    delta = max(0, int(now - timestamp))
    if delta < 5:
        return "just now"
    if delta < 60:
        return f"{delta}s ago"
    mins = delta // 60
    if mins < 60:
        return f"{mins}m ago"
    hours = mins // 60
    if hours < 24:
        return f"{hours}h ago"
    days = hours // 24
    if days < 30:
        return f"{days}d ago"
    months = days // 30
    return f"{months}mo ago"


def format_dump_text(
    items: list,
    separator: str = "\n",
    order: str = "oldest_first",
) -> Tuple[str, int]:
    """Join text-like clipboard items for 'Dump All'.

    Returns (joined_text, included_item_count).
    """
    text_items = [it for it in items if it.item_type != "image" and it.text_content is not None]
    if order == "oldest_first":
        # Incoming items are typically newest-first; sort ascending by updated_at / id
        ordered = sorted(text_items, key=lambda x: (x.updated_at, x.id))
    else:
        ordered = sorted(text_items, key=lambda x: (x.updated_at, x.id), reverse=True)

    joined = separator.join(it.text_content for it in ordered)
    return joined, len(ordered)


def transform_text(text: str, mode: str) -> Tuple[Optional[str], str]:
    """Apply a practical developer/text transform. Returns (transformed_text, status_or_error)."""
    if text is None:
        return None, "Empty item"

    if mode == "strip_single_line":
        out = " ".join(part.strip() for part in text.splitlines() if part.strip())
        out = re.sub(r"[ \t]{2,}", " ", out).strip()
        return out, "Trimmed to single line"

    if mode == "strip_trim":
        lines = [ln.strip() for ln in text.splitlines()]
        out = "\n".join(lines).strip()
        return out, "Trimmed whitespace"

    if mode == "upper":
        return text.upper(), "Converted to UPPERCASE"

    if mode == "lower":
        return text.lower(), "Converted to lowercase"

    if mode == "pretty_json":
        try:
            obj = json.loads(text)
            return json.dumps(obj, indent=2, ensure_ascii=False), "Pretty-printed JSON"
        except Exception as exc:
            return None, f"Invalid JSON: {str(exc)[:42]}"

    if mode == "minify_json":
        try:
            obj = json.loads(text)
            return json.dumps(obj, separators=(",", ":"), ensure_ascii=False), "Minified JSON"
        except Exception as exc:
            return None, f"Invalid JSON: {str(exc)[:42]}"

    if mode == "url_decode":
        return urllib.parse.unquote(text), "URL-decoded"

    if mode == "url_encode":
        return urllib.parse.quote(text.strip(), safe=""), "URL-encoded"

    if mode == "base64_decode":
        try:
            raw = "".join(text.strip().split())
            pad = (-len(raw)) % 4
            decoded = base64.b64decode(raw + ("=" * pad), validate=True)
            return decoded.decode("utf-8"), "Base64-decoded"
        except Exception:
            return None, "Not valid UTF-8 Base64"

    if mode == "base64_encode":
        encoded = base64.b64encode(text.encode("utf-8")).decode("ascii")
        return encoded, "Base64-encoded"

    return None, f"Unknown transform: {mode}"
