//! Main floating Liquid Graphite Glass popup window with master expression & clipboard tabs.

use gdk::prelude::*;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::classifier::{format_dump_text, transform_text};
use crate::config::{format_hotkey_label, ClipFloatConfig};
use crate::icons::{render_svg_surface, svg_gtk_image};
use crate::media_loader::{MediaEvent, MediaLoader};
use crate::storage::{ClipboardItem, ClipboardStore};
use crate::styles::{cairo_rounded_rect, connect_draw_after, PIN_GOLD};
use crate::ui_cards::{set_named_cursor, set_pointer_cursor, CardCallbacks, ClipboardCard};
use crate::ui_drawers::{
    attach_scroll_fade_with_opacity, DumpDrawer, DumpDrawerCallbacks, EditDrawer,
    ImageLightboxCallbacks, ImageLightboxWindow, ImagePreviewDrawer, SettingsDrawer,
    SettingsDrawerCallbacks,
};
use crate::ui_tabs::{
    EmojiTab, ExpressionTabCallbacks, GifTab, GifTabCallbacks, HorizontalPillBar, KaomojiTab,
    SymbolsTab,
};
use crate::updater::UpdateCheckResult;
use crate::x11_bridge::{compute_popup_position, X11Bridge};

pub const SHADOW_MARGIN: i32 = 14;
const CARD_PAGE_SIZE: usize = 30;

pub const TAB_CLIPBOARD: usize = 0;
pub const TAB_EMOJI: usize = 1;
pub const TAB_GIF: usize = 2;
pub const TAB_KAOMOJI: usize = 3;
pub const TAB_SYMBOLS: usize = 4;

const PAGE_MAIN: &str = "main";
const PAGE_DUMP: &str = "dump";
const PAGE_SETTINGS: &str = "settings";
const PAGE_EDIT: &str = "edit";
const PAGE_IMG_PREVIEW: &str = "img_preview";

fn search_placeholder(tab_idx: usize) -> &'static str {
    match tab_idx {
        0 => "Search clipboard...",
        1 => "Search 736 emojis (fire, cat, flag, heart)...",
        2 => "Search GIFs (cat, laugh, coding, clap)...",
        3 => "Search kaomojis & ASCII art (cat, sword, shrug, banner)...",
        4 => "Search symbols (arrow, pi, check, euro)...",
        _ => "Search...",
    }
}

fn is_x11_gdk_window(gdk_win: &gdk::Window) -> bool {
    gdk_win.type_().name() == "GdkX11Window"
}

fn gdk_window_xid(gdk_win: &gdk::Window) -> u64 {
    if !is_x11_gdk_window(gdk_win) {
        return 0;
    }
    unsafe {
        let sym = libc::dlsym(
            libc::RTLD_DEFAULT,
            b"gdk_x11_window_get_xid\0".as_ptr() as *const libc::c_char,
        );
        if sym.is_null() {
            return 0;
        }
        let f: unsafe extern "C" fn(*mut gdk::ffi::GdkWindow) -> libc::c_ulong =
            std::mem::transmute(sym);
        use glib::translate::ToGlibPtr;
        f(gdk_win.to_glib_none().0) as u64
    }
}

fn gdk_x11_server_time(gdk_win: &gdk::Window) -> u32 {
    if !is_x11_gdk_window(gdk_win) {
        return 0;
    }
    unsafe {
        let sym = libc::dlsym(
            libc::RTLD_DEFAULT,
            b"gdk_x11_get_server_time\0".as_ptr() as *const libc::c_char,
        );
        if sym.is_null() {
            return 0;
        }
        let f: unsafe extern "C" fn(*mut gdk::ffi::GdkWindow) -> u32 = std::mem::transmute(sym);
        use glib::translate::ToGlibPtr;
        f(gdk_win.to_glib_none().0)
    }
}

fn gdk_x11_set_user_time(gdk_win: &gdk::Window, ts: u32) {
    if ts == 0 || !is_x11_gdk_window(gdk_win) {
        return;
    }
    unsafe {
        let sym = libc::dlsym(
            libc::RTLD_DEFAULT,
            b"gdk_x11_window_set_user_time\0".as_ptr() as *const libc::c_char,
        );
        if sym.is_null() {
            return;
        }
        let f: unsafe extern "C" fn(*mut gdk::ffi::GdkWindow, u32) = std::mem::transmute(sym);
        use glib::translate::ToGlibPtr;
        f(gdk_win.to_glib_none().0, ts);
    }
}

/// Master tab button with frosted active pill & crisp bottom `#7CC8F8` cyan indicator.
/// Painted via `G_CONNECT_AFTER` directly on `GtkButton` — zero `GtkOverlay`, 100% clickable!
#[derive(Clone)]
struct MasterTabButton {
    btn: gtk::Button,
    icon_name: &'static str,
    active: Rc<Cell<bool>>,
}

impl MasterTabButton {
    fn new(icon_name: &'static str, tooltip: &str) -> Self {
        let btn = gtk::Button::new();
        btn.style_context().add_class("master-tab-btn");
        btn.set_relief(gtk::ReliefStyle::None);
        btn.set_can_focus(false);
        btn.set_size_request(39, 35);
        btn.set_tooltip_text(Some(tooltip));
        let ico = svg_gtk_image(icon_name, "#EEEDF2", 21);
        btn.set_image(Some(&ico));
        btn.set_always_show_image(true);
        set_pointer_cursor(&btn);

        let active = Rc::new(Cell::new(false));
        let act_draw = Rc::clone(&active);
        connect_draw_after(&btn, move |w_ref, cr| {
            if act_draw.get() {
                let w = w_ref.allocated_width() as f64;
                let h = w_ref.allocated_height() as f64;
                let pill_w = 24.0;
                let pill_h = 3.0;
                cairo_rounded_rect(cr, (w - pill_w) / 2.0, h - pill_h, pill_w, pill_h, 1.5);
                cr.set_source_rgba(124.0 / 255.0, 200.0 / 255.0, 248.0 / 255.0, 1.0);
                let _ = cr.fill();
            }
        });

        Self {
            btn,
            icon_name,
            active,
        }
    }

    fn set_active(&self, active: bool) {
        self.active.set(active);
        let sc = self.btn.style_context();
        if active {
            sc.add_class("active");
        } else {
            sc.remove_class("active");
        }
        let color = if active { "#FFFFFF" } else { "#EEEDF2" };
        let ico = svg_gtk_image(self.icon_name, color, 21);
        self.btn.set_image(Some(&ico));
        self.btn.queue_draw();
    }
}

/// Header action button with Graphite active bottom cyan pill & optional blue update dot.
/// Painted via `G_CONNECT_AFTER` directly on `GtkButton` — zero `GtkOverlay`, 100% clickable!
#[derive(Clone)]
struct HeaderActionButton {
    btn: gtk::Button,
    icon_name: &'static str,
    drawer_active: Rc<Cell<bool>>,
    has_badge: Rc<Cell<bool>>,
}

impl HeaderActionButton {
    fn new(icon_name: &'static str, tooltip: &str) -> Self {
        let btn = gtk::Button::new();
        btn.style_context().add_class("header-icon-btn");
        btn.set_relief(gtk::ReliefStyle::None);
        btn.set_can_focus(false);
        btn.set_size_request(33, 33);
        btn.set_tooltip_text(Some(tooltip));
        let ico = svg_gtk_image(icon_name, "#F0F0F4", 21);
        btn.set_image(Some(&ico));
        btn.set_always_show_image(true);
        set_pointer_cursor(&btn);

        let drawer_active = Rc::new(Cell::new(false));
        let has_badge = Rc::new(Cell::new(false));

        let da_ref = Rc::clone(&drawer_active);
        let hb_ref = Rc::clone(&has_badge);
        connect_draw_after(&btn, move |w_ref, cr| {
            let w = w_ref.allocated_width() as f64;
            let h = w_ref.allocated_height() as f64;
            if da_ref.get() {
                let pill_w = 22.0;
                let pill_h = 3.0;
                cairo_rounded_rect(cr, (w - pill_w) / 2.0, h - pill_h, pill_w, pill_h, 1.5);
                cr.set_source_rgba(124.0 / 255.0, 200.0 / 255.0, 248.0 / 255.0, 1.0);
                let _ = cr.fill();
            }
            if hb_ref.get() {
                let cx = w - 5.5;
                let cy = 5.5;
                cr.new_sub_path();
                cr.arc(cx, cy, 4.4, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(34.0 / 255.0, 35.0 / 255.0, 37.0 / 255.0, 1.0);
                let _ = cr.fill();
                cr.new_sub_path();
                cr.arc(cx, cy, 3.0, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0, 1.0);
                let _ = cr.fill();
            }
        });

        Self {
            btn,
            icon_name,
            drawer_active,
            has_badge,
        }
    }

    fn set_drawer_active(&self, active: bool) {
        self.drawer_active.set(active);
        let sc = self.btn.style_context();
        if active {
            sc.add_class("active");
        } else {
            sc.remove_class("active");
        }
        let ico = svg_gtk_image(self.icon_name, if active { "#FFFFFF" } else { "#F0F0F4" }, 21);
        self.btn.set_image(Some(&ico));
        self.btn.queue_draw();
    }

    fn set_badge(&self, active: bool) {
        if self.has_badge.get() != active {
            self.has_badge.set(active);
            if self.icon_name == "settings" {
                self.btn.set_tooltip_text(Some(if active {
                    "Settings · Update available! (Ctrl+,)"
                } else {
                    "Settings & History Limit (Ctrl+,)"
                }));
            }
            self.btn.queue_draw();
        }
    }
}

/// Smooth animated Privacy Curtain covering the popup body below the header divider.
/// Uses `GtkDrawingArea` directly (owns its own `GdkWindow`) with immediate pass-through on fade-out.
#[derive(Clone)]
struct PrivacyCurtain {
    widget: gtk::DrawingArea,
    opacity: Rc<Cell<f64>>,
    title: Rc<RefCell<String>>,
    subtitle: Rc<RefCell<String>>,
    fading_out: Rc<Cell<bool>>,
    anim_gen: Rc<Cell<u64>>,
}

impl PrivacyCurtain {
    fn new(on_reveal: Rc<dyn Fn()>, on_hover_reveal: Rc<dyn Fn()>) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_halign(gtk::Align::Fill);
        area.set_valign(gtk::Align::Fill);
        area.set_margin_start(SHADOW_MARGIN + 2);
        area.set_margin_end(SHADOW_MARGIN + 2);
        area.set_margin_top(SHADOW_MARGIN + 52);
        area.set_margin_bottom(SHADOW_MARGIN + 2);
        area.set_no_show_all(true);
        area.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK,
        );
        set_pointer_cursor(&area);

        let opacity = Rc::new(Cell::new(0.0));
        let title = Rc::new(RefCell::new("Pinned · Hover to Peek".to_string()));
        let subtitle = Rc::new(RefCell::new(
            "Move cursor here or click to reveal".to_string(),
        ));
        let fading_out = Rc::new(Cell::new(false));
        let anim_gen = Rc::new(Cell::new(0u64));

        let eye_surf = render_svg_surface("eye", "#74D2FC", 46);
        let op_d = Rc::clone(&opacity);
        let title_d = Rc::clone(&title);
        let sub_d = Rc::clone(&subtitle);

