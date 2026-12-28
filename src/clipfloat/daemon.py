"""Background X11 clipboard daemon with Unix socket IPC, instant global Quick-Dump, and popup UI."""

from __future__ import annotations

import hashlib
import os
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Optional

from PyQt5.QtCore import QBuffer, QByteArray, QIODevice, QObject, QPoint, QRectF, Qt, QTimer, pyqtSignal
from PyQt5.QtGui import (
    QClipboard,
    QColor,
    QCursor,
    QIcon,
    QImage,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
)
from PyQt5.QtNetwork import QLocalServer, QLocalSocket
from PyQt5.QtWidgets import QAction, QApplication, QHBoxLayout, QLabel, QMenu, QSystemTrayIcon, QWidget

from .classifier import (
    format_dump_text,
    is_browser_app,
    is_sensitive_window_title,
    looks_like_password_or_secret,
)
from .config import ClipFloatConfig, format_hotkey_label, get_boot_id, get_socket_path
from .hotkey_manager import register_dump_hotkey, register_gnome_hotkey
from .icons import render_svg_pixmap
from .media_loader import MediaLoader
from .storage import ClipboardItem, ClipboardStore
from .styles import ACCENT, SUCCESS
from .ui_popup import ClipFloatPopup
from .updater import UpdateCheckResult, apply_https_update, check_for_updates
from .x11_bridge import X11Bridge, compute_popup_position, is_matching_app


PASSWORD_MIME_HINTS = (
    "x-kde-passwordmanagerhint",
    "application/x-password",
    "text/x-password",
    "application/x-keepass",
    "x-special/gnome-copied-password",
    "org.nspasteboard.concealedtype",
    "org.freedesktop.portal.secret",
    "application/x-secret",
    "x-sensitive",
)


def send_ipc_command(cmd: str, timeout: float = 0.5) -> Optional[str]:
    """Send a command to an already-running ClipFloat daemon over Unix socket."""
    sock_path = get_socket_path()
    if not os.path.exists(sock_path):
        return None
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(timeout)
    try:
        s.connect(sock_path)
        s.sendall((cmd.strip() + "\n").encode("utf-8"))
        data = s.recv(512)
        return data.decode("utf-8", errors="ignore").strip()
    except OSError:
        return None
    finally:
        try:
            s.close()
        except OSError:
            pass


def _build_tray_icon() -> QIcon:
    pix = QPixmap(64, 64)
    pix.fill(Qt.transparent)
    p = QPainter(pix)
    p.setRenderHint(QPainter.Antialiasing)

    bg = QPainterPath()
    bg.addRoundedRect(QRectF(4, 8, 56, 52), 12, 12)
    p.fillPath(bg, QColor("#2B2B2B"))
    p.setPen(QPen(QColor(ACCENT), 3.0))
    p.drawPath(bg)

    clip = QPainterPath()
    clip.addRoundedRect(QRectF(20, 2, 24, 12), 5, 5)
    p.fillPath(clip, QColor(ACCENT))

    p.setPen(QPen(QColor("#F3F3F3"), 3.8, Qt.SolidLine, Qt.RoundCap))
    p.drawLine(18, 28, 46, 28)
    p.drawLine(18, 39, 42, 39)
    p.drawLine(18, 50, 34, 50)
    p.end()
    return QIcon(pix)


