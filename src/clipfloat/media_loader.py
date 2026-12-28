"""Async media loader for Twemoji PNG icons & GIF search/caching (stdlib only, quota-safe)."""

from __future__ import annotations

import hashlib
import json
import threading
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import List, Optional, Set, Tuple

from PyQt5.QtCore import QObject, pyqtSignal

from .config import get_emoji_cache_dir, get_gif_cache_dir
from .expressions_data import GifEntry, emoji_to_twemoji_codepoint

TWEMOJI_CDN = "https://cdn.jsdelivr.net/gh/jdecked/twemoji@latest/assets/72x72/{cp}.png"
USER_AGENT = "ClipFloat/2.0 (Linux X11 Clipboard Manager)"
MAX_GIF_CACHE_BYTES = 30 * 1024 * 1024  # 30 MB LRU cap


def _http_get_bytes(url: str, timeout: float = 7.0) -> Optional[bytes]:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            if resp.status == 200:
                return resp.read()
    except Exception:
        return None
    return None


def search_remote_gifs(
    provider: str, api_key: str, query: str, limit: int = 16
) -> Tuple[List[GifEntry], Optional[str]]:
    """Search KLIPY or GIPHY API. Returns (entries, error_message)."""
    key = api_key.strip()
    if not key:
        return [], "No API key configured"

    q = query.strip()
    try:
        if provider == "giphy":
            if q:
                url = (
                    "https://api.giphy.com/v1/gifs/search?"
                    + urllib.parse.urlencode(
                        {"api_key": key, "q": q, "limit": limit, "rating": "pg-13"}
                    )
                )
            else:
                url = (
                    "https://api.giphy.com/v1/gifs/trending?"
                    + urllib.parse.urlencode({"api_key": key, "limit": limit, "rating": "pg-13"})
                )
            raw = _http_get_bytes(url, timeout=8.0)
            if not raw:
                return [], "GIPHY request failed (check API key or network)"
            data = json.loads(raw.decode("utf-8"))
            out: List[GifEntry] = []
            for item in data.get("data", []):
                imgs = item.get("images", {})
                prev = (
                    imgs.get("fixed_width_small", {}).get("url")
                    or imgs.get("fixed_width", {}).get("url")
                    or imgs.get("original", {}).get("url")
                )
                full = imgs.get("original", {}).get("url") or prev
                if prev and full:
                    out.append(
                        GifEntry(
                            id=str(item.get("id", full)),
                            title=str(item.get("title") or "GIF")[:40],
                            preview_url=prev,
                            full_url=full,
                            tags=q,
                        )
                    )
            return out, None

        # Default: KLIPY v2 (Tenor-compatible drop-in replacement)
        endpoint = "search" if q else "featured"
        params = {"key": key, "limit": limit, "contentfilter": "low"}
        if q:
            params["q"] = q
        url = f"https://api.klipy.com/v2/{endpoint}?" + urllib.parse.urlencode(params)
        raw = _http_get_bytes(url, timeout=8.0)
        if not raw:
            return [], "KLIPY request failed (check API key or network)"
        data = json.loads(raw.decode("utf-8"))
        out = []
        for item in data.get("results", []):
            fmts = item.get("media_formats", {})
            prev_obj = fmts.get("tinygif") or fmts.get("mediumgif") or fmts.get("gif") or {}
            full_obj = fmts.get("gif") or fmts.get("mediumgif") or prev_obj
            prev_url = prev_obj.get("url", "")
            full_url = full_obj.get("url", "") or prev_url
            if prev_url and full_url:
                tags = " ".join(str(t) for t in item.get("tags", []))
                out.append(
                    GifEntry(
                        id=str(item.get("id", full_url)),
                        title=str(item.get("title") or item.get("content_description") or "GIF")[
                            :40
                        ],
                        preview_url=prev_url,
                        full_url=full_url,
                        tags=tags,
                    )
                )
        return out, None
    except Exception as exc:
        return [], str(exc)


