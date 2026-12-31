"""Rich interactive clipboard card widgets for ClipFloat Graphite (Liquid Glass Dark)."""

from __future__ import annotations

from collections import OrderedDict
import os
import time
from pathlib import Path
from typing import Optional

from PyQt5.QtCore import QEasingCurve, QPropertyAnimation, QRectF, QSize, Qt, QUrl, pyqtSignal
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
    QWidgetAction,
)

from .classifier import format_relative_time, format_size, git_ssh_to_https_url, parse_color_hex
from .icons import render_svg_pixmap, svg_icon
from .storage import ClipboardItem
from .styles import DANGER, PIN_GOLD


class _BoundedThumbCache:
    """Bounded LRU cache for pre-scaled card thumbnails (max 64 entries -> <4 MB RAM)."""

    def __init__(self, max_entries: int = 64) -> None:
        self._max = max_entries
        self._data: "OrderedDict[tuple[str, int, int, int, int], QPixmap]" = OrderedDict()

    def get(self, image_path: Path, width: int, height: int) -> Optional[QPixmap]:
        try:
            st = image_path.stat()
        except OSError:
            return None
        key = (str(image_path), st.st_mtime_ns, st.st_size, width, height)
        cached = self._data.get(key)
        if cached is not None:
            self._data.move_to_end(key)
            return cached
        pix = QPixmap(str(image_path))
        if pix.isNull():
            return None
        scaled = pix.scaled(
            width * 2,
            height * 2,
            Qt.KeepAspectRatioByExpanding,
            Qt.SmoothTransformation,
        )
        scaled.setDevicePixelRatio(2.0)
        self._data[key] = scaled
        if len(self._data) > self._max:
            self._data.popitem(last=False)
        return scaled

    def clear(self) -> None:
        self._data.clear()


_THUMB_CACHE = _BoundedThumbCache(max_entries=64)


