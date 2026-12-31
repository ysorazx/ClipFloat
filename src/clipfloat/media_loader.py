"""Async media loader for Twemoji PNG icons & GIF search/caching (stdlib only, quota-safe)."""

from __future__ import annotations

import hashlib
import html as html_lib
import json
import os
import re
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
USER_AGENT = "ClipFloat/2.2 (Linux Clipboard Manager)"
WEB_USER_AGENT = (
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36"
)
MAX_GIF_CACHE_BYTES = 50 * 1024 * 1024  # 50 MB default LRU cap

_GIPHY_ID_TITLE_RE = re.compile(
    r'"id":"([A-Za-z0-9]{8,24})"[^\n]{0,650}?"title":"([^"]{1,80})"'
)
_GIPHY_IMG_ALT_RE = re.compile(
    r'https://media\d?\.giphy\.com/media/(?:[^/"\\]+/)?([A-Za-z0-9]{8,24})/'
    r'(?:200w?|giphy)\.(?:gif|webp)"[^>]*?alt="([^"]*)"'
)
_KLIPY_TITLE_GIF_RE = re.compile(
    r'"title":"([^"]{1,64})"[^\n]{0,1200}?"(https://static\.klipy\.com/[^"]+\.gif)"'
)

_DISCOVER_TOPICS = (
    "reactions",
    "memes",
    "funny-cat",
    "coding",
    "applause",
    "mind-blown",
    "celebrate",
    "anime",
)


