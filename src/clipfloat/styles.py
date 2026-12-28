"""Windows 11 Fluent Dark stylesheet — sleek tonal layering, crisp padding, and custom controls."""

from __future__ import annotations

from PyQt5.QtCore import QEasingCurve, QPropertyAnimation, QRectF, QSize, Qt, pyqtProperty, pyqtSignal
from PyQt5.QtGui import QColor, QPainter, QPainterPath, QPen
from PyQt5.QtWidgets import QWidget

# Authentic Windows 11 Fluent Dark layered neutral charcoal palette
ACCENT = "#60CDFF"
ACCENT_HOVER = "#7AD6FF"
ACCENT_TEXT = "#0A1924"
PIN_GOLD = "#F5B749"
SELECT_CYAN = "#60CDFF"
DANGER = "#FF7A7A"
SUCCESS = "#6CCB5F"

SURFACE_BASE = "#1E1E22"
SURFACE_HEADER = "#27272B"
SURFACE_CARD = "#2A2A2F"
SURFACE_CARD_HOVER = "#333339"
SURFACE_CARD_ACTIVE = "#373840"

TEXT_PRIMARY = "#F4F4F6"
TEXT_SECONDARY = "#B5B7BF"
TEXT_MUTED = "#858892"


APP_QSS = f"""
QWidget {{
    color: {TEXT_PRIMARY};
    font-family: "Liberation Sans", "DejaVu Sans", "FreeSans", sans-serif;
    font-size: 12px;
}}

/* ── Master Top Navigation Tabs (Windows 11 Win+V style) ── */
QPushButton#MasterTabBtn {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 7px;
    padding: 0px 0px 3px 0px;
    color: {TEXT_SECONDARY};
}}
QPushButton#MasterTabBtn:hover {{
    background-color: rgba(255, 255, 255, 0.08);
    color: #FFFFFF;
}}
QPushButton#MasterTabBtn[active="true"] {{
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.06);
    color: #FFFFFF;
}}

/* ── Search Input (Recessed Fluent Dark well with bottom accent) ── */
QFrame#SearchBox {{
    background-color: #161619;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-bottom: 2px solid rgba(255, 255, 255, 0.16);
    border-radius: 7px;
}}
QFrame#SearchBox[focused="true"] {{
    background-color: #141417;
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-bottom: 2px solid {ACCENT};
}}
QLineEdit#SearchInput {{
    background: transparent;
    border: none;
    padding: 6px 4px;
    color: {TEXT_PRIMARY};
    font-size: 12px;
    selection-background-color: rgba(96, 205, 255, 0.35);
}}

QLineEdit#DrawerInput, QPlainTextEdit#DrawerEditor, QSpinBox, QDoubleSpinBox, QComboBox {{
    background-color: #17171A;
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-bottom: 2px solid rgba(255, 255, 255, 0.17);
    border-radius: 7px;
    padding: 5px 8px;
    color: {TEXT_PRIMARY};
    selection-background-color: rgba(96, 205, 255, 0.35);
}}
QLineEdit#DrawerInput:focus, QPlainTextEdit#DrawerEditor:focus, QSpinBox:focus, QDoubleSpinBox:focus, QComboBox:focus {{
    background-color: #141417;
    border-bottom: 2px solid {ACCENT};
}}
QPlainTextEdit#DumpPreview {{
    background-color: #141417;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 8px;
    padding: 8px;
    color: #DCDCE0;
    font-family: "Inconsolata", "DejaVu Sans Mono", "Liberation Mono", monospace;
    font-size: 11px;
}}
QComboBox::drop-down {{
    border: none;
    width: 22px;
}}
QComboBox QAbstractItemView {{
    background-color: #2A2A2F;
    border: 1px solid rgba(255, 255, 255, 0.14);
    selection-background-color: rgba(96, 205, 255, 0.25);
    color: {TEXT_PRIMARY};
    outline: none;
}}

/* ── Header Utility Icon Buttons ── */
QPushButton#HeaderIconBtn {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 6px;
    min-width: 31px;
    max-width: 31px;
    min-height: 31px;
    max-height: 31px;
    padding: 0px;
}}
QPushButton#HeaderIconBtn:hover {{
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.08);
}}
QPushButton#HeaderIconBtn[active="true"] {{
    background-color: rgba(96, 205, 255, 0.17);
    border: 1px solid rgba(96, 205, 255, 0.55);
}}
QPushButton#HeaderIconBtn[paused="true"] {{
    background-color: rgba(245, 183, 73, 0.18);
    border: 1px solid rgba(245, 183, 73, 0.55);
}}

/* ── Sub-filter Pills ── */
QPushButton#FilterPill {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 6px;
    color: {TEXT_SECONDARY};
    font-size: 11px;
    font-weight: 500;
    padding: 4px 7px;
}}
QPushButton#FilterPill:hover {{
    background-color: rgba(255, 255, 255, 0.07);
    color: {TEXT_PRIMARY};
}}
QPushButton#FilterPill[active="true"] {{
    background-color: #34343B;
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: #FFFFFF;
}}

/* ── Primary & Secondary Fluent Buttons ── */
QPushButton#PrimaryBtn {{
    background-color: {ACCENT};
    border: none;
    border-radius: 7px;
    color: {ACCENT_TEXT};
    font-weight: 700;
    font-size: 12px;
    padding: 7px 12px;
}}
QPushButton#PrimaryBtn:hover {{
    background-color: {ACCENT_HOVER};
}}
QPushButton#PrimaryBtn:disabled {{
    background-color: rgba(96, 205, 255, 0.25);
    color: rgba(255, 255, 255, 0.40);
}}

QPushButton#SecondaryBtn {{
    background-color: #2E2E34;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 7px;
    color: {TEXT_PRIMARY};
    font-weight: 500;
    font-size: 12px;
    padding: 6px 10px;
}}
QPushButton#SecondaryBtn:hover {{
    background-color: #383840;
    border: 1px solid rgba(255, 255, 255, 0.16);
}}

QPushButton#ChipBtn {{
    background-color: #2B2B30;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 6px;
    color: #D4D6DC;
    font-size: 11px;
    padding: 4px 7px;
}}
QPushButton#ChipBtn:hover {{
    background-color: #36363D;
    color: #FFFFFF;
}}
QPushButton#ChipBtn[active="true"] {{
    background-color: rgba(96, 205, 255, 0.17);
    border: 1px solid rgba(96, 205, 255, 0.65);
    color: #FFFFFF;
}}

QPushButton#DangerBtn {{
    background-color: rgba(255, 122, 122, 0.12);
    border: 1px solid rgba(255, 122, 122, 0.30);
    border-radius: 7px;
    color: #FFA0A0;
    font-weight: 500;
    font-size: 12px;
    padding: 6px 10px;
}}
QPushButton#DangerBtn:hover {{
    background-color: rgba(255, 122, 122, 0.24);
    border: 1px solid rgba(255, 122, 122, 0.60);
    color: #FFFFFF;
}}

/* ── Card Action Icon Buttons ── */
QPushButton#CardActionBtn {{
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 6px;
    min-width: 26px;
    max-width: 26px;
    min-height: 26px;
    max-height: 26px;
    padding: 0px;
}}
QPushButton#CardActionBtn:hover {{
    background-color: rgba(255, 255, 255, 0.15);
    border: 1px solid rgba(255, 255, 255, 0.16);
}}
QPushButton#CardActionBtn[pinned="true"] {{
    background-color: rgba(245, 183, 73, 0.17);
    border: 1px solid rgba(245, 183, 73, 0.48);
}}
QPushButton#CardActionBtn[danger="true"]:hover {{
    background-color: rgba(255, 122, 122, 0.25);
    border: 1px solid rgba(255, 122, 122, 0.55);
}}

/* ── Layered Fluent Clipboard Cards ── */
QFrame#ClipboardCard {{
    background-color: {SURFACE_CARD};
    border: 1px solid rgba(255, 255, 255, 0.075);
    border-top: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 9px;
}}
QFrame#ClipboardCard:hover {{
    background-color: {SURFACE_CARD_HOVER};
    border: 1px solid rgba(255, 255, 255, 0.13);
}}
QFrame#ClipboardCard[highlighted="true"] {{
    background-color: {SURFACE_CARD_ACTIVE};
    border: 1px solid rgba(255, 255, 255, 0.17);
}}
QFrame#ClipboardCard[multiSelected="true"] {{
    background-color: rgba(96, 205, 255, 0.13);
    border: 1px solid rgba(96, 205, 255, 0.55);
}}

/* ── Emoji / Kaomoji / Symbol / GIF Tiles ── */
QPushButton#EmojiTile {{
    background-color: rgba(255, 255, 255, 0.02);
    border: 1px solid transparent;
    border-radius: 8px;
    padding: 2px;
    font-size: 10px;
    color: {TEXT_SECONDARY};
}}
QPushButton#EmojiTile:hover, QPushButton#EmojiTile[kbFocused="true"] {{
    background-color: #33333A;
    border: 1px solid rgba(96, 205, 255, 0.65);
}}

QPushButton#KaomojiTile {{
    background-color: {SURFACE_CARD};
    border: 1px solid rgba(255, 255, 255, 0.075);
    border-top: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 8px;
    color: {TEXT_PRIMARY};
    font-family: "DejaVu Sans", "NanumGothic", "Liberation Sans", sans-serif;
    font-size: 12px;
    padding: 4px 6px;
}}
QPushButton#KaomojiTile:hover, QPushButton#KaomojiTile[kbFocused="true"] {{
    background-color: {SURFACE_CARD_HOVER};
    border: 1px solid rgba(96, 205, 255, 0.62);
}}

QPushButton#AsciiArtTile {{
    background-color: {SURFACE_CARD};
    border: 1px solid rgba(255, 255, 255, 0.075);
    border-top: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 9px;
    color: {TEXT_PRIMARY};
    font-family: "DejaVu Sans Mono", "Inconsolata", "Liberation Mono", monospace;
    font-size: 11px;
    padding: 8px 10px;
    text-align: left;
}}
QPushButton#AsciiArtTile:hover, QPushButton#AsciiArtTile[kbFocused="true"] {{
    background-color: {SURFACE_CARD_HOVER};
    border: 1px solid rgba(96, 205, 255, 0.65);
    color: #FFFFFF;
}}

QPushButton#SymbolTile {{
    background-color: {SURFACE_CARD};
    border: 1px solid rgba(255, 255, 255, 0.075);
    border-top: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 7px;
    color: {TEXT_PRIMARY};
    font-family: "DejaVu Sans", "FreeSans", "OpenSymbol", sans-serif;
    font-size: 16px;
    padding: 0px;
}}
QPushButton#SymbolTile:hover, QPushButton#SymbolTile[kbFocused="true"] {{
    background-color: {SURFACE_CARD_HOVER};
    border: 1px solid rgba(96, 205, 255, 0.65);
    color: #FFFFFF;
}}

QFrame#GifTile {{
    background-color: {SURFACE_CARD};
    border: 1px solid rgba(255, 255, 255, 0.075);
    border-top: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 9px;
}}
QFrame#GifTile:hover {{
    border: 1px solid rgba(96, 205, 255, 0.62);
    background-color: {SURFACE_CARD_HOVER};
}}

QFrame#SelectionBar {{
    background-color: rgba(96, 205, 255, 0.11);
    border: 1px solid rgba(96, 205, 255, 0.35);
    border-radius: 7px;
}}

QFrame#SettingsSection {{
    background-color: #26262B;
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 9px;
}}

QLabel#SectionTitle {{
    color: {TEXT_SECONDARY};
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.6px;
}}

/* ── Content-Type Micro Badges ── */
QLabel#TypeBadge {{
    background-color: rgba(96, 205, 255, 0.15);
    color: #82D8FF;
    border-radius: 4px;
    padding: 1px 5px;
    font-size: 10px;
    font-weight: 700;
}}
QLabel#TypeBadge[kind="url"] {{
    background-color: rgba(108, 203, 95, 0.15);
    color: #8BE07E;
}}
QLabel#TypeBadge[kind="file"] {{
    background-color: rgba(245, 183, 73, 0.16);
    color: #F7C86E;
}}
QLabel#TypeBadge[kind="color"] {{
    background-color: rgba(244, 114, 182, 0.16);
    color: #F9A8D4;
}}
QLabel#TypeBadge[kind="image"] {{
    background-color: rgba(180, 160, 255, 0.16);
    color: #C8B8FF;
}}
QLabel#TypeBadge[kind="label"] {{
    background-color: rgba(245, 183, 73, 0.20);
    color: #FFD27D;
    border: 1px solid rgba(245, 183, 73, 0.35);
}}

QLabel#MetaLabel {{
    color: {TEXT_MUTED};
    font-size: 11px;
}}
QLabel#IndexBadge {{
    color: rgba(185, 188, 198, 0.55);
    font-size: 10px;
    font-weight: 600;
    background-color: rgba(255, 255, 255, 0.05);
    border-radius: 4px;
    padding: 1px 5px;
}}
QLabel#FooterLabel {{
    color: {TEXT_SECONDARY};
    font-size: 11px;
}}
QLabel#ToastLabel {{
    color: {ACCENT};
    font-size: 11px;
    font-weight: 600;
}}

QScrollArea {{
    background: transparent;
    border: none;
}}
QScrollArea > QWidget > QWidget {{
    background: transparent;
}}
QScrollBar:vertical {{
    background: rgba(255, 255, 255, 0.04);
    width: 12px;
    margin: 2px 0px 2px 2px;
    border-radius: 5px;
}}
QScrollBar::handle:vertical {{
    background: rgba(255, 255, 255, 0.28);
    border-radius: 5px;
    min-height: 40px;
}}
QScrollBar::handle:vertical:hover {{
    background: rgba(255, 255, 255, 0.50);
}}
QScrollBar::handle:vertical:pressed {{
    background: {ACCENT};
}}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical,
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{
    background: none;
    height: 0px;
}}
QScrollBar:horizontal {{
    height: 0px;
    background: transparent;
}}

QSlider::groove:horizontal {{
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.15);
}}
QSlider::sub-page:horizontal {{
    height: 4px;
    border-radius: 2px;
    background: {ACCENT};
}}
QSlider::handle:horizontal {{
    background: {ACCENT};
    border: 2px solid #202024;
    width: 14px;
    height: 14px;
    margin: -6px 0;
    border-radius: 8px;
}}
QSlider::handle:horizontal:hover {{
    background: {ACCENT_HOVER};
}}

QMenu {{
    background-color: #2A2A2F;
    border: 1px solid rgba(255, 255, 255, 0.13);
    border-radius: 8px;
    padding: 4px;
    color: {TEXT_PRIMARY};
}}
QMenu::item {{
    padding: 6px 18px 6px 10px;
    border-radius: 5px;
}}
QMenu::item:selected {{
    background-color: rgba(255, 255, 255, 0.10);
}}
QMenu::separator {{
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 4px 8px;
}}
"""


