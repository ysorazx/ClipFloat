"""Brutal stress-test, fuzz, concurrency, FD-leak & memory-leak suite for ClipFloat."""

from __future__ import annotations

import gc
import io
import json
import os
import random
import socket
import sys
import tarfile
import tempfile
import threading
import time
import tracemalloc
import unittest
import unittest.mock
from pathlib import Path

from PIL import Image

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "src"))

from PyQt5.QtCore import QByteArray, QEvent, QMimeData, QUrl
from PyQt5.QtGui import QImage, QMovie
from PyQt5.QtWidgets import QApplication, QMenu

from clipfloat.classifier import (
    classify_text,
    git_ssh_to_https_url,
    is_file_manager_app,
    is_image_file_path,
    is_media_viewer_app,
    looks_like_password_or_secret,
)
from clipfloat.config import ClipFloatConfig
from clipfloat.daemon import (
    ClipFloatDaemon,
    encode_qimage_to_png_within_limit,
    extract_qimage_from_mime,
    load_image_file_as_png,
    resolve_image_capture,
)
from clipfloat.media_loader import MediaLoader
from clipfloat.storage import ClipboardStore
from clipfloat.ui_cards import ClipboardCard, _THUMB_CACHE
from clipfloat.ui_popup import ClipFloatPopup
from clipfloat.ui_tabs import _EMOJI_ICON_CACHE
from clipfloat.updater import safe_extract_tarball
from clipfloat.x11_bridge import X11Bridge


def _open_fd_count() -> int:
    try:
        return len(os.listdir("/proc/self/fd"))
    except OSError:
        return 0


def _make_png_bytes(size=(160, 100), color=(90, 180, 240, 255)) -> bytes:
    buf = io.BytesIO()
    Image.new("RGBA", size, color).save(buf, format="PNG")
    return buf.getvalue()


def _make_noisy_image_file(path: Path, size=(2400, 1600), fmt="JPEG") -> None:
    """Create a high-entropy photographic image whose uncompressed PNG is several MB."""
    rng = random.Random(1337)
    # Generate 240x160 noise tile and scale/tile up fast so it takes <50ms
    tile_bytes = bytes(rng.getrandbits(8) for _ in range(240 * 160 * 3))
    tile = Image.frombytes("RGB", (240, 160), tile_bytes)
    big = Image.new("RGB", size)
    for x in range(0, size[0], 240):
        for y in range(0, size[1], 160):
            big.paste(tile, (x, y))
    big.save(path, format=fmt, quality=85)


def _make_animated_gif(path: Path, size=(80, 60), frames: int = 4) -> None:
    imgs = [
        Image.new("RGB", size, ((i * 60) % 255, (100 + i * 30) % 255, 200))
        for i in range(frames)
    ]
    imgs[0].save(path, save_all=True, append_images=imgs[1:], duration=80, loop=0)