def _http_get_bytes(
    url: str,
    timeout: float = 8.0,
    web_ua: bool = False,
    max_bytes: int = 10 * 1024 * 1024,
) -> Optional[bytes]:
    ua = WEB_USER_AGENT if web_ua else USER_AGENT
    req = urllib.request.Request(
        url, headers={"User-Agent": ua, "Accept-Language": "en-US,en;q=0.9"}
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            if resp.status != 200:
                return None
            # Reject oversized responses before buffering unboundedly into RAM
            cl = resp.headers.get("Content-Length")
            if cl and cl.isdigit() and int(cl) > max_bytes:
                return None
            chunks = []
            total = 0
            while True:
                buf = resp.read(65536)
                if not buf:
                    break
                total += len(buf)
                if total > max_bytes:
                    return None
                chunks.append(buf)
            return b"".join(chunks)
    except Exception:
        return None


def _slugify_query(query: str) -> str:
    cleaned = re.sub(r"[^a-zA-Z0-9\s-]", " ", query.strip().lower())
    parts = [p for p in cleaned.split() if p]
    return urllib.parse.quote("-".join(parts)) if parts else ""


def parse_giphy_public_html(raw_html: str, query_tags: str = "") -> List[GifEntry]:
    """Extract GIF entries cleanly from public GIPHY search / trending pages."""
    text = raw_html.replace('\\"', '"')
    entries: List[GifEntry] = []
    seen_ids: Set[str] = set()

    for gid, title in _GIPHY_ID_TITLE_RE.findall(text):
        if gid in seen_ids:
            continue
        seen_ids.add(gid)
        clean_title = html_lib.unescape(title).strip() or "GIF"
        entries.append(
            GifEntry(
                id=f"gpub-{gid}",
                title=clean_title[:38],
                preview_url=f"https://media.giphy.com/media/{gid}/200w.gif",
                full_url=f"https://media.giphy.com/media/{gid}/giphy.gif",
                tags=query_tags,
            )
        )

    if len(entries) < 5:
        for gid, alt in _GIPHY_IMG_ALT_RE.findall(text):
            if gid in seen_ids:
                continue
            seen_ids.add(gid)
            clean_title = html_lib.unescape(alt).strip() or "GIF"
            entries.append(
                GifEntry(
                    id=f"gpub-{gid}",
                    title=clean_title[:38],
                    preview_url=f"https://media.giphy.com/media/{gid}/200w.gif",
                    full_url=f"https://media.giphy.com/media/{gid}/giphy.gif",
                    tags=query_tags,
                )
            )

    return entries


def parse_klipy_public_html(raw_html: str, query_tags: str = "") -> List[GifEntry]:
    """Extract GIF entries cleanly from public KLIPY search pages."""
    text = raw_html.replace('\\"', '"')
    entries: List[GifEntry] = []
    seen_urls: Set[str] = set()
    for title, gif_url in _KLIPY_TITLE_GIF_RE.findall(text):
        if gif_url in seen_urls:
            continue
        seen_urls.add(gif_url)
        clean_title = html_lib.unescape(title).strip() or "GIF"
        entries.append(
            GifEntry(
                id=f"kpub-{hashlib.sha1(gif_url.encode('utf-8')).hexdigest()[:12]}",
                title=clean_title[:38],
                preview_url=gif_url,
                full_url=gif_url,
                tags=query_tags,
            )
        )
    return entries


def search_public_gifs(query: str, page: int = 0) -> Tuple[List[GifEntry], bool, Optional[str]]:
    """Keyless public GIF search & trending discovery (no API key or sign-in required).

    Returns (entries, has_more, error_message).
    """
    q = query.strip()
    slug = _slugify_query(q)
    try:
        if slug:
            k_query = urllib.parse.quote(q)
            # Page 0: GIPHY search (fallback KLIPY); Page 1: KLIPY search; Pages 2-4: expanded terms
            if page == 0:
                raw = _http_get_bytes(f"https://giphy.com/search/{slug}", timeout=9.0, web_ua=True)
                entries = parse_giphy_public_html(raw.decode("utf-8", errors="ignore"), q) if raw else []
                if not entries:
                    kraw = _http_get_bytes(f"https://klipy.com/search/{k_query}", timeout=9.0, web_ua=True)
                    entries = (
                        parse_klipy_public_html(kraw.decode("utf-8", errors="ignore"), q) if kraw else []
                    )
                if not entries:
                    return [], False, "No GIFs found (check connection or try another term)"
                return entries, True, None

            if page == 1:
                kraw = _http_get_bytes(f"https://klipy.com/search/{k_query}", timeout=9.0, web_ua=True)
                entries = (
                    parse_klipy_public_html(kraw.decode("utf-8", errors="ignore"), q) if kraw else []
                )
                if not entries:
                    graw = _http_get_bytes(f"https://giphy.com/search/{slug}-gif", timeout=9.0, web_ua=True)
                    entries = (
                        parse_giphy_public_html(graw.decode("utf-8", errors="ignore"), q) if graw else []
                    )
                return entries, True, None

            suffixes = ("reaction", "meme", "funny")
            s_idx = page - 2
            if 0 <= s_idx < len(suffixes):
                ext_slug = f"{slug}-{suffixes[s_idx]}"
                raw = _http_get_bytes(f"https://giphy.com/search/{ext_slug}", timeout=9.0, web_ua=True)
                entries = parse_giphy_public_html(raw.decode("utf-8", errors="ignore"), q) if raw else []
                return entries, (s_idx + 1 < len(suffixes)), None
            return [], False, None

        # Empty query -> Discover feed: page 0 = GIPHY trending, pages 1..N = rotating topics
        if page == 0:
            raw = _http_get_bytes("https://giphy.com/trending-gifs", timeout=9.0, web_ua=True)
            entries = (
                parse_giphy_public_html(raw.decode("utf-8", errors="ignore"), "trending") if raw else []
            )
            return entries, True, None

        t_idx = page - 1
        if 0 <= t_idx < len(_DISCOVER_TOPICS):
            topic = _DISCOVER_TOPICS[t_idx]
            if t_idx % 2 == 0:
                raw = _http_get_bytes(f"https://giphy.com/search/{topic}", timeout=9.0, web_ua=True)
                entries = parse_giphy_public_html(raw.decode("utf-8", errors="ignore"), topic) if raw else []
            else:
                raw = _http_get_bytes(f"https://klipy.com/search/{topic}", timeout=9.0, web_ua=True)
                entries = parse_klipy_public_html(raw.decode("utf-8", errors="ignore"), topic) if raw else []
            return entries, (t_idx + 1 < len(_DISCOVER_TOPICS)), None
        return [], False, None
    except Exception as exc:
        return [], False, str(exc)


def search_remote_gifs(
    provider: str,
    api_key: str,
    query: str,
    limit: int = 10,
    page: int = 0,
    cursor: str = "",
) -> Tuple[List[GifEntry], str, bool, Optional[str]]:
    """Search GIFs via optional API key (KLIPY/GIPHY) or keyless public search.

    Returns (entries, next_cursor, has_more, error_message).
    """
    key = api_key.strip()
    if not key:
        entries, has_more, err = search_public_gifs(query, page=page)
        return entries, str(page + 1), has_more, err

    q = query.strip()
    try:
        if provider == "giphy":
            offset = int(cursor) if cursor.isdigit() else page * limit
            params = {
                "api_key": key,
                "limit": limit,
                "offset": offset,
                "rating": "pg-13",
            }
            if q:
                params["q"] = q
                url = "https://api.giphy.com/v1/gifs/search?" + urllib.parse.urlencode(params)
            else:
                url = "https://api.giphy.com/v1/gifs/trending?" + urllib.parse.urlencode(params)
            raw = _http_get_bytes(url, timeout=8.0)
            if not raw:
                return [], "", False, "GIPHY request failed (check API key or network)"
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
            pag = data.get("pagination") or {}
            next_off = offset + len(out)
            total = int(pag.get("total_count") or 0)
            has_more = len(out) > 0 and (total == 0 or next_off < total)
            return out, str(next_off), has_more, None

        # Default: KLIPY v2 (Tenor-compatible drop-in replacement)
        endpoint = "search" if q else "featured"
        params = {"key": key, "limit": limit, "contentfilter": "low"}
        if q:
            params["q"] = q
        if cursor:
            params["pos"] = cursor
        url = f"https://api.klipy.com/v2/{endpoint}?" + urllib.parse.urlencode(params)
        raw = _http_get_bytes(url, timeout=8.0)
        if not raw:
            return [], "", False, "KLIPY request failed (check API key or network)"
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
        next_pos = str(data.get("next") or "")
        has_more = bool(next_pos) and len(out) > 0
        return out, next_pos, has_more, None
    except Exception as exc:
        return [], "", False, str(exc)


class MediaLoader(QObject):
    """Background thread-pool fetcher with 50 MB LRU disk caching for Twemoji icons & GIFs."""

    emoji_ready = pyqtSignal(str, str)  # (emoji_char, local_png_path)
    gif_file_ready = pyqtSignal(str, str)  # (url, local_gif_path)
    gif_search_page_ready = pyqtSignal(int, int, list, str, bool, str)
    # (request_id, page_index, List[GifEntry], next_cursor, has_more, error_str)

    def __init__(self, max_gif_cache_mb: float = 50.0, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._emoji_dir = get_emoji_cache_dir()
        self._gif_dir = get_gif_cache_dir()
        self._max_gif_cache_bytes = max(
            10 * 1024 * 1024, int(float(max_gif_cache_mb) * 1024 * 1024)
        )
        self._pool = ThreadPoolExecutor(max_workers=8, thread_name_prefix="clipfloat-media")
        self._lock = threading.Lock()
        self._prune_lock = threading.Lock()
        self._stopped = threading.Event()
        self._inflight_emoji: Set[str] = set()
        self._inflight_gif: Set[str] = set()
        self._prune_gif_cache()

    def set_gif_cache_limit_mb(self, mb: float) -> None:
        self._max_gif_cache_bytes = max(10 * 1024 * 1024, int(float(mb) * 1024 * 1024))
        self._prune_gif_cache()

    def gif_cache_bytes(self) -> int:
        try:
            return sum(
                p.stat().st_size
                for p in self._gif_dir.iterdir()
                if p.is_file() and p.suffix == ".gif"
            )
        except OSError:
            return 0

    def shutdown(self) -> None:
        self._stopped.set()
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
            if self._stopped.is_set():
                return
            data = _http_get_bytes(
                TWEMOJI_CDN.format(cp=cp), timeout=6.0, max_bytes=512 * 1024
            )
            if data and data.startswith(b"\x89PNG"):
                tmp = dest.with_suffix(f".{threading.get_ident()}.tmp")
                tmp.write_bytes(data)
                tmp.replace(dest)
                if not self._stopped.is_set():
                    self.emoji_ready.emit(emoji, str(dest))
        except Exception:
            pass
        finally:
            with self._lock:
                self._inflight_emoji.discard(emoji)

    # ── GIF Cache (50 MB LRU) & Paginated Async Search ────────────

    def _gif_cache_path(self, url: str) -> Path:
        digest = hashlib.sha256(url.encode("utf-8")).hexdigest()[:24]
        return self._gif_dir / f"{digest}.gif"

    def get_cached_gif_path(self, url: str) -> Optional[Path]:
        if not url:
            return None
        if url.startswith("file://"):
            p = Path(urllib.parse.unquote(urllib.parse.urlparse(url).path))
            return p if p.is_file() else None
        if url.startswith("/"):
            p = Path(url)
            return p if p.is_file() else None
        p = self._gif_cache_path(url)
        if p.is_file() and p.stat().st_size > 100:
            try:
                os.utime(p, None)
            except OSError:
                pass
            return p
        return None

    def request_gif_file(self, url: str) -> Optional[Path]:
        cached = self.get_cached_gif_path(url)
        if cached:
            return cached
        if self._stopped.is_set() or not url.startswith(("http://", "https://")):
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
            if self._stopped.is_set():
                return
            data = _http_get_bytes(url, timeout=9.0, max_bytes=10 * 1024 * 1024)
            if data and len(data) > 100:
                tmp = dest.with_suffix(f".{threading.get_ident()}.tmp")
                tmp.write_bytes(data)
                tmp.replace(dest)
                if not self._stopped.is_set():
                    self.gif_file_ready.emit(url, str(dest))
                self._prune_gif_cache()
        except Exception:
            pass
        finally:
            with self._lock:
                self._inflight_gif.discard(url)

    def _prune_gif_cache(self) -> None:
        with self._prune_lock:
            try:
                files = []
                for p in self._gif_dir.iterdir():
                    if not p.is_file():
                        continue
                    if p.suffix == ".tmp":
                        try:
                            if (os.path.getmtime(p) + 60) < os.path.getmtime(self._gif_dir):
                                p.unlink(missing_ok=True)
                        except OSError:
                            pass
                        continue
                    if p.suffix == ".gif":
                        files.append(p)
                total = 0
                stats = []
                for p in files:
                    try:
                        st = p.stat()
                        total += st.st_size
                        stats.append((st.st_mtime, st.st_size, p))
                    except OSError:
                        continue
                if total <= self._max_gif_cache_bytes:
                    return
                stats.sort(key=lambda item: item[0])
                target_bytes = int(self._max_gif_cache_bytes * 0.85)
                for _mtime, sz, p in stats:
                    if total <= target_bytes:
                        break
                    try:
                        p.unlink(missing_ok=True)
                        total -= sz
                    except OSError:
                        pass
            except OSError:
                pass

    def request_gif_search(
        self,
        request_id: int,
        provider: str,
        api_key: str,
        query: str,
        page: int = 0,
        cursor: str = "",
        limit: int = 10,
    ) -> None:
        if self._stopped.is_set():
            return
        self._pool.submit(
            self._run_gif_search, request_id, provider, api_key, query, page, cursor, limit
        )

    def _run_gif_search(
        self,
        request_id: int,
        provider: str,
        api_key: str,
        query: str,
        page: int,
        cursor: str,
        limit: int,
    ) -> None:
        if self._stopped.is_set():
            return
        results, next_cursor, has_more, err = search_remote_gifs(
            provider, api_key, query, limit=limit, page=page, cursor=cursor
        )
        if not self._stopped.is_set():
            self.gif_search_page_ready.emit(
                request_id, page, results, next_cursor, has_more, err or ""
            )
