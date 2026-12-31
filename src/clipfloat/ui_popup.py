"""Main floating Windows 11 Fluent Dark popup window with master expression & clipboard tabs."""

from __future__ import annotations

import shutil
import time
from pathlib import Path
from typing import Dict, List, Optional, Set

from PyQt5.QtCore import (
    QEasingCurve,
    QEvent,
    QPoint,
    QPropertyAnimation,
    QRectF,
    QSize,
    Qt,
    QTimer,
    pyqtProperty,
    pyqtSignal,
)
from PyQt5.QtGui import (
    QColor,
    QCursor,
    QFont,
    QKeyEvent,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPalette,
    QPen,
    QRadialGradient,
)
from PyQt5.QtWidgets import (
    QApplication,
    QFileDialog,
    QFrame,
    QGraphicsDropShadowEffect,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QPushButton,
    QScrollArea,
    QSizeGrip,
    QSizePolicy,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from .classifier import format_dump_text, transform_text
from .config import ClipFloatConfig, format_hotkey_label
from .icons import render_svg_pixmap, svg_icon
from .media_loader import MediaLoader
from .storage import ClipboardItem, ClipboardStore
from .styles import ACCENT, APP_QSS, PIN_GOLD, load_bundled_fonts
from .ui_cards import ClipboardCard
from .ui_drawers import DumpDrawer, EditDrawer, ImagePreviewDrawer, SettingsDrawer
from .ui_tabs import EmojiTab, GifTab, HorizontalPillBar, KaomojiTab, SymbolsTab
from .updater import UpdateCheckResult
from .x11_bridge import X11Bridge, compute_popup_position


class _ScrollEdgeFadeOverlay(QWidget):
    """Sleek mouse-transparent top & bottom fade overlay on scrollable viewports."""

    def __init__(self, scroll_area: QScrollArea, top_h: int = 18, bot_h: int = 22) -> None:
        vp = scroll_area.viewport()
        super().__init__(vp)
        self._scroll = scroll_area
        self._top_h = top_h
        self._bot_h = bot_h
        self.setAttribute(Qt.WA_TransparentForMouseEvents, True)
        self.setAttribute(Qt.WA_NoSystemBackground, True)
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setGeometry(vp.rect())
        vp.installEventFilter(self)
        sb = scroll_area.verticalScrollBar()
        sb.valueChanged.connect(self.update)
        sb.rangeChanged.connect(self.update)
        self.raise_()
        self.show()

    def eventFilter(self, obj, event) -> bool:
        if obj is self._scroll.viewport() and event.type() == QEvent.Resize:
            self.setGeometry(obj.rect())
            self.raise_()
        return False

    def paintEvent(self, _event) -> None:
        sb = self._scroll.verticalScrollBar()
        mx = sb.maximum()
        if mx <= 0:
            return
        val = sb.value()
        w, h = float(self.width()), float(self.height())
        if w <= 0 or h <= 0:
            return
        p = QPainter(self)
        p.setPen(Qt.NoPen)
        if val > 0:
            fade_h = min(float(self._top_h), h * 0.25)
            alpha = min(225, int(225 * min(1.0, val / 18.0)))
            g = QLinearGradient(0, 0, 0, fade_h)
            g.setColorAt(0.0, QColor(25, 26, 28, alpha))
            g.setColorAt(0.55, QColor(25, 26, 28, int(alpha * 0.42)))
            g.setColorAt(1.0, QColor(25, 26, 28, 0))
            p.fillRect(QRectF(0.0, 0.0, w, fade_h), g)
        if val < mx:
            fade_h = min(float(self._bot_h), h * 0.25)
            alpha = min(230, int(230 * min(1.0, (mx - val) / 18.0)))
            g = QLinearGradient(0, h - fade_h, 0, h)
            g.setColorAt(0.0, QColor(24, 25, 27, 0))
            g.setColorAt(0.48, QColor(24, 25, 27, int(alpha * 0.48)))
            g.setColorAt(1.0, QColor(24, 25, 27, alpha))
            p.fillRect(QRectF(0.0, h - fade_h, w, fade_h), g)
        p.end()


class _HeaderActionButton(QPushButton):
    """Header utility icon button with Graphite active bottom cyan pill & optional update badge."""

    def __init__(self, icon_name: str, tooltip: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._icon_name = icon_name
        self._has_badge = False
        self._drawer_active = False
        self.setObjectName("HeaderIconBtn")
        self.setIcon(svg_icon(icon_name, color="#F0F0F4", size=21))
        self.setIconSize(QSize(21, 21))
        self.setToolTip(tooltip)
        self.setCursor(Qt.PointingHandCursor)
        self.setFocusPolicy(Qt.NoFocus)

    @property
    def has_badge(self) -> bool:
        return self._has_badge

    def set_drawer_active(self, active: bool) -> None:
        self._drawer_active = bool(active)
        self.setProperty("active", "true" if self._drawer_active else "false")
        self.setIcon(svg_icon(self._icon_name, color="#FFFFFF" if active else "#F0F0F4", size=21))
        self.style().unpolish(self)
        self.style().polish(self)
        self.update()

    def set_badge(self, active: bool) -> None:
        active = bool(active)
        if self._has_badge != active:
            self._has_badge = active
            if self._icon_name == "settings":
                self.setToolTip(
                    "Settings · Update available! (Ctrl+,)"
                    if active
                    else "Settings & History Limit (Ctrl+,)"
                )
            self.update()

    def paintEvent(self, event) -> None:
        super().paintEvent(event)
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        if self._drawer_active:
            pill_w = 22.0
            pill_h = 3.0
            x = (self.width() - pill_w) / 2.0
            y = self.height() - pill_h
            p.setPen(Qt.NoPen)
            p.setBrush(QColor("#7CC8F8"))
            p.drawRoundedRect(QRectF(x, y, pill_w, pill_h), 1.5, 1.5)
        if self._has_badge:
            cx = self.width() - 5.5
            cy = 5.5
            p.setPen(Qt.NoPen)
            p.setBrush(QColor("#222325"))
            p.drawEllipse(QRectF(cx - 4.4, cy - 4.4, 8.8, 8.8))
            p.setBrush(QColor(ACCENT))
            p.drawEllipse(QRectF(cx - 3.0, cy - 3.0, 6.0, 6.0))
        p.end()


class _MinimalSizeGrip(QSizeGrip):
    """Crisp two-line minimal Graphite diagonal resize indicator in bottom-right corner."""

    def __init__(self, parent: QWidget) -> None:
        super().__init__(parent)
        self.setFixedSize(14, 14)
        self.setCursor(Qt.SizeFDiagCursor)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        pen = QPen(QColor(255, 255, 255, 175), 1.35, Qt.SolidLine, Qt.RoundCap)
        p.setPen(pen)
        w, h = self.width(), self.height()
        p.drawLine(w - 9, h - 2, w - 2, h - 9)
        p.drawLine(w - 5, h - 2, w - 2, h - 5)
        p.end()


class _PrivacyCurtain(QFrame):
    """Full-body frosted Liquid Graphite glass curtain with smooth native opacity fade (no nested QGraphicsEffect)."""

    reveal_requested = pyqtSignal()

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setCursor(Qt.PointingHandCursor)
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setStyleSheet("QFrame { background: transparent; border: none; }")
        self._title_text = "Privacy Shield Active"
        self._sub_text = "Hover or click to reveal clipboard content"
        self._eye_pix = render_svg_pixmap("eye", "#74D2FC", 46)
        self._curtain_opacity = 0.0
        self._fading_out = False

        self._fade_anim = QPropertyAnimation(self, b"curtain_opacity", self)
        self._fade_anim.setEasingCurve(QEasingCurve.OutCubic)
        self._fade_anim.finished.connect(self._on_fade_finished)
        self.hide()

    def _get_curtain_opacity(self) -> float:
        return self._curtain_opacity

    def _set_curtain_opacity(self, val: float) -> None:
        self._curtain_opacity = max(0.0, min(1.0, float(val)))
        self.update()

    curtain_opacity = pyqtProperty(float, fget=_get_curtain_opacity, fset=_set_curtain_opacity)

    def set_reason(self, subtitle: str) -> None:
        self._sub_text = subtitle
        self.update()

    def fade_in(self, subtitle: str, animate: bool = True) -> None:
        self._sub_text = subtitle
        self._fading_out = False
        self.setAttribute(Qt.WA_TransparentForMouseEvents, False)
        self._fade_anim.stop()
        if not self.isVisible():
            self._curtain_opacity = 0.0 if animate else 1.0
            self.show()
        self.raise_()
        if animate:
            self._fade_anim.setDuration(180)
            self._fade_anim.setStartValue(self._curtain_opacity)
            self._fade_anim.setEndValue(1.0)
            self._fade_anim.start()
        else:
            self._curtain_opacity = 1.0
            self.update()

    def fade_out(self, animate: bool = True) -> None:
        if not self.isVisible():
            self._fading_out = False
            self._curtain_opacity = 0.0
            return
        self._fading_out = True
        self.setAttribute(Qt.WA_TransparentForMouseEvents, True)
        self._fade_anim.stop()
        if animate:
            self._fade_anim.setDuration(140)
            self._fade_anim.setStartValue(self._curtain_opacity)
            self._fade_anim.setEndValue(0.0)
            self._fade_anim.start()
        else:
            self._curtain_opacity = 0.0
            self.hide()
            self._fading_out = False

    def _on_fade_finished(self) -> None:
        if self._fading_out and self._curtain_opacity <= 0.01:
            self.hide()
            self._fading_out = False

    def paintEvent(self, _event) -> None:
        if self._curtain_opacity <= 0.005:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)
        p.setOpacity(self._curtain_opacity)

        w, h = float(self.width()), float(self.height())
        r = 16.0
        path = QPainterPath()
        # Flush straight top edge right under header divider, smooth rounded bottom matching outer shell
        path.moveTo(0.0, 0.0)
        path.lineTo(w, 0.0)
        path.lineTo(w, h - r)
        path.quadTo(w, h, w - r, h)
        path.lineTo(r, h)
        path.quadTo(0.0, h, 0.0, h - r)
        path.closeSubpath()

        grad = QLinearGradient(0, 0, w * 0.78, h * 0.92)
        grad.setColorAt(0.0, QColor(94, 94, 96, 255))
        grad.setColorAt(0.24, QColor(65, 66, 68, 255))
        grad.setColorAt(0.55, QColor(47, 48, 50, 255))
        grad.setColorAt(1.0, QColor(44, 45, 47, 255))
        p.fillPath(path, grad)

        # Frosted studio top-left radial glow matching 14-Privacy-Shield
        sheen = QRadialGradient(w * 0.06, h * 0.04, w * 0.72)
        sheen.setColorAt(0.0, QColor(255, 255, 255, 36))
        sheen.setColorAt(0.45, QColor(255, 255, 255, 10))
        sheen.setColorAt(1.0, QColor(255, 255, 255, 0))
        p.fillPath(path, sheen)

        # Centered cyan eye + bold title + subtitle painted cleanly in the same opacity pass
        cy = h * 0.44
        ew = self._eye_pix.width() / self._eye_pix.devicePixelRatio()
        eh = self._eye_pix.height() / self._eye_pix.devicePixelRatio()
        p.drawPixmap(int(round((w - ew) / 2.0)), int(round(cy - eh - 6.0)), self._eye_pix)

        title_font = QFont("Inter", 12, QFont.Bold)
        title_font.setPixelSize(16)
        p.setFont(title_font)
        p.setPen(QColor("#FFFFFF"))
        p.drawText(QRectF(16.0, cy + 4.0, w - 32.0, 26.0), Qt.AlignCenter, self._title_text)

        sub_font = QFont("Inter", 10, QFont.Normal)
        sub_font.setPixelSize(12)
        p.setFont(sub_font)
        p.setPen(QColor("#D8DADF"))
        flags = Qt.AlignHCenter | Qt.AlignTop | (Qt.TextWordWrap if len(self._sub_text) > 48 else 0)
        p.drawText(QRectF(20.0, cy + 34.0, w - 40.0, 44.0), flags, self._sub_text)

        # Crisp two-line resize grip hint at bottom-right
        p.setPen(QPen(QColor(255, 255, 255, 130), 1.35, Qt.SolidLine, Qt.RoundCap))
        p.drawLine(int(w - 17), int(h - 9), int(w - 10), int(h - 16))
        p.drawLine(int(w - 13), int(h - 9), int(w - 10), int(h - 12))
        p.end()

    def mouseReleaseEvent(self, event) -> None:
        if event.button() == Qt.LeftButton:
            self.reveal_requested.emit()
            event.accept()
            return
        super().mouseReleaseEvent(event)


class _MasterTabButton(QPushButton):
    """ClipFloat Graphite master tab button with frosted active pill & crisp bottom cyan indicator."""

    def __init__(self, icon_name: str, tooltip: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._icon_name = icon_name
        self._active = False
        self.setObjectName("MasterTabBtn")
        self.setToolTip(tooltip)
        self.setCursor(Qt.PointingHandCursor)
        self.setFocusPolicy(Qt.NoFocus)
        self.setFixedSize(41, 35)
        self.setIconSize(QSize(21, 21))
        self.set_active(False)

    def set_active(self, active: bool) -> None:
        self._active = active
        self.setProperty("active", "true" if active else "false")
        color = "#FFFFFF" if active else "#EEEDF2"
        self.setIcon(svg_icon(self._icon_name, color=color, size=21))
        self.style().unpolish(self)
        self.style().polish(self)
        self.update()

    def paintEvent(self, event) -> None:
        super().paintEvent(event)
        if self._active:
            p = QPainter(self)
            p.setRenderHint(QPainter.Antialiasing)
            pill_w = 24.0
            pill_h = 3.0
            x = (self.width() - pill_w) / 2.0
            y = self.height() - pill_h
            p.setPen(Qt.NoPen)
            p.setBrush(QColor("#7CC8F8"))
            p.drawRoundedRect(QRectF(x, y, pill_w, pill_h), 1.5, 1.5)
            p.end()


class _FluentContainer(QFrame):
    """Liquid Graphite Glass outer shell with specular studio rim lighting and frosted depth."""

    def __init__(self, opacity: float = 0.99, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._surface_opacity = opacity

    def set_surface_opacity(self, opacity: float) -> None:
        self._surface_opacity = max(0.60, min(1.0, float(opacity)))
        self.update()

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)

        w, h = float(self.width()), float(self.height())
        # Inset by 1.75px so the subtle outward feathered border halo fades softly into the backdrop
        rect = QRectF(1.75, 1.75, w - 3.5, h - 3.5)
        path = QPainterPath()
        path.addRoundedRect(rect, 16.5, 16.5)

        alpha = int(round(self._surface_opacity * 255))
        # Deep obsidian matte graphite base (RGB 23,24,26)
        p.fillPath(path, QColor(23, 24, 26, alpha))

        p.save()
        p.setClipPath(path)

        # Signature ClipFloat Graphite full-shell top-left silver-white studio glass bloom:
        broad_bloom = QRadialGradient(0.0, 0.0, 320.0)
        broad_bloom.setColorAt(0.0, QColor(118, 119, 122, int(116 * self._surface_opacity)))
        broad_bloom.setColorAt(0.22, QColor(90, 91, 94, int(78 * self._surface_opacity)))
        broad_bloom.setColorAt(0.48, QColor(56, 57, 60, int(40 * self._surface_opacity)))
        broad_bloom.setColorAt(0.78, QColor(36, 37, 40, int(16 * self._surface_opacity)))
        broad_bloom.setColorAt(1.0, QColor(23, 24, 26, 0))
        p.fillRect(QRectF(0.0, 0.0, w, h * 0.72), broad_bloom)

        # Concentrated top-left bezel corner frost highlight
        corner_bloom = QRadialGradient(6.0, 4.0, 125.0)
        corner_bloom.setColorAt(0.0, QColor(172, 173, 176, int(84 * self._surface_opacity)))
        corner_bloom.setColorAt(0.38, QColor(112, 113, 117, int(36 * self._surface_opacity)))
        corner_bloom.setColorAt(1.0, QColor(255, 255, 255, 0))
        p.fillRect(QRectF(0.0, 0.0, w * 0.65, 145.0), corner_bloom)

        # Subtle header horizontal top gloss (y=0..52)
        hdr_h = 52.0
        hdr_gloss = QLinearGradient(0, 0, w, hdr_h)
        hdr_gloss.setColorAt(0.0, QColor(255, 255, 255, int(20 * self._surface_opacity)))
        hdr_gloss.setColorAt(0.45, QColor(255, 255, 255, int(9 * self._surface_opacity)))
        hdr_gloss.setColorAt(1.0, QColor(255, 255, 255, int(5 * self._surface_opacity)))
        p.fillRect(QRectF(0.0, 0.0, w, hdr_h), hdr_gloss)

        # Subtle footer ambient glass lift (RGB 30..34) + soft bottom-right specular bloom
        foot_h = 35.0
        foot_y = h - foot_h
        foot_grad = QLinearGradient(0, foot_y, w, h)
        foot_grad.setColorAt(0.0, QColor(30, 31, 33, alpha))
        foot_grad.setColorAt(0.65, QColor(32, 33, 36, alpha))
        foot_grad.setColorAt(1.0, QColor(38, 40, 43, alpha))
        p.fillRect(QRectF(0.0, foot_y, w, foot_h), foot_grad)

        br_sheen = QRadialGradient(w - 14.0, h - 8.0, 115.0)
        br_sheen.setColorAt(0.0, QColor(255, 255, 255, int(24 * self._surface_opacity)))
        br_sheen.setColorAt(0.55, QColor(255, 255, 255, int(8 * self._surface_opacity)))
        br_sheen.setColorAt(1.0, QColor(255, 255, 255, 0))
        p.fillRect(QRectF(w * 0.45, h - 115.0, w * 0.55, 115.0), br_sheen)

        # Exact #454646 graphite header divider between master menu & search bar
        hdr_sep_grad = QLinearGradient(0, hdr_h, w, hdr_h)
        hdr_sep_grad.setColorAt(0.0, QColor("#505151"))
        hdr_sep_grad.setColorAt(0.42, QColor("#454646"))
        hdr_sep_grad.setColorAt(1.0, QColor("#3E3F3F"))
        p.setPen(QPen(hdr_sep_grad, 1.0))
        p.drawLine(0, int(hdr_h), int(w), int(hdr_h))

        # Crisp footer top divider matching #454646 grade
        p.setPen(QPen(QColor(69, 70, 70, 200), 1.0))
        p.drawLine(0, int(foot_y), int(w), int(foot_y))

        p.restore()

        # Concentric feathered outward fade strokes around the outer glass bezel rim
        outer_halo2 = QPainterPath()
        outer_halo2.addRoundedRect(rect.adjusted(-1.5, -1.5, 1.5, 1.5), 18.0, 18.0)
        halo2_grad = QLinearGradient(0, 0, 0, h)
        halo2_grad.setColorAt(0.00, QColor(220, 222, 226, 26))
        halo2_grad.setColorAt(0.14, QColor(120, 122, 126, 10))
        halo2_grad.setColorAt(0.86, QColor(120, 122, 126, 10))
        halo2_grad.setColorAt(1.00, QColor(200, 202, 208, 24))
        p.setPen(QPen(halo2_grad, 1.0))
        p.drawPath(outer_halo2)

        outer_halo1 = QPainterPath()
        outer_halo1.addRoundedRect(rect.adjusted(-0.75, -0.75, 0.75, 0.75), 17.25, 17.25)
        halo1_grad = QLinearGradient(0, 0, 0, h)
        halo1_grad.setColorAt(0.00, QColor(226, 228, 232, 68))
        halo1_grad.setColorAt(0.12, QColor(135, 137, 142, 26))
        halo1_grad.setColorAt(0.88, QColor(135, 137, 142, 26))
        halo1_grad.setColorAt(1.00, QColor(206, 208, 212, 62))
        p.setPen(QPen(halo1_grad, 1.0))
        p.drawPath(outer_halo1)

        # Core studio-lit top & bottom metallic silver bezel rim
        p.setPen(QPen(QColor(82, 84, 88, 225), 1.15))
        p.drawPath(path)

        tb_rim = QLinearGradient(0, 0, 0, h)
        tb_rim.setColorAt(0.00, QColor(224, 225, 226, 238))
        tb_rim.setColorAt(0.06, QColor(172, 174, 178, 138))
        tb_rim.setColorAt(0.18, QColor(86, 88, 92, 0))
        tb_rim.setColorAt(0.84, QColor(86, 88, 92, 0))
        tb_rim.setColorAt(0.95, QColor(166, 168, 172, 142))
        tb_rim.setColorAt(1.00, QColor(202, 204, 208, 230))
        p.setPen(QPen(tb_rim, 1.2))
        p.drawPath(path)

        tl_rim = QRadialGradient(14.0, 14.0, 110.0)
        tl_rim.setColorAt(0.0, QColor(240, 241, 243, 195))
        tl_rim.setColorAt(0.55, QColor(200, 202, 206, 88))
        tl_rim.setColorAt(1.0, QColor(255, 255, 255, 0))
        p.setPen(QPen(tl_rim, 1.25))
        p.drawPath(path)
        p.end()


class ClipFloatPopup(QWidget):
    """Frameless cursor-following Windows 11-style clipboard & expression popup."""

    paste_item_requested = pyqtSignal(int)
    copy_item_requested = pyqtSignal(int)
    paste_text_requested = pyqtSignal(str, int)
    copy_text_requested = pyqtSignal(str, int)
    paste_expression_requested = pyqtSignal(str)
    paste_gif_image_requested = pyqtSignal(str)
    pause_toggled = pyqtSignal(bool)
    hotkey_apply_requested = pyqtSignal(str)
    dump_hotkey_apply_requested = pyqtSignal(str)
    history_cleared = pyqtSignal()
    restart_requested = pyqtSignal()
    queue_items_requested = pyqtSignal(list)
    queue_clear_requested = pyqtSignal()
    queue_paste_next_requested = pyqtSignal()
    privacy_settings_changed = pyqtSignal()
    auto_update_enabled = pyqtSignal()

    SHADOW_MARGIN = 14
    CARD_PAGE_SIZE = 30

    TAB_CLIPBOARD = 0
    TAB_EMOJI = 1
    TAB_GIF = 2
    TAB_KAOMOJI = 3
    TAB_SYMBOLS = 4

    PAGE_MAIN = 0
    PAGE_DUMP = 1
    PAGE_SETTINGS = 2
    PAGE_EDIT = 3
    PAGE_IMG_PREVIEW = 4

    SEARCH_PLACEHOLDERS = {
        0: "Search clipboard…",
        1: "Search 736 emojis (fire, cat, flag, heart)…",
        2: "Search GIFs (cat, laugh, coding, clap)…",
        3: "Search kaomojis & ASCII art (cat, sword, shrug, banner)…",
        4: "Search symbols (arrow, pi, check, euro)…",
    }

    def __init__(
        self,
        store: ClipboardStore,
        config: ClipFloatConfig,
        x11: X11Bridge,
        media: MediaLoader,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.store = store
        self.config = config
        self.x11 = x11
        self.media = media

        self.keep_open = False
        self.paused = False
        self._modal_open = False
        self._user_resizing = False
        self._size_grip = None
        self._shown_at = 0.0
        self._drag_offset: Optional[QPoint] = None

        self._active_master_tab = self.TAB_CLIPBOARD
        self._active_category = "all"
        self._visible_items: List[ClipboardItem] = []
        self._rendered_card_count = 0
        self._card_widgets: Dict[int, ClipboardCard] = {}
        self._highlighted_idx = 0
        self._selected_ids: Set[int] = set()
        self._queue_remaining = 0
        self._queue_total = 0

        load_bundled_fonts()
        self.setWindowTitle("ClipFloat")
        self.setWindowFlags(Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool)
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WA_ShowWithoutActivating, False)
        self.setStyleSheet(APP_QSS)

        self.resize(
            self.config.window_width + self.SHADOW_MARGIN * 2,
            self.config.window_height + self.SHADOW_MARGIN * 2,
        )

        self._fade_anim = QPropertyAnimation(self, b"windowOpacity", self)
        self._fade_anim.setDuration(110)
        self._fade_anim.setEasingCurve(QEasingCurve.OutCubic)

        self._toast_timer = QTimer(self)
        self._toast_timer.setSingleShot(True)
        self._toast_timer.timeout.connect(self._clear_toast)

        # Debounce timer so brief edge grazes don't flicker the Pin-on-Top privacy fade
        self._curtain_leave_timer = QTimer(self)
        self._curtain_leave_timer.setSingleShot(True)
        self._curtain_leave_timer.timeout.connect(self._on_pinned_leave_timeout)

        # Gentle 40ms debounce for clipboard search typing (instant when cleared)
        self._clip_search_timer = QTimer(self)
        self._clip_search_timer.setSingleShot(True)
        self._clip_search_timer.timeout.connect(self.refresh_list)

        self._shield_tick = 0
        self._shield_revealed_tool = ""
        self._shield_timer = QTimer(self)
        self._shield_timer.setInterval(70)
        self._shield_timer.timeout.connect(self._poll_anti_screenshot)

        self._build_ui()

    def _build_ui(self) -> None:
        outer = QVBoxLayout(self)
        outer.setContentsMargins(
            self.SHADOW_MARGIN, self.SHADOW_MARGIN, self.SHADOW_MARGIN, self.SHADOW_MARGIN
        )

        self._surface = _FluentContainer(self.config.window_opacity)
        shadow = QGraphicsDropShadowEffect(self._surface)
        shadow.setBlurRadius(26)
        shadow.setOffset(0, 8)
        shadow.setColor(QColor(0, 0, 0, 165))
        self._surface.setGraphicsEffect(shadow)
        outer.addWidget(self._surface)

        surf_lay = QVBoxLayout(self._surface)
        surf_lay.setContentsMargins(14, 7, 14, 6)
        surf_lay.setSpacing(7)

        # ── Top Liquid-Graphite Master Tab Bar + Utility Controls ─
        self._header_frame = QFrame()
        self._header_frame.setFixedHeight(38)
        self._header_frame.setCursor(Qt.OpenHandCursor)
        hdr = QHBoxLayout(self._header_frame)
        hdr.setContentsMargins(0, 0, 0, 0)
        hdr.setSpacing(3)

        grip = QLabel()
        grip.setPixmap(render_svg_pixmap("grip", "#D8D9DE", 18))
        grip.setToolTip("Drag to move")
        grip.setContentsMargins(0, 0, 4, 0)
        hdr.addWidget(grip, 0, Qt.AlignVCenter)

        self._master_btns: Dict[int, _MasterTabButton] = {}
        for tab_idx, icon_name, tip in (
            (self.TAB_CLIPBOARD, "clipboard", "Clipboard History  (Ctrl+1)"),
            (self.TAB_EMOJI, "emoji", "Emoji  (Ctrl+2)"),
            (self.TAB_GIF, "gif", "GIFs  (Ctrl+3)"),
            (self.TAB_KAOMOJI, "kaomoji", "Kaomoji & ASCII  (Ctrl+4)"),
            (self.TAB_SYMBOLS, "symbols", "Symbols  (Ctrl+5)"),
        ):
            tbtn = _MasterTabButton(icon_name, tip)
            tbtn.clicked.connect(lambda _c, idx=tab_idx: self.switch_master_tab(idx))
            self._master_btns[tab_idx] = tbtn
            hdr.addWidget(tbtn, 0, Qt.AlignVCenter)

        hdr.addStretch(1)

        # Crisp vertical glass divider separating master tabs from utility icons
        hdr_sep = QFrame()
        hdr_sep.setFixedSize(1, 21)
        hdr_sep.setStyleSheet("background-color: #4A4B4C; border: none;")
        hdr.addWidget(hdr_sep, 0, Qt.AlignVCenter)

        hdr.addStretch(1)

        self._dump_btn = _HeaderActionButton("dump", "")
        self._dump_btn.clicked.connect(lambda: self.open_dump_drawer())
        hdr.addWidget(self._dump_btn, 0, Qt.AlignVCenter)

        self._pause_btn = self._header_btn("pause", "#F0F0F4", "Pause / resume capture")
        self._pause_btn.clicked.connect(self._toggle_pause)
        hdr.addWidget(self._pause_btn, 0, Qt.AlignVCenter)

        self._keep_btn = self._header_btn("keep_top", "#F0F0F4", "Keep popup floating on top (auto-masks when unhovered)")
        self._keep_btn.clicked.connect(self._toggle_keep_open)
        hdr.addWidget(self._keep_btn, 0, Qt.AlignVCenter)

        self._settings_btn = _HeaderActionButton("settings", "Settings & History Limit (Ctrl+,)")
        self._settings_btn.clicked.connect(self.open_settings_drawer)
        hdr.addWidget(self._settings_btn, 0, Qt.AlignVCenter)

        surf_lay.addWidget(self._header_frame)

        # ── Root Stack (Page 0 = Main Tabs, Pages 1..4 = Drawers) ─
        self._stack = QStackedWidget()
        surf_lay.addWidget(self._stack, 1)

        # Page 0: Search Bar + Master Tab Stack (exact Graphite vertical rhythm: 12px -> 34px -> 12px)
        page_main = QWidget()
        main_lay = QVBoxLayout(page_main)
        main_lay.setContentsMargins(0, 12, 0, 0)
        main_lay.setSpacing(12)

        # Fluent Search Bar matching reference icon size (17px), spacing (12px) & #858484 subtle gray rim
        self._search_box = QFrame()
        self._search_box.setObjectName("SearchBox")
        sb_lay = QHBoxLayout(self._search_box)
        sb_lay.setContentsMargins(13, 0, 6, 0)
        sb_lay.setSpacing(12)
        search_ico = QLabel()
        search_ico.setPixmap(render_svg_pixmap("search", "#C8C8CC", 17))
        sb_lay.addWidget(search_ico)

        self._search = QLineEdit()
        self._search.setObjectName("SearchInput")
        self._search.setPlaceholderText(self.SEARCH_PLACEHOLDERS[0])
        pal = self._search.palette()
        pal.setColor(QPalette.PlaceholderText, QColor("#C6C7CC"))
        self._search.setPalette(pal)
        self._search.setClearButtonEnabled(True)
        self._search.textChanged.connect(self._on_search_changed)
        self._search.installEventFilter(self)
        sb_lay.addWidget(self._search, 1)
        main_lay.addWidget(self._search_box)

        # Master Tab Views Stack
        self._tab_stack = QStackedWidget()
        main_lay.addWidget(self._tab_stack, 1)

        # Tab 0: Clipboard History
        clip_tab = QWidget()
        clip_lay = QVBoxLayout(clip_tab)
        clip_lay.setContentsMargins(0, 0, 0, 0)
        clip_lay.setSpacing(11)

        filter_bar = HorizontalPillBar()
        filter_bar._lay.setSpacing(10)
        self._filter_btns: Dict[str, QPushButton] = {}
        for key, label in (
            ("all", "All"),
            ("pinned", "Pinned"),
            ("text", "Text"),
            ("images", "Images"),
            ("code", "Code"),
            ("links", "Links"),
        ):
            btn = QPushButton(label)
            btn.setObjectName("FilterPill")
            btn.setStyleSheet("padding: 2px 10px;")
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.clicked.connect(lambda _c, k=key: self._set_category(k))
            self._filter_btns[key] = btn
            filter_bar.add_widget(btn)
        clip_lay.addWidget(filter_bar)

        # Sequential Paste Queue status bar (right margin synced with clipboard cards width)
        self._queue_bar_wrap = QWidget()
        self._queue_bar_wrap_lay = QHBoxLayout(self._queue_bar_wrap)
        self._queue_bar_wrap_lay.setContentsMargins(0, 0, 4, 0)
        self._queue_bar_wrap_lay.setSpacing(0)
        self._queue_bar = QFrame()
        self._queue_bar.setObjectName("SelectionBar")
        self._queue_bar.setFixedHeight(32)
        qbl = QHBoxLayout(self._queue_bar)
        qbl.setContentsMargins(11, 3, 6, 3)
        qbl.setSpacing(6)
        self._queue_lbl = QLabel("")
        self._queue_lbl.setStyleSheet("color: #F4F4F6; font-size: 12px; font-weight: 600;")
        self._queue_lbl.setMinimumWidth(0)
        qbl.addWidget(self._queue_lbl, 1)
        q_next = QPushButton("Paste Next")
        q_next.setObjectName("WhiteChipBtn")
        q_next.setFixedHeight(23)
        q_next.setCursor(Qt.PointingHandCursor)
        q_next.setFocusPolicy(Qt.NoFocus)
        q_next.clicked.connect(self.queue_paste_next_requested.emit)
        qbl.addWidget(q_next)
        q_clr = QPushButton("Clear")
        q_clr.setObjectName("ChipBtn")
        q_clr.setFixedHeight(23)
        q_clr.setCursor(Qt.PointingHandCursor)
        q_clr.setFocusPolicy(Qt.NoFocus)
        q_clr.clicked.connect(self.queue_clear_requested.emit)
        qbl.addWidget(q_clr)
        self._queue_bar_wrap_lay.addWidget(self._queue_bar)
        self._queue_bar_wrap.setVisible(False)
        clip_lay.addWidget(self._queue_bar_wrap)

        # Multi-select batch bar (aligned cleanly with clipboard cards + Cancel button)
        self._sel_bar_wrap = QWidget()
        self._sel_bar_wrap_lay = QHBoxLayout(self._sel_bar_wrap)
        self._sel_bar_wrap_lay.setContentsMargins(0, 0, 4, 0)
        self._sel_bar_wrap_lay.setSpacing(0)
        self._sel_bar = QFrame()
        self._sel_bar.setObjectName("SelectionBar")
        self._sel_bar.setFixedHeight(32)
        sbl = QHBoxLayout(self._sel_bar)
        sbl.setContentsMargins(10, 3, 6, 3)
        sbl.setSpacing(4)
        self._sel_lbl = QLabel("0 selected")
        self._sel_lbl.setStyleSheet("color: #F4F4F6; font-size: 11px; font-weight: 600;")
        sbl.addWidget(self._sel_lbl)
        sbl.addStretch(1)
        for label, cb in (
            ("Dump", lambda: self.open_dump_drawer(force_scope="selected")),
            ("Queue", self._queue_selected),
            ("Pin", self._pin_selected),
            ("Delete", self._delete_selected),
            ("Cancel", self._clear_selection),
        ):
            b = QPushButton(label)
            b.setObjectName("ChipBtn")
            b.setFixedHeight(23)
            if label == "Delete":
                b.setProperty("danger", "true")
            elif label == "Cancel":
                b.setToolTip("Cancel selection (Esc)")
            b.setCursor(Qt.PointingHandCursor)
            b.setFocusPolicy(Qt.NoFocus)
            b.clicked.connect(cb)
            sbl.addWidget(b)
        self._sel_bar_wrap_lay.addWidget(self._sel_bar)
        self._sel_bar_wrap.setVisible(False)
        clip_lay.addWidget(self._sel_bar_wrap)

        self._scroll = QScrollArea()
        self._scroll.setWidgetResizable(True)
        self._scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setFocusPolicy(Qt.NoFocus)
        self._scroll.verticalScrollBar().valueChanged.connect(self._on_cards_scroll_changed)
        self._scroll.verticalScrollBar().rangeChanged.connect(self._sync_bar_right_margins)

        self._cards_host = QWidget()
        self._cards_host.setMinimumWidth(0)
        self._cards_lay = QVBoxLayout(self._cards_host)
        self._cards_lay.setContentsMargins(0, 2, 4, 4)
        self._cards_lay.setSpacing(7)
        self._cards_lay.addStretch(1)
        self._scroll.setWidget(self._cards_host)
        self._cards_fade = _ScrollEdgeFadeOverlay(self._scroll, top_h=18, bot_h=22)
        clip_lay.addWidget(self._scroll, 1)
        self._tab_stack.addWidget(clip_tab)

        # Tab 1: Emoji
        self._emoji_tab = EmojiTab(self.config, self.media)
        self._emoji_tab.insert_requested.connect(self._on_insert_expression)
        self._emoji_tab.hover_hint.connect(self._set_hover_footer)
        self._emoji_tab.toast_requested.connect(self.show_toast)
        self._tab_stack.addWidget(self._emoji_tab)

        # Tab 2: GIF
        self._gif_tab = GifTab(self.config, self.media)
        self._gif_tab.paste_url_requested.connect(self._on_insert_expression)
        self._gif_tab.paste_image_requested.connect(self._on_insert_gif_image)
        self._gif_tab.open_settings_requested.connect(self.open_settings_drawer)
        self._gif_tab.toast_requested.connect(self.show_toast)
        self._tab_stack.addWidget(self._gif_tab)

        # Tab 3: Kaomoji / ASCII
        self._kaomoji_tab = KaomojiTab(self.config)
        self._kaomoji_tab.insert_requested.connect(self._on_insert_expression)
        self._kaomoji_tab.hover_hint.connect(self._set_hover_footer)
        self._kaomoji_tab.toast_requested.connect(self.show_toast)
        self._tab_stack.addWidget(self._kaomoji_tab)

        # Tab 4: Symbols
        self._symbols_tab = SymbolsTab(self.config)
        self._symbols_tab.insert_requested.connect(self._on_insert_expression)
        self._symbols_tab.hover_hint.connect(self._set_hover_footer)
        self._symbols_tab.toast_requested.connect(self.show_toast)
        self._tab_stack.addWidget(self._symbols_tab)

        self._stack.addWidget(page_main)

        # Page 1: Dump All Drawer
        self._dump_drawer = DumpDrawer(self.config)
        self._dump_drawer.set_items_provider(self._resolve_dump_scope)
        self._dump_drawer.back_requested.connect(self._show_main_page)
        self._dump_drawer.paste_all_requested.connect(self._on_dump_paste_all)
        self._dump_drawer.copy_all_requested.connect(self._on_dump_copy_all)
        self._dump_drawer.queue_all_requested.connect(self._on_queue_items)
        self._dump_drawer.export_requested.connect(self._on_dump_export)
        self._dump_drawer.prefs_changed.connect(self._on_dump_prefs_changed)
        self._stack.addWidget(self._dump_drawer)

        # Page 2: Settings Drawer
        self._settings_drawer = SettingsDrawer(self.config)
        self._settings_drawer.back_requested.connect(self._show_main_page)
        self._settings_drawer.config_updated.connect(self._on_settings_updated)
        self._settings_drawer.auto_update_enabled.connect(self.auto_update_enabled.emit)
        self._settings_drawer.gif_config_updated.connect(self._gif_tab.refresh)
        self._settings_drawer.opacity_preview.connect(self._surface.set_surface_opacity)
        self._settings_drawer.hotkey_apply_requested.connect(self.hotkey_apply_requested.emit)
        self._settings_drawer.dump_hotkey_apply_requested.connect(
            self.dump_hotkey_apply_requested.emit
        )
        self._settings_drawer.clear_unpinned_requested.connect(self._on_clear_unpinned)
        self._settings_drawer.clear_all_requested.connect(self._on_clear_all)
        self._settings_drawer.restart_after_update_requested.connect(self.restart_requested.emit)
        self._settings_drawer.update_badge_changed.connect(self._settings_btn.set_badge)
        self._stack.addWidget(self._settings_drawer)

        # Page 3: Edit Drawer
        self._edit_drawer = EditDrawer()
        self._edit_drawer.back_requested.connect(self._show_main_page)
        self._edit_drawer.save_requested.connect(self._on_edit_saved)
        self._stack.addWidget(self._edit_drawer)

        # Page 4: Image Preview Drawer
        self._img_drawer = ImagePreviewDrawer()
        self._img_drawer.back_requested.connect(self._show_main_page)
        self._img_drawer.paste_requested.connect(self._on_card_paste)
        self._img_drawer.copy_requested.connect(self._on_card_copy)
        self._img_drawer.save_image_requested.connect(self._on_save_single_image)
        self._stack.addWidget(self._img_drawer)

        # ── Footer Bar (fixed-width safe: toast replaces right hint, never widens window!) ─
        footer_row = QHBoxLayout()
        footer_row.setContentsMargins(2, 5, 0, 1)
        footer_row.setSpacing(6)

        self._footer_lbl = QLabel("0 / 50")
        self._footer_lbl.setObjectName("FooterLabel")
        self._footer_lbl.setMinimumWidth(0)
        footer_row.addWidget(self._footer_lbl, 0)

        self._toast_wrap = QWidget()
        self._toast_wrap.setMinimumWidth(0)
        self._toast_wrap.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)
        tw_lay = QHBoxLayout(self._toast_wrap)
        tw_lay.setContentsMargins(0, 0, 0, 0)
        tw_lay.setSpacing(0)
        tw_lay.addStretch(1)
        self._toast_lbl = QLabel("")
        self._toast_lbl.setObjectName("ToastLabel")
        self._toast_lbl.setAlignment(Qt.AlignCenter)
        self._toast_lbl.setMinimumWidth(0)
        self._toast_lbl.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Preferred)
        tw_lay.addWidget(self._toast_lbl, 0)
        self._toast_wrap.setVisible(False)
        footer_row.addWidget(self._toast_wrap, 1)

        self._hint_lbl = QLabel("")
        self._hint_lbl.setObjectName("FooterHint")
        self._hint_lbl.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        self._hint_lbl.setMinimumWidth(0)
        self._hint_lbl.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)
        footer_row.addWidget(self._hint_lbl, 1)

        self._size_grip = _MinimalSizeGrip(self)
        self._size_grip.installEventFilter(self)
        footer_row.addWidget(self._size_grip, 0, Qt.AlignBottom | Qt.AlignRight)

        surf_lay.addLayout(footer_row)

        # Anti-Screenshot Privacy Curtain overlay (child of surface, covers content below header)
        self._privacy_curtain = _PrivacyCurtain(self._surface)
        self._privacy_curtain.reveal_requested.connect(self._reveal_privacy_curtain)

        self._sync_filter_pills()
        self._sync_master_tabs()
        self._update_hints()

    @staticmethod
    def _header_btn(icon_name: str, color: str, tooltip: str) -> QPushButton:
        btn = QPushButton()
        btn.setObjectName("HeaderIconBtn")
        btn.setIcon(svg_icon(icon_name, color=color, size=21))
        btn.setIconSize(QSize(21, 21))
        btn.setToolTip(tooltip)
        btn.setCursor(Qt.PointingHandCursor)
        btn.setFocusPolicy(Qt.NoFocus)
        return btn

    def _update_hints(self) -> None:
        dump_hk = format_hotkey_label(self.config.dump_hotkey)
        self._dump_btn.setToolTip(
            f"Dump everything at once  (Ctrl+D here · {dump_hk} anywhere)"
        )
        in_drawer = self._stack.currentIndex() != self.PAGE_MAIN
        if self._active_master_tab == self.TAB_CLIPBOARD or in_drawer:
            if self._queue_remaining > 0:
                self._hint_lbl.setText(f"Enter: Paste · {dump_hk}: Next ({self._queue_remaining})")
            else:
                self._hint_lbl.setText(f"Enter: Paste · {dump_hk}: Dump All")
        else:
            self._hint_lbl.setText("Enter: Insert · Ctrl+1–5: Tabs")

    # ── Master Tab Switching ──────────────────────────────────────

    def switch_master_tab(self, tab_idx: int) -> None:
        self._active_master_tab = tab_idx
        self._show_main_page()
        self._tab_stack.setCurrentIndex(tab_idx)
        self._search.setPlaceholderText(self.SEARCH_PLACEHOLDERS.get(tab_idx, "Search…"))
        self._search.blockSignals(True)
        self._search.clear()
        self._search.blockSignals(False)
        self._sync_master_tabs()
        self._update_hints()

        if tab_idx == self.TAB_CLIPBOARD:
            self.refresh_list()
        elif tab_idx == self.TAB_EMOJI:
            self._emoji_tab.refresh("")
            self._footer_lbl.setText("Emoji")
        elif tab_idx == self.TAB_GIF:
            self._gif_tab.refresh("")
            self._footer_lbl.setText("GIFs")
        elif tab_idx == self.TAB_KAOMOJI:
            self._kaomoji_tab.refresh("")
            self._footer_lbl.setText("Kaomoji & ASCII")
        elif tab_idx == self.TAB_SYMBOLS:
            self._symbols_tab.refresh("")
            self._footer_lbl.setText("Symbols")

        self._sync_gif_playback()
        self._search.setFocus()

    def _sync_gif_playback(self) -> None:
        gif_visible = (
            self.isVisible()
            and self._stack.currentIndex() == self.PAGE_MAIN
            and self._active_master_tab == self.TAB_GIF
        )
        self._gif_tab.set_animations_active(gif_visible)

    def _sync_master_tabs(self) -> None:
        for idx, btn in self._master_btns.items():
            btn.set_active(idx == self._active_master_tab)

    def _set_hover_footer(self, text: str) -> None:
        if self._active_master_tab != self.TAB_CLIPBOARD and text:
            self._footer_lbl.setText(text[:36])

    # ── Visibility & Cursor-Following Positioning ─────────────────

    def show_at_cursor(self, open_dump: bool = False) -> None:
        self._show_main_page()
        self._search.blockSignals(True)
        self._search.clear()
        self._search.blockSignals(False)
        self._highlighted_idx = 0

        if open_dump:
            self.refresh_list()
            self.open_dump_drawer()
        else:
            if self._active_master_tab == self.TAB_CLIPBOARD:
                self.refresh_list()
            elif self._active_master_tab == self.TAB_EMOJI:
                self._emoji_tab.refresh("")
            elif self._active_master_tab == self.TAB_GIF:
                self._gif_tab.refresh("")
            elif self._active_master_tab == self.TAB_KAOMOJI:
                self._kaomoji_tab.refresh("")
            elif self._active_master_tab == self.TAB_SYMBOLS:
                self._symbols_tab.refresh("")
        self._update_hints()

        pos = self.x11.get_pointer_pos()
        if pos is not None:
            cx, cy = pos
        else:
            qp = QCursor.pos()
            cx, cy = qp.x(), qp.y()

        screen = QApplication.screenAt(QPoint(cx, cy)) or QApplication.primaryScreen()
        avail = screen.availableGeometry()
        vis_w = self.config.window_width
        vis_h = self.config.window_height

        tx, ty = compute_popup_position(
            cursor_x=cx,
            cursor_y=cy,
            popup_w=vis_w,
            popup_h=vis_h,
            screen_x=avail.x(),
            screen_y=avail.y(),
            screen_w=avail.width(),
            screen_h=avail.height(),
        )
        win_x = tx - self.SHADOW_MARGIN
        win_y = ty - self.SHADOW_MARGIN

        self._shown_at = time.monotonic()
        self.resize(
            self.config.window_width + self.SHADOW_MARGIN * 2,
            self.config.window_height + self.SHADOW_MARGIN * 2,
        )
        self.setWindowOpacity(0.0)
        self.move(win_x, win_y)
        self.show()
        self.move(win_x, win_y)
        self.raise_()
        self.activateWindow()
        try:
            self.x11.activate_window(int(self.winId()))
        except Exception:
            pass

        self._sync_gif_playback()
        self._sync_anti_screenshot_guard(on_open=True)

        self._fade_anim.stop()
        self._fade_anim.setStartValue(0.0)
        self._fade_anim.setEndValue(1.0)
        self._fade_anim.start()

        if not open_dump:
            self._search.setFocus()

    def set_update_available(self, res: UpdateCheckResult) -> None:
        """Show/hide top-right update dot on Settings icon and sync Settings drawer status."""
        self._settings_btn.set_badge(res.ok and res.update_available)
        self._settings_drawer.apply_update_check_result(res)

    def _layout_privacy_curtain(self) -> None:
        if hasattr(self, "_privacy_curtain"):
            self._privacy_curtain.setGeometry(
                2, 52, max(0, self._surface.width() - 4), max(0, self._surface.height() - 54)
            )
            self._privacy_curtain.raise_()

    def _show_privacy_curtain(self, reason: str, animate: bool = True) -> None:
        self._layout_privacy_curtain()
        self._privacy_curtain.fade_in(reason, animate=animate)

    def _reveal_privacy_curtain(self, animate: bool = True) -> None:
        self._curtain_leave_timer.stop()
        self._privacy_curtain.fade_out(animate=animate)
        tool = self.x11.detect_active_screenshot_tool() if self.config.anti_screenshot else None
        if tool:
            self._shield_revealed_tool = tool

    def _has_open_child_popup(self) -> bool:
        return (
            self._modal_open
            or QApplication.activePopupWidget() is not None
            or QApplication.activeModalWidget() is not None
        )

    def _on_pinned_leave_timeout(self) -> None:
        if self.keep_open and self.isVisible() and not self._has_open_child_popup() and not self.underMouse():
            self._show_privacy_curtain("Hover or click to reveal clipboard content", animate=True)

    def _sync_anti_screenshot_guard(self, on_open: bool = False) -> None:
        if not self.config.anti_screenshot or not self.isVisible():
            self._shield_timer.stop()
            if hasattr(self, "_privacy_curtain"):
                self._privacy_curtain.hide()
            return
        if on_open:
            self._shield_revealed_tool = ""
            tool = self.x11.detect_active_screenshot_tool()
            if tool:
                self._show_privacy_curtain(
                    f"Screen capture tool active ({tool}) — click to reveal"
                )
            else:
                self._privacy_curtain.hide()
        if not self._shield_timer.isActive():
            self._shield_timer.start()

    def _poll_anti_screenshot(self) -> None:
        if not self.isVisible() or not self.config.anti_screenshot:
            self._shield_timer.stop()
            return
        if self.x11.is_printscreen_pressed():
            if self.keep_open:
                self._show_privacy_curtain("PrintScreen detected — click to reveal")
            else:
                self.dismiss()
            return
        self._shield_tick += 1
        if self._shield_tick % 3 == 0:
            tool = self.x11.detect_active_screenshot_tool()
            if tool and tool != self._shield_revealed_tool:
                if self.keep_open:
                    self._show_privacy_curtain(f"Screen capture tool active ({tool}) — click to reveal")
                else:
                    self.dismiss()

    def showEvent(self, event) -> None:
        self._shown_at = time.monotonic()
        super().showEvent(event)
        self._sync_gif_playback()
        self._sync_anti_screenshot_guard(on_open=True)

    def hideEvent(self, event) -> None:
        self._shield_timer.stop()
        self._curtain_leave_timer.stop()
        self._clip_search_timer.stop()
        if hasattr(self, "_privacy_curtain"):
            self._privacy_curtain.fade_out(animate=False)
        self._gif_tab.set_animations_active(False)
        self._dump_drawer.clear_buffers()
        self._edit_drawer.clear_buffers()
        self._img_drawer.clear_preview()
        super().hideEvent(event)

    def dismiss(self) -> None:
        if self.isVisible():
            self.hide()

    def show_toast(self, message: str, duration_ms: int = 2200) -> None:
        self._hint_lbl.setVisible(False)
        self._toast_lbl.setText(message)
        self._toast_wrap.setVisible(True)
        self._toast_lbl.setVisible(True)
        self._toast_timer.start(duration_ms)

    def _clear_toast(self) -> None:
        self._toast_wrap.setVisible(False)
        self._toast_lbl.setVisible(False)
        self._toast_lbl.setText("")
        self._hint_lbl.setVisible(True)

    # ── Clipboard Data Refresh & Rendering ────────────────────────

    def _sync_bar_right_margins(self, *_args) -> None:
        """Align Queue & Selection bars pixel-for-pixel with the right edge of clipboard cards."""
        sb = self._scroll.verticalScrollBar()
        right_pad = 14 if sb.maximum() > 0 else 4
        self._queue_bar_wrap_lay.setContentsMargins(0, 0, right_pad, 0)
        self._sel_bar_wrap_lay.setContentsMargins(0, 0, right_pad, 0)

    def set_queue_state(self, remaining: int, total: int) -> None:
        self._queue_remaining = max(0, int(remaining))
        self._queue_total = max(0, int(total))
        self._queue_bar_wrap.setVisible(self._queue_remaining > 0)
        self._sync_bar_right_margins()
        if self._queue_remaining > 0:
            hk = format_hotkey_label(self.config.dump_hotkey)
            self._queue_lbl.setText(f"Queue: {self._queue_remaining} left · {hk} pops next")
        self._update_hints()

    def _on_queue_items(self, texts: List[str]) -> None:
        self._show_main_page()
        self._clear_selection()
        self.queue_items_requested.emit(texts)
        if not self.keep_open:
            self.hide()

    def _queue_selected(self) -> None:
        if not self._selected_ids:
            return
        items = self.store.get_items_by_ids(list(self._selected_ids))
        text_items = [it for it in items if it.item_type != "image" and it.text_content is not None]
        ordered = (
            sorted(text_items, key=lambda x: (x.updated_at, x.id))
            if self.config.dump_order == "oldest_first"
            else sorted(text_items, key=lambda x: (x.updated_at, x.id), reverse=True)
        )
        texts = [it.text_content for it in ordered if it.text_content]
        if not texts:
            self.show_toast("No text items selected to queue")
            return
        self._on_queue_items(texts)

    def refresh_list(self) -> None:
        query = self._search.text() if self._active_master_tab == self.TAB_CLIPBOARD else ""
        self._visible_items = self.store.list_items(
            category=self._active_category, query=query, lightweight=True
        )

        # Avoid a redundant full-DB query when nothing is multi-selected!
        if self._selected_ids:
            valid_ids = {it.id for it in self.store.list_items(lightweight=True)}
            self._selected_ids &= valid_ids
        self._update_selection_bar()

        self._rendered_card_count = 0
        self._cards_host.setUpdatesEnabled(False)
        try:
            while self._cards_lay.count() > 0:
                child = self._cards_lay.takeAt(0)
                w = child.widget()
                if w is not None:
                    if isinstance(w, ClipboardCard):
                        w.cleanup()
                    w.setParent(None)
                    w.deleteLater()
            self._card_widgets.clear()

            if not self._visible_items:
                empty = QLabel(
                    "No matches found" if query.strip() else "Clipboard is empty — copy anything to start!"
                )
                empty.setAlignment(Qt.AlignCenter)
                empty.setStyleSheet("color: #D8DADF; font-size: 13px; padding: 48px 16px;")
                empty.setWordWrap(True)
                self._cards_lay.addWidget(empty)
                self._cards_lay.addStretch(1)
                self._highlighted_idx = 0
            else:
                self._highlighted_idx = max(0, min(self._highlighted_idx, len(self._visible_items) - 1))
                self._cards_lay.addStretch(1)
                self._append_card_batch(max(self.CARD_PAGE_SIZE, self._highlighted_idx + 1))
        finally:
            self._cards_host.setUpdatesEnabled(True)

        if self._active_master_tab == self.TAB_CLIPBOARD:
            self._update_footer()

    def _append_card_batch(self, count: int) -> int:
        start = self._rendered_card_count
        end = min(len(self._visible_items), start + count)
        if start >= end:
            return 0
        query = self._search.text() if self._active_master_tab == self.TAB_CLIPBOARD else ""
        sel_mode = len(self._selected_ids) > 0
        show_numbers = not query.strip()

        self._cards_host.setUpdatesEnabled(False)
        try:
            insert_pos = max(0, self._cards_lay.count() - 1)  # before trailing stretch
            for idx in range(start, end):
                item = self._visible_items[idx]
                quick_num = (idx + 1) if (show_numbers and idx < 9) else None
                card = ClipboardCard(
                    item=item,
                    blob_path=self.store.resolve_blob_path(item),
                    quick_index=quick_num,
                    highlighted=(idx == self._highlighted_idx),
                    multi_selected=(item.id in self._selected_ids),
                    selection_mode=sel_mode,
                )
                card.paste_requested.connect(self._on_card_paste)
                card.copy_requested.connect(self._on_card_copy)
                card.pin_requested.connect(self._on_card_pin)
                card.edit_requested.connect(self._on_card_edit)
                card.label_requested.connect(self._on_card_label)
                card.transform_paste_requested.connect(self._on_card_transform_paste)
                card.preview_requested.connect(self._on_card_preview)
                card.delete_requested.connect(self._on_card_delete)
                card.select_toggled.connect(self._on_card_select_toggled)
                card.hover_entered.connect(self._on_card_hovered)

                self._card_widgets[item.id] = card
                self._cards_lay.insertWidget(insert_pos, card)
                insert_pos += 1
            self._rendered_card_count = end
        finally:
            self._cards_host.setUpdatesEnabled(True)
        return end - start

    def _on_cards_scroll_changed(self, value: int) -> None:
        sb = self._scroll.verticalScrollBar()
        if sb.maximum() > 0 and value >= sb.maximum() - 160:
            self._append_card_batch(self.CARD_PAGE_SIZE)

    def _update_footer(self) -> None:
        total, unpinned, pinned = self.store.counts()
        limit_str = "∞" if self.config.max_history == 0 else str(self.config.max_history)
        pin_lim = "∞" if self.config.max_pinned == 0 else str(self.config.max_pinned)
        if self.config.protect_pinned:
            txt = f"{unpinned} / {limit_str}" + (f" · {pinned}/{pin_lim} pinned" if pinned else "")
        else:
            txt = f"{total} / {limit_str} items"
        if self.paused:
            txt = "Paused · " + txt
        self._footer_lbl.setText(txt)

    def _sync_filter_pills(self) -> None:
        for k, btn in self._filter_btns.items():
            btn.setProperty("active", "true" if k == self._active_category else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)

    def _set_category(self, cat: str) -> None:
        self._active_category = cat
        self._highlighted_idx = 0
        self._sync_filter_pills()
        self.refresh_list()

    def _on_search_changed(self, text: str) -> None:
        if self._active_master_tab == self.TAB_CLIPBOARD:
            self._highlighted_idx = 0
            if not text.strip():
                self._clip_search_timer.stop()
                self.refresh_list()
            else:
                self._clip_search_timer.start(40)
        elif self._active_master_tab == self.TAB_EMOJI:
            self._emoji_tab.set_query(text)
        elif self._active_master_tab == self.TAB_GIF:
            self._gif_tab.set_query(text)
        elif self._active_master_tab == self.TAB_KAOMOJI:
            self._kaomoji_tab.set_query(text)
        elif self._active_master_tab == self.TAB_SYMBOLS:
            self._symbols_tab.set_query(text)

    # ── Expression Insertion (Emoji / GIF / Kaomoji / Symbols) ────

    def _on_insert_expression(self, text: str) -> None:
        if not self.keep_open:
            self.hide()
        self.paste_expression_requested.emit(text)

    def _on_insert_gif_image(self, local_path: str) -> None:
        if not self.keep_open:
            self.hide()
        self.paste_gif_image_requested.emit(local_path)

    # ── Highlight & Selection Helpers ─────────────────────────────

    def _set_highlight_index(self, new_idx: int, scroll_to: bool = True) -> None:
        if not self._visible_items:
            return
        new_idx = max(0, min(new_idx, len(self._visible_items) - 1))
        if new_idx == self._highlighted_idx:
            return
        old_item = self._visible_items[self._highlighted_idx]
        if old_item.id in self._card_widgets:
            self._card_widgets[old_item.id].set_highlighted(False)

        self._highlighted_idx = new_idx
        if new_idx >= self._rendered_card_count:
            self._append_card_batch(max(self.CARD_PAGE_SIZE, new_idx - self._rendered_card_count + 5))
        cur_item = self._visible_items[self._highlighted_idx]
        card = self._card_widgets.get(cur_item.id)
        if card:
            card.set_highlighted(True)
            if scroll_to:
                self._scroll.ensureWidgetVisible(card, 0, 20)

    def _current_highlighted_item(self) -> Optional[ClipboardItem]:
        if 0 <= self._highlighted_idx < len(self._visible_items):
            return self._visible_items[self._highlighted_idx]
        return None

    def _on_card_hovered(self, item_id: int) -> None:
        for idx, it in enumerate(self._visible_items):
            if it.id == item_id:
                self._set_highlight_index(idx, scroll_to=False)
                break

    def _on_card_select_toggled(self, item_id: int) -> None:
        if item_id in self._selected_ids:
            self._selected_ids.remove(item_id)
        else:
            self._selected_ids.add(item_id)
        self._update_selection_bar()
        sel_mode = len(self._selected_ids) > 0
        for cid, card in self._card_widgets.items():
            card.set_multi_selected(cid in self._selected_ids, sel_mode)

    def _update_selection_bar(self) -> None:
        cnt = len(self._selected_ids)
        self._sel_bar_wrap.setVisible(cnt > 0)
        self._sync_bar_right_margins()
        self._sel_lbl.setText(f"{cnt} selected")

    def _clear_selection(self) -> None:
        self._selected_ids.clear()
        self._update_selection_bar()
        for card in self._card_widgets.values():
            card.set_multi_selected(False, False)

    def _pin_selected(self) -> None:
        if not self._selected_ids:
            return
        changed, skipped = self.store.set_pinned(
            self._selected_ids, True, max_pinned=self.config.max_pinned
        )
        self._selected_ids.clear()
        self.refresh_list()
        if skipped > 0:
            self.show_toast(
                f"Pinned {changed} ({skipped} skipped — {self.config.max_pinned} pin limit)"
            )
        else:
            self.show_toast(f"Pinned {changed} item(s)")

    def _delete_selected(self) -> None:
        if not self._selected_ids:
            return
        cnt = self.store.delete_items(self._selected_ids)
        self._selected_ids.clear()
        self.refresh_list()
        self.show_toast(f"Deleted {cnt} item(s)")

    # ── Card Actions ──────────────────────────────────────────────

    def _on_card_paste(self, item_id: int) -> None:
        self._show_main_page()
        if not self.keep_open:
            self.hide()
        self.paste_item_requested.emit(item_id)

    def _on_card_copy(self, item_id: int) -> None:
        self.copy_item_requested.emit(item_id)
        self.show_toast("Copied to clipboard")

    def _on_card_pin(self, item_id: int) -> None:
        updated, hit_limit = self.store.try_toggle_pin(
            item_id, max_pinned=self.config.max_pinned
        )
        if hit_limit:
            self.show_toast(
                f"Pin limit reached ({self.config.max_pinned} max — raise in Settings)",
                2800,
            )
            return
        if updated:
            self.store.enforce_limits(self.config)
            self.refresh_list()
            self.show_toast("Pinned" if updated.pinned else "Unpinned")

    def _on_card_delete(self, item_id: int) -> None:
        self.store.delete_item(item_id)
        self._selected_ids.discard(item_id)
        self.refresh_list()
        self.show_toast("Removed")

    def _on_card_edit(self, item_id: int) -> None:
        item = self.store.get_item(item_id)
        if not item:
            return
        self._active_master_tab = self.TAB_CLIPBOARD
        self._dump_btn.set_drawer_active(False)
        self._settings_btn.set_drawer_active(False)
        self._sync_master_tabs()
        self._edit_drawer.load_item(item)
        self._stack.setCurrentIndex(self.PAGE_EDIT)
        self._update_footer()
        self._update_hints()

    def _on_card_label(self, item_id: int) -> None:
        item = self.store.get_item(item_id)
        if not item:
            return
        self._modal_open = True
        try:
            text, ok = QInputDialog.getText(
                self,
                "Set Alias / Label",
                "Short searchable label (leave blank to clear):",
                QLineEdit.Normal,
                item.label,
            )
        finally:
            self._modal_open = False
            self.activateWindow()
        if not ok:
            return
        updated = self.store.set_label(item_id, text)
        self.refresh_list()
        if updated and updated.label:
            self.show_toast(f"Labeled: {updated.label}")
        else:
            self.show_toast("Label cleared")

    def _on_card_transform_paste(self, item_id: int, mode: str) -> None:
        item = self.store.get_item(item_id)
        if not item or item.text_content is None:
            return
        transformed, msg = transform_text(item.text_content, mode)
        if transformed is None:
            self.show_toast(msg, 2800)
            return
        self._show_main_page()
        if not self.keep_open:
            self.hide()
        self.paste_text_requested.emit(transformed, 1)

    def _on_card_preview(self, item_id: int) -> None:
        item = self.store.get_item(item_id)
        if not item:
            return
        self._active_master_tab = self.TAB_CLIPBOARD
        self._dump_btn.set_drawer_active(False)
        self._settings_btn.set_drawer_active(False)
        self._sync_master_tabs()
        self._img_drawer.load_item(item, self.store.resolve_blob_path(item))
        self._stack.setCurrentIndex(self.PAGE_IMG_PREVIEW)
        self._update_footer()
        self._update_hints()

    def _on_edit_saved(self, item_id: int, new_text: str, paste_after: bool) -> None:
        if not new_text.strip():
            self.show_toast("Snippet cannot be empty")
            return
        max_b = int(self.config.max_item_size_mb * 1024 * 1024)
        updated = self.store.update_text(item_id, new_text, max_bytes=max_b)
        if updated is None:
            self.show_toast(f"Too large (max {self.config.max_item_size_mb:g} MB)")
            return
        self._show_main_page()
        self.refresh_list()
        if paste_after:
            self._on_card_paste(item_id)
        else:
            self.show_toast("Snippet saved")

    # ── Drawers & Header Toggles ──────────────────────────────────

    def _show_main_page(self) -> None:
        prev = self._stack.currentIndex()
        self._stack.setCurrentIndex(self.PAGE_MAIN)
        if prev == self.PAGE_DUMP:
            self._dump_drawer.clear_buffers()
        elif prev == self.PAGE_EDIT:
            self._edit_drawer.clear_buffers()
        elif prev == self.PAGE_IMG_PREVIEW:
            self._img_drawer.clear_preview()
        self._dump_btn.set_drawer_active(False)
        self._settings_btn.set_drawer_active(False)
        self._sync_master_tabs()
        self._update_hints()
        if self._active_master_tab == self.TAB_CLIPBOARD:
            self._update_footer()
        else:
            labels = {
                self.TAB_EMOJI: "Emoji",
                self.TAB_GIF: "GIFs",
                self.TAB_KAOMOJI: "Kaomoji & ASCII",
                self.TAB_SYMBOLS: "Symbols",
            }
            self._footer_lbl.setText(labels.get(self._active_master_tab, ""))
        self._sync_gif_playback()
        self._search.setFocus()

    def open_dump_drawer(self, force_scope: Optional[str] = None) -> None:
        if self._stack.currentIndex() == self.PAGE_DUMP and not force_scope:
            self._show_main_page()
            return
        self._dump_drawer.refresh(len(self._selected_ids), force_scope=force_scope)
        self._stack.setCurrentIndex(self.PAGE_DUMP)
        for btn in self._master_btns.values():
            btn.set_active(False)
        self._dump_btn.set_drawer_active(True)
        self._settings_btn.set_drawer_active(False)
        self._update_footer()
        self._update_hints()
        self._sync_gif_playback()

    def open_settings_drawer(self) -> None:
        if self._stack.currentIndex() == self.PAGE_SETTINGS:
            self._show_main_page()
            return
        _, unpinned, pinned = self.store.counts()
        self._settings_drawer.refresh(unpinned, pinned, self.store.image_cache_bytes())
        self._stack.setCurrentIndex(self.PAGE_SETTINGS)
        for btn in self._master_btns.values():
            btn.set_active(False)
        self._settings_btn.set_drawer_active(True)
        self._dump_btn.set_drawer_active(False)
        self._update_footer()
        self._update_hints()
        self._sync_gif_playback()

    def _toggle_pause(self) -> None:
        self.paused = not self.paused
        self._pause_btn.setIcon(
            svg_icon("play" if self.paused else "pause", PIN_GOLD if self.paused else "#F0F0F4", 20)
        )
        self._pause_btn.setProperty("paused", "true" if self.paused else "false")
        self._pause_btn.style().unpolish(self._pause_btn)
        self._pause_btn.style().polish(self._pause_btn)
        self.pause_toggled.emit(self.paused)
        if self._active_master_tab == self.TAB_CLIPBOARD:
            self._update_footer()
        self.show_toast("Capture paused" if self.paused else "Capture resumed")

    def _toggle_keep_open(self) -> None:
        self.keep_open = not self.keep_open
        self._keep_btn.setIcon(svg_icon("keep_top", "#8AD8FF" if self.keep_open else "#F0F0F4", 21))
        self._keep_btn.setProperty("keepActive", "true" if self.keep_open else "false")
        self._keep_btn.style().unpolish(self._keep_btn)
        self._keep_btn.style().polish(self._keep_btn)
        if not self.keep_open:
            self._curtain_leave_timer.stop()
            if hasattr(self, "_privacy_curtain") and self._privacy_curtain.isVisible():
                if not (self.config.anti_screenshot and self.x11.detect_active_screenshot_tool()):
                    self._privacy_curtain.fade_out(animate=True)
        self.raise_()
        self.show_toast(
            "Pinned on top · Hover to peek" if self.keep_open else "Auto-dismiss enabled"
        )

    # ── Dump All Logic ────────────────────────────────────────────

    def _resolve_dump_scope(self, scope: str) -> List[ClipboardItem]:
        if scope == "selected":
            return self.store.get_items_by_ids(list(self._selected_ids))
        if scope == "pinned":
            return self.store.list_items(category="pinned", lightweight=False)
        if scope == "filtered":
            q = self._search.text() if self._active_master_tab == self.TAB_CLIPBOARD else ""
            return self.store.list_items(category=self._active_category, query=q, lightweight=False)
        return self.store.list_items(category="all", lightweight=False)

    def quick_dump_now(self) -> None:
        scope = "selected" if self._selected_ids else self.config.dump_scope
        items = self._resolve_dump_scope(scope)
        joined, count = format_dump_text(
            items, separator=self.config.dump_separator, order=self.config.dump_order
        )
        if count == 0:
            self.show_toast("Nothing to dump")
            return
        self._on_dump_paste_all(joined, count)

    def _on_dump_paste_all(self, text: str, count: int) -> None:
        self._show_main_page()
        if not self.keep_open:
            self.hide()
        self.paste_text_requested.emit(text, count)

    def _on_dump_copy_all(self, text: str, count: int) -> None:
        self.copy_text_requested.emit(text, count)
        self.show_toast(f"Copied {count} items combined")

    def _on_dump_prefs_changed(self, scope: str, sep: str, order: str) -> None:
        self.config.dump_scope = scope
        self.config.dump_separator = sep
        self.config.dump_order = order
        self.config.save()

    def _on_dump_export(self, scope: str, sep: str, order: str) -> None:
        items = self._resolve_dump_scope(scope)
        if not items:
            self.show_toast("Nothing to export")
            return
        self._modal_open = True
        try:
            default_name = str(Path.home() / f"clipfloat_dump_{int(time.time())}.txt")
            file_path, _ = QFileDialog.getSaveFileName(
                self,
                "Export Clipboard History",
                default_name,
                "Plain Text (*.txt);;Markdown (*.md);;JSON (*.json)",
            )
        finally:
            self._modal_open = False
            self.activateWindow()
        if not file_path:
            return
        text_cnt, img_cnt = self.store.export_items(
            items, Path(file_path), separator=sep, order=order
        )
        msg = f"Exported {text_cnt} text" + (f" + {img_cnt} img" if img_cnt else "")
        self.show_toast(msg, 3000)

    def _on_save_single_image(self, item_id: int) -> None:
        item = self.store.get_item(item_id)
        if not item:
            return
        src = self.store.resolve_blob_path(item)
        if not src or not src.is_file():
            self.show_toast("Image file missing")
            return
        self._modal_open = True
        try:
            default_name = str(Path.home() / f"clipfloat_image_{item.id}.png")
            dest, _ = QFileDialog.getSaveFileName(
                self, "Save Clipboard Image", default_name, "PNG Image (*.png)"
            )
        finally:
            self._modal_open = False
            self.activateWindow()
        if dest:
            shutil.copy2(src, dest)
            self.show_toast("Image saved")

    # ── Settings Callbacks ────────────────────────────────────────

    def _on_settings_updated(self) -> None:
        self.store.enforce_limits(self.config)
        self.media.set_gif_cache_limit_mb(self.config.max_gif_cache_mb)
        self.refresh_list()
        self._update_hints()
        self._sync_anti_screenshot_guard(on_open=False)
        self.privacy_settings_changed.emit()
        _, unpinned, pinned = self.store.counts()
        self._settings_drawer.refresh(unpinned, pinned, self.store.image_cache_bytes())
        lim = "∞" if self.config.max_history == 0 else str(self.config.max_history)
        plim = "∞" if self.config.max_pinned == 0 else str(self.config.max_pinned)
        self.show_toast(f"Saved (history: {lim} · pins: {plim})")

    def _on_clear_unpinned(self) -> None:
        removed = self.store.clear_unpinned()
        self.history_cleared.emit()
        self.refresh_list()
        _, unpinned, pinned = self.store.counts()
        self._settings_drawer.refresh(unpinned, pinned, self.store.image_cache_bytes())
        self.show_toast(f"Cleared {removed} unpinned")

    def _on_clear_all(self) -> None:
        removed = self.store.clear_all()
        self._selected_ids.clear()
        self.history_cleared.emit()
        self.refresh_list()
        _, unpinned, pinned = self.store.counts()
        self._settings_drawer.refresh(unpinned, pinned, self.store.image_cache_bytes())
        self.show_toast(f"Cleared all ({removed})")

    # ── Keyboard, Drag, & Focus Handling ──────────────────────────

    def eventFilter(self, obj, event) -> bool:
        if self._size_grip is not None and obj is self._size_grip:
            if event.type() == QEvent.MouseButtonPress:
                self._user_resizing = True
            elif event.type() == QEvent.MouseButtonRelease:
                self._user_resizing = False
                self.config.save()
            return False
        if obj is self._search:
            if event.type() == QEvent.FocusIn:
                self._search_box.setProperty("focused", "true")
                self._search_box.style().unpolish(self._search_box)
                self._search_box.style().polish(self._search_box)
            elif event.type() == QEvent.FocusOut:
                self._search_box.setProperty("focused", "false")
                self._search_box.style().unpolish(self._search_box)
                self._search_box.style().polish(self._search_box)
            elif event.type() == QEvent.KeyPress:
                if self._handle_main_keypress(event):
                    return True
        return super().eventFilter(obj, event)

    def keyPressEvent(self, event: QKeyEvent) -> None:
        if self._handle_main_keypress(event):
            return
        super().keyPressEvent(event)

    def _handle_main_keypress(self, event: QKeyEvent) -> bool:
        key = event.key()
        mods = event.modifiers()

        if key == Qt.Key_Escape:
            if self._stack.currentIndex() != self.PAGE_MAIN:
                self._show_main_page()
            elif self._search.text():
                self._search.clear()
            elif self._selected_ids:
                self._clear_selection()
            else:
                self.dismiss()
            return True

        # Switch master tabs with Ctrl+1..5
        if (mods & Qt.ControlModifier) and Qt.Key_1 <= key <= Qt.Key_5:
            self.switch_master_tab(key - Qt.Key_1)
            return True

        if (mods & Qt.ControlModifier) and key == Qt.Key_Comma:
            self.open_settings_drawer()
            return True

        if self._stack.currentIndex() == self.PAGE_DUMP:
            if key in (Qt.Key_Return, Qt.Key_Enter) and (mods & Qt.ControlModifier):
                self._dump_drawer.trigger_paste_all()
                return True
            return False

        if self._stack.currentIndex() != self.PAGE_MAIN:
            return False

        if (mods & Qt.ControlModifier) and (mods & Qt.ShiftModifier) and key == Qt.Key_D:
            self.quick_dump_now()
            return True

        if (mods & Qt.ControlModifier) and key == Qt.Key_D:
            self.open_dump_drawer()
            return True

        # Keyboard-first navigation & Enter-to-insert for Emoji / GIF / Kaomoji / Symbols tabs
        if self._active_master_tab != self.TAB_CLIPBOARD:
            tab_map = {
                self.TAB_EMOJI: self._emoji_tab,
                self.TAB_GIF: self._gif_tab,
                self.TAB_KAOMOJI: self._kaomoji_tab,
                self.TAB_SYMBOLS: self._symbols_tab,
            }
            active_tab = tab_map.get(self._active_master_tab)
            if active_tab is None:
                return False
            if key in (Qt.Key_Return, Qt.Key_Enter):
                return active_tab.activate_current()
            if key == Qt.Key_Down:
                return active_tab.move_selection(0, 1)
            if key == Qt.Key_Up:
                return active_tab.move_selection(0, -1)
            if key == Qt.Key_Right and not self._search.text():
                return active_tab.move_selection(1, 0)
            if key == Qt.Key_Left and not self._search.text():
                return active_tab.move_selection(-1, 0)
            return False

        if (mods & Qt.ControlModifier) and key == Qt.Key_P:
            cur = self._current_highlighted_item()
            if cur:
                self._on_card_pin(cur.id)
            return True

        if key == Qt.Key_Down:
            self._set_highlight_index(self._highlighted_idx + 1)
            return True

        if key == Qt.Key_Up:
            self._set_highlight_index(self._highlighted_idx - 1)
            return True

        if key in (Qt.Key_Return, Qt.Key_Enter):
            cur = self._current_highlighted_item()
            if cur:
                if mods & Qt.ShiftModifier:
                    self._on_card_copy(cur.id)
                else:
                    self._on_card_paste(cur.id)
            return True

        if key == Qt.Key_Delete and (not self._search.hasFocus() or not self._search.text()):
            cur = self._current_highlighted_item()
            if cur:
                self._on_card_delete(cur.id)
            return True

        if key == Qt.Key_Space and (
            (mods & Qt.ControlModifier) or (not self._search.hasFocus())
        ):
            cur = self._current_highlighted_item()
            if cur:
                self._on_card_select_toggled(cur.id)
            return True

        if Qt.Key_1 <= key <= Qt.Key_9 and mods == Qt.NoModifier and not self._search.text():
            idx = key - Qt.Key_1
            if idx < len(self._visible_items):
                self._on_card_paste(self._visible_items[idx].id)
            return True

        return False

    def mousePressEvent(self, event) -> None:
        if event.button() == Qt.LeftButton and event.pos().y() <= self.SHADOW_MARGIN + 46:
            self._drag_offset = event.globalPos() - self.frameGeometry().topLeft()
            self._header_frame.setCursor(Qt.ClosedHandCursor)
            event.accept()
            return
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event) -> None:
        if self._drag_offset is not None and (event.buttons() & Qt.LeftButton):
            self.move(event.globalPos() - self._drag_offset)
            event.accept()
            return
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:
        if self._drag_offset is not None:
            self._drag_offset = None
            self._header_frame.setCursor(Qt.OpenHandCursor)
            event.accept()
            return
        super().mouseReleaseEvent(event)

    def resizeEvent(self, event) -> None:
        super().resizeEvent(event)
        self._layout_privacy_curtain()
        if not self._user_resizing:
            return
        w = self.width() - self.SHADOW_MARGIN * 2
        h = self.height() - self.SHADOW_MARGIN * 2
        if w >= 320 and h >= 400:
            self.config.window_width = w
            self.config.window_height = h

    def enterEvent(self, event) -> None:
        self._curtain_leave_timer.stop()
        if hasattr(self, "_privacy_curtain") and self._privacy_curtain.isVisible():
            blocked_by_tool = self.config.anti_screenshot and bool(
                self.x11.detect_active_screenshot_tool()
            )
            if not blocked_by_tool:
                self._privacy_curtain.fade_out(animate=True)
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:
        if self.keep_open and self.isVisible() and not self._has_open_child_popup():
            self._curtain_leave_timer.start(150)
        super().leaveEvent(event)

    def changeEvent(self, event) -> None:
        if event.type() == QEvent.ActivationChange:
            if not self.isActiveWindow() and self.isVisible() and not self._has_open_child_popup():
                # When Keep-on-Top is enabled, NEVER close the popup; smoothly cover if unhovered!
                if self.keep_open:
                    if not self.underMouse():
                        self._show_privacy_curtain(
                            "Hover or click to reveal clipboard content", animate=True
                        )
                elif self.config.anti_screenshot and (time.monotonic() - self._shown_at) > 0.12:
                    self.dismiss()
                elif (time.monotonic() - self._shown_at) > 0.22:
                    self.dismiss()
        super().changeEvent(event)
