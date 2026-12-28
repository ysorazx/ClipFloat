"""Rich interactive clipboard card widgets for ClipFloat (Windows 11 Fluent Dark + SVG icons)."""

from __future__ import annotations

import time
from pathlib import Path
from typing import Optional

from PyQt5.QtCore import QRectF, QSize, Qt, QUrl, pyqtSignal
from PyQt5.QtGui import QColor, QDesktopServices, QPainter, QPainterPath, QPen, QPixmap
from PyQt5.QtWidgets import (
    QFrame,
    QHBoxLayout,
    QLabel,
    QMenu,
    QPushButton,
    QSizePolicy,
    QVBoxLayout,
    QWidget,
)

from .classifier import format_relative_time, format_size, parse_color_hex
from .icons import svg_icon
from .storage import ClipboardItem
from .styles import ACCENT, DANGER, PIN_GOLD, SELECT_CYAN


class ColorSwatch(QWidget):
    """Crisp circular color swatch for CSS hex/rgb/hsl clipboard entries."""

    def __init__(self, hex_color: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._color = QColor(hex_color)
        self.setFixedSize(26, 26)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setPen(QPen(QColor(255, 255, 255, 110), 1.5))
        p.setBrush(self._color)
        p.drawEllipse(QRectF(2.0, 2.0, 22.0, 22.0))
        p.end()


class RoundedThumb(QWidget):
    """Smooth rounded image thumbnail preview."""

    def __init__(self, image_path: Optional[Path], parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setFixedSize(68, 46)
        self._pixmap: Optional[QPixmap] = None
        if image_path and image_path.is_file():
            pix = QPixmap(str(image_path))
            if not pix.isNull():
                self._pixmap = pix.scaled(
                    68, 46, Qt.KeepAspectRatioByExpanding, Qt.SmoothTransformation
                )

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)

        rect = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        clip = QPainterPath()
        clip.addRoundedRect(rect, 6.0, 6.0)
        p.setClipPath(clip)

        if self._pixmap:
            x = (self.width() - self._pixmap.width()) // 2
            y = (self.height() - self._pixmap.height()) // 2
            p.drawPixmap(x, y, self._pixmap)
        else:
            p.fillRect(rect, QColor(48, 48, 48))
            p.setPen(QColor("#9E9E9E"))
            p.drawText(rect, Qt.AlignCenter, "IMG")

        p.setClipping(False)
        p.setPen(QPen(QColor(255, 255, 255, 36), 1.0))
        p.drawPath(clip)
        p.end()


class SelectCircle(QWidget):
    """Minimal circular multi-select indicator."""

    clicked = pyqtSignal()

    def __init__(self, checked: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._checked = checked
        self.setFixedSize(18, 18)
        self.setCursor(Qt.PointingHandCursor)

    def set_checked(self, checked: bool) -> None:
        if self._checked != checked:
            self._checked = checked
            self.update()

    def mouseReleaseEvent(self, event) -> None:
        if event.button() == Qt.LeftButton:
            self.clicked.emit()
            event.accept()
            return
        super().mouseReleaseEvent(event)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        rect = QRectF(1.5, 1.5, 15.0, 15.0)
        if self._checked:
            p.setPen(Qt.NoPen)
            p.setBrush(QColor(SELECT_CYAN))
            p.drawEllipse(rect)
            pen = QPen(QColor("#0A1924"), 2.0, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin)
            p.setPen(pen)
            p.drawLine(5, 9, 8, 12)
            p.drawLine(8, 12, 13, 6)
        else:
            p.setPen(QPen(QColor(170, 170, 170, 150), 1.5))
            p.setBrush(QColor(24, 24, 24, 90))
            p.drawEllipse(rect)
        p.end()


class ClipboardCard(QFrame):
    """A single rich card inside ClipFloat's scrollable history list."""

    paste_requested = pyqtSignal(int)
    copy_requested = pyqtSignal(int)
    pin_requested = pyqtSignal(int)
    edit_requested = pyqtSignal(int)
    label_requested = pyqtSignal(int)
    transform_paste_requested = pyqtSignal(int, str)
    preview_requested = pyqtSignal(int)
    delete_requested = pyqtSignal(int)
    select_toggled = pyqtSignal(int)
    hover_entered = pyqtSignal(int)

    def __init__(
        self,
        item: ClipboardItem,
        blob_path: Optional[Path],
        quick_index: Optional[int],
        highlighted: bool = False,
        multi_selected: bool = False,
        selection_mode: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.item = item
        self.blob_path = blob_path
        self._highlighted = highlighted
        self._multi_selected = multi_selected
        self._selection_mode = selection_mode
        self._hovered = False

        self.setObjectName("ClipboardCard")
        self.setCursor(Qt.PointingHandCursor)
        self.setMinimumWidth(0)
        self.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Minimum)
        self.setProperty("highlighted", "true" if highlighted else "false")
        self.setProperty("multiSelected", "true" if multi_selected else "false")

        self._build_ui(quick_index)
        self._sync_action_visibility()

    def _build_ui(self, quick_index: Optional[int]) -> None:
        root = QHBoxLayout(self)
        root.setContentsMargins(8, 10, 10, 10)
        root.setSpacing(9)

        # Fluent 3px vertical pill indicator on left edge
        self._accent_bar = QFrame()
        self._accent_bar.setFixedWidth(3)
        self._accent_bar.setSizePolicy(QSizePolicy.Fixed, QSizePolicy.Expanding)
        root.addWidget(self._accent_bar)
        self._update_accent_bar()

        # Multi-select indicator
        self._select_circle = SelectCircle(self._multi_selected)
        self._select_circle.clicked.connect(lambda: self.select_toggled.emit(self.item.id))
        self._select_circle.setVisible(self._selection_mode or self._multi_selected)
        root.addWidget(self._select_circle, 0, Qt.AlignVCenter)

        # Center content column
        content_col = QVBoxLayout()
        content_col.setContentsMargins(0, 0, 0, 0)
        content_col.setSpacing(5)

        top_row = QHBoxLayout()
        top_row.setContentsMargins(0, 0, 0, 0)
        top_row.setSpacing(7)

        if self.item.item_type == "image":
            thumb = RoundedThumb(self.blob_path)
            top_row.addWidget(thumb, 0, Qt.AlignTop)
            info_col = QVBoxLayout()
            info_col.setContentsMargins(0, 2, 0, 0)
            info_col.setSpacing(3)
            badges_row = QHBoxLayout()
            badges_row.setContentsMargins(0, 0, 0, 0)
            badges_row.setSpacing(5)
            badge = QLabel("IMAGE")
            badge.setObjectName("TypeBadge")
            badge.setProperty("kind", "image")
            badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
            badges_row.addWidget(badge)
            if self.item.label:
                lbl_badge = QLabel(self.item.label)
                lbl_badge.setObjectName("TypeBadge")
                lbl_badge.setProperty("kind", "label")
                lbl_badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                badges_row.addWidget(lbl_badge)
            badges_row.addStretch(1)
            info_col.addLayout(badges_row)
            dim_lbl = QLabel(
                f"{self.item.image_width} × {self.item.image_height}  ·  {format_size(self.item.size_bytes)}"
            )
            dim_lbl.setMinimumWidth(0)
            dim_lbl.setStyleSheet("color: #EAEAEA; font-weight: 500; font-size: 12px;")
            info_col.addWidget(dim_lbl)
            top_row.addLayout(info_col, 1)

        elif self.item.item_type == "color":
            parsed_hex = parse_color_hex(self.item.text_content or self.item.preview_text) or "#FFFFFF"
            swatch = ColorSwatch(parsed_hex)
            top_row.addWidget(swatch, 0, Qt.AlignVCenter)
            col_box = QVBoxLayout()
            col_box.setContentsMargins(0, 0, 0, 0)
            col_box.setSpacing(2)
            if self.item.label:
                lbl_badge = QLabel(self.item.label)
                lbl_badge.setObjectName("TypeBadge")
                lbl_badge.setProperty("kind", "label")
                lbl_badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                col_box.addWidget(lbl_badge)
            title = QLabel((self.item.text_content or self.item.preview_text).strip())
            title.setStyleSheet(
                'font-family: "Inconsolata", "DejaVu Sans Mono", monospace; '
                "font-size: 13px; font-weight: 600; color: #F5F5F5;"
            )
            col_box.addWidget(title)
            sub = QLabel(f"Color · {parsed_hex}")
            sub.setObjectName("MetaLabel")
            col_box.addWidget(sub)
            top_row.addLayout(col_box, 1)

        else:
            text_col = QVBoxLayout()
            text_col.setContentsMargins(0, 0, 0, 0)
            text_col.setSpacing(3)

            if self.item.item_type in ("code", "url", "file") or self.item.label:
                badges_row = QHBoxLayout()
                badges_row.setContentsMargins(0, 0, 0, 0)
                badges_row.setSpacing(5)
                if self.item.label:
                    lbl_badge = QLabel(self.item.label)
                    lbl_badge.setObjectName("TypeBadge")
                    lbl_badge.setProperty("kind", "label")
                    lbl_badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                    badges_row.addWidget(lbl_badge)
                if self.item.item_type in ("code", "url", "file"):
                    badge_map = {"code": "CODE", "url": "LINK", "file": "FILE"}
                    badge = QLabel(badge_map[self.item.item_type])
                    badge.setObjectName("TypeBadge")
                    badge.setProperty("kind", self.item.item_type)
                    badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                    badges_row.addWidget(badge)
                badges_row.addStretch(1)
                text_col.addLayout(badges_row)

            preview = QLabel(self.item.preview_text or "")
            preview.setWordWrap(True)
            preview.setMinimumWidth(0)
            preview.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)
            preview.setTextFormat(Qt.PlainText)
            preview.setMaximumHeight(58)
            if self.item.item_type == "code":
                preview.setStyleSheet(
                    'font-family: "Inconsolata", "DejaVu Sans Mono", "Liberation Mono", monospace; '
                    "font-size: 12px; color: #E4E4E4;"
                )
            elif self.item.item_type == "url":
                preview.setStyleSheet("color: #7AD6FF; font-size: 12px;")
            else:
                preview.setStyleSheet("color: #F3F3F3; font-size: 13px;")
            text_col.addWidget(preview)
            top_row.addLayout(text_col, 1)

        # Right side: quick index badge OR crisp vector SVG hover buttons
        right_col = QVBoxLayout()
        right_col.setContentsMargins(0, 0, 0, 0)
        right_col.setSpacing(2)
        right_col.setAlignment(Qt.AlignTop | Qt.AlignRight)

        self._index_lbl = QLabel(str(quick_index) if quick_index is not None else "")
        self._index_lbl.setObjectName("IndexBadge")
        self._index_lbl.setAlignment(Qt.AlignCenter)
        self._index_lbl.setVisible(quick_index is not None)
        right_col.addWidget(self._index_lbl, 0, Qt.AlignRight)

        self._actions_box = QWidget()
        act_lay = QHBoxLayout(self._actions_box)
        act_lay.setContentsMargins(0, 0, 0, 0)
        act_lay.setSpacing(3)

        pin_icon_name = "pin_filled" if self.item.pinned else "pin"
        pin_color = PIN_GOLD if self.item.pinned else "#D4D4D4"
        self._pin_btn = self._make_action_btn(pin_icon_name, pin_color, "Pin / Unpin (Ctrl+P)")
        self._pin_btn.setProperty("pinned", "true" if self.item.pinned else "false")
        self._pin_btn.clicked.connect(lambda: self.pin_requested.emit(self.item.id))
        act_lay.addWidget(self._pin_btn)

        copy_btn = self._make_action_btn("copy", "#D4D4D4", "Copy only (Shift+Enter)")
        copy_btn.clicked.connect(lambda: self.copy_requested.emit(self.item.id))
        act_lay.addWidget(copy_btn)

        if self.item.item_type == "image":
            prev_btn = self._make_action_btn("eye", "#D4D4D4", "Preview full image")
            prev_btn.clicked.connect(lambda: self.preview_requested.emit(self.item.id))
            act_lay.addWidget(prev_btn)
        else:
            edit_btn = self._make_action_btn("edit", "#D4D4D4", "Edit snippet")
            edit_btn.clicked.connect(lambda: self.edit_requested.emit(self.item.id))
            act_lay.addWidget(edit_btn)

        if self.item.item_type == "url":
            open_btn = self._make_action_btn("external_link", "#7AD6FF", "Open link in browser")
            open_btn.clicked.connect(self._open_url)
            act_lay.addWidget(open_btn)

        del_btn = self._make_action_btn("trash", "#D4D4D4", "Delete (Del)")
        del_btn.setProperty("danger", "true")
        del_btn.clicked.connect(lambda: self.delete_requested.emit(self.item.id))
        act_lay.addWidget(del_btn)

        right_col.addWidget(self._actions_box, 0, Qt.AlignRight)
        top_row.addLayout(right_col, 0)

        content_col.addLayout(top_row)

        # Metadata footer line inside card (uses precomputed char/line counts for lightweight RAM)
        meta_parts = []
        if self.item.pinned:
            meta_parts.append("Pinned")
        if self.item.item_type != "image":
            char_cnt = self.item.char_count or (len(self.item.text_content) if self.item.text_content else 0)
            line_cnt = self.item.line_count or (
                (self.item.text_content.count("\n") + 1) if self.item.text_content else 1
            )
            if char_cnt > 0:
                if line_cnt > 1:
                    meta_parts.append(f"{char_cnt:,} chars · {line_cnt} lines")
                else:
                    meta_parts.append(f"{char_cnt:,} chars")
        meta_parts.append(format_relative_time(self.item.updated_at, time.time()))
        if self.item.source_app:
            short_app = self.item.source_app.split()[0][:18]
            meta_parts.append(short_app)

        meta_lbl = QLabel("  ·  ".join(meta_parts))
        meta_lbl.setObjectName("MetaLabel")
        meta_lbl.setMinimumWidth(0)
        meta_lbl.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)
        content_col.addWidget(meta_lbl)

        root.addLayout(content_col, 1)

    @staticmethod
    def _make_action_btn(icon_name: str, color: str, tooltip: str) -> QPushButton:
        btn = QPushButton()
        btn.setObjectName("CardActionBtn")
        btn.setIcon(svg_icon(icon_name, color=color, size=14))
        btn.setIconSize(QSize(14, 14))
        btn.setToolTip(tooltip)
        btn.setCursor(Qt.PointingHandCursor)
        btn.setFocusPolicy(Qt.NoFocus)
        return btn

    def _open_url(self) -> None:
        if self.item.text_content:
            QDesktopServices.openUrl(QUrl(self.item.text_content.strip()))

    def _update_accent_bar(self) -> None:
        if self._multi_selected:
            color = SELECT_CYAN
        elif self.item.pinned:
            color = PIN_GOLD
        elif self._highlighted:
            color = ACCENT
        else:
            color = "transparent"
        self._accent_bar.setStyleSheet(f"background-color: {color}; border-radius: 1.5px;")

    def _sync_action_visibility(self) -> None:
        show_actions = self._hovered or self._highlighted
        self._actions_box.setVisible(show_actions)
        if self._index_lbl.text():
            self._index_lbl.setVisible(not show_actions)

    def set_highlighted(self, highlighted: bool) -> None:
        if self._highlighted == highlighted:
            return
        self._highlighted = highlighted
        self.setProperty("highlighted", "true" if highlighted else "false")
        self.style().unpolish(self)
        self.style().polish(self)
        self._update_accent_bar()
        self._sync_action_visibility()

    def set_multi_selected(self, selected: bool, selection_mode: bool) -> None:
        self._multi_selected = selected
        self._selection_mode = selection_mode
        self._select_circle.set_checked(selected)
        self._select_circle.setVisible(selection_mode or selected)
        self.setProperty("multiSelected", "true" if selected else "false")
        self.style().unpolish(self)
        self.style().polish(self)
        self._update_accent_bar()

    def enterEvent(self, event) -> None:
        self._hovered = True
        self._sync_action_visibility()
        self.hover_entered.emit(self.item.id)
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:
        self._hovered = False
        self._sync_action_visibility()
        super().leaveEvent(event)

    def mouseReleaseEvent(self, event) -> None:
        if event.button() == Qt.LeftButton and self.rect().contains(event.pos()):
            mods = event.modifiers()
            if mods & Qt.ControlModifier:
                self.select_toggled.emit(self.item.id)
            elif mods & Qt.ShiftModifier:
                self.copy_requested.emit(self.item.id)
            else:
                self.paste_requested.emit(self.item.id)
            event.accept()
            return
        super().mouseReleaseEvent(event)

    def contextMenuEvent(self, event) -> None:
        menu = QMenu(self)
        act_paste = menu.addAction(svg_icon("bolt", ACCENT, 14), "Paste now")
        act_copy = menu.addAction(svg_icon("copy", "#E5E5E5", 14), "Copy only")

        transform_actions = {}
        if self.item.item_type != "image":
            t_menu = menu.addMenu(svg_icon("edit", ACCENT, 14), "Transform & Paste")
            for mode, lbl in (
                ("strip_single_line", "Single line (strip newlines)"),
                ("strip_trim", "Trim whitespace"),
                ("pretty_json", "Pretty-print JSON"),
                ("minify_json", "Minify JSON"),
                ("url_decode", "URL decode"),
                ("url_encode", "URL encode"),
                ("base64_decode", "Base64 decode"),
                ("base64_encode", "Base64 encode"),
                ("upper", "UPPERCASE"),
                ("lower", "lowercase"),
            ):
                act_t = t_menu.addAction(lbl)
                transform_actions[act_t] = mode

        menu.addSeparator()
        act_pin = menu.addAction(
            svg_icon("pin_filled" if self.item.pinned else "pin", PIN_GOLD if self.item.pinned else "#E5E5E5", 14),
            "Unpin" if self.item.pinned else "Pin item",
        )
        act_label = menu.addAction(
            svg_icon("star" if not self.item.label else "star_filled", PIN_GOLD, 14),
            f"Edit Label ({self.item.label})…" if self.item.label else "Set Alias / Label…",
        )
        act_sel = menu.addAction(
            svg_icon("check", SELECT_CYAN if self._multi_selected else "#E5E5E5", 14),
            "Unselect" if self._multi_selected else "Select for batch / queue",
        )
        act_edit = None
        act_prev = None
        act_url = None
        if self.item.item_type == "image":
            act_prev = menu.addAction(svg_icon("eye", "#E5E5E5", 14), "Preview image")
        else:
            act_edit = menu.addAction(svg_icon("edit", "#E5E5E5", 14), "Edit snippet")
        if self.item.item_type == "url":
            act_url = menu.addAction(svg_icon("external_link", ACCENT, 14), "Open in browser")
        menu.addSeparator()
        act_del = menu.addAction(svg_icon("trash", DANGER, 14), "Delete")

        chosen = menu.exec_(event.globalPos())
        if chosen in transform_actions:
            self.transform_paste_requested.emit(self.item.id, transform_actions[chosen])
        elif chosen == act_paste:
            self.paste_requested.emit(self.item.id)
        elif chosen == act_copy:
            self.copy_requested.emit(self.item.id)
        elif chosen == act_pin:
            self.pin_requested.emit(self.item.id)
        elif chosen == act_label:
            self.label_requested.emit(self.item.id)
        elif chosen == act_sel:
            self.select_toggled.emit(self.item.id)
        elif act_edit and chosen == act_edit:
            self.edit_requested.emit(self.item.id)
        elif act_prev and chosen == act_prev:
            self.preview_requested.emit(self.item.id)
        elif act_url and chosen == act_url:
            self._open_url()
        elif chosen == act_del:
            self.delete_requested.emit(self.item.id)
