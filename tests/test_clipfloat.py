"""Deep automated test suite for ClipFloat: limits, X11/Wayland, multi-DE, updater security, UI regression."""

from __future__ import annotations

import gc
import io
import json
import os
import socket
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import tracemalloc
import unittest
from pathlib import Path
from unittest import mock

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "src"))

from clipfloat.classifier import (
    classify_text,
    format_dump_text,
    is_browser_app,
    is_sensitive_window_title,
    looks_like_password_or_secret,
    parse_color_hex,
    transform_text,
)
from clipfloat.config import (
    ClipFloatConfig,
    decode_escape_separator,
    encode_escape_separator,
    format_hotkey_label,
)
from clipfloat.expressions_data import (
    EMOJI_CATEGORIES,
    KAOMOJI_CATEGORIES,
    STARTER_GIFS,
    SYMBOL_CATEGORIES,
    GifEntry,
    emoji_to_twemoji_codepoint,
)
from clipfloat.hotkey_manager import (
    _format_gvariant_str_list,
    _parse_gvariant_str_list,
    _to_xfce_binding,
    detect_desktop,
)
from clipfloat.media_loader import parse_giphy_public_html, parse_klipy_public_html
from clipfloat.storage import ClipboardStore
from clipfloat.updater import UpdateCheckResult, apply_https_update, safe_extract_tarball
from clipfloat.x11_bridge import (
    X11Bridge,
    compute_popup_position,
    detect_session_type,
    is_matching_app,
)


def _make_valid_png(color=(96, 205, 255, 255), size=(120, 80)) -> bytes:
    buf = io.BytesIO()
    Image.new("RGBA", size, color).save(buf, format="PNG")
    return buf.getvalue()


TINY_PNG = _make_valid_png()


