//! Liquid-Graphite Glass Self-Installer Popup UI for ClipFloat.
//!
//! Automatically opens when a downloaded single-file ClipFloat binary is launched from outside
//! `~/.ClipFloat/bin/clipfloat` (or explicitly via `--install-gui` / `--setup-ui`):
//!   1. Welcome screen -> "Start Installation"
//!   2. Live 4-step progress screen with animated cyan progress bar
//!   3. "ClipFloat is Ready!" screen featuring an interactive `Super (Win) + V` keycap card
//!      that auto-dismisses the instant the user presses `Super + V` (or clicks it, or clicks `OK`).

use gdk::prelude::*;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::daemon::send_ipc_command;
use crate::icons::{render_svg_surface, svg_gtk_image};
use crate::self_install::{
    detect_existing_install, run_self_install, ExistingInstallInfo, InstallPaths, InstallProgress,
    SelfInstallOptions, SelfInstallReport,
};
use crate::styles::{cairo_rounded_rect, install_app_css, load_bundled_fonts};
use crate::ui_cards::{set_named_cursor, set_pointer_cursor};
use crate::VERSION;

pub const INSTALLER_SHADOW_MARGIN: i32 = 14;
pub const INSTALLER_PANEL_W: i32 = 448;
pub const INSTALLER_PANEL_H: i32 = 382;

const PAGE_WELCOME: &str = "welcome";
const PAGE_PROGRESS: &str = "progress";
const PAGE_READY: &str = "ready";
const PAGE_ERROR: &str = "error";

