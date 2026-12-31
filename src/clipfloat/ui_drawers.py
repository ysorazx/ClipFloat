"""Inline Fluent drawers inside ClipFloat: Dump All, Settings, Edit, and Image Preview."""

from __future__ import annotations

import re
import threading
from pathlib import Path
from typing import Callable, List, Optional

from PyQt5.QtCore import QEvent, QPointF, QRectF, QSize, Qt, QTimer, QUrl, pyqtSignal
from PyQt5.QtGui import (
    QColor,
    QDesktopServices,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
    QSyntaxHighlighter,
    QTextCharFormat,
)
from PyQt5.QtWidgets import (
    QComboBox,
    QDoubleSpinBox,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPlainTextEdit,
    QPushButton,
    QScrollArea,
    QSlider,
    QSpinBox,
    QVBoxLayout,
    QWidget,
)

from . import __repo__, __version__
from .classifier import format_dump_text, format_size
from .config import (
    ClipFloatConfig,
    decode_escape_separator,
    encode_escape_separator,
    format_hotkey_label,
)
from .hotkey_manager import AVAILABLE_DUMP_HOTKEYS, AVAILABLE_HOTKEYS
from .icons import svg_icon
from .storage import ClipboardItem
from .styles import ACCENT_TEXT, ToggleSwitch
from .updater import UpdateCheckResult, apply_https_update, check_for_updates, read_local_version_info


def _paint_spin_chevrons(widget: QWidget) -> None:
    """Paint crisp antialiased Graphite ^ / v chevrons on the right edge of spinboxes."""
    p = QPainter(widget)
    p.setRenderHint(QPainter.Antialiasing)
    alpha = 210 if widget.isEnabled() else 90
    pen = QPen(QColor(235, 236, 240, alpha), 1.4, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin)
    p.setPen(pen)
    cx = float(widget.width() - 12)
    cy = float(widget.height()) / 2.0
    # Up chevron ^
    p.drawLine(QPointF(cx - 3.0, cy - 2.2), QPointF(cx, cy - 5.2))
    p.drawLine(QPointF(cx, cy - 5.2), QPointF(cx + 3.0, cy - 2.2))
    # Down chevron v
    p.drawLine(QPointF(cx - 3.0, cy + 2.2), QPointF(cx, cy + 5.2))
    p.drawLine(QPointF(cx, cy + 5.2), QPointF(cx + 3.0, cy + 2.2))
    p.end()


def _paint_combo_chevron(widget: QWidget) -> None:
    """Paint crisp antialiased Graphite downward chevron on the right edge of comboboxes."""
    p = QPainter(widget)
    p.setRenderHint(QPainter.Antialiasing)
    alpha = 215 if widget.isEnabled() else 90
    pen = QPen(QColor(235, 236, 240, alpha), 1.55, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin)
    p.setPen(pen)
    cx = float(widget.width() - 14)
    cy = float(widget.height()) / 2.0
    p.drawLine(QPointF(cx - 4.0, cy - 2.0), QPointF(cx, cy + 2.2))
    p.drawLine(QPointF(cx, cy + 2.2), QPointF(cx + 4.0, cy - 2.0))
    p.end()


class _ScrollSafeSlider(QSlider):
    """QSlider that ignores mouse-wheel events so scrolling Settings never shifts sliders."""

    def __init__(self, *args, **kwargs) -> None:
        super().__init__(*args, **kwargs)
        self.setFocusPolicy(Qt.StrongFocus)

    def wheelEvent(self, event) -> None:
        event.ignore()


class _ScrollSafeSpinBox(QSpinBox):
    """QSpinBox that ignores mouse-wheel events and paints sleek Graphite chevrons."""

    def __init__(self, *args, **kwargs) -> None:
        super().__init__(*args, **kwargs)
        self.setFocusPolicy(Qt.StrongFocus)

    def wheelEvent(self, event) -> None:
        event.ignore()

    def paintEvent(self, event) -> None:
        super().paintEvent(event)
        _paint_spin_chevrons(self)


class _ScrollSafeDoubleSpinBox(QDoubleSpinBox):
    """QDoubleSpinBox that ignores mouse-wheel events and paints sleek Graphite chevrons."""

    def __init__(self, *args, **kwargs) -> None:
        super().__init__(*args, **kwargs)
        self.setFocusPolicy(Qt.StrongFocus)

    def wheelEvent(self, event) -> None:
        event.ignore()

    def paintEvent(self, event) -> None:
        super().paintEvent(event)
        _paint_spin_chevrons(self)


class _ScrollSafeComboBox(QComboBox):
    """QComboBox that ignores mouse-wheel events when closed and paints a sleek chevron."""

    def __init__(self, *args, **kwargs) -> None:
        super().__init__(*args, **kwargs)
        self.setFocusPolicy(Qt.StrongFocus)

    def wheelEvent(self, event) -> None:
        event.ignore()

    def paintEvent(self, event) -> None:
        super().paintEvent(event)
        _paint_combo_chevron(self)


class _PreviewScrollFade(QWidget):
    """Subtle top & bottom scroll-edge fade overlay inside DumpPreview."""

    def __init__(self, editor: QPlainTextEdit) -> None:
        vp = editor.viewport()
        super().__init__(vp)
        self._editor = editor
        self.setAttribute(Qt.WA_TransparentForMouseEvents, True)
        self.setAttribute(Qt.WA_NoSystemBackground, True)
        self.setAttribute(Qt.WA_TranslucentBackground, True)
        self.setGeometry(vp.rect())
        vp.installEventFilter(self)
        sb = editor.verticalScrollBar()
        sb.valueChanged.connect(self.update)
        sb.rangeChanged.connect(self.update)
        self.raise_()
        self.show()

    def eventFilter(self, obj, event) -> bool:
        if obj is self._editor.viewport() and event.type() == QEvent.Resize:
            self.setGeometry(obj.rect())
            self.raise_()
        return False

    def paintEvent(self, _event) -> None:
        sb = self._editor.verticalScrollBar()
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
            fh = min(16.0, h * 0.25)
            g = QLinearGradient(0, 0, 0, fh)
            g.setColorAt(0.0, QColor(29, 30, 32, 225))
            g.setColorAt(1.0, QColor(29, 30, 32, 0))
            p.fillRect(QRectF(0.0, 0.0, w, fh), g)
        if val < mx:
            fh = min(18.0, h * 0.25)
            g = QLinearGradient(0, h - fh, 0, h)
            g.setColorAt(0.0, QColor(29, 30, 32, 0))
            g.setColorAt(1.0, QColor(29, 30, 32, 230))
            p.fillRect(QRectF(0.0, h - fh, w, fh), g)
        p.end()


def _drawer_header(title: str, on_back: Callable[[], None]) -> QHBoxLayout:
    row = QHBoxLayout()
    row.setContentsMargins(0, 0, 0, 2)
    row.setSpacing(10)
    back = QPushButton("Back")
    back.setObjectName("SecondaryBtn")
    back.setIcon(svg_icon("back", "#F2F2F5", 13))
    back.setIconSize(QSize(13, 13))
    back.setCursor(Qt.PointingHandCursor)
    back.setFixedHeight(28)
    back.setStyleSheet("padding: 3px 10px; border-radius: 8px; font-size: 12px; font-weight: 500;")
    back.clicked.connect(on_back)
    row.addWidget(back)

    lbl = QLabel(title)
    lbl.setStyleSheet("font-size: 15px; font-weight: 700; color: #F5F5F7;")
    row.addWidget(lbl)
    row.addStretch(1)
    return row