class ColorSwatch(QWidget):
    """Crisp circular color swatch with subtle white glass rim."""

    def __init__(self, hex_color: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._color = QColor(hex_color)
        self.setFixedSize(28, 28)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setPen(QPen(QColor(255, 255, 255, 190), 1.25))
        p.setBrush(self._color)
        p.drawEllipse(QRectF(2.0, 2.0, 24.0, 24.0))
        p.end()


class RoundedThumb(QWidget):
    """Smooth full-bleed rounded image thumbnail preview."""

    def __init__(
        self,
        image_path: Optional[Path],
        width: int = 104,
        height: int = 54,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.setFixedSize(width, height)
        self._pixmap: Optional[QPixmap] = None
        if image_path and image_path.is_file():
            self._pixmap = _THUMB_CACHE.get(image_path, width, height)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setRenderHint(QPainter.SmoothPixmapTransform)

        rect = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        clip = QPainterPath()
        clip.addRoundedRect(rect, 8.0, 8.0)
        p.setClipPath(clip)

        if self._pixmap:
            pw = int(self._pixmap.width() / self._pixmap.devicePixelRatio())
            ph = int(self._pixmap.height() / self._pixmap.devicePixelRatio())
            x = (self.width() - pw) // 2
            y = (self.height() - ph) // 2
            p.drawPixmap(x, y, self._pixmap)
        else:
            p.fillRect(rect, QColor(48, 49, 52))
            p.setPen(QColor("#9E9EA6"))
            p.drawText(rect, Qt.AlignCenter, "IMG")

        p.setClipping(False)
        p.setPen(QPen(QColor(255, 255, 255, 58), 1.0))
        p.drawPath(clip)
        p.end()


class SelectCircle(QWidget):
    """ClipFloat Graphite monochrome check circle (solid white + dark check when selected)."""

    clicked = pyqtSignal()

    def __init__(self, checked: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._checked = checked
        self.setFixedSize(20, 20)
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
        rect = QRectF(1.5, 1.5, 17.0, 17.0)
        if self._checked:
            p.setPen(Qt.NoPen)
            p.setBrush(QColor("#FFFFFF"))
            p.drawEllipse(rect)
            pen = QPen(QColor("#111113"), 2.1, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin)
            p.setPen(pen)
            p.drawLine(6, 10, 9, 13)
            p.drawLine(9, 13, 14, 7)
        else:
            p.setPen(QPen(QColor(255, 255, 255, 175), 1.4))
            p.setBrush(Qt.NoBrush)
            p.drawEllipse(rect)
        p.end()


class _DangerMenuRow(QPushButton):
    """Styled coral-red Delete row inside Graphite rounded QMenu."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__("  Delete", parent)
        self.setIcon(svg_icon("trash", DANGER, 14))
        self.setIconSize(QSize(14, 14))
        self.setFixedHeight(28)
        self.setMinimumWidth(180)
        self.setCursor(Qt.PointingHandCursor)
        self.setFocusPolicy(Qt.NoFocus)
        self.setStyleSheet(
            "QPushButton { background: transparent; border: none; border-radius: 7px; "
            "color: #FF8E85; font-size: 12px; font-weight: 400; text-align: left; "
            "padding: 4px 14px 4px 10px; }"
            "QPushButton:hover { background-color: rgba(255, 126, 117, 0.18); color: #FFB4AE; }"
        )


class ClipboardCard(QFrame):
    """A single frosted Liquid-Graphite card inside ClipFloat's scrollable history list."""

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
        self._is_plain_text_card = False
        self._actions_anim: Optional[QPropertyAnimation] = None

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
        self._root_lay = root
        self._sync_root_margins()
        root.setSpacing(9)

        # Monochrome check circle for multi-select mode
        self._select_circle = SelectCircle(self._multi_selected)
        self._select_circle.clicked.connect(self._emit_select)
        self._select_circle.setVisible(self._selection_mode or self._multi_selected)
        root.addWidget(self._select_circle, 0, Qt.AlignVCenter)

        # Prepare right-side status/action widgets first so they sit cleanly on the header row
        self._pinned_indicator = QLabel()
        self._pinned_indicator.setPixmap(render_svg_pixmap("pin_filled", "#F4F4F6", 15))
        self._pinned_indicator.setVisible(self.item.pinned)

        self._index_lbl = QLabel(str(quick_index) if quick_index is not None else "")
        self._index_lbl.setObjectName("IndexBadge")
        self._index_lbl.setAlignment(Qt.AlignCenter)
        self._index_lbl.setVisible((quick_index is not None) and not self.item.pinned)

        self._img_eye_btn: Optional[QPushButton] = None
        if self.item.item_type == "image":
            self._img_eye_btn = QPushButton()
            self._img_eye_btn.setObjectName("ImgEyeBtn")
            self._img_eye_btn.setIcon(svg_icon("eye", color="#F2F2F5", size=15))
            self._img_eye_btn.setIconSize(QSize(15, 15))
            self._img_eye_btn.setToolTip("Preview full image")
            self._img_eye_btn.setCursor(Qt.PointingHandCursor)
            self._img_eye_btn.setFocusPolicy(Qt.NoFocus)
            self._img_eye_btn.clicked.connect(self._emit_preview)

        self._actions_box = QWidget()
        act_lay = QHBoxLayout(self._actions_box)
        act_lay.setContentsMargins(0, 0, 0, 0)
        act_lay.setSpacing(4)

        pin_icon_name = "pin_filled" if self.item.pinned else "pin"
        pin_color = PIN_GOLD if self.item.pinned else "#F2F2F5"
        self._pin_btn = self._make_action_btn(pin_icon_name, pin_color, "Pin / Unpin (Ctrl+P)")
        self._pin_btn.setProperty("pinned", "true" if self.item.pinned else "false")
        self._pin_btn.clicked.connect(self._emit_pin)
        act_lay.addWidget(self._pin_btn)

        copy_btn = self._make_action_btn("copy", "#F2F2F5", "Copy only (Shift+Enter)")
        copy_btn.clicked.connect(self._emit_copy)
        act_lay.addWidget(copy_btn)

        if self.item.item_type == "image":
            prev_btn = self._make_action_btn("eye", "#F2F2F5", "Preview full image")
            prev_btn.clicked.connect(self._emit_preview)
            act_lay.addWidget(prev_btn)
        else:
            edit_btn = self._make_action_btn("edit", "#F2F2F5", "Edit snippet")
            edit_btn.clicked.connect(self._emit_edit)
            act_lay.addWidget(edit_btn)

        if self.item.item_type == "url":
            open_btn = self._make_action_btn("external_link", "#7ED4FF", "Open link in browser")
            open_btn.clicked.connect(self._open_url)
            act_lay.addWidget(open_btn)

        del_btn = self._make_action_btn("trash", "#F2F2F5", "Delete (Del)")
        del_btn.setProperty("danger", "true")
        del_btn.clicked.connect(self._emit_delete)
        act_lay.addWidget(del_btn)

        # Center content column — header badges + actions on top row, full-width preview below!
        content_col = QVBoxLayout()
        content_col.setContentsMargins(0, 0, 0, 0)
        content_col.setSpacing(3)

        def _add_right_controls(target_row: QHBoxLayout) -> None:
            target_row.addWidget(self._pinned_indicator, 0, Qt.AlignTop | Qt.AlignRight)
            target_row.addWidget(self._index_lbl, 0, Qt.AlignTop | Qt.AlignRight)
            target_row.addWidget(self._actions_box, 0, Qt.AlignTop | Qt.AlignRight)

        if self.item.item_type == "image":
            badges_row = QHBoxLayout()
            badges_row.setContentsMargins(0, 0, 0, 0)
            badges_row.setSpacing(6)
            if self.item.label:
                lbl_badge = QLabel(self.item.label)
                lbl_badge.setObjectName("TypeBadge")
                lbl_badge.setProperty("kind", "label")
                lbl_badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                badges_row.addWidget(lbl_badge)
            badge = QLabel("IMAGE")
            badge.setObjectName("TypeBadge")
            badge.setProperty("kind", "image")
            badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
            badges_row.addWidget(badge)
            badges_row.addStretch(1)
            _add_right_controls(badges_row)
            content_col.addLayout(badges_row)

            body_row = QHBoxLayout()
            body_row.setContentsMargins(0, 2, 0, 0)
            body_row.setSpacing(10)
            thumb = RoundedThumb(self.blob_path)
            body_row.addWidget(thumb, 0, Qt.AlignVCenter)
            dim_lbl = QLabel(
                f"{self.item.image_width} × {self.item.image_height}  ·  {format_size(self.item.size_bytes)}"
            )
            dim_lbl.setMinimumWidth(0)
            dim_lbl.setStyleSheet("color: #EAEBEF; font-weight: 500; font-size: 12px;")
            body_row.addWidget(dim_lbl, 1, Qt.AlignVCenter)
            if self._img_eye_btn is not None:
                body_row.addWidget(self._img_eye_btn, 0, Qt.AlignVCenter | Qt.AlignRight)
            content_col.addLayout(body_row)

        elif self.item.item_type == "color":
            top_row = QHBoxLayout()
            top_row.setContentsMargins(0, 0, 0, 0)
            top_row.setSpacing(10)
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
                'font-family: "Inter", "Liberation Sans", sans-serif; '
                "font-size: 13px; font-weight: 700; color: #F5F5F7;"
            )
            col_box.addWidget(title)
            sub = QLabel(f"Color · {parsed_hex}")
            sub.setObjectName("MetaLabel")
            col_box.addWidget(sub)
            top_row.addLayout(col_box, 1)
            _add_right_controls(top_row)
            content_col.addLayout(top_row)

        elif self.item.item_type == "file":
            badges_row = QHBoxLayout()
            badges_row.setContentsMargins(0, 0, 0, 0)
            badges_row.setSpacing(6)
            if self.item.label:
                lbl_badge = QLabel(self.item.label)
                lbl_badge.setObjectName("TypeBadge")
                lbl_badge.setProperty("kind", "label")
                lbl_badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                badges_row.addWidget(lbl_badge)
            badge = QLabel("FILE")
            badge.setObjectName("TypeBadge")
            badge.setProperty("kind", "file")
            badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
            badges_row.addWidget(badge)
            badges_row.addStretch(1)
            _add_right_controls(badges_row)
            content_col.addLayout(badges_row)

            frow = QHBoxLayout()
            frow.setContentsMargins(0, 2, 0, 0)
            frow.setSpacing(9)
            fico = QLabel()
            fico.setPixmap(render_svg_pixmap("file_doc", "#E4E4E8", 24))
            frow.addWidget(fico, 0, Qt.AlignVCenter)

            raw_lines = [ln.strip() for ln in (self.item.preview_text or "").splitlines() if ln.strip()]
            first_name = os.path.basename(raw_lines[0]) if raw_lines else (self.item.preview_text or "File")
            if len(raw_lines) > 1:
                first_name = f"{first_name} (+{len(raw_lines) - 1})"
            finfo = QVBoxLayout()
            finfo.setContentsMargins(0, 0, 0, 0)
            finfo.setSpacing(2)
            fn_lbl = QLabel(first_name)
            fn_lbl.setStyleSheet("color: #F4F4F6; font-size: 13px; font-weight: 700;")
            fn_lbl.setMinimumWidth(0)
            finfo.addWidget(fn_lbl)
            fmeta = [format_size(self.item.size_bytes), format_relative_time(self.item.updated_at, time.time())]
            if self.item.source_app:
                fmeta.append(self.item.source_app.split()[0][:18])
            fm_lbl = QLabel("  ·  ".join(fmeta))
            fm_lbl.setObjectName("MetaLabel")
            fm_lbl.setMinimumWidth(0)
            finfo.addWidget(fm_lbl)
            frow.addLayout(finfo, 1)
            content_col.addLayout(frow)

        else:
            has_badges = self.item.item_type in ("code", "url") or bool(self.item.label)
            if has_badges:
                badges_row = QHBoxLayout()
                badges_row.setContentsMargins(0, 0, 0, 0)
                badges_row.setSpacing(6)
                if self.item.label:
                    lbl_badge = QLabel(self.item.label)
                    lbl_badge.setObjectName("TypeBadge")
                    lbl_badge.setProperty("kind", "label")
                    lbl_badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                    badges_row.addWidget(lbl_badge)
                if self.item.item_type in ("code", "url"):
                    badge_map = {"code": "CODE", "url": "LINK"}
                    badge = QLabel(badge_map[self.item.item_type])
                    badge.setObjectName("TypeBadge")
                    badge.setProperty("kind", self.item.item_type)
                    badge.setSizePolicy(QSizePolicy.Maximum, QSizePolicy.Fixed)
                    badges_row.addWidget(badge)
                badges_row.addStretch(1)
                _add_right_controls(badges_row)
                content_col.addLayout(badges_row)

            preview = QLabel(self.item.preview_text or "")
            preview.setWordWrap(True)
            preview.setMinimumWidth(0)
            preview.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)
            preview.setTextFormat(Qt.PlainText)
            preview.setMaximumHeight(54)
            if self.item.item_type == "code":
                preview.setStyleSheet(
                    'font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", monospace; '
                    "font-size: 11px; color: #F4F4F6;"
                )
            elif self.item.item_type == "url":
                preview.setStyleSheet("color: #7ED4FF; font-size: 12px; font-weight: 400;")
            else:
                preview.setStyleSheet("color: #F4F4F6; font-size: 12px;")

            if has_badges:
                content_col.addWidget(preview)
            else:
                # Sleek right-side glide: left edge stays 100% static & zero vertical jump;
                # only the right end of text smoothly makes room as the action toolbar glides in!
                self._is_plain_text_card = True
                plain_row = QHBoxLayout()
                plain_row.setContentsMargins(0, 0, 0, 0)
                plain_row.setSpacing(6)
                plain_row.addWidget(preview, 1)
                plain_row.addWidget(self._pinned_indicator, 0, Qt.AlignTop | Qt.AlignRight)
                plain_row.addWidget(self._index_lbl, 0, Qt.AlignTop | Qt.AlignRight)
                plain_row.addWidget(self._actions_box, 0, Qt.AlignTop | Qt.AlignRight)
                content_col.addLayout(plain_row)

                self._actions_anim = QPropertyAnimation(self._actions_box, b"maximumWidth", self)
                self._actions_anim.setDuration(135)
                self._actions_anim.setEasingCurve(QEasingCurve.OutCubic)
                self._actions_anim.finished.connect(self._on_actions_anim_finished)

        # Metadata footer line inside card (omitted for FILE and IMAGE which show it inline)
        if self.item.item_type not in ("file", "image"):
            meta_parts = []
            if self.item.pinned:
                meta_parts.append("Pinned")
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

    def _emit_select(self) -> None:
        self.select_toggled.emit(self.item.id)

    def _emit_pin(self) -> None:
        self.pin_requested.emit(self.item.id)

    def _emit_copy(self) -> None:
        self.copy_requested.emit(self.item.id)

    def _emit_edit(self) -> None:
        self.edit_requested.emit(self.item.id)

    def _emit_preview(self) -> None:
        self.preview_requested.emit(self.item.id)

    def _emit_delete(self) -> None:
        self.delete_requested.emit(self.item.id)

    def _open_url(self) -> None:
        if self.item.text_content:
            target = git_ssh_to_https_url(self.item.text_content.strip())
            QDesktopServices.openUrl(QUrl(target))

    def cleanup(self) -> None:
        """Stop in-flight animations before widget deletion."""
        if self._actions_anim is not None:
            self._actions_anim.stop()

    def _sync_root_margins(self) -> None:
        if self._selection_mode or self._multi_selected:
            self._root_lay.setContentsMargins(10, 8, 10, 8)
        else:
            # Fixed 19px left inset keeps EVERY card's content aligned on one vertical axis;
            # the 3px white pill paints cleanly inside the left gutter (x=8..11) with ZERO shift!
            self._root_lay.setContentsMargins(19, 8, 10, 8)

    def paintEvent(self, event) -> None:
        super().paintEvent(event)
        if self._highlighted and not self._selection_mode and not self._multi_selected:
            p = QPainter(self)
            p.setRenderHint(QPainter.Antialiasing)
            p.setPen(Qt.NoPen)
            p.setBrush(QColor("#F5F5F7"))
            bar_h = max(12.0, float(self.height()) - 18.0)
            p.drawRoundedRect(QRectF(8.0, 9.0, 3.0, bar_h), 1.5, 1.5)
            p.end()

    def _on_actions_anim_finished(self) -> None:
        if self._is_plain_text_card and self._actions_box.maximumWidth() == 0:
            self._actions_box.setVisible(False)

    def _sync_action_visibility(self, animate: bool = False) -> None:
        if self._selection_mode:
            if self._actions_anim is not None:
                self._actions_anim.stop()
                self._actions_box.setMaximumWidth(0)
            self._actions_box.setVisible(False)
            if self._img_eye_btn is not None:
                self._img_eye_btn.setVisible(True)
            self._pinned_indicator.setVisible(self.item.pinned)
            if self._index_lbl.text():
                self._index_lbl.setVisible(not self.item.pinned and self._img_eye_btn is None)
            return

        show_actions = self._hovered or self._highlighted
        if self._is_plain_text_card and self._actions_anim is not None:
            target_w = max(116, self._actions_box.sizeHint().width()) if show_actions else 0
            self._actions_anim.stop()
            if animate and self.isVisible():
                if show_actions:
                    if not self._actions_box.isVisible():
                        self._actions_box.setMaximumWidth(0)
                        self._actions_box.setVisible(True)
                    start_w = self._actions_box.maximumWidth()
                    if start_w > target_w:
                        start_w = 0
                else:
                    start_w = self._actions_box.width() if self._actions_box.isVisible() else 0
                self._actions_anim.setStartValue(start_w)
                self._actions_anim.setEndValue(target_w)
                self._actions_anim.start()
            else:
                self._actions_box.setMaximumWidth(target_w)
                self._actions_box.setVisible(show_actions)
        else:
            self._actions_box.setVisible(show_actions)

        if self._img_eye_btn is not None:
            self._img_eye_btn.setVisible(not show_actions)
        self._pinned_indicator.setVisible(self.item.pinned and not show_actions)
        if self._index_lbl.text():
            self._index_lbl.setVisible(not show_actions and not self.item.pinned)

    def set_highlighted(self, highlighted: bool) -> None:
        if self._highlighted == highlighted:
            return
        self._highlighted = highlighted
        self.setProperty("highlighted", "true" if highlighted else "false")
        self.style().unpolish(self)
        self.style().polish(self)
        self._sync_action_visibility(animate=True)
        self.update()

    def set_multi_selected(self, selected: bool, selection_mode: bool) -> None:
        self._multi_selected = selected
        self._selection_mode = selection_mode
        self._select_circle.set_checked(selected)
        self._select_circle.setVisible(selection_mode or selected)
        self._sync_root_margins()
        self.setProperty("multiSelected", "true" if selected else "false")
        self.style().unpolish(self)
        self.style().polish(self)
        self._sync_action_visibility(animate=False)
        self.update()

    def enterEvent(self, event) -> None:
        self._hovered = True
        self._sync_action_visibility(animate=True)
        self.hover_entered.emit(self.item.id)
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:
        self._hovered = False
        self._sync_action_visibility(animate=True)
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

    def build_context_menu(self) -> tuple[QMenu, dict]:
        """Build a frosted rounded Liquid-Graphite context menu matching 10-Context-Menu."""
        menu = QMenu(self)
        menu.setWindowFlags(menu.windowFlags() | Qt.FramelessWindowHint | Qt.NoDropShadowWindowHint)
        menu.setAttribute(Qt.WA_TranslucentBackground, True)

        refs: dict = {"transforms": {}}
        refs["paste"] = menu.addAction(svg_icon("clipboard", "#F2F2F5", 14), "Paste now")
        refs["copy"] = menu.addAction(svg_icon("copy", "#F2F2F5", 14), "Copy only")

        if self.item.item_type != "image":
            t_menu = menu.addMenu(svg_icon("transform", "#F2F2F5", 14), "Transform && Paste")
            t_menu.setWindowFlags(
                t_menu.windowFlags() | Qt.FramelessWindowHint | Qt.NoDropShadowWindowHint
            )
            t_menu.setAttribute(Qt.WA_TranslucentBackground, True)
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
                refs["transforms"][act_t] = mode
            refs["t_menu"] = t_menu

        menu.addSeparator()
        refs["pin"] = menu.addAction(
            svg_icon("pin_filled" if self.item.pinned else "pin", "#F2F2F5", 14),
            "Unpin" if self.item.pinned else "Pin item",
        )
        refs["label"] = menu.addAction(
            svg_icon("tag", "#F2F2F5", 14),
            f"Edit Label ({self.item.label})…" if self.item.label else "Set Alias / Label…",
        )
        refs["select"] = menu.addAction(
            svg_icon("dump", "#F2F2F5", 14),
            "Unselect" if self._multi_selected else "Select for batch / queue",
        )
        if self.item.item_type == "image":
            refs["preview"] = menu.addAction(svg_icon("eye", "#F2F2F5", 14), "Preview image")
        else:
            refs["edit"] = menu.addAction(svg_icon("edit", "#F2F2F5", 14), "Edit snippet")
        if self.item.item_type == "url":
            refs["open_url"] = menu.addAction(
                svg_icon("external_link", "#F2F2F5", 14), "Open in browser"
            )
        menu.addSeparator()

        del_wa = QWidgetAction(menu)
        del_btn = _DangerMenuRow(menu)
        del_btn.clicked.connect(menu.close)
        del_btn.clicked.connect(self._emit_delete)
        del_wa.setDefaultWidget(del_btn)
        menu.addAction(del_wa)
        refs["delete_wa"] = del_wa
        return menu, refs

    def contextMenuEvent(self, event) -> None:
        menu, refs = self.build_context_menu()
        try:
            chosen = menu.exec_(event.globalPos())
        finally:
            menu.deleteLater()
        if chosen in refs["transforms"]:
            self.transform_paste_requested.emit(self.item.id, refs["transforms"][chosen])
        elif chosen == refs.get("paste"):
            self.paste_requested.emit(self.item.id)
        elif chosen == refs.get("copy"):
            self.copy_requested.emit(self.item.id)
        elif chosen == refs.get("pin"):
            self.pin_requested.emit(self.item.id)
        elif chosen == refs.get("label"):
            self.label_requested.emit(self.item.id)
        elif chosen == refs.get("select"):
            self.select_toggled.emit(self.item.id)
        elif chosen and chosen == refs.get("edit"):
            self.edit_requested.emit(self.item.id)
        elif chosen and chosen == refs.get("preview"):
            self.preview_requested.emit(self.item.id)
        elif chosen and chosen == refs.get("open_url"):
            self._open_url()
