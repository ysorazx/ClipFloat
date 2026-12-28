"""Windows 11-style master expression tabs: Emoji, GIF, Kaomoji/ASCII, and Symbols."""

from __future__ import annotations

from pathlib import Path
from typing import Dict, List, Optional, Tuple

from PyQt5.QtCore import QSize, Qt, QTimer, pyqtSignal
from PyQt5.QtGui import QIcon, QMovie, QPixmap, QWheelEvent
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
from .icons import svg_icon
from .media_loader import MediaLoader
from .styles import PIN_GOLD


class HorizontalPillBar(QScrollArea):
    """Compact horizontal scrollable pill strip that never stretches the parent window width."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setWidgetResizable(True)
        self.setFixedHeight(32)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.setFrameShape(QFrame.NoFrame)
        self.setFocusPolicy(Qt.NoFocus)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)

        self._inner = QWidget()
        self._lay = QHBoxLayout(self._inner)
        self._lay.setContentsMargins(0, 2, 0, 2)
        self._lay.setSpacing(4)
        self._lay.addStretch(1)
        self.setWidget(self._inner)

    def add_widget(self, w: QWidget) -> None:
        # Insert before trailing stretch
        self._lay.insertWidget(self._lay.count() - 1, w)

    def wheelEvent(self, event: QWheelEvent) -> None:
        delta = event.angleDelta().y() or event.angleDelta().x()
        bar = self.horizontalScrollBar()
        bar.setValue(bar.value() - int(delta / 2))
        event.accept()


class EmojiTab(QWidget):
    """Searchable full-color Twemoji grid with Recently Used + scrollable category pills."""

    insert_requested = pyqtSignal(str)
    hover_hint = pyqtSignal(str)

    def __init__(
        self, config: ClipFloatConfig, media: MediaLoader, parent: QWidget | None = None
    ) -> None:
        super().__init__(parent)
        self.config = config
        self.media = media
        self._category = "All"
        self._query = ""
        self._tile_map: Dict[str, QPushButton] = {}
        self._all_items: List[Tuple[str, str]] = [
            pair for items in EMOJI_CATEGORIES.values() for pair in items
        ]
        self._name_by_emoji: Dict[str, str] = {e: kw for e, kw in self._all_items}

        self.media.emoji_ready.connect(self._on_emoji_png_ready)
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        cat_bar = HorizontalPillBar()
        self._cat_btns: Dict[str, QPushButton] = {}
        short_labels = {
            "Smileys": "Faces",
            "Gestures": "Hands",
            "Reactions": "React",
            "Animals & Food": "Food",
        }
        for cat in ("All", "Recent", *EMOJI_CATEGORIES.keys()):
            btn = QPushButton(short_labels.get(cat, cat))
            btn.setObjectName("FilterPill")
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.clicked.connect(lambda _c, c=cat: self._set_category(c))
            self._cat_btns[cat] = btn
            cat_bar.add_widget(btn)
        lay.addWidget(cat_bar)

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

    def _set_category(self, cat: str) -> None:
        self._category = cat
        self._sync_cats()
        self.refresh(self._query)

    def set_query(self, query: str) -> None:
        self._query = query
        self.refresh(query)

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        q = self._query.strip().lower()

        if q:
            items = [(e, kw) for e, kw in self._all_items if q in kw.lower() or q == e]
        elif self._category == "Recent":
            items = [
                (e, self._name_by_emoji.get(e, "recent"))
                for e in self.config.recent_emojis
            ]
        elif self._category == "All":
            recent_set = set(self.config.recent_emojis[:7])
            recent_pairs = [
                (e, self._name_by_emoji.get(e, "recent"))
                for e in self.config.recent_emojis[:7]
            ]
            rest = [(e, kw) for e, kw in self._all_items if e not in recent_set]
            items = recent_pairs + rest
        else:
            items = list(EMOJI_CATEGORIES.get(self._category, []))

        host = QWidget()
        grid = QGridLayout(host)
        grid.setContentsMargins(4, 4, 6, 10)
        grid.setHorizontalSpacing(5)
        grid.setVerticalSpacing(7)
        grid.setAlignment(Qt.AlignTop | Qt.AlignHCenter)
        self._tile_map.clear()

        cols = 8
        if not items:
            lbl = QLabel(
                "No recent emojis yet — click any emoji to insert!"
                if self._category == "Recent" and not q
                else "No matching emojis"
            )
            lbl.setStyleSheet("color: #858892; padding: 36px 12px;")
            lbl.setAlignment(Qt.AlignCenter)
            grid.addWidget(lbl, 0, 0, 1, cols)
            self._scroll.setWidget(host)
            return

        shown = items[:168]
        for idx, (emoji, kw) in enumerate(shown):
            btn = QPushButton()
            btn.setObjectName("EmojiTile")
            btn.setFixedSize(41, 41)
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            nice_name = kw.split()[0].capitalize() if kw else "Emoji"
            btn.setToolTip(f"{nice_name}  ({kw})")

            cached = self.media.request_emoji(emoji)
            if cached:
                self._apply_png_icon(btn, str(cached))
            else:
                btn.setText(nice_name[:3])

            btn.clicked.connect(lambda _c, em=emoji: self._on_pick(em))
            btn.enterEvent = lambda ev, k=kw, b=btn: (
                self.hover_hint.emit(k),
                QPushButton.enterEvent(b, ev),
            )[-1]
            self._tile_map[emoji] = btn
            grid.addWidget(btn, idx // cols, idx % cols)

        rows = (len(shown) + cols - 1) // cols
        host.setMinimumHeight(rows * (41 + 7) + 16)
        self._scroll.setWidget(host)

    @staticmethod
    def _apply_png_icon(btn: QPushButton, path: str) -> None:
        pix = QPixmap(path)
        if not pix.isNull():
            btn.setText("")
            btn.setIcon(QIcon(pix))
            btn.setIconSize(QSize(26, 26))

    def _on_emoji_png_ready(self, emoji: str, path: str) -> None:
        btn = self._tile_map.get(emoji)
        if btn is not None:
            self._apply_png_icon(btn, path)

    def _on_pick(self, emoji: str) -> None:
        self.config.record_recent("emojis", emoji)
        self.insert_requested.emit(emoji)


class _GifTile(QFrame):
    """Animated GIF preview card with clean padding & favorite star."""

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
        self._movie: Optional[QMovie] = None
        self.setObjectName("GifTile")
        self.setCursor(Qt.PointingHandCursor)
        self.setFixedHeight(114)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)

        lay = QVBoxLayout(self)
        lay.setContentsMargins(5, 5, 5, 5)
        lay.setSpacing(5)

        self._img = QLabel("Loading…")
        self._img.setAlignment(Qt.AlignCenter)
        self._img.setStyleSheet(
            "background-color: #161619; border-radius: 6px; color: #7A7D88; font-size: 11px;"
        )
        self._img.setFixedHeight(78)
        lay.addWidget(self._img)

        foot = QHBoxLayout()
        foot.setContentsMargins(3, 0, 2, 0)
        foot.setSpacing(4)
        title = QLabel(entry.title[:16])
        title.setStyleSheet("color: #C9CBD2; font-size: 11px; font-weight: 500;")
        foot.addWidget(title, 1)

        self._fav_btn = QPushButton()
        self._fav_btn.setObjectName("CardActionBtn")
        self._fav_btn.setFixedSize(20, 20)
        self._fav_btn.setToolTip("Save / remove favorite GIF")
        self._fav_btn.setFocusPolicy(Qt.NoFocus)
        self._fav_btn.setIcon(
            svg_icon("star_filled" if is_fav else "star", PIN_GOLD if is_fav else "#9E9E9E", 12)
        )
        self._fav_btn.setIconSize(QSize(12, 12))
        self._fav_btn.clicked.connect(lambda: self.favorite_toggled.emit(self.entry))
        foot.addWidget(self._fav_btn)
        lay.addLayout(foot)

        if local_path:
            self.set_gif_file(str(local_path))

    def set_gif_file(self, path: str) -> None:
        if self._movie:
            self._movie.stop()
        movie = QMovie(path)
        if not movie.isValid():
            self._img.setText(self.entry.title[:15])
            return
        movie.setScaledSize(QSize(162, 78))
        self._movie = movie
        self._img.setText("")
        self._img.setMovie(movie)
        movie.start()

    def mouseReleaseEvent(self, event) -> None:
        if event.button() == Qt.LeftButton and self.rect().contains(event.pos()):
            self.clicked.emit(self.entry)
            event.accept()
            return
        super().mouseReleaseEvent(event)

    def closeEvent(self, event) -> None:
        if self._movie:
            self._movie.stop()
        super().closeEvent(event)


class GifTab(QWidget):
    """Windows 11-style GIF picker: curated starter pack + favorites + KLIPY/GIPHY live search."""

    paste_url_requested = pyqtSignal(str)
    paste_image_requested = pyqtSignal(str)
    open_settings_requested = pyqtSignal()
    toast_requested = pyqtSignal(str)

    def __init__(
        self, config: ClipFloatConfig, media: MediaLoader, parent: QWidget | None = None
    ) -> None:
        super().__init__(parent)
        self.config = config
        self.media = media
        self._mode = "browse"
        self._query = ""
        self._search_req_id = 0
        self._remote_results: List[GifEntry] = []
        self._remote_error = ""
        self._tiles_by_url: Dict[str, List[_GifTile]] = {}

        self._search_timer = QTimer(self)
        self._search_timer.setSingleShot(True)
        self._search_timer.timeout.connect(self._fire_remote_search)

        self.media.gif_file_ready.connect(self._on_gif_file_ready)
        self.media.gif_search_ready.connect(self._on_remote_search_ready)
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        top = QHBoxLayout()
        top.setContentsMargins(0, 2, 0, 2)
        top.setSpacing(4)

        self._browse_btn = QPushButton("Discover")
        self._browse_btn.setObjectName("FilterPill")
        self._browse_btn.setCursor(Qt.PointingHandCursor)
        self._browse_btn.setFocusPolicy(Qt.NoFocus)
        self._browse_btn.clicked.connect(lambda: self._set_mode("browse"))
        top.addWidget(self._browse_btn)

        self._fav_btn = QPushButton("Favorites")
        self._fav_btn.setObjectName("FilterPill")
        self._fav_btn.setCursor(Qt.PointingHandCursor)
        self._fav_btn.setFocusPolicy(Qt.NoFocus)
        self._fav_btn.clicked.connect(lambda: self._set_mode("favorites"))
        top.addWidget(self._fav_btn)

        top.addStretch(1)

        self._paste_mode_btn = QPushButton("Paste URL")
        self._paste_mode_btn.setObjectName("ChipBtn")
        self._paste_mode_btn.setCursor(Qt.PointingHandCursor)
        self._paste_mode_btn.setFocusPolicy(Qt.NoFocus)
        self._paste_mode_btn.setToolTip(
            "Toggle between pasting GIF URL (embeds in Discord) or pasting image frame"
        )
        self._paste_mode_btn.clicked.connect(self._toggle_paste_mode)
        top.addWidget(self._paste_mode_btn)

        self._add_btn = QPushButton()
        self._add_btn.setObjectName("CardActionBtn")
        self._add_btn.setIcon(svg_icon("plus", "#E5E5E5", 13))
        self._add_btn.setIconSize(QSize(13, 13))
        self._add_btn.setToolTip("Add a custom GIF URL to Favorites")
        self._add_btn.setCursor(Qt.PointingHandCursor)
        self._add_btn.setFocusPolicy(Qt.NoFocus)
        self._add_btn.clicked.connect(self._toggle_add_bar)
        top.addWidget(self._add_btn)

        lay.addLayout(top)

        # Collapsible "+ Add custom GIF URL" bar
        self._add_bar = QFrame()
        self._add_bar.setObjectName("SettingsSection")
        self._add_bar.setVisible(False)
        ab = QVBoxLayout(self._add_bar)
        ab.setContentsMargins(8, 8, 8, 8)
        ab.setSpacing(6)
        self._add_url = QLineEdit()
        self._add_url.setObjectName("DrawerInput")
        self._add_url.setPlaceholderText("Paste direct .gif URL (Giphy / Tenor / CDN)…")
        ab.addWidget(self._add_url)
        row2 = QHBoxLayout()
        row2.setSpacing(6)
        self._add_title = QLineEdit()
        self._add_title.setObjectName("DrawerInput")
        self._add_title.setPlaceholderText("Name / tags (e.g. cat dance)")
        row2.addWidget(self._add_title, 1)
        save_btn = QPushButton("Save")
        save_btn.setObjectName("PrimaryBtn")
        save_btn.setCursor(Qt.PointingHandCursor)
        save_btn.clicked.connect(self._save_custom_gif)
        row2.addWidget(save_btn)
        ab.addLayout(row2)
        lay.addWidget(self._add_bar)

        # Compact API hint banner
        self._api_banner = QFrame()
        self._api_banner.setObjectName("SettingsSection")
        b_lay = QHBoxLayout(self._api_banner)
        b_lay.setContentsMargins(10, 6, 8, 6)
        b_lay.setSpacing(6)
        self._banner_lbl = QLabel("Starter pack · Add a free KLIPY / GIPHY key for live search")
        self._banner_lbl.setStyleSheet("color: #9A9DA8; font-size: 11px;")
        self._banner_lbl.setWordWrap(True)
        b_lay.addWidget(self._banner_lbl, 1)
        cfg_btn = QPushButton("Setup")
        cfg_btn.setObjectName("ChipBtn")
        cfg_btn.setCursor(Qt.PointingHandCursor)
        cfg_btn.setFocusPolicy(Qt.NoFocus)
        cfg_btn.clicked.connect(self.open_settings_requested.emit)
        b_lay.addWidget(cfg_btn)
        lay.addWidget(self._api_banner)

        self._scroll = QScrollArea()
        self._scroll.setWidgetResizable(True)
        self._scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._scroll.setFocusPolicy(Qt.NoFocus)
        lay.addWidget(self._scroll, 1)

        self._sync_controls()

    def _sync_controls(self) -> None:
        self._browse_btn.setProperty("active", "true" if self._mode == "browse" else "false")
        self._fav_btn.setProperty("active", "true" if self._mode == "favorites" else "false")
        fav_cnt = len(self.config.favorite_gifs)
        self._fav_btn.setText(f"Favorites ({fav_cnt})" if fav_cnt else "Favorites")
        for b in (self._browse_btn, self._fav_btn):
            b.style().unpolish(b)
            b.style().polish(b)
        self._paste_mode_btn.setText(
            "Paste URL" if self.config.gif_paste_mode == "url" else "Paste GIF"
        )
        self._api_banner.setVisible(
            self._mode == "browse" and not self.config.gif_api_key.strip()
        )

    def _set_mode(self, mode: str) -> None:
        self._mode = mode
        self._sync_controls()
        self.refresh(self._query)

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
            id=f"fav-{hash(url)}",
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
        if self._mode == "browse" and self.config.gif_api_key.strip():
            self._search_timer.start(350)
        self.refresh(query)

    def _fire_remote_search(self) -> None:
        if not self.config.gif_api_key.strip():
            return
        self._search_req_id += 1
        self.media.request_gif_search(
            self._search_req_id,
            self.config.gif_provider,
            self.config.gif_api_key,
            self._query,
        )

    def _on_remote_search_ready(self, req_id: int, results: list, err: str) -> None:
        if req_id != self._search_req_id:
            return
        self._remote_results = results
        self._remote_error = err
        if self._mode == "browse":
            self._render_entries()

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        self._sync_controls()
        if self._mode == "browse" and self.config.gif_api_key.strip() and not self._remote_results:
            self._fire_remote_search()
        self._render_entries()

    def _favorite_urls(self) -> set[str]:
        return {str(g.get("full_url", "")) for g in self.config.favorite_gifs}

    def _render_entries(self) -> None:
        q = self._query.strip().lower()
        fav_urls = self._favorite_urls()

        if self._mode == "favorites":
            entries = [GifEntry.from_dict(g) for g in self.config.favorite_gifs]
            if q:
                entries = [e for e in entries if q in e.title.lower() or q in e.tags.lower()]
        elif self.config.gif_api_key.strip() and self._remote_results:
            entries = self._remote_results
        else:
            entries = list(STARTER_GIFS)
            if q:
                entries = [e for e in entries if q in e.title.lower() or q in e.tags.lower()]

        host = QWidget()
        grid = QGridLayout(host)
        grid.setContentsMargins(0, 2, 6, 10)
        grid.setHorizontalSpacing(8)
        grid.setVerticalSpacing(9)
        grid.setAlignment(Qt.AlignTop)
        self._tiles_by_url.clear()

        if not entries:
            msg = (
                self._remote_error
                if self._remote_error and self.config.gif_api_key.strip()
                else (
                    "No favorite GIFs yet — click star on any GIF or + to add a URL"
                    if self._mode == "favorites"
                    else "No matching GIFs in starter pack — add a free KLIPY/GIPHY key in Settings"
                )
            )
            lbl = QLabel(msg)
            lbl.setWordWrap(True)
            lbl.setAlignment(Qt.AlignCenter)
            lbl.setStyleSheet("color: #858892; padding: 36px 14px;")
            grid.addWidget(lbl, 0, 0, 1, 2)
            self._scroll.setWidget(host)
            return

        shown = entries[:24]
        for idx, entry in enumerate(shown):
            local = self.media.request_gif_file(entry.preview_url)
            tile = _GifTile(entry, entry.full_url in fav_urls, local)
            tile.clicked.connect(self._on_tile_clicked)
            tile.favorite_toggled.connect(self._on_toggle_fav)
            self._tiles_by_url.setdefault(entry.preview_url, []).append(tile)
            grid.addWidget(tile, idx // 2, idx % 2)

        rows = (len(shown) + 1) // 2
        host.setMinimumHeight(rows * (114 + 9) + 14)
        self._scroll.setWidget(host)

    def _on_gif_file_ready(self, url: str, path: str) -> None:
        for tile in self._tiles_by_url.get(url, []):
            tile.set_gif_file(path)

    def _on_toggle_fav(self, entry: GifEntry) -> None:
        exists = any(g.get("full_url") == entry.full_url for g in self.config.favorite_gifs)
        if exists:
            self.config.favorite_gifs = [
                g for g in self.config.favorite_gifs if g.get("full_url") != entry.full_url
            ]
            self.toast_requested.emit("Removed from Favorites")
        else:
            self.config.favorite_gifs.insert(0, entry.to_dict())
            self.toast_requested.emit("Added to Favorites")
        self.config.save()
        self._sync_controls()
        self._render_entries()

    def _on_tile_clicked(self, entry: GifEntry) -> None:
        if self.config.gif_paste_mode == "image":
            cached = self.media.get_cached_gif_path(entry.preview_url)
            if cached:
                self.paste_image_requested.emit(str(cached))
                return
        self.paste_url_requested.emit(entry.full_url)


class KaomojiTab(QWidget):
    """Categorized & searchable Kaomoji / ASCII art picker."""

    insert_requested = pyqtSignal(str)
    hover_hint = pyqtSignal(str)

    def __init__(self, config: ClipFloatConfig, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self._category = "All"
        self._query = ""
        self._all_items: List[Tuple[str, str]] = [
            pair for items in KAOMOJI_CATEGORIES.values() for pair in items
        ]
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        cat_bar = HorizontalPillBar()
        self._cat_btns: Dict[str, QPushButton] = {}
        for cat in ("All", "Recent", *KAOMOJI_CATEGORIES.keys()):
            btn = QPushButton(cat)
            btn.setObjectName("FilterPill")
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.clicked.connect(lambda _c, c=cat: self._set_category(c))
            self._cat_btns[cat] = btn
            cat_bar.add_widget(btn)
        lay.addWidget(cat_bar)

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

    def _set_category(self, cat: str) -> None:
        self._category = cat
        self._sync_cats()
        self.refresh(self._query)

    def set_query(self, query: str) -> None:
        self._query = query
        self.refresh(query)

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        q = self._query.strip().lower()

        if q:
            items = [(k, kw) for k, kw in self._all_items if q in kw.lower() or q in k.lower()]
        elif self._category == "Recent":
            items = [(k, "recent") for k in self.config.recent_kaomojis]
        elif self._category == "All":
            items = self._all_items
        else:
            items = list(KAOMOJI_CATEGORIES.get(self._category, []))

        host = QWidget()
        grid = QGridLayout(host)
        grid.setContentsMargins(0, 2, 6, 10)
        grid.setHorizontalSpacing(8)
        grid.setVerticalSpacing(8)
        grid.setAlignment(Qt.AlignTop)

        if not items:
            lbl = QLabel("No matching kaomojis")
            lbl.setAlignment(Qt.AlignCenter)
            lbl.setStyleSheet("color: #858892; padding: 36px 12px;")
            grid.addWidget(lbl, 0, 0, 1, 2)
            self._scroll.setWidget(host)
            return

        for idx, (kao, kw) in enumerate(items):
            btn = QPushButton(kao)
            btn.setObjectName("KaomojiTile")
            btn.setFixedHeight(40)
            btn.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.setToolTip(kw)
            btn.clicked.connect(lambda _c, text=kao: self._on_pick(text))
            btn.enterEvent = lambda ev, k=kw, b=btn: (
                self.hover_hint.emit(k),
                QPushButton.enterEvent(b, ev),
            )[-1]
            grid.addWidget(btn, idx // 2, idx % 2)

        rows = (len(items) + 1) // 2
        host.setMinimumHeight(rows * (40 + 8) + 14)
        self._scroll.setWidget(host)

    def _on_pick(self, kao: str) -> None:
        self.config.record_recent("kaomojis", kao)
        self.insert_requested.emit(kao)


class SymbolsTab(QWidget):
    """Windows 11-style searchable symbol picker (6 symmetric columns)."""

    insert_requested = pyqtSignal(str)
    hover_hint = pyqtSignal(str)

    def __init__(self, config: ClipFloatConfig, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self._category = "All"
        self._query = ""
        self._all_items: List[Tuple[str, str]] = [
            pair for items in SYMBOL_CATEGORIES.values() for pair in items
        ]
        self._name_by_sym: Dict[str, str] = {s: n for s, n in self._all_items}
        self._build_ui()

    def _build_ui(self) -> None:
        lay = QVBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        cat_bar = HorizontalPillBar()
        self._cat_btns: Dict[str, QPushButton] = {}
        short_labels = {"Checks & UI": "UI", "Punctuation": "Punct"}
        for cat in ("All", "Recent", *SYMBOL_CATEGORIES.keys()):
            btn = QPushButton(short_labels.get(cat, cat))
            btn.setObjectName("FilterPill")
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.clicked.connect(lambda _c, c=cat: self._set_category(c))
            self._cat_btns[cat] = btn
            cat_bar.add_widget(btn)
        lay.addWidget(cat_bar)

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

    def _set_category(self, cat: str) -> None:
        self._category = cat
        self._sync_cats()
        self.refresh(self._query)

    def set_query(self, query: str) -> None:
        self._query = query
        self.refresh(query)

    def refresh(self, query: Optional[str] = None) -> None:
        if query is not None:
            self._query = query
        q = self._query.strip().lower()

        if q:
            items = [(s, n) for s, n in self._all_items if q in n.lower() or q == s]
        elif self._category == "Recent":
            items = [(s, self._name_by_sym.get(s, "recent")) for s in self.config.recent_symbols]
        elif self._category == "All":
            items = self._all_items
        else:
            items = list(SYMBOL_CATEGORIES.get(self._category, []))

        host = QWidget()
        grid = QGridLayout(host)
        grid.setContentsMargins(2, 2, 6, 10)
        grid.setHorizontalSpacing(7)
        grid.setVerticalSpacing(7)
        grid.setAlignment(Qt.AlignTop | Qt.AlignHCenter)

        cols = 7
        if not items:
            lbl = QLabel("No matching symbols")
            lbl.setAlignment(Qt.AlignCenter)
            lbl.setStyleSheet("color: #858892; padding: 36px 12px;")
            grid.addWidget(lbl, 0, 0, 1, cols)
            self._scroll.setWidget(host)
            return

        for idx, (sym, name) in enumerate(items):
            btn = QPushButton(sym)
            btn.setObjectName("SymbolTile")
            btn.setFixedSize(47, 42)
            btn.setCursor(Qt.PointingHandCursor)
            btn.setFocusPolicy(Qt.NoFocus)
            btn.setToolTip(name.title())
            btn.clicked.connect(lambda _c, ch=sym: self._on_pick(ch))
            btn.enterEvent = lambda ev, n=name, b=btn: (
                self.hover_hint.emit(n.title()),
                QPushButton.enterEvent(b, ev),
            )[-1]
            grid.addWidget(btn, idx // cols, idx % cols)

        rows = (len(items) + cols - 1) // cols
        host.setMinimumHeight(rows * (42 + 7) + 14)
        self._scroll.setWidget(host)

    def _on_pick(self, sym: str) -> None:
        self.config.record_recent("symbols", sym)
        self.insert_requested.emit(sym)