class TestClassifierAndConfig(unittest.TestCase):
    def test_color_parsing(self) -> None:
        self.assertEqual(parse_color_hex("#60cdff"), "#60CDFF")
        self.assertEqual(parse_color_hex("#abc"), "#AABBCC")
        self.assertEqual(parse_color_hex("rgb(255, 0, 128)"), "#FF0080")
        self.assertEqual(parse_color_hex("hsl(0, 100%, 50%)"), "#FF0000")
        self.assertIsNone(parse_color_hex("not a color"))

    def test_text_classification(self) -> None:
        self.assertEqual(classify_text("#ff5733"), "color")
        self.assertEqual(classify_text("https://github.com/example/repo"), "url")
        self.assertEqual(classify_text("file:///home/user/test.txt"), "file")
        self.assertEqual(classify_text("def hello(x):\n    return x + 1"), "code")
        self.assertEqual(classify_text("gcc -Wall -Wextra main.c -o app"), "code")
        self.assertEqual(classify_text("Hello world, just plain text!"), "text")

    def test_separator_escapes_and_hotkey_labels(self) -> None:
        self.assertEqual(decode_escape_separator(r"\n\t"), "\n\t")
        self.assertEqual(encode_escape_separator("\n\n"), r"\n\n")
        self.assertEqual(format_hotkey_label("<Super><Alt>v"), "Win+Alt+V")
        self.assertEqual(format_hotkey_label("<Control><Shift>d"), "Ctrl+Shift+D")

    def test_twemoji_codepoints(self) -> None:
        self.assertEqual(emoji_to_twemoji_codepoint("🔥"), "1f525")
        self.assertEqual(emoji_to_twemoji_codepoint("💀"), "1f480")
        self.assertEqual(emoji_to_twemoji_codepoint("❤️"), "2764")
        self.assertEqual(emoji_to_twemoji_codepoint("❤️‍🔥"), "2764-fe0f-200d-1f525")
        self.assertEqual(emoji_to_twemoji_codepoint("🇲🇦"), "1f1f2-1f1e6")

        # Dataset integrity: 11 properly separated categories, 700+ unique emojis, zero duplicates
        self.assertGreaterEqual(len(EMOJI_CATEGORIES), 11)
        self.assertIn("Animals", EMOJI_CATEGORIES)
        self.assertIn("Food", EMOJI_CATEGORIES)
        self.assertIn("Nature", EMOJI_CATEGORIES)
        self.assertIn("Activities", EMOJI_CATEGORIES)
        self.assertIn("Travel", EMOJI_CATEGORIES)
        self.assertIn("Flags", EMOJI_CATEGORIES)

        # Ensure Food contains NO animals (cat/dog/shark must be in Animals, not Food!)
        food_emojis = {e for e, _ in EMOJI_CATEGORIES["Food"]}
        animal_emojis = {e for e, _ in EMOJI_CATEGORIES["Animals"]}
        for a in ("🐱", "🐶", "🦈", "🐧"):
            self.assertIn(a, animal_emojis)
            self.assertNotIn(a, food_emojis)

        seen_cps = set()
        for cat, items in EMOJI_CATEGORIES.items():
            for em, kw in items:
                cp = emoji_to_twemoji_codepoint(em)
                self.assertNotIn(cp, seen_cps, f"Duplicate emoji {em} ({cp}) in {cat}")
                seen_cps.add(cp)
                self.assertTrue(kw.strip(), f"Missing keywords for {em}")
        self.assertGreaterEqual(len(seen_cps), 700)

        # Kaomoji & ASCII Art integrity: 9+ categories, 180+ items, multi-line ASCII art & banners
        self.assertGreaterEqual(len(KAOMOJI_CATEGORIES), 9)
        self.assertIn("ASCII Art", KAOMOJI_CATEGORIES)
        self.assertIn("Banners", KAOMOJI_CATEGORIES)
        all_kao = [a for items in KAOMOJI_CATEGORIES.values() for a, _ in items]
        self.assertGreaterEqual(len(all_kao), 180)
        self.assertEqual(len(all_kao), len(set(all_kao)), "Duplicate kaomoji/ASCII art detected")
        self.assertGreaterEqual(sum(1 for a in all_kao if "\n" in a), 25)
        self.assertGreater(len(SYMBOL_CATEGORIES), 4)
        self.assertGreaterEqual(len(STARTER_GIFS), 10)

    def test_config_roundtrip(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            cfg_path = Path(tmp) / "config.json"
            defaults = ClipFloatConfig(_path=cfg_path)
            self.assertEqual(defaults.max_pinned, 15)
            self.assertEqual(defaults.max_gif_cache_mb, 50.0)
            self.assertFalse(defaults.auto_update)
            self.assertTrue(defaults.auto_check_updates_on_boot)
            self.assertFalse(defaults.anti_screenshot)
            self.assertTrue(defaults.block_browser_passwords)
            self.assertFalse(defaults.auto_clear_unpinned_enabled)
            self.assertEqual(defaults.auto_clear_unpinned_minutes, 30)
            self.assertFalse(defaults.clear_unpinned_on_lock)

            cfg = ClipFloatConfig(
                max_history=123,
                max_pinned=20,
                max_gif_cache_mb=60.0,
                auto_update=True,
                anti_screenshot=True,
                auto_clear_unpinned_enabled=True,
                auto_clear_unpinned_minutes=15,
                clear_unpinned_on_lock=True,
                window_opacity=0.92,
                dump_separator=" | ",
                dump_hotkey="<Super><Alt>v",
                _path=cfg_path,
            )
            cfg.record_recent_gif(STARTER_GIFS[0].to_dict())
            cfg.save()
            loaded = ClipFloatConfig.load(cfg_path)
            self.assertEqual(loaded.max_history, 123)
            self.assertEqual(loaded.max_pinned, 20)
            self.assertAlmostEqual(loaded.max_gif_cache_mb, 60.0)
            self.assertTrue(loaded.auto_update)
            self.assertTrue(loaded.anti_screenshot)
            self.assertTrue(loaded.auto_clear_unpinned_enabled)
            self.assertEqual(loaded.auto_clear_unpinned_minutes, 15)
            self.assertTrue(loaded.clear_unpinned_on_lock)
            self.assertEqual(len(loaded.recent_gifs), 1)
            self.assertAlmostEqual(loaded.window_opacity, 0.92)
            self.assertEqual(loaded.dump_separator, " | ")
            self.assertEqual(loaded.dump_hotkey, "<Super><Alt>v")

    def test_browser_password_and_secret_detection(self) -> None:
        # Sensitive browser vault window titles
        self.assertTrue(is_sensitive_window_title("Passwords — Zen Browser"))
        self.assertTrue(is_sensitive_window_title("Logins and Passwords — Mozilla Firefox"))
        self.assertTrue(is_sensitive_window_title("Google Password Manager - Google Chrome"))
        self.assertTrue(is_sensitive_window_title("Bitwarden Web Vault — Brave"))
        self.assertTrue(is_sensitive_window_title("about:logins"))
        self.assertFalse(is_sensitive_window_title("ClipFloat - GitHub — Zen Browser"))
        self.assertFalse(is_sensitive_window_title("Discord | #general"))

        self.assertTrue(is_browser_app("Navigator zen"))
        self.assertTrue(is_browser_app("google-chrome Google-chrome"))
        self.assertFalse(is_browser_app("terminator Terminator"))

        # True positive secrets & generated passwords
        self.assertTrue(looks_like_password_or_secret("k9#Tm2!vQ8xP4$nR", from_browser=False))
        self.assertTrue(looks_like_password_or_secret("Xy7mP9qR2vK8wL4z", from_browser=True))
        self.assertTrue(looks_like_password_or_secret("ghp_AbCdEfGhIjKlMnOpQrStUvWxYz1234", from_browser=False))
        self.assertTrue(looks_like_password_or_secret("-----BEGIN OPENSSH PRIVATE KEY-----\nabc", from_browser=False))
        self.assertTrue(looks_like_password_or_secret("AKIAIOSFODNN7EXAMPLE", from_browser=False))

        # Must NOT false-positive on normal code, URLs, colors, SHAs, identifiers, prose
        for safe in (
            "https://github.com/ysorazx/ClipFloat",
            "getUserById2",
            "MyComponent2026",
            "snake_case_identifier_1",
            "v2.2.0",
            "#60CDFF",
            "33e497c5ce65e94928",
            "550e8400-e29b-41d4-a716-446655440000",
            "/home/user/projects/app.py",
            "Hello world, this is normal text!",
            "user@example.com",
            "def foo(x): return x + 1",
        ):
            self.assertFalse(
                looks_like_password_or_secret(safe, from_browser=True),
                f"False positive password detection on: {safe!r}",
            )

    def test_quick_text_transforms(self) -> None:
        out, _ = transform_text("  hello   \n  world   \n\n  42  ", "strip_single_line")
        self.assertEqual(out, "hello world 42")

        out, _ = transform_text("  a  \n  b  ", "strip_trim")
        self.assertEqual(out, "a\nb")

        out, _ = transform_text('{"b":1,"a":[2,3]}', "pretty_json")
        self.assertIn('\n  "b": 1,', out or "")
        out_min, _ = transform_text(out or "", "minify_json")
        self.assertEqual(out_min, '{"b":1,"a":[2,3]}')
        bad, err = transform_text("not json", "pretty_json")
        self.assertIsNone(bad)
        self.assertIn("Invalid JSON", err)

        out, _ = transform_text("hello%20world%21", "url_decode")
        self.assertEqual(out, "hello world!")
        out_enc, _ = transform_text("a b/c", "url_encode")
        self.assertEqual(out_enc, "a%20b%2Fc")

        b64, _ = transform_text("ClipFloat 42", "base64_encode")
        self.assertEqual(b64, "Q2xpcEZsb2F0IDQy")
        dec, _ = transform_text(b64 or "", "base64_decode")
        self.assertEqual(dec, "ClipFloat 42")
        bad_b64, _ = transform_text("%%%not-base64%%%", "base64_decode")
        self.assertIsNone(bad_b64)

        self.assertEqual(transform_text("Abc", "upper")[0], "ABC")
        self.assertEqual(transform_text("Abc", "lower")[0], "abc")

    def test_public_gif_html_parsers(self) -> None:
        fake_giphy = (
            r'{"id":"GeimqsH0TLDt4tScGw","slug":"cat-vibing","title":"Cat Vibing GIF"},'
            r'{"id":"JIX9t2j0ZTN9S","slug":"hacker-cat","title":"Hacker Cat &amp; Laptop"}'
        )
        g_entries = parse_giphy_public_html(fake_giphy, "cat")
        self.assertEqual(len(g_entries), 2)
        self.assertEqual(g_entries[0].preview_url, "https://media.giphy.com/media/GeimqsH0TLDt4tScGw/200w.gif")
        self.assertEqual(g_entries[0].full_url, "https://media.giphy.com/media/GeimqsH0TLDt4tScGw/giphy.gif")
        self.assertEqual(g_entries[1].title, "Hacker Cat & Laptop")

        fake_klipy = (
            r'{"title":"Shocked Cat","url":"https://static.klipy.com/ii/abc/12/34/xyz.gif"}'
        )
        k_entries = parse_klipy_public_html(fake_klipy, "cat")
        self.assertEqual(len(k_entries), 1)
        self.assertEqual(k_entries[0].full_url, "https://static.klipy.com/ii/abc/12/34/xyz.gif")


class TestStorageAndLimits(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        base = Path(self._tmp.name)
        self.store = ClipboardStore(db_path=base / "test.db", blobs_dir=base / "blobs")
        self.cfg = ClipFloatConfig(max_history=5, protect_pinned=True, _path=base / "config.json")

    def tearDown(self) -> None:
        self.store.close()
        self._tmp.cleanup()

    def test_history_limit_and_pinned_protection(self) -> None:
        first = self.store.add_text("pinned-item", self.cfg)
        assert first is not None
        self.store.toggle_pin(first.id)

        for i in range(8):
            time.sleep(0.002)
            self.store.add_text(f"entry-{i}", self.cfg)

        total, unpinned, pinned = self.store.counts()
        self.assertEqual(pinned, 1)
        self.assertEqual(unpinned, 5)
        self.assertEqual(total, 6)

        self.cfg.max_history = 2
        self.store.enforce_limits(self.cfg)
        _, unpinned, pinned = self.store.counts()
        self.assertEqual(unpinned, 2)
        self.assertEqual(pinned, 1)

        self.cfg.max_history = 0
        for i in range(10):
            self.store.add_text(f"unlimited-{i}", self.cfg)
        _, unpinned, _ = self.store.counts()
        self.assertEqual(unpinned, 12)

    def test_pin_limit_and_windows_chronological_order(self) -> None:
        """Pinned items stay in strict chronological copy order; new copies always go on TOP."""
        self.cfg.max_history = 3
        self.cfg.max_pinned = 2

        it1 = self.store.add_text("old-pin-1", self.cfg)
        time.sleep(0.004)
        it2 = self.store.add_text("old-pin-2", self.cfg)
        time.sleep(0.004)
        it3 = self.store.add_text("third-try-pin", self.cfg)
        assert it1 and it2 and it3

        res1, hit1 = self.store.try_toggle_pin(it1.id, max_pinned=2)
        res2, hit2 = self.store.try_toggle_pin(it2.id, max_pinned=2)
        res3, hit3 = self.store.try_toggle_pin(it3.id, max_pinned=2)
        self.assertTrue(res1 and res1.pinned and not hit1)
        self.assertTrue(res2 and res2.pinned and not hit2)
        self.assertTrue(hit3 and res3 and not res3.pinned, "Pin limit (2) was not enforced!")

        # Copy newer items — they MUST appear at the very TOP, above older pinned items!
        for i in range(4):
            time.sleep(0.004)
            self.store.add_text(f"recent-{i}", self.cfg)

        ordered_texts = [it.text_content for it in self.store.list_items()]
        self.assertEqual(
            ordered_texts,
            ["recent-3", "recent-2", "recent-1", "old-pin-2", "old-pin-1"],
            "Windows chronological order broken: recent copies must stay on top of older pinned items!",
        )

        # Pasting a bottom pinned item must NOT reorder it out of chronological position
        self.store.mark_used(it1.id)
        self.assertEqual(
            [it.text_content for it in self.store.list_items()],
            ["recent-3", "recent-2", "recent-1", "old-pin-2", "old-pin-1"],
        )

        # Clear unpinned (like after reboot) leaves pinned safe; next copy lands strictly on top
        self.store.clear_unpinned()
        time.sleep(0.004)
        self.store.add_text("after-reboot-copy", self.cfg)
        self.assertEqual(
            [it.text_content for it in self.store.list_items()],
            ["after-reboot-copy", "old-pin-2", "old-pin-1"],
        )

        # Lowering max_pinned to 1 unpins oldest excess pinned item
        self.cfg.max_pinned = 1
        self.store.enforce_limits(self.cfg)
        _, _, pinned_after = self.store.counts()
        self.assertEqual(pinned_after, 1)

    def test_labels_and_lightweight_queries(self) -> None:
        self.cfg.max_history = 50
        big_text = ("line of text\n" * 400).strip()
        it = self.store.add_text(big_text, self.cfg, source_app="code")
        assert it is not None
        labeled = self.store.set_label(it.id, "ssh-42-config")
        assert labeled is not None
        self.assertEqual(labeled.label, "ssh-42-config")

        # Search by alias/label finds item even though label isn't inside text_content!
        found = self.store.list_items(query="ssh-42", lightweight=True)
        self.assertEqual(len(found), 1)
        self.assertEqual(found[0].id, it.id)
        self.assertEqual(found[0].label, "ssh-42-config")
        # Lightweight mode omits >512B text_content from RAM while preserving char/line metadata
        self.assertIsNone(found[0].text_content)
        self.assertEqual(found[0].char_count, len(big_text))
        self.assertEqual(found[0].line_count, big_text.count("\n") + 1)

        # Full get_item still returns full text_content
        full = self.store.get_item(it.id)
        assert full is not None
        self.assertEqual(full.text_content, big_text)

    def test_deduplication_bumps_to_top(self) -> None:
        self.store.add_text("alpha", self.cfg)
        time.sleep(0.005)
        self.store.add_text("beta", self.cfg)
        time.sleep(0.005)
        self.store.add_text("alpha", self.cfg)

        items = self.store.list_items()
        self.assertEqual([it.text_content for it in items], ["alpha", "beta"])

    def test_image_blob_pruning_and_export(self) -> None:
        big_1 = _make_valid_png((200, 80, 80, 255))
        big_2 = _make_valid_png((80, 200, 120, 255))
        it1 = self.store.add_image(big_1, 120, 80, self.cfg, source_app="zen")
        time.sleep(0.005)
        it2 = self.store.add_image(big_2, 120, 80, self.cfg, source_app="zen")
        assert it1 and it2

        p1 = self.store.resolve_blob_path(it1)
        p2 = self.store.resolve_blob_path(it2)
        assert p1 and p2 and p1.exists() and p2.exists()

        self.cfg.max_history = 1
        self.store.enforce_limits(self.cfg)
        self.assertFalse(p1.exists())
        self.assertTrue(p2.exists())

        self.cfg.max_history = 10
        self.store.add_text("first-line", self.cfg)
        time.sleep(0.005)
        self.store.add_text("second-line", self.cfg)
        all_items = self.store.list_items()

        out_txt = Path(self._tmp.name) / "dump.txt"
        t_cnt, i_cnt = self.store.export_items(
            all_items, out_txt, separator=" | ", order="oldest_first"
        )
        self.assertEqual(t_cnt, 2)
        self.assertEqual(i_cnt, 1)
        self.assertEqual(out_txt.read_text(encoding="utf-8"), "first-line | second-line")
        self.assertTrue((Path(self._tmp.name) / "dump_images" / "image_001.png").exists())

        out_json = Path(self._tmp.name) / "dump.json"
        self.store.export_items(all_items, out_json)
        data = json.loads(out_json.read_text(encoding="utf-8"))
        self.assertEqual(len(data), 3)

    def test_dump_ordering_and_edit(self) -> None:
        a = self.store.add_text("one", self.cfg)
        time.sleep(0.005)
        b = self.store.add_text("two", self.cfg)
        time.sleep(0.005)
        c = self.store.add_text("three", self.cfg)
        assert a and b and c

        items = self.store.list_items()
        joined_old, cnt = format_dump_text(items, separator="\n", order="oldest_first")
        self.assertEqual(cnt, 3)
        self.assertEqual(joined_old, "one\ntwo\nthree")

        joined_new, _ = format_dump_text(items, separator=", ", order="newest_first")
        self.assertEqual(joined_new, "three, two, one")

        edited = self.store.update_text(b.id, "#00FFAA")
        assert edited is not None
        self.assertEqual(edited.item_type, "color")


class TestCrossLinuxAndHotkeys(unittest.TestCase):
    def test_popup_clamping(self) -> None:
        x, y = compute_popup_position(500, 300, 412, 570, 0, 0, 1920, 1080)
        self.assertEqual((x, y), (514, 314))

        x2, y2 = compute_popup_position(1900, 1060, 412, 570, 0, 0, 1920, 1080)
        self.assertLessEqual(x2 + 412, 1920 - 12)
        self.assertLessEqual(y2 + 570, 1080 - 12)

        x3, y3 = compute_popup_position(3820, 900, 412, 570, 1920, 0, 1920, 1080)
        self.assertGreaterEqual(x3, 1920 + 12)
        self.assertLessEqual(x3 + 412, 3840 - 12)

    def test_app_matching_and_de_detection(self) -> None:
        cfg = ClipFloatConfig()
        self.assertTrue(is_matching_app("keepassxc KeePassXC", cfg.ignored_apps))
        self.assertFalse(is_matching_app("discord Discord", cfg.ignored_apps))
        self.assertTrue(is_matching_app("terminator Terminator", cfg.terminal_apps))
        self.assertFalse(is_matching_app("discord Discord", cfg.terminal_apps))

        with mock.patch.dict(os.environ, {"XDG_SESSION_TYPE": "wayland"}, clear=False):
            self.assertEqual(detect_session_type(), "wayland")
        with mock.patch.dict(os.environ, {"XDG_SESSION_TYPE": "x11"}, clear=False):
            self.assertEqual(detect_session_type(), "x11")

        for env_val, expected in (
            ("ubuntu:GNOME", "gnome"),
            ("X-Cinnamon", "cinnamon"),
            ("XFCE", "xfce"),
            ("MATE", "mate"),
            ("KDE", "kde"),
            ("Hyprland", "hyprland"),
            ("sway", "sway"),
        ):
            with mock.patch.dict(os.environ, {"XDG_CURRENT_DESKTOP": env_val, "DESKTOP_SESSION": ""}):
                self.assertEqual(detect_desktop(), expected)

        self.assertEqual(_to_xfce_binding("<Control><Alt>v"), "<Primary><Alt>v")

    def test_gvariant_list_helpers(self) -> None:
        self.assertEqual(_parse_gvariant_str_list("@as []"), [])
        self.assertEqual(_parse_gvariant_str_list("['<Super>v', '<Super>m']"), ["<Super>v", "<Super>m"])
        self.assertEqual(_format_gvariant_str_list(["<Super>m"]), "['<Super>m']")


class TestHttpsUpdaterSecurityAndInstall(unittest.TestCase):
    def test_path_traversal_rejected(self) -> None:
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w:gz") as tf:
            info = tarfile.TarInfo(name="../../evil.txt")
            data = b"pwned"
            info.size = len(data)
            tf.addfile(info, io.BytesIO(data))
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(RuntimeError):
                safe_extract_tarball(buf.getvalue(), Path(tmp))

    def test_atomic_tarball_self_update(self) -> None:
        # Pack real src/clipfloat into an in-memory GitHub-like tarball
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w:gz") as tf:
            for py_file in (ROOT / "src" / "clipfloat").glob("*.py"):
                arcname = f"ClipFloat-main/src/clipfloat/{py_file.name}"
                tf.add(py_file, arcname=arcname)
            trig = ROOT / "src" / "trigger" / "clipfloat_trigger.c"
            tf.add(trig, arcname="ClipFloat-main/src/trigger/clipfloat_trigger.c")

        with tempfile.TemporaryDirectory() as tmp:
            app_dir = Path(tmp) / "app"
            bin_dir = Path(tmp) / "bin"
            ok, msg = apply_https_update(
                remote_commit="abcdef1234567890",
                tarball_bytes=buf.getvalue(),
                target_app_dir=app_dir,
                target_bin_dir=bin_dir,
            )
            self.assertTrue(ok, msg)
            self.assertTrue((app_dir / "clipfloat" / "daemon.py").is_file())
            self.assertTrue((app_dir / ".version.json").is_file())
            self.assertTrue((bin_dir / "clipfloat").is_file())
            self.assertTrue((bin_dir / "clipfloat-trigger").is_file())
            meta = json.loads((app_dir / ".version.json").read_text(encoding="utf-8"))
            self.assertEqual(meta["commit"], "abcdef1234567890")
            # Launcher must preserve active Python executable (or venv python)
            launcher_txt = (bin_dir / "clipfloat").read_text(encoding="utf-8")
            self.assertIn("-m clipfloat.main", launcher_txt)


class TestHeadlessPyQt5UIRegressions(unittest.TestCase):
    def test_all_svg_icons_render(self) -> None:
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt5.QtWidgets import QApplication
        from clipfloat.icons import _SVG_PATHS, render_svg_pixmap

        _app = QApplication.instance() or QApplication([])
        for name in _SVG_PATHS:
            pix = render_svg_pixmap(name, "#E5E5E5", 16)
            self.assertFalse(pix.isNull(), f"Icon failed to render: {name}")
            self.assertEqual(pix.width(), 32)

    def test_clear_unpinned_and_toasts_never_alter_popup_size(self) -> None:
        """Regression test for the Clear Unpinned popup-size jump bug."""
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt5.QtWidgets import QApplication
        from clipfloat.media_loader import MediaLoader
        from clipfloat.ui_popup import ClipFloatPopup

        app = QApplication.instance() or QApplication([])
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "ui.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(max_history=50, window_width=412, window_height=570, _path=base / "c.json")
            x11 = X11Bridge()
            media = MediaLoader()

            for i in range(12):
                store.add_text(f"Clipboard snippet number {i} — https://example.com/{i}", cfg, source_app="zen")
            pinned_it = store.add_text("Keep me pinned!", cfg, source_app="code")
            assert pinned_it
            store.toggle_pin(pinned_it.id)

            popup = ClipFloatPopup(store, cfg, x11, media)
            cleared_signals = []
            popup.history_cleared.connect(lambda: cleared_signals.append(True))

            popup.show()
            app.processEvents()
            orig_w, orig_h = popup.width(), popup.height()

            # Open Settings, click Clear Unpinned, show very long toast, switch back
            popup.open_settings_drawer()
            app.processEvents()
            popup._on_clear_unpinned()
            app.processEvents()
            popup.show_toast("Cleared 12 unpinned items with a really long toast message to test width lock")
            app.processEvents()

            self.assertEqual(popup.width(), orig_w, "Clear Unpinned / Toast widened the popup!")
            self.assertEqual(popup.height(), orig_h, "Clear Unpinned / Toast changed popup height!")
            self.assertEqual(cfg.window_width, 412, "Config window_width drifted without user resize!")
            self.assertEqual(len(cleared_signals), 1, "history_cleared signal was not emitted!")

            # Verify GIF playback pauses when hidden / on Clipboard and plays only when GIF tab visible
            popup.switch_master_tab(popup.TAB_GIF)
            app.processEvents()
            self.assertTrue(popup._gif_tab._playing)
            popup.switch_master_tab(popup.TAB_CLIPBOARD)
            app.processEvents()
            self.assertFalse(popup._gif_tab._playing)

            # Verify GIF pagination (10 at a time + load_more_batch + GIF history)
            popup.switch_master_tab(popup.TAB_GIF)
            app.processEvents()
            self.assertEqual(popup._gif_tab._rendered_count, 10)
            popup._gif_tab.load_more_batch()
            app.processEvents()
            self.assertGreaterEqual(popup._gif_tab._rendered_count, 12)
            # Clicking a GIF records it in GIF History
            popup._gif_tab._on_tile_clicked(STARTER_GIFS[0])
            self.assertEqual(len(cfg.recent_gifs), 1)
            popup._gif_tab._set_mode("history")
            app.processEvents()
            self.assertEqual(popup._gif_tab._rendered_count, 1)

            # Verify Settings update notification dot toggles cleanly
            self.assertFalse(popup._settings_btn.has_badge)
            popup.set_update_available(
                UpdateCheckResult(
                    ok=True,
                    update_available=True,
                    local_version="2.2.0",
                    local_commit="1111111",
                    remote_commit="2222222abcdef",
                    remote_message="Test release",
                    remote_date="2026-12-28",
                )
            )
            self.assertTrue(popup._settings_btn.has_badge)
            popup.set_update_available(
                UpdateCheckResult(
                    ok=True,
                    update_available=False,
                    local_version="2.2.0",
                    local_commit="2222222abcdef",
                    remote_commit="2222222abcdef",
                    remote_message="Test release",
                    remote_date="2026-12-28",
                )
            )
            self.assertFalse(popup._settings_btn.has_badge)

            # Verify Anti-Screenshot privacy curtain & screenshot process scan
            popup.show()
            app.processEvents()
            cfg.anti_screenshot = True
            popup._show_privacy_curtain("Hover to reveal", animate=False)
            self.assertTrue(popup._privacy_curtain.isVisible())
            popup._reveal_privacy_curtain(animate=False)
            self.assertFalse(popup._privacy_curtain.isVisible())
            _ = x11.detect_active_screenshot_tool()

            # Verify rapid refresh doesn't crash on stale async callbacks
            popup.switch_master_tab(popup.TAB_EMOJI)
            popup._emoji_tab.refresh("fire")
            popup._emoji_tab.refresh("cat")
            popup._emoji_tab._on_emoji_png_ready("🔥", "/nonexistent/file.png")
            popup.switch_master_tab(popup.TAB_GIF)
            popup._gif_tab.refresh("cat")
            popup._gif_tab._on_gif_file_ready("https://example.com/stale.gif", "/nonexistent/a.gif")

            popup.hide()
            app.processEvents()
            self.assertFalse(popup._gif_tab._playing)

            popup.close()
            media.shutdown()
            store.close()
            x11.close()
            app.processEvents()

    def test_v24_keyboard_picking_card_pagination_labels_and_queue_ui(self) -> None:
        """Verify Clipboard pagination (30-by-30), keyboard Enter/Arrows on expression tabs, labels & queue UI."""
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt5.QtWidgets import QApplication
        from clipfloat.media_loader import MediaLoader
        from clipfloat.ui_popup import ClipFloatPopup

        app = QApplication.instance() or QApplication([])
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "v24.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(max_history=80, window_width=412, window_height=570, _path=base / "c.json")
            x11 = X11Bridge()
            media = MediaLoader(max_gif_cache_mb=50.0)

            for i in range(65):
                store.add_text(f"Item number {i} payload", cfg, source_app="code")
            top_item = store.list_items(limit=1)[0]
            store.set_label(top_item.id, "my-alias")

            popup = ClipFloatPopup(store, cfg, x11, media)
            inserted_exprs = []
            queued_payloads = []
            transformed_pastes = []
            popup.paste_expression_requested.connect(lambda t: inserted_exprs.append(t))
            popup.queue_items_requested.connect(lambda lst: queued_payloads.append(lst))
            popup.paste_text_requested.connect(lambda t, _c: transformed_pastes.append(t))

            popup.show()
            popup.refresh_list()
            app.processEvents()
            self.assertEqual(len(popup._visible_items), 65)
            self.assertEqual(popup._rendered_card_count, 30)
            popup._set_highlight_index(35)
            self.assertGreaterEqual(popup._rendered_card_count, 36)

            # 2. Card transform & paste works cleanly
            json_it = store.add_text('{"k":1}', cfg, source_app="code")
            assert json_it is not None
            popup._on_card_transform_paste(json_it.id, "pretty_json")
            self.assertEqual(len(transformed_pastes), 1)
            self.assertIn('\n  "k": 1\n', transformed_pastes[0])

            # 3. Queue UI bar & DumpDrawer Queue 1x1
            popup.show()
            app.processEvents()
            popup.open_dump_drawer()
            app.processEvents()
            popup._dump_drawer.trigger_queue_all()
            self.assertEqual(len(queued_payloads), 1)
            self.assertGreater(len(queued_payloads[0]), 10)
            popup.show()
            popup.set_queue_state(4, 4)
            self.assertTrue(popup._queue_bar.isVisible())
            popup.set_queue_state(0, 0)
            self.assertFalse(popup._queue_bar.isVisible())

            # 4. Keyboard-first picking (Arrows + Enter) across Emoji, GIF, Kaomoji, Symbols
            popup.keep_open = True
            popup.switch_master_tab(popup.TAB_EMOJI)
            popup._emoji_tab.refresh("morocco")
            self.assertTrue(popup._emoji_tab.activate_current())
            self.assertEqual(inserted_exprs[-1], "🇲🇦")

            popup.switch_master_tab(popup.TAB_KAOMOJI)
            popup._kaomoji_tab.refresh("shrug")
            self.assertTrue(popup._kaomoji_tab.move_selection(1, 0))
            self.assertTrue(popup._kaomoji_tab.activate_current())
            self.assertGreaterEqual(len(inserted_exprs), 2)

            popup.switch_master_tab(popup.TAB_SYMBOLS)
            popup._symbols_tab.refresh("arrow")
            self.assertTrue(popup._symbols_tab.move_selection(1, 0))
            self.assertTrue(popup._symbols_tab.activate_current())
            self.assertGreaterEqual(len(inserted_exprs), 3)

            popup.switch_master_tab(popup.TAB_GIF)
            app.processEvents()
            self.assertTrue(popup._gif_tab.move_selection(1, 0))
            self.assertTrue(popup._gif_tab.activate_current())
            self.assertGreaterEqual(len(inserted_exprs), 4)

            popup.close()
            media.shutdown()
            store.close()
            x11.close()
            app.processEvents()

    def test_memory_leaks_gif_cache_mode_pagination_and_ascii_search(self) -> None:
        """Deep stress test for RAM growth, QMovie.CacheNone, drawer cleanup, emoji & ASCII search."""
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt5.QtGui import QMovie
        from PyQt5.QtWidgets import QApplication
        from clipfloat.media_loader import MediaLoader
        from clipfloat.ui_popup import ClipFloatPopup
        from clipfloat.ui_tabs import _EMOJI_ICON_CACHE

        app = QApplication.instance() or QApplication([])
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "mem.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(max_history=25, window_width=412, window_height=570, _path=base / "c.json")
            x11 = X11Bridge()
            media = MediaLoader(max_gif_cache_mb=50.0)

            # 1. Storage & orphan-blob churn stress (200 text + 20 images capped at 25)
            for i in range(200):
                store.add_text(f"Stress clipboard item #{i} " + ("x" * 200), cfg, source_app="code")
            for i in range(20):
                png = _make_valid_png((i * 10 % 255, 120, 200, 255), size=(64, 48))
                store.add_image(png, 64, 48, cfg, source_app="zen")
            _, unpinned, _ = store.counts()
            self.assertEqual(unpinned, 25)
            blob_files = list((base / "blobs").glob("*.png"))
            self.assertLessEqual(len(blob_files), 25, "Orphan image blobs leaked on disk!")

            popup = ClipFloatPopup(store, cfg, x11, media)
            popup.show()
            app.processEvents()

            # 2. Emoji pagination loads all 736 without truncation + category-aware search works
            popup.switch_master_tab(popup.TAB_EMOJI)
            app.processEvents()
            self.assertEqual(popup._emoji_tab._rendered_count, popup._emoji_tab.PAGE_SIZE)
            while popup._emoji_tab._append_emoji_batch(popup._emoji_tab.PAGE_SIZE) > 0:
                pass
            self.assertGreaterEqual(popup._emoji_tab._rendered_count, 700)
            popup._emoji_tab.refresh("morocco")
            self.assertIn("🇲🇦", popup._emoji_tab._tile_map)
            popup._emoji_tab.refresh("flag")
            self.assertGreaterEqual(len(popup._emoji_tab._tile_map), 30)
            self.assertLessEqual(len(_EMOJI_ICON_CACHE._data), _EMOJI_ICON_CACHE._max)

            # 3. ASCII Art & Kaomoji searchability (by tag, category, and multiline layout)
            popup.switch_master_tab(popup.TAB_KAOMOJI)
            popup._kaomoji_tab.refresh("ascii cat")
            app.processEvents()
            host_btns = popup._kaomoji_tab._scroll.widget().findChildren(type(popup._kaomoji_tab._cat_btns["All"]))
            # All returned tiles are _HoverTileButton subclasses of QPushButton
            self.assertGreaterEqual(len(host_btns), 3, "ASCII cat search returned too few results")
            popup._kaomoji_tab.refresh("banner")
            app.processEvents()
            banner_btns = popup._kaomoji_tab._scroll.widget().findChildren(type(popup._kaomoji_tab._cat_btns["All"]))
            self.assertGreaterEqual(len(banner_btns), 10, "Banner search returned too few results")
            popup._kaomoji_tab.refresh("sword")
            app.processEvents()
            sword_btns = popup._kaomoji_tab._scroll.widget().findChildren(type(popup._kaomoji_tab._cat_btns["All"]))
            self.assertGreaterEqual(len(sword_btns), 1)

            # 4. GIF CacheNone + viewport-only animation + destroy_movie memory release
            popup.switch_master_tab(popup.TAB_GIF)
            app.processEvents()
            for t in popup._gif_tab._all_tiles:
                if t._movie is not None:
                    self.assertEqual(
                        t._movie.cacheMode(),
                        QMovie.CacheNone,
                        "QMovie must use CacheNone to prevent multi-hundred-MB RAM leaks!",
                    )
            popup._gif_tab.load_more_batch()
            app.processEvents()
            # Scroll to top -> bottom tiles far below viewport should be paused
            popup._gif_tab._scroll.verticalScrollBar().setValue(0)
            popup._gif_tab._sync_visible_movies()
            if len(popup._gif_tab._all_tiles) >= 12:
                self.assertFalse(popup._gif_tab._all_tiles[-1]._active)
            first_tile = popup._gif_tab._all_tiles[0]
            first_tile.destroy_movie()
            self.assertIsNone(first_tile._movie)

            # 5. Drawer buffers clear cleanly when returning to main page
            popup.open_dump_drawer()
            app.processEvents()
            self.assertTrue(len(popup._dump_drawer._current_text) > 0)
            popup._show_main_page()
            self.assertEqual(popup._dump_drawer._current_text, "")
            self.assertEqual(popup._dump_drawer._preview.toPlainText(), "")

            # 6. Python heap growth check across 20 rapid tab & search refresh cycles
            gc.collect()
            app.processEvents()
            tracemalloc.start()
            snap_before = tracemalloc.take_snapshot()

            for cycle in range(20):
                popup.switch_master_tab(popup.TAB_CLIPBOARD)
                popup.refresh_list()
                popup.switch_master_tab(popup.TAB_EMOJI)
                popup._emoji_tab.refresh("cat" if cycle % 2 == 0 else "heart")
                popup.switch_master_tab(popup.TAB_KAOMOJI)
                popup._kaomoji_tab.refresh("ascii" if cycle % 2 == 0 else "shrug")
                popup.switch_master_tab(popup.TAB_SYMBOLS)
                popup._symbols_tab.refresh("arrow" if cycle % 2 == 0 else "")
                app.processEvents()

            gc.collect()
            app.processEvents()
            snap_after = tracemalloc.take_snapshot()
            tracemalloc.stop()

            diffs = snap_after.compare_to(snap_before, "lineno")
            net_growth_bytes = sum(d.size_diff for d in diffs if d.size_diff > 0)
            self.assertLess(
                net_growth_bytes,
                2.5 * 1024 * 1024,
                f"Excessive Python heap growth across 20 UI cycles: {net_growth_bytes / 1024:.1f} KB",
            )

            popup.close()
            media.shutdown()
            store.close()
            x11.close()
            app.processEvents()

    def test_settings_wheel_scroll_never_mutates_controls_and_thicker_scrollbar(self) -> None:
        """Mouse-wheel scrolling over sliders/spinboxes/combos in Settings must scroll the panel, not edit settings."""
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt5.QtCore import QPoint, QPointF, Qt
        from PyQt5.QtGui import QWheelEvent
        import re
        from PyQt5.QtGui import QFontDatabase
        from PyQt5.QtWidgets import QApplication
        from clipfloat.media_loader import MediaLoader
        from clipfloat.styles import APP_QSS, load_bundled_fonts
        from clipfloat.ui_popup import ClipFloatPopup

        # Verify Graphite floating vertical scrollbar & strict integer px QSS font sizes
        self.assertIn("width: 10px;", APP_QSS)
        self.assertIn("QScrollBar::handle:vertical:pressed", APP_QSS)
        self.assertIsNone(
            re.search(r"font-size:\s*\d+\.\d+px", APP_QSS),
            "Qt5 QSS ignores fractional px font sizes — use integer px only",
        )

        app = QApplication.instance() or QApplication([])
        load_bundled_fonts()
        fams = set(QFontDatabase().families())
        self.assertIn("Inter", fams)
        self.assertIn("JetBrains Mono", fams)
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "w.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(
                max_history=50,
                max_pinned=15,
                max_item_size_mb=10.0,
                max_image_cache_mb=100.0,
                max_gif_cache_mb=50.0,
                window_opacity=0.95,
                auto_clear_unpinned_enabled=True,
                auto_clear_unpinned_minutes=30,
                window_width=412,
                window_height=570,
                _path=base / "c.json",
            )
            x11 = X11Bridge()
            media = MediaLoader()
            popup = ClipFloatPopup(store, cfg, x11, media)
            popup.show()
            popup.open_settings_drawer()
            app.processEvents()

            sd = popup._settings_drawer
            sb = sd._scroll.verticalScrollBar()
            self.assertGreater(sb.maximum(), 0, "Settings drawer must be scrollable")
            sb.setValue(0)

            controls = [
                sd._limit_slider,
                sd._limit_spin,
                sd._pin_slider,
                sd._pin_spin,
                sd._hotkey_combo,
                sd._dump_hk_combo,
                sd._gif_prov_combo,
                sd._max_item_spin,
                sd._max_cache_spin,
                sd._max_gif_cache_spin,
                sd._opacity_slider,
                sd._idle_min_spin,
            ]
            snapshot_before = (
                cfg.max_history,
                cfg.max_pinned,
                sd._hotkey_combo.currentIndex(),
                sd._dump_hk_combo.currentIndex(),
                sd._gif_prov_combo.currentIndex(),
                cfg.max_item_size_mb,
                cfg.max_image_cache_mb,
                cfg.max_gif_cache_mb,
                round(cfg.window_opacity, 3),
                cfg.auto_clear_unpinned_minutes,
            )

            def _dispatch_wheel(widget) -> bool:
                """Simulate Qt's spontaneous QWheelEvent parent-propagation loop."""
                ev = QWheelEvent(
                    QPointF(10, 10),
                    QPointF(10, 10),
                    QPoint(0, 0),
                    QPoint(0, -120),
                    -120,
                    Qt.Vertical,
                    Qt.NoButton,
                    Qt.NoModifier,
                )
                target = widget
                while target is not None:
                    ev.accept()
                    QApplication.sendEvent(target, ev)
                    if ev.isAccepted():
                        return target is not widget
                    target = target.parentWidget()
                return False

            for w in controls:
                sb.setValue(0)
                propagated = _dispatch_wheel(w)
                app.processEvents()
                self.assertTrue(
                    propagated,
                    f"{type(w).__name__} consumed wheel event instead of propagating to QScrollArea",
                )
                self.assertGreater(
                    sb.value(),
                    0,
                    f"Wheel over {type(w).__name__} failed to scroll Settings QScrollArea",
                )

            # Also test wheel over a QSpinBox's inner lineEdit() child
            sb.setValue(0)
            self.assertTrue(_dispatch_wheel(sd._limit_spin.lineEdit()))
            app.processEvents()
            self.assertGreater(sb.value(), 0, "Wheel over QSpinBox.lineEdit() failed to scroll Settings")

            snapshot_after = (
                cfg.max_history,
                cfg.max_pinned,
                sd._hotkey_combo.currentIndex(),
                sd._dump_hk_combo.currentIndex(),
                sd._gif_prov_combo.currentIndex(),
                cfg.max_item_size_mb,
                cfg.max_image_cache_mb,
                cfg.max_gif_cache_mb,
                round(cfg.window_opacity, 3),
                cfg.auto_clear_unpinned_minutes,
            )
            self.assertEqual(
                snapshot_before,
                snapshot_after,
                "Mouse wheel in Settings accidentally mutated one or more settings!",
            )

            popup.close()
            media.shutdown()
            store.close()
            x11.close()
            app.processEvents()

    def test_global_quick_dump_waits_for_hotkey_release_and_dump_drawer_fits_width(self) -> None:
        """Global dump shortcut must wait for Super+Alt+V release before sending Ctrl+V, and DumpDrawer must not clip."""
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        import time as _time
        from PyQt5.QtWidgets import QApplication
        from clipfloat.daemon import ClipFloatDaemon
        from clipfloat.media_loader import MediaLoader
        from clipfloat.ui_popup import ClipFloatPopup

        app = QApplication.instance() or QApplication([])
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "qd.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(window_width=412, window_height=570, paste_delay_ms=30, _path=base / "c.json")
            for i in range(6):
                store.add_text(f"https://example.com/item/{i+1}", cfg, source_app="zen")
            store.add_image(_make_valid_png((80, 140, 220, 255)), 64, 48, cfg, source_app="zen")

            # 1. Verify DumpDrawer with image note + all 4 buttons fits cleanly inside 412px panel
            x11 = X11Bridge()
            media = MediaLoader()
            popup = ClipFloatPopup(store, cfg, x11, media)
            popup.show()
            popup.open_dump_drawer()
            for _ in range(3):
                app.processEvents()
            self.assertLessEqual(
                popup._dump_drawer.minimumSizeHint().width(),
                386,
                f"DumpDrawer overflows 412px panel: minWidth={popup._dump_drawer.minimumSizeHint().width()}",
            )
            self.assertTrue(popup._dump_drawer._img_note.wordWrap())
            popup.close()
            media.shutdown()
            x11.close()

            # 2. Verify _schedule_auto_paste waits while Win+Alt+V keys are held, then fires once released
            class _FakeX11:
                def __init__(self) -> None:
                    self.keys_held = True
                    self.pasted_calls: list[bool] = []

                def can_auto_paste(self) -> bool:
                    return True

                def any_trigger_keys_pressed(self) -> bool:
                    return self.keys_held

                def get_active_window(self) -> int:
                    return 999

                def activate_window(self, win: int) -> bool:
                    return True

                def send_paste_shortcut(self, is_terminal: bool = False) -> bool:
                    self.pasted_calls.append(is_terminal)
                    return True

            from types import SimpleNamespace

            fake_daemon = SimpleNamespace(
                x11=_FakeX11(),
                _paste_seq=0,
                _prev_win=999,
            )
            done_flag = []

            ClipFloatDaemon._schedule_auto_paste(
                fake_daemon,
                is_term=False,
                min_delay_ms=25,
                restore_focus=False,
                on_done=lambda: done_flag.append(True),
                max_wait_ms=800,
            )

            # While keys are held for ~120ms, paste must NOT fire prematurely!
            t0 = _time.monotonic()
            while _time.monotonic() - t0 < 0.12:
                app.processEvents()
                _time.sleep(0.01)
            self.assertEqual(
                fake_daemon.x11.pasted_calls,
                [],
                "Auto-paste fired while Super+Alt+V keys were still physically held!",
            )

            # Release keys -> must fire cleanly after settle!
            fake_daemon.x11.keys_held = False
            t1 = _time.monotonic()
            while _time.monotonic() - t1 < 0.25 and not done_flag:
                app.processEvents()
                _time.sleep(0.01)
            self.assertEqual(fake_daemon.x11.pasted_calls, [False])
            self.assertEqual(done_flag, [True])

            store.close()
            app.processEvents()

    def test_v31_keep_on_top_atom_updater_recent_clear_and_alignment(self) -> None:
        """Verify Keep-on-Top stays visible, Atom updater fallback parses, Recent Clear & About work."""
        from PyQt5.QtCore import QEvent
        from PyQt5.QtWidgets import QApplication
        from clipfloat.media_loader import MediaLoader
        from clipfloat.styles import APP_QSS
        from clipfloat.ui_popup import ClipFloatPopup
        from clipfloat.updater import _parse_commits_atom

        # 1. SearchBox focus has pure white/silver rim (no blue border-bottom)
        sb_focus = APP_QSS.split('QFrame#SearchBox[focused="true"]')[1].split("}")[0]
        self.assertNotIn("border-bottom", sb_focus)
        self.assertNotIn("106, 204, 251", sb_focus)

        # 2. Zero-rate-limit GitHub Atom feed parser works without API rate limit
        sample_atom = b"""<?xml version="1.0" encoding="UTF-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <entry>
            <id>tag:github.com,2008:Grit::Commit/0123456789abcdef0123456789abcdef01234567</id>
            <title>v3.1.0: Graphite perfection</title>
            <updated>2026-12-29T19:45:00Z</updated>
          </entry>
        </feed>"""
        sha, title, dt = _parse_commits_atom(sample_atom)
        self.assertEqual(sha, "0123456789abcdef0123456789abcdef01234567")
        self.assertEqual(title, "v3.1.0: Graphite perfection")
        self.assertEqual(dt, "2026-12-29")

        # 3. Keep-on-Top must NEVER dismiss or cover clipboard on leave / focus loss, even with anti_screenshot=True
        app = QApplication.instance() or QApplication([])
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "k.db", blobs_dir=base / "b")
            cfg = ClipFloatConfig(
                anti_screenshot=True,
                recent_emojis=["😀", "🔥"],
                recent_gifs=[{"id": "1", "title": "Cat", "preview_url": "https://x/a.gif", "full_url": "https://x/a.gif", "tags": "cat"}],
                _path=base / "c.json",
            )
            store.add_text("Plain text card", cfg, source_app="notes")
            store.add_text("https://github.com/ysorazx/ClipFloat", cfg, source_app="zen")
            popup = ClipFloatPopup(store, cfg, X11Bridge(), MediaLoader())
            popup.show()
            popup.refresh_list()
            popup._shown_at = 0.0  # past grace period
            popup._toggle_keep_open()
            self.assertTrue(popup.keep_open)

            # Simulate clicking another window + leaving while pinned on top:
            # Popup MUST stay visible, and smooth Privacy Shield curtain fades in until hovered back!
            popup.changeEvent(QEvent(QEvent.ActivationChange))
            app.processEvents()
            self.assertTrue(popup.isVisible(), "Keep-on-Top popup must stay visible on outside click")
            self.assertTrue(popup._privacy_curtain.isVisible(), "Pinned popup must smoothly shield content when unhovered")
            self.assertEqual(popup._privacy_curtain._fade_anim.endValue(), 1.0)

            # Hovering back onto popup smoothly fades Privacy Shield out
            popup.enterEvent(QEvent(QEvent.Enter))
            app.processEvents()
            self.assertEqual(popup._privacy_curtain._fade_anim.endValue(), 0.0)
            popup._reveal_privacy_curtain(animate=False)
            self.assertFalse(popup._privacy_curtain.isVisible())

            # Verify identical left alignment on highlighted vs idle cards (19px left margin)
            cards = list(popup._card_widgets.values())
            self.assertEqual(len(cards), 2)
            self.assertEqual(cards[0]._root_lay.contentsMargins().left(), 19)
            self.assertEqual(cards[1]._root_lay.contentsMargins().left(), 19)

            # Verify Recent Clear buttons in Emoji & GIF History
            popup.switch_master_tab(popup.TAB_EMOJI)
            popup._emoji_tab._set_category("Recent")
            app.processEvents()
            self.assertTrue(popup._emoji_tab._clear_recent_btn.isVisible())
            popup._emoji_tab._clear_recent_btn.click()
            self.assertEqual(cfg.recent_emojis, [])
            self.assertFalse(popup._emoji_tab._clear_recent_btn.isVisible())

            popup.switch_master_tab(popup.TAB_GIF)
            popup._gif_tab._set_mode("history")
            app.processEvents()
            self.assertTrue(popup._gif_tab._clear_hist_btn.isVisible())
            popup._gif_tab._clear_hist_btn.click()
            self.assertEqual(cfg.recent_gifs, [])

            popup.close()
            store.close()
            app.processEvents()


