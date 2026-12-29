"""ClipFloat Graphite — Pixel-exact Liquid Glass Dark stylesheet, bundled fonts & controls."""

from __future__ import annotations

from pathlib import Path

from PyQt5.QtCore import QEasingCurve, QPropertyAnimation, QRectF, QSize, Qt, pyqtProperty, pyqtSignal
from PyQt5.QtGui import QColor, QFontDatabase, QPainter, QPainterPath, QPen
from PyQt5.QtWidgets import QApplication, QWidget

# ClipFloat Graphite Liquid-Glass palette (pixel-sampled from ClipFloat-Graphite spec)
ACCENT = "#6ACCFB"
ACCENT_HOVER = "#86DAFF"
ACCENT_TEXT = "#0A1924"
WHITE_CTA = "#F5F5F7"
WHITE_CTA_HOVER = "#FFFFFF"
WHITE_CTA_TEXT = "#111113"
PIN_GOLD = "#F5B749"
SELECT_CYAN = "#6ACCFB"
DANGER = "#FF8B82"
DANGER_BORDER = "#E5837B"
SUCCESS = "#6CCB5F"

SURFACE_BASE = "#1B1C1E"
SURFACE_HEADER = "#232426"
SURFACE_CARD = "#262729"
SURFACE_CARD_HOVER = "#343538"
SURFACE_CARD_ACTIVE = "#484A4D"

TEXT_PRIMARY = "#F4F4F6"
TEXT_SECONDARY = "#D0D2D8"
TEXT_MUTED = "#B0B2BA"

def load_bundled_fonts() -> None:
    """Register bundled SIL-OFL Inter & JetBrains Mono static TTFs once per QApplication."""
    app = QApplication.instance()
    if app is None or app.property("_clipfloat_fonts_loaded"):
        return
    fonts_dir = Path(__file__).resolve().parent / "fonts"
    if fonts_dir.is_dir():
        for ttf in sorted(fonts_dir.glob("*.ttf")):
            try:
                QFontDatabase.addApplicationFont(str(ttf))
            except Exception:
                pass
    app.setProperty("_clipfloat_fonts_loaded", True)