        area.connect_draw(move |da, cr| {
            let op = op_d.get();
            if op <= 0.005 {
                return glib::Propagation::Proceed;
            }
            let w = da.allocated_width() as f64;
            let h = da.allocated_height() as f64;
            if w <= 4.0 || h <= 4.0 {
                return glib::Propagation::Proceed;
            }

            cr.push_group();

            // Straight top under header divider, smooth rounded bottom matching outer shell
            let r = 16.0;
            let deg = std::f64::consts::PI / 180.0;
            cr.new_sub_path();
            cr.move_to(0.0, 0.0);
            cr.line_to(w, 0.0);
            cr.line_to(w, h - r);
            cr.arc(w - r, h - r, r, 0.0, 90.0 * deg);
            cr.line_to(r, h);
            cr.arc(r, h - r, r, 90.0 * deg, 180.0 * deg);
            cr.close_path();

            let grad = cairo::LinearGradient::new(0.0, 0.0, w * 0.78, h * 0.92);
            grad.add_color_stop_rgba(0.00, 94.0 / 255.0, 94.0 / 255.0, 96.0 / 255.0, 1.0);
            grad.add_color_stop_rgba(0.24, 65.0 / 255.0, 66.0 / 255.0, 68.0 / 255.0, 1.0);
            grad.add_color_stop_rgba(0.55, 47.0 / 255.0, 48.0 / 255.0, 50.0 / 255.0, 1.0);
            grad.add_color_stop_rgba(1.00, 44.0 / 255.0, 45.0 / 255.0, 47.0 / 255.0, 1.0);
            let _ = cr.set_source(&grad);
            let _ = cr.fill_preserve();

            let sheen = cairo::RadialGradient::new(w * 0.06, h * 0.04, 0.0, w * 0.06, h * 0.04, w * 0.72);
            sheen.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 36.0 / 255.0);
            sheen.add_color_stop_rgba(0.45, 1.0, 1.0, 1.0, 10.0 / 255.0);
            sheen.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
            let _ = cr.set_source(&sheen);
            let _ = cr.fill();

            let cy = h * 0.44;
            if let Some(ref s) = eye_surf {
                let _ = cr.set_source_surface(s, (w - 46.0) / 2.0, cy - 52.0);
                let _ = cr.paint();
            }

            cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
            cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
            cr.set_font_size(16.0);
            let title_str = title_d.borrow().clone();
            if let Ok(ext) = cr.text_extents(&title_str) {
                cr.move_to(((w - ext.width()) / 2.0).max(16.0), cy + 20.0);
                let _ = cr.show_text(&title_str);
            }

            cr.set_source_rgba(216.0 / 255.0, 218.0 / 255.0, 223.0 / 255.0, 1.0);
            cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
            cr.set_font_size(12.0);
            let sub = sub_d.borrow().clone();
            if let Ok(ext) = cr.text_extents(&sub) {
                cr.move_to(((w - ext.width()) / 2.0).max(16.0), cy + 46.0);
                let _ = cr.show_text(&sub);
            }

            // Two-line resize grip hint at bottom-right
            cr.set_source_rgba(1.0, 1.0, 1.0, 130.0 / 255.0);
            cr.set_line_width(1.35);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.move_to(w - 17.0, h - 9.0);
            cr.line_to(w - 10.0, h - 16.0);
            cr.move_to(w - 13.0, h - 9.0);
            cr.line_to(w - 10.0, h - 12.0);
            let _ = cr.stroke();

            let _ = cr.pop_group_to_source();
            let _ = cr.paint_with_alpha(op);
            glib::Propagation::Proceed
        });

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
            area.connect_button_release_event(move |_, ev| {
                if ev.button() == 1 && pr.replace(false) {
                    on_reveal();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let fo = Rc::clone(&fading_out);
            area.connect_enter_notify_event(move |_, _| {
                if !fo.get() {
                    on_hover_reveal();
                }
                glib::Propagation::Proceed
            });
        }

        Self {
            widget: area,
            opacity,
            title,
            subtitle,
            fading_out,
            anim_gen,
        }
    }

    fn is_visible(&self) -> bool {
        self.widget.is_visible()
    }

    fn set_pass_through(&self, pass: bool) {
        if let Some(win) = self.widget.window() {
            win.set_pass_through(pass);
            if let Some(parent) = win.parent() {
                if parent.window_type() != gdk::WindowType::Toplevel {
                    parent.set_pass_through(pass);
                }
            }
        }
    }

    fn fade_in_with_title(&self, title: &str, reason: &str, animate: bool) {
        *self.title.borrow_mut() = title.to_string();
        *self.subtitle.borrow_mut() = reason.to_string();
        self.fading_out.set(false);
        let gen = self.anim_gen.get().wrapping_add(1);
        self.anim_gen.set(gen);

        if !self.widget.is_visible() {
            self.opacity.set(if animate { 0.0 } else { 1.0 });
            self.widget.show();
        }
        self.set_pass_through(false);
        if !animate {
            self.opacity.set(1.0);
            self.widget.queue_draw();
            return;
        }
        let start_val = self.opacity.get();
        let start_t = Instant::now();
        let op = Rc::clone(&self.opacity);
        let ag = Rc::clone(&self.anim_gen);
        let area = self.widget.clone();
        glib::timeout_add_local(Duration::from_millis(16), move || {
            if ag.get() != gen {
                return glib::ControlFlow::Break;
            }
            let t = (start_t.elapsed().as_secs_f64() * 1000.0 / 180.0).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            op.set(start_val + (1.0 - start_val) * eased);
            area.queue_draw();
            if t >= 1.0 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn fade_out(&self, animate: bool) {
        if !self.widget.is_visible() {
            self.fading_out.set(false);
            self.opacity.set(0.0);
            return;
        }
        self.fading_out.set(true);
        self.set_pass_through(true);
        let gen = self.anim_gen.get().wrapping_add(1);
        self.anim_gen.set(gen);
        if !animate {
            self.opacity.set(0.0);
            self.fading_out.set(false);
            self.widget.hide();
            return;
        }
        let start_val = self.opacity.get();
        let start_t = Instant::now();
        let op = Rc::clone(&self.opacity);
        let ag = Rc::clone(&self.anim_gen);
        let fo = Rc::clone(&self.fading_out);
        let area = self.widget.clone();
        glib::timeout_add_local(Duration::from_millis(16), move || {
            if ag.get() != gen {
                return glib::ControlFlow::Break;
            }
            let t = (start_t.elapsed().as_secs_f64() * 1000.0 / 140.0).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            let cur = start_val * (1.0 - eased);
            op.set(cur);
            area.queue_draw();
            if t >= 1.0 {
                if fo.get() {
                    area.hide();
                    fo.set(false);
                }
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
}

/// Paint the exact Liquid Graphite Glass shell + outer drop shadow in Cairo.
fn paint_liquid_graphite_shell(cr: &cairo::Context, total_w: f64, total_h: f64, opacity: f64) {
    // Clear window to full transparency first
    cr.set_operator(cairo::Operator::Source);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    let _ = cr.paint();
    cr.set_operator(cairo::Operator::Over);

    let m = SHADOW_MARGIN as f64;
    let w = (total_w - m * 2.0).max(40.0);
    let h = (total_h - m * 2.0).max(40.0);

    // Soft layered drop shadow mimicking QGraphicsDropShadowEffect(blur=26, offset=(0,8), alpha=165)
    for i in (1..=10).rev() {
        let spread = (i as f64) * 1.3;
        let step_alpha = (0.042 * (11.0 - i as f64) / 10.0) * opacity;
        cairo_rounded_rect(
            cr,
            m + 1.5 - spread * 0.75,
            m + 4.5 - spread * 0.45,
            w - 3.0 + spread * 1.5,
            h - 3.0 + spread * 1.25,
            16.5 + spread * 0.6,
        );
        cr.set_source_rgba(0.0, 0.0, 0.0, step_alpha);
        let _ = cr.fill();
    }

    let _ = cr.save();
    cr.translate(m, m);

    let rx = 1.75;
    let ry = 1.75;
    let rw = w - 3.5;
    let rh = h - 3.5;
    let rad = 16.5;

    // Clipped interior Liquid Graphite glass layers grouped so body + footer share exact uniform `opacity`
    let _ = cr.save();
    cairo_rounded_rect(cr, rx, ry, rw, rh, rad);
    cr.clip();

    cr.push_group();

    // Lifted Liquid-Graphite studio matte base (#202123 top -> #1C1D1F mid -> #1A1B1D lower)
    cairo_rounded_rect(cr, rx, ry, rw, rh, rad);
    let base_grad = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
    base_grad.add_color_stop_rgba(0.00, 32.0 / 255.0, 33.0 / 255.0, 35.0 / 255.0, 1.0);
    base_grad.add_color_stop_rgba(0.45, 29.0 / 255.0, 30.0 / 255.0, 32.0 / 255.0, 1.0);
    base_grad.add_color_stop_rgba(1.00, 26.0 / 255.0, 27.0 / 255.0, 29.0 / 255.0, 1.0);
    let _ = cr.set_source(&base_grad);
    let _ = cr.fill();

    // Broad top-left silver-white studio glass bloom (washes softly across header & left gutter)
    let broad = cairo::RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, 385.0);
    broad.add_color_stop_rgba(0.00, 128.0 / 255.0, 129.0 / 255.0, 132.0 / 255.0, 128.0 / 255.0);
    broad.add_color_stop_rgba(0.24, 96.0 / 255.0, 97.0 / 255.0, 100.0 / 255.0, 86.0 / 255.0);
    broad.add_color_stop_rgba(0.52, 62.0 / 255.0, 63.0 / 255.0, 66.0 / 255.0, 48.0 / 255.0);
    broad.add_color_stop_rgba(0.80, 42.0 / 255.0, 43.0 / 255.0, 46.0 / 255.0, 22.0 / 255.0);
    broad.add_color_stop_rgba(1.00, 29.0 / 255.0, 30.0 / 255.0, 32.0 / 255.0, 0.0);
    cr.rectangle(0.0, 0.0, w, h * 0.82);
    let _ = cr.set_source(&broad);
    let _ = cr.fill();

    // Concentrated top-left bezel corner frost highlight
    let corner = cairo::RadialGradient::new(6.0, 4.0, 0.0, 6.0, 4.0, 135.0);
    corner.add_color_stop_rgba(0.00, 178.0 / 255.0, 179.0 / 255.0, 182.0 / 255.0, 92.0 / 255.0);
    corner.add_color_stop_rgba(0.40, 118.0 / 255.0, 119.0 / 255.0, 123.0 / 255.0, 42.0 / 255.0);
    corner.add_color_stop_rgba(1.00, 1.0, 1.0, 1.0, 0.0);
    cr.rectangle(0.0, 0.0, w * 0.70, 155.0);
    let _ = cr.set_source(&corner);
    let _ = cr.fill();

    // Subtle header horizontal top gloss (y=0..52)
    let hdr_h = 52.0;
    let hdr_gloss = cairo::LinearGradient::new(0.0, 0.0, w, hdr_h);
    hdr_gloss.add_color_stop_rgba(0.00, 1.0, 1.0, 1.0, 26.0 / 255.0);
    hdr_gloss.add_color_stop_rgba(0.45, 1.0, 1.0, 1.0, 14.0 / 255.0);
    hdr_gloss.add_color_stop_rgba(1.00, 1.0, 1.0, 1.0, 8.0 / 255.0);
    cr.rectangle(0.0, 0.0, w, hdr_h);
    let _ = cr.set_source(&hdr_gloss);
    let _ = cr.fill();

    // Footer ambient glass lift (RGB 32..40) + soft bottom-right specular bloom
    let foot_h = 35.0;
    let foot_y = h - foot_h;
    let foot_grad = cairo::LinearGradient::new(0.0, foot_y, w, h);
    foot_grad.add_color_stop_rgba(0.00, 32.0 / 255.0, 33.0 / 255.0, 35.0 / 255.0, 1.0);
    foot_grad.add_color_stop_rgba(0.65, 34.0 / 255.0, 35.0 / 255.0, 38.0 / 255.0, 1.0);
    foot_grad.add_color_stop_rgba(1.00, 40.0 / 255.0, 42.0 / 255.0, 45.0 / 255.0, 1.0);
    cr.rectangle(0.0, foot_y, w, foot_h);
    let _ = cr.set_source(&foot_grad);
    let _ = cr.fill();

    let br_sheen = cairo::RadialGradient::new(w - 14.0, h - 8.0, 0.0, w - 14.0, h - 8.0, 115.0);
    br_sheen.add_color_stop_rgba(0.00, 1.0, 1.0, 1.0, 24.0 / 255.0);
    br_sheen.add_color_stop_rgba(0.55, 1.0, 1.0, 1.0, 8.0 / 255.0);
    br_sheen.add_color_stop_rgba(1.00, 1.0, 1.0, 1.0, 0.0);
    cr.rectangle(w * 0.45, h - 115.0, w * 0.55, 115.0);
    let _ = cr.set_source(&br_sheen);
    let _ = cr.fill();

    // Exact #454646 graphite header divider
    let hdr_sep = cairo::LinearGradient::new(0.0, hdr_h, w, hdr_h);
    hdr_sep.add_color_stop_rgba(0.00, 80.0 / 255.0, 81.0 / 255.0, 81.0 / 255.0, 1.0);
    hdr_sep.add_color_stop_rgba(0.42, 69.0 / 255.0, 70.0 / 255.0, 70.0 / 255.0, 1.0);
    hdr_sep.add_color_stop_rgba(1.00, 62.0 / 255.0, 63.0 / 255.0, 63.0 / 255.0, 1.0);
    cr.set_line_width(1.0);
    let _ = cr.set_source(&hdr_sep);
    cr.move_to(0.0, hdr_h + 0.5);
    cr.line_to(w, hdr_h + 0.5);
    let _ = cr.stroke();

    // Footer top divider (#454646 grade)
    cr.set_source_rgba(69.0 / 255.0, 70.0 / 255.0, 70.0 / 255.0, 200.0 / 255.0);
    cr.move_to(0.0, foot_y + 0.5);
    cr.line_to(w, foot_y + 0.5);
    let _ = cr.stroke();

    let _ = cr.pop_group_to_source();
    let _ = cr.paint_with_alpha(opacity);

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
    halo1.add_color_stop_rgba(0.00, 226.0 / 255.0, 228.0 / 255.0, 232.0 / 255.0, 68.0 / 255.0);
    halo1.add_color_stop_rgba(0.12, 135.0 / 255.0, 137.0 / 255.0, 142.0 / 255.0, 26.0 / 255.0);
    halo1.add_color_stop_rgba(0.88, 135.0 / 255.0, 137.0 / 255.0, 142.0 / 255.0, 26.0 / 255.0);
    halo1.add_color_stop_rgba(1.00, 206.0 / 255.0, 208.0 / 255.0, 212.0 / 255.0, 62.0 / 255.0);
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
    tb_rim.add_color_stop_rgba(0.06, 172.0 / 255.0, 174.0 / 255.0, 178.0 / 255.0, 138.0 / 255.0);
    tb_rim.add_color_stop_rgba(0.18, 86.0 / 255.0, 88.0 / 255.0, 92.0 / 255.0, 0.0);
    tb_rim.add_color_stop_rgba(0.84, 86.0 / 255.0, 88.0 / 255.0, 92.0 / 255.0, 0.0);
    tb_rim.add_color_stop_rgba(0.95, 166.0 / 255.0, 168.0 / 255.0, 172.0 / 255.0, 142.0 / 255.0);
    tb_rim.add_color_stop_rgba(1.00, 202.0 / 255.0, 204.0 / 255.0, 208.0 / 255.0, 230.0 / 255.0);
    cr.set_line_width(1.2);
    let _ = cr.set_source(&tb_rim);
    let _ = cr.stroke();

    cairo_rounded_rect(cr, rx, ry, rw, rh, rad);
    let tl_rim = cairo::RadialGradient::new(14.0, 14.0, 0.0, 14.0, 14.0, 110.0);
    tl_rim.add_color_stop_rgba(0.00, 240.0 / 255.0, 241.0 / 255.0, 243.0 / 255.0, 195.0 / 255.0);
    tl_rim.add_color_stop_rgba(0.55, 200.0 / 255.0, 202.0 / 255.0, 206.0 / 255.0, 88.0 / 255.0);
    tl_rim.add_color_stop_rgba(1.00, 1.0, 1.0, 1.0, 0.0);
    cr.set_line_width(1.25);
    let _ = cr.set_source(&tl_rim);
    let _ = cr.stroke();

    let _ = cr.restore();
}

// ── Popup Callbacks to Daemon ───────────────────────────────────────────

#[derive(Clone)]
pub struct PopupCallbacks {
    pub on_paste_item: Rc<dyn Fn(i64)>,
    pub on_copy_item: Rc<dyn Fn(i64)>,
    pub on_paste_text: Rc<dyn Fn(String, usize)>,
    pub on_copy_text: Rc<dyn Fn(String, usize)>,
    pub on_paste_expression: Rc<dyn Fn(String)>,
    pub on_paste_gif_image: Rc<dyn Fn(PathBuf)>,
    pub on_pause_toggled: Rc<dyn Fn(bool)>,
    pub on_hotkey_apply: Rc<dyn Fn(String)>,
    pub on_dump_hotkey_apply: Rc<dyn Fn(String)>,
    pub on_history_cleared: Rc<dyn Fn()>,
    pub on_restart_requested: Rc<dyn Fn()>,
    pub on_queue_items: Rc<dyn Fn(Vec<String>)>,
    pub on_queue_clear: Rc<dyn Fn()>,
    pub on_queue_paste_next: Rc<dyn Fn()>,
    pub on_privacy_settings_changed: Rc<dyn Fn()>,
    pub on_auto_update_enabled: Rc<dyn Fn()>,
    pub on_uninstall_confirmed: Rc<dyn Fn()>,
}

struct PopupState {
    keep_open: bool,
    paused: bool,
    modal_open: bool,
    context_menu_open: bool,
    child_popup_count: u32,
    under_mouse: bool,
    shown_at: Instant,
    active_master_tab: usize,
    active_category: String,
    visible_items: Vec<ClipboardItem>,
    rendered_card_count: usize,
    card_widgets: HashMap<i64, ClipboardCard>,
    highlighted_idx: usize,
    selected_ids: HashSet<i64>,
    queue_remaining: usize,
    queue_total: usize,
    toast_gen: u64,
    search_debounce_gen: u64,
    curtain_leave_gen: u64,
    curtain_is_shield: bool,
    focus_lost_gen: u64,
    focus_watch_gen: u64,
    resize_done_gen: u64,
    shield_tick: u64,
    shield_revealed_tool: String,
    surface_opacity: f64,
    syncing_search: bool,
    user_resizing: bool,
    active_uninstall_dialog: Option<gtk::Dialog>,
}

#[derive(Clone)]
pub struct ClipFloatPopup {
    pub window: gtk::Window,
    store: ClipboardStore,
    config: Rc<RefCell<ClipFloatConfig>>,
    x11: Rc<RefCell<X11Bridge>>,
    media: MediaLoader,
    callbacks: PopupCallbacks,
    master_btns: Rc<Vec<MasterTabButton>>,
    dump_btn: HeaderActionButton,
    pause_btn: gtk::Button,
    keep_btn: gtk::Button,
    settings_btn: HeaderActionButton,
    stack: gtk::Stack,
    tab_stack: gtk::Stack,
    _search_box: gtk::Box,
    search: gtk::Entry,
    search_clear_btn: gtk::Button,
    filter_btns: Rc<HashMap<String, gtk::Button>>,
    queue_bar_wrap: gtk::Box,
    queue_lbl: gtk::Label,
    sel_bar_wrap: gtk::Box,
    sel_lbl: gtk::Label,
    cards_scroll: gtk::ScrolledWindow,
    cards_box: gtk::Box,
    emoji_tab: EmojiTab,
    gif_tab: GifTab,
    kaomoji_tab: KaomojiTab,
    symbols_tab: SymbolsTab,
    dump_drawer: DumpDrawer,
    settings_drawer: SettingsDrawer,
    edit_drawer: EditDrawer,
    img_drawer: ImagePreviewDrawer,
    img_lightbox: ImageLightboxWindow,
    footer_lbl: gtk::Label,
    toast_lbl: gtk::Label,
    hint_lbl: gtk::Label,
    privacy_curtain: PrivacyCurtain,
    state: Rc<RefCell<PopupState>>,
}

impl ClipFloatPopup {
    pub fn new(
        store: ClipboardStore,
        config: Rc<RefCell<ClipFloatConfig>>,
        x11: Rc<RefCell<X11Bridge>>,
        media: MediaLoader,
        callbacks: PopupCallbacks,
    ) -> Self {
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("ClipFloat");
        window.set_decorated(false);
        window.set_keep_above(true);
        window.set_skip_taskbar_hint(true);
        window.set_skip_pager_hint(true);
        window.set_type_hint(gdk::WindowTypeHint::Utility);
        window.set_accept_focus(true);
        window.set_app_paintable(true);
        window.add_events(
            gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::FOCUS_CHANGE_MASK
                | gdk::EventMask::KEY_PRESS_MASK,
        );

        if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&window) {
            if let Some(visual) = screen.rgba_visual() {
                window.set_visual(Some(&visual));
            }
        }

        let (init_w, init_h, init_op) = {
            let c = config.borrow();
            (c.window_width, c.window_height, c.window_opacity)
        };
        window.set_default_size(init_w + SHADOW_MARGIN * 2, init_h + SHADOW_MARGIN * 2);
        window.set_size_request(320 + SHADOW_MARGIN * 2, 400 + SHADOW_MARGIN * 2);

        let state = Rc::new(RefCell::new(PopupState {
            keep_open: false,
            paused: false,
            modal_open: false,
            context_menu_open: false,
            child_popup_count: 0,
            under_mouse: false,
            shown_at: Instant::now(),
            active_master_tab: TAB_CLIPBOARD,
            active_category: "all".to_string(),
            visible_items: Vec::new(),
            rendered_card_count: 0,
            card_widgets: HashMap::new(),
            highlighted_idx: 0,
            selected_ids: HashSet::new(),
            queue_remaining: 0,
            queue_total: 0,
            toast_gen: 0,
            search_debounce_gen: 0,
            curtain_leave_gen: 0,
            curtain_is_shield: false,
            focus_lost_gen: 0,
            focus_watch_gen: 0,
            resize_done_gen: 0,
            shield_tick: 0,
            shield_revealed_tool: String::new(),
            surface_opacity: init_op.clamp(0.60, 1.0),
            syncing_search: false,
            user_resizing: false,
            active_uninstall_dialog: None,
        }));

        // Paint Liquid Graphite Glass shell directly on top-level window background.
        // Keep window.opacity() at 1.0 so foreground cards, pills, GIFs, emojis, text, and controls
        // remain 100% opaque while ONLY the shell background scales with `surface_opacity`.
        window.set_opacity(1.0);
        let st_draw = Rc::clone(&state);
        window.connect_draw(move |win, cr| {
            let w = win.allocated_width() as f64;
            let h = win.allocated_height() as f64;
            let shell_op = st_draw.borrow().surface_opacity.clamp(0.60, 1.0);
            paint_liquid_graphite_shell(cr, w, h, shell_op);
            glib::Propagation::Proceed
        });

        let root_overlay = gtk::Overlay::new();
        window.add(&root_overlay);

        let surf_box = gtk::Box::new(gtk::Orientation::Vertical, 7);
        surf_box.set_margin_start(SHADOW_MARGIN + 14);
        surf_box.set_margin_end(SHADOW_MARGIN + 14);
        surf_box.set_margin_top(SHADOW_MARGIN + 7);
        surf_box.set_margin_bottom(SHADOW_MARGIN + 6);
        root_overlay.add(&surf_box);

        // ── Master Top Header Bar (drag handle + 5 tabs + divider + 4 utility icons) ──
        let header_ebox = gtk::EventBox::new();
        header_ebox.set_visible_window(false);
        header_ebox.set_size_request(-1, 38);
        set_named_cursor(&header_ebox, "grab");
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        header_ebox.add(&hdr);

        let grip = svg_gtk_image("grip", "#D8D9DE", 18);
        grip.set_margin_end(2);
        grip.set_tooltip_text(Some("Drag to move"));
        hdr.pack_start(&grip, false, false, 0);

        let master_btns = Rc::new(vec![
            MasterTabButton::new("clipboard", "Clipboard History  (Ctrl+1)"),
            MasterTabButton::new("emoji", "Emoji  (Ctrl+2)"),
            MasterTabButton::new("gif", "GIFs  (Ctrl+3)"),
            MasterTabButton::new("kaomoji", "Kaomoji & ASCII  (Ctrl+4)"),
            MasterTabButton::new("symbols", "Symbols  (Ctrl+5)"),
        ]);
        for mb in master_btns.iter() {
            hdr.pack_start(&mb.btn, false, false, 0);
        }

        let spacer_l = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        hdr.pack_start(&spacer_l, true, true, 0);

        let hdr_sep = gtk::Box::new(gtk::Orientation::Vertical, 0);
        hdr_sep.style_context().add_class("header-sep");
        hdr_sep.set_size_request(1, 21);
        hdr_sep.set_valign(gtk::Align::Center);
        hdr.pack_start(&hdr_sep, false, false, 0);

        let spacer_r = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        hdr.pack_start(&spacer_r, true, true, 0);

        let dump_btn = HeaderActionButton::new("dump", "Dump everything at once");
        hdr.pack_start(&dump_btn.btn, false, false, 0);

        let pause_btn = gtk::Button::new();
        pause_btn.style_context().add_class("header-icon-btn");
        pause_btn.set_relief(gtk::ReliefStyle::None);
        pause_btn.set_can_focus(false);
        pause_btn.set_size_request(33, 33);
        pause_btn.set_tooltip_text(Some("Pause / resume capture"));
        let p_ico = svg_gtk_image("pause", "#F0F0F4", 21);
        pause_btn.set_image(Some(&p_ico));
        pause_btn.set_always_show_image(true);
        set_pointer_cursor(&pause_btn);
        hdr.pack_start(&pause_btn, false, false, 0);

        let keep_btn = gtk::Button::new();
        keep_btn.style_context().add_class("header-icon-btn");
        keep_btn.set_relief(gtk::ReliefStyle::None);
        keep_btn.set_can_focus(false);
        keep_btn.set_size_request(33, 33);
        keep_btn.set_tooltip_text(Some(
            "Keep popup floating on top (auto-masks when unhovered)",
        ));
        let k_ico = svg_gtk_image("keep_top", "#F0F0F4", 21);
        keep_btn.set_image(Some(&k_ico));
        keep_btn.set_always_show_image(true);
        set_pointer_cursor(&keep_btn);
        hdr.pack_start(&keep_btn, false, false, 0);

        let settings_btn = HeaderActionButton::new("settings", "Settings & History Limit (Ctrl+,)");
        hdr.pack_start(&settings_btn.btn, false, false, 0);

        // Header drag-to-move
        {
            let win_drag = window.clone();
            header_ebox.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    if let Some((rx, ry)) = ev.root_coords() {
                        win_drag.begin_move_drag(1, rx as i32, ry as i32, ev.time());
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        surf_box.pack_start(&header_ebox, false, false, 0);

        // ── Root Stack (main + 4 drawers) ──
        let stack = gtk::Stack::new();
        stack.set_homogeneous(false);
        stack.set_transition_type(gtk::StackTransitionType::None);
        surf_box.pack_start(&stack, true, true, 0);

        // Page 0: Main Tabs
        let page_main = gtk::Box::new(gtk::Orientation::Vertical, 12);
        page_main.set_margin_top(12);

        // Fluent Search Bar (exact 17px icon -> 13.5px glyph, 11px spacing, #909092 silver-gray rim)
        let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 11);
        search_box.style_context().add_class("search-box");
        let search_ico = svg_gtk_image("search", "#EBEBED", 17);
        search_box.pack_start(&search_ico, false, false, 0);

        let search = gtk::Entry::new();
        search.style_context().add_class("search-input");
        search.set_has_frame(false);
        search.set_width_chars(1);
        search.set_placeholder_text(Some(search_placeholder(0)));
        search_box.pack_start(&search, true, true, 0);

        let search_clear_btn = gtk::Button::new();
        search_clear_btn.style_context().add_class("search-clear-btn");
        search_clear_btn.set_relief(gtk::ReliefStyle::None);
        search_clear_btn.set_can_focus(false);
        let x_ico = svg_gtk_image("close", "#B0B2BA", 12);
        search_clear_btn.set_image(Some(&x_ico));
        search_clear_btn.set_always_show_image(true);
        search_clear_btn.set_no_show_all(true);
        set_pointer_cursor(&search_clear_btn);
        search_box.pack_end(&search_clear_btn, false, false, 0);
        page_main.pack_start(&search_box, false, false, 0);

        let tab_stack = gtk::Stack::new();
        tab_stack.set_homogeneous(false);
        tab_stack.set_transition_type(gtk::StackTransitionType::None);
        page_main.pack_start(&tab_stack, true, true, 0);

        // Tab 0: Clipboard History
        let clip_tab = gtk::Box::new(gtk::Orientation::Vertical, 11);
        let filter_bar = HorizontalPillBar::new(10);
        let mut filter_btns = HashMap::new();
        for (key, label) in [
            ("all", "All"),
            ("pinned", "Pinned"),
            ("text", "Text"),
            ("images", "Images"),
            ("code", "Code"),
            ("links", "Links"),
        ] {
            let btn = gtk::Button::with_label(label);
            btn.style_context().add_class("filter-pill");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            set_pointer_cursor(&btn);
            filter_bar.add_widget(&btn);
            filter_btns.insert(key.to_string(), btn);
        }
        clip_tab.pack_start(&filter_bar.widget, false, false, 0);

        // Sequential Paste Queue bar
        let queue_bar_wrap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        queue_bar_wrap.set_margin_end(4);
        queue_bar_wrap.set_no_show_all(true);
        let queue_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        queue_bar.style_context().add_class("selection-bar");
        queue_bar.set_size_request(-1, 32);
        let queue_lbl = gtk::Label::new(None);
        queue_lbl.style_context().add_class("card-bold");
        queue_lbl.set_xalign(0.0);
        queue_lbl.set_ellipsize(pango::EllipsizeMode::End);
        let q_next_btn = gtk::Button::with_label("Paste Next");
        q_next_btn.style_context().add_class("white-chip-btn");
        q_next_btn.set_relief(gtk::ReliefStyle::None);
        q_next_btn.set_can_focus(false);
        set_pointer_cursor(&q_next_btn);
        let q_clr_btn = gtk::Button::with_label("Clear");
        q_clr_btn.style_context().add_class("chip-btn");
        q_clr_btn.set_relief(gtk::ReliefStyle::None);
        q_clr_btn.set_can_focus(false);
        set_pointer_cursor(&q_clr_btn);
        queue_bar.pack_start(&queue_lbl, true, true, 0);
        queue_bar.pack_end(&q_clr_btn, false, false, 0);
        queue_bar.pack_end(&q_next_btn, false, false, 0);
        queue_bar.show_all();
        queue_bar_wrap.pack_start(&queue_bar, true, true, 0);
        clip_tab.pack_start(&queue_bar_wrap, false, false, 0);

        // Multi-select batch bar (Dump / Queue / Pin / Delete / Cancel)
        let sel_bar_wrap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sel_bar_wrap.set_margin_end(4);
        sel_bar_wrap.set_no_show_all(true);
        let sel_bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        sel_bar.style_context().add_class("selection-bar");
        sel_bar.set_size_request(-1, 32);
        let sel_lbl = gtk::Label::new(Some("0 selected"));
        sel_lbl.style_context().add_class("card-bold");
        sel_bar.pack_start(&sel_lbl, true, true, 0);
        sel_lbl.set_xalign(0.0);

        let sel_dump_btn = gtk::Button::with_label("Dump");
        let sel_queue_btn = gtk::Button::with_label("Queue");
        let sel_pin_btn = gtk::Button::with_label("Pin");
        let sel_del_btn = gtk::Button::with_label("Delete");
        let sel_cancel_btn = gtk::Button::with_label("Cancel");
        sel_del_btn.style_context().add_class("danger");
        sel_cancel_btn.set_tooltip_text(Some("Cancel selection (Esc)"));
        for b in [
            &sel_dump_btn,
            &sel_queue_btn,
            &sel_pin_btn,
            &sel_del_btn,
            &sel_cancel_btn,
        ] {
            b.style_context().add_class("chip-btn");
            b.set_relief(gtk::ReliefStyle::None);
            b.set_can_focus(false);
            set_pointer_cursor(b);
            sel_bar.pack_start(b, false, false, 0);
        }
        sel_bar.show_all();
        sel_bar_wrap.pack_start(&sel_bar, true, true, 0);
        clip_tab.pack_start(&sel_bar_wrap, false, false, 0);

        // Scrollable cards list with top & bottom Cairo scroll-edge fade overlay
        let cards_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        cards_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        cards_scroll.set_shadow_type(gtk::ShadowType::None);
        cards_scroll.set_propagate_natural_height(false);
        cards_scroll.set_propagate_natural_width(false);
        cards_scroll.set_can_focus(false);

        let cards_box = gtk::Box::new(gtk::Orientation::Vertical, 7);
        cards_box.set_margin_top(2);
        cards_box.set_margin_end(4);
        cards_box.set_margin_bottom(4);
        cards_box.set_valign(gtk::Align::Start);
        cards_scroll.add(&cards_box);

        let st_scroll = Rc::clone(&state);
        attach_scroll_fade_with_opacity(
            &cards_scroll,
            18.0,
            22.0,
            0.0,
            (28.0, 29.0, 31.0),
            Rc::new(move || st_scroll.borrow().surface_opacity.clamp(0.60, 1.0)),
        );
        clip_tab.pack_start(&cards_scroll, true, true, 0);
        tab_stack.add_named(&clip_tab, "0");

        // Late-bound self slot for child widgets that talk back to popup
        let popup_slot: Rc<RefCell<Option<ClipFloatPopup>>> = Rc::new(RefCell::new(None));

        let child_popup_cb: Rc<dyn Fn(bool)> = {
            let ps = Rc::clone(&popup_slot);
            Rc::new(move |open| {
                if let Some(p) = ps.borrow().as_ref() {
                    p.set_child_popup_open(open);
                }
            })
        };

        {
            let cb = Rc::clone(&child_popup_cb);
            search.connect_populate_popup(move |_, popup| {
                cb(true);
                let cb_done = Rc::clone(&cb);
                popup.connect_hide(move |_| cb_done(false));
            });
        }

        let expr_cbs = {
            let ps1 = Rc::clone(&popup_slot);
            let ps2 = Rc::clone(&popup_slot);
            let ps3 = Rc::clone(&popup_slot);
            ExpressionTabCallbacks {
                on_insert: Rc::new(move |txt| {
                    if let Some(p) = ps1.borrow().as_ref() {
                        p.on_insert_expression(txt);
                    }
                }),
                on_hover_hint: Rc::new(move |hint| {
                    if let Some(p) = ps2.borrow().as_ref() {
                        p.set_hover_footer(&hint);
                    }
                }),
                on_toast: Rc::new(move |msg| {
                    if let Some(p) = ps3.borrow().as_ref() {
                        p.show_toast(&msg, 2200);
                    }
                }),
            }
        };

        let emoji_tab = EmojiTab::new(Rc::clone(&config), media.clone(), expr_cbs.clone());
        tab_stack.add_named(&emoji_tab.widget, "1");

        let gif_tab = {
            let ps1 = Rc::clone(&popup_slot);
            let ps2 = Rc::clone(&popup_slot);
            let ps3 = Rc::clone(&popup_slot);
            let ps4 = Rc::clone(&popup_slot);
            GifTab::new(
                Rc::clone(&config),
                media.clone(),
                GifTabCallbacks {
                    on_paste_url: Rc::new(move |u| {
                        if let Some(p) = ps1.borrow().as_ref() {
                            p.on_insert_expression(u);
                        }
                    }),
                    on_paste_image: Rc::new(move |path| {
                        if let Some(p) = ps2.borrow().as_ref() {
                            p.on_insert_gif_image(path);
                        }
                    }),
                    on_open_settings: Rc::new(move || {
                        if let Some(p) = ps3.borrow().as_ref() {
                            p.open_settings_drawer();
                        }
                    }),
                    on_toast: Rc::new(move |msg| {
                        if let Some(p) = ps4.borrow().as_ref() {
                            p.show_toast(&msg, 2200);
                        }
                    }),
                    on_child_popup_toggled: Rc::clone(&child_popup_cb),
                },
            )
        };
        tab_stack.add_named(&gif_tab.widget, "2");

        let kaomoji_tab = KaomojiTab::new(Rc::clone(&config), expr_cbs.clone());
        tab_stack.add_named(&kaomoji_tab.widget, "3");

        let symbols_tab = SymbolsTab::new(Rc::clone(&config), expr_cbs);
        tab_stack.add_named(&symbols_tab.widget, "4");

        stack.add_named(&page_main, PAGE_MAIN);

        // Page 1: Dump Drawer
        let dump_drawer = {
            let ps1 = Rc::clone(&popup_slot);
            let ps2 = Rc::clone(&popup_slot);
            let ps3 = Rc::clone(&popup_slot);
            let ps4 = Rc::clone(&popup_slot);
            let ps5 = Rc::clone(&popup_slot);
            let ps6 = Rc::clone(&popup_slot);
            let ps7 = Rc::clone(&popup_slot);
            DumpDrawer::new(
                Rc::clone(&config),
                DumpDrawerCallbacks {
                    on_back: Rc::new(move || {
                        if let Some(p) = ps1.borrow().as_ref() {
                            p.show_main_page();
                        }
                    }),
                    on_paste_all: Rc::new(move |t, c| {
                        if let Some(p) = ps2.borrow().as_ref() {
                            p.on_dump_paste_all(t, c);
                        }
                    }),
                    on_copy_all: Rc::new(move |t, c| {
                        if let Some(p) = ps3.borrow().as_ref() {
                            p.on_dump_copy_all(t, c);
                        }
                    }),
                    on_queue_all: Rc::new(move |texts| {
                        if let Some(p) = ps4.borrow().as_ref() {
                            p.on_queue_items(texts);
                        }
                    }),
                    on_export: Rc::new(move |sc, sep, ord| {
                        if let Some(p) = ps5.borrow().as_ref() {
                            p.on_dump_export(&sc, &sep, &ord);
                        }
                    }),
                    on_prefs_changed: Rc::new(move |sc, sep, ord| {
                        if let Some(p) = ps6.borrow().as_ref() {
                            let mut cfg = p.config.borrow_mut();
                            cfg.dump_scope = sc;
                            cfg.dump_separator = sep;
                            cfg.dump_order = ord;
                            let _ = cfg.save();
                        }
                    }),
                    items_provider: Rc::new(move |sc| {
                        ps7.borrow()
                            .as_ref()
                            .map(|p| p.resolve_dump_scope(sc))
                            .unwrap_or_default()
                    }),
                    on_child_popup_toggled: Rc::clone(&child_popup_cb),
                },
            )
        };
        stack.add_named(&dump_drawer.widget, PAGE_DUMP);

        // Page 2: Settings Drawer
        let settings_drawer = {
            let ps_back = Rc::clone(&popup_slot);
            let ps_upd = Rc::clone(&popup_slot);
            let ps_gif = Rc::clone(&popup_slot);
            let ps_op = Rc::clone(&popup_slot);
            let ps_hk = Rc::clone(&popup_slot);
            let ps_dhk = Rc::clone(&popup_slot);
            let ps_unp = Rc::clone(&popup_slot);
            let ps_all = Rc::clone(&popup_slot);
            let ps_rst = Rc::clone(&popup_slot);
            let ps_bdg = Rc::clone(&popup_slot);
            let ps_au = Rc::clone(&popup_slot);
            let ps_uninst = Rc::clone(&popup_slot);
            SettingsDrawer::new(
                Rc::clone(&config),
                SettingsDrawerCallbacks {
                    on_back: Rc::new(move || {
                        if let Some(p) = ps_back.borrow().as_ref() {
                            p.show_main_page();
                        }
                    }),
                    on_config_updated: Rc::new(move || {
                        if let Some(p) = ps_upd.borrow().as_ref() {
                            p.on_settings_updated();
                        }
                    }),
                    on_gif_config_updated: Rc::new(move || {
                        if let Some(p) = ps_gif.borrow().as_ref() {
                            p.gif_tab.refresh(None);
                        }
                    }),
                    on_opacity_preview: Rc::new(move |op| {
                        if let Some(p) = ps_op.borrow().as_ref() {
                            let clamped = op.clamp(0.60, 1.0);
                            p.state.borrow_mut().surface_opacity = clamped;
                            p.window.queue_draw();
                            p.cards_scroll.queue_draw();
                        }
                    }),
                    on_hotkey_apply: Rc::new(move |b| {
                        if let Some(p) = ps_hk.borrow().as_ref() {
                            (p.callbacks.on_hotkey_apply)(b);
                        }
                    }),
                    on_dump_hotkey_apply: Rc::new(move |b| {
                        if let Some(p) = ps_dhk.borrow().as_ref() {
                            (p.callbacks.on_dump_hotkey_apply)(b);
                        }
                    }),
                    on_clear_unpinned: Rc::new(move || {
                        if let Some(p) = ps_unp.borrow().as_ref() {
                            p.on_clear_unpinned();
                        }
                    }),
                    on_clear_all: Rc::new(move || {
                        if let Some(p) = ps_all.borrow().as_ref() {
                            p.on_clear_all();
                        }
                    }),
                    on_restart_after_update: Rc::new(move || {
                        if let Some(p) = ps_rst.borrow().as_ref() {
                            (p.callbacks.on_restart_requested)();
                        }
                    }),
                    on_update_badge_changed: Rc::new(move |b| {
                        if let Some(p) = ps_bdg.borrow().as_ref() {
                            p.settings_btn.set_badge(b);
                        }
                    }),
                    on_auto_update_enabled: Rc::new(move || {
                        if let Some(p) = ps_au.borrow().as_ref() {
                            (p.callbacks.on_auto_update_enabled)();
                        }
                    }),
                    on_uninstall_requested: Rc::new(move || {
                        if let Some(p) = ps_uninst.borrow().as_ref() {
                            p.prompt_uninstall_confirmation();
                        }
                    }),
                    on_child_popup_toggled: Rc::clone(&child_popup_cb),
                },
            )
        };
        stack.add_named(&settings_drawer.widget, PAGE_SETTINGS);

        // Page 3: Edit Drawer
        let edit_drawer = {
            let ps1 = Rc::clone(&popup_slot);
            let ps2 = Rc::clone(&popup_slot);
            EditDrawer::new(
                Rc::new(move || {
                    if let Some(p) = ps1.borrow().as_ref() {
                        p.show_main_page();
                    }
                }),
                Rc::new(move |id, txt, paste| {
                    if let Some(p) = ps2.borrow().as_ref() {
                        p.on_edit_saved(id, txt, paste);
                    }
                }),
                Rc::clone(&child_popup_cb),
            )
        };
        stack.add_named(&edit_drawer.widget, PAGE_EDIT);

        // Page 4: Image Preview Drawer (clicking image expands 75% centered screen lightbox)
        let img_drawer = {
            let ps1 = Rc::clone(&popup_slot);
            let ps2 = Rc::clone(&popup_slot);
            let ps3 = Rc::clone(&popup_slot);
            let ps4 = Rc::clone(&popup_slot);
            let ps5 = Rc::clone(&popup_slot);
            ImagePreviewDrawer::new(
                Rc::new(move || {
                    if let Some(p) = ps1.borrow().as_ref() {
                        p.show_main_page();
                    }
                }),
                Rc::new(move |id| {
                    if let Some(p) = ps2.borrow().as_ref() {
                        p.on_card_paste(id);
                    }
                }),
                Rc::new(move |id| {
                    if let Some(p) = ps3.borrow().as_ref() {
                        p.on_card_copy(id);
                    }
                }),
                Rc::new(move |id| {
                    if let Some(p) = ps4.borrow().as_ref() {
                        p.on_save_single_image(id);
                    }
                }),
                Rc::new(move |id| {
                    if let Some(p) = ps5.borrow().as_ref() {
                        p.on_expand_image_lightbox(id);
                    }
                }),
            )
        };
        stack.add_named(&img_drawer.widget, PAGE_IMG_PREVIEW);

        // Centered 75% screen Liquid-Graphite Lightbox window
        let img_lightbox = {
            let ps_close = Rc::clone(&popup_slot);
            let ps_paste = Rc::clone(&popup_slot);
            let ps_copy = Rc::clone(&popup_slot);
            let ps_save = Rc::clone(&popup_slot);
            ImageLightboxWindow::new(ImageLightboxCallbacks {
                on_close: Rc::new(move || {
                    if let Some(p) = ps_close.borrow().as_ref() {
                        p.finish_modal_and_refocus();
                    }
                }),
                on_paste: Rc::new(move |id| {
                    if let Some(p) = ps_paste.borrow().as_ref() {
                        p.state.borrow_mut().modal_open = false;
                        p.on_card_paste(id);
                    }
                }),
                on_copy: Rc::new(move |id| {
                    if let Some(p) = ps_copy.borrow().as_ref() {
                        p.on_card_copy(id);
                    }
                }),
                on_save: Rc::new(move |id| {
                    if let Some(p) = ps_save.borrow().as_ref() {
                        p.state.borrow_mut().modal_open = false;
                        p.on_save_single_image(id);
                    }
                }),
            })
        };

        // ── Footer Bar (fixed-width safe: toast replaces right hint, never widens window!) ──
        let footer_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        footer_row.set_margin_start(2);
        footer_row.set_margin_top(5);
        footer_row.set_margin_bottom(1);

        let footer_lbl = gtk::Label::new(Some("0 / 50"));
        footer_lbl.style_context().add_class("footer-label");
        footer_lbl.set_xalign(0.0);
        footer_row.pack_start(&footer_lbl, false, false, 0);

        let right_footer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let toast_lbl = gtk::Label::new(None);
        toast_lbl.style_context().add_class("toast-label");
        toast_lbl.set_no_show_all(true);
        toast_lbl.set_halign(gtk::Align::End);
        toast_lbl.set_ellipsize(pango::EllipsizeMode::End);

        let hint_lbl = gtk::Label::new(None);
        hint_lbl.style_context().add_class("footer-hint");
        hint_lbl.set_xalign(1.0);
        hint_lbl.set_ellipsize(pango::EllipsizeMode::End);

        right_footer.pack_end(&toast_lbl, false, false, 0);
        right_footer.pack_end(&hint_lbl, true, true, 0);
        footer_row.pack_start(&right_footer, true, true, 0);

        // Crisp 2-line diagonal minimal Graphite resize grip (direct DrawingArea — scoped cursor!)
        let grip_area = gtk::DrawingArea::new();
        grip_area.set_size_request(14, 14);
        grip_area.set_valign(gtk::Align::End);
        grip_area.add_events(gdk::EventMask::BUTTON_PRESS_MASK);
        set_named_cursor(&grip_area, "nwse-resize");
        grip_area.connect_draw(|da, cr| {
            let w = da.allocated_width() as f64;
            let h = da.allocated_height() as f64;
            cr.set_source_rgba(1.0, 1.0, 1.0, 175.0 / 255.0);
            cr.set_line_width(1.35);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.move_to(w - 9.0, h - 2.0);
            cr.line_to(w - 2.0, h - 9.0);
            cr.move_to(w - 5.0, h - 2.0);
            cr.line_to(w - 2.0, h - 5.0);
            let _ = cr.stroke();
            glib::Propagation::Proceed
        });
        {
            let win_rz = window.clone();
            let st_rz = Rc::clone(&state);
            grip_area.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    st_rz.borrow_mut().user_resizing = true;
                    if let Some((rx, ry)) = ev.root_coords() {
                        win_rz.begin_resize_drag(
                            gdk::WindowEdge::SouthEast,
                            1,
                            rx as i32,
                            ry as i32,
                            ev.time(),
                        );
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        footer_row.pack_end(&grip_area, false, false, 0);
        surf_box.pack_start(&footer_row, false, false, 0);

        // Privacy Curtain overlay (direct DrawingArea, hidden by default, pass-through on fade-out)
        let privacy_curtain = {
            let ps_click = Rc::clone(&popup_slot);
            let ps_hover = Rc::clone(&popup_slot);
            PrivacyCurtain::new(
                Rc::new(move || {
                    if let Some(p) = ps_click.borrow().as_ref() {
                        p.reveal_privacy_curtain(true);
                    }
                }),
                Rc::new(move || {
                    if let Some(p) = ps_hover.borrow().as_ref() {
                        p.on_privacy_curtain_hovered();
                    }
                }),
            )
        };
        root_overlay.add_overlay(&privacy_curtain.widget);

        let filter_btns = Rc::new(filter_btns);

        let popup = Self {
            window: window.clone(),
            store,
            config,
            x11,
            media,
            callbacks,
            master_btns: Rc::clone(&master_btns),
            dump_btn: dump_btn.clone(),
            pause_btn: pause_btn.clone(),
            keep_btn: keep_btn.clone(),
            settings_btn: settings_btn.clone(),
            stack,
            tab_stack,
            _search_box: search_box.clone(),
            search: search.clone(),
            search_clear_btn: search_clear_btn.clone(),
            filter_btns: Rc::clone(&filter_btns),
            queue_bar_wrap,
            queue_lbl,
            sel_bar_wrap,
            sel_lbl,
            cards_scroll: cards_scroll.clone(),
            cards_box,
            emoji_tab,
            gif_tab,
            kaomoji_tab,
            symbols_tab,
            dump_drawer,
            settings_drawer,
            edit_drawer,
            img_drawer,
            img_lightbox,
            footer_lbl,
            toast_lbl,
            hint_lbl,
            privacy_curtain,
            state,
        };

        *popup_slot.borrow_mut() = Some(popup.clone());

        // Wire master tabs & header utility buttons
        for (idx, mb) in master_btns.iter().enumerate() {
            let p = popup.clone();
            mb.btn.connect_clicked(move |_| p.switch_master_tab(idx));
        }
        {
            let p = popup.clone();
            dump_btn
                .btn
                .connect_clicked(move |_| p.open_dump_drawer(None));
        }
        {
            let p = popup.clone();
            pause_btn.connect_clicked(move |_| p.toggle_pause());
        }
        {
            let p = popup.clone();
            keep_btn.connect_clicked(move |_| p.toggle_keep_open());
        }
        {
            let p = popup.clone();
            settings_btn
                .btn
                .connect_clicked(move |_| p.open_settings_drawer());
        }

        // Wire filter pills
        for (key, btn) in filter_btns.iter() {
            let p = popup.clone();
            let k = key.clone();
            btn.connect_clicked(move |_| p.set_category(&k));
        }

        // Wire queue & multi-select bar buttons
        {
            let cb = Rc::clone(&popup.callbacks.on_queue_paste_next);
            q_next_btn.connect_clicked(move |_| cb());
        }
        {
            let cb = Rc::clone(&popup.callbacks.on_queue_clear);
            q_clr_btn.connect_clicked(move |_| cb());
        }
        {
            let p = popup.clone();
            sel_dump_btn
                .connect_clicked(move |_| p.open_dump_drawer(Some("selected")));
        }
        {
            let p = popup.clone();
            sel_queue_btn.connect_clicked(move |_| p.queue_selected());
        }
        {
            let p = popup.clone();
            sel_pin_btn.connect_clicked(move |_| p.pin_selected());
        }
        {
            let p = popup.clone();
            sel_del_btn.connect_clicked(move |_| p.delete_selected());
        }
        {
            let p = popup.clone();
            sel_cancel_btn.connect_clicked(move |_| p.clear_selection());
        }

        // Wire search box focus highlight, clear button, and live search
        {
            let sb = search_box.clone();
            search.connect_focus_in_event(move |_, _| {
                sb.style_context().add_class("focused");
                glib::Propagation::Proceed
            });
            let sb2 = search_box.clone();
            search.connect_focus_out_event(move |_, _| {
                sb2.style_context().remove_class("focused");
                glib::Propagation::Proceed
            });
            let s_clr = search.clone();
            search_clear_btn.connect_clicked(move |_| {
                s_clr.set_text("");
                s_clr.grab_focus();
            });
            let p = popup.clone();
            search.connect_changed(move |entry| {
                let txt = entry.text().to_string();
                p.search_clear_btn.set_visible(!txt.is_empty());
                if p.state.borrow().syncing_search {
                    return;
                }
                p.on_search_changed(&txt);
            });
        }

        // Wire cards list pagination & right-margin alignment
        {
            let p = popup.clone();
            let vadj = cards_scroll.vadjustment();
            vadj.connect_value_changed(move |adj| {
                let mx = (adj.upper() - adj.page_size()).max(0.0);
                if mx > 0.0 && adj.value() >= mx - 160.0 {
                    p.append_card_batch(CARD_PAGE_SIZE);
                }
            });
            let p2 = popup.clone();
            vadj.connect_changed(move |_| {
                let p3 = p2.clone();
                glib::idle_add_local_once(move || p3.sync_bar_right_margins());
            });
        }

        // Wire keyboard shortcuts on top-level window
        {
            let p = popup.clone();
            window.connect_key_press_event(move |_, ev| {
                if p.handle_keypress(ev) {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }

        // Wire hover / Pin-on-Top privacy curtain & focus-out auto-dismiss
        {
            let p = popup.clone();
            window.connect_enter_notify_event(move |_, ev| {
                if ev.detail() == gdk::NotifyType::Inferior {
                    return glib::Propagation::Proceed;
                }
                {
                    let mut st = p.state.borrow_mut();
                    st.under_mouse = true;
                    st.curtain_leave_gen = st.curtain_leave_gen.wrapping_add(1);
                }
                p.on_privacy_curtain_hovered();
                glib::Propagation::Proceed
            });
        }
        {
            let p = popup.clone();
            window.connect_leave_notify_event(move |_, ev| {
                if ev.detail() == gdk::NotifyType::Inferior {
                    return glib::Propagation::Proceed;
                }
                let (keep, gen) = {
                    let mut st = p.state.borrow_mut();
                    st.under_mouse = false;
                    st.curtain_leave_gen = st.curtain_leave_gen.wrapping_add(1);
                    (st.keep_open, st.curtain_leave_gen)
                };
                if keep && p.window.is_visible() && !p.has_open_child_popup() {
                    let p2 = p.clone();
                    glib::timeout_add_local_once(Duration::from_millis(150), move || {
                        let ok = {
                            let st = p2.state.borrow();
                            st.curtain_leave_gen == gen && st.keep_open
                        };
                        if ok
                            && p2.window.is_visible()
                            && !p2.has_open_child_popup()
                            && !p2.is_pointer_inside_popup()
                        {
                            p2.state.borrow_mut().curtain_is_shield = false;
                            p2.privacy_curtain.fade_in_with_title(
                                "Pinned · Hover to Peek",
                                "Move cursor here or click to reveal",
                                true,
                            );
                        }
                    });
                }
                glib::Propagation::Proceed
            });
        }
        {
            let p = popup.clone();
            window.connect_focus_out_event(move |_, _| {
                p.handle_focus_lost();
                glib::Propagation::Proceed
            });
        }
        {
            let p = popup.clone();
            window.connect_is_active_notify(move |win| {
                if !win.is_active() {
                    p.handle_focus_lost();
                }
            });
        }

        // Persist user resize cleanly (and auto-reset user_resizing since Mutter consumes ButtonRelease!)
        {
            let p = popup.clone();
            window.connect_configure_event(move |_, ev| {
                let (w, h) = ev.size();
                if p.state.borrow().user_resizing {
                    let cw = (w as i32) - SHADOW_MARGIN * 2;
                    let ch = (h as i32) - SHADOW_MARGIN * 2;
                    if cw >= 320 && ch >= 400 {
                        let mut cfg = p.config.borrow_mut();
                        if cfg.window_width != cw || cfg.window_height != ch {
                            cfg.window_width = cw;
                            cfg.window_height = ch;
                            let _ = cfg.save();
                        }
                    }
                    let gen = {
                        let mut st = p.state.borrow_mut();
                        st.resize_done_gen = st.resize_done_gen.wrapping_add(1);
                        st.resize_done_gen
                    };
                    let p2 = p.clone();
                    glib::timeout_add_local_once(Duration::from_millis(220), move || {
                        if p2.state.borrow().resize_done_gen == gen
                            && !p2.x11.borrow().is_left_button_pressed()
                        {
                            p2.state.borrow_mut().user_resizing = false;
                        }
                    });
                }
                false
            });
            let st_rel = Rc::clone(&popup.state);
            window.connect_button_release_event(move |_, _| {
                st_rel.borrow_mut().user_resizing = false;
                glib::Propagation::Proceed
            });
        }

        // Poll async MediaLoader events on the GTK main thread every 30ms
        {
            let p = popup.clone();
            glib::timeout_add_local(Duration::from_millis(30), move || {
                for ev in p.media.drain_events() {
                    match ev {
                        MediaEvent::EmojiReady { emoji, path } => {
                            p.emoji_tab.on_emoji_png_ready(&emoji, &path);
                        }
                        MediaEvent::GifFileReady { url, path } => {
                            p.gif_tab.on_gif_file_ready(&url, &path);
                        }
                        MediaEvent::GifSearchPageReady {
                            request_id,
                            page,
                            results,
                            next_cursor,
                            has_more,
                            error,
                        } => {
                            p.gif_tab.on_remote_page_ready(
                                request_id,
                                page,
                                results,
                                next_cursor,
                                has_more,
                                error,
                            );
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // Anti-Screenshot Shield 45ms poll timer
        {
            let p = popup.clone();
            glib::timeout_add_local(Duration::from_millis(45), move || {
                p.poll_anti_screenshot();
                glib::ControlFlow::Continue
            });
        }

        window.show_all();
        window.hide();
        popup.sync_filter_pills();
        popup.sync_master_tabs();
        popup.update_hints();
        popup
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn active_master_tab(&self) -> usize {
        self.state.borrow().active_master_tab
    }

    pub fn current_page_name(&self) -> String {
        self.stack
            .visible_child_name()
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    pub fn is_keep_open(&self) -> bool {
        self.state.borrow().keep_open
    }

    pub fn is_paused(&self) -> bool {
        self.state.borrow().paused
    }

    pub fn is_privacy_curtain_visible(&self) -> bool {
        self.privacy_curtain.is_visible()
    }

    pub fn visible_item_count(&self) -> usize {
        self.state.borrow().visible_items.len()
    }

    pub fn search_entry(&self) -> gtk::Entry {
        self.search.clone()
    }

    pub fn click_master_tab_btn(&self, idx: usize) {
        if let Some(mb) = self.master_btns.get(idx) {
            mb.btn.clicked();
        }
    }

    pub fn click_dump_btn(&self) {
        self.dump_btn.btn.clicked();
    }

    pub fn click_settings_btn(&self) {
        self.settings_btn.btn.clicked();
    }

    pub fn click_pause_btn(&self) {
        self.pause_btn.clicked();
    }

    pub fn click_keep_btn(&self) {
        self.keep_btn.clicked();
    }

    pub fn click_filter_pill(&self, key: &str) {
        if let Some(btn) = self.filter_btns.get(key) {
            btn.clicked();
        }
    }

    pub fn set_child_popup_open(&self, open: bool) {
        if open {
            let mut st = self.state.borrow_mut();
            st.child_popup_count = st.child_popup_count.saturating_add(1);
        } else {
            // Re-activate ClipFloat BEFORE clearing the guard so GNOME Mutter's transient
            // focus handoff when a ComboBox dropdown or Entry context menu closes never dismisses us.
            if self.window.is_visible() {
                self.activate_popup_window();
            }
            let p = self.clone();
            glib::timeout_add_local_once(Duration::from_millis(100), move || {
                let mut st = p.state.borrow_mut();
                st.child_popup_count = st.child_popup_count.saturating_sub(1);
            });
        }
    }

    pub fn window_opacity(&self) -> f64 {
        self.window.opacity()
    }

    pub fn set_panel_opacity(&self, op: f64) {
        let clamped = op.clamp(0.60, 1.0);
        self.state.borrow_mut().surface_opacity = clamped;
        self.window.queue_draw();
        self.cards_scroll.queue_draw();
    }

    pub fn panel_opacity(&self) -> f64 {
        self.state.borrow().surface_opacity
    }

    pub fn gif_subtab_heights(&self) -> Vec<i32> {
        self.gif_tab
            .subtab_widgets()
            .into_iter()
            .filter(|w| w.is_visible())
            .map(|w| w.allocated_height())
            .collect()
    }

    pub fn filter_pill_heights(&self) -> Vec<i32> {
        self.filter_btns
            .values()
            .filter(|b| b.is_visible())
            .map(|b| b.allocated_height())
            .collect()
    }

    pub fn cancel_pending_saves(&self) {
        self.settings_drawer.cancel_pending_saves();
    }

    pub fn hide_without_saving(&self) {
        self.cancel_pending_saves();
        self.img_lightbox.close_silent();
        let active_dlg = self.state.borrow_mut().active_uninstall_dialog.take();
        if let Some(dlg) = active_dlg {
            dlg.hide();
            unsafe {
                dlg.destroy();
            }
        }
        {
            let mut st = self.state.borrow_mut();
            st.modal_open = false;
            st.user_resizing = false;
            st.curtain_is_shield = false;
            st.focus_watch_gen = st.focus_watch_gen.wrapping_add(1);
        }
        if self.window.is_visible() {
            self.privacy_curtain.fade_out(false);
            self.gif_tab.set_animations_active(false);
            self.dump_drawer.clear_buffers();
            self.edit_drawer.clear_buffers();
            self.img_drawer.clear_preview();
            self.window.hide();
        }
    }

    pub fn click_uninstall_btn(&self) {
        self.settings_drawer.uninstall_btn().clicked();
    }

    pub fn active_uninstall_dialog(&self) -> Option<gtk::Dialog> {
        self.state.borrow().active_uninstall_dialog.clone()
    }

    pub fn respond_uninstall_dialog(&self, resp: gtk::ResponseType) {
        let dlg_opt = self.state.borrow().active_uninstall_dialog.clone();
        if let Some(dlg) = dlg_opt {
            dlg.response(resp);
        }
    }

    pub fn prompt_uninstall_confirmation(&self) {
        let existing_opt = self.state.borrow().active_uninstall_dialog.clone();
        if let Some(existing) = existing_opt {
            existing.present();
            return;
        }
        self.state.borrow_mut().modal_open = true;
        let dialog = gtk::Dialog::with_buttons(
            Some("Uninstall ClipFloat?"),
            Some(&self.window),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Uninstall", gtk::ResponseType::Accept),
            ],
        );
        dialog.set_modal(true);
        dialog.set_default_response(gtk::ResponseType::Cancel);

        if let Some(btn) = dialog.widget_for_response(gtk::ResponseType::Accept) {
            btn.style_context().add_class("danger-btn");
        }
        if let Some(btn) = dialog.widget_for_response(gtk::ResponseType::Cancel) {
            btn.style_context().add_class("secondary-btn");
        }

        let area = dialog.content_area();
        area.set_spacing(8);
        area.set_margin_start(14);
        area.set_margin_end(14);
        area.set_margin_top(12);
        area.set_margin_bottom(10);

        let title_lbl = gtk::Label::new(Some("Remove ClipFloat from this user account?"));
        title_lbl.style_context().add_class("card-bold");
        title_lbl.set_xalign(0.0);

        let body_lbl = gtk::Label::new(Some(
            "This will stop the running ClipFloat daemon and permanently delete:\n\
             • Hidden ~/.ClipFloat folder (binaries, history, pins, images, caches & config)\n\
             • Symlinks in ~/.local/bin (clipfloat & clipfloat-trigger)\n\
             • Autostart entry (clipfloat.desktop)\n\
             • IPC socket and registered desktop hotkeys\n\n\
             Any separate source code repository will remain untouched.",
        ));
        body_lbl.style_context().add_class("meta-label");
        body_lbl.set_xalign(0.0);
        body_lbl.set_line_wrap(true);
        body_lbl.set_max_width_chars(46);

        area.pack_start(&title_lbl, false, false, 0);
        area.pack_start(&body_lbl, false, false, 0);

        self.state.borrow_mut().active_uninstall_dialog = Some(dialog.clone());

        {
            let p = self.clone();
            dialog.connect_response(move |dlg, resp| {
                let was_active = p.state.borrow_mut().active_uninstall_dialog.take().is_some();
                dlg.hide();
                unsafe {
                    dlg.destroy();
                }
                if !was_active {
                    return;
                }
                if resp == gtk::ResponseType::Accept {
                    p.state.borrow_mut().modal_open = false;
                    (p.callbacks.on_uninstall_confirmed)();
                } else {
                    p.finish_modal_and_refocus();
                }
            });
        }
        {
            let p = self.clone();
            dialog.connect_delete_event(move |dlg, _| {
                let was_active = p.state.borrow_mut().active_uninstall_dialog.take().is_some();
                dlg.hide();
                unsafe {
                    dlg.destroy();
                }
                if was_active {
                    p.finish_modal_and_refocus();
                }
                glib::Propagation::Stop
            });
        }

        dialog.show_all();
    }

    pub fn is_image_lightbox_visible(&self) -> bool {
        self.img_lightbox.is_visible()
    }

    pub fn image_lightbox_window(&self) -> gtk::Window {
        self.img_lightbox.window.clone()
    }

    pub fn image_lightbox_frame_size(&self) -> (i32, i32) {
        self.img_lightbox.frame_size()
    }

    pub fn close_image_lightbox(&self) {
        self.img_lightbox.close();
    }

    pub fn test_simulate_focus_lost(&self) {
        self.handle_focus_lost();
    }

    pub fn has_open_child_popup(&self) -> bool {
        let st = self.state.borrow();
        st.modal_open || st.context_menu_open || st.child_popup_count > 0
    }

    fn is_pointer_inside_popup(&self) -> bool {
        if !self.window.is_visible() {
            return false;
        }
        if let Some((px, py)) = self.x11.borrow().get_pointer_pos() {
            let (wx, wy) = self.window.position();
            let (ww, wh) = self.window.size();
            let left = wx + SHADOW_MARGIN;
            let top = wy + SHADOW_MARGIN;
            let right = wx + ww - SHADOW_MARGIN;
            let bottom = wy + wh - SHADOW_MARGIN;
            return px >= left && px <= right && py >= top && py <= bottom;
        }
        self.state.borrow().under_mouse
    }

    fn own_xid(&self) -> u64 {
        self.window
            .window()
            .map(|gw| gdk_window_xid(&gw))
            .unwrap_or(0)
    }

    fn activate_window_native(&self, win: &gtk::Window) {
        if let Some(gdk_win) = win.window() {
            let ts = gdk_x11_server_time(&gdk_win);
            gdk_x11_set_user_time(&gdk_win, ts);
            win.present_with_time(ts);
            let xid = gdk_window_xid(&gdk_win);
            if xid != 0 {
                self.x11.borrow().activate_window_with_time(xid, ts, true);
            }
        } else {
            win.present_with_time(0);
        }
    }

    fn activate_popup_window(&self) {
        self.activate_window_native(&self.window);
    }

    /// Re-activate ClipFloat after closing a child modal or lightbox, holding `modal_open`
    /// for 140ms while GNOME Mutter finishes handing X11 focus back so ClipFloat never self-dismisses.
    fn finish_modal_and_refocus(&self) {
        if self.window.is_visible() {
            self.state.borrow_mut().shown_at = Instant::now();
            self.activate_popup_window();
        }
        let p = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(28), move || {
            if p.window.is_visible() && !p.img_lightbox.is_visible() && !p.window.is_active() {
                p.activate_popup_window();
            }
        });
        let p_clr = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(140), move || {
            if !p_clr.img_lightbox.is_visible() {
                p_clr.state.borrow_mut().modal_open = false;
            }
        });
    }

    fn on_privacy_curtain_hovered(&self) {
        if self.privacy_curtain.is_visible() {
            let blocked = self.config.borrow().anti_screenshot
                && X11Bridge::detect_active_screenshot_tool().is_some();
            if !blocked {
                self.state.borrow_mut().curtain_is_shield = false;
                self.privacy_curtain.fade_out(true);
            }
        }
    }

    fn is_active_window_screenshot_tool(&self, active_win: u64) -> bool {
        if active_win == 0 {
            return false;
        }
        let cls = self.x11.borrow().get_window_wm_class(active_win);
        X11Bridge::is_screenshot_window_class(&cls)
    }

    fn handle_focus_lost(&self) {
        let (keep, resizing, elapsed, anti_ss, lost_gen) = {
            let mut st = self.state.borrow_mut();
            st.focus_lost_gen = st.focus_lost_gen.wrapping_add(1);
            (
                st.keep_open,
                st.user_resizing,
                st.shown_at.elapsed().as_secs_f64(),
                self.config.borrow().anti_screenshot,
                st.focus_lost_gen,
            )
        };
        if !self.window.is_visible() || self.has_open_child_popup() || resizing {
            return;
        }
        if keep {
            if anti_ss {
                self.state.borrow_mut().curtain_is_shield = true;
                self.privacy_curtain.fade_in_with_title(
                    "Anti-Screenshot Shield Active",
                    "Focus lost — hover or click to reveal",
                    true,
                );
            } else if !self.is_pointer_inside_popup() {
                self.state.borrow_mut().curtain_is_shield = false;
                self.privacy_curtain.fade_in_with_title(
                    "Pinned · Hover to Peek",
                    "Move cursor here or click to reveal",
                    true,
                );
            }
            return;
        }

        // Anti-Screenshot Shield ON: dismiss immediately on ANY focus loss (including GNOME PrintScreen grab)
        if anti_ss {
            if elapsed > 0.12 {
                self.dismiss();
            } else {
                let p = self.clone();
                glib::timeout_add_local_once(Duration::from_millis(25), move || {
                    if p.window.is_visible()
                        && !p.window.is_active()
                        && !p.has_open_child_popup()
                    {
                        p.activate_popup_window();
                    }
                });
            }
            return;
        }

        // Anti-Screenshot Shield OFF:
        // Distinguish switching to another app window from GNOME Shell's PrintScreen grab
        // (which sends FocusOut/NotifyGrab while keeping _NET_ACTIVE_WINDOW == own_xid!).
        if elapsed <= 0.22 {
            let p = self.clone();
            glib::timeout_add_local_once(Duration::from_millis(25), move || {
                if p.window.is_visible() && !p.window.is_active() && !p.has_open_child_popup() {
                    p.activate_popup_window();
                }
            });
            return;
        }

        let x11_avail = {
            let x = self.x11.borrow();
            x.available && !x.is_wayland()
        };
        if !x11_avail {
            self.dismiss();
            return;
        }

        let own_xid = self.own_xid();
        let active_win = self.x11.borrow().get_active_window();
        if own_xid != 0 && active_win != 0 && active_win != own_xid {
            if !self.is_active_window_screenshot_tool(active_win) {
                self.dismiss();
            }
            return;
        }

        // _NET_ACTIVE_WINDOW is still own_xid (or 0): either GNOME Shell's PrintScreen
        // interactive overlay grabbed input (keep visible so user CAN screenshot ClipFloat!),
        // or FocusOut arrived a few ms before Mutter updated _NET_ACTIVE_WINDOW. Re-check in 70ms.
        let p = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(70), move || {
            let still_valid = {
                let st = p.state.borrow();
                st.focus_lost_gen == lost_gen
                    && !st.keep_open
                    && !st.user_resizing
                    && !p.config.borrow().anti_screenshot
            };
            if !still_valid
                || !p.window.is_visible()
                || p.window.is_active()
                || p.has_open_child_popup()
            {
                return;
            }
            let own = p.own_xid();
            let act = p.x11.borrow().get_active_window();
            if own != 0 && act == own {
                // Still the active EWMH window during a Shell modal grab (e.g. PrintScreen):
                // keep ClipFloat visible because Anti-Screenshot Shield is OFF!
                return;
            }
            if act != 0 && p.is_active_window_screenshot_tool(act) {
                return;
            }
            if act == 0 && p.x11.borrow().is_printscreen_pressed() {
                return;
            }
            p.dismiss();
        });
    }

    pub fn set_update_available(&self, res: &UpdateCheckResult) {
        self.settings_btn
            .set_badge(res.ok && res.update_available);
        self.settings_drawer.apply_update_check_result(res);
    }

    pub fn trigger_check_updates(&self) {
        self.settings_drawer.trigger_check_updates();
    }

    pub fn update_hints(&self) {
        let dump_hk = format_hotkey_label(&self.config.borrow().dump_hotkey);
        self.dump_btn.btn.set_tooltip_text(Some(&format!(
            "Dump everything at once  (Ctrl+D here · {dump_hk} anywhere)"
        )));
        let in_drawer = self
            .stack
            .visible_child_name()
            .map(|n| n.as_str() != PAGE_MAIN)
            .unwrap_or(false);
        let (tab, q_rem) = {
            let st = self.state.borrow();
            (st.active_master_tab, st.queue_remaining)
        };
        if tab == TAB_CLIPBOARD || in_drawer {
            if q_rem > 0 {
                self.hint_lbl
                    .set_text(&format!("Enter: Paste · {dump_hk}: Next ({q_rem})"));
            } else {
                self.hint_lbl
                    .set_text(&format!("Enter: Paste · {dump_hk}: Dump All"));
            }
        } else {
            self.hint_lbl.set_text("Enter: Insert · Ctrl+1–5: Tabs");
        }
    }

    pub fn switch_master_tab(&self, tab_idx: usize) {
        self.state.borrow_mut().active_master_tab = tab_idx;
        self.show_main_page();
        self.tab_stack.set_visible_child_name(&tab_idx.to_string());
        self.search
            .set_placeholder_text(Some(search_placeholder(tab_idx)));
        self.state.borrow_mut().syncing_search = true;
        self.search.set_text("");
        self.state.borrow_mut().syncing_search = false;
        self.sync_master_tabs();
        self.update_hints();

        match tab_idx {
            TAB_CLIPBOARD => self.refresh_list(),
            TAB_EMOJI => {
                self.emoji_tab.refresh(Some(""));
                self.footer_lbl.set_text("Emoji");
            }
            TAB_GIF => {
                self.gif_tab.refresh(Some(""));
                self.footer_lbl.set_text("GIFs");
            }
            TAB_KAOMOJI => {
                self.kaomoji_tab.refresh(Some(""));
                self.footer_lbl.set_text("Kaomoji & ASCII");
            }
            TAB_SYMBOLS => {
                self.symbols_tab.refresh(Some(""));
                self.footer_lbl.set_text("Symbols");
            }
            _ => {}
        }
        self.sync_gif_playback();
        self.search.grab_focus();
    }

    fn sync_gif_playback(&self) {
        let on_main = self
            .stack
            .visible_child_name()
            .map(|n| n.as_str() == PAGE_MAIN)
            .unwrap_or(true);
        let gif_vis = self.window.is_visible()
            && on_main
            && self.state.borrow().active_master_tab == TAB_GIF;
        self.gif_tab.set_animations_active(gif_vis);
    }

    fn sync_master_tabs(&self) {
        let active = self.state.borrow().active_master_tab;
        let on_main = self
            .stack
            .visible_child_name()
            .map(|n| n.as_str() == PAGE_MAIN)
            .unwrap_or(true);
        for (idx, mb) in self.master_btns.iter().enumerate() {
            mb.set_active(on_main && idx == active);
        }
    }

    fn set_hover_footer(&self, text: &str) {
        if self.state.borrow().active_master_tab != TAB_CLIPBOARD && !text.is_empty() {
            let short: String = text.chars().take(36).collect();
            self.footer_lbl.set_text(&short);
        }
    }

    pub fn show_at_cursor(&self, open_dump: bool) {
        self.show_main_page();
        self.state.borrow_mut().syncing_search = true;
        self.search.set_text("");
        self.state.borrow_mut().syncing_search = false;
        self.state.borrow_mut().highlighted_idx = 0;

        if open_dump {
            self.refresh_list();
            self.open_dump_drawer(None);
        } else {
            let active_tab = self.state.borrow().active_master_tab;
            match active_tab {
                TAB_CLIPBOARD => self.refresh_list(),
                TAB_EMOJI => self.emoji_tab.refresh(Some("")),
                TAB_GIF => self.gif_tab.refresh(Some("")),
                TAB_KAOMOJI => self.kaomoji_tab.refresh(Some("")),
                TAB_SYMBOLS => self.symbols_tab.refresh(Some("")),
                _ => {}
            }
        }
        self.update_hints();

        let (cx, cy) = self.x11.borrow().get_pointer_pos().unwrap_or_else(|| {
            gdk::Display::default()
                .and_then(|d| d.default_seat())
                .and_then(|s| s.pointer())
                .map(|p| {
                    let (_, x, y) = p.position();
                    (x, y)
                })
                .unwrap_or((400, 300))
        });

        let (sx, sy, sw, sh) = gdk::Display::default()
            .and_then(|d| d.monitor_at_point(cx, cy).or_else(|| d.primary_monitor()))
            .map(|m| {
                let wa = m.workarea();
                (wa.x(), wa.y(), wa.width(), wa.height())
            })
            .unwrap_or((0, 0, 1920, 1080));

        let (vis_w, vis_h) = {
            let c = self.config.borrow();
            (c.window_width, c.window_height)
        };
        let (tx, ty) = compute_popup_position(cx, cy, vis_w, vis_h, sx, sy, sw, sh, 12, 12);
        let win_x = tx - SHADOW_MARGIN;
        let win_y = ty - SHADOW_MARGIN;

        let focus_gen = {
            let mut st = self.state.borrow_mut();
            st.shown_at = Instant::now();
            st.user_resizing = false;
            st.focus_watch_gen = st.focus_watch_gen.wrapping_add(1);
            st.focus_watch_gen
        };
        self.window
            .resize(vis_w + SHADOW_MARGIN * 2, vis_h + SHADOW_MARGIN * 2);
        self.window.move_(win_x, win_y);
        self.window.set_opacity(0.0);
        self.window.show();
        self.window.move_(win_x, win_y);
        self.activate_popup_window();

        // Post-map re-activation (once Mutter processes MapRequest) so keyboard focus lands cleanly
        {
            let p = self.clone();
            let focus_search = !open_dump;
            glib::timeout_add_local_once(Duration::from_millis(28), move || {
                if !p.window.is_visible() || p.state.borrow().focus_watch_gen != focus_gen {
                    return;
                }
                if !p.window.is_active() {
                    p.activate_popup_window();
                }
                if focus_search && p.current_page_name() == PAGE_MAIN {
                    p.search.grab_focus();
                }
            });
        }

        // Lightweight X11 focus watchdog (active ONLY while popup is visible):
        // guarantees popup auto-dismisses if another window becomes active even if Mutter
        // suppressed initial FocusIn or dropped an early FocusOut.
        {
            let p = self.clone();
            glib::timeout_add_local(Duration::from_millis(120), move || {
                let (keep, resizing, elapsed, gen_ok) = {
                    let st = p.state.borrow();
                    (
                        st.keep_open,
                        st.user_resizing,
                        st.shown_at.elapsed().as_secs_f64(),
                        st.focus_watch_gen == focus_gen,
                    )
                };
                if !gen_ok || !p.window.is_visible() {
                    return glib::ControlFlow::Break;
                }
                if p.has_open_child_popup() || resizing || elapsed < 0.35 {
                    return glib::ControlFlow::Continue;
                }
                let active_win = p.x11.borrow().get_active_window();
                let own_xid = p.own_xid();
                if active_win != 0 && own_xid != 0 && active_win != own_xid {
                    let anti_ss = p.config.borrow().anti_screenshot;
                    if !anti_ss && p.is_active_window_screenshot_tool(active_win) {
                        return glib::ControlFlow::Continue;
                    }
                    if keep {
                        if !p.is_pointer_inside_popup() && !p.privacy_curtain.is_visible() {
                            if anti_ss {
                                p.state.borrow_mut().curtain_is_shield = true;
                                p.privacy_curtain.fade_in_with_title(
                                    "Anti-Screenshot Shield Active",
                                    "Focus lost — hover or click to reveal",
                                    true,
                                );
                            } else {
                                p.state.borrow_mut().curtain_is_shield = false;
                                p.privacy_curtain.fade_in_with_title(
                                    "Pinned · Hover to Peek",
                                    "Move cursor here or click to reveal",
                                    true,
                                );
                            }
                        }
                    } else {
                        p.dismiss();
                        return glib::ControlFlow::Break;
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // Smooth 110ms fade-in to 1.0 (panel opacity only modulates the background shell!)
        let win_fade = self.window.clone();
        let start = Instant::now();
        glib::timeout_add_local(Duration::from_millis(16), move || {
            if !win_fade.is_visible() {
                return glib::ControlFlow::Break;
            }
            let t = (start.elapsed().as_secs_f64() * 1000.0 / 110.0).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            win_fade.set_opacity(eased);
            if t >= 1.0 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });

        self.sync_gif_playback();
        self.sync_anti_screenshot_guard(true);

        if !open_dump {
            self.search.grab_focus();
        }
    }

    pub fn dismiss(&self) {
        if self.stack.visible_child_name().as_deref() == Some(PAGE_SETTINGS) {
            self.settings_drawer.flush_pending_edits();
        }
        let active_dlg = self.state.borrow_mut().active_uninstall_dialog.take();
        if let Some(dlg) = active_dlg {
            dlg.hide();
            unsafe {
                dlg.destroy();
            }
        }
        self.img_lightbox.close_silent();
        {
            let mut st = self.state.borrow_mut();
            st.modal_open = false;
            st.user_resizing = false;
            st.curtain_is_shield = false;
            st.focus_watch_gen = st.focus_watch_gen.wrapping_add(1);
        }
        if self.window.is_visible() {
            self.privacy_curtain.fade_out(false);
            self.gif_tab.set_animations_active(false);
            self.dump_drawer.clear_buffers();
            self.edit_drawer.clear_buffers();
            self.img_drawer.clear_preview();
            self.window.hide();
        }
    }

    pub fn show_toast(&self, message: &str, duration_ms: u64) {
        self.hint_lbl.set_visible(false);
        self.toast_lbl.set_text(message);
        self.toast_lbl.set_visible(true);
        let gen = {
            let mut st = self.state.borrow_mut();
            st.toast_gen = st.toast_gen.wrapping_add(1);
            st.toast_gen
        };
        let p = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(duration_ms), move || {
            if p.state.borrow().toast_gen == gen {
                p.toast_lbl.set_visible(false);
                p.toast_lbl.set_text("");
                p.hint_lbl.set_visible(true);
            }
        });
    }

    fn sync_anti_screenshot_guard(&self, on_open: bool) {
        if !self.config.borrow().anti_screenshot || !self.window.is_visible() {
            let (keep, was_shield) = {
                let mut st = self.state.borrow_mut();
                st.shield_revealed_tool.clear();
                let ws = st.curtain_is_shield;
                st.curtain_is_shield = false;
                (st.keep_open, ws)
            };
            if !keep || was_shield {
                self.privacy_curtain.fade_out(false);
            }
            return;
        }
        if on_open {
            self.state.borrow_mut().shield_revealed_tool.clear();
            if let Some(tool) = X11Bridge::detect_active_screenshot_tool() {
                self.state.borrow_mut().curtain_is_shield = true;
                self.privacy_curtain.fade_in_with_title(
                    "Anti-Screenshot Shield Active",
                    &format!("Screen capture tool active ({tool}) — click to reveal"),
                    true,
                );
            } else {
                self.state.borrow_mut().curtain_is_shield = false;
                self.privacy_curtain.fade_out(false);
            }
        }
    }

    fn reveal_privacy_curtain(&self, animate: bool) {
        {
            let mut st = self.state.borrow_mut();
            st.curtain_leave_gen = st.curtain_leave_gen.wrapping_add(1);
            st.curtain_is_shield = false;
        }
        self.privacy_curtain.fade_out(animate);
        if self.config.borrow().anti_screenshot {
            if let Some(tool) = X11Bridge::detect_active_screenshot_tool() {
                self.state.borrow_mut().shield_revealed_tool = tool;
            }
        }
    }

    fn poll_anti_screenshot(&self) {
        if !self.window.is_visible() || !self.config.borrow().anti_screenshot {
            return;
        }
        if self.x11.borrow().is_printscreen_pressed() {
            if self.state.borrow().keep_open {
                self.img_lightbox.close_silent();
                self.state.borrow_mut().modal_open = false;
                self.state.borrow_mut().curtain_is_shield = true;
                self.privacy_curtain.fade_in_with_title(
                    "Anti-Screenshot Shield Active",
                    "PrintScreen detected — click to reveal",
                    true,
                );
            } else {
                self.dismiss();
            }
            return;
        }
        let tick = {
            let mut st = self.state.borrow_mut();
            st.shield_tick = st.shield_tick.wrapping_add(1);
            st.shield_tick
        };
        if tick % 3 == 0 {
            if let Some(tool) = X11Bridge::detect_active_screenshot_tool() {
                if tool != self.state.borrow().shield_revealed_tool {
                    if self.state.borrow().keep_open {
                        self.img_lightbox.close_silent();
                        self.state.borrow_mut().modal_open = false;
                        self.state.borrow_mut().curtain_is_shield = true;
                        self.privacy_curtain.fade_in_with_title(
                            "Anti-Screenshot Shield Active",
                            &format!("Screen capture tool active ({tool}) — click to reveal"),
                            true,
                        );
                    } else {
                        self.dismiss();
                    }
                }
            }
        }
    }

    // ── Clipboard List Refresh & Pagination ──

    fn sync_bar_right_margins(&self) {
        let vadj = self.cards_scroll.vadjustment();
        let has_sb = (vadj.upper() - vadj.page_size()) > 1.0;
        let pad = if has_sb { 14 } else { 4 };
        if self.queue_bar_wrap.margin_end() != pad {
            self.queue_bar_wrap.set_margin_end(pad);
        }
        if self.sel_bar_wrap.margin_end() != pad {
            self.sel_bar_wrap.set_margin_end(pad);
        }
    }

    pub fn set_queue_state(&self, remaining: usize, total: usize) {
        {
            let mut st = self.state.borrow_mut();
            st.queue_remaining = remaining;
            st.queue_total = total;
        }
        self.queue_bar_wrap.set_visible(remaining > 0);
        self.sync_bar_right_margins();
        if remaining > 0 {
            let hk = format_hotkey_label(&self.config.borrow().dump_hotkey);
            self.queue_lbl
                .set_text(&format!("Queue: {remaining} left · {hk} pops next"));
        }
        self.update_hints();
    }

    pub fn refresh_list(&self) {
        let (tab, cat) = {
            let st = self.state.borrow();
            (st.active_master_tab, st.active_category.clone())
        };
        let query = if tab == TAB_CLIPBOARD {
            self.search.text().to_string()
        } else {
            String::new()
        };
        let items = self.store.list_items(&cat, &query, None, true);

        if !self.state.borrow().selected_ids.is_empty() {
            let valid: HashSet<i64> = self
                .store
                .list_items("all", "", None, true)
                .into_iter()
                .map(|it| it.id)
                .collect();
            self.state
                .borrow_mut()
                .selected_ids
                .retain(|id| valid.contains(id));
        }
        self.update_selection_bar();

        for child in self.cards_box.children() {
            self.cards_box.remove(&child);
        }
        let target_batch = {
            let mut st = self.state.borrow_mut();
            st.card_widgets.clear();
            st.rendered_card_count = 0;
            st.visible_items = items;
            if st.visible_items.is_empty() {
                st.highlighted_idx = 0;
                0
            } else {
                st.highlighted_idx = st.highlighted_idx.min(st.visible_items.len() - 1);
                CARD_PAGE_SIZE.max(st.highlighted_idx + 1)
            }
        };

        if self.state.borrow().visible_items.is_empty() {
            let msg = if query.trim().is_empty() {
                "Clipboard is empty — copy anything to start!"
            } else {
                "No matches found"
            };
            let empty = gtk::Label::new(Some(msg));
            empty.style_context().add_class("meta-label");
            empty.set_margin_top(48);
            empty.set_line_wrap(true);
            empty.set_justify(gtk::Justification::Center);
            empty.show();
            self.cards_box.pack_start(&empty, false, false, 0);
        } else {
            self.append_card_batch(target_batch);
        }

        if self.state.borrow().active_master_tab == TAB_CLIPBOARD {
            self.update_footer();
        }
        self.sync_bar_right_margins();
    }

    fn append_card_batch(&self, count: usize) -> usize {
        let (start, end, slice, hl_idx, sel_ids, show_numbers) = {
            let st = self.state.borrow();
            let start = st.rendered_card_count;
            let end = st.visible_items.len().min(start + count);
            if start >= end {
                return 0;
            }
            let query = if st.active_master_tab == TAB_CLIPBOARD {
                self.search.text().to_string()
            } else {
                String::new()
            };
            (
                start,
                end,
                st.visible_items[start..end].to_vec(),
                st.highlighted_idx,
                st.selected_ids.clone(),
                query.trim().is_empty(),
            )
        };

        let sel_mode = !sel_ids.is_empty();
        let cbs = self.build_card_callbacks();

        let mut added = Vec::with_capacity(end - start);
        for (offset, item) in slice.into_iter().enumerate() {
            let idx = start + offset;
            let quick_num = if show_numbers && idx < 9 {
                Some(idx + 1)
            } else {
                None
            };
            let blob = self.store.resolve_blob_path(&item);
            let card = ClipboardCard::new(
                &item,
                blob.as_deref(),
                quick_num,
                idx == hl_idx,
                sel_ids.contains(&item.id),
                sel_mode,
                cbs.clone(),
            );
            self.cards_box.pack_start(&card.widget, false, false, 0);
            added.push((item.id, card));
        }

        {
            let mut st = self.state.borrow_mut();
            for (id, card) in added {
                st.card_widgets.insert(id, card);
            }
            st.rendered_card_count = end;
        }
        end - start
    }

    fn build_card_callbacks(&self) -> CardCallbacks {
        let p1 = self.clone();
        let p2 = self.clone();
        let p3 = self.clone();
        let p4 = self.clone();
        let p5 = self.clone();
        let p6 = self.clone();
        let p7 = self.clone();
        let p8 = self.clone();
        let p9 = self.clone();
        let p10 = self.clone();
        let p11 = self.clone();
        CardCallbacks {
            on_paste: Rc::new(move |id| p1.on_card_paste(id)),
            on_copy: Rc::new(move |id| p2.on_card_copy(id)),
            on_pin: Rc::new(move |id| p3.on_card_pin(id)),
            on_edit: Rc::new(move |id| p4.on_card_edit(id)),
            on_label: Rc::new(move |id| p5.on_card_label(id)),
            on_transform_paste: Rc::new(move |id, m| p6.on_card_transform_paste(id, &m)),
            on_preview: Rc::new(move |id| p7.on_card_preview(id)),
            on_delete: Rc::new(move |id| p8.on_card_delete(id)),
            on_select_toggled: Rc::new(move |id| p9.on_card_select_toggled(id)),
            on_hover_entered: Rc::new(move |id| p10.on_card_hovered(id)),
            on_context_menu_open: Rc::new(move |open| {
                p11.state.borrow_mut().context_menu_open = open;
            }),
        }
    }

    fn update_footer(&self) {
        let (total, unpinned, pinned) = self.store.counts();
        let cfg = self.config.borrow();
        let limit_str = if cfg.max_history == 0 {
            "∞".to_string()
        } else {
            cfg.max_history.to_string()
        };
        let pin_lim = if cfg.max_pinned == 0 {
            "∞".to_string()
        } else {
            cfg.max_pinned.to_string()
        };
        let mut txt = if cfg.protect_pinned {
            if pinned > 0 {
                format!("{unpinned} / {limit_str} · {pinned}/{pin_lim} pinned")
            } else {
                format!("{unpinned} / {limit_str}")
            }
        } else {
            format!("{total} / {limit_str} items")
        };
        if self.state.borrow().paused {
            txt = format!("Paused · {txt}");
        }
        self.footer_lbl.set_text(&txt);
    }

    fn sync_filter_pills(&self) {
        let cur = self.state.borrow().active_category.clone();
        for (k, btn) in self.filter_btns.iter() {
            let sc = btn.style_context();
            if *k == cur {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
    }

    fn set_category(&self, cat: &str) {
        {
            let mut st = self.state.borrow_mut();
            st.active_category = cat.to_string();
            st.highlighted_idx = 0;
        }
        self.sync_filter_pills();
        self.refresh_list();
    }

    fn on_search_changed(&self, text: &str) {
        let tab = self.state.borrow().active_master_tab;
        match tab {
            TAB_CLIPBOARD => {
                self.state.borrow_mut().highlighted_idx = 0;
                let gen = {
                    let mut st = self.state.borrow_mut();
                    st.search_debounce_gen = st.search_debounce_gen.wrapping_add(1);
                    st.search_debounce_gen
                };
                if text.trim().is_empty() {
                    self.refresh_list();
                } else {
                    let p = self.clone();
                    glib::timeout_add_local_once(Duration::from_millis(40), move || {
                        if p.state.borrow().search_debounce_gen == gen {
                            p.refresh_list();
                        }
                    });
                }
            }
            TAB_EMOJI => self.emoji_tab.set_query(text),
            TAB_GIF => self.gif_tab.set_query(text),
            TAB_KAOMOJI => self.kaomoji_tab.set_query(text),
            TAB_SYMBOLS => self.symbols_tab.set_query(text),
            _ => {}
        }
    }

    fn on_insert_expression(&self, text: String) {
        if !self.state.borrow().keep_open {
            self.dismiss();
        }
        (self.callbacks.on_paste_expression)(text);
    }

    fn on_insert_gif_image(&self, path: PathBuf) {
        if !self.state.borrow().keep_open {
            self.dismiss();
        }
        (self.callbacks.on_paste_gif_image)(path);
    }

    // ── Highlight & Multi-Select ──

    fn set_highlight_index(&self, new_idx: usize, scroll_to: bool) {
        let (len, old_id) = {
            let st = self.state.borrow();
            if st.visible_items.is_empty() {
                return;
            }
            let clamped = new_idx.min(st.visible_items.len() - 1);
            if clamped == st.highlighted_idx {
                return;
            }
            (st.visible_items.len(), st.visible_items[st.highlighted_idx].id)
        };
        let clamped = new_idx.min(len - 1);
        let old_card_opt = self.state.borrow().card_widgets.get(&old_id).cloned();
        if let Some(old_card) = old_card_opt {
            old_card.set_highlighted(false);
        }
        let need_more = {
            let mut st = self.state.borrow_mut();
            st.highlighted_idx = clamped;
            if clamped >= st.rendered_card_count {
                Some(CARD_PAGE_SIZE.max(clamped - st.rendered_card_count + 5))
            } else {
                None
            }
        };
        if let Some(n) = need_more {
            self.append_card_batch(n);
        }
        let cur_card = {
            let st = self.state.borrow();
            let id = st.visible_items[clamped].id;
            st.card_widgets.get(&id).cloned()
        };
        if let Some(card) = cur_card {
            card.set_highlighted(true);
            if scroll_to {
                let vadj = self.cards_scroll.vadjustment();
                if let Some(vp) = self.cards_scroll.child() {
                    if let Some((_, y)) = card.widget.translate_coordinates(&vp, 0, 0) {
                        let ch = card.widget.allocated_height() as f64;
                        let top = y as f64;
                        let bot = top + ch;
                        let val = vadj.value();
                        let page = vadj.page_size();
                        if top < val + 20.0 {
                            vadj.set_value((top - 20.0).max(0.0));
                        } else if bot > val + page - 20.0 {
                            vadj.set_value((bot - page + 20.0).max(0.0));
                        }
                    }
                }
            }
        }
    }

    fn current_highlighted_item(&self) -> Option<ClipboardItem> {
        let st = self.state.borrow();
        st.visible_items.get(st.highlighted_idx).cloned()
    }

    fn on_card_hovered(&self, item_id: i64) {
        let idx = self
            .state
            .borrow()
            .visible_items
            .iter()
            .position(|it| it.id == item_id);
        if let Some(i) = idx {
            self.set_highlight_index(i, false);
        }
    }

    fn on_card_select_toggled(&self, item_id: i64) {
        let (sel_ids, cards) = {
            let mut st = self.state.borrow_mut();
            if !st.selected_ids.remove(&item_id) {
                st.selected_ids.insert(item_id);
            }
            (st.selected_ids.clone(), st.card_widgets.clone())
        };
        self.update_selection_bar();
        let sel_mode = !sel_ids.is_empty();
        for (cid, card) in cards {
            card.set_multi_selected(sel_ids.contains(&cid), sel_mode);
        }
    }

    fn update_selection_bar(&self) {
        let cnt = self.state.borrow().selected_ids.len();
        self.sel_bar_wrap.set_visible(cnt > 0);
        self.sync_bar_right_margins();
        self.sel_lbl.set_text(&format!("{cnt} selected"));
    }

    fn clear_selection(&self) {
        let cards = {
            let mut st = self.state.borrow_mut();
            st.selected_ids.clear();
            st.card_widgets.clone()
        };
        self.update_selection_bar();
        for card in cards.values() {
            card.set_multi_selected(false, false);
        }
    }

    fn queue_selected(&self) {
        let ids: Vec<i64> = self.state.borrow().selected_ids.iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        let items = self.store.get_items_by_ids(&ids);
        let mut text_items: Vec<&ClipboardItem> = items
            .iter()
            .filter(|it| it.item_type != "image" && it.text_content.is_some())
            .collect();
        if self.config.borrow().dump_order == "oldest_first" {
            text_items.sort_by(|a, b| {
                a.updated_at
                    .partial_cmp(&b.updated_at)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.id.cmp(&b.id))
            });
        } else {
            text_items.sort_by(|a, b| {
                b.updated_at
                    .partial_cmp(&a.updated_at)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.id.cmp(&a.id))
            });
        }
        let texts: Vec<String> = text_items
            .into_iter()
            .filter_map(|it| it.text_content.clone())
            .filter(|s| !s.is_empty())
            .collect();
        if texts.is_empty() {
            self.show_toast("No text items selected to queue", 2200);
            return;
        }
        self.on_queue_items(texts);
    }

    fn pin_selected(&self) {
        let ids: Vec<i64> = self.state.borrow().selected_ids.iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        let max_p = self.config.borrow().max_pinned;
        let (changed, skipped) = self.store.set_pinned(&ids, true, max_p);
        self.state.borrow_mut().selected_ids.clear();
        self.refresh_list();
        if skipped > 0 {
            self.show_toast(
                &format!("Pinned {changed} ({skipped} skipped — {max_p} pin limit)"),
                2400,
            );
        } else {
            self.show_toast(&format!("Pinned {changed} item(s)"), 2200);
        }
    }

    fn delete_selected(&self) {
        let ids: Vec<i64> = self.state.borrow().selected_ids.iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        let cnt = self.store.delete_items(&ids);
        self.state.borrow_mut().selected_ids.clear();
        self.refresh_list();
        self.show_toast(&format!("Deleted {cnt} item(s)"), 2200);
    }

    // ── Card Actions ──

    fn on_card_paste(&self, item_id: i64) {
        self.show_main_page();
        if !self.state.borrow().keep_open {
            self.dismiss();
        }
        (self.callbacks.on_paste_item)(item_id);
    }

    fn on_card_copy(&self, item_id: i64) {
        (self.callbacks.on_copy_item)(item_id);
        self.show_toast("Copied to clipboard", 2000);
    }

    fn on_card_pin(&self, item_id: i64) {
        let max_p = self.config.borrow().max_pinned;
        let (updated, hit_limit) = self.store.try_toggle_pin(item_id, max_p);
        if hit_limit {
            self.show_toast(
                &format!("Pin limit reached ({max_p} max — raise in Settings)"),
                2800,
            );
            return;
        }
        if let Some(it) = updated {
            self.store.enforce_limits(&self.config.borrow());
            self.refresh_list();
            self.show_toast(if it.pinned { "Pinned" } else { "Unpinned" }, 2000);
        }
    }

    fn on_card_delete(&self, item_id: i64) {
        self.store.delete_item(item_id);
        self.state.borrow_mut().selected_ids.remove(&item_id);
        self.refresh_list();
        self.show_toast("Removed", 1800);
    }

    fn on_card_edit(&self, item_id: i64) {
        let Some(item) = self.store.get_item(item_id) else {
            return;
        };
        self.state.borrow_mut().active_master_tab = TAB_CLIPBOARD;
        self.dump_btn.set_drawer_active(false);
        self.settings_btn.set_drawer_active(false);
        self.edit_drawer.load_item(&item);
        self.stack.set_visible_child_name(PAGE_EDIT);
        self.sync_master_tabs();
        self.update_footer();
        self.update_hints();
    }

    fn on_card_label(&self, item_id: i64) {
        let Some(item) = self.store.get_item(item_id) else {
            return;
        };
        self.state.borrow_mut().modal_open = true;
        let dialog = gtk::Dialog::with_buttons(
            Some("Set Alias / Label"),
            Some(&self.window),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Save", gtk::ResponseType::Ok),
            ],
        );
        dialog.set_default_response(gtk::ResponseType::Ok);
        let area = dialog.content_area();
        area.set_spacing(8);
        area.set_margin_start(14);
        area.set_margin_end(14);
        area.set_margin_top(12);
        area.set_margin_bottom(10);
        let lbl = gtk::Label::new(Some("Short searchable label (leave blank to clear):"));
        lbl.set_xalign(0.0);
        let entry = gtk::Entry::new();
        entry.style_context().add_class("drawer-input");
        entry.set_text(&item.label);
        entry.set_activates_default(true);
        area.pack_start(&lbl, false, false, 0);
        area.pack_start(&entry, false, false, 0);
        dialog.show_all();

        let resp = dialog.run();
        let text = entry.text().to_string();
        dialog.close();
        self.finish_modal_and_refocus();

        if resp != gtk::ResponseType::Ok {
            return;
        }
        let updated = self.store.set_label(item_id, &text);
        self.refresh_list();
        if let Some(it) = updated {
            if !it.label.is_empty() {
                self.show_toast(&format!("Labeled: {}", it.label), 2200);
            } else {
                self.show_toast("Label cleared", 2000);
            }
        }
    }

    fn on_card_transform_paste(&self, item_id: i64, mode: &str) {
        let Some(item) = self.store.get_item(item_id) else {
            return;
        };
        let Some(txt) = item.text_content else {
            return;
        };
        let (transformed, msg) = transform_text(&txt, mode);
        let Some(out) = transformed else {
            self.show_toast(&msg, 2800);
            return;
        };
        self.show_main_page();
        if !self.state.borrow().keep_open {
            self.dismiss();
        }
        (self.callbacks.on_paste_text)(out, 1);
    }

    fn on_card_preview(&self, item_id: i64) {
        let Some(item) = self.store.get_item(item_id) else {
            return;
        };
        self.state.borrow_mut().active_master_tab = TAB_CLIPBOARD;
        self.dump_btn.set_drawer_active(false);
        self.settings_btn.set_drawer_active(false);
        let blob = self.store.resolve_blob_path(&item);
        self.img_drawer.load_item(&item, blob.as_deref());
        self.stack.set_visible_child_name(PAGE_IMG_PREVIEW);
        self.sync_master_tabs();
        self.update_footer();
        self.update_hints();
    }

    fn current_monitor_workarea(&self) -> (i32, i32, i32, i32) {
        let (wx, wy) = self.window.position();
        let (ww, wh) = self.window.size();
        let cx = wx + ww / 2;
        let cy = wy + wh / 2;
        gdk::Display::default()
            .and_then(|d| {
                self.window
                    .window()
                    .and_then(|gw| d.monitor_at_window(&gw))
                    .or_else(|| d.monitor_at_point(cx, cy))
                    .or_else(|| d.primary_monitor())
            })
            .map(|m| {
                let wa = m.workarea();
                (wa.x(), wa.y(), wa.width(), wa.height())
            })
            .unwrap_or((0, 0, 1920, 1080))
    }

    fn on_expand_image_lightbox(&self, item_id: i64) {
        let Some(item) = self.store.get_item(item_id) else {
            return;
        };
        let blob = self.store.resolve_blob_path(&item);
        let mon_rect = self.current_monitor_workarea();
        self.state.borrow_mut().modal_open = true;
        if !self
            .img_lightbox
            .open(&item, blob.as_deref(), mon_rect, true)
        {
            self.state.borrow_mut().modal_open = false;
            self.show_toast("Image file missing", 2200);
            return;
        }
        self.activate_window_native(&self.img_lightbox.window);
        let p = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(28), move || {
            if p.img_lightbox.is_visible() && !p.img_lightbox.window.is_active() {
                p.activate_window_native(&p.img_lightbox.window);
            }
        });
    }

    fn on_edit_saved(&self, item_id: i64, new_text: String, paste_after: bool) {
        if new_text.trim().is_empty() {
            self.show_toast("Snippet cannot be empty", 2200);
            return;
        }
        let max_mb = self.config.borrow().max_item_size_mb;
        let max_b = (max_mb * 1024.0 * 1024.0) as usize;
        if self.store.update_text(item_id, &new_text, max_b).is_none() {
            self.show_toast(&format!("Too large (max {max_mb} MB)"), 2400);
            return;
        }
        self.show_main_page();
        self.refresh_list();
        if paste_after {
            self.on_card_paste(item_id);
        } else {
            self.show_toast("Snippet saved", 2000);
        }
    }

    // ── Drawers & Header Controls ──

    pub fn show_main_page(&self) {
        let prev = self.stack.visible_child_name().map(|s| s.to_string());
        if prev.as_deref() == Some(PAGE_SETTINGS) {
            self.settings_drawer.flush_pending_edits();
        }
        self.stack.set_visible_child_name(PAGE_MAIN);
        if let Some(p) = prev {
            match p.as_str() {
                PAGE_DUMP => self.dump_drawer.clear_buffers(),
                PAGE_EDIT => self.edit_drawer.clear_buffers(),
                PAGE_IMG_PREVIEW => {
                    self.img_lightbox.close_silent();
                    self.state.borrow_mut().modal_open = false;
                    self.img_drawer.clear_preview();
                }
                _ => {}
            }
        }
        self.dump_btn.set_drawer_active(false);
        self.settings_btn.set_drawer_active(false);
        self.sync_master_tabs();
        self.update_hints();
        let tab = self.state.borrow().active_master_tab;
        if tab == TAB_CLIPBOARD {
            self.update_footer();
        } else {
            let lbl = match tab {
                TAB_EMOJI => "Emoji",
                TAB_GIF => "GIFs",
                TAB_KAOMOJI => "Kaomoji & ASCII",
                TAB_SYMBOLS => "Symbols",
                _ => "",
            };
            self.footer_lbl.set_text(lbl);
        }
        self.sync_gif_playback();
        self.search.grab_focus();
    }

    pub fn open_dump_drawer(&self, force_scope: Option<&str>) {
        let cur = self.stack.visible_child_name().map(|s| s.to_string());
        if cur.as_deref() == Some(PAGE_DUMP) && force_scope.is_none() {
            self.show_main_page();
            return;
        }
        let sel_cnt = self.state.borrow().selected_ids.len();
        self.dump_drawer.refresh(sel_cnt, force_scope);
        self.stack.set_visible_child_name(PAGE_DUMP);
        self.sync_master_tabs();
        self.dump_btn.set_drawer_active(true);
        self.settings_btn.set_drawer_active(false);
        self.update_footer();
        self.update_hints();
        self.sync_gif_playback();
    }

    pub fn open_settings_drawer(&self) {
        let cur = self.stack.visible_child_name().map(|s| s.to_string());
        if cur.as_deref() == Some(PAGE_SETTINGS) {
            self.show_main_page();
            return;
        }
        let (_, unpinned, pinned) = self.store.counts();
        self.settings_drawer
            .refresh(unpinned, pinned, self.store.image_cache_bytes());
        self.stack.set_visible_child_name(PAGE_SETTINGS);
        self.sync_master_tabs();
        self.settings_btn.set_drawer_active(true);
        self.dump_btn.set_drawer_active(false);
        self.update_footer();
        self.update_hints();
        self.sync_gif_playback();
    }

    pub fn toggle_pause(&self) {
        let next = {
            let mut st = self.state.borrow_mut();
            st.paused = !st.paused;
            st.paused
        };
        let ico = svg_gtk_image(
            if next { "play" } else { "pause" },
            if next { PIN_GOLD } else { "#F0F0F4" },
            20,
        );
        self.pause_btn.set_image(Some(&ico));
        let sc = self.pause_btn.style_context();
        if next {
            sc.add_class("paused");
        } else {
            sc.remove_class("paused");
        }
        (self.callbacks.on_pause_toggled)(next);
        if self.state.borrow().active_master_tab == TAB_CLIPBOARD {
            self.update_footer();
        }
        self.show_toast(if next { "Capture paused" } else { "Capture resumed" }, 2200);
    }

    pub fn toggle_keep_open(&self) {
        let next = {
            let mut st = self.state.borrow_mut();
            st.keep_open = !st.keep_open;
            st.keep_open
        };
        let ico = svg_gtk_image("keep_top", if next { "#8AD8FF" } else { "#F0F0F4" }, 21);
        self.keep_btn.set_image(Some(&ico));
        let sc = self.keep_btn.style_context();
        if next {
            sc.add_class("keep-active");
        } else {
            sc.remove_class("keep-active");
            {
                let mut st = self.state.borrow_mut();
                st.curtain_leave_gen = st.curtain_leave_gen.wrapping_add(1);
            }
            if self.privacy_curtain.is_visible() {
                let blocked = self.config.borrow().anti_screenshot
                    && X11Bridge::detect_active_screenshot_tool().is_some();
                if !blocked {
                    self.privacy_curtain.fade_out(true);
                }
            }
        }
        self.show_toast(
            if next {
                "Pinned on top · Hover to peek"
            } else {
                "Auto-dismiss enabled"
            },
            2200,
        );
    }

    // ── Dump Logic ──

    fn resolve_dump_scope(&self, scope: &str) -> Vec<ClipboardItem> {
        match scope {
            "selected" => {
                let ids: Vec<i64> = self.state.borrow().selected_ids.iter().copied().collect();
                self.store.get_items_by_ids(&ids)
            }
            "pinned" => self.store.list_items("pinned", "", None, false),
            "filtered" => {
                let st = self.state.borrow();
                let q = if st.active_master_tab == TAB_CLIPBOARD {
                    self.search.text().to_string()
                } else {
                    String::new()
                };
                self.store.list_items(&st.active_category, &q, None, false)
            }
            _ => self.store.list_items("all", "", None, false),
        }
    }

    fn quick_dump_now(&self) {
        let scope = if !self.state.borrow().selected_ids.is_empty() {
            "selected".to_string()
        } else {
            self.config.borrow().dump_scope.clone()
        };
        let items = self.resolve_dump_scope(&scope);
        let (sep, ord) = {
            let c = self.config.borrow();
            (c.dump_separator.clone(), c.dump_order.clone())
        };
        let (joined, cnt) = format_dump_text(&items, &sep, &ord);
        if cnt == 0 {
            self.show_toast("Nothing to dump", 2000);
            return;
        }
        self.on_dump_paste_all(joined, cnt);
    }

    fn on_dump_paste_all(&self, text: String, count: usize) {
        self.show_main_page();
        if !self.state.borrow().keep_open {
            self.dismiss();
        }
        (self.callbacks.on_paste_text)(text, count);
    }

    fn on_dump_copy_all(&self, text: String, count: usize) {
        (self.callbacks.on_copy_text)(text, count);
        self.show_toast(&format!("Copied {count} items combined"), 2200);
    }

    fn on_queue_items(&self, texts: Vec<String>) {
        self.show_main_page();
        self.clear_selection();
        (self.callbacks.on_queue_items)(texts);
        if !self.state.borrow().keep_open {
            self.dismiss();
        }
    }

    fn on_dump_export(&self, scope: &str, sep: &str, order: &str) {
        let items = self.resolve_dump_scope(scope);
        if items.is_empty() {
            self.show_toast("Nothing to export", 2000);
            return;
        }
        self.state.borrow_mut().modal_open = true;
        let dialog = gtk::FileChooserDialog::with_buttons(
            Some("Export Clipboard History"),
            Some(&self.window),
            gtk::FileChooserAction::Save,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Export", gtk::ResponseType::Accept),
            ],
        );
        dialog.set_do_overwrite_confirmation(true);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        dialog.set_current_name(&format!("clipfloat_dump_{ts}.txt"));
        for (name, pat) in [
            ("Plain Text (*.txt)", "*.txt"),
            ("Markdown (*.md)", "*.md"),
            ("JSON (*.json)", "*.json"),
        ] {
            let f = gtk::FileFilter::new();
            f.set_name(Some(name));
            f.add_pattern(pat);
            dialog.add_filter(f);
        }
        let resp = dialog.run();
        let chosen = dialog.filename();
        dialog.close();
        self.finish_modal_and_refocus();

        if resp == gtk::ResponseType::Accept {
            if let Some(path) = chosen {
                if let Ok((tc, ic)) = self.store.export_items(&items, &path, sep, order) {
                    let msg = if ic > 0 {
                        format!("Exported {tc} text + {ic} img")
                    } else {
                        format!("Exported {tc} text")
                    };
                    self.show_toast(&msg, 3000);
                }
            }
        }
    }

    fn on_save_single_image(&self, item_id: i64) {
        let Some(item) = self.store.get_item(item_id) else {
            return;
        };
        let Some(src) = self.store.resolve_blob_path(&item) else {
            self.show_toast("Image file missing", 2200);
            return;
        };
        if !src.is_file() {
            self.show_toast("Image file missing", 2200);
            return;
        }
        self.state.borrow_mut().modal_open = true;
        let dialog = gtk::FileChooserDialog::with_buttons(
            Some("Save Clipboard Image"),
            Some(&self.window),
            gtk::FileChooserAction::Save,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Save", gtk::ResponseType::Accept),
            ],
        );
        dialog.set_do_overwrite_confirmation(true);
        dialog.set_current_name(&format!("clipfloat_image_{}.png", item.id));
        let resp = dialog.run();
        let dest = dialog.filename();
        dialog.close();
        self.finish_modal_and_refocus();

        if resp == gtk::ResponseType::Accept {
            if let Some(d) = dest {
                if fs::copy(&src, &d).is_ok() {
                    self.show_toast("Image saved", 2200);
                }
            }
        }
    }

    // ── Settings Callbacks ──

    fn on_settings_updated(&self) {
        {
            let cfg = self.config.borrow();
            self.store.enforce_limits(&cfg);
            self.media.set_gif_cache_limit_mb(cfg.max_gif_cache_mb);
        }
        self.refresh_list();
        self.update_hints();
        self.sync_anti_screenshot_guard(false);
        (self.callbacks.on_privacy_settings_changed)();
        let (_, unpinned, pinned) = self.store.counts();
        self.settings_drawer
            .update_usage_only(unpinned, pinned, self.store.image_cache_bytes());
        let (lim, plim) = {
            let c = self.config.borrow();
            (
                if c.max_history == 0 {
                    "∞".to_string()
                } else {
                    c.max_history.to_string()
                },
                if c.max_pinned == 0 {
                    "∞".to_string()
                } else {
                    c.max_pinned.to_string()
                },
            )
        };
        self.show_toast(&format!("Saved (history: {lim} · pins: {plim})"), 2200);
    }

    fn on_clear_unpinned(&self) {
        let removed = self.store.clear_unpinned();
        (self.callbacks.on_history_cleared)();
        self.refresh_list();
        let (_, unpinned, pinned) = self.store.counts();
        self.settings_drawer
            .refresh(unpinned, pinned, self.store.image_cache_bytes());
        self.show_toast(&format!("Cleared {removed} unpinned"), 2200);
    }

    fn on_clear_all(&self) {
        let removed = self.store.clear_all();
        self.state.borrow_mut().selected_ids.clear();
        (self.callbacks.on_history_cleared)();
        self.refresh_list();
        let (_, unpinned, pinned) = self.store.counts();
        self.settings_drawer
            .refresh(unpinned, pinned, self.store.image_cache_bytes());
        self.show_toast(&format!("Cleared all ({removed})"), 2200);
    }

    // ── Keyboard Handling ──

    fn handle_keypress(&self, ev: &gdk::EventKey) -> bool {
        let kv = ev.keyval();
        let state = ev.state();
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
        let cur_page = self
            .stack
            .visible_child_name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| PAGE_MAIN.to_string());

        if kv == gdk::keys::constants::Escape {
            if cur_page != PAGE_MAIN {
                self.show_main_page();
            } else if !self.search.text().is_empty() {
                self.search.set_text("");
            } else if !self.state.borrow().selected_ids.is_empty() {
                self.clear_selection();
            } else {
                self.dismiss();
            }
            return true;
        }

        // Ctrl+1..5 switches master tabs
        if ctrl {
            let tab_opt = match kv {
                gdk::keys::constants::_1 => Some(TAB_CLIPBOARD),
                gdk::keys::constants::_2 => Some(TAB_EMOJI),
                gdk::keys::constants::_3 => Some(TAB_GIF),
                gdk::keys::constants::_4 => Some(TAB_KAOMOJI),
                gdk::keys::constants::_5 => Some(TAB_SYMBOLS),
                _ => None,
            };
            if let Some(t) = tab_opt {
                self.switch_master_tab(t);
                return true;
            }
            if kv == gdk::keys::constants::comma {
                self.open_settings_drawer();
                return true;
            }
        }

        if cur_page == PAGE_DUMP {
            if ctrl
                && (kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter)
            {
                self.dump_drawer.trigger_paste_all();
                return true;
            }
            return false;
        }
        if cur_page == PAGE_EDIT {
            if ctrl
                && (kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter)
            {
                self.edit_drawer.trigger_save_and_paste();
                return true;
            }
            return false;
        }
        if cur_page == PAGE_IMG_PREVIEW {
            if kv == gdk::keys::constants::space
                || kv == gdk::keys::constants::f
                || kv == gdk::keys::constants::F
            {
                self.img_drawer.trigger_expand();
                return true;
            }
            return false;
        }
        if cur_page != PAGE_MAIN {
            return false;
        }

        if ctrl && shift && (kv == gdk::keys::constants::d || kv == gdk::keys::constants::D) {
            self.quick_dump_now();
            return true;
        }
        if ctrl && (kv == gdk::keys::constants::d || kv == gdk::keys::constants::D) {
            self.open_dump_drawer(None);
            return true;
        }

        let active_tab = self.state.borrow().active_master_tab;
        if active_tab != TAB_CLIPBOARD {
            if active_tab == TAB_GIF && self.gif_tab.has_input_focus() {
                return false;
            }
            let empty_search = self.search.text().is_empty();
            if kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter {
                return match active_tab {
                    TAB_EMOJI => self.emoji_tab.activate_current(),
                    TAB_GIF => self.gif_tab.activate_current(),
                    TAB_KAOMOJI => self.kaomoji_tab.activate_current(),
                    TAB_SYMBOLS => self.symbols_tab.activate_current(),
                    _ => false,
                };
            }
            let delta = match kv {
                gdk::keys::constants::Down => Some((0, 1)),
                gdk::keys::constants::Up => Some((0, -1)),
                gdk::keys::constants::Right if empty_search => Some((1, 0)),
                gdk::keys::constants::Left if empty_search => Some((-1, 0)),
                _ => None,
            };
            if let Some((dc, dr)) = delta {
                return match active_tab {
                    TAB_EMOJI => self.emoji_tab.move_selection(dc, dr),
                    TAB_GIF => self.gif_tab.move_selection(dc, dr),
                    TAB_KAOMOJI => self.kaomoji_tab.move_selection(dc, dr),
                    TAB_SYMBOLS => self.symbols_tab.move_selection(dc, dr),
                    _ => false,
                };
            }
            return false;
        }

        if ctrl && (kv == gdk::keys::constants::p || kv == gdk::keys::constants::P) {
            if let Some(cur) = self.current_highlighted_item() {
                self.on_card_pin(cur.id);
            }
            return true;
        }
        if kv == gdk::keys::constants::Down {
            let idx = self.state.borrow().highlighted_idx + 1;
            self.set_highlight_index(idx, true);
            return true;
        }
        if kv == gdk::keys::constants::Up {
            let idx = self.state.borrow().highlighted_idx.saturating_sub(1);
            self.set_highlight_index(idx, true);
            return true;
        }
        if kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter {
            if let Some(cur) = self.current_highlighted_item() {
                if shift {
                    self.on_card_copy(cur.id);
                } else {
                    self.on_card_paste(cur.id);
                }
            }
            return true;
        }
        if kv == gdk::keys::constants::Delete
            && (!self.search.has_focus() || self.search.text().is_empty())
        {
            if let Some(cur) = self.current_highlighted_item() {
                self.on_card_delete(cur.id);
            }
            return true;
        }
        if kv == gdk::keys::constants::space && (ctrl || !self.search.has_focus()) {
            if let Some(cur) = self.current_highlighted_item() {
                self.on_card_select_toggled(cur.id);
            }
            return true;
        }
        if !ctrl && !shift && !state.contains(gdk::ModifierType::MOD1_MASK) && self.search.text().is_empty()
        {
            let digit_idx = match kv {
                gdk::keys::constants::_1 => Some(0),
                gdk::keys::constants::_2 => Some(1),
                gdk::keys::constants::_3 => Some(2),
                gdk::keys::constants::_4 => Some(3),
                gdk::keys::constants::_5 => Some(4),
                gdk::keys::constants::_6 => Some(5),
                gdk::keys::constants::_7 => Some(6),
                gdk::keys::constants::_8 => Some(7),
                gdk::keys::constants::_9 => Some(8),
                _ => None,
            };
            if let Some(idx) = digit_idx {
                let maybe_id = self
                    .state
                    .borrow()
                    .visible_items
                    .get(idx)
                    .map(|it| it.id);
                if let Some(id) = maybe_id {
                    self.on_card_paste(id);
                }
                return true;
            }
        }
        false
    }

    pub fn show_privacy_curtain_for_preview(&self) {
        self.privacy_curtain.fade_in_with_title(
            "Pinned · Hover to Peek",
            "Move cursor here or click to reveal",
            false,
        );
    }

    pub fn open_edit_for_preview(&self, item_id: i64) {
        self.on_card_edit(item_id);
    }

    pub fn open_image_preview_for_preview(&self, item_id: i64) {
        self.on_card_preview(item_id);
    }

    pub fn open_image_lightbox_for_preview(
        &self,
        item_id: i64,
        mon_rect: Option<(i32, i32, i32, i32)>,
    ) -> bool {
        let Some(item) = self.store.get_item(item_id) else {
            return false;
        };
        let blob = self.store.resolve_blob_path(&item);
        let rect = mon_rect.unwrap_or_else(|| self.current_monitor_workarea());
        self.state.borrow_mut().modal_open = true;
        let ok = self
            .img_lightbox
            .open(&item, blob.as_deref(), rect, false);
        if !ok {
            self.state.borrow_mut().modal_open = false;
        }
        ok
    }

    pub fn trigger_image_preview_expand(&self) {
        self.img_drawer.trigger_expand();
    }
}