const INSTALLER_CSS: &str = r#"
.inst-brand {
    color: #F6F6F8;
    font-size: 13px;
    font-weight: 700;
}
.inst-ver-pill {
    background-color: #2B2D32;
    border: 1px solid #4E5057;
    border-radius: 6px;
    color: #B8BAC2;
    font-size: 10px;
    font-weight: 600;
    padding: 1px 6px;
}
.inst-title {
    color: #F8F8FA;
    font-size: 17px;
    font-weight: 700;
}
.inst-subtitle {
    color: #B6B8C0;
    font-size: 12px;
}
.inst-card {
    background-color: #26272B;
    background-image: linear-gradient(to bottom, #2C2D32, #232428);
    border: 1px solid #4B4D54;
    border-radius: 12px;
    padding: 11px 13px;
}
.inst-row-title {
    color: #F2F2F6;
    font-size: 11.5px;
    font-weight: 600;
}
.inst-row-desc {
    color: #9DA0AA;
    font-size: 11px;
}
.inst-notice-pill {
    background-color: #1F303B;
    border: 1px solid #467B98;
    border-radius: 9px;
    padding: 6px 10px;
}
.inst-notice-label {
    color: #AEE2FC;
    font-size: 11px;
    font-weight: 500;
}
.inst-step-pending {
    color: #82858F;
    font-size: 12px;
}
.inst-step-active {
    color: #F6F6F8;
    font-size: 12px;
    font-weight: 600;
}
.inst-step-done {
    color: #D6D8DE;
    font-size: 12px;
}
button.inst-keycap-card {
    background-color: #24262B;
    background-image: linear-gradient(to bottom, #2E3036, #212227);
    border: 1px solid #585B64;
    border-radius: 13px;
    padding: 14px 16px;
}
button.inst-keycap-card:hover {
    background-color: #2B333C;
    background-image: linear-gradient(to bottom, #353E48, #242A32);
    border-color: #6ACCFB;
}
button.inst-keycap-card:active {
    background-color: #1F262D;
    border-color: #86DAFF;
}
.inst-keycap {
    background-color: #363840;
    background-image: linear-gradient(to bottom, #454852, #2F3138);
    border: 1px solid #6E717C;
    border-bottom: 2.5px solid #1C1D22;
    border-radius: 8px;
    color: #FFFFFF;
    font-family: "Inter", "Liberation Sans", sans-serif;
    font-size: 12.5px;
    font-weight: 700;
    padding: 5px 12px;
}
.inst-keycap-plus {
    color: #9DA0AA;
    font-size: 14px;
    font-weight: 700;
}
.inst-keycap-hint {
    color: #8CD9FC;
    font-size: 11px;
    font-weight: 500;
}
.inst-ready-meta {
    color: #979AA4;
    font-size: 11px;
}
.inst-error-box {
    background-color: #312122;
    border: 1px solid #7C4542;
    border-radius: 11px;
    padding: 10px 12px;
}
.inst-error-text {
    color: #FFB4AE;
    font-size: 11.5px;
}
button.inst-close-btn {
    background-color: transparent;
    background-image: none;
    border: 1px solid transparent;
    border-radius: 8px;
    min-width: 26px;
    min-height: 26px;
    padding: 0px;
}
button.inst-close-btn:hover {
    background-color: #3A3B40;
    border-color: #5A5C63;
}
"#;

fn install_installer_css() {
    install_app_css();
    let provider = gtk::CssProvider::new();
    let _ = provider.load_from_data(INSTALLER_CSS.as_bytes());
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
}

/// Paint the signature ClipFloat Liquid Graphite Glass window shell for the installer popup.
fn paint_installer_shell(cr: &cairo::Context, aw: f64, ah: f64) {
    cr.set_operator(cairo::Operator::Source);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    let _ = cr.paint();
    cr.set_operator(cairo::Operator::Over);

    let m = INSTALLER_SHADOW_MARGIN as f64;
    let w = (aw - m * 2.0).max(1.0);
    let h = (ah - m * 2.0).max(1.0);

    let _ = cr.save();
    cr.translate(m, m);

    // Soft outer elevation drop shadow
    for &(dx, dy, blur_exp, alpha) in &[
        (0.0, 6.0, 7.0, 0.14),
        (0.0, 3.0, 3.5, 0.18),
        (0.0, 1.0, 1.2, 0.22),
    ] {
        cairo_rounded_rect(
            cr,
            dx - blur_exp * 0.5,
            dy - blur_exp * 0.3,
            w + blur_exp,
            h + blur_exp,
            16.5 + blur_exp * 0.35,
        );
        cr.set_source_rgba(0.0, 0.0, 0.0, alpha);
        let _ = cr.fill();
    }

    let rx = 0.75;
    let ry = 0.75;
    let rw = (w - 1.5).max(1.0);
    let rh = (h - 1.5).max(1.0);
    let rad = 16.5;

    let _ = cr.save();
    cairo_rounded_rect(cr, rx, ry, rw, rh, rad);
    cr.clip();

    // Lighter smoky Liquid-Graphite Glass base gradient (exact match to ClipFloat popup)
    cairo_rounded_rect(cr, 0.0, 0.0, w, h, rad);
    let base_grad = cairo::LinearGradient::new(0.0, 0.0, w, h);
    base_grad.add_color_stop_rgba(0.00, 36.0 / 255.0, 37.0 / 255.0, 40.0 / 255.0, 0.99);
    base_grad.add_color_stop_rgba(0.45, 29.0 / 255.0, 30.0 / 255.0, 32.0 / 255.0, 0.99);
    base_grad.add_color_stop_rgba(1.00, 26.0 / 255.0, 27.0 / 255.0, 29.0 / 255.0, 0.99);
    let _ = cr.set_source(&base_grad);
    let _ = cr.fill();

    // Broad top-left silver-white studio glass bloom
    let broad = cairo::RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, 360.0);
    broad.add_color_stop_rgba(0.00, 128.0 / 255.0, 129.0 / 255.0, 132.0 / 255.0, 122.0 / 255.0);
    broad.add_color_stop_rgba(0.26, 94.0 / 255.0, 95.0 / 255.0, 99.0 / 255.0, 78.0 / 255.0);
    broad.add_color_stop_rgba(0.58, 58.0 / 255.0, 59.0 / 255.0, 62.0 / 255.0, 40.0 / 255.0);
    broad.add_color_stop_rgba(1.00, 29.0 / 255.0, 30.0 / 255.0, 32.0 / 255.0, 0.0);
    cr.rectangle(0.0, 0.0, w, h * 0.85);
    let _ = cr.set_source(&broad);
    let _ = cr.fill();

    // Top-left bezel frost highlight
    let corner = cairo::RadialGradient::new(6.0, 4.0, 0.0, 6.0, 4.0, 130.0);
    corner.add_color_stop_rgba(0.00, 178.0 / 255.0, 179.0 / 255.0, 182.0 / 255.0, 88.0 / 255.0);
    corner.add_color_stop_rgba(0.45, 118.0 / 255.0, 119.0 / 255.0, 123.0 / 255.0, 38.0 / 255.0);
    corner.add_color_stop_rgba(1.00, 1.0, 1.0, 1.0, 0.0);
    cr.rectangle(0.0, 0.0, w * 0.72, 145.0);
    let _ = cr.set_source(&corner);
    let _ = cr.fill();

    // Subtle header horizontal gloss & divider (y = 46)
    let hdr_h = 46.0;
    let hdr_gloss = cairo::LinearGradient::new(0.0, 0.0, w, hdr_h);
    hdr_gloss.add_color_stop_rgba(0.00, 1.0, 1.0, 1.0, 24.0 / 255.0);
    hdr_gloss.add_color_stop_rgba(0.50, 1.0, 1.0, 1.0, 12.0 / 255.0);
    hdr_gloss.add_color_stop_rgba(1.00, 1.0, 1.0, 1.0, 6.0 / 255.0);
    cr.rectangle(0.0, 0.0, w, hdr_h);
    let _ = cr.set_source(&hdr_gloss);
    let _ = cr.fill();

    let hdr_sep = cairo::LinearGradient::new(0.0, hdr_h, w, hdr_h);
    hdr_sep.add_color_stop_rgba(0.00, 80.0 / 255.0, 81.0 / 255.0, 81.0 / 255.0, 1.0);
    hdr_sep.add_color_stop_rgba(0.45, 69.0 / 255.0, 70.0 / 255.0, 70.0 / 255.0, 1.0);
    hdr_sep.add_color_stop_rgba(1.00, 62.0 / 255.0, 63.0 / 255.0, 63.0 / 255.0, 1.0);
    cr.set_line_width(1.0);
    let _ = cr.set_source(&hdr_sep);
    cr.move_to(0.0, hdr_h + 0.5);
    cr.line_to(w, hdr_h + 0.5);
    let _ = cr.stroke();

    // Soft bottom-right ambient glass lift
    let br_sheen = cairo::RadialGradient::new(w - 14.0, h - 8.0, 0.0, w - 14.0, h - 8.0, 120.0);
    br_sheen.add_color_stop_rgba(0.00, 1.0, 1.0, 1.0, 20.0 / 255.0);
    br_sheen.add_color_stop_rgba(0.60, 1.0, 1.0, 1.0, 7.0 / 255.0);
    br_sheen.add_color_stop_rgba(1.00, 1.0, 1.0, 1.0, 0.0);
    cr.rectangle(w * 0.40, h - 120.0, w * 0.60, 120.0);
    let _ = cr.set_source(&br_sheen);
    let _ = cr.fill();

    let _ = cr.restore();

    // Concentric outward-fading feathered bezel halo
    cairo_rounded_rect(cr, rx - 1.5, ry - 1.5, rw + 3.0, rh + 3.0, 18.0);
    let halo2 = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
    halo2.add_color_stop_rgba(0.00, 220.0 / 255.0, 222.0 / 255.0, 226.0 / 255.0, 26.0 / 255.0);
    halo2.add_color_stop_rgba(0.14, 120.0 / 255.0, 122.0 / 255.0, 126.0 / 255.0, 10.0 / 255.0);
    halo2.add_color_stop_rgba(0.86, 120.0 / 255.0, 122.0 / 255.0, 126.0 / 255.0, 10.0 / 255.0);
    halo2.add_color_stop_rgba(1.00, 200.0 / 255.0, 202.0 / 255.0, 208.0 / 255.0, 24.0 / 255.0);
    cr.set_line_width(1.0);
    let _ = cr.set_source(&halo2);
    let _ = cr.stroke();

    cairo_rounded_rect(cr, rx - 0.75, ry - 0.75, rw + 1.5, rh + 1.5, 17.25);
    let halo1 = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
    halo1.add_color_stop_rgba(0.00, 226.0 / 255.0, 228.0 / 255.0, 232.0 / 255.0, 66.0 / 255.0);
    halo1.add_color_stop_rgba(0.14, 135.0 / 255.0, 137.0 / 255.0, 142.0 / 255.0, 24.0 / 255.0);
    halo1.add_color_stop_rgba(0.86, 135.0 / 255.0, 137.0 / 255.0, 142.0 / 255.0, 24.0 / 255.0);
    halo1.add_color_stop_rgba(1.00, 206.0 / 255.0, 208.0 / 255.0, 212.0 / 255.0, 58.0 / 255.0);
    let _ = cr.set_source(&halo1);
    let _ = cr.stroke();

    // Core silver bezel rim
    cairo_rounded_rect(cr, rx, ry, rw, rh, rad);
    cr.set_source_rgba(82.0 / 255.0, 84.0 / 255.0, 88.0 / 255.0, 225.0 / 255.0);
    cr.set_line_width(1.15);
    let _ = cr.stroke();

    cairo_rounded_rect(cr, rx, ry, rw, rh, rad);
    let tb_rim = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
    tb_rim.add_color_stop_rgba(0.00, 224.0 / 255.0, 225.0 / 255.0, 226.0 / 255.0, 238.0 / 255.0);
    tb_rim.add_color_stop_rgba(0.08, 172.0 / 255.0, 174.0 / 255.0, 178.0 / 255.0, 132.0 / 255.0);
    tb_rim.add_color_stop_rgba(0.20, 86.0 / 255.0, 88.0 / 255.0, 92.0 / 255.0, 0.0);
    tb_rim.add_color_stop_rgba(0.82, 86.0 / 255.0, 88.0 / 255.0, 92.0 / 255.0, 0.0);
    tb_rim.add_color_stop_rgba(0.95, 166.0 / 255.0, 168.0 / 255.0, 172.0 / 255.0, 136.0 / 255.0);
    tb_rim.add_color_stop_rgba(1.00, 202.0 / 255.0, 204.0 / 255.0, 208.0 / 255.0, 225.0 / 255.0);
    cr.set_line_width(1.2);
    let _ = cr.set_source(&tb_rim);
    let _ = cr.stroke();

    let _ = cr.restore();
}

/// Draw a glowing circular glass emblem (clipboard / check / alert).
fn make_emblem_badge(
    icon_name: &'static str,
    icon_color: &'static str,
    glow_rgb: (f64, f64, f64),
    size: i32,
) -> gtk::DrawingArea {
    let da = gtk::DrawingArea::new();
    da.set_size_request(size, size);
    da.set_halign(gtk::Align::Center);
    da.set_valign(gtk::Align::Center);
    let icon_sz = ((size as f64) * 0.48).round() as i32;
    let surf = render_svg_surface(icon_name, icon_color, icon_sz);

    da.connect_draw(move |w, cr| {
        let aw = w.allocated_width() as f64;
        let ah = w.allocated_height() as f64;
        let cx = aw / 2.0;
        let cy = ah / 2.0;
        let r = (aw.min(ah) / 2.0) - 2.0;

        let (gr, gg, gb) = glow_rgb;
        let halo = cairo::RadialGradient::new(cx, cy, r * 0.25, cx, cy, r + 2.0);
        halo.add_color_stop_rgba(0.0, gr, gg, gb, 0.26);
        halo.add_color_stop_rgba(0.70, gr, gg, gb, 0.10);
        halo.add_color_stop_rgba(1.0, gr, gg, gb, 0.0);
        cr.new_sub_path();
        cr.arc(cx, cy, r + 2.0, 0.0, std::f64::consts::TAU);
        let _ = cr.set_source(&halo);
        let _ = cr.fill();

        let rad = r * 0.56;
        cairo_rounded_rect(cr, cx - r * 0.78, cy - r * 0.78, r * 1.56, r * 1.56, rad);
        let bg = cairo::LinearGradient::new(cx, cy - r, cx, cy + r);
        bg.add_color_stop_rgba(0.0, 56.0 / 255.0, 58.0 / 255.0, 65.0 / 255.0, 0.96);
        bg.add_color_stop_rgba(1.0, 36.0 / 255.0, 37.0 / 255.0, 42.0 / 255.0, 0.96);
        let _ = cr.set_source(&bg);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(gr, gg, gb, 0.55);
        cr.set_line_width(1.25);
        let _ = cr.stroke();

        if let Some(ref s) = surf {
            let ix = cx - (icon_sz as f64) / 2.0;
            let iy = cy - (icon_sz as f64) / 2.0;
            let _ = cr.set_source_surface(s, ix, iy);
            let _ = cr.paint();
        }
        glib::Propagation::Proceed
    });
    da
}

fn make_feature_row(title: &str, desc: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    let dot = gtk::DrawingArea::new();
    dot.set_size_request(14, 14);
    dot.set_valign(gtk::Align::Center);
    let check_s = render_svg_surface("check", "#6ACCFB", 13);
    dot.connect_draw(move |_, cr| {
        if let Some(ref s) = check_s {
            let _ = cr.set_source_surface(s, 0.5, 0.5);
            let _ = cr.paint();
        }
        glib::Propagation::Proceed
    });

    let col = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let t = gtk::Label::new(Some(title));
    t.style_context().add_class("inst-row-title");
    t.set_xalign(0.0);

    let d = gtk::Label::new(Some(desc));
    d.style_context().add_class("inst-row-desc");
    d.set_xalign(0.0);
    d.set_ellipsize(pango::EllipsizeMode::End);

    col.pack_start(&t, false, false, 0);
    col.pack_start(&d, true, true, 0);

    row.pack_start(&dot, false, false, 0);
    row.pack_start(&col, true, true, 0);
    row
}

#[derive(Clone)]
struct StepRow {
    widget: gtk::Box,
    icon_box: gtk::DrawingArea,
    label: gtk::Label,
    /// 0 = pending, 1 = active, 2 = done
    state: Rc<Cell<u8>>,
}

impl StepRow {
    fn new(text: &str) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let state = Rc::new(Cell::new(0u8));

        let icon_box = gtk::DrawingArea::new();
        icon_box.set_size_request(16, 16);
        icon_box.set_valign(gtk::Align::Center);
        let st_draw = Rc::clone(&state);
        let check_surf = render_svg_surface("check", "#6CCB5F", 14);
        icon_box.connect_draw(move |_, cr| {
            match st_draw.get() {
                0 => {
                    cr.new_sub_path();
                    cr.arc(8.0, 8.0, 4.5, 0.0, std::f64::consts::TAU);
                    cr.set_source_rgba(110.0 / 255.0, 113.0 / 255.0, 122.0 / 255.0, 0.75);
                    cr.set_line_width(1.3);
                    let _ = cr.stroke();
                }
                1 => {
                    cr.new_sub_path();
                    cr.arc(8.0, 8.0, 6.2, 0.0, std::f64::consts::TAU);
                    cr.set_source_rgba(106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0, 0.25);
                    let _ = cr.fill();
                    cr.new_sub_path();
                    cr.arc(8.0, 8.0, 3.6, 0.0, std::f64::consts::TAU);
                    cr.set_source_rgba(106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0, 1.0);
                    let _ = cr.fill();
                }
                _ => {
                    if let Some(ref s) = check_surf {
                        let _ = cr.set_source_surface(s, 1.0, 1.0);
                        let _ = cr.paint();
                    }
                }
            }
            glib::Propagation::Proceed
        });

        let label = gtk::Label::new(Some(text));
        label.style_context().add_class("inst-step-pending");
        label.set_xalign(0.0);

        row.pack_start(&icon_box, false, false, 0);
        row.pack_start(&label, true, true, 0);

        Self {
            widget: row,
            icon_box,
            label,
            state,
        }
    }

    fn set_state(&self, st: u8) {
        self.state.set(st);
        let sc = self.label.style_context();
        sc.remove_class("inst-step-pending");
        sc.remove_class("inst-step-active");
        sc.remove_class("inst-step-done");
        match st {
            0 => sc.add_class("inst-step-pending"),
            1 => sc.add_class("inst-step-active"),
            _ => sc.add_class("inst-step-done"),
        }
        self.icon_box.queue_draw();
    }
}

enum WorkerMsg {
    Progress(InstallProgress),
    Done(Result<SelfInstallReport, String>),
}

#[derive(Clone)]
pub struct InstallerWindow {
    pub window: gtk::Window,
    stack: gtk::Stack,
    notice_box: gtk::Box,
    notice_lbl: gtk::Label,
    progress_frac: Rc<Cell<f64>>,
    progress_target: Rc<Cell<f64>>,
    progress_bar: gtk::DrawingArea,
    progress_lbl: gtk::Label,
    step_rows: Rc<Vec<StepRow>>,
    ready_meta_lbl: gtk::Label,
    error_lbl: gtk::Label,
    installing: Rc<Cell<bool>>,
    closing: Rc<Cell<bool>>,
    ready_watch_gen: Rc<Cell<u64>>,
    baseline_open_count: Rc<Cell<u64>>,
    exit_code: Rc<Cell<i32>>,
    keep_data: bool,
    preview_mode: bool,
}

impl InstallerWindow {
    pub fn new(keep_data: bool, preview_mode: bool) -> Self {
        install_installer_css();

        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("Install ClipFloat");
        window.set_decorated(false);
        window.set_resizable(false);
        window.set_keep_above(true);
        window.set_accept_focus(true);
        window.set_app_paintable(true);
        window.set_default_size(
            INSTALLER_PANEL_W + INSTALLER_SHADOW_MARGIN * 2,
            INSTALLER_PANEL_H + INSTALLER_SHADOW_MARGIN * 2,
        );
        window.set_size_request(
            INSTALLER_PANEL_W + INSTALLER_SHADOW_MARGIN * 2,
            INSTALLER_PANEL_H + INSTALLER_SHADOW_MARGIN * 2,
        );
        window.add_events(gdk::EventMask::KEY_PRESS_MASK);

        if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&window) {
            if let Some(visual) = screen.rgba_visual() {
                window.set_visual(Some(&visual));
            }
        }

        window.connect_draw(|win, cr| {
            let w = win.allocated_width() as f64;
            let h = win.allocated_height() as f64;
            paint_installer_shell(cr, w, h);
            glib::Propagation::Proceed
        });

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_margin_start(INSTALLER_SHADOW_MARGIN);
        root.set_margin_end(INSTALLER_SHADOW_MARGIN);
        root.set_margin_top(INSTALLER_SHADOW_MARGIN);
        root.set_margin_bottom(INSTALLER_SHADOW_MARGIN);
        window.add(&root);

        // ── Top Draggable Header Bar (46px) ──
        let hdr_ebox = gtk::EventBox::new();
        hdr_ebox.set_visible_window(false);
        hdr_ebox.set_size_request(-1, 46);
        set_named_cursor(&hdr_ebox, "grab");

        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hdr.set_margin_start(14);
        hdr.set_margin_end(12);
        hdr.set_margin_top(7);
        hdr.set_margin_bottom(7);

        let mini_ico = svg_gtk_image("clipboard", "#6ACCFB", 17);
        let brand_lbl = gtk::Label::new(Some("ClipFloat"));
        brand_lbl.style_context().add_class("inst-brand");
        let ver_lbl = gtk::Label::new(Some(&format!("v{VERSION}")));
        ver_lbl.style_context().add_class("inst-ver-pill");
        ver_lbl.set_valign(gtk::Align::Center);

        let close_btn = gtk::Button::new();
        close_btn.style_context().add_class("inst-close-btn");
        close_btn.set_relief(gtk::ReliefStyle::None);
        close_btn.set_can_focus(false);
        close_btn.set_tooltip_text(Some("Close"));
        let x_ico = svg_gtk_image("close", "#B6B8C0", 14);
        close_btn.set_image(Some(&x_ico));
        close_btn.set_always_show_image(true);
        set_pointer_cursor(&close_btn);

        hdr.pack_start(&mini_ico, false, false, 0);
        hdr.pack_start(&brand_lbl, false, false, 0);
        hdr.pack_start(&ver_lbl, false, false, 0);
        hdr.pack_end(&close_btn, false, false, 0);
        hdr_ebox.add(&hdr);
        root.pack_start(&hdr_ebox, false, false, 0);

        // Drag window by header
        {
            let win_drag = window.clone();
            hdr_ebox.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    let (rx, ry) = ev.root();
                    win_drag.begin_move_drag(1, rx as i32, ry as i32, ev.time());
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        // ── Stack Content Area ──
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        stack.set_margin_start(20);
        stack.set_margin_end(20);
        stack.set_margin_top(14);
        stack.set_margin_bottom(18);
        root.pack_start(&stack, true, true, 0);

        // ── PAGE 1: WELCOME ──
        let page_welcome = gtk::Box::new(gtk::Orientation::Vertical, 10);

        let hero_badge = make_emblem_badge(
            "clipboard",
            "#6ACCFB",
            (106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0),
            54,
        );
        page_welcome.pack_start(&hero_badge, false, false, 0);

        let w_title = gtk::Label::new(Some("Install ClipFloat"));
        w_title.style_context().add_class("inst-title");
        page_welcome.pack_start(&w_title, false, false, 0);

        let w_sub = gtk::Label::new(Some(
            "Floating Liquid-Graphite clipboard, emojis, GIFs & instant dump.\nInstalls cleanly into hidden ~/.ClipFloat — zero sudo required.",
        ));
        w_sub.style_context().add_class("inst-subtitle");
        w_sub.set_justify(gtk::Justification::Center);
        w_sub.set_line_wrap(true);
        page_welcome.pack_start(&w_sub, false, false, 0);

        let info_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        info_card.style_context().add_class("inst-card");
        info_card.pack_start(
            &make_feature_row("Hidden home folder", "~/.ClipFloat (app, history & settings)"),
            false,
            false,
            0,
        );
        info_card.pack_start(
            &make_feature_row("Global shortcuts", "Super + V popup  ·  Super + Alt + V dump"),
            false,
            false,
            0,
        );
        info_card.pack_start(
            &make_feature_row("Always ready", "Starts on login with automatic HTTPS updates"),
            false,
            false,
            0,
        );
        page_welcome.pack_start(&info_card, false, false, 2);

        // Optional existing-install notice pill
        let notice_box = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        notice_box.style_context().add_class("inst-notice-pill");
        notice_box.set_no_show_all(true);
        let notice_ico = svg_gtk_image("refresh", "#86DAFF", 13);
        notice_ico.set_valign(gtk::Align::Center);
        let notice_lbl = gtk::Label::new(None);
        notice_lbl.style_context().add_class("inst-notice-label");
        notice_lbl.set_xalign(0.0);
        notice_lbl.set_valign(gtk::Align::Center);
        notice_lbl.set_ellipsize(pango::EllipsizeMode::End);
        notice_box.pack_start(&notice_ico, false, false, 0);
        notice_box.pack_start(&notice_lbl, true, true, 0);
        notice_ico.show();
        notice_lbl.show();
        page_welcome.pack_start(&notice_box, false, false, 0);

        let w_spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page_welcome.pack_start(&w_spacer, true, true, 0);

        let w_btns = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let cancel_btn = gtk::Button::with_label("Cancel");
        cancel_btn.style_context().add_class("secondary-btn");
        cancel_btn.set_relief(gtk::ReliefStyle::None);
        cancel_btn.set_can_focus(false);
        cancel_btn.set_size_request(104, 34);
        set_pointer_cursor(&cancel_btn);

        let start_btn = gtk::Button::with_label("Start Installation");
        start_btn.style_context().add_class("white-btn");
        start_btn.set_relief(gtk::ReliefStyle::None);
        start_btn.set_can_focus(false);
        start_btn.set_size_request(-1, 34);
        set_pointer_cursor(&start_btn);

        w_btns.pack_start(&cancel_btn, false, false, 0);
        w_btns.pack_start(&start_btn, true, true, 0);
        page_welcome.pack_start(&w_btns, false, false, 0);
        stack.add_named(&page_welcome, PAGE_WELCOME);

        // ── PAGE 2: PROGRESS ──
        let page_progress = gtk::Box::new(gtk::Orientation::Vertical, 12);

        let p_title = gtk::Label::new(Some("Installing ClipFloat…"));
        p_title.style_context().add_class("inst-title");
        p_title.set_margin_top(6);
        page_progress.pack_start(&p_title, false, false, 0);

        let progress_lbl = gtk::Label::new(Some("Preparing clean installation environment…"));
        progress_lbl.style_context().add_class("inst-subtitle");
        progress_lbl.set_ellipsize(pango::EllipsizeMode::End);
        page_progress.pack_start(&progress_lbl, false, false, 0);

        let progress_frac = Rc::new(Cell::new(0.08f64));
        let progress_target = Rc::new(Cell::new(0.12f64));
        let progress_bar = gtk::DrawingArea::new();
        progress_bar.set_size_request(-1, 10);
        {
            let pf = Rc::clone(&progress_frac);
            progress_bar.connect_draw(move |da, cr| {
                let w = da.allocated_width() as f64;
                let h = da.allocated_height() as f64;
                let r = h / 2.0;

                cairo_rounded_rect(cr, 0.0, 0.0, w, h, r);
                cr.set_source_rgba(24.0 / 255.0, 25.0 / 255.0, 28.0 / 255.0, 1.0);
                let _ = cr.fill_preserve();
                cr.set_source_rgba(74.0 / 255.0, 76.0 / 255.0, 84.0 / 255.0, 0.85);
                cr.set_line_width(1.0);
                let _ = cr.stroke();

                let fill_w = (w * pf.get().clamp(0.04, 1.0)).max(h);
                cairo_rounded_rect(cr, 0.5, 0.5, (fill_w - 1.0).max(h - 1.0), h - 1.0, r);
                let grad = cairo::LinearGradient::new(0.0, 0.0, fill_w, 0.0);
                grad.add_color_stop_rgba(0.0, 74.0 / 255.0, 178.0 / 255.0, 232.0 / 255.0, 1.0);
                grad.add_color_stop_rgba(1.0, 126.0 / 255.0, 218.0 / 255.0, 255.0 / 255.0, 1.0);
                let _ = cr.set_source(&grad);
                let _ = cr.fill();
                glib::Propagation::Proceed
            });
        }
        page_progress.pack_start(&progress_bar, false, false, 4);

        let steps_card = gtk::Box::new(gtk::Orientation::Vertical, 10);
        steps_card.style_context().add_class("inst-card");
        steps_card.set_margin_top(4);

        let step_rows = Rc::new(vec![
            StepRow::new("Stop old processes & clean previous install"),
            StepRow::new("Create ~/.ClipFloat & install native binaries"),
            StepRow::new("Configure shortcuts & login autostart"),
            StepRow::new("Launch & verify background daemon"),
        ]);
        for sr in step_rows.iter() {
            steps_card.pack_start(&sr.widget, false, false, 0);
        }
        page_progress.pack_start(&steps_card, false, false, 2);

        let p_spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page_progress.pack_start(&p_spacer, true, true, 0);

        let p_note = gtk::Label::new(Some("This usually takes less than 2 seconds…"));
        p_note.style_context().add_class("inst-ready-meta");
        page_progress.pack_start(&p_note, false, false, 0);
        stack.add_named(&page_progress, PAGE_PROGRESS);

        // ── PAGE 3: READY (One-Click / Super (Win) + V Auto-Dismiss) ──
        let page_ready = gtk::Box::new(gtk::Orientation::Vertical, 10);

        let ready_badge = make_emblem_badge(
            "check",
            "#6CCB5F",
            (108.0 / 255.0, 203.0 / 255.0, 95.0 / 255.0),
            50,
        );
        page_ready.pack_start(&ready_badge, false, false, 0);

        let r_title = gtk::Label::new(Some("ClipFloat is Ready!"));
        r_title.style_context().add_class("inst-title");
        page_ready.pack_start(&r_title, false, false, 0);

        let r_sub = gtk::Label::new(Some(
            "Press Super (Win) + V anywhere to open ClipFloat — or click below:",
        ));
        r_sub.style_context().add_class("inst-subtitle");
        r_sub.set_justify(gtk::Justification::Center);
        r_sub.set_line_wrap(true);
        page_ready.pack_start(&r_sub, false, false, 0);

        // Interactive One-Click / Hotkey Keycap Showcase Card
        let keycap_btn = gtk::Button::new();
        keycap_btn.style_context().add_class("inst-keycap-card");
        keycap_btn.set_relief(gtk::ReliefStyle::None);
        keycap_btn.set_can_focus(false);
        keycap_btn.set_tooltip_text(Some("Click to open ClipFloat right now, or press Super + V"));
        set_pointer_cursor(&keycap_btn);

        let kc_col = gtk::Box::new(gtk::Orientation::Vertical, 9);
        kc_col.set_halign(gtk::Align::Center);

        let kc_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        kc_row.set_halign(gtk::Align::Center);

        let cap_super = gtk::Label::new(Some("Super (Win)"));
        cap_super.style_context().add_class("inst-keycap");
        let cap_plus = gtk::Label::new(Some("+"));
        cap_plus.style_context().add_class("inst-keycap-plus");
        let cap_v = gtk::Label::new(Some("V"));
        cap_v.style_context().add_class("inst-keycap");
        cap_v.set_size_request(38, -1);

        kc_row.pack_start(&cap_super, false, false, 0);
        kc_row.pack_start(&cap_plus, false, false, 0);
        kc_row.pack_start(&cap_v, false, false, 0);

        let kc_hint = gtk::Label::new(Some("Click here or press Super + V to open ClipFloat"));
        kc_hint.style_context().add_class("inst-keycap-hint");

        kc_col.pack_start(&kc_row, false, false, 0);
        kc_col.pack_start(&kc_hint, false, false, 0);
        keycap_btn.add(&kc_col);
        page_ready.pack_start(&keycap_btn, false, false, 4);

        let ready_meta_lbl =
            gtk::Label::new(Some("Installed in ~/.ClipFloat  ·  Auto-starts on login"));
        ready_meta_lbl.style_context().add_class("inst-ready-meta");
        page_ready.pack_start(&ready_meta_lbl, false, false, 0);

        let r_spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page_ready.pack_start(&r_spacer, true, true, 0);

        let ok_btn = gtk::Button::with_label("OK");
        ok_btn.style_context().add_class("white-btn");
        ok_btn.set_relief(gtk::ReliefStyle::None);
        ok_btn.set_can_focus(false);
        ok_btn.set_size_request(-1, 34);
        set_pointer_cursor(&ok_btn);
        page_ready.pack_start(&ok_btn, false, false, 0);
        stack.add_named(&page_ready, PAGE_READY);

        // ── PAGE 4: ERROR ──
        let page_error = gtk::Box::new(gtk::Orientation::Vertical, 12);

        let err_badge = make_emblem_badge(
            "close",
            "#FF8B82",
            (255.0 / 255.0, 139.0 / 255.0, 130.0 / 255.0),
            50,
        );
        page_error.pack_start(&err_badge, false, false, 2);

        let e_title = gtk::Label::new(Some("Installation Failed"));
        e_title.style_context().add_class("inst-title");
        page_error.pack_start(&e_title, false, false, 0);

        let err_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        err_box.style_context().add_class("inst-error-box");
        let error_lbl = gtk::Label::new(Some("An unexpected error occurred."));
        error_lbl.style_context().add_class("inst-error-text");
        error_lbl.set_xalign(0.0);
        error_lbl.set_line_wrap(true);
        err_box.pack_start(&error_lbl, false, false, 0);
        page_error.pack_start(&err_box, false, false, 2);

        let e_spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page_error.pack_start(&e_spacer, true, true, 0);

        let e_btns = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let err_close_btn = gtk::Button::with_label("Close");
        err_close_btn.style_context().add_class("secondary-btn");
        err_close_btn.set_relief(gtk::ReliefStyle::None);
        err_close_btn.set_can_focus(false);
        err_close_btn.set_size_request(104, 34);
        set_pointer_cursor(&err_close_btn);

        let retry_btn = gtk::Button::with_label("Retry Installation");
        retry_btn.style_context().add_class("white-btn");
        retry_btn.set_relief(gtk::ReliefStyle::None);
        retry_btn.set_can_focus(false);
        retry_btn.set_size_request(-1, 34);
        set_pointer_cursor(&retry_btn);

        e_btns.pack_start(&err_close_btn, false, false, 0);
        e_btns.pack_start(&retry_btn, true, true, 0);
        page_error.pack_start(&e_btns, false, false, 0);
        stack.add_named(&page_error, PAGE_ERROR);

        let inst = Self {
            window: window.clone(),
            stack,
            notice_box,
            notice_lbl,
            progress_frac,
            progress_target,
            progress_bar,
            progress_lbl,
            step_rows,
            ready_meta_lbl,
            error_lbl,
            installing: Rc::new(Cell::new(false)),
            closing: Rc::new(Cell::new(false)),
            ready_watch_gen: Rc::new(Cell::new(0)),
            baseline_open_count: Rc::new(Cell::new(0)),
            exit_code: Rc::new(Cell::new(0)),
            keep_data,
            preview_mode,
        };

        // Detect existing install for the Welcome badge (skipped in preview mode)
        if !preview_mode {
            let existing = detect_existing_install(&InstallPaths::from_env());
            inst.apply_existing_notice(&existing);
        }

        // Wire button signals
        {
            let i = inst.clone();
            close_btn.connect_clicked(move |_| {
                if !i.installing.get() {
                    i.close_smoothly(false);
                }
            });
        }
        {
            let i = inst.clone();
            cancel_btn.connect_clicked(move |_| i.close_smoothly(false));
        }
        {
            let i = inst.clone();
            start_btn.connect_clicked(move |_| i.begin_installation());
        }
        {
            let i = inst.clone();
            retry_btn.connect_clicked(move |_| i.begin_installation());
        }
        {
            let i = inst.clone();
            err_close_btn.connect_clicked(move |_| {
                i.exit_code.set(1);
                i.close_smoothly(false);
            });
        }
        {
            let i = inst.clone();
            ok_btn.connect_clicked(move |_| i.close_smoothly(false));
        }
        {
            let i = inst.clone();
            keycap_btn.connect_clicked(move |_| i.trigger_clipfloat_and_close());
        }

        // Keyboard shortcuts: Enter triggers CTA on welcome/ready, Esc closes when not installing
        {
            let i = inst.clone();
            window.connect_key_press_event(move |_, ev| {
                let kv = ev.keyval();
                let page = i
                    .stack
                    .visible_child_name()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if kv == gdk::keys::constants::Escape && !i.installing.get() {
                    i.close_smoothly(false);
                    return glib::Propagation::Stop;
                }
                if kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter {
                    if page == PAGE_WELCOME {
                        i.begin_installation();
                        return glib::Propagation::Stop;
                    } else if page == PAGE_READY {
                        i.close_smoothly(false);
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }

        if !preview_mode {
            let i = inst.clone();
            window.connect_delete_event(move |_, _| {
                if i.installing.get() {
                    return glib::Propagation::Stop;
                }
                i.ready_watch_gen
                    .set(i.ready_watch_gen.get().wrapping_add(1));
                gtk::main_quit();
                glib::Propagation::Proceed
            });
        }

        inst
    }

    pub fn new_for_preview() -> Self {
        Self::new(false, true)
    }

    fn apply_existing_notice(&self, existing: &ExistingInstallInfo) {
        if existing.found && !existing.summary.is_empty() {
            self.notice_lbl.set_text(&existing.summary);
            self.notice_box.set_no_show_all(false);
            self.notice_box.show_all();
        } else {
            self.notice_box.set_no_show_all(true);
            self.notice_box.hide();
        }
    }

    pub fn center_on_cursor_monitor(&self) {
        let (sx, sy, sw, sh) = gdk::Display::default()
            .and_then(|d| {
                let ptr = d.default_seat().and_then(|s| s.pointer());
                let mon = ptr
                    .map(|p| {
                        let (_, x, y) = p.position();
                        d.monitor_at_point(x, y)
                    })
                    .flatten()
                    .or_else(|| d.primary_monitor());
                mon.map(|m| {
                    let wa = m.workarea();
                    (wa.x(), wa.y(), wa.width(), wa.height())
                })
            })
            .unwrap_or((0, 0, 1920, 1080));

        let total_w = INSTALLER_PANEL_W + INSTALLER_SHADOW_MARGIN * 2;
        let total_h = INSTALLER_PANEL_H + INSTALLER_SHADOW_MARGIN * 2;
        let x = sx + (sw - total_w) / 2;
        let y = sy + (sh - total_h) / 2;
        self.window.move_(x, y);
    }

    fn set_step_progress(&self, active_step: usize, target_frac: f64, msg: &str) {
        self.progress_target.set(target_frac.clamp(0.05, 1.0));
        self.progress_lbl.set_text(msg);
        for (idx, row) in self.step_rows.iter().enumerate() {
            if idx < active_step {
                row.set_state(2);
            } else if idx == active_step {
                row.set_state(1);
            } else {
                row.set_state(0);
            }
        }
    }

    fn begin_installation(&self) {
        if self.installing.get() || self.preview_mode {
            return;
        }
        self.installing.set(true);
        self.progress_frac.set(0.06);
        self.progress_target.set(0.14);
        self.set_step_progress(0, 0.14, "Preparing clean installation environment…");
        self.stack.set_visible_child_name(PAGE_PROGRESS);

        let keep_data = self.keep_data;
        let (tx, rx) = mpsc::channel::<WorkerMsg>();

        let _ = thread::Builder::new()
            .name("clipfloat-self-install".to_string())
            .spawn(move || {
                let mut opts = SelfInstallOptions::default();
                opts.keep_data = keep_data;
                let tx_prog = tx.clone();
                let res = run_self_install(&opts, move |p| {
                    let _ = tx_prog.send(WorkerMsg::Progress(p));
                });
                let _ = tx.send(WorkerMsg::Done(res));
            });

        let i = self.clone();
        glib::timeout_add_local(Duration::from_millis(24), move || {
            // Smoothly ease progress bar toward target
            let cur = i.progress_frac.get();
            let tgt = i.progress_target.get();
            if (tgt - cur).abs() > 0.002 {
                i.progress_frac.set(cur + (tgt - cur) * 0.22);
                i.progress_bar.queue_draw();
            } else if cur != tgt {
                i.progress_frac.set(tgt);
                i.progress_bar.queue_draw();
            }

            while let Ok(msg) = rx.try_recv() {
                match msg {
                    WorkerMsg::Progress(p) => {
                        i.set_step_progress(p.step_index, p.fraction, &p.message);
                    }
                    WorkerMsg::Done(Ok(report)) => {
                        i.installing.set(false);
                        i.progress_frac.set(1.0);
                        i.progress_target.set(1.0);
                        i.set_step_progress(4, 1.0, "ClipFloat is installed and ready!");
                        i.progress_bar.queue_draw();
                        let i2 = i.clone();
                        glib::timeout_add_local_once(Duration::from_millis(240), move || {
                            i2.enter_ready_page(report);
                        });
                        return glib::ControlFlow::Break;
                    }
                    WorkerMsg::Done(Err(err)) => {
                        i.installing.set(false);
                        i.error_lbl.set_text(&err);
                        i.stack.set_visible_child_name(PAGE_ERROR);
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn enter_ready_page(&self, report: SelfInstallReport) {
        self.baseline_open_count.set(report.initial_open_count);
        let meta = if report.daemon_running {
            "Installed in ~/.ClipFloat  ·  Background service running"
        } else {
            "Installed in ~/.ClipFloat  ·  Auto-starts on login"
        };
        self.ready_meta_lbl.set_text(meta);
        self.stack.set_visible_child_name(PAGE_READY);

        if self.preview_mode || !report.daemon_running {
            return;
        }

        // Watch daemon IPC `open-count` every 100ms: the instant the user presses `Super + V`
        // (opening ClipFloat at their cursor), auto-dismiss this installer smoothly!
        let watch_gen = self.ready_watch_gen.get().wrapping_add(1);
        self.ready_watch_gen.set(watch_gen);
        let baseline = report.initial_open_count;
        let i = self.clone();
        glib::timeout_add_local(Duration::from_millis(100), move || {
            if i.closing.get() || i.ready_watch_gen.get() != watch_gen {
                return glib::ControlFlow::Break;
            }
            if let Some(resp) = send_ipc_command("open-count", 120) {
                if let Ok(cnt) = resp.trim().parse::<u64>() {
                    if cnt > baseline {
                        i.close_smoothly(false);
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn trigger_clipfloat_and_close(&self) {
        if self.preview_mode {
            return;
        }
        // Close installer first so focus & cursor go cleanly to ClipFloat!
        self.close_smoothly(true);
    }

    fn close_smoothly(&self, open_clipfloat_after: bool) {
        if self.closing.replace(true) {
            return;
        }
        self.ready_watch_gen
            .set(self.ready_watch_gen.get().wrapping_add(1));

        if open_clipfloat_after {
            // Fire IPC "show" right as we fade out so ClipFloat opens instantly at the cursor
            let _ = send_ipc_command("show", 350);
        }

        if self.preview_mode {
            self.window.hide();
            return;
        }

        let start = Instant::now();
        let dur_ms = 130.0;
        let win = self.window.clone();
        glib::timeout_add_local(Duration::from_millis(16), move || {
            let t = (start.elapsed().as_secs_f64() * 1000.0 / dur_ms).clamp(0.0, 1.0);
            win.set_opacity(1.0 - t);
            if t >= 1.0 {
                win.hide();
                gtk::main_quit();
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    // ── Preview helpers for examples/render_gallery.rs ──

    pub fn show_welcome_for_preview(&self, existing_notice: Option<&str>) {
        if let Some(txt) = existing_notice {
            self.notice_lbl.set_text(txt);
            self.notice_box.set_no_show_all(false);
            self.notice_box.show_all();
        } else {
            self.notice_box.set_no_show_all(true);
            self.notice_box.hide();
        }
        self.stack.set_visible_child_name(PAGE_WELCOME);
    }

    pub fn show_progress_for_preview(&self) {
        self.progress_frac.set(0.68);
        self.progress_target.set(0.68);
        self.set_step_progress(2, 0.68, "Configuring shortcuts & login autostart…");
        self.progress_bar.queue_draw();
        self.stack.set_visible_child_name(PAGE_PROGRESS);
    }

    pub fn show_ready_for_preview(&self) {
        self.ready_meta_lbl
            .set_text("Installed in ~/.ClipFloat  ·  Background service running");
        self.stack.set_visible_child_name(PAGE_READY);
    }
}

/// Launch the interactive Liquid-Graphite Glass Self-Installer Popup UI.
pub fn run_installer_ui(keep_data: bool) -> i32 {
    if gtk::init().is_err() {
        eprintln!(
            "[clipfloat] No graphical display available. Run with '--install' for CLI installation."
        );
        return 1;
    }
    load_bundled_fonts();

    let installer = InstallerWindow::new(keep_data, false);
    installer.window.show_all();
    // Re-hide optional notice box if empty (show_all respects no_show_all, belt-and-suspenders)
    if installer.notice_lbl.text().is_empty() {
        installer.notice_box.hide();
    }
    installer.center_on_cursor_monitor();
    installer.window.present();

    gtk::main();
    installer.exit_code.get()
}
