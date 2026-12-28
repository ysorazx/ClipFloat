"""Pre-warm ClipFloat's local Twemoji full-color icon cache & starter GIF cache."""

from __future__ import annotations

import sys
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "src"))

from clipfloat.config import ClipFloatConfig, get_emoji_cache_dir, get_gif_cache_dir
from clipfloat.expressions_data import EMOJI_CATEGORIES, STARTER_GIFS, emoji_to_twemoji_codepoint
from clipfloat.media_loader import TWEMOJI_CDN, _http_get_bytes
import hashlib


def main() -> int:
    emoji_dir = get_emoji_cache_dir()
    gif_dir = get_gif_cache_dir()

    all_emojis = [e for items in EMOJI_CATEGORIES.values() for e, _ in items]

    def _fetch_emoji(em: str) -> bool:
        cp = emoji_to_twemoji_codepoint(em)
        dest = emoji_dir / f"{cp}.png"
        if dest.is_file() and dest.stat().st_size > 100:
            return True
        data = _http_get_bytes(TWEMOJI_CDN.format(cp=cp), timeout=5.0, max_bytes=512 * 1024)
        if data and data.startswith(b"\x89PNG"):
            tmp = dest.with_suffix(".tmp")
            tmp.write_bytes(data)
            tmp.replace(dest)
            return True
        return False

    def _fetch_gif(url: str) -> bool:
        digest = hashlib.sha256(url.encode("utf-8")).hexdigest()[:24]
        dest = gif_dir / f"{digest}.gif"
        if dest.is_file() and dest.stat().st_size > 100:
            return True
        data = _http_get_bytes(url, timeout=8.0, max_bytes=10 * 1024 * 1024)
        if data and len(data) > 100:
            tmp = dest.with_suffix(".tmp")
            tmp.write_bytes(data)
            tmp.replace(dest)
            return True
        return False

    ok_em = 0
    ok_gif = 0
    with ThreadPoolExecutor(max_workers=24) as pool:
        futs_em = [pool.submit(_fetch_emoji, e) for e in all_emojis]
        futs_gif = [pool.submit(_fetch_gif, g.preview_url) for g in STARTER_GIFS]
        for f in as_completed(futs_em):
            if f.result():
                ok_em += 1
        for f in as_completed(futs_gif):
            if f.result():
                ok_gif += 1

    print(f"Cached {ok_em}/{len(all_emojis)} full-color Twemoji PNGs and {ok_gif}/{len(STARTER_GIFS)} starter GIFs")
    return 0 if ok_em > 0 else 1


if __name__ == "__main__":
    sys.exit(main())