class ToggleSwitch(QWidget):
    """Smooth animated Windows 11 Fluent toggle switch."""

    toggled = pyqtSignal(bool)

    def __init__(self, checked: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._checked = bool(checked)
        self._offset = 1.0 if self._checked else 0.0
        self.setFixedSize(40, 20)
        self.setCursor(Qt.PointingHandCursor)
        self._anim = QPropertyAnimation(self, b"offset", self)
        self._anim.setDuration(130)
        self._anim.setEasingCurve(QEasingCurve.OutCubic)

    def isChecked(self) -> bool:
        return self._checked

    def setChecked(self, val: bool, animate: bool = True) -> None:
        val = bool(val)
        if val == self._checked:
            return
        self._checked = val
        target = 1.0 if val else 0.0
        if animate:
            self._anim.stop()
            self._anim.setStartValue(self._offset)
            self._anim.setEndValue(target)
            self._anim.start()
        else:
            self._offset = target
            self.update()

    def _get_offset(self) -> float:
        return self._offset

    def _set_offset(self, value: float) -> None:
        self._offset = float(value)
        self.update()

    offset = pyqtProperty(float, fget=_get_offset, fset=_set_offset)

    def mouseReleaseEvent(self, event) -> None:
        if event.button() == Qt.LeftButton and self.rect().contains(event.pos()):
            self.setChecked(not self._checked, animate=True)
            self.toggled.emit(self._checked)
            event.accept()
            return
        super().mouseReleaseEvent(event)

    def sizeHint(self) -> QSize:
        return QSize(40, 20)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)

        rect = QRectF(0.75, 0.75, self.width() - 1.5, self.height() - 1.5)
        radius = rect.height() / 2.0

        r = int(42 + (96 - 42) * self._offset)
        g = int(42 + (205 - 42) * self._offset)
        b = int(46 + (255 - 46) * self._offset)
        track = QColor(r, g, b, 255)
        border = QColor(150, 152, 160, 175) if not self._checked else QColor(96, 205, 255, 255)

        path = QPainterPath()
        path.addRoundedRect(rect, radius, radius)
        p.fillPath(path, track)
        p.setPen(QPen(border, 1.2))
        p.drawPath(path)

        margin = 3.5
        knob_d = self.height() - margin * 2.0
        x_start = margin
        x_end = self.width() - margin - knob_d
        knob_x = x_start + (x_end - x_start) * self._offset

        p.setPen(Qt.NoPen)
        p.setBrush(QColor("#0F172A") if self._checked else QColor("#D4D6DC"))
        p.drawEllipse(QRectF(knob_x, margin, knob_d, knob_d))
        p.end()