APP_QSS = f"""
QWidget {{
    color: {TEXT_PRIMARY};
    font-family: "Inter", "Liberation Sans", "DejaVu Sans", sans-serif;
    font-size: 12px;
}}

QToolTip {{
    background-color: #242528;
    color: #F4F4F6;
    border: 1px solid #525356;
    border-radius: 7px;
    padding: 4px 8px;
    font-size: 11px;
}}

/* ── Master Top Navigation Tabs (Liquid Graphite Glass) ── */
QPushButton#MasterTabBtn {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 10px;
    padding: 0px 0px 2px 0px;
    color: {TEXT_SECONDARY};
}}
QPushButton#MasterTabBtn:hover {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.15);
    color: #FFFFFF;
}}
QPushButton#MasterTabBtn[active="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 rgba(255, 255, 255, 0.23),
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
    min-height: 34px;
    max-height: 34px;
    padding: 0px;
}}
QPushButton#HeaderIconBtn:hover {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.16);
}}
QPushButton#HeaderIconBtn[active="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 rgba(255, 255, 255, 0.23),
        stop:1 rgba(255, 255, 255, 0.12)
    );
    border: 1px solid rgba(255, 255, 255, 0.30);
}}
QPushButton#HeaderIconBtn[keepActive="true"] {{
    background-color: rgba(106, 204, 251, 0.18);
    border: 1px solid rgba(106, 204, 251, 0.48);
}}
QPushButton#HeaderIconBtn[paused="true"] {{
    background-color: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.20);
}}

/* ── Search Input (Recessed Graphite Glass Well — subtle #858484 gray rim) ── */
QFrame#SearchBox {{
    background-color: rgba(20, 21, 23, 0.94);
    border: 1px solid rgba(133, 132, 132, 0.72);
    border-radius: 9px;
    min-height: 34px;
    max-height: 34px;
}}
QFrame#SearchBox[focused="true"] {{
    background-color: rgba(18, 19, 21, 0.97);
    border: 1px solid #858484;
}}
QLineEdit#SearchInput {{
    background: transparent;
    border: none;
    padding: 4px 2px;
    color: {TEXT_PRIMARY};
    font-size: 13px;
    selection-background-color: rgba(106, 204, 251, 0.35);
}}

/* ── Drawer Inputs, SpinBoxes & ComboBoxes ── */
QLineEdit#DrawerInput, QPlainTextEdit#DrawerEditor, QSpinBox, QDoubleSpinBox, QComboBox {{
    background-color: #191A1C;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 8px;
    padding: 4px 9px;
    color: {TEXT_PRIMARY};
    font-size: 11px;
    selection-background-color: rgba(106, 204, 251, 0.35);
}}
QLineEdit#DrawerInput:focus, QSpinBox:focus, QDoubleSpinBox:focus, QComboBox:focus {{
    background-color: #161719;
    border: 1px solid {ACCENT};
}}
QSpinBox, QDoubleSpinBox {{
    padding-right: 22px;
    min-height: 18px;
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
    width: 24px;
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
    border: 1px solid rgba(255, 255, 255, 0.26);
    border-radius: 12px;
    padding: 13px;
    color: #F4F4F6;
    font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", monospace;
    font-size: 12px;
}}
QPlainTextEdit#DrawerEditor:focus {{
    background-color: #232427;
    border: 1px solid rgba(255, 255, 255, 0.36);
}}
QPlainTextEdit#DumpPreview {{
    background-color: #1D1E20;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 10px;
    padding: 7px 9px;
    color: #ECEEF2;
    font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", monospace;
    font-size: 11px;
}}
QPlainTextEdit#DumpPreview QScrollBar:vertical {{
    background: rgba(255, 255, 255, 0.05);
    width: 8px;
    margin: 2px 0px 2px 2px;
    border-radius: 3px;
}}

/* ── Sub-filter Full-Rounded Monochrome Glass Pills (exact #484848 unselected rim) ── */
QPushButton#FilterPill {{
    background-color: rgba(255, 255, 255, 0.04);
    border: 1px solid #484848;
    border-radius: 10px;
    color: #E2E3E8;
    font-size: 11px;
    font-weight: 500;
    padding: 2px 6px;
    min-height: 16px;
}}
QPushButton#FilterPill:hover {{
    background-color: rgba(255, 255, 255, 0.11);
    border: 1px solid #6C6C70;
    color: #FFFFFF;
}}
QPushButton#FilterPill[active="true"] {{
    background-color: #F8F8F9;
    border: 1px solid #FFFFFF;
    color: {WHITE_CTA_TEXT};
    font-weight: 600;
}}

/* ── Primary Cyan, Primary White, Secondary Glass, Chip & Danger Buttons ── */
QPushButton#PrimaryBtn {{
    background-color: {ACCENT};
    border: 1px solid #8CE0FF;
    border-radius: 10px;
    color: {ACCENT_TEXT};
    font-weight: 700;
    font-size: 12px;
    padding: 7px 14px;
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
    font-size: 12px;
    padding: 7px 14px;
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
    border-radius: 7px;
    color: {WHITE_CTA_TEXT};
    font-weight: 600;
    font-size: 11px;
    padding: 3px 10px;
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
    padding: 6px 12px;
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
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid #484848;
    border-radius: 11px;
    color: #E4E5EA;
    font-size: 11px;
    font-weight: 500;
    padding: 3px 11px;
}}
QPushButton#ChipBtn:hover {{
    background-color: rgba(255, 255, 255, 0.13);
    border: 1px solid #6C6C70;
    color: #FFFFFF;
}}
QPushButton#ChipBtn[active="true"] {{
    background-color: #F8F8F9;
    border: 1px solid #FFFFFF;
    color: {WHITE_CTA_TEXT};
    font-weight: 600;
}}
QPushButton#ChipBtn[danger="true"] {{
    background-color: rgba(255, 130, 120, 0.10);
    border: 1px solid rgba(235, 130, 122, 0.54);
    color: #FF8E85;
    font-weight: 600;
}}
QPushButton#ChipBtn[danger="true"]:hover {{
    background-color: rgba(255, 130, 120, 0.22);
    border: 1px solid #FF9A92;
    color: #FFFFFF;
}}

/* Settings preset buttons are sleek 7px rounded rectangles (matches 07-History-and-Hotkeys) */
QFrame#SettingsSection QPushButton#ChipBtn {{
    border-radius: 7px;
    padding: 3px 9px;
    font-size: 11px;
}}

QPushButton#DangerBtn {{
    background-color: rgba(45, 33, 33, 0.90);
    border: 1px solid {DANGER_BORDER};
    border-radius: 9px;
    color: #FFA49B;
    font-weight: 600;
    font-size: 12px;
    padding: 6px 12px;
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
    min-width: 26px;
    max-width: 26px;
    min-height: 26px;
    max-height: 26px;
    padding: 0px;
}}
QPushButton#ImgEyeBtn {{
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.26);
    border-radius: 7px;
    min-width: 34px;
    max-width: 34px;
    min-height: 26px;
    max-height: 26px;
    padding: 0px;
}}
QPushButton#ImgEyeBtn:hover {{
    background-color: rgba(255, 255, 255, 0.18);
    border: 1px solid rgba(255, 255, 255, 0.42);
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
        x1:0, y1:0, x2:0.8, y2:1,
        stop:0 #2E2F32,
        stop:0.55 #27282A,
        stop:1 #252628
    );
    border: 1px solid rgba(255, 255, 255, 0.19);
    border-radius: 12px;
}}
QFrame#ClipboardCard:hover {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0.8, y2:1,
        stop:0 #3B3C3F,
        stop:1 #2F3033
    );
    border: 1px solid rgba(255, 255, 255, 0.34);
}}
QFrame#ClipboardCard[highlighted="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0.85, y2:1,
        stop:0 #5A5B5D,
        stop:0.48 #464749,
        stop:1 #4B4C4F
    );
    border: 1px solid rgba(255, 255, 255, 0.62);
}}
QFrame#ClipboardCard[multiSelected="true"] {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0.85, y2:1,
        stop:0 #545557,
        stop:1 #424346
    );
    border: 1px solid rgba(255, 255, 255, 0.56);
}}
QFrame#ClipboardCard[highlighted="true"] QLabel#MetaLabel,
QFrame#ClipboardCard[multiSelected="true"] QLabel#MetaLabel {{
    color: #DADCE2;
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
    background-color: #2D2F33;
    border: 1.6px solid {ACCENT};
}}

QPushButton#KaomojiTile {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #292A2D,
        stop:1 #222325
    );
    border: 1px solid rgba(255, 255, 255, 0.17);
    border-radius: 10px;
    color: {TEXT_PRIMARY};
    font-family: "DejaVu Sans", "NanumGothic", "Liberation Sans", sans-serif;
    font-size: 12px;
    padding: 4px 8px;
}}
QPushButton#KaomojiTile:hover, QPushButton#KaomojiTile[kbFocused="true"] {{
    background-color: #34363A;
    border: 1.6px solid {ACCENT};
}}

QPushButton#AsciiArtTile {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #292A2D,
        stop:1 #222325
    );
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 10px;
    color: #F4F4F6;
    font-family: "JetBrains Mono", "DejaVu Sans Mono", "Inconsolata", monospace;
    font-size: 11px;
    padding: 6px 10px;
    text-align: left;
}}
QPushButton#AsciiArtTile:hover, QPushButton#AsciiArtTile[kbFocused="true"] {{
    background-color: #34363A;
    border: 1.6px solid {ACCENT};
    color: #FFFFFF;
}}

QPushButton#SymbolTile {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #28292B,
        stop:1 #222325
    );
    border: 1px solid rgba(255, 255, 255, 0.16);
    border-radius: 9px;
    color: {TEXT_PRIMARY};
    font-family: "DejaVu Sans", "FreeSans", "OpenSymbol", sans-serif;
    font-size: 17px;
    padding: 0px;
}}
QPushButton#SymbolTile:hover, QPushButton#SymbolTile[kbFocused="true"] {{
    background-color: #35373B;
    border: 1.6px solid {ACCENT};
    color: #FFFFFF;
}}

QFrame#SelectionBar {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:1, y2:0,
        stop:0 rgba(88, 89, 92, 0.90),
        stop:0.5 rgba(72, 73, 76, 0.88),
        stop:1 rgba(64, 65, 68, 0.88)
    );
    border: 1px solid rgba(255, 255, 255, 0.34);
    border-radius: 9px;
}}
QFrame#SelectionBar QPushButton#ChipBtn {{
    border-radius: 7px;
    padding: 2px 7px;
    font-size: 11px;
}}
QFrame#SelectionBar QPushButton#WhiteChipBtn {{
    border-radius: 7px;
    padding: 2px 9px;
    font-size: 11px;
}}

QFrame#SettingsSection {{
    background-color: qlineargradient(
        x1:0, y1:0, x2:0, y2:1,
        stop:0 #28292B,
        stop:1 #212224
    );
    border: 1px solid rgba(255, 255, 255, 0.19);
    border-radius: 11px;
}}

QLabel#SectionTitle {{
    color: #C4C6CE;
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.6px;
}}

/* ── Content-Type Frosted Micro Badges ── */
QLabel#TypeBadge {{
    background-color: rgba(110, 175, 215, 0.22);
    border: 1px solid rgba(130, 195, 235, 0.36);
    color: #C2E6FA;
    border-radius: 6px;
    padding: 2px 8px;
    font-size: 10px;
    font-weight: 600;
}}
QLabel#TypeBadge[kind="url"] {{
    background-color: rgba(255, 255, 255, 0.09);
    border: 1px solid rgba(255, 255, 255, 0.22);
    color: #EFEFF2;
}}
QLabel#TypeBadge[kind="file"] {{
    background-color: rgba(110, 175, 215, 0.22);
    border: 1px solid rgba(130, 195, 235, 0.36);
    color: #C2E6FA;
}}
QLabel#TypeBadge[kind="color"] {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.22);
    color: #F4F4F6;
}}
QLabel#TypeBadge[kind="image"] {{
    background-color: rgba(110, 175, 215, 0.22);
    border: 1px solid rgba(130, 195, 235, 0.36);
    color: #C2E6FA;
}}
QLabel#TypeBadge[kind="label"] {{
    background-color: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.24);
    color: #F2F2F5;
}}

QLabel#MetaLabel {{
    color: {TEXT_MUTED};
    font-size: 11px;
}}
QLabel#IndexBadge {{
    color: #E2E3E8;
    font-size: 11px;
    font-weight: 500;
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 6px;
    padding: 1px 6px;
    min-width: 14px;
}}
QLabel#FooterLabel {{
    color: #E8E9EE;
    font-size: 12px;
    font-weight: 400;
}}
QLabel#FooterHint {{
    color: #E4E5EA;
    font-size: 12px;
    font-weight: 400;
}}
QLabel#ToastLabel {{
    color: #F4F4F6;
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 7px;
    padding: 2px 11px;
    font-size: 11px;
    font-weight: 500;
}}

QScrollArea {{
    background: transparent;
    border: none;
}}
QScrollArea > QWidget > QWidget {{
    background: transparent;
}}
QScrollBar:vertical {{
    background: transparent;
    width: 10px;
    margin: 2px 1px 2px 3px;
    border-radius: 3px;
}}
QScrollBar::handle:vertical {{
    background: #96989D;
    border-radius: 3px;
    min-height: 40px;
}}
QScrollBar::handle:vertical:hover {{
    background: #C4C6CC;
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
    background: #72D0FC;
    border: none;
    width: 14px;
    height: 14px;
    margin: -5px 0;
    border-radius: 7px;
}}
QSlider::handle:horizontal:hover {{
    background: {ACCENT_HOVER};
}}

QMenu {{
    background-color: #28292B;
    border: 1px solid rgba(255, 255, 255, 0.26);
    border-radius: 11px;
    padding: 5px;
    color: {TEXT_PRIMARY};
}}
QMenu::item {{
    padding: 5px 24px 5px 10px;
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
    background: rgba(255, 255, 255, 0.16);
    margin: 4px 8px;
}}
"""