class _CursorToast(QWidget):
    """Tiny non-focus-stealing Fluent pill notification near cursor after global Quick-Dump."""

    def __init__(self) -> None:
        super().__init__(None)
        self.setWindowFlags(
            Qt.ToolTip
            | Qt.FramelessWindowHint
            | Qt.WindowStaysOnTopHint
            | Qt.WindowDoesNotAcceptFocus
        )
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WA_ShowWithoutActivating, True)

        lay = QHBoxLayout(self)
        lay.setContentsMargins(12, 7, 14, 7)
        lay.setSpacing(7)
        self._ico = QLabel()
        lay.addWidget(self._ico)
        self._lbl = QLabel("")
        self._lbl.setStyleSheet(
            'color: #F3F3F3; font-family: "Liberation Sans", "DejaVu Sans", sans-serif; '
            "font-size: 12px; font-weight: 600;"
        )
        lay.addWidget(self._lbl)

        self._hide_timer = QTimer(self)
        self._hide_timer.setSingleShot(True)
        self._hide_timer.timeout.connect(self.hide)

    def show_message(self, text: str, x11: X11Bridge, ok: bool = True, duration_ms: int = 1250) -> None:
        self._ico.setPixmap(
            render_svg_pixmap("check" if ok else "dump", SUCCESS if ok else ACCENT, 14)
        )
        self._lbl.setText(text)
        self.adjustSize()

        pos = x11.get_pointer_pos()
        if pos is not None:
            cx, cy = pos
        else:
            qp = QCursor.pos()
            cx, cy = qp.x(), qp.y()

        screen = QApplication.screenAt(QPoint(cx, cy)) or QApplication.primaryScreen()
        avail = screen.availableGeometry()
        tx, ty = compute_popup_position(
            cx, cy, self.width(), self.height(),
            avail.x(), avail.y(), avail.width(), avail.height(),
            offset=16, margin=10,
        )
        self.move(tx, ty)
        self.show()
        self._hide_timer.start(duration_ms)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        rect = QRectF(0.75, 0.75, self.width() - 1.5, self.height() - 1.5)
        path = QPainterPath()
        path.addRoundedRect(rect, 9.0, 9.0)
        p.fillPath(path, QColor(34, 34, 34, 244))
        p.setPen(QPen(QColor(96, 205, 255, 130), 1.1))
        p.drawPath(path)
        p.end()


