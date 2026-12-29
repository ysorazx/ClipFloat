"""ClipFloat Graphite — Liquid Glass Dark stylesheet & custom controls."""

from __future__ import annotations

from PyQt5.QtCore import QEasingCurve, QPropertyAnimation, QRectF, QSize, Qt, pyqtProperty, pyqtSignal
from PyQt5.QtGui import QColor, QPainter, QPainterPath, QPen
from PyQt5.QtWidgets import QWidget

# ClipFloat Graphite Liquid-Glass palette (pixel-sampled from ClipFloat-Graphite spec)
ACCENT = "#6ACCFB"
ACCENT_HOVER = "#86DAFF"
ACCENT_TEXT = "#0A1924"
WHITE_CTA = "#F4F4F6"
WHITE_CTA_HOVER = "#FFFFFF"
WHITE_CTA_TEXT = "#111113"
PIN_GOLD = "#F5B749"
SELECT_CYAN = "#6ACCFB"
DANGER = "#FF8B82"
DANGER_BORDER = "#E5837B"
SUCCESS = "#6CCB5F"

SURFACE_BASE = "#1B1C1E"
SURFACE_HEADER = "#242527"
SURFACE_CARD = "#262729"
SURFACE_CARD_HOVER = "#343538"
SURFACE_CARD_ACTIVE = "#484A4D"

TEXT_PRIMARY = "#F4F4F6"
TEXT_SECONDARY = "#C8C9CE"
TEXT_MUTED = "#8E9098"


