"""Crisp vector SVG icon renderer (Fluent / monoline style) — zero emoji font dependency."""

from __future__ import annotations

from functools import lru_cache
from typing import Dict

from PyQt5.QtCore import QByteArray, QRectF, Qt
from PyQt5.QtGui import QIcon, QPainter, QPixmap
from PyQt5.QtSvg import QSvgRenderer

# All icons use a 24x24 viewBox with clean 1.85px monoline strokes (Windows 11 Fluent style).
_SVG_PATHS: Dict[str, str] = {
    "clipboard": (
        '<rect x="8" y="2.5" width="8" height="3.5" rx="1.2"/>'
        '<path d="M16 4.2h2.2A1.8 1.8 0 0 1 20 6v13.5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a1.8 1.8 0 0 1 1.8-1.8H8"/>'
        '<line x1="8.5" y1="11" x2="15.5" y2="11"/>'
        '<line x1="8.5" y1="15" x2="13.5" y2="15"/>'
    ),
    "emoji": (
        '<circle cx="12" cy="12" r="9"/>'
        '<path d="M8.5 14.3c.9 1.4 2.1 2.1 3.5 2.1s2.6-.7 3.5-2.1"/>'
        '<circle cx="9.2" cy="9.8" r="1.0" fill="{color}" stroke="none"/>'
        '<circle cx="14.8" cy="9.8" r="1.0" fill="{color}" stroke="none"/>'
    ),
    "gif": (
        '<rect x="1.8" y="5.0" width="20.4" height="14.0" rx="3.4" stroke-width="1.85"/>'
        '<path d="M9.8 9.7C9.2 8.9 8.1 8.6 7.0 9.0C5.9 9.5 5.3 10.6 5.3 12.0C5.3 13.7 6.4 15.0 8.1 15.0C8.9 15.0 9.5 14.7 9.9 14.2V12.1H7.9" stroke-width="1.55"/>'
        '<line x1="12.5" y1="8.8" x2="12.5" y2="15.2" stroke-width="1.55"/>'
        '<path d="M15.4 15.2V8.8H19.1" stroke-width="1.55"/>'
        '<line x1="15.4" y1="12.0" x2="18.2" y2="12.0" stroke-width="1.55"/>'
    ),
    "kaomoji": (
        '<path d="M4.4 6.2C2.0 9.0 2.0 15.0 4.4 17.8" stroke-width="1.85"/>'
        '<path d="M19.6 6.2C22.0 9.0 22.0 15.0 19.6 17.8" stroke-width="1.85"/>'
        '<circle cx="8.1" cy="11.2" r="1.4" fill="{color}" stroke="none"/>'
        '<circle cx="15.9" cy="11.2" r="1.4" fill="{color}" stroke="none"/>'
        '<path d="M9.6 13.2A2.5 2.5 0 0 0 14.4 13.2" stroke-width="1.85"/>'
    ),
    "symbols": (
        '<path d="M4.5 18.5h4.2l-1.4-2.5A6.5 6.5 0 1 1 16.7 16l-1.4 2.5h4.2"/>'
    ),
    "dump": (
        '<path d="M12 3L3.5 7.5 12 12l8.5-4.5L12 3z"/>'
        '<path d="M3.5 12L12 16.5l8.5-4.5"/>'
        '<path d="M3.5 16.5L12 21l8.5-4.5"/>'
    ),
    "bolt": (
        '<path d="M13.2 2.5L5.5 13h6l-1 8.5L18.5 11h-6l.7-8.5z"/>'
    ),
    "pause": (
        '<rect x="6.4" y="4.5" width="3.8" height="15" rx="1.6"/>'
        '<rect x="13.8" y="4.5" width="3.8" height="15" rx="1.6"/>'
    ),
    "play": (
        '<path fill="{color}" stroke="{color}" d="M7.5 5.2l11 6.8-11 6.8V5.2z"/>'
    ),
    "tag": (
        '<path d="M20.2 13.2l-6.8 6.8a1.8 1.8 0 0 1-2.5 0L3.8 12.9V4.8h8.1l8.3 8.4z"/>'
        '<circle cx="8.2" cy="8.8" r="1.1" fill="{color}" stroke="none"/>'
    ),
    "transform": (
        '<path d="M16.5 6.5l3.5 3.5-3.5 3.5"/>'
        '<line x1="4" y1="10" x2="20" y2="10"/>'
        '<path d="M7.5 17.5L4 14l3.5-3.5"/>'
        '<line x1="20" y1="14" x2="4" y2="14"/>'
    ),
    "file_doc": (
        '<path d="M14 3.5H6.8A1.8 1.8 0 0 0 5 5.3v13.4a1.8 1.8 0 0 0 1.8 1.8h10.4a1.8 1.8 0 0 0 1.8-1.8V8.5L14 3.5z"/>'
        '<polyline points="14 3.5 14 8.5 19 8.5"/>'
    ),
    "settings": (
        '<circle cx="12" cy="12" r="3"/>'
        '<path d="M19.4 15a1.6 1.6 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.6 1.6 0 0 0-1.8-.3 1.6 1.6 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.2a1.6 1.6 0 0 0-1-1.5 1.6 1.6 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.6 1.6 0 0 0 .3-1.8 1.6 1.6 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.2a1.6 1.6 0 0 0 1.5-1 1.6 1.6 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.6 1.6 0 0 0 1.8.3h.1a1.6 1.6 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.2a1.6 1.6 0 0 0 1 1.5 1.6 1.6 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.6 1.6 0 0 0-.3 1.8v.1a1.6 1.6 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.2a1.6 1.6 0 0 0-1.4 1z"/>'
    ),
    "pin": (
        '<path d="M15 4.5l4.5 4.5-2 2-1.2-.4-3.3 3.3.5 2.6-1.5 1.5-3.3-3.3-4.2 4.2-1-1 4.2-4.2-3.3-3.3 1.5-1.5 2.6.5 3.3-3.3-.4-1.2 2-2z"/>'
    ),
    "pin_filled": (
        '<path fill="{color}" d="M15 4.5l4.5 4.5-2 2-1.2-.4-3.3 3.3.5 2.6-1.5 1.5-3.3-3.3-4.2 4.2-1-1 4.2-4.2-3.3-3.3 1.5-1.5 2.6.5 3.3-3.3-.4-1.2 2-2z"/>'
    ),
    "keep_top": (
        '<rect x="3.5" y="4.8" width="17" height="14.4" rx="2.8"/>'
        '<line x1="3.5" y1="9.4" x2="20.5" y2="9.4"/>'
        '<path d="M12 16.5v-4.4"/>'
        '<path d="M9.6 14.2L12 11.8l2.4 2.4"/>'
    ),
    "search": (
        '<circle cx="10.6" cy="10.6" r="6.8" stroke-width="1.9"/>'
        '<line x1="15.6" y1="15.6" x2="20.8" y2="20.8" stroke-width="1.9"/>'
    ),
    "copy": (
        '<rect x="9" y="9" width="11" height="11" rx="2"/>'
        '<path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5"/>'
    ),
    "edit": (
        '<path d="M15.8 4.2l4 4L9.2 18.8 4.5 19.5l.7-4.7L15.8 4.2z"/>'
        '<line x1="13.5" y1="6.5" x2="17.5" y2="10.5"/>'
    ),
    "eye": (
        '<path d="M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6z"/>'
        '<circle cx="12" cy="12" r="2.7"/>'
    ),
    "external_link": (
        '<path d="M14 4.5h5.5V10"/>'
        '<line x1="10.5" y1="13.5" x2="19.5" y2="4.5"/>'
        '<path d="M18 13.5V18a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18V7.5A1.5 1.5 0 0 1 6 6h4.5"/>'
    ),
    "trash": (
        '<polyline points="4.5 6.5 19.5 6.5"/>'
        '<path d="M9.5 6.5V4.8a1.3 1.3 0 0 1 1.3-1.3h2.4a1.3 1.3 0 0 1 1.3 1.3v1.7"/>'
        '<path d="M6.5 6.5l.9 12.5a1.5 1.5 0 0 0 1.5 1.4h6.2a1.5 1.5 0 0 0 1.5-1.4l.9-12.5"/>'
        '<line x1="10" y1="10.5" x2="10" y2="16.5"/>'
        '<line x1="14" y1="10.5" x2="14" y2="16.5"/>'
    ),
    "close": (
        '<line x1="6" y1="6" x2="18" y2="18"/>'
        '<line x1="18" y1="6" x2="6" y2="18"/>'
    ),
    "back": (
        '<line x1="19" y1="12" x2="5.5" y2="12"/>'
        '<polyline points="11.5 6 5.5 12 11.5 18"/>'
    ),
    "download": (
        '<path d="M12 4v11"/>'
        '<polyline points="7.5 11.5 12 16 16.5 11.5"/>'
        '<path d="M4.5 19.5h15"/>'
    ),
    "grip": (
        '<circle cx="9.2" cy="6.8" r="1.45" fill="{color}" stroke="none"/>'
        '<circle cx="14.8" cy="6.8" r="1.45" fill="{color}" stroke="none"/>'
        '<circle cx="9.2" cy="12.0" r="1.45" fill="{color}" stroke="none"/>'
        '<circle cx="14.8" cy="12.0" r="1.45" fill="{color}" stroke="none"/>'
        '<circle cx="9.2" cy="17.2" r="1.45" fill="{color}" stroke="none"/>'
        '<circle cx="14.8" cy="17.2" r="1.45" fill="{color}" stroke="none"/>'
    ),
    "star": (
        '<path d="M12 3.5l2.6 5.3 5.9.8-4.3 4.1 1 5.8L12 16.7l-5.2 2.8 1-5.8-4.3-4.1 5.9-.8L12 3.5z"/>'
    ),
    "star_filled": (
        '<path fill="{color}" d="M12 3.5l2.6 5.3 5.9.8-4.3 4.1 1 5.8L12 16.7l-5.2 2.8 1-5.8-4.3-4.1 5.9-.8L12 3.5z"/>'
    ),
    "plus": (
        '<line x1="12" y1="5" x2="12" y2="19"/>'
        '<line x1="5" y1="12" x2="19" y2="12"/>'
    ),
    "check": (
        '<polyline points="5 12.5 10 17.5 19 7"/>'
    ),
    "clear_all": (
        '<path d="M3.5 6.5h13"/>'
        '<path d="M6.5 12h11"/>'
        '<path d="M9.5 17.5h11"/>'
    ),
    "refresh": (
        '<path d="M20 11a8 8 0 0 0-14.5-4.5"/>'
        '<polyline points="4 3.5 5.5 7.5 9.5 6.5"/>'
        '<path d="M4 13a8 8 0 0 0 14.5 4.5"/>'
        '<polyline points="20 20.5 18.5 16.5 14.5 17.5"/>'
    ),
    "github": (
        '<path fill="{color}" stroke="none" d="M12 2C6.48 2 2 6.59 2 12.25c0 4.53 2.87 8.37 6.84 9.73.5.09.68-.22.68-.49 0-.24-.01-.88-.01-1.73-2.78.62-3.37-1.37-3.37-1.37-.45-1.18-1.11-1.5-1.11-1.5-.91-.64.07-.62.07-.62 1 .07 1.53 1.06 1.53 1.06.89 1.56 2.34 1.11 2.91.85.09-.66.35-1.11.63-1.37-2.22-.26-4.56-1.14-4.56-5.07 0-1.12.39-2.03 1.03-2.75-.1-.26-.45-1.3.1-2.71 0 0 .84-.28 2.75 1.05A9.38 9.38 0 0 1 12 6.84c.85 0 1.71.12 2.51.35 1.91-1.33 2.75-1.05 2.75-1.05.55 1.41.2 2.45.1 2.71.64.72 1.03 1.63 1.03 2.75 0 3.94-2.34 4.81-4.57 5.06.36.32.68.94.68 1.9 0 1.37-.01 2.48-.01 2.82 0 .27.18.59.69.49A10.02 10.02 0 0 0 22 12.25C22 6.59 17.52 2 12 2z"/>'
    ),
}