class ClipFloatDaemon(QObject):
    """Coordinates clipboard watching, persistence, IPC, global Quick-Dump, updates, and popup UI."""

    _boot_update_checked = pyqtSignal(object, int)
    _auto_update_finished = pyqtSignal(bool, str)

    def __init__(self, app: QApplication) -> None:
        super().__init__()
        self.app = app
        self.config = ClipFloatConfig.load()
        self.store = ClipboardStore()
        self.x11 = X11Bridge()
        self.media = MediaLoader(max_gif_cache_mb=self.config.max_gif_cache_mb)

        self._is_new_boot = False
        self._handle_boot_policy()
        self.store.enforce_limits(self.config)

        self.paused = False
        self._ignore_until = 0.0
        self._last_internal_hash = ""
        self._last_owner_win = 0
        self._skip_persist_owner = 0
        self._prev_win = 0
        self._prev_class = ""

        self._boot_update_checked.connect(self._on_boot_update_checked)
        self._auto_update_finished.connect(self._on_auto_update_finished)

        self._toast = _CursorToast()

        self.popup = ClipFloatPopup(self.store, self.config, self.x11, self.media)
        self.popup.paste_item_requested.connect(self._on_paste_item)
        self.popup.copy_item_requested.connect(self._on_copy_item)
        self.popup.paste_text_requested.connect(self._on_paste_text)
        self.popup.copy_text_requested.connect(self._on_copy_text)
        self.popup.paste_expression_requested.connect(self._on_paste_expression)
        self.popup.paste_gif_image_requested.connect(self._on_paste_gif_image)
        self.popup.pause_toggled.connect(self._on_pause_toggled)
        self.popup.hotkey_apply_requested.connect(self._on_apply_hotkey)
        self.popup.dump_hotkey_apply_requested.connect(self._on_apply_dump_hotkey)
        self.popup.history_cleared.connect(self._on_history_cleared)
        self.popup.restart_requested.connect(self.restart_in_place)

        # Debounced clipboard capture
        self._clip_timer = QTimer(self)
        self._clip_timer.setSingleShot(True)
        self._clip_timer.timeout.connect(self._capture_clipboard)

        self.clipboard = self.app.clipboard()
        self.clipboard.dataChanged.connect(self._on_clipboard_changed)

        # Gentle X11 owner watchdog for clipboard persistence
        self._watchdog = QTimer(self)
        self._watchdog.setInterval(900)
        self._watchdog.timeout.connect(self._check_x11_owner)
        self._watchdog.start()

        # Unix domain socket IPC server
        self._server = QLocalServer(self)
        self._server.newConnection.connect(self._on_ipc_connection)
        self._start_ipc_server()

        # Optional tray icon
        self._tray: Optional[QSystemTrayIcon] = None
        self._setup_tray()

        # Clean POSIX signal wakeup timer
        self._sig_timer = QTimer(self)
        self._sig_timer.setInterval(250)
        self._sig_timer.timeout.connect(lambda: None)
        self._sig_timer.start()

        # Seed current clipboard on startup
        QTimer.singleShot(300, self._capture_clipboard)

        # Automatic update check after every reboot (waits for network to settle)
        if self._is_new_boot and self.config.auto_check_updates_on_boot:
            QTimer.singleShot(18000, lambda: self._schedule_boot_update_check(attempt=1))

    def _handle_boot_policy(self) -> None:
        cur_boot = get_boot_id()
        prev_boot = self.config.last_boot_id
        if cur_boot and prev_boot and cur_boot != prev_boot:
            self._is_new_boot = True
            if self.config.clear_unpinned_on_boot:
                self.store.clear_unpinned()
        elif cur_boot and not prev_boot:
            self._is_new_boot = True
        if cur_boot and cur_boot != prev_boot:
            self.config.last_boot_id = cur_boot
            self.config.save()

    def _schedule_boot_update_check(self, attempt: int = 1) -> None:
        def _worker() -> None:
            res = check_for_updates(timeout=8.0)
            self._boot_update_checked.emit(res, attempt)

        threading.Thread(target=_worker, daemon=True, name="clipfloat-boot-update").start()

    def _on_boot_update_checked(self, res: UpdateCheckResult, attempt: int) -> None:
        if not res.ok:
            if attempt == 1:
                QTimer.singleShot(45000, lambda: self._schedule_boot_update_check(attempt=2))
            return

        self.popup.set_update_available(res)
        if res.update_available and self.config.auto_update:
            sha = res.remote_commit

            def _apply_worker() -> None:
                ok, msg = apply_https_update(remote_commit=sha)
                self._auto_update_finished.emit(ok, msg)

            threading.Thread(target=_apply_worker, daemon=True, name="clipfloat-auto-upd").start()

    def _on_auto_update_finished(self, ok: bool, msg: str) -> None:
        if ok:
            self._toast.show_message(f"{msg} — restarting", self.x11, ok=True, duration_ms=1800)
            QTimer.singleShot(300, self.restart_in_place)

    def _start_ipc_server(self) -> None:
        sock_path = get_socket_path()
        try:
            if os.path.exists(sock_path):
                os.unlink(sock_path)
        except OSError:
            pass
        QLocalServer.removeServer(sock_path)
        if self._server.listen(sock_path):
            try:
                os.chmod(sock_path, 0o600)
            except OSError:
                pass

    def _setup_tray(self) -> None:
        if not QSystemTrayIcon.isSystemTrayAvailable():
            return
        tray = QSystemTrayIcon(_build_tray_icon(), self)
        tray.setToolTip("ClipFloat Clipboard Manager")
        menu = QMenu()
        act_open = QAction("Open ClipFloat", menu)
        act_open.triggered.connect(lambda: self.show_popup(open_dump=False))
        act_dump = QAction("Dump Everything…", menu)
        act_dump.triggered.connect(lambda: self.show_popup(open_dump=True))
        menu.addAction(act_open)
        menu.addAction(act_dump)
        menu.addSeparator()
        act_quit = QAction("Quit ClipFloat", menu)
        act_quit.triggered.connect(self.shutdown)
        menu.addAction(act_quit)
        tray.setContextMenu(menu)
        tray.activated.connect(
            lambda reason: self.toggle_popup() if reason == QSystemTrayIcon.Trigger else None
        )
        tray.show()
        self._tray = tray

    # ── IPC Handling ──────────────────────────────────────────────

    def _on_ipc_connection(self) -> None:
        while self._server.hasPendingConnections():
            conn: QLocalSocket = self._server.nextPendingConnection()
            if not conn:
                continue
            conn.readyRead.connect(lambda c=conn: self._handle_ipc_socket(c))
            conn.disconnected.connect(conn.deleteLater)

    def _handle_ipc_socket(self, conn: QLocalSocket) -> None:
        raw = bytes(conn.readAll()).decode("utf-8", errors="ignore").strip()
        cmd = raw.splitlines()[0].strip().lower() if raw else ""

        if cmd == "toggle":
            self.toggle_popup()
            reply = "OK\n"
        elif cmd == "show":
            self.show_popup(open_dump=False)
            reply = "OK\n"
        elif cmd == "hide":
            self.popup.dismiss()
            reply = "OK\n"
        elif cmd == "dump":
            self.show_popup(open_dump=True)
            reply = "OK\n"
        elif cmd == "quick-dump":
            self.global_quick_dump()
            reply = "OK\n"
        elif cmd == "status":
            total, unpinned, pinned = self.store.counts()
            lim = "unlimited" if self.config.max_history == 0 else str(self.config.max_history)
            reply = f"running pid={os.getpid()} total={total} unpinned={unpinned} pinned={pinned} limit={lim}\n"
        elif cmd == "stop":
            reply = "stopping\n"
            QTimer.singleShot(40, self.shutdown)
        else:
            reply = f"unknown:{cmd}\n"

        conn.write(reply.encode("utf-8"))
        conn.flush()
        conn.disconnectFromServer()

    # ── Popup Control & Global Instant Quick-Dump ─────────────────

    def _remember_active_window(self) -> None:
        win = self.x11.get_active_window()
        try:
            my_win = int(self.popup.winId())
        except Exception:
            my_win = 0
        if win and win != my_win:
            self._prev_win = win
            self._prev_class = self.x11.get_window_wm_class(win)

    def toggle_popup(self) -> None:
        if self.popup.isVisible():
            self.popup.dismiss()
        else:
            self.show_popup(open_dump=False)

    def show_popup(self, open_dump: bool = False) -> None:
        if not self.popup.isVisible():
            self._remember_active_window()
        self.popup.show_at_cursor(open_dump=open_dump)

    def global_quick_dump(self) -> None:
        """Instantly merge & paste clipboard history into active window WITHOUT opening popup."""
        if self.popup.isVisible():
            self.popup.dismiss()
        else:
            self._remember_active_window()

        scope = self.config.dump_scope
        if scope == "pinned":
            items = self.store.list_items(category="pinned")
        else:
            items = self.store.list_items(category="all")

        joined, count = format_dump_text(
            items, separator=self.config.dump_separator, order=self.config.dump_order
        )
        if count == 0:
            self._toast.show_message("Clipboard is empty", self.x11, ok=False)
            return

        self._push_raw_text_to_clipboard(joined)
        is_term = is_matching_app(self._prev_class, self.config.terminal_apps)
        if self._prev_win:
            self.x11.activate_window(self._prev_win)
        delay = max(120, self.config.paste_delay_ms)
        if self.x11.can_auto_paste():
            QTimer.singleShot(
                delay, lambda term=is_term: self.x11.send_paste_shortcut(is_terminal=term)
            )
            self._toast.show_message(
                f"Dumped {count} item{'s' if count != 1 else ''}", self.x11, ok=True
            )
        else:
            self._toast.show_message(
                f"Copied {count} item{'s' if count != 1 else ''} — press Ctrl+V", self.x11, ok=True
            )

    # ── Clipboard Watching & Persistence ──────────────────────────

    def _on_clipboard_changed(self) -> None:
        if time.monotonic() < self._ignore_until:
            return
        self._clip_timer.start(65)

    def _check_x11_owner(self) -> None:
        if not self.x11.available or time.monotonic() < self._ignore_until:
            return
        owner = self.x11.get_clipboard_owner_window()
        if owner == 0 and self._last_owner_win != 0:
            if self._last_owner_win == self._skip_persist_owner:
                self._skip_persist_owner = 0
            elif self.config.enable_x11_persistence and not self.paused:
                latest = self.store.get_latest_item()
                if latest:
                    self._push_item_to_clipboard(latest)
        elif owner != 0 and owner != self._last_owner_win:
            try:
                my_win = int(self.popup.winId())
            except Exception:
                my_win = 0
            if owner != my_win and not self._clip_timer.isActive():
                self._clip_timer.start(80)
        self._last_owner_win = owner

    def _is_sensitive_source(
        self,
        formats: list[str],
        source_app: str,
        source_title: str = "",
        raw_text: str = "",
        mime=None,
    ) -> bool:
        lower_fmts = [f.lower() for f in formats]
        for hint in PASSWORD_MIME_HINTS:
            for orig, lf in zip(formats, lower_fmts):
                if hint in lf:
                    if hint == "x-kde-passwordmanagerhint" and mime is not None:
                        val = bytes(mime.data(orig)).decode("utf-8", errors="ignore").strip().lower()
                        if val in ("false", "0", "public", "none"):
                            continue
                    return True
        if is_matching_app(source_app, self.config.ignored_apps):
            return True
        if self.config.block_browser_passwords:
            if is_sensitive_window_title(source_title):
                return True
            if raw_text and looks_like_password_or_secret(
                raw_text, from_browser=is_browser_app(source_app)
            ):
                return True
        return False

    def _capture_clipboard(self) -> None:
        if self.paused or time.monotonic() < self._ignore_until:
            return

        mime = self.clipboard.mimeData(QClipboard.Clipboard)
        if mime is None:
            return

        formats = list(mime.formats())
        owner_win = self.x11.get_clipboard_owner_window()
        owner_class = self.x11.get_clipboard_owner_class()
        owner_title = self.x11.get_clipboard_owner_title()
        if not owner_class:
            active_win = self.x11.get_active_window()
            try:
                my_win = int(self.popup.winId())
            except Exception:
                my_win = 0
            if active_win and active_win != my_win:
                owner_class = self.x11.get_window_wm_class(active_win)
                if not owner_title:
                    owner_title = self.x11.get_window_title(active_win)

        raw_text = mime.text() if mime.hasText() else ""
        if self._is_sensitive_source(
            formats, owner_class, source_title=owner_title, raw_text=raw_text, mime=mime
        ):
            # Leave X11 clipboard untouched so immediate Ctrl+V works, never save to history!
            self._skip_persist_owner = owner_win
            self._last_owner_win = owner_win
            return

        self._skip_persist_owner = 0
        saved: Optional[ClipboardItem] = None

        has_img = mime.hasImage()
        if has_img and not raw_text.strip():
            img = self.clipboard.image(QClipboard.Clipboard)
            if isinstance(img, QImage) and not img.isNull():
                ba = QByteArray()
                buf = QBuffer(ba)
                buf.open(QIODevice.WriteOnly)
                img.save(buf, "PNG")
                buf.close()
                png_bytes = bytes(ba)
                if png_bytes:
                    h = hashlib.sha256(b"img:" + png_bytes).hexdigest()
                    if h != self._last_internal_hash:
                        saved = self.store.add_image(
                            png_bytes,
                            img.width(),
                            img.height(),
                            self.config,
                            source_app=owner_class,
                        )
        elif mime.hasUrls() and not raw_text.strip():
            urls = [u.toLocalFile() or u.toString() for u in mime.urls() if u.isValid()]
            joined = "\n".join(u for u in urls if u)
            if joined:
                h = hashlib.sha256(b"text:" + joined.encode("utf-8")).hexdigest()
                if h != self._last_internal_hash:
                    saved = self.store.add_text(
                        joined,
                        self.config,
                        source_app=owner_class,
                        mime_type="text/uri-list",
                        force_type="file",
                    )
        elif raw_text and raw_text.strip():
            h = hashlib.sha256(b"text:" + raw_text.encode("utf-8")).hexdigest()
            if h != self._last_internal_hash:
                saved = self.store.add_text(
                    raw_text,
                    self.config,
                    source_app=owner_class,
                )
        elif not formats and self.config.enable_x11_persistence:
            latest = self.store.get_latest_item()
            if latest:
                self._push_item_to_clipboard(latest)
            return

        self._last_owner_win = self.x11.get_clipboard_owner_window()
        if saved is not None and self.popup.isVisible():
            self.popup.refresh_list()

    # ── Clipboard Writing & Terminal-Aware Auto-Paste ─────────────

    def _push_item_to_clipboard(self, item: ClipboardItem) -> bool:
        self._ignore_until = time.monotonic() + 0.85
        self._last_internal_hash = item.content_hash
        if item.item_type == "image":
            blob = self.store.resolve_blob_path(item)
            if not blob or not blob.is_file():
                return False
            img = QImage(str(blob))
            if img.isNull():
                return False
            self.clipboard.setImage(img, QClipboard.Clipboard)
            return True
        if item.text_content is not None:
            self.clipboard.setText(item.text_content, QClipboard.Clipboard)
            return True
        return False

    def _push_raw_text_to_clipboard(self, text: str) -> None:
        self._ignore_until = time.monotonic() + 0.85
        self._last_internal_hash = hashlib.sha256(b"text:" + text.encode("utf-8")).hexdigest()
        self.clipboard.setText(text, QClipboard.Clipboard)

    def _perform_auto_paste(self) -> None:
        if not self.config.auto_paste:
            return
        if not self.x11.can_auto_paste():
            self._toast.show_message("Copied — press Ctrl+V", self.x11, ok=True, duration_ms=1100)
            return
        if self._prev_win:
            self.x11.activate_window(self._prev_win)
        is_term = is_matching_app(self._prev_class, self.config.terminal_apps)
        QTimer.singleShot(
            self.config.paste_delay_ms,
            lambda term=is_term: self.x11.send_paste_shortcut(is_terminal=term),
        )

    def _on_paste_item(self, item_id: int) -> None:
        item = self.store.get_item(item_id)
        if not item:
            return
        self.store.mark_used(item_id)
        if self._push_item_to_clipboard(item):
            self._perform_auto_paste()

    def _on_copy_item(self, item_id: int) -> None:
        item = self.store.get_item(item_id)
        if not item:
            return
        self._push_item_to_clipboard(item)

    def _on_paste_text(self, text: str, _count: int) -> None:
        self._push_raw_text_to_clipboard(text)
        self._perform_auto_paste()

    def _on_copy_text(self, text: str, _count: int) -> None:
        self._push_raw_text_to_clipboard(text)

    def _on_paste_expression(self, text: str) -> None:
        """Paste an Emoji, Kaomoji, Symbol, or GIF URL without cluttering clipboard history."""
        self._push_raw_text_to_clipboard(text)
        self._perform_auto_paste()

    def _on_paste_gif_image(self, local_path: str) -> None:
        img = QImage(local_path)
        if img.isNull():
            return
        ba = QByteArray()
        buf = QBuffer(ba)
        buf.open(QIODevice.WriteOnly)
        img.save(buf, "PNG")
        buf.close()
        self._ignore_until = time.monotonic() + 0.85
        self._last_internal_hash = hashlib.sha256(b"img:" + bytes(ba)).hexdigest()
        self.clipboard.setImage(img, QClipboard.Clipboard)
        self._perform_auto_paste()

    def _on_history_cleared(self) -> None:
        self._last_internal_hash = ""

    def restart_in_place(self) -> None:
        """Spawn a detached restart helper and shut down cleanly so an update takes effect."""
        launcher = Path.home() / ".local" / "bin" / "clipfloat"
        cmd = (
            [str(launcher), "--restart"]
            if launcher.exists()
            else [sys.executable, "-m", "clipfloat.main", "--restart"]
        )
        try:
            subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                start_new_session=True,
                close_fds=True,
            )
        except Exception:
            pass
        QTimer.singleShot(120, self.shutdown)

    def _on_pause_toggled(self, paused: bool) -> None:
        self.paused = paused

    def _on_apply_hotkey(self, binding: str) -> None:
        ok, msg = register_gnome_hotkey(binding)
        if ok:
            self.popup.show_toast(f"Popup hotkey: {format_hotkey_label(binding)}", 2800)
        else:
            self.popup.show_toast(f"Hotkey error: {msg[:36]}", 3200)

    def _on_apply_dump_hotkey(self, binding: str) -> None:
        ok, msg = register_dump_hotkey(binding)
        if ok:
            self.popup._update_hints()
            self.popup.show_toast(f"Dump hotkey: {format_hotkey_label(binding)}", 2800)
        else:
            self.popup.show_toast(f"Hotkey error: {msg[:36]}", 3200)

    def shutdown(self) -> None:
        self._watchdog.stop()
        self.media.shutdown()
        self._server.close()
        sock_path = get_socket_path()
        try:
            if os.path.exists(sock_path):
                os.unlink(sock_path)
        except OSError:
            pass
        self.store.close()
        self.x11.close()
        self.app.quit()