class MediaLoader(QObject):
    """Background thread-pool fetcher with disk caching for Twemoji icons and GIF previews."""

    emoji_ready = pyqtSignal(str, str)  # (emoji_char, local_png_path)
    gif_file_ready = pyqtSignal(str, str)  # (url, local_gif_path)
    gif_search_ready = pyqtSignal(int, list, str)  # (request_id, List[GifEntry], error_str)

    def __init__(self, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._emoji_dir = get_emoji_cache_dir()
        self._gif_dir = get_gif_cache_dir()
        self._pool = ThreadPoolExecutor(max_workers=8, thread_name_prefix="clipfloat-media")
        self._lock = threading.Lock()
        self._inflight_emoji: Set[str] = set()
        self._inflight_gif: Set[str] = set()
        self._prune_gif_cache()

    def shutdown(self) -> None:
        try:
            self._pool.shutdown(wait=False, cancel_futures=True)
        except Exception:
            pass

    # ── Twemoji Full-Color PNG Icons ──────────────────────────────

    def get_cached_emoji_path(self, emoji: str) -> Optional[Path]:
        cp = emoji_to_twemoji_codepoint(emoji)
        p = self._emoji_dir / f"{cp}.png"
        return p if p.is_file() and p.stat().st_size > 100 else None

    def request_emoji(self, emoji: str) -> Optional[Path]:
        cached = self.get_cached_emoji_path(emoji)
        if cached:
            return cached
        with self._lock:
            if emoji in self._inflight_emoji:
                return None
            self._inflight_emoji.add(emoji)
        self._pool.submit(self._download_emoji, emoji)
        return None

    def _download_emoji(self, emoji: str) -> None:
        cp = emoji_to_twemoji_codepoint(emoji)
        dest = self._emoji_dir / f"{cp}.png"
        try:
            data = _http_get_bytes(TWEMOJI_CDN.format(cp=cp), timeout=6.0)
            if data and data.startswith(b"\x89PNG"):
                tmp = dest.with_suffix(".tmp")
                tmp.write_bytes(data)
                tmp.replace(dest)
                self.emoji_ready.emit(emoji, str(dest))
        except Exception:
            pass
        finally:
            with self._lock:
                self._inflight_emoji.discard(emoji)

    # ── GIF Cache & Async Search ──────────────────────────────────

    def _gif_cache_path(self, url: str) -> Path:
        digest = hashlib.sha256(url.encode("utf-8")).hexdigest()[:24]
        return self._gif_dir / f"{digest}.gif"

    def get_cached_gif_path(self, url: str) -> Optional[Path]:
        if not url:
            return None
        if url.startswith(("file://", "/")):
            p = Path(url.replace("file://", "", 1))
            return p if p.is_file() else None
        p = self._gif_cache_path(url)
        return p if p.is_file() and p.stat().st_size > 100 else None

    def request_gif_file(self, url: str) -> Optional[Path]:
        cached = self.get_cached_gif_path(url)
        if cached:
            return cached
        if not url.startswith(("http://", "https://")):
            return None
        with self._lock:
            if url in self._inflight_gif:
                return None
            self._inflight_gif.add(url)
        self._pool.submit(self._download_gif, url)
        return None

    def _download_gif(self, url: str) -> None:
        dest = self._gif_cache_path(url)
        try:
            data = _http_get_bytes(url, timeout=9.0)
            if data and len(data) > 100:
                tmp = dest.with_suffix(".tmp")
                tmp.write_bytes(data)
                tmp.replace(dest)
                self.gif_file_ready.emit(url, str(dest))
                self._prune_gif_cache()
        except Exception:
            pass
        finally:
            with self._lock:
                self._inflight_gif.discard(url)

    def _prune_gif_cache(self) -> None:
        try:
            files = [p for p in self._gif_dir.iterdir() if p.is_file() and p.suffix == ".gif"]
            total = sum(p.stat().st_size for p in files)
            if total <= MAX_GIF_CACHE_BYTES:
                return
            files.sort(key=lambda p: p.stat().st_mtime)
            for p in files:
                if total <= int(MAX_GIF_CACHE_BYTES * 0.8):
                    break
                sz = p.stat().st_size
                p.unlink(missing_ok=True)
                total -= sz
        except OSError:
            pass

    def request_gif_search(
        self, request_id: int, provider: str, api_key: str, query: str
    ) -> None:
        self._pool.submit(self._run_gif_search, request_id, provider, api_key, query)

    def _run_gif_search(self, request_id: int, provider: str, api_key: str, query: str) -> None:
        results, err = search_remote_gifs(provider, api_key, query)
        self.gif_search_ready.emit(request_id, results, err or "")
