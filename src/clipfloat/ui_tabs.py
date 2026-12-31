"""Windows 11-style master expression tabs: Emoji (736), Modern GIFs, Kaomoji & ASCII Art (194), Symbols."""

from __future__ import annotations

from collections import OrderedDict
import hashlib
from pathlib import Path
from typing import Dict, List, Optional, Tuple

from PyQt5 import sip
from PyQt5.QtCore import QPointF, QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt5.QtGui import (
    QColor,
    QFont,
    QIcon,
    QLinearGradient,
    QMovie,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
    QWheelEvent,
)
from PyQt5.QtWidgets import (
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QScrollArea,
    QSizePolicy,
    QVBoxLayout,
    QWidget,
)

from .config import ClipFloatConfig
from .expressions_data import (
    EMOJI_CATEGORIES,
    KAOMOJI_CATEGORIES,
    STARTER_GIFS,
    SYMBOL_CATEGORIES,
    GifEntry,
)
from .icons import render_svg_pixmap, svg_icon
from .media_loader import MediaLoader
from .styles import ACCENT, PIN_GOLD


def _is_alive(widget: Optional[QWidget]) -> bool:
    return widget is not None and not sip.isdeleted(widget)


class _HoverTileButton(QPushButton):
    """Cycle-free QPushButton that emits hover hints & picked values without lambda closures."""

    hovered = pyqtSignal(str)
    picked = pyqtSignal(str)

    def __init__(
        self,
        hint: str = "",
        text: str = "",
        value: str = "",
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(text, parent)
        self._hint = hint
        self._value = value
        self.clicked.connect(self._emit_picked)

    def _emit_picked(self) -> None:
        if self._value:
            self.picked.emit(self._value)

    def enterEvent(self, event) -> None:
        if self._hint:
            self.hovered.emit(self._hint)
        super().enterEvent(event)


class _BoundedIconCache:
    """LRU QIcon cache (max 256 scaled 26x26 icons -> <1 MB RAM) avoiding repeated disk decode."""

    def __init__(self, max_entries: int = 256) -> None:
        self._max = max_entries
        self._data: "OrderedDict[str, QIcon]" = OrderedDict()

    def get(self, path: str) -> Optional[QIcon]:
        ico = self._data.get(path)
        if ico is not None:
            self._data.move_to_end(path)
            return ico
        pix = QPixmap(path)
        if pix.isNull():
            return None
        if pix.width() > 36 or pix.height() > 36:
            pix = pix.scaled(36, 36, Qt.KeepAspectRatio, Qt.SmoothTransformation)
        ico = QIcon(pix)
        self._data[path] = ico
        if len(self._data) > self._max:
            self._data.popitem(last=False)
        return ico

    def clear(self) -> None:
        self._data.clear()


_EMOJI_ICON_CACHE = _BoundedIconCache(max_entries=256)


class HorizontalPillBar(QWidget):
    """Compact horizontal scrollable pill strip with subtle ‹/› overflow arrows and wheel scroll."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setFixedHeight(24)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)

        outer = QHBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(3)

        arrow_qss = (
            "QPushButton { background: rgba(255,255,255,0.06); border: 1px solid rgba(255,255,255,0.18); "
            "border-radius: 8px; color: #DCDCE0; font-size: 12px; font-weight: 700; padding: 0px; }"
            "QPushButton:hover { background: rgba(255,255,255,0.14); color: #FFFFFF; border-color: rgba(255,255,255,0.34); }"
        )

        self._left_btn = QPushButton("‹")
        self._left_btn.setFixedSize(19, 22)
        self._left_btn.setCursor(Qt.PointingHandCursor)
        self._left_btn.setFocusPolicy(Qt.NoFocus)
        self._left_btn.setStyleSheet(arrow_qss)
        self._left_btn.clicked.connect(lambda: self._scroll_by(-130))
        self._left_btn.setVisible(False)
        outer.addWidget(self._left_btn, 0, Qt.AlignVCenter)

        self._scroll = QScrollArea()
        self._scroll.setWidgetResizable(True)
        self._scroll.setFixedHeight(24)
        self._scroll.setVerticalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setFrameShape(QFrame.NoFrame)
        self._scroll.setFocusPolicy(Qt.NoFocus)
        self._scroll.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
        self._scroll.wheelEvent = self._on_wheel

        self._inner = QWidget()
        self._lay = QHBoxLayout(self._inner)
        self._lay.setContentsMargins(0, 0, 0, 0)
        self._lay.setSpacing(5)
        self._lay.addStretch(1)
        self._scroll.setWidget(self._inner)
        outer.addWidget(self._scroll, 1)

        self._right_btn = QPushButton("›")
        self._right_btn.setFixedSize(19, 22)
        self._right_btn.setCursor(Qt.PointingHandCursor)
        self._right_btn.setFocusPolicy(Qt.NoFocus)
        self._right_btn.setStyleSheet(arrow_qss)
        self._right_btn.clicked.connect(lambda: self._scroll_by(130))
        self._right_btn.setVisible(False)
        outer.addWidget(self._right_btn, 0, Qt.AlignVCenter)

        bar = self._scroll.horizontalScrollBar()
        bar.valueChanged.connect(self._update_arrows)
        bar.rangeChanged.connect(self._update_arrows)

    def add_widget(self, w: QWidget) -> None:
        self._lay.insertWidget(self._lay.count() - 1, w)
        QTimer.singleShot(0, self._update_arrows)

    def ensure_widget_visible(self, w: QWidget) -> None:
        if _is_alive(self) and _is_alive(w):
            self._scroll.ensureWidgetVisible(w, 36, 0)
            self._update_arrows()
            QTimer.singleShot(
                0,
                lambda: (
                    self._scroll.ensureWidgetVisible(w, 36, 0)
                    if (_is_alive(self) and _is_alive(w))
                    else None
                ),
            )

    def _scroll_by(self, delta: int) -> None:
        bar = self._scroll.horizontalScrollBar()
        bar.setValue(bar.value() + delta)
        self._update_arrows()

    def _on_wheel(self, event: QWheelEvent) -> None:
        delta = event.angleDelta().y() or event.angleDelta().x()
        bar = self._scroll.horizontalScrollBar()
        bar.setValue(bar.value() - int(delta / 2))
        self._update_arrows()
        event.accept()

    def _update_arrows(self, *_args) -> None:
        bar = self._scroll.horizontalScrollBar()
        mx = bar.maximum()
        self._left_btn.setVisible(mx > 4 and bar.value() > 2)
        self._right_btn.setVisible(mx > 4 and bar.value() < mx - 2)

    def resizeEvent(self, event) -> None:
        super().resizeEvent(event)
        self._update_arrows()


class EmojiTab(QWidget):
    """Searchable 736-emoji full-color Twemoji grid with 11 categories & smooth scroll pagination."""

    insert_requested = pyqtSignal(str)
    hover_hint = pyqtSignal(str)
    toast_requested = pyqtSignal(str)

    COLS = 8
    PAGE_SIZE = 96  # 12 rows per batch — instant open, zero truncation!

    def __init__(
        self, config: ClipFloatConfig, media: MediaLoader, parent: QWidget | None = None
    ) -> None:
        super().__init__(parent)
        self.config = config
        self.media = media
        self._category = "All"
        self._query = ""
        self._tile_map: Dict[str, QPushButton] = {}
        self._tile_list: List[QPushButton] = []
        self._kb_idx = 0
        self._pending_items: List[Tuple[str, str]] = []
        self._rendered_count = 0
        self._grid_host: Optional[QWidget] = None
        self._grid: Optional[QGridLayout] = None

        # Precompute (emoji, keywords, category_lower) for fast category-aware search
        self._indexed_items: List[Tuple[str, str, str]] = [
            (em, kw, cat.lower())
            for cat, items in EMOJI_CATEGORIES.items()
            for em, kw in items
        ]
        self._all_items: List[Tuple[str, str]] = [(e, kw) for e, kw, _ in self._indexed_items]
        self._name_by_emoji: Dict[str, str] = {e: kw for e, kw in self._all_items}

        self.media.emoji_ready.connect(self._on_emoji_png_ready)
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        bar_row = QHBoxLayout()
        bar_row.setContentsMargins(0, 0, 0, 0)
        bar_row.setSpacing(6)

        self._cat_bar = HorizontalPillBar()
        self._cat_bar._lay.setSpacing(4)
        self._cat_btns: Dict[str, QPushButton] = {}
        short_labels = {
            "Smileys": "Faces",
            "Activities": "Games",
        }
        for cat in ("All", "Recent", *EMOJI_CATEGORIES.keys()):
            btn = QPushButton(short_labels.get(cat, cat))
            btn.setObjectName("FilterPill")
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.clicked.connect(lambda _c, c=cat: self._set_category(c))
            self._cat_btns[cat] = btn
            self._cat_bar.add_widget(btn)
        bar_row.addWidget(self._cat_bar, 1)

        self._clear_recent_btn = QPushButton("Clear")
        self._clear_recent_btn.setObjectName("ChipBtn")
        self._clear_recent_btn.setFixedHeight(22)
        self._clear_recent_btn.setStyleSheet("padding: 1px 8px; border-radius: 7px; font-size: 11px;")
        self._clear_recent_btn.setCursor(Qt.PointingHandCursor)
        self._clear_recent_btn.setFocusPolicy(Qt.NoFocus)
        self._clear_recent_btn.setToolTip("Clear recent emojis")
        self._clear_recent_btn.clicked.connect(self._on_clear_recent)
        self._clear_recent_btn.setVisible(False)
        bar_row.addWidget(self._clear_recent_btn, 0, Qt.AlignVCenter)
        lay.addLayout(bar_row)

        self._scroll = QScrollArea()
        self._scroll.setWidgetResizable(True)
        self._scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setFocusPolicy(Qt.NoFocus)
        self._scroll.verticalScrollBar().valueChanged.connect(self._on_scroll_changed)
        lay.addWidget(self._scroll, 1)

        self._sync_cats()

    def _sync_cats(self) -> None:
        for cat, btn in self._cat_btns.items():
            btn.setProperty("active", "true" if cat == self._category else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)
        self._clear_recent_btn.setVisible(
            self._category == "Recent" and bool(self.config.recent_emojis)
        )

    def _on_clear_recent(self) -> None:
        self.config.clear_recent_emojis()
        self._sync_cats()
        self.refresh(self._query)
        self.toast_requested.emit("Cleared recent emojis")

    def _set_category(self, cat: str) -> None:
        self._category = cat
        self._sync_cats()
        if cat in self._cat_btns:
            self._cat_bar.ensure_widget_visible(self._cat_btns[cat])
        self.refresh(self._query)

    def set_query(self, query: str) -> None:
        self._query = query
        self.refresh(query)

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        self._sync_cats()
        q = self._query.strip().lower()

        if q:
            tokens = q.split()
            items = [
                (e, kw)
                for e, kw, cat_l in self._indexed_items
                if q == e or all(t in kw.lower() or t in cat_l for t in tokens)
            ]
        elif self._category == "Recent":
            items = [
                (e, self._name_by_emoji.get(e, "recent"))
                for e in self.config.recent_emojis
            ]
        elif self._category == "All":
            recent_set = set(self.config.recent_emojis[:8])
            recent_pairs = [
                (e, self._name_by_emoji.get(e, "recent"))
                for e in self.config.recent_emojis[:8]
            ]
            rest = [(e, kw) for e, kw in self._all_items if e not in recent_set]
            items = recent_pairs + rest
        else:
            items = list(EMOJI_CATEGORIES.get(self._category, []))

        self._tile_map.clear()
        self._tile_list.clear()
        self._kb_idx = 0
        self._pending_items = items
        self._rendered_count = 0

        host = QWidget()
        grid = QGridLayout(host)
        grid.setContentsMargins(0, 2, 4, 6)
        grid.setHorizontalSpacing(5)
        grid.setVerticalSpacing(5)
        grid.setAlignment(Qt.AlignTop | Qt.AlignHCenter)
        self._grid_host = host
        self._grid = grid

        if not items:
            lbl = QLabel(
                "No recent emojis yet — click any emoji to insert!"
                if self._category == "Recent" and not q
                else "No matching emojis"
            )
            lbl.setStyleSheet("color: #858892; padding: 36px 12px;")
            lbl.setAlignment(Qt.AlignCenter)
            grid.addWidget(lbl, 0, 0, 1, self.COLS)
            self._scroll.setWidget(host)
            return

        self._append_emoji_batch(self.PAGE_SIZE)
        self._scroll.setWidget(host)
        self._scroll.verticalScrollBar().setValue(0)

    def _append_emoji_batch(self, count: int) -> int:
        if self._grid is None or not _is_alive(self._grid_host):
            return 0
        start = self._rendered_count
        end = min(len(self._pending_items), start + count)
        if start >= end:
            return 0

        self._grid_host.setUpdatesEnabled(False)
        try:
            for idx in range(start, end):
                emoji, kw = self._pending_items[idx]
                btn = _HoverTileButton(hint=kw, value=emoji)
                btn.setObjectName("EmojiTile")
                btn.setFixedSize(42, 44)
                btn.setCursor(Qt.PointingHandCursor)
                btn.setFocusPolicy(Qt.NoFocus)
                nice_name = kw.split()[0].capitalize() if kw else "Emoji"
                btn.setToolTip(f"{nice_name}  ({kw})")

                cached = self.media.request_emoji(emoji)
                if cached:
                    self._apply_png_icon(btn, str(cached))
                else:
                    btn.setText(nice_name[:3])

                btn.picked.connect(self._on_pick)
                btn.hovered.connect(self.hover_hint.emit)
                self._tile_map[emoji] = btn
                self._tile_list.append(btn)
                self._grid.addWidget(btn, idx // self.COLS, idx % self.COLS)

            self._rendered_count = end
            rows = (self._rendered_count + self.COLS - 1) // self.COLS
            self._grid_host.setMinimumHeight(rows * (44 + 5) + 10)
        finally:
            self._grid_host.setUpdatesEnabled(True)
        if start == 0 and self._tile_list:
            self._apply_kb_focus(0, emit_hint=False)
        return end - start

    def _apply_kb_focus(self, new_idx: int, emit_hint: bool = True) -> None:
        if not self._tile_list:
            return
        new_idx = max(0, min(new_idx, len(self._pending_items) - 1))
        while new_idx >= len(self._tile_list) and self._append_emoji_batch(self.PAGE_SIZE) > 0:
            pass
        if new_idx >= len(self._tile_list):
            new_idx = len(self._tile_list) - 1
        if 0 <= self._kb_idx < len(self._tile_list) and _is_alive(self._tile_list[self._kb_idx]):
            old = self._tile_list[self._kb_idx]
            old.setProperty("kbFocused", "false")
            old.style().unpolish(old)
            old.style().polish(old)
        self._kb_idx = new_idx
        cur = self._tile_list[self._kb_idx]
        if _is_alive(cur):
            cur.setProperty("kbFocused", "true")
            cur.style().unpolish(cur)
            cur.style().polish(cur)
            self._scroll.ensureWidgetVisible(cur, 12, 18)
            if emit_hint:
                _, kw = self._pending_items[self._kb_idx]
                self.hover_hint.emit(kw)

    def move_selection(self, dc: int, dr: int) -> bool:
        if not self._pending_items:
            return False
        self._apply_kb_focus(self._kb_idx + dc + dr * self.COLS)
        return True

    def activate_current(self) -> bool:
        if 0 <= self._kb_idx < len(self._pending_items):
            em, _ = self._pending_items[self._kb_idx]
            self._on_pick(em)
            return True
        return False

    def _on_scroll_changed(self, value: int) -> None:
        sb = self._scroll.verticalScrollBar()
        if sb.maximum() > 0 and value >= sb.maximum() - 160:
            self._append_emoji_batch(self.PAGE_SIZE)

    @staticmethod
    def _apply_png_icon(btn: QPushButton, path: str) -> None:
        if not _is_alive(btn):
            return
        ico = _EMOJI_ICON_CACHE.get(path)
        if ico is not None:
            btn.setText("")
            btn.setIcon(ico)
            btn.setIconSize(QSize(26, 26))

    def _on_emoji_png_ready(self, emoji: str, path: str) -> None:
        btn = self._tile_map.get(emoji)
        if _is_alive(btn):
            self._apply_png_icon(btn, path)

    def _on_pick(self, emoji: str) -> None:
        self.config.record_recent("emojis", emoji)
        self.insert_requested.emit(emoji)


class _ModernGifTile(QWidget):
    """Sleek full-bleed rounded GIF tile (cover-cropped, CacheNone memory-safe, hover scrim)."""

    clicked = pyqtSignal(object)
    favorite_toggled = pyqtSignal(object)

    def __init__(
        self,
        entry: GifEntry,
        is_fav: bool,
        local_path: Optional[Path],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.entry = entry
        self._is_fav = is_fav
        self._hovered = False
        self._kb_focused = False
        self._star_hovered = False
        self._movie: Optional[QMovie] = None
        self._gif_path: str = ""
        self._still_pix: Optional[QPixmap] = None
        self._active = False

        self.setCursor(Qt.PointingHandCursor)
        self.setMouseTracking(True)
        self.setFixedHeight(114)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
        self.setToolTip(entry.title)

        if local_path:
            self.set_gif_file(str(local_path))

    def _star_rect(self) -> QRectF:
        return QRectF(self.width() - 31.0, 7.0, 24.0, 24.0)

    def _ensure_movie(self) -> None:
        if self._movie is not None or not self._gif_path or not _is_alive(self):
            return
        movie = QMovie(self._gif_path, parent=self)
        if not movie.isValid():
            movie.deleteLater()
            return
        # CacheNone avoids decoding every frame into ARGB RAM (~50x-100x lower memory!)
        movie.setCacheMode(QMovie.CacheNone)
        movie.frameChanged.connect(self._on_frame)
        self._movie = movie

    def set_gif_file(self, path: str) -> None:
        if not _is_alive(self):
            return
        self._gif_path = path
        self.destroy_movie()
        movie = QMovie(path, parent=self)
        if not movie.isValid():
            movie.deleteLater()
            self.update()
            return
        movie.setCacheMode(QMovie.CacheNone)
        movie.jumpToFrame(0)
        first = movie.currentPixmap()
        if not first.isNull():
            self._still_pix = first.scaled(
                220, 140, Qt.KeepAspectRatioByExpanding, Qt.SmoothTransformation
            )
        if self._active:
            movie.frameChanged.connect(self._on_frame)
            self._movie = movie
            movie.start()
        else:
            # Close QMovie FD immediately when inactive/offscreen (zero idle FD leaks!)
            movie.stop()
            movie.setFileName("")
            movie.deleteLater()
        self.update()

    def _on_frame(self) -> None:
        if _is_alive(self):
            self.update()

    def set_playing(self, playing: bool) -> None:
        self._active = playing
        if playing:
            self._ensure_movie()
            if self._movie and self._movie.state() != QMovie.Running:
                self._movie.start()
        else:
            # Fully destroy QMovie when offscreen/hidden so file descriptors aren't held open
            self.destroy_movie()

    def stop_movie(self) -> None:
        self.set_playing(False)

    def destroy_movie(self) -> None:
        """Fully release QMovie buffers and file handle to prevent RAM retention."""
        if self._movie is not None:
            try:
                self._movie.frameChanged.disconnect(self._on_frame)
            except Exception:
                pass
            self._movie.stop()
            self._movie.setFileName("")
            self._movie.deleteLater()
            self._movie = None

    def set_favorite(self, is_fav: bool) -> None:
        if self._is_fav != is_fav:
            self._is_fav = is_fav
            self.update()

    def set_kb_focused(self, focused: bool) -> None:
        if self._kb_focused != focused:
            self._kb_focused = focused
            self.update()

    def enterEvent(self, event) -> None:
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:
        self._hovered = False
        self._star_hovered = False
        self.update()
        super().leaveEvent(event)

    def mouseMoveEvent(self, event) -> None:
        in_star = self._star_rect().contains(QPointF(event.pos()))
        if in_star != self._star_hovered:
            self._star_hovered = in_star
            self.update()
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:
        if event.button() == Qt.LeftButton and self.rect().contains(event.pos()):
            if self._star_rect().contains(QPointF(event.pos())):
                self.favorite_toggled.emit(self.entry)
            else:
                self.clicked.emit(self.entry)
            event.accept()
            return
        super().mouseReleaseEvent(event)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)

        rect = QRectF(0.75, 0.75, self.width() - 1.5, self.height() - 1.5)
        clip = QPainterPath()
        clip.addRoundedRect(rect, 11.0, 11.0)

        p.save()
        p.setClipPath(clip)

        p.fillRect(rect, QColor("#252629"))

        pix = self._movie.currentPixmap() if self._movie else (self._still_pix or QPixmap())
        if not pix.isNull():
            scaled = pix.scaled(
                self.width(),
                self.height(),
                Qt.KeepAspectRatioByExpanding,
                Qt.SmoothTransformation,
            )
            sx = (scaled.width() - self.width()) // 2
            sy = (scaled.height() - self.height()) // 2
            p.drawPixmap(0, 0, scaled, sx, sy, self.width(), self.height())
        elif not (self._hovered or self._kb_focused):
            p.setPen(QColor("#8E9098"))
            font = QFont(p.font())
            font.setPixelSize(11)
            p.setFont(font)
            p.drawText(rect, Qt.AlignCenter, self.entry.title[:18])

        if self._hovered or self._kb_focused:
            scrim_h = 42.0
            scrim = QLinearGradient(0, self.height() - scrim_h, 0, self.height())
            scrim.setColorAt(0.0, QColor(12, 12, 16, 0))
            scrim.setColorAt(1.0, QColor(10, 10, 14, 228))
            p.fillRect(QRectF(0.0, self.height() - scrim_h, self.width(), scrim_h), scrim)

            p.setPen(QColor("#F8FAFC"))
            font = QFont(p.font())
            font.setPixelSize(11)
            font.setWeight(QFont.DemiBold)
            p.setFont(font)
            text_rect = QRectF(9.0, self.height() - 24.0, self.width() - 18.0, 18.0)
            p.drawText(text_rect, Qt.AlignLeft | Qt.AlignVCenter, self.entry.title[:22])

        if self._is_fav or self._hovered or self._kb_focused:
            sr = self._star_rect()
            bg_alpha = 215 if self._star_hovered else 170
            p.setPen(QPen(QColor(255, 255, 255, 62), 1.0))
            p.setBrush(QColor(20, 21, 24, bg_alpha))
            p.drawEllipse(sr)

            icon_name = "star_filled" if self._is_fav else "star"
            icon_color = PIN_GOLD if self._is_fav else "#F4F4F6"
            spix = render_svg_pixmap(icon_name, icon_color, 13)
            ix = int(sr.center().x() - 6.5)
            iy = int(sr.center().y() - 6.5)
            p.drawPixmap(ix, iy, spix)

        p.restore()

        if self._hovered or self._kb_focused:
            p.setPen(QPen(QColor(ACCENT), 2.0))
        else:
            p.setPen(QPen(QColor(255, 255, 255, 42), 1.0))
        p.drawPath(clip)
        p.end()


class GifTab(QWidget):
    """Modern full-bleed GIF picker: keyless search + 10-by-10 scroll + History + viewport-only animation."""

    paste_url_requested = pyqtSignal(str)
    paste_image_requested = pyqtSignal(str)
    open_settings_requested = pyqtSignal()
    toast_requested = pyqtSignal(str)

    PAGE_SIZE = 10

    def __init__(
        self, config: ClipFloatConfig, media: MediaLoader, parent: QWidget | None = None
    ) -> None:
        super().__init__(parent)
        self.config = config
        self.media = media
        self._mode = "browse"
        self._query = ""
        self._search_req_id = 0
        self._pool: List[GifEntry] = []
        self._seen_urls: set[str] = set()
        self._rendered_count = 0
        self._remote_page = 0
        self._remote_cursor = ""
        self._has_more_remote = True
        self._fetching_remote = False
        self._remote_error = ""
        self._tiles_by_url: Dict[str, List[_ModernGifTile]] = {}
        self._all_tiles: List[_ModernGifTile] = []
        self._kb_idx = 0
        self._playing = False

        self._grid_host: Optional[QWidget] = None
        self._grid_wrap: Optional[QWidget] = None
        self._grid: Optional[QGridLayout] = None
        self._status_lbl: Optional[QLabel] = None
        self._load_more_btn: Optional[QPushButton] = None

        self._search_timer = QTimer(self)
        self._search_timer.setSingleShot(True)
        self._search_timer.timeout.connect(self._start_fresh_search)

        self.media.gif_file_ready.connect(self._on_gif_file_ready)
        self.media.gif_search_page_ready.connect(self._on_remote_page_ready)
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        top = QHBoxLayout()
        top.setContentsMargins(0, 0, 0, 0)
        top.setSpacing(6)

        self._browse_btn = QPushButton("Discover")
        self._browse_btn.setObjectName("FilterPill")
        self._browse_btn.setStyleSheet("padding: 2px 9px;")
        self._browse_btn.setCursor(Qt.PointingHandCursor)
        self._browse_btn.setFocusPolicy(Qt.NoFocus)
        self._browse_btn.clicked.connect(lambda: self._set_mode("browse"))
        top.addWidget(self._browse_btn)

        self._hist_btn = QPushButton("History")
        self._hist_btn.setObjectName("FilterPill")
        self._hist_btn.setStyleSheet("padding: 2px 9px;")
        self._hist_btn.setCursor(Qt.PointingHandCursor)
        self._hist_btn.setFocusPolicy(Qt.NoFocus)
        self._hist_btn.clicked.connect(lambda: self._set_mode("history"))
        top.addWidget(self._hist_btn)

        self._fav_btn = QPushButton("Favorites")
        self._fav_btn.setObjectName("FilterPill")
        self._fav_btn.setStyleSheet("padding: 2px 9px;")
        self._fav_btn.setCursor(Qt.PointingHandCursor)
        self._fav_btn.setFocusPolicy(Qt.NoFocus)
        self._fav_btn.clicked.connect(lambda: self._set_mode("favorites"))
        top.addWidget(self._fav_btn)

        top.addStretch(1)

        self._clear_hist_btn = QPushButton("Clear")
        self._clear_hist_btn.setObjectName("ChipBtn")
        self._clear_hist_btn.setFixedHeight(23)
        self._clear_hist_btn.setStyleSheet("padding: 2px 8px; border-radius: 7px; font-size: 11px;")
        self._clear_hist_btn.setCursor(Qt.PointingHandCursor)
        self._clear_hist_btn.setFocusPolicy(Qt.NoFocus)
        self._clear_hist_btn.setToolTip("Clear GIF history")
        self._clear_hist_btn.clicked.connect(self._on_clear_history)
        self._clear_hist_btn.setVisible(False)
        top.addWidget(self._clear_hist_btn)

        self._paste_mode_btn = QPushButton("URL")
        self._paste_mode_btn.setObjectName("SecondaryBtn")
        self._paste_mode_btn.setFixedHeight(23)
        self._paste_mode_btn.setStyleSheet("padding: 2px 9px; border-radius: 7px; font-size: 11px;")
        self._paste_mode_btn.setCursor(Qt.PointingHandCursor)
        self._paste_mode_btn.setFocusPolicy(Qt.NoFocus)
        self._paste_mode_btn.setToolTip(
            "URL mode pastes the GIF link (native Discord embed) · IMG mode pastes image frame"
        )
        self._paste_mode_btn.clicked.connect(self._toggle_paste_mode)
        top.addWidget(self._paste_mode_btn)

        self._add_btn = QPushButton()
        self._add_btn.setObjectName("CardActionBtn")
        self._add_btn.setStyleSheet(
            "min-width: 24px; max-width: 24px; min-height: 23px; max-height: 23px; border-radius: 7px;"
        )
        self._add_btn.setIcon(svg_icon("plus", "#E5E5E5", 13))
        self._add_btn.setIconSize(QSize(13, 13))
        self._add_btn.setToolTip("Add a custom GIF URL to Favorites")
        self._add_btn.setCursor(Qt.PointingHandCursor)
        self._add_btn.setFocusPolicy(Qt.NoFocus)
        self._add_btn.clicked.connect(self._toggle_add_bar)
        top.addWidget(self._add_btn)

        lay.addLayout(top)

        self._add_bar = QFrame()
        self._add_bar.setObjectName("SettingsSection")
        self._add_bar.setVisible(False)
        ab = QHBoxLayout(self._add_bar)
        ab.setContentsMargins(8, 8, 8, 8)
        ab.setSpacing(6)
        self._add_url = QLineEdit()
        self._add_url.setObjectName("DrawerInput")
        self._add_url.setPlaceholderText("URL")
        ab.addWidget(self._add_url, 2)
        self._add_title = QLineEdit()
        self._add_title.setObjectName("DrawerInput")
        self._add_title.setPlaceholderText("Name")
        ab.addWidget(self._add_title, 2)
        save_btn = QPushButton("Save")
        save_btn.setObjectName("WhiteChipBtn")
        save_btn.setCursor(Qt.PointingHandCursor)
        save_btn.clicked.connect(self._save_custom_gif)
        ab.addWidget(save_btn)
        lay.addWidget(self._add_bar)

        self._scroll = QScrollArea()
        self._scroll.setWidgetResizable(True)
        self._scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setFocusPolicy(Qt.NoFocus)
        self._scroll.verticalScrollBar().valueChanged.connect(self._on_scroll_changed)
        lay.addWidget(self._scroll, 1)

        self._api_link = QPushButton("Live search active · Optional: add KLIPY / GIPHY API key →")
        self._api_link.setCursor(Qt.PointingHandCursor)
        self._api_link.setFocusPolicy(Qt.NoFocus)
        self._api_link.setStyleSheet(
            "QPushButton { background: transparent; border: none; color: #B4B6BE; "
            "font-size: 11px; text-align: left; padding: 1px 2px 2px 2px; }"
            "QPushButton:hover { color: #6ACCFB; }"
        )
        self._api_link.clicked.connect(self.open_settings_requested.emit)
        lay.addWidget(self._api_link)

        self._sync_controls()

    def set_animations_active(self, active: bool) -> None:
        """Pause all GIF animations when hidden; only animate visible tiles when active."""
        self._playing = active
        self._sync_visible_movies()

    def _sync_visible_movies(self) -> None:
        """Viewport-only GIF animation: off-screen tiles stay paused to keep CPU & RAM minimal."""
        if not self._playing:
            for tile in self._all_tiles:
                if _is_alive(tile):
                    tile.set_playing(False)
            return

        sb = self._scroll.verticalScrollBar()
        vp_h = max(360, self._scroll.viewport().height())
        vis_top = sb.value() - 120
        vis_bot = sb.value() + vp_h + 120

        for idx, tile in enumerate(self._all_tiles):
            if not _is_alive(tile):
                continue
            row = idx // 2
            tile_top = row * (114 + 8)
            tile_bot = tile_top + 114
            in_view = (tile_bot >= vis_top) and (tile_top <= vis_bot)
            tile.set_playing(in_view)

    def _sync_controls(self) -> None:
        self._browse_btn.setProperty("active", "true" if self._mode == "browse" else "false")
        self._hist_btn.setProperty("active", "true" if self._mode == "history" else "false")
        self._fav_btn.setProperty("active", "true" if self._mode == "favorites" else "false")
        hist_cnt = len(self.config.recent_gifs)
        fav_cnt = len(self.config.favorite_gifs)
        show_clear = self._mode == "history" and hist_cnt > 0
        if show_clear:
            self._hist_btn.setText(f"Hist ({hist_cnt})")
        else:
            self._hist_btn.setText(f"History ({hist_cnt})" if hist_cnt else "History")
        self._fav_btn.setText(f"Favs ({fav_cnt})" if fav_cnt else "Favorites")
        for b in (self._browse_btn, self._hist_btn, self._fav_btn):
            b.style().unpolish(b)
            b.style().polish(b)
        self._clear_hist_btn.setVisible(show_clear)
        self._paste_mode_btn.setText(
            "URL" if self.config.gif_paste_mode == "url" else "IMG"
        )
        self._api_link.setVisible(
            self._mode == "browse" and not self.config.gif_api_key.strip()
        )

    def _set_mode(self, mode: str) -> None:
        self._mode = mode
        self._sync_controls()
        self.refresh(self._query)

    def _on_clear_history(self) -> None:
        self.config.clear_recent_gifs()
        self._sync_controls()
        self._reset_view()
        self.toast_requested.emit("Cleared GIF history")

    def _toggle_paste_mode(self) -> None:
        self.config.gif_paste_mode = "image" if self.config.gif_paste_mode == "url" else "url"
        self.config.save()
        self._sync_controls()
        self.toast_requested.emit(
            "GIFs paste as Discord URL"
            if self.config.gif_paste_mode == "url"
            else "GIFs paste as image"
        )

    def _toggle_add_bar(self) -> None:
        self._add_bar.setVisible(not self._add_bar.isVisible())
        if self._add_bar.isVisible():
            self._add_url.setFocus()

    def _save_custom_gif(self) -> None:
        url = self._add_url.text().strip()
        if not url.startswith(("http://", "https://", "/")):
            self.toast_requested.emit("Enter a valid http(s) GIF URL")
            return
        title = self._add_title.text().strip() or "Custom GIF"
        entry = GifEntry(
            id=f"fav-{hashlib.sha1(url.encode('utf-8')).hexdigest()[:12]}",
            title=title[:32],
            preview_url=url,
            full_url=url,
            tags=title.lower(),
        )
        self.config.favorite_gifs = [
            g for g in self.config.favorite_gifs if g.get("full_url") != url
        ]
        self.config.favorite_gifs.insert(0, entry.to_dict())
        self.config.save()
        self._add_url.clear()
        self._add_title.clear()
        self._add_bar.setVisible(False)
        self._set_mode("favorites")
        self.toast_requested.emit("Saved to Favorite GIFs")

    def set_query(self, query: str) -> None:
        self._query = query
        if self._mode == "browse":
            self._search_timer.start(320)
        else:
            self._reset_view()

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        self._sync_controls()
        self._reset_view()

    def _start_fresh_search(self) -> None:
        if self._mode == "browse":
            self._reset_view()

    def _favorite_urls(self) -> set[str]:
        return {str(g.get("full_url", "")) for g in self.config.favorite_gifs}

    def _reset_view(self) -> None:
        for old_tile in self._all_tiles:
            if _is_alive(old_tile):
                old_tile.destroy_movie()
        self._all_tiles.clear()
        self._kb_idx = 0
        self._tiles_by_url.clear()
        self._pool.clear()
        self._seen_urls.clear()
        self._rendered_count = 0
        self._remote_page = 0
        self._remote_cursor = ""
        self._has_more_remote = self._mode == "browse"
        self._fetching_remote = False
        self._remote_error = ""
        self._search_req_id += 1

        host = QWidget()
        host.setMinimumWidth(0)
        vlay = QVBoxLayout(host)
        vlay.setContentsMargins(0, 2, 6, 8)
        vlay.setSpacing(8)

        grid_wrap = QWidget()
        grid = QGridLayout(grid_wrap)
        grid.setContentsMargins(0, 0, 0, 0)
        grid.setHorizontalSpacing(8)
        grid.setVerticalSpacing(8)
        grid.setAlignment(Qt.AlignTop)
        vlay.addWidget(grid_wrap)

        status_lbl = QLabel("")
        status_lbl.setWordWrap(True)
        status_lbl.setAlignment(Qt.AlignCenter)
        status_lbl.setStyleSheet("color: #858892; font-size: 11px; padding: 10px 8px;")
        status_lbl.setVisible(False)
        vlay.addWidget(status_lbl)

        load_more_btn = QPushButton("Load 10 more GIFs")
        load_more_btn.setObjectName("WhiteBtn")
        load_more_btn.setCursor(Qt.PointingHandCursor)
        load_more_btn.setFocusPolicy(Qt.NoFocus)
        load_more_btn.setVisible(False)
        load_more_btn.clicked.connect(self.load_more_batch)
        vlay.addWidget(load_more_btn)

        vlay.addStretch(1)

        self._grid_host = host
        self._grid_wrap = grid_wrap
        self._grid = grid
        self._status_lbl = status_lbl
        self._load_more_btn = load_more_btn
        self._scroll.setWidget(host)
        self._scroll.verticalScrollBar().setValue(0)

        q = self._query.strip().lower()

        if self._mode == "favorites":
            entries = [GifEntry.from_dict(g) for g in self.config.favorite_gifs]
            if q:
                entries = [e for e in entries if q in e.title.lower() or q in e.tags.lower()]
            self._enqueue_entries(entries)
            if not self._pool:
                self._show_status(
                    "No favorite GIFs yet — hover any GIF and click ★ or press + to add a URL"
                )
            else:
                self._append_batch(self.PAGE_SIZE)
            return

        if self._mode == "history":
            entries = [GifEntry.from_dict(g) for g in self.config.recent_gifs]
            if q:
                entries = [e for e in entries if q in e.title.lower() or q in e.tags.lower()]
            self._enqueue_entries(entries)
            if not self._pool:
                self._show_status(
                    "No GIF history yet — GIFs you insert from Discover or Search show up here"
                )
            else:
                self._append_batch(self.PAGE_SIZE)
            return

        if not q and not self.config.gif_api_key.strip():
            self._enqueue_entries(list(STARTER_GIFS))
            self._append_batch(self.PAGE_SIZE)
            self._update_footer_controls()
        else:
            self._show_status(f"Searching GIFs for “{self._query.strip()}”…" if q else "Loading GIFs…")
            self._fetch_next_remote_page()

    def _enqueue_entries(self, entries: List[GifEntry]) -> int:
        added = 0
        for e in entries:
            key = e.full_url or e.preview_url
            if not key or key in self._seen_urls:
                continue
            self._seen_urls.add(key)
            self._pool.append(e)
            added += 1
        return added

    def _append_batch(self, count: int) -> int:
        if self._grid is None or not _is_alive(self._grid_host):
            return 0
        fav_urls = self._favorite_urls()
        start = self._rendered_count
        end = min(len(self._pool), start + count)
        added = 0
        for idx in range(start, end):
            entry = self._pool[idx]
            local = self.media.request_gif_file(entry.preview_url)
            tile = _ModernGifTile(entry, entry.full_url in fav_urls, local)
            tile.clicked.connect(self._on_tile_clicked)
            tile.favorite_toggled.connect(self._on_toggle_fav)
            self._tiles_by_url.setdefault(entry.preview_url, []).append(tile)
            self._all_tiles.append(tile)
            self._grid.addWidget(tile, idx // 2, idx % 2)
            added += 1
        self._rendered_count = end
        if self._grid_wrap and _is_alive(self._grid_wrap):
            rows = (self._rendered_count + 1) // 2
            self._grid_wrap.setMinimumHeight(rows * (114 + 8) if rows else 0)
        self._sync_visible_movies()
        self._update_footer_controls()
        if start == 0 and self._all_tiles:
            self._apply_kb_focus(0)
        return added

    def _apply_kb_focus(self, new_idx: int) -> None:
        if not self._all_tiles:
            return
        if new_idx >= len(self._all_tiles):
            self.load_more_batch()
        new_idx = max(0, min(new_idx, len(self._all_tiles) - 1))
        if 0 <= self._kb_idx < len(self._all_tiles) and _is_alive(self._all_tiles[self._kb_idx]):
            self._all_tiles[self._kb_idx].set_kb_focused(False)
        self._kb_idx = new_idx
        cur = self._all_tiles[self._kb_idx]
        if _is_alive(cur):
            cur.set_kb_focused(True)
            self._scroll.ensureWidgetVisible(cur, 12, 24)

    def move_selection(self, dc: int, dr: int) -> bool:
        if not self._all_tiles:
            return False
        self._apply_kb_focus(self._kb_idx + dc + dr * 2)
        return True

    def activate_current(self) -> bool:
        if 0 <= self._kb_idx < len(self._all_tiles) and _is_alive(self._all_tiles[self._kb_idx]):
            self._on_tile_clicked(self._all_tiles[self._kb_idx].entry)
            return True
        return False

    def _show_status(self, msg: str) -> None:
        if self._status_lbl and _is_alive(self._status_lbl):
            self._status_lbl.setText(msg)
            self._status_lbl.setVisible(bool(msg))

    def _update_footer_controls(self) -> None:
        if not self._status_lbl or not _is_alive(self._status_lbl):
            return
        has_buffered = self._rendered_count < len(self._pool)
        can_load_more = has_buffered or (self._mode == "browse" and self._has_more_remote)

        if self._fetching_remote:
            self._show_status("Loading 10 more GIFs…" if self._rendered_count > 0 else "Searching GIFs…")
            if self._load_more_btn and _is_alive(self._load_more_btn):
                self._load_more_btn.setVisible(False)
        elif self._rendered_count == 0 and self._remote_error:
            self._show_status(self._remote_error)
            if self._load_more_btn and _is_alive(self._load_more_btn):
                self._load_more_btn.setVisible(False)
        elif can_load_more and self._rendered_count > 0:
            self._show_status("")
            if self._load_more_btn and _is_alive(self._load_more_btn):
                self._load_more_btn.setVisible(True)
        else:
            if self._rendered_count > 0:
                self._show_status("")
            if self._load_more_btn and _is_alive(self._load_more_btn):
                self._load_more_btn.setVisible(False)

    def _fetch_next_remote_page(self) -> None:
        if self._fetching_remote or not self._has_more_remote or self._mode != "browse":
            return
        self._fetching_remote = True
        self._update_footer_controls()
        req_id = self._search_req_id
        page = self._remote_page
        self.media.request_gif_search(
            req_id,
            self.config.gif_provider,
            self.config.gif_api_key,
            self._query,
            page=page,
            cursor=self._remote_cursor,
            limit=self.PAGE_SIZE,
        )

    def _on_remote_page_ready(
        self,
        req_id: int,
        page: int,
        results: list,
        next_cursor: str,
        has_more: bool,
        err: str,
    ) -> None:
        if req_id != self._search_req_id or self._mode != "browse":
            return
        self._fetching_remote = False
        self._remote_page = page + 1
        self._remote_cursor = next_cursor
        self._has_more_remote = has_more
        self._remote_error = err

        added = self._enqueue_entries(results)
        if added > 0:
            self._append_batch(self.PAGE_SIZE)
        elif self._rendered_count == 0:
            q = self._query.strip().lower()
            local_matches = [
                e for e in STARTER_GIFS if (not q or q in e.title.lower() or q in e.tags.lower())
            ]
            if local_matches:
                self._enqueue_entries(local_matches)
                self._append_batch(self.PAGE_SIZE)
            else:
                self._show_status(err or f"No GIFs found for “{self._query.strip()}”")
        elif has_more and not err:
            self._fetch_next_remote_page()
            return

        self._update_footer_controls()

    def _on_scroll_changed(self, value: int) -> None:
        self._sync_visible_movies()
        sb = self._scroll.verticalScrollBar()
        if sb.maximum() > 0 and value >= sb.maximum() - 120:
            self.load_more_batch()

    def load_more_batch(self) -> None:
        """Append 10 more GIFs from buffer, or fetch the next remote page on scroll."""
        if self._rendered_count < len(self._pool):
            self._append_batch(self.PAGE_SIZE)
            if (
                self._mode == "browse"
                and (len(self._pool) - self._rendered_count) < self.PAGE_SIZE
                and self._has_more_remote
                and not self._fetching_remote
            ):
                self._fetch_next_remote_page()
        elif self._mode == "browse" and self._has_more_remote and not self._fetching_remote:
            self._fetch_next_remote_page()

    def _on_gif_file_ready(self, url: str, path: str) -> None:
        for tile in self._tiles_by_url.get(url, []):
            if _is_alive(tile):
                tile.set_gif_file(path)
        self._sync_visible_movies()

    def _on_toggle_fav(self, entry: GifEntry) -> None:
        exists = any(g.get("full_url") == entry.full_url for g in self.config.favorite_gifs)
        if exists:
            self.config.favorite_gifs = [
                g for g in self.config.favorite_gifs if g.get("full_url") != entry.full_url
            ]
            is_fav = False
            self.toast_requested.emit("Removed from Favorites")
        else:
            self.config.favorite_gifs.insert(0, entry.to_dict())
            is_fav = True
            self.toast_requested.emit("Added to Favorites")
        self.config.save()
        self._sync_controls()

        if self._mode == "favorites":
            self._reset_view()
        else:
            for tile in self._all_tiles:
                if _is_alive(tile) and tile.entry.full_url == entry.full_url:
                    tile.set_favorite(is_fav)

    def _on_tile_clicked(self, entry: GifEntry) -> None:
        self.config.record_recent_gif(entry.to_dict())
        self._sync_controls()
        if self.config.gif_paste_mode == "image":
            cached = self.media.get_cached_gif_path(entry.preview_url)
            if cached:
                self.paste_image_requested.emit(str(cached))
                return
        self.paste_url_requested.emit(entry.full_url)


class KaomojiTab(QWidget):
    """Categorized & fully searchable Kaomoji, Multi-line ASCII Art & Banner picker (194+ items)."""

    insert_requested = pyqtSignal(str)
    hover_hint = pyqtSignal(str)
    toast_requested = pyqtSignal(str)

    def __init__(self, config: ClipFloatConfig, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self._category = "All"
        self._query = ""
        # Precompute (art, keywords, category_lower) so search matches tags, category, AND text
        self._indexed_items: List[Tuple[str, str, str]] = [
            (art, kw, cat.lower())
            for cat, items in KAOMOJI_CATEGORIES.items()
            for art, kw in items
        ]
        self._all_items: List[Tuple[str, str]] = [(a, kw) for a, kw, _ in self._indexed_items]
        self._kw_by_art: Dict[str, str] = {a: kw for a, kw in self._all_items}
        self._rendered_items: List[Tuple[str, str, QPushButton]] = []
        self._kb_idx = 0
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        bar_row = QHBoxLayout()
        bar_row.setContentsMargins(0, 0, 0, 0)
        bar_row.setSpacing(6)

        self._cat_bar = HorizontalPillBar()
        self._cat_bar._lay.setSpacing(5)
        self._cat_btns: Dict[str, QPushButton] = {}
        for cat in ("All", "Recent", *KAOMOJI_CATEGORIES.keys()):
            btn = QPushButton(cat)
            btn.setObjectName("FilterPill")
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.clicked.connect(lambda _c, c=cat: self._set_category(c))
            self._cat_btns[cat] = btn
            self._cat_bar.add_widget(btn)
        bar_row.addWidget(self._cat_bar, 1)

        self._clear_recent_btn = QPushButton("Clear")
        self._clear_recent_btn.setObjectName("ChipBtn")
        self._clear_recent_btn.setFixedHeight(22)
        self._clear_recent_btn.setStyleSheet("padding: 1px 8px; border-radius: 7px; font-size: 11px;")
        self._clear_recent_btn.setCursor(Qt.PointingHandCursor)
        self._clear_recent_btn.setFocusPolicy(Qt.NoFocus)
        self._clear_recent_btn.setToolTip("Clear recent kaomojis")
        self._clear_recent_btn.clicked.connect(self._on_clear_recent)
        self._clear_recent_btn.setVisible(False)
        bar_row.addWidget(self._clear_recent_btn, 0, Qt.AlignVCenter)
        lay.addLayout(bar_row)

        self._scroll = QScrollArea()
        self._scroll.setWidgetResizable(True)
        self._scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setFocusPolicy(Qt.NoFocus)
        lay.addWidget(self._scroll, 1)
        self._sync_cats()

    def _sync_cats(self) -> None:
        for cat, btn in self._cat_btns.items():
            btn.setProperty("active", "true" if cat == self._category else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)
        self._clear_recent_btn.setVisible(
            self._category == "Recent" and bool(self.config.recent_kaomojis)
        )

    def _on_clear_recent(self) -> None:
        self.config.clear_recent_kaomojis()
        self._sync_cats()
        self.refresh(self._query)
        self.toast_requested.emit("Cleared recent kaomojis")

    def _set_category(self, cat: str) -> None:
        self._category = cat
        self._sync_cats()
        if cat in self._cat_btns:
            self._cat_bar.ensure_widget_visible(self._cat_btns[cat])
        self.refresh(self._query)

    def set_query(self, query: str) -> None:
        self._query = query
        self.refresh(query)

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        self._sync_cats()
        q = self._query.strip().lower()

        if q:
            tokens = q.split()
            items = [
                (art, kw)
                for art, kw, cat_l in self._indexed_items
                if all(t in kw.lower() or t in cat_l or t in art.lower() for t in tokens)
            ]
        elif self._category == "Recent":
            items = [
                (k, self._kw_by_art.get(k, "recent"))
                for k in self.config.recent_kaomojis
            ]
        elif self._category == "All":
            items = self._all_items
        else:
            items = list(KAOMOJI_CATEGORIES.get(self._category, []))

        host = QWidget()
        grid = QGridLayout(host)
        grid.setContentsMargins(0, 3, 4, 8)
        grid.setHorizontalSpacing(8)
        grid.setVerticalSpacing(8)
        grid.setAlignment(Qt.AlignTop)

        self._rendered_items.clear()
        self._kb_idx = 0

        if not items:
            lbl = QLabel("No matching kaomojis or ASCII art")
            lbl.setAlignment(Qt.AlignCenter)
            lbl.setStyleSheet("color: #858892; padding: 36px 12px;")
            grid.addWidget(lbl, 0, 0, 1, 2)
            self._scroll.setWidget(host)
            return

        row = 0
        col = 0
        row_h = 0
        total_h = 14
        pending_pair: Optional[Tuple[_HoverTileButton, int]] = None

        def _flush_pair() -> None:
            nonlocal row, col, row_h, total_h, pending_pair
            if pending_pair is not None:
                row += 1
                col = 0
                total_h += row_h + 8
                row_h = 0
                pending_pair = None

        for art, kw in items:
            lines = art.splitlines() or [art]
            is_multiline = len(lines) > 1
            max_line = max(len(ln) for ln in lines)
            is_divider = (not is_multiline) and any(ch in art for ch in ("═", "─", "━", "▀", "▓", "«"))
            is_full_width = is_divider or (max_line > 19)

            if is_multiline:
                h = max(69, len(lines) * 14 + 16)
            else:
                h = 40

            btn = _HoverTileButton(hint=kw, text=art, value=art)
            btn.setObjectName("AsciiArtTile" if is_multiline else "KaomojiTile")
            btn.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.setToolTip(kw)
            btn.picked.connect(self._on_pick)
            btn.hovered.connect(self.hover_hint.emit)
            self._rendered_items.append((art, kw, btn))

            if is_full_width:
                _flush_pair()
                btn.setFixedHeight(h)
                grid.addWidget(btn, row, 0, 1, 2)
                row += 1
                total_h += h + 8
            else:
                if col == 0:
                    btn.setFixedHeight(h)
                    grid.addWidget(btn, row, 0)
                    pending_pair = (btn, h)
                    row_h = h
                    col = 1
                else:
                    # Match heights of the two side-by-side tiles in this row!
                    matched_h = max(row_h, h)
                    if pending_pair is not None:
                        pending_pair[0].setFixedHeight(matched_h)
                    btn.setFixedHeight(matched_h)
                    grid.addWidget(btn, row, 1)
                    row += 1
                    col = 0
                    total_h += matched_h + 8
                    row_h = 0
                    pending_pair = None

        _flush_pair()
        host.setMinimumHeight(total_h)
        self._scroll.setWidget(host)
        self._scroll.verticalScrollBar().setValue(0)
        if self._rendered_items:
            self._apply_kb_focus(0, emit_hint=False)

    def _apply_kb_focus(self, new_idx: int, emit_hint: bool = True) -> None:
        if not self._rendered_items:
            return
        new_idx = max(0, min(new_idx, len(self._rendered_items) - 1))
        if 0 <= self._kb_idx < len(self._rendered_items):
            old = self._rendered_items[self._kb_idx][2]
            if _is_alive(old):
                old.setProperty("kbFocused", "false")
                old.style().unpolish(old)
                old.style().polish(old)
        self._kb_idx = new_idx
        art, kw, cur = self._rendered_items[self._kb_idx]
        if _is_alive(cur):
            cur.setProperty("kbFocused", "true")
            cur.style().unpolish(cur)
            cur.style().polish(cur)
            self._scroll.ensureWidgetVisible(cur, 12, 20)
            if emit_hint:
                self.hover_hint.emit(kw)

    def move_selection(self, dc: int, dr: int) -> bool:
        if not self._rendered_items:
            return False
        step = dc if dc != 0 else (dr * 2 if abs(dr) == 1 else dr)
        if dr != 0 and len(self._rendered_items) > 1:
            # Step by 1 if current item is full-width, else by 2
            cur_art = self._rendered_items[self._kb_idx][0]
            lines = cur_art.splitlines() or [cur_art]
            if max(len(ln) for ln in lines) > 19:
                step = dr
        self._apply_kb_focus(self._kb_idx + step)
        return True

    def activate_current(self) -> bool:
        if 0 <= self._kb_idx < len(self._rendered_items):
            self._on_pick(self._rendered_items[self._kb_idx][0])
            return True
        return False

    def _on_pick(self, kao: str) -> None:
        self.config.record_recent("kaomojis", kao)
        self.insert_requested.emit(kao)


class SymbolsTab(QWidget):
    """Windows 11-style searchable symbol picker (7 symmetric columns)."""

    insert_requested = pyqtSignal(str)
    hover_hint = pyqtSignal(str)
    toast_requested = pyqtSignal(str)

    def __init__(self, config: ClipFloatConfig, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self._category = "All"
        self._query = ""
        self._indexed_items: List[Tuple[str, str, str]] = [
            (sym, name, cat.lower())
            for cat, items in SYMBOL_CATEGORIES.items()
            for sym, name in items
        ]
        self._all_items: List[Tuple[str, str]] = [(s, n) for s, n, _ in self._indexed_items]
        self._name_by_sym: Dict[str, str] = {s: n for s, n in self._all_items}
        self._rendered_syms: List[Tuple[str, str, QPushButton]] = []
        self._kb_idx = 0
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        bar_row = QHBoxLayout()
        bar_row.setContentsMargins(0, 0, 0, 0)
        bar_row.setSpacing(6)

        self._cat_bar = HorizontalPillBar()
        self._cat_bar._lay.setSpacing(3)
        self._cat_btns: Dict[str, QPushButton] = {}
        short_labels = {"Checks & UI": "UI", "Punctuation": "Punct"}
        for cat in ("All", "Recent", *SYMBOL_CATEGORIES.keys()):
            btn = QPushButton(short_labels.get(cat, cat))
            btn.setObjectName("FilterPill")
            btn.setStyleSheet("padding: 2px 5px;")
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.clicked.connect(lambda _c, c=cat: self._set_category(c))
            self._cat_btns[cat] = btn
            self._cat_bar.add_widget(btn)
        bar_row.addWidget(self._cat_bar, 1)

        self._clear_recent_btn = QPushButton("Clear")
        self._clear_recent_btn.setObjectName("ChipBtn")
        self._clear_recent_btn.setFixedHeight(22)
        self._clear_recent_btn.setStyleSheet("padding: 1px 8px; border-radius: 7px; font-size: 11px;")
        self._clear_recent_btn.setCursor(Qt.PointingHandCursor)
        self._clear_recent_btn.setFocusPolicy(Qt.NoFocus)
        self._clear_recent_btn.setToolTip("Clear recent symbols")
        self._clear_recent_btn.clicked.connect(self._on_clear_recent)
        self._clear_recent_btn.setVisible(False)
        bar_row.addWidget(self._clear_recent_btn, 0, Qt.AlignVCenter)
        lay.addLayout(bar_row)

        self._scroll = QScrollArea()
        self._scroll.setWidgetResizable(True)
        self._scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setFocusPolicy(Qt.NoFocus)
        lay.addWidget(self._scroll, 1)
        self._sync_cats()

    def _sync_cats(self) -> None:
        for cat, btn in self._cat_btns.items():
            btn.setProperty("active", "true" if cat == self._category else "false")
            btn.style().unpolish(btn)
            btn.style().polish(btn)
        self._clear_recent_btn.setVisible(
            self._category == "Recent" and bool(self.config.recent_symbols)
        )

    def _on_clear_recent(self) -> None:
        self.config.clear_recent_symbols()
        self._sync_cats()
        self.refresh(self._query)
        self.toast_requested.emit("Cleared recent symbols")

    def _set_category(self, cat: str) -> None:
        self._category = cat
        self._sync_cats()
        if cat in self._cat_btns:
            self._cat_bar.ensure_widget_visible(self._cat_btns[cat])
        self.refresh(self._query)

    def set_query(self, query: str) -> None:
        self._query = query
        self.refresh(query)

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        self._sync_cats()
        q = self._query.strip().lower()

        if q:
            tokens = q.split()
            items = [
                (s, n)
                for s, n, cat_l in self._indexed_items
                if q == s or all(t in n.lower() or t in cat_l for t in tokens)
            ]
        elif self._category == "Recent":
            items = [(s, self._name_by_sym.get(s, "recent")) for s in self.config.recent_symbols]
        elif self._category == "All":
            items = self._all_items
        else:
            items = list(SYMBOL_CATEGORIES.get(self._category, []))

        host = QWidget()
        grid = QGridLayout(host)
        grid.setContentsMargins(0, 4, 4, 8)
        grid.setHorizontalSpacing(6)
        grid.setVerticalSpacing(7)
        grid.setAlignment(Qt.AlignTop | Qt.AlignHCenter)

        cols = 7
        self._rendered_syms.clear()
        self._kb_idx = 0
        if not items:
            lbl = QLabel("No matching symbols")
            lbl.setAlignment(Qt.AlignCenter)
            lbl.setStyleSheet("color: #858892; padding: 36px 12px;")
            grid.addWidget(lbl, 0, 0, 1, cols)
            self._scroll.setWidget(host)
            return

        for idx, (sym, name) in enumerate(items):
            btn = _HoverTileButton(hint=name.title(), text=sym, value=sym)
            btn.setObjectName("SymbolTile")
            btn.setFixedSize(48, 50)
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.setToolTip(name.title())
            btn.picked.connect(self._on_pick)
            btn.hovered.connect(self.hover_hint.emit)
            self._rendered_syms.append((sym, name, btn))
            grid.addWidget(btn, idx // cols, idx % cols)

        rows = (len(items) + cols - 1) // cols
        host.setMinimumHeight(rows * (50 + 7) + 10)
        self._scroll.setWidget(host)
        self._scroll.verticalScrollBar().setValue(0)
        if self._rendered_syms:
            self._apply_kb_focus(0, emit_hint=False)

    def _apply_kb_focus(self, new_idx: int, emit_hint: bool = True) -> None:
        if not self._rendered_syms:
            return
        new_idx = max(0, min(new_idx, len(self._rendered_syms) - 1))
        if 0 <= self._kb_idx < len(self._rendered_syms):
            old = self._rendered_syms[self._kb_idx][2]
            if _is_alive(old):
                old.setProperty("kbFocused", "false")
                old.style().unpolish(old)
                old.style().polish(old)
        self._kb_idx = new_idx
        sym, name, cur = self._rendered_syms[self._kb_idx]
        if _is_alive(cur):
            cur.setProperty("kbFocused", "true")
            cur.style().unpolish(cur)
            cur.style().polish(cur)
            self._scroll.ensureWidgetVisible(cur, 12, 18)
            if emit_hint:
                self.hover_hint.emit(name.title())

    def move_selection(self, dc: int, dr: int) -> bool:
        if not self._rendered_syms:
            return False
        self._apply_kb_focus(self._kb_idx + dc + dr * 7)
        return True

    def activate_current(self) -> bool:
        if 0 <= self._kb_idx < len(self._rendered_syms):
            self._on_pick(self._rendered_syms[self._kb_idx][0])
            return True
        return False

    def _on_pick(self, sym: str) -> None:
        self.config.record_recent("symbols", sym)
        self.insert_requested.emit(sym)