def run_daemon(
    show_on_start: bool = False,
    show_dump: bool = False,
    quick_dump_on_start: bool = False,
) -> int:
    existing = send_ipc_command("status", timeout=0.35)
    if existing and existing.startswith("running"):
        if quick_dump_on_start:
            send_ipc_command("quick-dump")
        elif show_dump:
            send_ipc_command("dump")
        elif show_on_start:
            send_ipc_command("show")
        return 0

    QApplication.setAttribute(Qt.AA_EnableHighDpiScaling, True)
    QApplication.setAttribute(Qt.AA_UseHighDpiPixmaps, True)
    app = QApplication(sys.argv)
    app.setApplicationName("ClipFloat")
    app.setQuitOnLastWindowClosed(False)

    daemon = ClipFloatDaemon(app)

    def _handle_sig(_signum, _frame) -> None:
        QTimer.singleShot(0, daemon.shutdown)

    signal.signal(signal.SIGINT, _handle_sig)
    signal.signal(signal.SIGTERM, _handle_sig)

    if quick_dump_on_start:
        QTimer.singleShot(150, daemon.global_quick_dump)
    elif show_dump:
        QTimer.singleShot(150, lambda: daemon.show_popup(open_dump=True))
    elif show_on_start:
        QTimer.singleShot(150, lambda: daemon.show_popup(open_dump=False))

    return app.exec_()