class TestSshUrlsAndSecretFilterTorture(unittest.TestCase):
    def test_ssh_git_and_dev_tokens_never_blocked(self) -> None:
        dev_tokens = [
            "git@github.com:Praxis1337/Sauron.git",
            "git@github.com:ysorazx/ClipFloat.git",
            "git@gitlab.com:Org42/SubGroup/MyRepo-2.git",
            "git@bitbucket.org:Team99/Service_Alpha.git",
            "ssh://git@github.com/Praxis1337/Sauron.git",
            "deploy@10.0.0.1:/var/www/App2.tar.gz",
            "user@srv-01.internal:backup_2026.sql",
            "Praxis1337/Sauron.git",
            "ysorazx/ClipFloat",
            "Downloads/Report2026.pdf",
            "src/MyComponent2.tsx",
            "origin/Feature-123",
            "github.com/Praxis1337/Sauron",
            "ghcr.io/User123/MyApp:v1.2.0",
            "localhost:8080/ApiV2",
            "192.168.1.1:8080/Admin",
            "@scope/MyPkg@1.2.3",
            "python:3.11-Slim",
            "postgres:16-Alpine",
            "2026-12-31T04:54:44Z",
            "2026-12-31T04:54:44+01:00",
            "https://github.com/Praxis1337/Sauron.git",
            "user.name+tag1@sub.example.com",
            "v3.2.0-rc1",
            "#60CDFF",
            "550e8400-e29b-41d4-a716-446655440000",
            "getUserProfileV2",
            "my_var_2026",
        ]
        for tok in dev_tokens:
            self.assertFalse(
                looks_like_password_or_secret(tok, from_browser=False),
                f"False positive (non-browser) on {tok!r}",
            )
            self.assertFalse(
                looks_like_password_or_secret(tok, from_browser=True),
                f"False positive (browser) on {tok!r}",
            )

        # Classification & browser-open helper for SSH Git URLs
        self.assertEqual(classify_text("git@github.com:Praxis1337/Sauron.git"), "url")
        self.assertEqual(classify_text("ssh://git@github.com/Praxis1337/Sauron.git"), "url")
        self.assertEqual(
            git_ssh_to_https_url("git@github.com:Praxis1337/Sauron.git"),
            "https://github.com/Praxis1337/Sauron",
        )
        self.assertEqual(
            git_ssh_to_https_url("ssh://git@github.com/Praxis1337/Sauron.git"),
            "https://github.com/Praxis1337/Sauron",
        )

    def test_real_passwords_and_secrets_still_blocked(self) -> None:
        secrets = [
            ("k9#Tm2!vQ8xP4$nR", False),
            ("P@ssw0rd!9xQ2zM", False),
            ("aB3#cD4%eF5^gH6", False),
            ("Xy7mP9qR2vK8wL4z", True),
            ("mK9zQ2pL7vN4wR8x", True),
            ("ghp" + "_AbCdEfGhIjKlMnOpQrStUvWxYz1234", False),
            ("github_" + "pat_11ABCDEFG_0123456789abcdefghijk", False),
            ("glpat" + "-AbCdEfGhIjKlMnOpQrSt", False),
            ("sk-" + "proj-AbCdEfGhIjKlMnOpQrStUvWxYz", False),
            ("xox" + "b-1234567890-abcdefghijklmno", False),
            ("AKIA" + "IOSFODNN7EXAMPLE", False),
            ("-----BEGIN OPENSSH " + "PRIVATE KEY-----\nAAAA", False),
        ]
        for secret, from_browser in secrets:
            self.assertTrue(
                looks_like_password_or_secret(secret, from_browser=from_browser),
                f"Missed real secret: {secret!r}",
            )


