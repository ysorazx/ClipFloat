//! ClipFloat Graphite — Pixel-exact Liquid Glass Dark GTK3 CSS, bundled fonts & Cairo ToggleSwitch.

use gdk::prelude::*;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::ffi::CString;
use std::fs;
use std::rc::Rc;
use std::sync::Once;
use std::time::Instant;

use crate::config::get_data_dir;

pub const ACCENT: &str = "#6ACCFB";
pub const ACCENT_HOVER: &str = "#86DAFF";
pub const ACCENT_TEXT: &str = "#0A1924";
pub const WHITE_CTA: &str = "#F5F5F7";
pub const WHITE_CTA_TEXT: &str = "#111113";
pub const PIN_GOLD: &str = "#F5B749";
pub const DANGER: &str = "#FF8B82";
pub const SUCCESS: &str = "#6CCB5F";

static BUNDLED_FONTS: &[(&str, &[u8])] = &[
    ("Inter-400.ttf", include_bytes!("../assets/fonts/Inter-400.ttf")),
    ("Inter-500.ttf", include_bytes!("../assets/fonts/Inter-500.ttf")),
    ("Inter-600.ttf", include_bytes!("../assets/fonts/Inter-600.ttf")),
    ("Inter-700.ttf", include_bytes!("../assets/fonts/Inter-700.ttf")),
    (
        "JetBrains_Mono-400.ttf",
        include_bytes!("../assets/fonts/JetBrains_Mono-400.ttf"),
    ),
    (
        "JetBrains_Mono-500.ttf",
        include_bytes!("../assets/fonts/JetBrains_Mono-500.ttf"),
    ),
];

static FONTS_ONCE: Once = Once::new();

