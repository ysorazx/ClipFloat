"""Content classifier and color/URL/code/file detector for clipboard items."""

from __future__ import annotations

import colorsys
import os
import re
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
URL_RE = re.compile(r"^(?:https?|ftp)://\S+$", re.IGNORECASE)
FILE_URI_RE = re.compile(r"^file:///\S+$", re.IGNORECASE)

CODE_PATTERNS = [
    re.compile(r"^\s*(?:#include|import\s+\w|from\s+\w+\s+import|def\s+\w+\(|class\s+\w+|fn\s+\w+|func\s+\w+|public\s+|private\s+|const\s+\w+\s*=|let\s+\w+\s*=|var\s+\w+\s*=|export\s+|SELECT\s+.+\s+FROM\s+)", re.MULTILINE),
    re.compile(r"^\s*(?:git|docker|kubectl|gcc|g\+\+|clang|make|cmake|cargo|npm|pip3?|python3?|chmod|chown|curl|ssh|scp|rsync|grep|awk|sed|find|systemctl|xprop|gsettings)\s+", re.MULTILINE),
    re.compile(r"(?:=>|->|::|!==|===|\{\s*\n|\n\s*\}|;\s*$)", re.MULTILINE),
]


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
        if URL_RE.match(stripped):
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