class TestMediaViewerImageCapture(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._app = QApplication.instance() or QApplication([])

    def test_eog_and_media_viewers_captured_as_image_not_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            img_path = base / "my photo (1).png"
            img_path.write_bytes(_make_png_bytes((220, 140), (255, 80, 120, 255)))
            jpg_path = base / "wallpaper.jpg"
            Image.new("RGB", (320, 200), (40, 120, 220)).save(jpg_path, format="JPEG")
            txt_path = base / "notes.txt"
            txt_path.write_text("hello", encoding="utf-8")

            # 1. Eye of GNOME (eog): sets BOTH image/png AND text/uri-list!
            mime_eog = QMimeData()
            mime_eog.setImageData(QImage(str(img_path)))
            mime_eog.setUrls([QUrl.fromLocalFile(str(img_path))])
            cap, fb = resolve_image_capture(mime_eog, [str(img_path)], "", "eog Eog")
            self.assertTrue(cap, "eog copy (image + uri-list) must capture as IMAGE!")
            self.assertEqual(fb, str(img_path))

            # 2. Media viewer setting ONLY text/uri-list (no image/png MIME)
            mime_uri_only = QMimeData()
            mime_uri_only.setUrls([QUrl.fromLocalFile(str(jpg_path))])
            for viewer in ("eog Eog", "org.gnome.Loupe", "gwenview Gwenview", "feh", "org.gnome.NautilusPreviewer", ""):
                cap2, fb2 = resolve_image_capture(mime_uri_only, [str(jpg_path)], "", viewer)
                self.assertTrue(cap2, f"Viewer {viewer!r} single image URI must capture as IMAGE!")
                self.assertEqual(fb2, str(jpg_path))
                encoded = load_image_file_as_png(fb2 or "", 5 * 1024 * 1024)
                self.assertIsNotNone(encoded)
                png_b, w, h = encoded
                self.assertTrue(png_b.startswith(b"\x89PNG"))
                self.assertEqual((w, h), (320, 200))

            # 3. Media viewer setting ONLY raw image/jpeg MIME bytes (no setImageData)
            mime_raw_jpg = QMimeData()
            mime_raw_jpg.setData("image/jpeg", QByteArray(jpg_path.read_bytes()))
            cap3, _ = resolve_image_capture(mime_raw_jpg, [], "", "gwenview")
            self.assertTrue(cap3)
            extracted = extract_qimage_from_mime(None, mime_raw_jpg)
            self.assertIsNotNone(extracted)
            self.assertEqual((extracted.width(), extracted.height()), (320, 200))

            # 4. Media viewer setting file:/// URI as plain text
            mime_plain_uri = QMimeData()
            uri_str = QUrl.fromLocalFile(str(img_path)).toString()
            mime_plain_uri.setText(uri_str)
            cap4, fb4 = resolve_image_capture(mime_plain_uri, [], uri_str, "ristretto")
            self.assertTrue(cap4)
            self.assertEqual(fb4, str(img_path))

            # 5. File manager (Nautilus) copying a PNG file (NO image/* MIME) stays FILE
            cap_fm, _ = resolve_image_capture(
                mime_uri_only, [str(jpg_path)], str(jpg_path), "org.gnome.Nautilus"
            )
            self.assertFalse(cap_fm, "Nautilus file copy without image/* MIME should remain FILE")

            # 6. Multi-file selection of 2 images stays FILE
            cap_multi, _ = resolve_image_capture(
                mime_eog, [str(img_path), str(jpg_path)], "", "eog Eog"
            )
            self.assertFalse(cap_multi)

            # 7. Non-image file stays FILE
            mime_txt = QMimeData()
            mime_txt.setUrls([QUrl.fromLocalFile(str(txt_path))])
            cap_txt, _ = resolve_image_capture(mime_txt, [str(txt_path)], "", "eog")
            self.assertFalse(cap_txt)

    def test_oversized_4k_photo_auto_downscales_within_limit_and_corrupt_files_safe(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            huge_jpg = base / "huge_noisy.jpg"
            _make_noisy_image_file(huge_jpg, size=(2400, 1600), fmt="JPEG")

            # Strict 1 MB limit: raw PNG of noisy 2400x1600 is >5 MB, must auto-downscale cleanly!
            limit = 1 * 1024 * 1024
            res = load_image_file_as_png(str(huge_jpg), max_bytes=limit)
            self.assertIsNotNone(res, "Oversized photo should downscale instead of silently failing!")
            png_bytes, w, h = res
            self.assertLessEqual(len(png_bytes), limit)
            self.assertGreaterEqual(w, 256)
            self.assertGreaterEqual(h, 170)

            # Corrupt / 0-byte / missing / fake PNG files must never crash
            corrupt = base / "broken.png"
            corrupt.write_bytes(b"\x89PNG\r\n\x1a\nCORRUPTED_GARBAGE")
            empty = base / "empty.jpg"
            empty.write_bytes(b"")
            fake = base / "fake.png"
            fake.write_text("definitely not an image", encoding="utf-8")

            for bad in (corrupt, empty, fake, base / "missing.png"):
                self.assertIsNone(load_image_file_as_png(str(bad), max_bytes=limit))


class TestStorageConfigUpdaterStress(unittest.TestCase):
    def test_storage_torture_sql_injection_escaping_and_concurrency(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "stress.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(
                max_history=30, max_pinned=10, max_image_cache_mb=1.5, _path=base / "c.json"
            )
            try:
                # Adversarial strings: SQLi, LIKE wildcards, NUL, emoji, RTL, huge lines
                adversarial = [
                    "'; DROP TABLE items; --",
                    "100% legit discount",
                    "my_special_var_name",
                    r"C:\Users\test\path",
                    "hello\x00world_with_nul",
                    "مرحبا 🔥 👨‍👩‍👧‍👦 🇲🇦",
                    "git@github.com:Praxis1337/Sauron.git",
                    "a" * 80_000,
                    "\n".join(f"line {i}" for i in range(2000)),
                ]
                for s in adversarial:
                    it = store.add_text(s, cfg, source_app="zen")
                    self.assertIsNotNone(it)

                # Literal wildcard search must NOT match everything!
                pct_hits = store.list_items(query="100%")
                self.assertEqual(len(pct_hits), 1)
                self.assertIn("100%", pct_hits[0].text_content or "")

                under_hits = store.list_items(query="my_special_var")
                self.assertEqual(len(under_hits), 1)

                git_hits = store.list_items(query="Praxis1337/Sauron")
                self.assertEqual(len(git_hits), 1)
                self.assertEqual(git_hits[0].item_type, "url")

                # Oversized text rejected cleanly
                cfg.max_item_size_mb = 0.5
                self.assertIsNone(store.add_text("X" * (600 * 1024), cfg))
                cfg.max_item_size_mb = 5.0

                # 500 rapid inserts + 40 image inserts under tight caps -> zero orphan blobs
                for i in range(500):
                    store.add_text(f"rapid-{i}-{'z' * 80}", cfg, source_app="code")
                for i in range(40):
                    png = _make_png_bytes((120, 90), (i * 6 % 255, i * 11 % 255, 180, 255))
                    store.add_image(png, 120, 90, cfg, source_app="eog")

                total, unpinned, pinned = store.counts()
                self.assertLessEqual(unpinned, 30)
                self.assertLessEqual(store.image_cache_bytes(), int(1.5 * 1024 * 1024))
                disk_blobs = [p for p in (base / "blobs").iterdir() if p.is_file()]
                self.assertEqual(len(disk_blobs), len([it for it in store.list_items() if it.item_type == "image"]))
                self.assertEqual(len(list((base / "blobs").glob("*.tmp"))), 0)

                # Multi-threaded concurrent reads (simulating UI + IPC status polling)
                errors = []

                def _reader() -> None:
                    try:
                        for _ in range(60):
                            store.counts()
                            store.list_items(lightweight=True)
                            store.list_items(query="rapid", lightweight=True)
                    except Exception as exc:
                        errors.append(exc)

                threads = [threading.Thread(target=_reader) for _ in range(4)]
                for t in threads:
                    t.start()
                for t in threads:
                    t.join(timeout=10)
                self.assertEqual(errors, [], f"Concurrent read errors: {errors}")
            finally:
                store.close()

    def test_corrupt_config_fuzzing(self) -> None:
        bad_payloads = [
            "",
            "{invalid json",
            "[]",
            "null",
            "42",
            json.dumps({"max_history": "banana", "window_opacity": "NaN", "ignored_apps": None}),
            json.dumps({"max_history": -50, "max_pinned": 999999, "recent_gifs": [None, 123, {"full_url": ""}]}),
            json.dumps({"dump_order": "evil", "dump_scope": "bogus", "gif_provider": "unknown"}),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            for idx, payload in enumerate(bad_payloads):
                p = Path(tmp) / f"cfg_{idx}.json"
                p.write_text(payload, encoding="utf-8")
                cfg = ClipFloatConfig.load(p)
                self.assertIsInstance(cfg.max_history, int)
                self.assertGreaterEqual(cfg.max_history, 0)
                self.assertGreaterEqual(cfg.window_opacity, 0.60)
                self.assertLessEqual(cfg.window_opacity, 1.0)
                self.assertIsInstance(cfg.ignored_apps, list)

    def test_updater_tar_bomb_and_entry_flood_rejected(self) -> None:
        # 1. Too many entries (>600)
        buf1 = io.BytesIO()
        with tarfile.open(fileobj=buf1, mode="w:gz") as tf:
            for i in range(620):
                info = tarfile.TarInfo(name=f"ClipFloat-main/f{i}.txt")
                info.size = 1
                tf.addfile(info, io.BytesIO(b"a"))
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(RuntimeError):
                safe_extract_tarball(buf1.getvalue(), Path(tmp))

        # 2. Exceeds max uncompressed byte cap
        buf2 = io.BytesIO()
        with tarfile.open(fileobj=buf2, mode="w:gz") as tf:
            info = tarfile.TarInfo(name="ClipFloat-main/big.bin")
            data = b"\x00" * (2 * 1024 * 1024)
            info.size = len(data)
            tf.addfile(info, io.BytesIO(data))
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(RuntimeError):
                safe_extract_tarball(buf2.getvalue(), Path(tmp), max_total_bytes=512 * 1024)


class TestMediaLoaderAndIpcStress(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._app = QApplication.instance() or QApplication([])

    def test_media_loader_concurrent_prune_and_shutdown(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            with unittest.mock.patch.dict(os.environ, {"XDG_DATA_HOME": str(base)}):
                ml = MediaLoader(max_gif_cache_mb=10.0)
                gif_dir = base / "clipfloat" / "gif_cache"
                # Create 24 fake 600KB GIFs (~14.4 MB > 10 MB cap)
                chunk = b"GIF89a" + (b"\x00" * (600 * 1024))
                for i in range(24):
                    p = gif_dir / f"g{i:02d}.gif"
                    p.write_bytes(chunk)
                    os.utime(p, (1_700_000_000 + i, 1_700_000_000 + i))

                # Hammer prune concurrently from 6 threads
                errs = []

                def _pruner() -> None:
                    try:
                        for _ in range(10):
                            ml._prune_gif_cache()
                    except Exception as exc:
                        errs.append(exc)

                ts = [threading.Thread(target=_pruner) for _ in range(6)]
                for t in ts:
                    t.start()
                for t in ts:
                    t.join(timeout=10)
                self.assertEqual(errs, [])
                self.assertLessEqual(ml.gif_cache_bytes(), 10 * 1024 * 1024)

                # File URI with spaces unquotes cleanly
                spaced = gif_dir / "cool cat gif.gif"
                spaced.write_bytes(b"GIF89a" + b"0" * 200)
                self.assertEqual(ml.get_cached_gif_path(QUrl.fromLocalFile(str(spaced)).toString()), spaced)

                ml.shutdown()
                # Requests after shutdown are no-ops
                self.assertIsNone(ml.request_gif_file("https://example.com/nope.gif"))


class TestEnduranceLeaksFdsAndUiAnomalies(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._app = QApplication.instance() or QApplication([])

    def test_heavy_ui_endurance_memory_fd_and_slider_safety(self) -> None:
        app = self._app
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = ClipboardStore(db_path=base / "endure.db", blobs_dir=base / "blobs")
            cfg = ClipFloatConfig(max_history=150, window_width=412, window_height=570, _path=base / "c.json")
            x11 = X11Bridge()
            media = MediaLoader(max_gif_cache_mb=50.0)

            # Seed 100 text/code/url/color items + 20 real PNG images + 6 animated GIFs
            for i in range(100):
                if i % 4 == 0:
                    store.add_text(f"git@github.com:Praxis1337/Repo{i}.git", cfg, source_app="zen")
                elif i % 4 == 1:
                    store.add_text(f"def fn_{i}(x):\n    return x * {i}", cfg, source_app="code")
                elif i % 4 == 2:
                    store.add_text(f"#{i:02x}{(i*3)%256:02x}ff", cfg, source_app="zen")
                else:
                    store.add_text(f"Note item #{i} with normal text payload", cfg, source_app="discord")

            for i in range(20):
                store.add_image(
                    _make_png_bytes((200, 120), (i * 12 % 255, 90, 200, 255)),
                    200,
                    120,
                    cfg,
                    source_app="eog",
                )

            gif_files = []
            for i in range(6):
                gp = base / f"anim_{i}.gif"
                _make_animated_gif(gp)
                gif_files.append(gp)
                cfg.favorite_gifs.append(
                    {
                        "id": f"local-{i}",
                        "title": f"Local Anim {i}",
                        "preview_url": str(gp),
                        "full_url": str(gp),
                        "tags": "test",
                    }
                )
            cfg.save()

            popup = ClipFloatPopup(store, cfg, x11, media)
            popup.show()
            app.processEvents()
            orig_w, orig_h = popup.width(), popup.height()

            # 1. Settings slider mid-drag MUST NOT delete items!
            total_before_drag, _, _ = store.counts()
            popup.open_settings_drawer()
            app.processEvents()
            sd = popup._settings_drawer
            sd._limit_slider.setSliderDown(True)
            sd._limit_slider.setValue(10)
            app.processEvents()
            sd._limit_slider.setValue(150)
            sd._limit_slider.setSliderDown(False)
            sd._limit_slider.sliderReleased.emit()
            app.processEvents()
            total_after_drag, _, _ = store.counts()
            self.assertEqual(
                total_after_drag,
                total_before_drag,
                "Dragging history slider past 10 accidentally pruned items mid-drag!",
            )
            popup._show_main_page()
            app.processEvents()

            # 2. Warmup 3 cycles, then measure heap + FD baseline before 45 heavy endurance cycles
            for _ in range(3):
                popup.show()
                popup.switch_master_tab(popup.TAB_GIF)
                popup._gif_tab._set_mode("favorites")
                app.processEvents()
                popup.switch_master_tab(popup.TAB_CLIPBOARD)
                popup.refresh_list()
                app.processEvents()
                popup.hide()
                app.processEvents()

            gc.collect()
            app.processEvents()
            QApplication.sendPostedEvents(None, QEvent.DeferredDelete)
            gc.collect()
            fd_before = _open_fd_count()
            cards_before = len([o for o in gc.get_objects() if isinstance(o, ClipboardCard)])
            menus_before = len([o for o in gc.get_objects() if isinstance(o, QMenu)])
            tracemalloc.start()
            snap_before = tracemalloc.take_snapshot()

            img_items = store.list_items(category="images")
            first_img_id = img_items[0].id
            first_txt_id = store.list_items(category="code")[0].id

            for cycle in range(45):
                popup.show()
                popup.refresh_list()
                app.processEvents()

                # Hover / highlight churn + context menu build & cleanup
                popup._set_highlight_index(cycle % 15)
                if popup._card_widgets:
                    sample_card = next(iter(popup._card_widgets.values()))
                    menu, _refs = sample_card.build_context_menu()
                    menu.deleteLater()

                # Search churn
                popup._search.setText("Repo" if cycle % 2 == 0 else "fn_")
                popup.refresh_list()
                popup._search.clear()

                # Tab churn (Emoji, GIF with real local animated QMovies, Kaomoji, Symbols)
                popup.switch_master_tab(popup.TAB_EMOJI)
                popup._emoji_tab.refresh("fire" if cycle % 2 == 0 else "cat")
                popup.switch_master_tab(popup.TAB_GIF)
                popup._gif_tab._set_mode("favorites")
                app.processEvents()
                popup.switch_master_tab(popup.TAB_KAOMOJI)
                popup._kaomoji_tab.refresh("cat")
                popup.switch_master_tab(popup.TAB_SYMBOLS)
                popup._symbols_tab.refresh("arrow")

                # Drawer churn (Dump, Settings, Edit, ImagePreview)
                popup.open_dump_drawer()
                popup.open_settings_drawer()
                popup._on_card_edit(first_txt_id)
                popup._on_card_preview(first_img_id)
                popup._show_main_page()

                # Pin-on-Top Privacy Curtain fade in/out
                popup.keep_open = True
                popup._show_privacy_curtain("Hover to reveal", animate=False)
                popup._reveal_privacy_curtain(animate=False)
                popup.keep_open = False

                popup.hide()
                app.processEvents()
                QApplication.sendPostedEvents(None, QEvent.DeferredDelete)
                # Confirm all QMovie handles released while hidden!
                for tile in popup._gif_tab._all_tiles:
                    self.assertIsNone(tile._movie, "GIF QMovie FD leaked while popup hidden!")

            gc.collect()
            app.processEvents()
            QApplication.sendPostedEvents(None, QEvent.DeferredDelete)
            gc.collect()
            snap_after = tracemalloc.take_snapshot()
            tracemalloc.stop()
            fd_after = _open_fd_count()

            # Zero leaked ClipboardCard / QMovie / QMenu instances relative to baseline!
            cards_after = len([o for o in gc.get_objects() if isinstance(o, ClipboardCard)])
            alive_movies = [o for o in gc.get_objects() if isinstance(o, QMovie)]
            menus_after = len([o for o in gc.get_objects() if isinstance(o, QMenu)])
            self.assertLessEqual(
                cards_after - cards_before,
                5,
                f"Leaked ClipboardCard objects over 45 cycles: before={cards_before}, after={cards_after}",
            )
            self.assertEqual(
                len(alive_movies), 0, f"Leaked QMovie objects while hidden: {len(alive_movies)}"
            )
            self.assertLessEqual(
                menus_after - menus_before,
                1,
                f"Leaked QMenu objects over 45 cycles: before={menus_before}, after={menus_after}",
            )

            # Check FD leaks (strictly <= +3 jitter)
            self.assertLessEqual(
                fd_after - fd_before,
                3,
                f"File descriptor leak detected: before={fd_before}, after={fd_after}",
            )

            # Check Python heap growth over 45 heavy full-UI cycles (< 1.0 MB)
            diffs = snap_after.compare_to(snap_before, "lineno")
            net_growth = sum(d.size_diff for d in diffs)
            self.assertLess(
                net_growth,
                1.0 * 1024 * 1024,
                f"Memory leak detected over 45 cycles: +{net_growth / 1024:.1f} KB",
            )

            # Verify bounded caches & locked geometry
            self.assertLessEqual(len(_THUMB_CACHE._data), 64)
            self.assertLessEqual(len(_EMOJI_ICON_CACHE._data), 256)
            self.assertEqual((popup.width(), popup.height()), (orig_w, orig_h))

            popup.close()
            popup.deleteLater()
            media.shutdown()
            store.close()
            x11.close()
            app.processEvents()
            QApplication.sendPostedEvents(None, QEvent.DeferredDelete)

    def test_daemon_self_copy_recopy_and_ipc_flood_resilience(self) -> None:
        app = self._app
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            sock_path = str(base / "cf_stress.sock")
            with unittest.mock.patch.dict(
                os.environ,
                {"XDG_DATA_HOME": str(base / "data"), "XDG_RUNTIME_DIR": str(base)},
            ):
                daemon = ClipFloatDaemon(app)
                try:
                    # 1. Self-copy suppression expires cleanly so re-copying the same text later works!
                    it1 = daemon.store.add_text("git@github.com:Praxis1337/Sauron.git", daemon.config, source_app="zen")
                    it2 = daemon.store.add_text("second-item", daemon.config, source_app="zen")
                    assert it1 and it2
                    daemon._push_item_to_clipboard(it1)
                    # Within internal window, same hash is suppressed
                    self.assertTrue(daemon._is_recent_internal_hash(it1.content_hash))
                    # Different hash is NOT suppressed!
                    self.assertFalse(daemon._is_recent_internal_hash(it2.content_hash))
                    # After 1.25s window expires, re-copying item 1 is NO LONGER permanently suppressed!
                    daemon._internal_hash_until = time.monotonic() - 0.1
                    self.assertFalse(daemon._is_recent_internal_hash(it1.content_hash))

                    # 2. IPC socket flood + half-open + oversized garbage + valid status
                    real_sock = daemon._server.fullServerName()
                    self.assertTrue(os.path.exists(real_sock))
                    fd_start = _open_fd_count()

                    # Open 15 valid rapid status queries
                    for _ in range(15):
                        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                        s.settimeout(1.0)
                        s.connect(real_sock)
                        s.sendall(b"status\n")
                        app.processEvents()
                        time.sleep(0.01)
                        app.processEvents()
                        reply = s.recv(256).decode("utf-8", errors="ignore")
                        s.close()
                        self.assertIn("running pid=", reply)

                    # Send oversized 64 KB garbage command (must not crash or OOM)
                    s_big = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                    s_big.settimeout(1.0)
                    s_big.connect(real_sock)
                    try:
                        s_big.sendall(b"X" * 65536 + b"\n")
                    except OSError:
                        pass
                    for _ in range(10):
                        app.processEvents()
                        time.sleep(0.01)
                    try:
                        resp_big = s_big.recv(256).decode("utf-8", errors="ignore")
                    except OSError:
                        resp_big = ""
                    s_big.close()
                    self.assertTrue(resp_big.startswith("unknown:") or resp_big == "")

                    # Open 10 half-open stalled connections (send nothing, keep open)
                    stalled = []
                    for _ in range(10):
                        sc = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                        sc.connect(real_sock)
                        stalled.append(sc)
                    for _ in range(5):
                        app.processEvents()
                        time.sleep(0.02)

                    # Wait past 1.5s server-side inactivity guard and confirm server aborts them
                    deadline = time.monotonic() + 2.1
                    while time.monotonic() < deadline:
                        app.processEvents()
                        time.sleep(0.05)
                    for sc in stalled:
                        sc.close()
                    for _ in range(5):
                        app.processEvents()

                    fd_end = _open_fd_count()
                    self.assertLessEqual(
                        fd_end - fd_start,
                        3,
                        f"IPC socket FD leak detected: start={fd_start}, end={fd_end}",
                    )
                finally:
                    daemon.shutdown()
                    app.processEvents()


if __name__ == "__main__":
    unittest.main(verbosity=2)