APP_QSS = f"""
QWidget {{
    color: {TEXT_PRIMARY};
    font-family: "Inter", "Liberation Sans", "DejaVu Sans", sans-serif;
    font-size: 12px;
}}

/* ── Master Top Navigation Tabs (Liquid Graphite Glass) ── */
QPushButton#MasterTabBtn {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 9px;
    padding: 0px 0px 3px 0px;
    color: {TEXT_SECONDARY};
}}
QPushButton#MasterTabBtn:hover {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.14);
    color: #FFFFFF;
}}
QPushButton#MasterTabBtn[active="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 rgba(255, 255, 255, 0.24),
        stop:1 rgba(255, 255, 255, 0.12)
    );
    border: 1px solid rgba(255, 255, 255, 0.30);
    color: #FFFFFF;
}}

/* ── Header Utility Icon Buttons ── */
QPushButton#HeaderIconBtn {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 9px;
    min-width: 34px;
    max-width: 34px;
    min-height: 32px;
    max-height: 32px;
    padding: 0px;
}}
QPushButton#HeaderIconBtn:hover {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.16);
}}
QPushButton#HeaderIconBtn[active="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 rgba(255, 255, 255, 0.24),
        stop:1 rgba(255, 255, 255, 0.12)
    );
    border: 1px solid rgba(255, 255, 255, 0.30);
}}
QPushButton#HeaderIconBtn[keepActive="true"] {{
    background-color: rgba(106, 204, 251, 0.16);
    border: 1px solid rgba(106, 204, 251, 0.50);
}}
QPushButton#HeaderIconBtn[paused="true"] {{
    background-color: rgba(245, 183, 73, 0.14);
    border: 1px solid rgba(245, 183, 73, 0.42);
}}

/* ── Search Input (Recessed Graphite Glass Well) ── */
QFrame#SearchBox {{
    background-color: #17181A;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 10px;
}}
QFrame#SearchBox[focused="true"] {{
    background-color: #151618;
    border: 1px solid rgba(106, 204, 251, 0.60);
    border-bottom: 2px solid {ACCENT};
}}
QLineEdit#SearchInput {{
    background: transparent;
    border: none;
    padding: 6px 4px;
    color: {TEXT_PRIMARY};
    font-size: 12.5px;
    selection-background-color: rgba(106, 204, 251, 0.35);
}}

/* ── Drawer Inputs, SpinBoxes & ComboBoxes ── */
QLineEdit#DrawerInput, QPlainTextEdit#DrawerEditor, QSpinBox, QDoubleSpinBox, QComboBox {{
    background-color: #191A1C;
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 9px;
    padding: 6px 10px;
    color: {TEXT_PRIMARY};
    selection-background-color: rgba(106, 204, 251, 0.35);
}}
QLineEdit#DrawerInput:focus, QPlainTextEdit#DrawerEditor:focus, QSpinBox:focus, QDoubleSpinBox:focus, QComboBox:focus {{
    background-color: #161719;
    border: 1px solid {ACCENT};
}}
QSpinBox, QDoubleSpinBox {{
    padding-right: 22px;
}}
QSpinBox::up-button, QDoubleSpinBox::up-button,
QSpinBox::down-button, QDoubleSpinBox::down-button {{
    subcontrol-origin: border;
    width: 22px;
    border: none;
    background: transparent;
}}
QSpinBox::up-button, QDoubleSpinBox::up-button {{
    subcontrol-position: top right;
}}
QSpinBox::down-button, QDoubleSpinBox::down-button {{
    subcontrol-position: bottom right;
}}
QSpinBox::up-arrow, QDoubleSpinBox::up-arrow,
QSpinBox::down-arrow, QDoubleSpinBox::down-arrow {{
    width: 0px;
    height: 0px;
    border: none;
    image: none;
}}
QComboBox::drop-down {{
    border: none;
    width: 26px;
    background: transparent;
}}
QComboBox::down-arrow {{
    width: 0px;
    height: 0px;
    border: none;
    image: none;
}}
QComboBox QAbstractItemView {{
    background-color: #28292B;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 9px;
    padding: 4px;
    selection-background-color: rgba(255, 255, 255, 0.16);
    color: {TEXT_PRIMARY};
    outline: none;
}}
QPlainTextEdit#DrawerEditor {{
    background-color: #232427;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 12px;
    padding: 12px;
    color: #F2F2F5;
    font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", "Liberation Mono", monospace;
    font-size: 12.5px;
}}
QPlainTextEdit#DumpPreview {{
    background-color: #1D1E20;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 11px;
    padding: 9px 10px;
    color: #E8E9EC;
    font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", "Liberation Mono", monospace;
    font-size: 11.5px;
}}

/* ── Sub-filter Full-Rounded Monochrome Glass Pills ── */
QPushButton#FilterPill {{
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 12px;
    color: #DCDCE0;
    font-size: 11.5px;
    font-weight: 500;
    padding: 4px 11px;
}}
QPushButton#FilterPill:hover {{
    background-color: rgba(255, 255, 255, 0.12);
    border: 1px solid rgba(255, 255, 255, 0.30);
    color: #FFFFFF;
}}
QPushButton#FilterPill[active="true"] {{
    background-color: #F7F7F8;
    border: 1px solid #FFFFFF;
    color: {WHITE_CTA_TEXT};
    font-weight: 700;
}}

/* ── Primary Cyan, Primary White, Secondary Glass, Chip & Danger Buttons ── */
QPushButton#PrimaryBtn {{
    background-color: {ACCENT};
    border: 1px solid #8CE0FF;
    border-radius: 10px;
    color: {ACCENT_TEXT};
    font-weight: 700;
    font-size: 12.5px;
    padding: 8px 14px;
}}
QPushButton#PrimaryBtn:hover {{
    background-color: {ACCENT_HOVER};
}}
QPushButton#PrimaryBtn:disabled {{
    background-color: rgba(106, 204, 251, 0.28);
    border: 1px solid rgba(106, 204, 251, 0.25);
    color: rgba(255, 255, 255, 0.40);
}}

QPushButton#WhiteBtn {{
    background-color: {WHITE_CTA};
    border: 1px solid #FFFFFF;
    border-radius: 10px;
    color: {WHITE_CTA_TEXT};
    font-weight: 700;
    font-size: 12.5px;
    padding: 8px 14px;
}}
QPushButton#WhiteBtn:hover {{
    background-color: {WHITE_CTA_HOVER};
}}
QPushButton#WhiteBtn:disabled {{
    background-color: rgba(244, 244, 246, 0.24);
    border: 1px solid rgba(255, 255, 255, 0.16);
    color: rgba(255, 255, 255, 0.40);
}}

QPushButton#WhiteChipBtn {{
    background-color: {WHITE_CTA};
    border: 1px solid #FFFFFF;
    border-radius: 8px;
    color: {WHITE_CTA_TEXT};
    font-weight: 700;
    font-size: 11.5px;
    padding: 4px 11px;
}}
QPushButton#WhiteChipBtn:hover {{
    background-color: {WHITE_CTA_HOVER};
}}

QPushButton#SecondaryBtn {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 rgba(255, 255, 255, 0.12),
        stop:1 rgba(255, 255, 255, 0.05)
    );
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 10px;
    color: {TEXT_PRIMARY};
    font-weight: 600;
    font-size: 12px;
    padding: 7px 12px;
}}
QPushButton#SecondaryBtn:hover {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 rgba(255, 255, 255, 0.19),
        stop:1 rgba(255, 255, 255, 0.09)
    );
    border: 1px solid rgba(255, 255, 255, 0.34);
}}

QPushButton#ChipBtn {{
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.20);
    border-radius: 11px;
    color: #E4E4E7;
    font-size: 11.5px;
    font-weight: 500;
    padding: 4px 10px;
}}
QPushButton#ChipBtn:hover {{
    background-color: rgba(255, 255, 255, 0.14);
    border: 1px solid rgba(255, 255, 255, 0.32);
    color: #FFFFFF;
}}
QPushButton#ChipBtn[active="true"] {{
    background-color: #F7F7F8;
    border: 1px solid #FFFFFF;
    color: {WHITE_CTA_TEXT};
    font-weight: 700;
}}
QPushButton#ChipBtn[danger="true"] {{
    background-color: rgba(255, 130, 120, 0.10);
    border: 1px solid rgba(235, 130, 122, 0.52);
    color: #FF8E85;
    font-weight: 600;
}}
QPushButton#ChipBtn[danger="true"]:hover {{
    background-color: rgba(255, 130, 120, 0.22);
    border: 1px solid #FF9A92;
    color: #FFFFFF;
}}

QPushButton#DangerBtn {{
    background-color: rgba(45, 33, 33, 0.90);
    border: 1px solid {DANGER_BORDER};
    border-radius: 10px;
    color: #FFA49B;
    font-weight: 600;
    font-size: 12px;
    padding: 7px 12px;
}}
QPushButton#DangerBtn:hover {{
    background-color: rgba(235, 115, 108, 0.22);
    border: 1px solid #FFABA3;
    color: #FFFFFF;
}}

/* ── Card Action Icon Buttons (Frosted Glass Squares) ── */
QPushButton#CardActionBtn {{
    background-color: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 7px;
    min-width: 28px;
    max-width: 28px;
    min-height: 28px;
    max-height: 28px;
    padding: 0px;
}}
QPushButton#CardActionBtn:hover {{
    background-color: rgba(255, 255, 255, 0.18);
    border: 1px solid rgba(255, 255, 255, 0.42);
}}
QPushButton#CardActionBtn[pinned="true"] {{
    background-color: rgba(245, 183, 73, 0.18);
    border: 1px solid rgba(245, 183, 73, 0.50);
}}
QPushButton#CardActionBtn[danger="true"]:hover {{
    background-color: rgba(255, 122, 115, 0.24);
    border: 1px solid rgba(255, 138, 130, 0.62);
}}

/* ── Layered Liquid-Graphite Clipboard Cards ── */
QFrame#ClipboardCard {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #28292B,
        stop:1 #222325
    );
    border: 1px solid rgba(255, 255, 255, 0.16);
    border-radius: 12px;
}}
QFrame#ClipboardCard:hover {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #35373A,
        stop:1 #2D2F32
    );
    border: 1px solid rgba(255, 255, 255, 0.30);
}}
QFrame#ClipboardCard[highlighted="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #4F5154,
        stop:0.55 #424447,
        stop:1 #47494C
    );
    border: 1px solid rgba(255, 255, 255, 0.52);
}}
QFrame#ClipboardCard[multiSelected="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #4B4D50,
        stop:1 #3F4144
    );
    border: 1px solid rgba(255, 255, 255, 0.52);
}}

/* ── Emoji / Kaomoji / Symbol / GIF Glass Tiles ── */
QPushButton#EmojiTile {{
    background-color: #232426;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 9px;
    padding: 2px;
    font-size: 10px;
    color: {TEXT_SECONDARY};
}}
QPushButton#EmojiTile:hover, QPushButton#EmojiTile[kbFocused="true"] {{
    background-color: #2E3034;
    border: 1.5px solid {ACCENT};
}}

QPushButton#KaomojiTile {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #292A2D,
        stop:1 #222325
    );
    border: 1px solid rgba(255, 255, 255, 0.16);
    border-radius: 10px;
    color: {TEXT_PRIMARY};
    font-family: "DejaVu Sans", "NanumGothic", "Liberation Sans", sans-serif;
    font-size: 12px;
    padding: 5px 8px;
}}
QPushButton#KaomojiTile:hover, QPushButton#KaomojiTile[kbFocused="true"] {{
    background-color: #34363A;
    border: 1.5px solid {ACCENT};
}}

QPushButton#AsciiArtTile {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #292A2D,
        stop:1 #222325
    );
    border: 1px solid rgba(255, 255, 255, 0.17);
    border-radius: 11px;
    color: #F2F2F5;
    font-family: "JetBrains Mono", "DejaVu Sans Mono", "Inconsolata", "Liberation Mono", monospace;
    font-size: 11px;
    padding: 8px 10px;
    text-align: left;
}}
QPushButton#AsciiArtTile:hover, QPushButton#AsciiArtTile[kbFocused="true"] {{
    background-color: #34363A;
    border: 1.5px solid {ACCENT};
    color: #FFFFFF;
}}

QPushButton#SymbolTile {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #28292B,
        stop:1 #222325
    );
    border: 1px solid rgba(255, 255, 255, 0.15);
    border-radius: 9px;
    color: {TEXT_PRIMARY};
    font-family: "DejaVu Sans", "FreeSans", "OpenSymbol", sans-serif;
    font-size: 16px;
    padding: 0px;
}}
QPushButton#SymbolTile:hover, QPushButton#SymbolTile[kbFocused="true"] {{
    background-color: #35373B;
    border: 1.5px solid {ACCENT};
    color: #FFFFFF;
}}

QFrame#SelectionBar {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 rgba(255, 255, 255, 0.17),
        stop:1 rgba(255, 255, 255, 0.09)
    );
    border: 1px solid rgba(255, 255, 255, 0.28);
    border-radius: 10px;
}}
QFrame#SelectionBar QPushButton#ChipBtn {{
    border-radius: 7px;
    padding: 4px 8px;
    font-size: 11px;
}}
QFrame#SelectionBar QPushButton#WhiteChipBtn {{
    border-radius: 7px;
    padding: 4px 10px;
    font-size: 11px;
}}

QFrame#SettingsSection {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #28292B,
        stop:1 #212224
    );
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 12px;
}}

QLabel#SectionTitle {{
    color: #B4B6BE;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.7px;
}}

/* ── Content-Type Frosted Micro Badges ── */
QLabel#TypeBadge {{
    background-color: rgba(106, 204, 251, 0.16);
    border: 1px solid rgba(106, 204, 251, 0.34);
    color: #9ADFFF;
    border-radius: 6px;
    padding: 1px 7px;
    font-size: 10px;
    font-weight: 700;
}}
QLabel#TypeBadge[kind="url"] {{
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.22);
    color: #E8E9EC;
}}
QLabel#TypeBadge[kind="file"] {{
    background-color: rgba(106, 204, 251, 0.16);
    border: 1px solid rgba(106, 204, 251, 0.34);
    color: #9ADFFF;
}}
QLabel#TypeBadge[kind="color"] {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.22);
    color: #F4F4F6;
}}
QLabel#TypeBadge[kind="image"] {{
    background-color: rgba(106, 204, 251, 0.16);
    border: 1px solid rgba(106, 204, 251, 0.34);
    color: #9ADFFF;
}}
QLabel#TypeBadge[kind="label"] {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.24);
    color: #F0F0F2;
}}

QLabel#MetaLabel {{
    color: {TEXT_MUTED};
    font-size: 11px;
}}
QLabel#IndexBadge {{
    color: #DCDDE2;
    font-size: 10.5px;
    font-weight: 600;
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 6px;
    padding: 1px 6px;
    min-width: 14px;
}}
QLabel#FooterLabel {{
    color: #D2D3D8;
    font-size: 11.5px;
}}
QLabel#ToastLabel {{
    color: #F4F4F6;
    background-color: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 7px;
    padding: 2px 10px;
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
    margin: 2px 0px 2px 3px;
    border-radius: 4px;
}}
QScrollBar::handle:vertical {{
    background: #8E9094;
    border-radius: 4px;
    min-height: 40px;
}}
QScrollBar::handle:vertical:hover {{
    background: #B8BAC0;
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
    background: rgba(255, 255, 255, 0.22);
}}
QSlider::sub-page:horizontal {{
    height: 4px;
    border-radius: 2px;
    background: {ACCENT};
}}
QSlider::handle:horizontal {{
    background: #78D2FC;
    border: 1.5px solid rgba(255, 255, 255, 0.45);
    width: 14px;
    height: 14px;
    margin: -6px 0;
    border-radius: 8px;
}}
QSlider::handle:horizontal:hover {{
    background: {ACCENT_HOVER};
}}

QMenu {{
    background-color: #28292B;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 11px;
    padding: 6px;
    color: {TEXT_PRIMARY};
}}
QMenu::item {{
    padding: 6px 22px 6px 10px;
    border-radius: 7px;
    font-size: 12px;
}}
QMenu::item:selected {{
    background-color: rgba(255, 255, 255, 0.18);
    color: #FFFFFF;
}}
QMenu::icon {{
    padding-left: 6px;
}}
QMenu::separator {{
    height: 1px;
    background: rgba(255, 255, 255, 0.12);
    margin: 5px 8px;
}}
"""


class ToggleSwitch(QWidget):
    """Smooth animated ClipFloat Graphite toggle switch (cyan ON + dark knob, dark glass OFF + white knob)."""

    toggled = pyqtSignal(bool)

    def __init__(self, checked: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._checked = bool(checked)
        self._offset = 1.0 if self._checked else 0.0
        self.setFixedSize(42, 22)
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
        return QSize(42, 22)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)

        rect = QRectF(0.75, 0.75, self.width() - 1.5, self.height() - 1.5)
        radius = rect.height() / 2.0

        r = int(52 + (106 - 52) * self._offset)
        g = int(53 + (204 - 53) * self._offset)
        b = int(56 + (251 - 56) * self._offset)
        track = QColor(r, g, b, 255)
        border = QColor(255, 255, 255, 95) if not self._checked else QColor(126, 214, 255, 255)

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
        p.setBrush(QColor("#111720") if self._checked else QColor("#F4F4F6"))
        p.drawEllipse(QRectF(knob_x, margin, knob_d, knob_d))
        p.end()