/// Extract bundled Inter + JetBrains Mono static TTFs into data dir & register with Fontconfig in-process.
pub fn load_bundled_fonts() {
    FONTS_ONCE.call_once(|| {
        let fonts_dir = get_data_dir().join("fonts");
        let _ = fs::create_dir_all(&fonts_dir);
        let mut paths = Vec::new();
        for (name, bytes) in BUNDLED_FONTS {
            let p = fonts_dir.join(name);
            if !p.is_file() || p.metadata().map(|m| m.len() as usize != bytes.len()).unwrap_or(true) {
                let _ = fs::write(&p, bytes);
            }
            paths.push(p);
        }

        // Register directly with Fontconfig so Pango picks up Inter & JetBrains Mono immediately (zero sudo!)
        unsafe {
            let lib_name = CString::new("libfontconfig.so.1").unwrap();
            let handle = libc::dlopen(lib_name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if !handle.is_null() {
                let sym_name = CString::new("FcConfigAppFontAddFile").unwrap();
                let sym = libc::dlsym(handle, sym_name.as_ptr());
                if !sym.is_null() {
                    let add_font: unsafe extern "C" fn(*mut libc::c_void, *const libc::c_char) -> libc::c_int =
                        std::mem::transmute(sym);
                    for p in &paths {
                        if let Ok(cp) = CString::new(p.to_string_lossy().as_bytes()) {
                            add_font(std::ptr::null_mut(), cp.as_ptr());
                        }
                    }
                }
            }
        }
    });
}

pub fn install_app_css() {
    load_bundled_fonts();
    let provider = gtk::CssProvider::new();
    if let Err(err) = provider.load_from_data(APP_CSS.as_bytes()) {
        eprintln!("[clipfloat] CSS load warning: {err}");
    }
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

pub const APP_CSS: &str = r#"
window, window.background {
    background-color: transparent;
    color: #F4F4F6;
    font-family: "Inter", "Liberation Sans", "DejaVu Sans", sans-serif;
    font-size: 12px;
}

* {
    outline: none;
    box-shadow: none;
    text-shadow: none;
    -gtk-icon-shadow: none;
    transition: none;
}

tooltip, tooltip.background {
    background-color: #242528;
    color: #F4F4F6;
    border: 1px solid #525356;
    border-radius: 7px;
    padding: 3px 7px;
    font-size: 11px;
}
tooltip label {
    color: #F4F4F6;
}

/* ── Master Top Navigation Tabs (Liquid Graphite Glass) ── */
button.master-tab-btn {
    background-color: transparent;
    background-image: none;
    border: 1px solid transparent;
    border-radius: 10px;
    padding: 0px 0px 2px 0px;
    min-width: 37px;
    min-height: 33px;
    color: #D0D2D8;
}
button.master-tab-btn:hover {
    background-color: rgba(255, 255, 255, 0.10);
    border-color: rgba(255, 255, 255, 0.15);
    color: #FFFFFF;
}
button.master-tab-btn.active {
    background-image: linear-gradient(to bottom, rgba(255, 255, 255, 0.23), rgba(255, 255, 255, 0.12));
    border-color: rgba(255, 255, 255, 0.30);
    color: #FFFFFF;
}

/* ── Header Utility Icon Buttons ── */
button.header-icon-btn {
    background-color: transparent;
    background-image: none;
    border: 1px solid transparent;
    border-radius: 9px;
    min-width: 31px;
    min-height: 31px;
    padding: 0px;
}
button.header-icon-btn:hover {
    background-color: rgba(255, 255, 255, 0.10);
    border-color: rgba(255, 255, 255, 0.16);
}
button.header-icon-btn.active {
    background-image: linear-gradient(to bottom, rgba(255, 255, 255, 0.23), rgba(255, 255, 255, 0.12));
    border-color: rgba(255, 255, 255, 0.30);
}
button.header-icon-btn.keep-active {
    background-color: rgba(106, 204, 251, 0.18);
    border-color: rgba(106, 204, 251, 0.48);
}
button.header-icon-btn.paused {
    background-color: rgba(255, 255, 255, 0.08);
    border-color: rgba(255, 255, 255, 0.20);
}

.header-sep {
    background-color: #4A4B4C;
    min-width: 1px;
    min-height: 21px;
}

/* ── Search Input (Recessed Graphite Glass Well — subtle #858484 gray rim) ── */
.search-box {
    background-color: rgba(20, 21, 23, 0.94);
    border: 1px solid rgba(133, 132, 132, 0.72);
    border-radius: 9px;
    min-height: 34px;
    padding: 0px 8px 0px 12px;
}
.search-box.focused {
    background-color: rgba(18, 19, 21, 0.97);
    border-color: #858484;
}
entry.search-input {
    background-color: transparent;
    background-image: none;
    border: none;
    color: #F4F4F6;
    caret-color: #F4F4F6;
    font-size: 13px;
    padding: 4px 2px;
    min-height: 22px;
}
entry.search-input selection {
    background-color: rgba(106, 204, 251, 0.35);
    color: #FFFFFF;
}
button.search-clear-btn {
    background: transparent;
    border: none;
    padding: 2px;
    min-width: 18px;
    min-height: 18px;
    border-radius: 6px;
}
button.search-clear-btn:hover {
    background-color: rgba(255, 255, 255, 0.14);
}

/* ── Drawer Inputs, SpinButtons & ComboBoxes ── */
entry.drawer-input, combobox.drawer-combo button.combo {
    background-color: #191A1C;
    background-image: none;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 8px;
    color: #F4F4F6;
    font-size: 11px;
    padding: 3px 8px;
    min-height: 20px;
}
spinbutton.drawer-spin {
    background-color: #191A1C;
    background-image: none;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 8px;
    color: #F4F4F6;
    font-size: 11px;
    min-height: 24px;
    padding: 0px;
}
spinbutton.drawer-spin entry {
    background-color: transparent;
    border: none;
    color: #F4F4F6;
    font-size: 11px;
    min-height: 22px;
    min-width: 34px;
    padding: 1px 6px;
}
entry.drawer-input:focus, spinbutton.drawer-spin:focus, combobox.drawer-combo button.combo:focus {
    background-color: #161719;
    border-color: #6ACCFB;
}
entry.custom-sep-input {
    border: 1px solid rgba(133, 132, 132, 0.72);
}
spinbutton.drawer-spin button {
    background-color: transparent;
    background-image: none;
    border: none;
    border-left: 1px solid rgba(255, 255, 255, 0.12);
    color: #DCDDE2;
    min-width: 20px;
    min-height: 20px;
    padding: 0px 3px;
}
spinbutton.drawer-spin button:hover {
    background-color: rgba(255, 255, 255, 0.12);
    color: #FFFFFF;
}

textview.drawer-editor, textview.drawer-editor text {
    background-color: #232427;
    color: #F4F4F6;
    caret-color: #6ACCFB;
    font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", monospace;
    font-size: 12px;
}
scrolledwindow.drawer-editor-wrap {
    background-color: #232427;
    border: 1px solid rgba(255, 255, 255, 0.26);
    border-radius: 12px;
    padding: 8px;
}

textview.dump-preview, textview.dump-preview text {
    background-color: #1D1E20;
    color: #ECEEF2;
    font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", monospace;
    font-size: 11px;
}
scrolledwindow.dump-preview-wrap {
    background-color: #1D1E20;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 10px;
    padding: 6px 8px;
}

/* ── Sub-filter Full-Rounded Monochrome Glass Pills (exact #484848 unselected rim) ── */
button.filter-pill {
    background-color: rgba(255, 255, 255, 0.04);
    background-image: none;
    border: 1px solid #484848;
    border-radius: 10px;
    color: #E2E3E8;
    font-size: 11px;
    font-weight: 500;
    padding: 2px 10px;
    min-height: 18px;
    min-width: 0px;
}
button.filter-pill:hover {
    background-color: rgba(255, 255, 255, 0.11);
    border-color: #6C6C70;
    color: #FFFFFF;
}
button.filter-pill.active {
    background-color: #F8F8F9;
    border-color: #FFFFFF;
    color: #111113;
    font-weight: 600;
}
button.pill-arrow {
    background-color: rgba(255, 255, 255, 0.06);
    background-image: none;
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 8px;
    color: #DCDCE0;
    font-size: 12px;
    font-weight: 700;
    min-width: 19px;
    min-height: 22px;
    padding: 0px;
}
button.pill-arrow:hover {
    background-color: rgba(255, 255, 255, 0.14);
    border-color: rgba(255, 255, 255, 0.34);
    color: #FFFFFF;
}

/* ── Primary Cyan, Primary White, Secondary Glass, Chip & Danger Buttons ── */
button.primary-btn {
    background-color: #6ACCFB;
    background-image: none;
    border: 1px solid #8CE0FF;
    border-radius: 10px;
    color: #0A1924;
    font-weight: 700;
    font-size: 12px;
    padding: 6px 12px;
    min-height: 20px;
}
button.primary-btn:hover {
    background-color: #86DAFF;
}
button.primary-btn:disabled {
    background-color: rgba(106, 204, 251, 0.28);
    border-color: rgba(106, 204, 251, 0.25);
    color: rgba(255, 255, 255, 0.40);
}

button.white-btn {
    background-color: #F5F5F7;
    background-image: none;
    border: 1px solid #FFFFFF;
    border-radius: 10px;
    color: #111113;
    font-weight: 700;
    font-size: 12px;
    padding: 6px 12px;
    min-height: 20px;
}
button.white-btn:hover {
    background-color: #FFFFFF;
}
button.white-btn:disabled {
    background-color: rgba(244, 244, 246, 0.24);
    border-color: rgba(255, 255, 255, 0.16);
    color: rgba(255, 255, 255, 0.40);
}

button.white-chip-btn {
    background-color: #F5F5F7;
    background-image: none;
    border: 1px solid #FFFFFF;
    border-radius: 7px;
    color: #111113;
    font-weight: 600;
    font-size: 11px;
    padding: 2px 9px;
    min-height: 18px;
}
button.white-chip-btn:hover {
    background-color: #FFFFFF;
}

button.secondary-btn {
    background-color: transparent;
    background-image: linear-gradient(to bottom, rgba(255, 255, 255, 0.12), rgba(255, 255, 255, 0.05));
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 10px;
    color: #F4F4F6;
    font-weight: 600;
    font-size: 12px;
    padding: 5px 11px;
    min-height: 20px;
}
button.secondary-btn:hover {
    background-image: linear-gradient(to bottom, rgba(255, 255, 255, 0.19), rgba(255, 255, 255, 0.09));
    border-color: rgba(255, 255, 255, 0.34);
}
button.secondary-btn:disabled {
    opacity: 0.45;
}

button.chip-btn {
    background-color: rgba(255, 255, 255, 0.05);
    background-image: none;
    border: 1px solid #484848;
    border-radius: 11px;
    color: #E4E5EA;
    font-size: 11px;
    font-weight: 500;
    padding: 2px 10px;
    min-height: 18px;
    min-width: 0px;
}
button.chip-btn:hover {
    background-color: rgba(255, 255, 255, 0.13);
    border-color: #6C6C70;
    color: #FFFFFF;
}
button.chip-btn.active {
    background-color: #F8F8F9;
    border-color: #FFFFFF;
    color: #111113;
    font-weight: 600;
}
button.chip-btn.danger {
    background-color: rgba(255, 130, 120, 0.10);
    border-color: rgba(235, 130, 122, 0.54);
    color: #FF8E85;
    font-weight: 600;
}
button.chip-btn.danger:hover {
    background-color: rgba(255, 130, 120, 0.22);
    border-color: #FF9A92;
    color: #FFFFFF;
}
.settings-section button.chip-btn {
    border-radius: 7px;
    padding: 2px 8px;
}
.settings-section button.chip-btn.active {
    background-color: #F8F8F9;
    border-color: #FFFFFF;
    color: #111113;
    font-weight: 600;
}

button.danger-btn {
    background-color: rgba(45, 33, 33, 0.90);
    background-image: none;
    border: 1px solid #E5837B;
    border-radius: 9px;
    color: #FFA49B;
    font-weight: 600;
    font-size: 12px;
    padding: 5px 10px;
    min-height: 20px;
}
button.danger-btn:hover {
    background-color: rgba(235, 115, 108, 0.22);
    border-color: #FFABA3;
    color: #FFFFFF;
}

button.link-btn {
    background: transparent;
    background-image: none;
    border: none;
    color: #B4B6BE;
    font-size: 11px;
    padding: 1px 2px;
    min-height: 16px;
}
button.link-btn:hover {
    color: #6ACCFB;
}

/* ── Card Action Icon Buttons ── */
button.card-action-btn {
    background-color: rgba(255, 255, 255, 0.08);
    background-image: none;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 7px;
    min-width: 24px;
    min-height: 24px;
    padding: 0px;
}
button.card-action-btn:hover {
    background-color: rgba(255, 255, 255, 0.18);
    border-color: rgba(255, 255, 255, 0.42);
}
button.card-action-btn.pinned {
    background-color: rgba(245, 183, 73, 0.18);
    border-color: rgba(245, 183, 73, 0.50);
}
button.card-action-btn.danger:hover {
    background-color: rgba(255, 122, 115, 0.24);
    border-color: rgba(255, 138, 130, 0.62);
}
button.img-eye-btn {
    background-color: rgba(255, 255, 255, 0.09);
    background-image: none;
    border: 1px solid rgba(255, 255, 255, 0.26);
    border-radius: 7px;
    min-width: 32px;
    min-height: 24px;
    padding: 0px;
}
button.img-eye-btn:hover {
    background-color: rgba(255, 255, 255, 0.18);
    border-color: rgba(255, 255, 255, 0.42);
}

/* ── Layered Liquid-Graphite Clipboard Cards ── */
.clipboard-card {
    background-image: linear-gradient(135deg, #2E2F32 0%, #27282A 55%, #252628 100%);
    border: 1px solid rgba(255, 255, 255, 0.19);
    border-radius: 12px;
}
.clipboard-card:hover {
    background-image: linear-gradient(135deg, #3B3C3F 0%, #2F3033 100%);
    border-color: rgba(255, 255, 255, 0.34);
}
.clipboard-card.highlighted {
    background-image: linear-gradient(135deg, #5A5B5D 0%, #464749 48%, #4B4C4F 100%);
    border-color: rgba(255, 255, 255, 0.62);
}
.clipboard-card.multi-selected {
    background-image: linear-gradient(135deg, #545557 0%, #424346 100%);
    border-color: rgba(255, 255, 255, 0.56);
}
.clipboard-card.highlighted label.meta-label,
.clipboard-card.multi-selected label.meta-label {
    color: #DADCE2;
}

label.card-code {
    font-family: "JetBrains Mono", "Inconsolata", "DejaVu Sans Mono", monospace;
    font-size: 11px;
    color: #F4F4F6;
}
label.card-url {
    color: #7ED4FF;
    font-size: 12px;
}
label.card-text {
    color: #F4F4F6;
    font-size: 12px;
}
label.card-bold {
    color: #F5F5F7;
    font-size: 13px;
    font-weight: 700;
}
label.card-dim {
    color: #EAEBEF;
    font-size: 12px;
    font-weight: 500;
}

/* ── Emoji / Kaomoji / Symbol Tiles ── */
button.emoji-tile {
    background-color: #232426;
    background-image: none;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 9px;
    padding: 2px;
    font-size: 10px;
    color: #D0D2D8;
    min-width: 34px;
    min-height: 36px;
}
button.emoji-tile:hover, button.emoji-tile.kb-focused {
    background-color: #2D2F33;
    border: 2px solid #6ACCFB;
}

button.kaomoji-tile {
    background-image: linear-gradient(to bottom, #292A2D, #222325);
    border: 1px solid rgba(255, 255, 255, 0.17);
    border-radius: 10px;
    color: #F4F4F6;
    font-family: "DejaVu Sans", "Liberation Sans", sans-serif;
    font-size: 12px;
    padding: 4px 8px;
    min-height: 32px;
}
button.kaomoji-tile:hover, button.kaomoji-tile.kb-focused {
    background-image: none;
    background-color: #34363A;
    border: 2px solid #6ACCFB;
}

button.ascii-art-tile {
    background-image: linear-gradient(to bottom, #292A2D, #222325);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 10px;
    color: #F4F4F6;
    font-family: "JetBrains Mono", "DejaVu Sans Mono", monospace;
    font-size: 11px;
    padding: 6px 10px;
}
button.ascii-art-tile:hover, button.ascii-art-tile.kb-focused {
    background-image: none;
    background-color: #34363A;
    border: 2px solid #6ACCFB;
    color: #FFFFFF;
}

button.symbol-tile {
    background-image: linear-gradient(to bottom, #28292B, #222325);
    border: 1px solid rgba(255, 255, 255, 0.16);
    border-radius: 9px;
    color: #F4F4F6;
    font-family: "DejaVu Sans", "FreeSans", sans-serif;
    font-size: 17px;
    padding: 0px;
    min-width: 44px;
    min-height: 46px;
}
button.symbol-tile:hover, button.symbol-tile.kb-focused {
    background-image: none;
    background-color: #35373B;
    border: 2px solid #6ACCFB;
    color: #FFFFFF;
}

/* ── Selection & Queue Bars ── */
.selection-bar {
    background-image: linear-gradient(to right, rgba(88, 89, 92, 0.90), rgba(72, 73, 76, 0.88), rgba(64, 65, 68, 0.88));
    border: 1px solid rgba(255, 255, 255, 0.34);
    border-radius: 9px;
    padding: 3px 6px 3px 10px;
    min-height: 26px;
}
.selection-bar button.chip-btn {
    border-radius: 7px;
    padding: 2px 7px;
}

.settings-section {
    background-image: linear-gradient(to bottom, #28292B, #212224);
    border: 1px solid rgba(255, 255, 255, 0.19);
    border-radius: 11px;
    padding: 7px 10px;
}

label.section-title {
    color: #C4C6CE;
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.6px;
}

/* ── Content-Type Micro Badges ── */
label.type-badge {
    background-color: rgba(110, 175, 215, 0.22);
    border: 1px solid rgba(130, 195, 235, 0.36);
    color: #C2E6FA;
    border-radius: 6px;
    padding: 1px 7px;
    font-size: 10px;
    font-weight: 600;
}
label.type-badge.kind-url {
    background-color: rgba(255, 255, 255, 0.09);
    border-color: rgba(255, 255, 255, 0.22);
    color: #EFEFF2;
}
label.type-badge.kind-label {
    background-color: rgba(255, 255, 255, 0.10);
    border-color: rgba(255, 255, 255, 0.24);
    color: #F2F2F5;
}

label.meta-label {
    color: #B0B2BA;
    font-size: 11px;
}
label.index-badge {
    color: #E2E3E8;
    font-size: 11px;
    font-weight: 500;
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 6px;
    padding: 1px 6px;
    min-width: 14px;
}
label.footer-label {
    color: #E8E9EE;
    font-size: 12px;
}
label.footer-hint {
    color: #E4E5EA;
    font-size: 12px;
}
label.toast-label {
    color: #F4F4F6;
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 7px;
    padding: 2px 10px;
    font-size: 11px;
    font-weight: 500;
}
label.drawer-title {
    font-size: 15px;
    font-weight: 700;
    color: #F5F5F7;
}

/* ── Thick Sleek Scrollbars ── */
scrolledwindow, viewport {
    background-color: transparent;
    border: none;
}
scrollbar {
    background-color: transparent;
    border: none;
}
scrollbar.vertical slider {
    min-width: 7px;
    min-height: 40px;
    border-radius: 4px;
    background-color: #96989D;
    margin: 2px 1px;
}
scrollbar.vertical slider:hover {
    background-color: #C4C6CC;
}
scrollbar.vertical slider:active {
    background-color: #6ACCFB;
}
scrollbar.horizontal slider {
    min-height: 0px;
    background-color: transparent;
}

/* ── Sliders ── */
scale trough {
    min-height: 4px;
    border-radius: 2px;
    background-color: rgba(255, 255, 255, 0.22);
}
scale highlight {
    min-height: 4px;
    border-radius: 2px;
    background-color: #6ACCFB;
}
scale slider {
    min-width: 14px;
    min-height: 14px;
    border-radius: 7px;
    background-color: #72D0FC;
    border: none;
    margin: -5px 0px;
}
scale slider:hover {
    background-color: #86DAFF;
}

/* ── Frosted Context Menu & Combo Popups ── */
menu {
    background-color: #28292B;
    border: 1px solid rgba(255, 255, 255, 0.26);
    border-radius: 11px;
    padding: 5px;
    color: #F4F4F6;
}
menu menuitem {
    padding: 5px 14px 5px 10px;
    border-radius: 7px;
    font-size: 12px;
    color: #F4F4F6;
}
menu menuitem:hover {
    background-color: rgba(255, 255, 255, 0.18);
    color: #FFFFFF;
}
menu menuitem.danger-menu-item label {
    color: #FF8E85;
}
menu menuitem.danger-menu-item:hover {
    background-color: rgba(255, 126, 117, 0.18);
}
menu menuitem.danger-menu-item:hover label {
    color: #FFB4AE;
}
menu separator {
    background-color: rgba(255, 255, 255, 0.16);
    min-height: 1px;
    margin: 4px 8px;
}
"#;

/// Draw a rounded rectangle path in Cairo.
pub fn cairo_rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let deg = std::f64::consts::PI / 180.0;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -90.0 * deg, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, 90.0 * deg);
    cr.arc(x + r, y + h - r, r, 90.0 * deg, 180.0 * deg);
    cr.arc(x + r, y + r, r, 180.0 * deg, 270.0 * deg);
    cr.close_path();
}

/// Connect a Cairo draw callback with `G_CONNECT_AFTER` directly onto any GTK3 widget.
/// Paints strictly *after* the widget and its children with zero extra `GtkOverlay`/`GdkWindow`
/// (guaranteeing 100% click/hover/scroll pass-through) and frees the closure on widget destroy.
pub fn connect_draw_after<W, F>(widget: &W, f: F)
where
    W: IsA<gtk::Widget>,
    F: Fn(&gtk::Widget, &cairo::Context) + 'static,
{
    use glib::translate::from_glib_borrow;

    unsafe extern "C" fn draw_trampoline<F: Fn(&gtk::Widget, &cairo::Context) + 'static>(
        widget_ptr: *mut gtk::ffi::GtkWidget,
        cr_ptr: *mut cairo::ffi::cairo_t,
        data: glib::ffi::gpointer,
    ) -> glib::ffi::gboolean {
        let f = &*(data as *const F);
        let widget = from_glib_borrow::<_, gtk::Widget>(widget_ptr);
        let cr = from_glib_borrow::<_, cairo::Context>(cr_ptr);
        f(&widget, &cr);
        glib::ffi::GFALSE
    }

    unsafe extern "C" fn destroy_trampoline<F>(
        data: glib::ffi::gpointer,
        _closure: *mut glib::gobject_ffi::GClosure,
    ) {
        let _ = Box::from_raw(data as *mut F);
    }

    let boxed: *mut F = Box::into_raw(Box::new(f));
    unsafe {
        let cb: unsafe extern "C" fn() = std::mem::transmute(draw_trampoline::<F> as *const ());
        glib::gobject_ffi::g_signal_connect_data(
            widget.as_ptr() as *mut glib::gobject_ffi::GObject,
            b"draw\0".as_ptr() as *const libc::c_char,
            Some(cb),
            boxed as glib::ffi::gpointer,
            Some(destroy_trampoline::<F>),
            glib::gobject_ffi::G_CONNECT_AFTER,
        );
    }
}

/// Smooth animated ClipFloat Graphite toggle switch (38x20px, 130ms OutCubic).
/// Uses `GtkDrawingArea` directly (owns its own `GdkWindow`) for reliable clicks & scoped cursor.
#[derive(Clone)]
pub struct ToggleSwitch {
    pub widget: gtk::DrawingArea,
    checked: Rc<Cell<bool>>,
    offset: Rc<Cell<f64>>,
    anim_gen: Rc<Cell<u64>>,
    on_toggle: Rc<RefCell<Option<Box<dyn Fn(bool)>>>>,
}

impl ToggleSwitch {
    pub fn new(initial: bool) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(38, 20);
        area.set_halign(gtk::Align::End);
        area.set_valign(gtk::Align::Center);
        area.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK,
        );

        let checked = Rc::new(Cell::new(initial));
        let offset = Rc::new(Cell::new(if initial { 1.0 } else { 0.0 }));
        let anim_gen = Rc::new(Cell::new(0u64));
        let on_toggle: Rc<RefCell<Option<Box<dyn Fn(bool)>>>> = Rc::new(RefCell::new(None));

        let c_draw = Rc::clone(&checked);
        let o_draw = Rc::clone(&offset);
        area.connect_draw(move |da, cr| {
            let w = da.allocated_width() as f64;
            let h = da.allocated_height() as f64;
            let off = o_draw.get();
            let is_on = c_draw.get();

            let x = 0.75;
            let y = 0.75;
            let rw = (w - 1.5).max(1.0);
            let rh = (h - 1.5).max(1.0);
            let rad = rh / 2.0;

            let r = (52.0 + (106.0 - 52.0) * off) / 255.0;
            let g = (53.0 + (204.0 - 53.0) * off) / 255.0;
            let b = (56.0 + (251.0 - 56.0) * off) / 255.0;

            cairo_rounded_rect(cr, x, y, rw, rh, rad);
            cr.set_source_rgba(r, g, b, 1.0);
            let _ = cr.fill_preserve();

            if is_on {
                cr.set_source_rgba(126.0 / 255.0, 214.0 / 255.0, 1.0, 1.0);
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 98.0 / 255.0);
            }
            cr.set_line_width(1.15);
            let _ = cr.stroke();

            let margin = 3.0;
            let knob_d = (h - margin * 2.0).max(4.0);
            let x_start = margin;
            let x_end = w - margin - knob_d;
            let knob_x = x_start + (x_end - x_start) * off;
            let radius = knob_d / 2.0;

            cr.new_sub_path();
            cr.arc(knob_x + radius, margin + radius, radius, 0.0, std::f64::consts::TAU);
            if is_on {
                cr.set_source_rgba(17.0 / 255.0, 23.0 / 255.0, 32.0 / 255.0, 1.0);
            } else {
                cr.set_source_rgba(244.0 / 255.0, 244.0 / 255.0, 246.0 / 255.0, 1.0);
            }
            let _ = cr.fill();
            glib::Propagation::Proceed
        });

        let ts = Self {
            widget: area.clone(),
            checked,
            offset,
            anim_gen,
            on_toggle,
        };

        let pressed = Rc::new(Cell::new(false));
        {
            let pr = Rc::clone(&pressed);
            area.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    pr.set(true);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let pr = Rc::clone(&pressed);
            let ts_click = ts.clone();
            area.connect_button_release_event(move |w, ev| {
                if ev.button() == 1 && pr.replace(false) {
                    let (x, y) = ev.position();
                    let aw = w.allocated_width() as f64;
                    let ah = w.allocated_height() as f64;
                    if x >= 0.0 && y >= 0.0 && x <= aw && y <= ah {
                        let next = !ts_click.is_checked();
                        ts_click.set_checked(next, true);
                        if let Some(ref cb) = *ts_click.on_toggle.borrow() {
                            cb(next);
                        }
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let pr = Rc::clone(&pressed);
            area.connect_leave_notify_event(move |_, _| {
                pr.set(false);
                glib::Propagation::Proceed
            });
        }

        area.connect_realize(|w| {
            if let Some(win) = w.window() {
                let disp = win.display();
                win.set_cursor(gdk::Cursor::from_name(&disp, "pointer").as_ref());
            }
        });

        ts
    }

    pub fn is_checked(&self) -> bool {
        self.checked.get()
    }

    pub fn connect_toggled<F: Fn(bool) + 'static>(&self, f: F) {
        *self.on_toggle.borrow_mut() = Some(Box::new(f));
    }

    pub fn toggle(&self) {
        let next = !self.is_checked();
        self.set_checked(next, true);
        if let Some(ref cb) = *self.on_toggle.borrow() {
            cb(next);
        }
    }

    pub fn set_checked(&self, val: bool, animate: bool) {
        if val == self.checked.get() {
            return;
        }
        self.checked.set(val);
        let target = if val { 1.0 } else { 0.0 };
        let gen = self.anim_gen.get().wrapping_add(1);
        self.anim_gen.set(gen);

        if !animate {
            self.offset.set(target);
            self.widget.queue_draw();
            return;
        }

        let start_val = self.offset.get();
        let start_time = Instant::now();
        let dur_ms = 130.0;
        let off_ref = Rc::clone(&self.offset);
        let gen_ref = Rc::clone(&self.anim_gen);
        let area_ref = self.widget.clone();

        glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
            if gen_ref.get() != gen {
                return glib::ControlFlow::Break;
            }
            let t = (start_time.elapsed().as_secs_f64() * 1000.0 / dur_ms).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            off_ref.set(start_val + (target - start_val) * eased);
            area_ref.queue_draw();
            if t >= 1.0 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
}