@lru_cache(maxsize=256)
def render_svg_pixmap(name: str, color: str = "#E5E5E5", size: int = 16) -> QPixmap:
    """Render an inline Fluent vector SVG icon into a crisp 2x DPI-aware QPixmap."""
    body = _SVG_PATHS.get(name, _SVG_PATHS["clipboard"]).replace("{color}", color)
    svg_xml = (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" '
        f'fill="none" stroke="{color}" stroke-width="1.85" '
        f'stroke-linecap="round" stroke-linejoin="round">{body}</svg>'
    )
    renderer = QSvgRenderer(QByteArray(svg_xml.encode("utf-8")))
    px = size * 2  # Render at 2x for sharp anti-aliasing
    pix = QPixmap(px, px)
    pix.fill(Qt.transparent)
    p = QPainter(pix)
    p.setRenderHint(QPainter.Antialiasing)
    p.setRenderHint(QPainter.SmoothPixmapTransform)
    renderer.render(p, QRectF(0, 0, px, px))
    p.end()
    pix.setDevicePixelRatio(2.0)
    return pix


def svg_icon(name: str, color: str = "#E5E5E5", size: int = 16) -> QIcon:
    """Return a QIcon backed by a crisp vector SVG."""
    return QIcon(render_svg_pixmap(name, color=color, size=size))
