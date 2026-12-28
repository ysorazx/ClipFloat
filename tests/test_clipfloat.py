"""Deep automated test suite for ClipFloat: limits, X11/Wayland, multi-DE, updater security, UI regression."""

from __future__ import annotations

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
import unittest
from pathlib import Path
from unittest import mock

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
from clipfloat.hotkey_manager import (
    _format_gvariant_str_list,
    _parse_gvariant_str_list,
    _to_xfce_binding,
    detect_desktop,
)
from clipfloat.storage import ClipboardStore
from clipfloat.updater import apply_https_update, safe_extract_tarball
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