class DumpDrawer(QFrame):
    """Inline 'Dump Everything at Once' drawer with live preview & flexible options."""

    back_requested = pyqtSignal()
    paste_all_requested = pyqtSignal(str, int)
    copy_all_requested = pyqtSignal(str, int)
    queue_all_requested = pyqtSignal(list)
    export_requested = pyqtSignal(str, str, str)
    prefs_changed = pyqtSignal(str, str, str)

    SEP_PRESETS = [
        ("Newline", "\n"),
        ("Blank Line", "\n\n"),
        ("Space", " "),
        ("Comma", ", "),
    ]

    def __init__(self, config: ClipFloatConfig, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self._scope = config.dump_scope
        self._order = config.dump_order
        self._separator = config.dump_separator
        self._items_provider: Optional[Callable[[str], List[ClipboardItem]]] = None
        self._selected_count = 0
        self._current_text = ""
        self._current_count = 0
        self._current_ordered_texts: List[str] = []

        self._scope_btns: dict[str, QPushButton] = {}
        self._order_btns: dict[str, QPushButton] = {}
        self._sep_btns: dict[str, QPushButton] = {}

        self._build_ui()

    def set_items_provider(self, fn: Callable[[str], List[ClipboardItem]]) -> None:
        self._items_provider = fn

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(2, 10, 2, 10)
        lay.setSpacing(7)

        lay.addLayout(_drawer_header("Dump Everything at Once", self.back_requested.emit))

        self._hotkey_tip = QLabel("")
        self._hotkey_tip.setObjectName("MetaLabel")
        self._hotkey_tip.setStyleSheet("color: #B8BAC2; font-size: 11px;")
        self._hotkey_tip.setWordWrap(True)
        lay.addWidget(self._hotkey_tip)

        # Clean grouped option block: Scope, Order, Separator + Custom
        def _opt_group(title: str) -> tuple[QVBoxLayout, QHBoxLayout]:
            grp = QVBoxLayout()
            grp.setContentsMargins(0, 2, 0, 0)
            grp.setSpacing(4)
            lbl = QLabel(title)
            lbl.setObjectName("SectionTitle")
            grp.addWidget(lbl)
            row = QHBoxLayout()
            row.setContentsMargins(0, 0, 0, 0)
            row.setSpacing(6)
            grp.addLayout(row)
            return grp, row

        # Scope
        scope_grp, scope_row = _opt_group("WHAT TO DUMP")
        for key, label in (
            ("all", "All"),
            ("filtered", "Filtered"),
            ("pinned", "Pinned"),
            ("selected", "Selected"),
        ):
            btn = QPushButton(label)
            btn.setObjectName("ChipBtn")
            btn.setFixedHeight(24)
            btn.setCursor(Qt.PointingHandCursor)
            btn.clicked.connect(lambda _c, k=key: self._set_scope(k))
            self._scope_btns[key] = btn
            scope_row.addWidget(btn)
        scope_row.addStretch(1)
        lay.addLayout(scope_grp)

        # Order
        order_grp, order_row = _opt_group("ORDER")
        for key, label in (
            ("oldest_first", "Oldest → Newest"),
            ("newest_first", "Newest → Oldest"),
        ):
            btn = QPushButton(label)
            btn.setObjectName("ChipBtn")
            btn.setFixedHeight(24)
            btn.setCursor(Qt.PointingHandCursor)
            btn.clicked.connect(lambda _c, k=key: self._set_order(k))
            self._order_btns[key] = btn
            order_row.addWidget(btn)
        order_row.addStretch(1)
        lay.addLayout(order_grp)

        # Separator + Custom
        sep_grp, sep_row = _opt_group("SEPARATOR")
        for label, sep_val in self.SEP_PRESETS:
            btn = QPushButton(label)
            btn.setObjectName("ChipBtn")
            btn.setFixedHeight(24)
            btn.setCursor(Qt.PointingHandCursor)
            btn.clicked.connect(lambda _c, s=sep_val: self._set_preset_sep(s))
            self._sep_btns[sep_val] = btn
            sep_row.addWidget(btn)
        sep_row.addStretch(1)

        custom_row = QHBoxLayout()
        custom_row.setContentsMargins(0, 2, 0, 0)
        custom_row.setSpacing(8)
        c_lbl = QLabel("Custom:")
        c_lbl.setStyleSheet("color: #C8CAD2; font-size: 11px; font-weight: 500;")
        custom_row.addWidget(c_lbl)
        self._custom_sep = QLineEdit(encode_escape_separator(self._separator))
        self._custom_sep.setObjectName("DrawerInput")
        self._custom_sep.setFixedHeight(28)
        self._custom_sep.setStyleSheet("border: 1px solid rgba(133, 132, 132, 0.72);")
        self._custom_sep.setPlaceholderText(r"e.g. \n  or  \t  or   --- ")
        self._custom_sep.textEdited.connect(self._on_custom_sep_edited)
        custom_row.addWidget(self._custom_sep, 1)
        sep_grp.addLayout(custom_row)
        lay.addLayout(sep_grp)

        # Preview
        prev_grp = QVBoxLayout()
        prev_grp.setContentsMargins(0, 3, 0, 0)
        prev_grp.setSpacing(5)
        prev_hdr = QHBoxLayout()
        prev_hdr.setContentsMargins(0, 0, 0, 0)
        p_lbl = QLabel("LIVE PREVIEW")
        p_lbl.setObjectName("SectionTitle")
        prev_hdr.addWidget(p_lbl)
        prev_hdr.addStretch(1)
        self._stats_lbl = QLabel("0 items")
        self._stats_lbl.setStyleSheet("color: #BCBEC6; font-size: 11px;")
        prev_hdr.addWidget(self._stats_lbl)
        prev_grp.addLayout(prev_hdr)

        self._preview = QPlainTextEdit()
        self._preview.setObjectName("DumpPreview")
        self._preview.setReadOnly(True)
        self._preview.setMinimumHeight(88)
        self._preview_fade = _PreviewScrollFade(self._preview)
        prev_grp.addWidget(self._preview, 1)

        self._img_note = QLabel("")
        self._img_note.setStyleSheet("color: #AEB0B8; font-size: 11px; padding: 1px 0px 2px 0px;")
        self._img_note.setWordWrap(True)
        self._img_note.setMinimumWidth(0)
        self._img_note.setVisible(False)
        prev_grp.addWidget(self._img_note)
        lay.addLayout(prev_grp, 1)

        # Action buttons — balanced 2-row Graphite CTA grid with crisp bottom clearance
        act_wrap = QVBoxLayout()
        act_wrap.setContentsMargins(0, 2, 0, 0)
        act_wrap.setSpacing(7)

        act_row_top = QHBoxLayout()
        act_row_top.setSpacing(8)
        self._paste_btn = QPushButton("Paste All")
        self._paste_btn.setObjectName("PrimaryBtn")
        self._paste_btn.setFixedHeight(34)
        self._paste_btn.setIcon(svg_icon("bolt", ACCENT_TEXT, 14))
        self._paste_btn.setIconSize(QSize(14, 14))
        self._paste_btn.setCursor(Qt.PointingHandCursor)
        self._paste_btn.clicked.connect(self.trigger_paste_all)
        act_row_top.addWidget(self._paste_btn, 3)

        self._copy_btn = QPushButton("Copy All")
        self._copy_btn.setObjectName("SecondaryBtn")
        self._copy_btn.setFixedHeight(34)
        self._copy_btn.setIcon(svg_icon("copy", "#F2F2F5", 14))
        self._copy_btn.setIconSize(QSize(14, 14))
        self._copy_btn.setCursor(Qt.PointingHandCursor)
        self._copy_btn.clicked.connect(self.trigger_copy_all)
        act_row_top.addWidget(self._copy_btn, 2)
        act_wrap.addLayout(act_row_top)

        act_row_bot = QHBoxLayout()
        act_row_bot.setSpacing(8)
        self._queue_btn = QPushButton("Queue 1×1")
        self._queue_btn.setObjectName("SecondaryBtn")
        self._queue_btn.setFixedHeight(32)
        self._queue_btn.setIcon(svg_icon("dump", "#F2F2F5", 14))
        self._queue_btn.setIconSize(QSize(14, 14))
        self._queue_btn.setToolTip("Load items into FIFO Paste Queue — Win+Alt+V pastes them one field at a time")
        self._queue_btn.setCursor(Qt.PointingHandCursor)
        self._queue_btn.clicked.connect(self.trigger_queue_all)
        act_row_bot.addWidget(self._queue_btn, 1)

        self._export_btn = QPushButton("Export")
        self._export_btn.setObjectName("SecondaryBtn")
        self._export_btn.setFixedHeight(32)
        self._export_btn.setIcon(svg_icon("download", "#F2F2F5", 14))
        self._export_btn.setIconSize(QSize(14, 14))
        self._export_btn.setCursor(Qt.PointingHandCursor)
        self._export_btn.clicked.connect(
            lambda: self.export_requested.emit(self._scope, self._separator, self._order)
        )
        act_row_bot.addWidget(self._export_btn, 1)
        act_wrap.addLayout(act_row_bot)
        lay.addLayout(act_wrap)

    def refresh(self, selected_count: int = 0, force_scope: Optional[str] = None) -> None:
        self._selected_count = selected_count
        if force_scope:
            self._scope = force_scope
        elif self._scope == "selected" and selected_count == 0:
            self._scope = "all"

        hk_lbl = format_hotkey_label(self.config.dump_hotkey)
        self._hotkey_tip.setText(
            f"Tip: Press {hk_lbl} in any app (Discord, terminal, browser) to paste this instantly without opening ClipFloat."
        )

        self._scope_btns["selected"].setText(
            f"Selected ({selected_count})" if selected_count else "Selected"
        )
        self._scope_btns["selected"].setEnabled(selected_count > 0)

        self._sync_chip_states()
        self._recompute_preview()

    def _sync_chip_states(self) -> None:
        for k, btn in self._scope_btns.items():
            btn.setProperty("active", "true" if k == self._scope else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)
        for k, btn in self._order_btns.items():
            btn.setProperty("active", "true" if k == self._order else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)
        for sep_val, btn in self._sep_btns.items():
            btn.setProperty("active", "true" if sep_val == self._separator else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)

    def _set_scope(self, scope: str) -> None:
        self._scope = scope
        self._sync_chip_states()
        self._recompute_preview()
        self.prefs_changed.emit(self._scope, self._separator, self._order)

    def _set_order(self, order: str) -> None:
        self._order = order
        self._sync_chip_states()
        self._recompute_preview()
        self.prefs_changed.emit(self._scope, self._separator, self._order)

    def _set_preset_sep(self, sep_val: str) -> None:
        self._separator = sep_val
        self._custom_sep.blockSignals(True)
        self._custom_sep.setText(encode_escape_separator(sep_val))
        self._custom_sep.blockSignals(False)
        self._sync_chip_states()
        self._recompute_preview()
        self.prefs_changed.emit(self._scope, self._separator, self._order)

    def _on_custom_sep_edited(self, raw: str) -> None:
        self._separator = decode_escape_separator(raw)
        self._sync_chip_states()
        self._recompute_preview()
        self.prefs_changed.emit(self._scope, self._separator, self._order)

    def _recompute_preview(self) -> None:
        items = self._items_provider(self._scope) if self._items_provider else []
        joined, text_count = format_dump_text(
            items, separator=self._separator, order=self._order
        )
        img_count = sum(1 for it in items if it.item_type == "image")

        self._current_text = joined
        self._current_count = text_count
        text_items = [it for it in items if it.item_type != "image" and it.text_content is not None]
        ordered_items = (
            sorted(text_items, key=lambda x: (x.updated_at, x.id))
            if self._order == "oldest_first"
            else sorted(text_items, key=lambda x: (x.updated_at, x.id), reverse=True)
        )
        self._current_ordered_texts = [it.text_content for it in ordered_items if it.text_content is not None]

        if text_count == 0:
            self._preview.setPlainText("(No text items in this scope)")
        else:
            snippet = joined[:4000] + ("\n… (preview truncated)" if len(joined) > 4000 else "")
            self._preview.setPlainText(snippet)

        self._stats_lbl.setText(f"{text_count} text items · {len(joined):,} chars")
        if img_count > 0:
            self._img_note.setText(
                f"Note: {img_count} image(s) skipped — use Export to save images too."
            )
            self._img_note.setVisible(True)
        else:
            self._img_note.setVisible(False)

        has_text = text_count > 0
        self._paste_btn.setEnabled(has_text)
        self._copy_btn.setEnabled(has_text)
        self._queue_btn.setEnabled(has_text)
        self._export_btn.setEnabled(len(items) > 0)

    def trigger_paste_all(self) -> None:
        if self._current_count > 0:
            self.paste_all_requested.emit(self._current_text, self._current_count)

    def trigger_copy_all(self) -> None:
        if self._current_count > 0:
            self.copy_all_requested.emit(self._current_text, self._current_count)

    def trigger_queue_all(self) -> None:
        if self._current_ordered_texts:
            self.queue_all_requested.emit(list(self._current_ordered_texts))

    def clear_buffers(self) -> None:
        """Release cached merged dump text & preview widget memory when drawer closes."""
        self._current_text = ""
        self._current_count = 0
        self._current_ordered_texts = []
        self._preview.clear()


class SettingsDrawer(QFrame):
    """Inline Fluent settings drawer for limits, hotkeys, GIF API, quota, security & updates."""

    back_requested = pyqtSignal()
    config_updated = pyqtSignal()
    gif_config_updated = pyqtSignal()
    opacity_preview = pyqtSignal(float)
    hotkey_apply_requested = pyqtSignal(str)
    dump_hotkey_apply_requested = pyqtSignal(str)
    clear_unpinned_requested = pyqtSignal()
    clear_all_requested = pyqtSignal()
    restart_after_update_requested = pyqtSignal()
    update_badge_changed = pyqtSignal(bool)
    auto_update_enabled = pyqtSignal()
    _update_check_done = pyqtSignal(object)
    _update_apply_done = pyqtSignal(bool, str)

    def __init__(self, config: ClipFloatConfig, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self._confirm_clear_all = False
        self._preset_btns: dict[int, QPushButton] = {}
        self._pin_preset_btns: dict[int, QPushButton] = {}
        self._pending_remote_sha = ""
        self._update_busy = False
        self._opacity_save_timer = QTimer(self)
        self._opacity_save_timer.setSingleShot(True)
        self._opacity_save_timer.timeout.connect(self.config.save)
        self._limit_commit_timer = QTimer(self)
        self._limit_commit_timer.setSingleShot(True)
        self._limit_commit_timer.timeout.connect(self._commit_limit_change)
        self._update_check_done.connect(self._on_update_check_done)
        self._update_apply_done.connect(self._on_update_apply_done)
        self._build_ui()

    def _build_ui(self) -> None:
        outer = QVBoxLayout(self)
        outer.setContentsMargins(2, 10, 2, 6)
        outer.setSpacing(8)
        outer.addLayout(_drawer_header("Settings", self.back_requested.emit))

        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll = scroll
        container = QWidget()
        container.setMinimumWidth(0)
        lay = QVBoxLayout(container)
        lay.setContentsMargins(0, 0, 5, 4)
        lay.setSpacing(6)

        # ── 1. History & Pin Limits ───────────────────────────────
        sec_limit = self._make_section("HISTORY & PIN LIMITS")
        sl = sec_limit.layout()

        self._usage_lbl = QLabel("")
        self._usage_lbl.setStyleSheet("color: #C2C4CC; font-size: 11px;")
        self._usage_lbl.setWordWrap(True)
        self._usage_lbl.setMinimumWidth(0)
        sl.addWidget(self._usage_lbl)

        lbl_hist = QLabel("Max unpinned copies (newest always at top):")
        lbl_hist.setStyleSheet("color: #C2C4CC; font-size: 11px;")
        lbl_hist.setWordWrap(True)
        sl.addWidget(lbl_hist)

        limit_row = QHBoxLayout()
        limit_row.setSpacing(8)
        self._limit_slider = _ScrollSafeSlider(Qt.Horizontal)
        self._limit_slider.setRange(5, 500)
        self._limit_slider.valueChanged.connect(self._on_limit_slider_changed)
        self._limit_slider.sliderReleased.connect(self._commit_limit_change)
        limit_row.addWidget(self._limit_slider, 1)

        self._limit_spin = _ScrollSafeSpinBox()
        self._limit_spin.setRange(5, 10000)
        self._limit_spin.setFixedSize(74, 28)
        self._limit_spin.valueChanged.connect(self._on_limit_spin_changed)
        limit_row.addWidget(self._limit_spin)
        sl.addLayout(limit_row)

        preset_row = QHBoxLayout()
        preset_row.setSpacing(5)
        for val, text in ((25, "25"), (50, "50"), (100, "100"), (250, "250"), (0, "∞ Unlimited")):
            btn = QPushButton(text)
            btn.setObjectName("ChipBtn")
            btn.setCursor(Qt.PointingHandCursor)
            btn.clicked.connect(lambda _c, v=val: self._apply_limit_preset(v))
            self._preset_btns[val] = btn
            preset_row.addWidget(btn)
        preset_row.addStretch(1)
        sl.addLayout(preset_row)

        lbl_pin = QLabel("Max pinned items (protected at bottom over time, default 15):")
        lbl_pin.setStyleSheet("color: #C2C4CC; font-size: 11px;")
        lbl_pin.setWordWrap(True)
        sl.addWidget(lbl_pin)

        pin_row = QHBoxLayout()
        pin_row.setSpacing(8)
        self._pin_slider = _ScrollSafeSlider(Qt.Horizontal)
        self._pin_slider.setRange(1, 100)
        self._pin_slider.valueChanged.connect(self._on_pin_slider_changed)
        self._pin_slider.sliderReleased.connect(self._commit_limit_change)
        pin_row.addWidget(self._pin_slider, 1)

        self._pin_spin = _ScrollSafeSpinBox()
        self._pin_spin.setRange(1, 500)
        self._pin_spin.setFixedSize(74, 28)
        self._pin_spin.valueChanged.connect(self._on_pin_spin_changed)
        pin_row.addWidget(self._pin_spin)
        sl.addLayout(pin_row)

        pin_preset_row = QHBoxLayout()
        pin_preset_row.setSpacing(5)
        for val, text in ((5, "5"), (15, "15"), (30, "30"), (50, "50"), (0, "∞ Unlimited")):
            btn = QPushButton(text)
            btn.setObjectName("ChipBtn")
            btn.setCursor(Qt.PointingHandCursor)
            btn.clicked.connect(lambda _c, v=val: self._apply_pin_preset(v))
            self._pin_preset_btns[val] = btn
            pin_preset_row.addWidget(btn)
        pin_preset_row.addStretch(1)
        sl.addLayout(pin_preset_row)

        self._protect_pinned = ToggleSwitch(self.config.protect_pinned)
        self._protect_pinned.toggled.connect(self._on_toggle_changed)
        sl.addLayout(self._toggle_row("Protect pinned items from limit", self._protect_pinned))
        lay.addWidget(sec_limit)

        # ── 2. Global Hotkeys (Popup + Instant Dump Anywhere) ─────
        sec_hk = self._make_section("GLOBAL HOTKEYS (WORK ANYWHERE)")
        hl = sec_hk.layout()

        lbl_pop = QLabel("Open ClipFloat popup:")
        lbl_pop.setStyleSheet("color: #C2C4CC; font-size: 11px;")
        hl.addWidget(lbl_pop)
        hk_row = QHBoxLayout()
        hk_row.setSpacing(6)
        self._hotkey_combo = _ScrollSafeComboBox()
        self._hotkey_combo.setFixedHeight(28)
        self._hotkey_combo.setSizeAdjustPolicy(QComboBox.AdjustToMinimumContentsLengthWithIcon)
        self._hotkey_combo.setMinimumContentsLength(12)
        for binding, label in AVAILABLE_HOTKEYS:
            self._hotkey_combo.addItem(label, binding)
        hk_row.addWidget(self._hotkey_combo, 1)
        apply_hk = QPushButton("Apply")
        apply_hk.setObjectName("SecondaryBtn")
        apply_hk.setFixedHeight(28)
        apply_hk.setStyleSheet("padding: 3px 12px; border-radius: 8px; font-size: 11px;")
        apply_hk.setCursor(Qt.PointingHandCursor)
        apply_hk.clicked.connect(self._on_apply_hotkey)
        hk_row.addWidget(apply_hk)
        hl.addLayout(hk_row)

        lbl_dump = QLabel("Instant Dump Everything (no popup — works in Discord, etc.):")
        lbl_dump.setStyleSheet("color: #C2C4CC; font-size: 11px;")
        lbl_dump.setWordWrap(True)
        hl.addWidget(lbl_dump)
        dhk_row = QHBoxLayout()
        dhk_row.setSpacing(6)
        self._dump_hk_combo = _ScrollSafeComboBox()
        self._dump_hk_combo.setFixedHeight(28)
        self._dump_hk_combo.setSizeAdjustPolicy(QComboBox.AdjustToMinimumContentsLengthWithIcon)
        self._dump_hk_combo.setMinimumContentsLength(12)
        for binding, label in AVAILABLE_DUMP_HOTKEYS:
            self._dump_hk_combo.addItem(label, binding)
        dhk_row.addWidget(self._dump_hk_combo, 1)
        apply_dhk = QPushButton("Apply")
        apply_dhk.setObjectName("SecondaryBtn")
        apply_dhk.setFixedHeight(28)
        apply_dhk.setStyleSheet("padding: 3px 12px; border-radius: 8px; font-size: 11px;")
        apply_dhk.setCursor(Qt.PointingHandCursor)
        apply_dhk.clicked.connect(self._on_apply_dump_hotkey)
        dhk_row.addWidget(apply_dhk)
        hl.addLayout(dhk_row)
        lay.addWidget(sec_hk)

        # ── 3. Storage Quota & Appearance (matches 08-Storage-and-Privacy) ─
        sec_quota = self._make_section("STORAGE QUOTA & APPEARANCE")
        ql = sec_quota.layout()

        row_item_mb = QHBoxLayout()
        l_item = QLabel("Max single item size (MB)")
        l_item.setStyleSheet("font-size: 12px; color: #EAEBEF;")
        row_item_mb.addWidget(l_item)
        row_item_mb.addStretch(1)
        self._max_item_spin = _ScrollSafeDoubleSpinBox()
        self._max_item_spin.setRange(0.5, 100.0)
        self._max_item_spin.setSingleStep(1.0)
        self._max_item_spin.setFixedSize(90, 27)
        self._max_item_spin.valueChanged.connect(self._on_quota_changed)
        row_item_mb.addWidget(self._max_item_spin)
        ql.addLayout(row_item_mb)

        row_cache_mb = QHBoxLayout()
        l_cache = QLabel("Max total image cache (MB)")
        l_cache.setStyleSheet("font-size: 12px; color: #EAEBEF;")
        row_cache_mb.addWidget(l_cache)
        row_cache_mb.addStretch(1)
        self._max_cache_spin = _ScrollSafeDoubleSpinBox()
        self._max_cache_spin.setRange(5.0, 500.0)
        self._max_cache_spin.setSingleStep(10.0)
        self._max_cache_spin.setFixedSize(90, 27)
        self._max_cache_spin.valueChanged.connect(self._on_quota_changed)
        row_cache_mb.addWidget(self._max_cache_spin)
        ql.addLayout(row_cache_mb)

        row_gif_mb = QHBoxLayout()
        l_gif = QLabel("Max GIF cache (MB)")
        l_gif.setStyleSheet("font-size: 12px; color: #EAEBEF;")
        row_gif_mb.addWidget(l_gif)
        row_gif_mb.addStretch(1)
        self._max_gif_cache_spin = _ScrollSafeDoubleSpinBox()
        self._max_gif_cache_spin.setRange(10.0, 500.0)
        self._max_gif_cache_spin.setSingleStep(10.0)
        self._max_gif_cache_spin.setFixedSize(90, 27)
        self._max_gif_cache_spin.valueChanged.connect(self._on_quota_changed)
        row_gif_mb.addWidget(self._max_gif_cache_spin)
        ql.addLayout(row_gif_mb)

        op_row = QHBoxLayout()
        l_op = QLabel("Panel Opacity")
        l_op.setStyleSheet("font-size: 12px; color: #EAEBEF;")
        op_row.addWidget(l_op)
        self._opacity_val_lbl = QLabel("98%")
        self._opacity_val_lbl.setStyleSheet("color: #C2C4CC; font-size: 11px;")
        op_row.addStretch(1)
        op_row.addWidget(self._opacity_val_lbl)
        ql.addLayout(op_row)

        self._opacity_slider = _ScrollSafeSlider(Qt.Horizontal)
        self._opacity_slider.setRange(60, 100)
        self._opacity_slider.valueChanged.connect(self._on_opacity_changed)
        ql.addWidget(self._opacity_slider)
        lay.addWidget(sec_quota)

        # ── 4. Privacy & Security Shield ──────────────────────────
        sec_priv = self._make_section("PRIVACY & SECURITY SHIELD")
        pl = sec_priv.layout()

        self._block_browser_pw = ToggleSwitch(self.config.block_browser_passwords)
        self._block_browser_pw.toggled.connect(self._on_toggle_changed)
        pl.addLayout(
            self._toggle_row("Never save browser & vault passwords", self._block_browser_pw)
        )
        pw_note = QLabel(
            "Skips saving passwords from browser vaults, password managers & secret tokens — immediate Ctrl+V paste still works."
        )
        pw_note.setStyleSheet("color: #B6B8C0; font-size: 10px;")
        pw_note.setWordWrap(True)
        pl.addWidget(pw_note)

        self._anti_screenshot = ToggleSwitch(self.config.anti_screenshot)
        self._anti_screenshot.toggled.connect(self._on_toggle_changed)
        pl.addLayout(
            self._toggle_row("Anti-Screenshot Shield (auto-hide & mask)", self._anti_screenshot)
        )
        ss_note = QLabel(
            "Hides/masks ClipFloat on PrintScreen, capture tools & focus loss. Note: Linux X11 & root/sudo have kernel screen access no user-space app can block."
        )
        ss_note.setStyleSheet("color: #B6B8C0; font-size: 10px;")
        ss_note.setWordWrap(True)
        pl.addWidget(ss_note)

        self._auto_clear_idle = ToggleSwitch(self.config.auto_clear_unpinned_enabled)
        self._auto_clear_idle.toggled.connect(self._on_toggle_changed)
        pl.addLayout(
            self._toggle_row("Auto-clear unpinned after inactivity", self._auto_clear_idle)
        )

        idle_row = QHBoxLayout()
        idle_lbl = QLabel("Inactivity timeout (minutes)")
        idle_lbl.setStyleSheet("color: #C2C4CC; font-size: 11px;")
        idle_row.addWidget(idle_lbl)
        idle_row.addStretch(1)
        self._idle_min_spin = _ScrollSafeSpinBox()
        self._idle_min_spin.setRange(1, 480)
        self._idle_min_spin.setSuffix(" m")
        self._idle_min_spin.setFixedSize(88, 27)
        self._idle_min_spin.valueChanged.connect(self._on_idle_mins_changed)
        idle_row.addWidget(self._idle_min_spin)
        pl.addLayout(idle_row)

        self._clear_on_lock = ToggleSwitch(self.config.clear_unpinned_on_lock)
        self._clear_on_lock.toggled.connect(self._on_toggle_changed)
        pl.addLayout(
            self._toggle_row("Clear unpinned when screen locks", self._clear_on_lock)
        )
        lay.addWidget(sec_priv)

        # ── 5. Ignored Apps inline bar (matches 09-Behavior-and-Updates) ─
        sec_ign = QFrame()
        sec_ign.setObjectName("SettingsSection")
        ign_row = QHBoxLayout(sec_ign)
        ign_row.setContentsMargins(10, 6, 10, 6)
        ign_row.setSpacing(8)
        hint = QLabel("Ignored apps (comma-separated):")
        hint.setStyleSheet("font-size: 11px; color: #EAEBEF;")
        ign_row.addWidget(hint)
        self._ignored_edit = QLineEdit()
        self._ignored_edit.setObjectName("DrawerInput")
        self._ignored_edit.setFixedHeight(26)
        self._ignored_edit.editingFinished.connect(self._on_ignored_changed)
        ign_row.addWidget(self._ignored_edit, 1)
        lay.addWidget(sec_ign)

        # ── 6. GIF Search API (Optional — side-by-side provider + key) ─
        sec_gif = self._make_section("GIF LIVE SEARCH (OPTIONAL API KEY)")
        gl = sec_gif.layout()
        g_hint = QLabel(
            "Keyless live GIF search & 50 MB cache work out of the box. Optionally add your own KLIPY or GIPHY key:"
        )
        g_hint.setStyleSheet("color: #B6B8C0; font-size: 10px;")
        g_hint.setWordWrap(True)
        gl.addWidget(g_hint)

        gif_row = QHBoxLayout()
        gif_row.setSpacing(6)
        self._gif_prov_combo = _ScrollSafeComboBox()
        self._gif_prov_combo.setFixedHeight(27)
        self._gif_prov_combo.setStyleSheet("font-size: 11px; padding: 2px 20px 2px 7px;")
        self._gif_prov_combo.setSizeAdjustPolicy(QComboBox.AdjustToMinimumContentsLengthWithIcon)
        self._gif_prov_combo.setMinimumContentsLength(10)
        self._gif_prov_combo.addItem("KLIPY (Free Tenor alternative)", "klipy")
        self._gif_prov_combo.addItem("GIPHY (Free beta key)", "giphy")
        self._gif_prov_combo.currentIndexChanged.connect(self._on_gif_cfg_changed)
        gif_row.addWidget(self._gif_prov_combo, 16)

        self._gif_key_edit = QLineEdit()
        self._gif_key_edit.setObjectName("DrawerInput")
        self._gif_key_edit.setFixedHeight(27)
        self._gif_key_edit.setPlaceholderText("Optional API key…")
        self._gif_key_edit.setEchoMode(QLineEdit.PasswordEchoOnEdit)
        self._gif_key_edit.editingFinished.connect(self._on_gif_cfg_changed)
        gif_row.addWidget(self._gif_key_edit, 9)
        gl.addLayout(gif_row)
        lay.addWidget(sec_gif)

        # ── 7. Behavior ───────────────────────────────────────────
        sec_beh = self._make_section("BEHAVIOR")
        bl = sec_beh.layout()

        self._auto_paste = ToggleSwitch(self.config.auto_paste)
        self._auto_paste.toggled.connect(self._on_toggle_changed)
        bl.addLayout(
            self._toggle_row("Auto-paste on click / Enter (terminal-aware)", self._auto_paste)
        )

        self._keep_on_boot = ToggleSwitch(not self.config.clear_unpinned_on_boot)
        self._keep_on_boot.toggled.connect(self._on_toggle_changed)
        bl.addLayout(self._toggle_row("Keep unpinned history across reboots", self._keep_on_boot))

        self._dedup = ToggleSwitch(self.config.deduplicate)
        self._dedup.toggled.connect(self._on_toggle_changed)
        bl.addLayout(self._toggle_row("Deduplicate & bump repeats to top", self._dedup))

        self._persist_x11 = ToggleSwitch(self.config.enable_x11_persistence)
        self._persist_x11.toggled.connect(self._on_toggle_changed)
        bl.addLayout(
            self._toggle_row("Keep clipboard alive when source app closes", self._persist_x11)
        )
        lay.addWidget(sec_beh)

        # ── 8. App Updates (GitHub HTTPS) & Danger Cleanup ────────
        sec_upd = self._make_section("APP UPDATES (GITHUB HTTPS)")
        updl = sec_upd.layout()

        ver_row = QHBoxLayout()
        ver_row.setSpacing(6)
        self._upd_ver_lbl = QLabel("")
        self._upd_ver_lbl.setStyleSheet("color: #DADCE2; font-size: 11px;")
        ver_row.addWidget(self._upd_ver_lbl, 1)

        self._upd_status_lbl = QLabel("HTTPS · No SSH required")
        self._upd_status_lbl.setAlignment(Qt.AlignRight | Qt.AlignVCenter)
        self._upd_status_lbl.setStyleSheet("color: #B6B8C0; font-size: 11px; font-weight: 600;")
        ver_row.addWidget(self._upd_status_lbl, 0)
        updl.addLayout(ver_row)

        self._check_on_boot = ToggleSwitch(self.config.auto_check_updates_on_boot)
        self._check_on_boot.toggled.connect(self._on_toggle_changed)
        updl.addLayout(self._toggle_row("Check for updates on login & reboot", self._check_on_boot))

        self._auto_update = ToggleSwitch(self.config.auto_update)
        self._auto_update.toggled.connect(self._on_toggle_changed)
        updl.addLayout(self._toggle_row("Auto-install updates automatically", self._auto_update))

        upd_btns = QHBoxLayout()
        upd_btns.setSpacing(8)
        self._check_upd_btn = QPushButton("Check for Updates")
        self._check_upd_btn.setObjectName("SecondaryBtn")
        self._check_upd_btn.setFixedHeight(30)
        self._check_upd_btn.setStyleSheet("padding: 4px 10px; border-radius: 8px; font-size: 11px;")
        self._check_upd_btn.setCursor(Qt.PointingHandCursor)
        self._check_upd_btn.clicked.connect(self._on_check_updates_clicked)
        upd_btns.addWidget(self._check_upd_btn, 1)

        self._apply_upd_btn = QPushButton("Install Update")
        self._apply_upd_btn.setObjectName("WhiteBtn")
        self._apply_upd_btn.setFixedHeight(30)
        self._apply_upd_btn.setStyleSheet("padding: 4px 10px; border-radius: 8px; font-size: 11px;")
        self._apply_upd_btn.setCursor(Qt.PointingHandCursor)
        self._apply_upd_btn.clicked.connect(self._on_apply_update_clicked)
        upd_btns.addWidget(self._apply_upd_btn, 1)
        updl.addLayout(upd_btns)

        danger_row = QHBoxLayout()
        danger_row.setSpacing(8)
        btn_unp = QPushButton("Clear Unpinned")
        btn_unp.setObjectName("DangerBtn")
        btn_unp.setFixedHeight(30)
        btn_unp.setStyleSheet("padding: 4px 10px; border-radius: 8px; font-size: 11px;")
        btn_unp.setCursor(Qt.PointingHandCursor)
        btn_unp.clicked.connect(self.clear_unpinned_requested.emit)
        danger_row.addWidget(btn_unp, 1)

        self._clear_all_btn = QPushButton("Clear All History")
        self._clear_all_btn.setObjectName("DangerBtn")
        self._clear_all_btn.setFixedHeight(30)
        self._clear_all_btn.setStyleSheet("padding: 4px 10px; border-radius: 8px; font-size: 11px;")
        self._clear_all_btn.setCursor(Qt.PointingHandCursor)
        self._clear_all_btn.clicked.connect(self._on_clear_all_clicked)
        danger_row.addWidget(self._clear_all_btn, 1)
        updl.addLayout(danger_row)

        lay.addWidget(sec_upd)

        # ── 9. About & GitHub Link (matches ClipFloat Graphite style) ─
        sec_about = self._make_section("ABOUT")
        abl = sec_about.layout()

        about_hdr = QHBoxLayout()
        about_hdr.setSpacing(8)
        about_name = QLabel(f"ClipFloat v{__version__}")
        about_name.setStyleSheet("color: #F4F4F6; font-size: 12px; font-weight: 700;")
        about_hdr.addWidget(about_name)
        about_hdr.addStretch(1)
        about_lic = QLabel("MIT License · User-space Linux")
        about_lic.setStyleSheet("color: #B6B8C0; font-size: 11px;")
        about_hdr.addWidget(about_lic)
        abl.addLayout(about_hdr)

        about_desc = QLabel(
            "Floating Liquid-Graphite clipboard & expression panel — zero sudo, privacy-first."
        )
        about_desc.setStyleSheet("color: #B6B8C0; font-size: 10px;")
        about_desc.setWordWrap(True)
        abl.addWidget(about_desc)

        gh_btn = QPushButton(f"  GitHub  ·  {__repo__}  ↗")
        gh_btn.setObjectName("SecondaryBtn")
        gh_btn.setIcon(svg_icon("github", "#F4F4F6", 15))
        gh_btn.setIconSize(QSize(15, 15))
        gh_btn.setFixedHeight(32)
        gh_btn.setStyleSheet("padding: 4px 12px; border-radius: 8px; font-size: 11px;")
        gh_btn.setCursor(Qt.PointingHandCursor)
        gh_btn.setToolTip(f"Open https://github.com/{__repo__}")
        gh_btn.clicked.connect(
            lambda: QDesktopServices.openUrl(QUrl(f"https://github.com/{__repo__}"))
        )
        abl.addWidget(gh_btn)
        lay.addWidget(sec_about)

        lay.addStretch(1)
        scroll.setWidget(container)
        outer.addWidget(scroll, 1)

    @staticmethod
    def _make_section(title: str) -> QFrame:
        box = QFrame()
        box.setObjectName("SettingsSection")
        lay = QVBoxLayout(box)
        lay.setContentsMargins(10, 6, 10, 7)
        lay.setSpacing(5)
        lbl = QLabel(title)
        lbl.setObjectName("SectionTitle")
        lay.addWidget(lbl)
        return box

    @staticmethod
    def _toggle_row(label: str, switch: ToggleSwitch) -> QHBoxLayout:
        row = QHBoxLayout()
        row.setContentsMargins(0, 0, 0, 0)
        lbl = QLabel(label)
        lbl.setStyleSheet("font-size: 12px; color: #EAEBEF;")
        lbl.setWordWrap(True)
        lbl.setMinimumWidth(0)
        row.addWidget(lbl, 1)
        row.addWidget(switch, 0, Qt.AlignRight)
        return row

    def refresh(self, unpinned: int, pinned: int, img_bytes: int) -> None:
        self._confirm_clear_all = False
        self._clear_all_btn.setText("Clear All History")

        limit_str = "∞" if self.config.max_history == 0 else str(self.config.max_history)
        pin_lim_str = "∞" if self.config.max_pinned == 0 else str(self.config.max_pinned)
        self._usage_lbl.setText(
            f"Storing {unpinned} / {limit_str} unpinned · {pinned} / {pin_lim_str} pinned · {format_size(img_bytes)} images"
        )

        is_unlimited = self.config.max_history == 0
        self._limit_slider.blockSignals(True)
        self._limit_spin.blockSignals(True)
        self._limit_slider.setEnabled(not is_unlimited)
        self._limit_spin.setEnabled(not is_unlimited)
        if not is_unlimited:
            self._limit_slider.setValue(min(500, max(5, self.config.max_history)))
            self._limit_spin.setValue(max(5, self.config.max_history))
        self._limit_slider.blockSignals(False)
        self._limit_spin.blockSignals(False)
        self._sync_preset_chips()

        pin_unlim = self.config.max_pinned == 0
        self._pin_slider.blockSignals(True)
        self._pin_spin.blockSignals(True)
        self._pin_slider.setEnabled(not pin_unlim)
        self._pin_spin.setEnabled(not pin_unlim)
        if not pin_unlim:
            self._pin_slider.setValue(min(100, max(1, self.config.max_pinned)))
            self._pin_spin.setValue(max(1, self.config.max_pinned))
        self._pin_slider.blockSignals(False)
        self._pin_spin.blockSignals(False)
        self._sync_pin_preset_chips()

        self._protect_pinned.setChecked(self.config.protect_pinned, animate=False)
        self._auto_paste.setChecked(self.config.auto_paste, animate=False)
        self._keep_on_boot.setChecked(not self.config.clear_unpinned_on_boot, animate=False)
        self._dedup.setChecked(self.config.deduplicate, animate=False)
        self._persist_x11.setChecked(self.config.enable_x11_persistence, animate=False)
        self._block_browser_pw.setChecked(self.config.block_browser_passwords, animate=False)
        self._anti_screenshot.setChecked(self.config.anti_screenshot, animate=False)
        self._auto_clear_idle.setChecked(self.config.auto_clear_unpinned_enabled, animate=False)
        self._idle_min_spin.blockSignals(True)
        self._idle_min_spin.setValue(self.config.auto_clear_unpinned_minutes)
        self._idle_min_spin.setEnabled(self.config.auto_clear_unpinned_enabled)
        self._idle_min_spin.blockSignals(False)
        self._clear_on_lock.setChecked(self.config.clear_unpinned_on_lock, animate=False)
        self._check_on_boot.setChecked(self.config.auto_check_updates_on_boot, animate=False)
        self._auto_update.setChecked(self.config.auto_update, animate=False)

        self._max_item_spin.blockSignals(True)
        self._max_cache_spin.blockSignals(True)
        self._max_gif_cache_spin.blockSignals(True)
        self._max_item_spin.setValue(self.config.max_item_size_mb)
        self._max_cache_spin.setValue(self.config.max_image_cache_mb)
        self._max_gif_cache_spin.setValue(self.config.max_gif_cache_mb)
        self._max_item_spin.blockSignals(False)
        self._max_cache_spin.blockSignals(False)
        self._max_gif_cache_spin.blockSignals(False)

        pct = int(round(self.config.window_opacity * 100))
        self._opacity_slider.blockSignals(True)
        self._opacity_slider.setValue(pct)
        self._opacity_slider.blockSignals(False)
        self._opacity_val_lbl.setText(f"{pct}%")

        idx = self._hotkey_combo.findData(self.config.hotkey)
        if idx >= 0:
            self._hotkey_combo.setCurrentIndex(idx)

        didx = self._dump_hk_combo.findData(self.config.dump_hotkey)
        if didx >= 0:
            self._dump_hk_combo.setCurrentIndex(didx)

        pidx = self._gif_prov_combo.findData(self.config.gif_provider)
        if pidx >= 0:
            self._gif_prov_combo.blockSignals(True)
            self._gif_prov_combo.setCurrentIndex(pidx)
            self._gif_prov_combo.blockSignals(False)
        self._gif_key_edit.setText(self.config.gif_api_key)

        self._ignored_edit.setText(", ".join(self.config.ignored_apps))
        self._ignored_edit.setCursorPosition(0)
        ver, sha = read_local_version_info()
        short_sha = sha[:7] if sha else "standalone"
        self._upd_ver_lbl.setText(f"Installed: ClipFloat v{ver} ({short_sha})")

    def _sync_preset_chips(self) -> None:
        for val, btn in self._preset_btns.items():
            active = self.config.max_history == val
            btn.setProperty("active", "true" if active else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)

    def _sync_pin_preset_chips(self) -> None:
        for val, btn in self._pin_preset_btns.items():
            active = self.config.max_pinned == val
            btn.setProperty("active", "true" if active else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)

    def _apply_pin_preset(self, val: int) -> None:
        self.config.max_pinned = val
        is_unlim = val == 0
        self._pin_slider.blockSignals(True)
        self._pin_spin.blockSignals(True)
        self._pin_slider.setEnabled(not is_unlim)
        self._pin_spin.setEnabled(not is_unlim)
        if not is_unlim:
            self._pin_slider.setValue(min(100, val))
            self._pin_spin.setValue(val)
        self._pin_slider.blockSignals(False)
        self._pin_spin.blockSignals(False)
        self._sync_pin_preset_chips()
        self.config.save()
        self.config_updated.emit()

    def _commit_limit_change(self) -> None:
        self._limit_commit_timer.stop()
        self.config.save()
        self.config_updated.emit()

    def _on_pin_slider_changed(self, val: int) -> None:
        self._pin_spin.blockSignals(True)
        self._pin_spin.setValue(val)
        self._pin_spin.blockSignals(False)
        self.config.max_pinned = val
        self._sync_pin_preset_chips()
        # Avoid destructive pruning mid-drag; commit immediately on sliderReleased or 260ms after keystep
        if not self._pin_slider.isSliderDown():
            self._limit_commit_timer.start(260)

    def _on_pin_spin_changed(self, val: int) -> None:
        self._pin_slider.blockSignals(True)
        self._pin_slider.setValue(min(100, val))
        self._pin_slider.blockSignals(False)
        self.config.max_pinned = val
        self._sync_pin_preset_chips()
        self.config.save()
        self.config_updated.emit()

    def _apply_limit_preset(self, val: int) -> None:
        self._limit_commit_timer.stop()
        self.config.max_history = val
        is_unlim = val == 0
        self._limit_slider.blockSignals(True)
        self._limit_spin.blockSignals(True)
        self._limit_slider.setEnabled(not is_unlim)
        self._limit_spin.setEnabled(not is_unlim)
        if not is_unlim:
            self._limit_slider.setValue(min(500, val))
            self._limit_spin.setValue(val)
        self._limit_slider.blockSignals(False)
        self._limit_spin.blockSignals(False)
        self._sync_preset_chips()
        self.config.save()
        self.config_updated.emit()

    def _on_limit_slider_changed(self, val: int) -> None:
        self._limit_spin.blockSignals(True)
        self._limit_spin.setValue(val)
        self._limit_spin.blockSignals(False)
        self.config.max_history = val
        self._sync_preset_chips()
        # Avoid deleting items mid-drag while dragging across a lower value!
        if not self._limit_slider.isSliderDown():
            self._limit_commit_timer.start(260)

    def _on_limit_spin_changed(self, val: int) -> None:
        self._limit_slider.blockSignals(True)
        self._limit_slider.setValue(min(500, val))
        self._limit_slider.blockSignals(False)
        self.config.max_history = val
        self._sync_preset_chips()
        self.config.save()
        self.config_updated.emit()

    def _on_quota_changed(self) -> None:
        self.config.max_item_size_mb = float(self._max_item_spin.value())
        self.config.max_image_cache_mb = float(self._max_cache_spin.value())
        self.config.max_gif_cache_mb = float(self._max_gif_cache_spin.value())
        self.config.save()
        self.config_updated.emit()

    def _on_idle_mins_changed(self, val: int) -> None:
        self.config.auto_clear_unpinned_minutes = int(val)
        self.config.save()
        self.config_updated.emit()

    def _on_toggle_changed(self, _checked: bool) -> None:
        self.config.protect_pinned = self._protect_pinned.isChecked()
        self.config.auto_paste = self._auto_paste.isChecked()
        self.config.clear_unpinned_on_boot = not self._keep_on_boot.isChecked()
        self.config.deduplicate = self._dedup.isChecked()
        self.config.enable_x11_persistence = self._persist_x11.isChecked()
        self.config.block_browser_passwords = self._block_browser_pw.isChecked()
        self.config.anti_screenshot = self._anti_screenshot.isChecked()
        self.config.auto_clear_unpinned_enabled = self._auto_clear_idle.isChecked()
        self._idle_min_spin.setEnabled(self.config.auto_clear_unpinned_enabled)
        self.config.clear_unpinned_on_lock = self._clear_on_lock.isChecked()
        prev_auto_update = self.config.auto_update
        self.config.auto_check_updates_on_boot = self._check_on_boot.isChecked()
        self.config.auto_update = self._auto_update.isChecked()
        self.config.save()
        self.config_updated.emit()
        if self.config.auto_update and not prev_auto_update:
            self.auto_update_enabled.emit()

    def _on_opacity_changed(self, pct: int) -> None:
        self._opacity_val_lbl.setText(f"{pct}%")
        val = pct / 100.0
        self.config.window_opacity = val
        self.opacity_preview.emit(val)
        self._opacity_save_timer.start(220)

    def _on_apply_hotkey(self) -> None:
        binding = str(self._hotkey_combo.currentData())
        self.config.hotkey = binding
        self.config.save()
        self.hotkey_apply_requested.emit(binding)

    def _on_apply_dump_hotkey(self) -> None:
        binding = str(self._dump_hk_combo.currentData())
        self.config.dump_hotkey = binding
        self.config.save()
        self.dump_hotkey_apply_requested.emit(binding)

    def _on_gif_cfg_changed(self) -> None:
        self.config.gif_provider = str(self._gif_prov_combo.currentData())
        self.config.gif_api_key = self._gif_key_edit.text().strip()
        self.config.save()
        self.gif_config_updated.emit()

    def _on_check_updates_clicked(self) -> None:
        if self._update_busy:
            return
        self._update_busy = True
        self._check_upd_btn.setEnabled(False)
        self._apply_upd_btn.setEnabled(False)
        self._upd_status_lbl.setStyleSheet("color: #B5B7BF; font-size: 11px;")
        self._upd_status_lbl.setText("Checking GitHub for updates…")

        def _worker() -> None:
            res = check_for_updates(timeout=8.0)
            self._update_check_done.emit(res)

        threading.Thread(target=_worker, daemon=True).start()

    def apply_update_check_result(self, res: UpdateCheckResult) -> None:
        """Update UI labels and badge state from either a manual or automatic reboot check."""
        self._on_update_check_done(res)

    def _on_update_check_done(self, res: UpdateCheckResult) -> None:
        self._update_busy = False
        self._check_upd_btn.setEnabled(True)
        self._apply_upd_btn.setEnabled(True)
        if not res.ok:
            self._upd_status_lbl.setStyleSheet("color: #FFA0A0; font-size: 11px;")
            self._upd_status_lbl.setText(f"Check failed: {res.error[:64]}")
            return
        self._pending_remote_sha = res.remote_commit
        short = res.remote_commit[:7]
        if res.update_available:
            self._upd_status_lbl.setStyleSheet("color: #6ACCFB; font-size: 11px; font-weight: 600;")
            self._upd_status_lbl.setText("Update available")
            self._upd_status_lbl.setToolTip(f"{short}: {res.remote_message}")
            self._apply_upd_btn.setText("Install Update")
            self.update_badge_changed.emit(True)
        else:
            self._upd_status_lbl.setStyleSheet("color: #6CCB5F; font-size: 11px; font-weight: 600;")
            self._upd_status_lbl.setText(f"Up to date ({short})")
            self._upd_status_lbl.setToolTip(f"{short} · {res.remote_date}")
            self._apply_upd_btn.setText("Reinstall Latest")
            self.update_badge_changed.emit(False)

    def _on_apply_update_clicked(self) -> None:
        if self._update_busy:
            return
        self._update_busy = True
        self._check_upd_btn.setEnabled(False)
        self._apply_upd_btn.setEnabled(False)
        self._upd_status_lbl.setStyleSheet("color: #60CDFF; font-size: 11px;")
        self._upd_status_lbl.setText("Downloading & verifying latest build over HTTPS…")
        sha = self._pending_remote_sha

        def _worker() -> None:
            ok, msg = apply_https_update(remote_commit=sha)
            self._update_apply_done.emit(ok, msg)

        threading.Thread(target=_worker, daemon=True).start()

    def _on_update_apply_done(self, ok: bool, msg: str) -> None:
        self._update_busy = False
        self._check_upd_btn.setEnabled(True)
        self._apply_upd_btn.setEnabled(True)
        if ok:
            self.update_badge_changed.emit(False)
            self._upd_status_lbl.setStyleSheet("color: #6CCB5F; font-size: 11px;")
            self._upd_status_lbl.setText(f"{msg} — restarting…")
            self.restart_after_update_requested.emit()
        else:
            self._upd_status_lbl.setStyleSheet("color: #FFA0A0; font-size: 11px;")
            self._upd_status_lbl.setText(msg[:80])

    def _on_ignored_changed(self) -> None:
        raw = self._ignored_edit.text()
        apps = [a.strip().lower() for a in raw.split(",") if a.strip()]
        self.config.ignored_apps = apps
        self.config.save()
        self.config_updated.emit()

    def _on_clear_all_clicked(self) -> None:
        if not self._confirm_clear_all:
            self._confirm_clear_all = True
            self._clear_all_btn.setText("Confirm Wipe All?")
            return
        self._confirm_clear_all = False
        self._clear_all_btn.setText("Clear All History")
        self.clear_all_requested.emit()


class _CodeKeywordHighlighter(QSyntaxHighlighter):
    """Lightweight Graphite sky-cyan keyword highlighter for Edit Snippet drawer."""

    _KW_RE = re.compile(
        r"\b(?:def|return|if|elif|else|for|in|while|import|from|as|class|try|except|finally|"
        r"with|yield|lambda|pass|break|continue|and|or|not|is|True|False|None|async|await|"
        r"const|let|var|function|export|default|struct|enum|int|char|void|bool|float|double)\b"
    )

    def __init__(self, parent) -> None:
        super().__init__(parent)
        self._kw_fmt = QTextCharFormat()
        self._kw_fmt.setForeground(QColor("#6ACCFB"))

    def highlightBlock(self, text: str) -> None:
        for m in self._KW_RE.finditer(text):
            self.setFormat(m.start(), m.end() - m.start(), self._kw_fmt)


class EditDrawer(QFrame):
    """Inline snippet editor matching 12-Edit-Snippet (Graphite editor + solid white Save & Paste)."""

    back_requested = pyqtSignal()
    save_requested = pyqtSignal(int, str, bool)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._item_id: int = -1
        lay = QVBoxLayout(self)
        lay.setContentsMargins(2, 10, 2, 10)
        lay.setSpacing(10)
        lay.addLayout(_drawer_header("Edit Snippet", self.back_requested.emit))

        self._editor = QPlainTextEdit()
        self._editor.setObjectName("DrawerEditor")
        self._highlighter = _CodeKeywordHighlighter(self._editor.document())
        lay.addWidget(self._editor, 1)

        btn_row = QHBoxLayout()
        btn_row.setSpacing(10)
        save_paste = QPushButton("Save && Paste")
        save_paste.setObjectName("WhiteBtn")
        save_paste.setFixedHeight(38)
        save_paste.setCursor(Qt.PointingHandCursor)
        save_paste.clicked.connect(lambda: self._emit_save(True))
        btn_row.addWidget(save_paste, 1)

        save_only = QPushButton("Save")
        save_only.setObjectName("SecondaryBtn")
        save_only.setFixedHeight(38)
        save_only.setCursor(Qt.PointingHandCursor)
        save_only.clicked.connect(lambda: self._emit_save(False))
        btn_row.addWidget(save_only, 1)
        lay.addLayout(btn_row)

    def load_item(self, item: ClipboardItem) -> None:
        self._item_id = item.id
        self._editor.setPlainText(item.text_content or "")
        self._editor.setFocus()

    def clear_buffers(self) -> None:
        self._item_id = -1
        self._editor.clear()

    def _emit_save(self, paste_after: bool) -> None:
        if self._item_id > 0:
            self.save_requested.emit(self._item_id, self._editor.toPlainText(), paste_after)


class _RoundedLightbox(QWidget):
    """Full-bleed aspect-preserving rounded image canvas matching 13-Image-Preview."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._pixmap: Optional[QPixmap] = None
        self._scaled_cache: Optional[QPixmap] = None
        self._scaled_key: tuple[int, int] = (0, 0)
        self._empty_text = ""

    def set_pixmap(self, pix: Optional[QPixmap], empty_text: str = "") -> None:
        self._pixmap = pix if (pix is not None and not pix.isNull()) else None
        self._scaled_cache = None
        self._scaled_key = (0, 0)
        self._empty_text = empty_text
        self.update()

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)

        if self._pixmap is None:
            rect = QRectF(4, 4, max(0, self.width() - 8), max(0, self.height() - 8))
            path = QPainterPath()
            path.addRoundedRect(rect, 12.0, 12.0)
            p.fillPath(path, QColor(30, 31, 34))
            p.setPen(QColor("#8E9098"))
            p.drawText(rect, Qt.AlignCenter, self._empty_text or "Image file missing")
            p.setPen(QPen(QColor(255, 255, 255, 42), 1.0))
            p.drawPath(path)
            p.end()
            return

        avail_w = max(40, self.width() - 2)
        avail_h = max(40, self.height() - 6)
        key = (avail_w, avail_h)
        if self._scaled_cache is None or self._scaled_key != key:
            scaled = self._pixmap.scaled(
                avail_w * 2, avail_h * 2, Qt.KeepAspectRatio, Qt.SmoothTransformation
            )
            scaled.setDevicePixelRatio(2.0)
            self._scaled_cache = scaled
            self._scaled_key = key
        scaled = self._scaled_cache
        dw = scaled.width() / 2.0
        dh = scaled.height() / 2.0
        x = (self.width() - dw) / 2.0
        y = (self.height() - dh) / 2.0
        rect = QRectF(x, y, dw, dh)

        clip = QPainterPath()
        clip.addRoundedRect(rect, 12.0, 12.0)
        p.save()
        p.setClipPath(clip)
        p.drawPixmap(int(round(x)), int(round(y)), scaled)
        p.restore()

        p.setPen(QPen(QColor(255, 255, 255, 62), 1.1))
        p.drawPath(clip)
        p.end()


class ImagePreviewDrawer(QFrame):
    """Inline image lightbox preview matching 13-Image-Preview."""

    back_requested = pyqtSignal()
    paste_requested = pyqtSignal(int)
    copy_requested = pyqtSignal(int)
    save_image_requested = pyqtSignal(int)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._item_id: int = -1
        lay = QVBoxLayout(self)
        lay.setContentsMargins(2, 10, 2, 10)
        lay.setSpacing(10)
        lay.addLayout(_drawer_header("Image Preview", self.back_requested.emit))

        self._canvas = _RoundedLightbox()
        lay.addWidget(self._canvas, 1)

        self._meta_lbl = QLabel("")
        self._meta_lbl.setObjectName("MetaLabel")
        self._meta_lbl.setAlignment(Qt.AlignCenter)
        self._meta_lbl.setStyleSheet("color: #C8CAD0; font-size: 12px;")
        lay.addWidget(self._meta_lbl)

        row = QHBoxLayout()
        row.setSpacing(8)
        p_btn = QPushButton("Paste Image")
        p_btn.setObjectName("WhiteBtn")
        p_btn.setFixedHeight(36)
        p_btn.setIcon(svg_icon("clipboard", "#111113", 15))
        p_btn.setIconSize(QSize(15, 15))
        p_btn.setCursor(Qt.PointingHandCursor)
        p_btn.clicked.connect(lambda: self.paste_requested.emit(self._item_id))
        row.addWidget(p_btn, 2)

        c_btn = QPushButton("Copy")
        c_btn.setObjectName("SecondaryBtn")
        c_btn.setFixedHeight(36)
        c_btn.setIcon(svg_icon("copy", "#F2F2F5", 14))
        c_btn.setIconSize(QSize(14, 14))
        c_btn.setCursor(Qt.PointingHandCursor)
        c_btn.clicked.connect(lambda: self.copy_requested.emit(self._item_id))
        row.addWidget(c_btn, 1)

        s_btn = QPushButton("Save")
        s_btn.setObjectName("SecondaryBtn")
        s_btn.setFixedHeight(36)
        s_btn.setIcon(svg_icon("download", "#F2F2F5", 14))
        s_btn.setIconSize(QSize(14, 14))
        s_btn.setCursor(Qt.PointingHandCursor)
        s_btn.clicked.connect(lambda: self.save_image_requested.emit(self._item_id))
        row.addWidget(s_btn, 1)
        lay.addLayout(row)

    def load_item(self, item: ClipboardItem, blob_path: Optional[Path]) -> None:
        self._item_id = item.id
        self._meta_lbl.setText(
            f"{item.image_width} × {item.image_height} px  ·  {format_size(item.size_bytes)}"
        )
        if blob_path and blob_path.is_file():
            pix = QPixmap(str(blob_path))
            if not pix.isNull():
                self._canvas.set_pixmap(pix)
                return
        self._canvas.set_pixmap(None, "Image file missing")

    def clear_preview(self) -> None:
        """Release full-resolution lightbox QPixmap when closing preview drawer."""
        self._item_id = -1
        self._canvas.set_pixmap(None, "")
        self._meta_lbl.setText("")