class ToggleSwitch(QWidget):
    """Smooth animated ClipFloat Graphite toggle switch (38x20px, matches 07-09)."""

    toggled = pyqtSignal(bool)

    def __init__(self, checked: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._checked = bool(checked)
        self._offset = 1.0 if self._checked else 0.0
        self.setFixedSize(38, 20)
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
        return QSize(38, 20)

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)

        rect = QRectF(0.75, 0.75, self.width() - 1.5, self.height() - 1.5)
        radius = rect.height() / 2.0

        r = int(52 + (106 - 52) * self._offset)
        g = int(53 + (204 - 53) * self._offset)
        b = int(56 + (251 - 56) * self._offset)
        track = QColor(r, g, b, 255)
        border = QColor(255, 255, 255, 98) if not self._checked else QColor(126, 214, 255, 255)

        path = QPainterPath()
        path.addRoundedRect(rect, radius, radius)
        p.fillPath(path, track)
        p.setPen(QPen(border, 1.15))
        p.drawPath(path)

        margin = 3.0
        knob_d = self.height() - margin * 2.0
        x_start = margin
        x_end = self.width() - margin - knob_d
        knob_x = x_start + (x_end - x_start) * self._offset

        p.setPen(Qt.NoPen)
        p.setBrush(QColor("#111720") if self._checked else QColor("#F4F4F6"))
        p.drawEllipse(QRectF(knob_x, margin, knob_d, knob_d))
        p.end()