class TestCTriggerIPC(unittest.TestCase):
    def test_c_trigger_status_and_quick_dump(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bin_path = Path(tmp) / "clipfloat-trigger"
            src_c = ROOT / "src" / "trigger" / "clipfloat_trigger.c"
            subprocess.run(
                ["gcc", "-O2", "-Wall", "-Wextra", str(src_c), "-o", str(bin_path)],
                check=True,
            )

            sock_path = Path(tmp) / "clipfloat.sock"
            received = []

            srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            srv.bind(str(sock_path))
            srv.listen(4)
            srv.settimeout(3.0)

            def _serve() -> None:
                try:
                    for _ in range(2):
                        conn, _ = srv.accept()
                        data = conn.recv(128).decode("utf-8").strip()
                        received.append(data)
                        reply = b"running pid=42 total=5 limit=50\n" if data == "status" else b"OK\n"
                        conn.sendall(reply)
                        conn.close()
                finally:
                    srv.close()

            t = threading.Thread(target=_serve, daemon=True)
            t.start()

            env = dict(os.environ)
            env["XDG_RUNTIME_DIR"] = tmp
            res1 = subprocess.run([str(bin_path), "status"], env=env, capture_output=True, text=True, check=True)
            res2 = subprocess.run([str(bin_path), "quick-dump"], env=env, capture_output=True, text=True, check=True)
            t.join(timeout=2.0)

            self.assertEqual(received, ["status", "quick-dump"])
            self.assertIn("running pid=42", res1.stdout)
            self.assertEqual(res2.returncode, 0)


if __name__ == "__main__":
    unittest.main()
