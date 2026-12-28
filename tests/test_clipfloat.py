"""Automated tests for ClipFloat v2: storage, X11 math, SVG icons, master tabs, C IPC."""

from __future__ import annotations

import io
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "src"))

from clipfloat.classifier import classify_text, format_dump_text, parse_color_hex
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
    emoji_to_twemoji_codepoint,
)
from clipfloat.hotkey_manager import _format_gvariant_str_list, _parse_gvariant_str_list
from clipfloat.storage import ClipboardStore
from clipfloat.x11_bridge import X11Bridge, compute_popup_position, is_matching_app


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
        self.assertEqual(classify_text("gcc -Wall -Wextra main.c -o app && ./app"), "code")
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
        self.assertGreater(len(EMOJI_CATEGORIES), 4)
        self.assertGreater(len(KAOMOJI_CATEGORIES), 4)
        self.assertGreater(len(SYMBOL_CATEGORIES), 4)
        self.assertGreaterEqual(len(STARTER_GIFS), 10)

    def test_config_roundtrip(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            cfg_path = Path(tmp) / "config.json"
            cfg = ClipFloatConfig(
                max_history=123,
                window_opacity=0.92,
                dump_separator=" | ",
                dump_hotkey="<Super><Alt>v",
                _path=cfg_path,
            )
            cfg.save()
            loaded = ClipFloatConfig.load(cfg_path)
            self.assertEqual(loaded.max_history, 123)
            self.assertAlmostEqual(loaded.window_opacity, 0.92)
            self.assertEqual(loaded.dump_separator, " | ")
            self.assertEqual(loaded.dump_hotkey, "<Super><Alt>v")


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


class TestX11MathAndHelpers(unittest.TestCase):
    def test_popup_clamping(self) -> None:
        x, y = compute_popup_position(500, 300, 415, 565, 0, 0, 1920, 1080)
        self.assertEqual((x, y), (514, 314))

        x2, y2 = compute_popup_position(1900, 1060, 415, 565, 0, 0, 1920, 1080)
        self.assertLessEqual(x2 + 415, 1920 - 12)
        self.assertLessEqual(y2 + 565, 1080 - 12)

        x3, y3 = compute_popup_position(3820, 900, 415, 565, 1920, 0, 1920, 1080)
        self.assertGreaterEqual(x3, 1920 + 12)
        self.assertLessEqual(x3 + 415, 3840 - 12)

    def test_app_matching(self) -> None:
        cfg = ClipFloatConfig()
        self.assertTrue(is_matching_app("keepassxc KeePassXC", cfg.ignored_apps))
        self.assertFalse(is_matching_app("discord Discord", cfg.ignored_apps))
        self.assertTrue(is_matching_app("terminator Terminator", cfg.terminal_apps))
        self.assertFalse(is_matching_app("discord Discord", cfg.terminal_apps))

    def test_gvariant_list_helpers(self) -> None:
        self.assertEqual(_parse_gvariant_str_list("@as []"), [])
        self.assertEqual(_parse_gvariant_str_list("['<Super>v', '<Super>m']"), ["<Super>v", "<Super>m"])
        self.assertEqual(_format_gvariant_str_list(["<Super>m"]), "['<Super>m']")


class TestHeadlessPyQt5UIAndIcons(unittest.TestCase):
    def test_all_svg_icons_render(self) -> None:
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt5.QtWidgets import QApplication
        from clipfloat.icons import _SVG_PATHS, render_svg_pixmap

        _app = QApplication.instance() or QApplication([])
        for name in _SVG_PATHS:
            pix = render_svg_pixmap(name, "#E5E5E5", 16)
            self.assertFalse(pix.isNull(), f"Icon failed to render: {name}")
            self.assertEqual(pix.width(), 32)  # 2x DPR

    def test_popup_master_tabs_and_drawers(self) -> None:
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt5.QtWidgets import QApplication
        from clipfloat.media_loader import MediaLoader
        from clipfloat.ui_popup import ClipFloatPopup

        app = QApplication.instance() or QApplication([])
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "ui.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(max_history=30, _path=base / "config.json")
            x11 = X11Bridge()
            media = MediaLoader()

            it_text = store.add_text("Hello Discord! ClipFloat v2 works everywhere.", cfg, source_app="discord")
            it_code = store.add_text("gcc -Wall -Wextra -Werror main.c -o clip", cfg, source_app="terminator")
            it_color = store.add_text("#60CDFF", cfg, source_app="code")
            it_url = store.add_text("https://github.com/gustavosett/Windows-11-Clipboard-History-For-Linux", cfg, source_app="zen")
            it_img = store.add_image(TINY_PNG, 932, 550, cfg, source_app="zen")
            assert it_text and it_code and it_color and it_url and it_img
            store.toggle_pin(it_code.id)

            popup = ClipFloatPopup(store, cfg, x11, media)
            popup.refresh_list()
            self.assertEqual(len(popup._visible_items), 5)

            # Switch across all 5 Windows 11 master tabs
            for tab_idx in range(5):
                popup.switch_master_tab(tab_idx)
                self.assertEqual(popup._active_master_tab, tab_idx)
                app.processEvents()

            # Test search filtering inside Kaomoji & Symbols tabs
            popup.switch_master_tab(popup.TAB_KAOMOJI)
            popup._search.setText("shrug")
            app.processEvents()
            popup.switch_master_tab(popup.TAB_SYMBOLS)
            popup._search.setText("arrow")
            app.processEvents()

            # Back to Clipboard, test Dump & Settings & Edit & Image Preview drawers
            popup.switch_master_tab(popup.TAB_CLIPBOARD)
            popup.open_dump_drawer()
            self.assertEqual(popup._stack.currentIndex(), popup.PAGE_DUMP)
            self.assertEqual(popup._dump_drawer._current_count, 4)

            popup.open_settings_drawer()
            self.assertEqual(popup._stack.currentIndex(), popup.PAGE_SETTINGS)
            popup._settings_drawer._apply_limit_preset(100)
            self.assertEqual(cfg.max_history, 100)

            popup._on_card_edit(it_code.id)
            self.assertEqual(popup._stack.currentIndex(), popup.PAGE_EDIT)
            popup._on_card_preview(it_img.id)
            self.assertEqual(popup._stack.currentIndex(), popup.PAGE_IMG_PREVIEW)

            popup.close()
            media.shutdown()
            store.close()
            x11.close()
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
