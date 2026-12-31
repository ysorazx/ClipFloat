//! Rich interactive clipboard card widgets for ClipFloat Graphite (Liquid Glass Dark).

use gdk::prelude::*;
use gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::classifier::{
    format_relative_time, format_size, git_ssh_to_https_url, parse_color_hex,
};
use crate::icons::{render_svg_surface, svg_gtk_image};
use crate::storage::ClipboardItem;
use crate::styles::{cairo_rounded_rect, connect_draw_after, PIN_GOLD};

pub fn format_commas(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

/// Set a named cursor strictly on a widget's OWN `GdkWindow` (never mutating the top-level window!).
pub fn set_named_cursor(w: &impl WidgetExt, cursor_name: &'static str) {
    if w.has_window() {
        w.connect_realize(move |widget| {
            if let Some(win) = widget.window() {
                if win.window_type() != gdk::WindowType::Toplevel {
                    let disp = win.display();
                    win.set_cursor(gdk::Cursor::from_name(&disp, cursor_name).as_ref());
                }
            }
        });
    } else {
        w.add_events(gdk::EventMask::ENTER_NOTIFY_MASK);
        w.connect_enter_notify_event(move |_, ev| {
            if let Some(win) = ev.window() {
                if win.window_type() != gdk::WindowType::Toplevel {
                    let disp = win.display();
                    win.set_cursor(gdk::Cursor::from_name(&disp, cursor_name).as_ref());
                }
            }
            glib::Propagation::Proceed
        });
    }
}

pub fn set_pointer_cursor(w: &impl WidgetExt) {
    set_named_cursor(w, "pointer");
}

pub fn open_url_external(raw_url: &str) {
    let target = git_ssh_to_https_url(raw_url.trim());
    if target.is_empty() {
        return;
    }
    let _ = Command::new("xdg-open")
        .arg(&target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

// ── Bounded 64-entry LRU thumbnail cache (<4 MB RAM) ────────────────────

#[derive(Hash, PartialEq, Eq, Clone)]
struct ThumbKey {
    path: String,
    mtime_ns: i64,
    size: u64,
    w: i32,
    h: i32,
}

struct BoundedThumbCache {
    max: usize,
    map: HashMap<ThumbKey, Pixbuf>,
    order: VecDeque<ThumbKey>,
}

impl BoundedThumbCache {
    fn new(max: usize) -> Self {
        Self {
            max,
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, path: &Path, width: i32, height: i32) -> Option<Pixbuf> {
        let md = fs::metadata(path).ok()?;
        let mtime_ns = md.mtime() * 1_000_000_000 + md.mtime_nsec();
        let key = ThumbKey {
            path: path.to_string_lossy().to_string(),
            mtime_ns,
            size: md.len(),
            w: width,
            h: height,
        };
        if let Some(pb) = self.map.get(&key) {
            return Some(pb.clone());
        }
        let src = Pixbuf::from_file(path).ok()?;
        let sw = src.width() as f64;
        let sh = src.height() as f64;
        if sw <= 0.0 || sh <= 0.0 {
            return None;
        }
        let tw = (width * 2) as f64;
        let th = (height * 2) as f64;
        let scale = (tw / sw).max(th / sh);
        let nw = (sw * scale).round().max(2.0) as i32;
        let nh = (sh * scale).round().max(2.0) as i32;
        let scaled = src.scale_simple(nw, nh, gdk_pixbuf::InterpType::Bilinear)?;

        self.map.insert(key.clone(), scaled.clone());
        self.order.push_back(key);
        while self.order.len() > self.max {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        Some(scaled)
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

thread_local! {
    static THUMB_CACHE: RefCell<BoundedThumbCache> = RefCell::new(BoundedThumbCache::new(64));
}

pub fn clear_thumb_cache() {
    THUMB_CACHE.with(|c| c.borrow_mut().clear());
}

fn parse_hex_rgb(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim().trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255) as f64 / 255.0;
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255) as f64 / 255.0;
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255) as f64 / 255.0;
        return (r, g, b);
    }
    (1.0, 1.0, 1.0)
}

/// Crisp circular 28x28 color swatch with subtle white glass rim.
fn build_color_swatch(hex_color: &str) -> gtk::DrawingArea {
    let (r, g, b) = parse_hex_rgb(hex_color);
    let da = gtk::DrawingArea::new();
    da.set_size_request(28, 28);
    da.set_valign(gtk::Align::Center);
    da.connect_draw(move |_, cr| {
        cr.arc(14.0, 14.0, 12.0, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(r, g, b, 1.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, 190.0 / 255.0);
        cr.set_line_width(1.25);
        let _ = cr.stroke();
        glib::Propagation::Proceed
    });
    da
}

/// Smooth full-bleed rounded 104x54 image thumbnail preview.
fn build_rounded_thumb(blob_path: Option<&Path>, width: i32, height: i32) -> gtk::DrawingArea {
    let pix = blob_path.and_then(|p| {
        if p.is_file() {
            THUMB_CACHE.with(|c| c.borrow_mut().get(p, width, height))
        } else {
            None
        }
    });
    let da = gtk::DrawingArea::new();
    da.set_size_request(width, height);
    da.set_valign(gtk::Align::Center);
    da.connect_draw(move |widget, cr| {
        let w = widget.allocated_width() as f64;
        let h = widget.allocated_height() as f64;
        let _ = cr.save();
        cairo_rounded_rect(cr, 0.5, 0.5, (w - 1.0).max(1.0), (h - 1.0).max(1.0), 8.0);
        cr.clip();

        if let Some(ref pb) = pix {
            let pw = pb.width() as f64 / 2.0;
            let ph = pb.height() as f64 / 2.0;
            let ox = (w - pw) / 2.0;
            let oy = (h - ph) / 2.0;
            let _ = cr.save();
            cr.translate(ox, oy);
            cr.scale(0.5, 0.5);
            cr.set_source_pixbuf(pb, 0.0, 0.0);
            let _ = cr.paint();
            let _ = cr.restore();
        } else {
            cr.set_source_rgba(48.0 / 255.0, 49.0 / 255.0, 52.0 / 255.0, 1.0);
            let _ = cr.paint();
            cr.set_source_rgba(158.0 / 255.0, 158.0 / 255.0, 166.0 / 255.0, 1.0);
            cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
            cr.set_font_size(11.0);
            if let Ok(ext) = cr.text_extents("IMG") {
                cr.move_to((w - ext.width()) / 2.0, (h + ext.height()) / 2.0);
                let _ = cr.show_text("IMG");
            }
        }
        let _ = cr.restore();

        cairo_rounded_rect(cr, 0.5, 0.5, (w - 1.0).max(1.0), (h - 1.0).max(1.0), 8.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 58.0 / 255.0);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        glib::Propagation::Proceed
    });
    da
}

/// Monochrome check circle (solid white + dark check when selected).
/// Uses `GtkDrawingArea` directly (owns its own `GdkWindow`) for reliable clicks & scoped cursor.
#[derive(Clone)]
struct SelectCircle {
    widget: gtk::DrawingArea,
    checked: Rc<Cell<bool>>,
}

impl SelectCircle {
    fn new(initial: bool, on_click: Rc<dyn Fn()>) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(20, 20);
        area.set_valign(gtk::Align::Center);
        area.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK,
        );
        set_pointer_cursor(&area);

        let checked = Rc::new(Cell::new(initial));
        let c_draw = Rc::clone(&checked);
        area.connect_draw(move |_, cr| {
            if c_draw.get() {
                cr.new_sub_path();
                cr.arc(10.0, 10.0, 8.5, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
                let _ = cr.fill();

                cr.set_source_rgba(17.0 / 255.0, 17.0 / 255.0, 19.0 / 255.0, 1.0);
                cr.set_line_width(2.1);
                cr.set_line_cap(cairo::LineCap::Round);
                cr.set_line_join(cairo::LineJoin::Round);
                cr.move_to(6.0, 10.0);
                cr.line_to(9.0, 13.0);
                cr.line_to(14.0, 7.0);
                let _ = cr.stroke();
            } else {
                cr.new_sub_path();
                cr.arc(10.0, 10.0, 8.5, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(1.0, 1.0, 1.0, 175.0 / 255.0);
                cr.set_line_width(1.4);
                let _ = cr.stroke();
            }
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
            area.connect_button_release_event(move |w, ev| {
                if ev.button() == 1 && pr.replace(false) {
                    let (x, y) = ev.position();
                    let aw = w.allocated_width() as f64;
                    let ah = w.allocated_height() as f64;
                    if x >= 0.0 && y >= 0.0 && x <= aw && y <= ah {
                        on_click();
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

        Self {
            widget: area,
            checked,
        }
    }

    fn set_checked(&self, val: bool) {
        if self.checked.get() != val {
            self.checked.set(val);
            self.widget.queue_draw();
        }
    }
}

#[derive(Clone)]
pub struct CardCallbacks {
    pub on_paste: Rc<dyn Fn(i64)>,
    pub on_copy: Rc<dyn Fn(i64)>,
    pub on_pin: Rc<dyn Fn(i64)>,
    pub on_edit: Rc<dyn Fn(i64)>,
    pub on_label: Rc<dyn Fn(i64)>,
    pub on_transform_paste: Rc<dyn Fn(i64, String)>,
    pub on_preview: Rc<dyn Fn(i64)>,
    pub on_delete: Rc<dyn Fn(i64)>,
    pub on_select_toggled: Rc<dyn Fn(i64)>,
    pub on_hover_entered: Rc<dyn Fn(i64)>,
    pub on_context_menu_open: Rc<dyn Fn(bool)>,
}

fn make_action_btn(icon_name: &str, color: &str, tooltip: &str) -> gtk::Button {
    let btn = gtk::Button::new();
    btn.style_context().add_class("card-action-btn");
    btn.set_relief(gtk::ReliefStyle::None);
    btn.set_can_focus(false);
    btn.set_size_request(26, 26);
    btn.set_tooltip_text(Some(tooltip));
    let img = svg_gtk_image(icon_name, color, 14);
    btn.set_image(Some(&img));
    btn.set_always_show_image(true);
    set_pointer_cursor(&btn);
    btn
}

fn make_type_badge(text: &str, kind: &str) -> gtk::Label {
    let lbl = gtk::Label::new(Some(text));
    let sc = lbl.style_context();
    sc.add_class("type-badge");
    match kind {
        "url" => sc.add_class("kind-url"),
        "label" => sc.add_class("kind-label"),
        _ => {}
    }
    lbl.set_halign(gtk::Align::Start);
    lbl.set_valign(gtk::Align::Center);
    lbl
}

fn menu_item_with_icon(icon_name: &str, color: &str, text: &str, danger: bool) -> gtk::MenuItem {
    let mi = gtk::MenuItem::new();
    if danger {
        mi.style_context().add_class("danger-menu-item");
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let img = svg_gtk_image(icon_name, color, 14);
    let lbl = gtk::Label::new(Some(text));
    lbl.set_xalign(0.0);
    row.pack_start(&img, false, false, 0);
    row.pack_start(&lbl, true, true, 0);
    mi.add(&row);
    mi.show_all();
    mi
}

/// A single frosted Liquid-Graphite card inside ClipFloat's scrollable history list.
#[derive(Clone)]
pub struct ClipboardCard {
    pub widget: gtk::EventBox,
    card_frame: gtk::Box,
    inner_row: gtk::Box,
    select_circle: SelectCircle,
    pinned_indicator: gtk::Image,
    index_lbl: gtk::Label,
    img_eye_btn: Option<gtk::Button>,
    actions_box: gtk::Box,
    actions_revealer: Option<gtk::Revealer>,
    has_quick_index: bool,
    is_pinned: bool,
    item_id: i64,
    item_type: String,
    item_label: String,
    item_text: Option<String>,
    highlighted: Rc<Cell<bool>>,
    multi_selected: Rc<Cell<bool>>,
    selection_mode: Rc<Cell<bool>>,
    hovered: Rc<Cell<bool>>,
    callbacks: CardCallbacks,
}

impl ClipboardCard {
    pub fn new(
        item: &ClipboardItem,
        blob_path: Option<&Path>,
        quick_index: Option<usize>,
        highlighted: bool,
        multi_selected: bool,
        selection_mode: bool,
        callbacks: CardCallbacks,
    ) -> Self {
        let ebox = gtk::EventBox::new();
        ebox.set_visible_window(false);
        ebox.add_events(
            gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK,
        );
        set_pointer_cursor(&ebox);

        let card_frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        card_frame.style_context().add_class("clipboard-card");
        if highlighted {
            card_frame.style_context().add_class("highlighted");
        }
        if multi_selected {
            card_frame.style_context().add_class("multi-selected");
        }
        ebox.add(&card_frame);

        let inner_row = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        inner_row.set_margin_top(8);
        inner_row.set_margin_bottom(8);
        inner_row.set_margin_end(10);
        inner_row.set_margin_start(if selection_mode || multi_selected { 10 } else { 19 });
        card_frame.pack_start(&inner_row, true, true, 0);

        let hl_rc = Rc::new(Cell::new(highlighted));
        let ms_rc = Rc::new(Cell::new(multi_selected));
        let sm_rc = Rc::new(Cell::new(selection_mode));
        let hov_rc = Rc::new(Cell::new(false));

        // 3px white vertical highlight bar painted AFTER card_frame via G_CONNECT_AFTER
        // (zero GtkOverlay / zero click-blocking GdkWindow, zero content shift!)
        let hl_draw = Rc::clone(&hl_rc);
        let ms_draw = Rc::clone(&ms_rc);
        let sm_draw = Rc::clone(&sm_rc);
        connect_draw_after(&card_frame, move |w, cr| {
            if hl_draw.get() && !sm_draw.get() && !ms_draw.get() {
                let h = w.allocated_height() as f64;
                let bar_h = (h - 18.0).max(12.0);
                cairo_rounded_rect(cr, 8.0, 9.0, 3.0, bar_h, 1.5);
                cr.set_source_rgba(245.0 / 255.0, 245.0 / 255.0, 247.0 / 255.0, 1.0);
                let _ = cr.fill();
            }
        });

        let item_id = item.id;
        let sel_cb = Rc::clone(&callbacks.on_select_toggled);
        let select_circle = SelectCircle::new(
            multi_selected,
            Rc::new(move || sel_cb(item_id)),
        );
        select_circle.widget.set_no_show_all(true);
        select_circle.widget.set_visible(selection_mode || multi_selected);
        inner_row.pack_start(&select_circle.widget, false, false, 0);

        // Right-side status / action widgets
        let pinned_indicator = svg_gtk_image("pin_filled", "#F4F4F6", 15);
        pinned_indicator.set_valign(gtk::Align::Start);
        pinned_indicator.set_no_show_all(true);
        pinned_indicator.set_visible(item.pinned);

        let idx_str = quick_index.map(|n| n.to_string()).unwrap_or_default();
        let index_lbl = gtk::Label::new(Some(&idx_str));
        index_lbl.style_context().add_class("index-badge");
        index_lbl.set_valign(gtk::Align::Start);
        index_lbl.set_no_show_all(true);
        index_lbl.set_visible(quick_index.is_some() && !item.pinned);

        let mut img_eye_btn: Option<gtk::Button> = None;
        if item.item_type == "image" {
            let eye = gtk::Button::new();
            eye.style_context().add_class("img-eye-btn");
            eye.set_relief(gtk::ReliefStyle::None);
            eye.set_can_focus(false);
            eye.set_size_request(34, 26);
            eye.set_tooltip_text(Some("Preview full image"));
            let eye_img = svg_gtk_image("eye", "#F2F2F5", 15);
            eye.set_image(Some(&eye_img));
            eye.set_always_show_image(true);
            eye.set_valign(gtk::Align::Center);
            eye.set_no_show_all(true);
            set_pointer_cursor(&eye);
            let prev_cb = Rc::clone(&callbacks.on_preview);
            eye.connect_clicked(move |_| prev_cb(item_id));
            img_eye_btn = Some(eye);
        }

        // Action toolbar
        let actions_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        actions_box.set_valign(gtk::Align::Start);

        let pin_btn = make_action_btn(
            if item.pinned { "pin_filled" } else { "pin" },
            if item.pinned { PIN_GOLD } else { "#F2F2F5" },
            "Pin / Unpin (Ctrl+P)",
        );
        if item.pinned {
            pin_btn.style_context().add_class("pinned");
        }
        {
            let cb = Rc::clone(&callbacks.on_pin);
            pin_btn.connect_clicked(move |_| cb(item_id));
        }
        actions_box.pack_start(&pin_btn, false, false, 0);

        let copy_btn = make_action_btn("copy", "#F2F2F5", "Copy only (Shift+Enter)");
        {
            let cb = Rc::clone(&callbacks.on_copy);
            copy_btn.connect_clicked(move |_| cb(item_id));
        }
        actions_box.pack_start(&copy_btn, false, false, 0);

        if item.item_type == "image" {
            let prev_btn = make_action_btn("eye", "#F2F2F5", "Preview full image");
            let cb = Rc::clone(&callbacks.on_preview);
            prev_btn.connect_clicked(move |_| cb(item_id));
            actions_box.pack_start(&prev_btn, false, false, 0);
        } else {
            let edit_btn = make_action_btn("edit", "#F2F2F5", "Edit snippet");
            let cb = Rc::clone(&callbacks.on_edit);
            edit_btn.connect_clicked(move |_| cb(item_id));
            actions_box.pack_start(&edit_btn, false, false, 0);
        }

        if item.item_type == "url" {
            let open_btn = make_action_btn("external_link", "#7ED4FF", "Open link in browser");
            let url_txt = item.text_content.clone().unwrap_or_default();
            open_btn.connect_clicked(move |_| open_url_external(&url_txt));
            actions_box.pack_start(&open_btn, false, false, 0);
        }

        let del_btn = make_action_btn("trash", "#F2F2F5", "Delete (Del)");
        del_btn.style_context().add_class("danger");
        {
            let cb = Rc::clone(&callbacks.on_delete);
            del_btn.connect_clicked(move |_| cb(item_id));
        }
        actions_box.pack_start(&del_btn, false, false, 0);
        actions_box.show_all();

        let content_col = gtk::Box::new(gtk::Orientation::Vertical, 3);
        let mut actions_revealer: Option<gtk::Revealer> = None;

        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);

        let pack_right_controls = |row: &gtk::Box| {
            actions_box.set_no_show_all(true);
            row.pack_end(&actions_box, false, false, 0);
            row.pack_end(&index_lbl, false, false, 0);
            row.pack_end(&pinned_indicator, false, false, 0);
        };

        if item.item_type == "image" {
            let badges_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            if !item.label.is_empty() {
                badges_row.pack_start(&make_type_badge(&item.label, "label"), false, false, 0);
            }
            badges_row.pack_start(&make_type_badge("IMAGE", "image"), false, false, 0);
            pack_right_controls(&badges_row);
            content_col.pack_start(&badges_row, false, false, 0);

            let body_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            body_row.set_margin_top(2);
            let thumb = build_rounded_thumb(blob_path, 104, 54);
            body_row.pack_start(&thumb, false, false, 0);

            let dim_lbl = gtk::Label::new(Some(&format!(
                "{} × {}  ·  {}",
                item.image_width,
                item.image_height,
                format_size(item.size_bytes)
            )));
            dim_lbl.style_context().add_class("card-dim");
            dim_lbl.set_xalign(0.0);
            dim_lbl.set_ellipsize(pango::EllipsizeMode::End);
            body_row.pack_start(&dim_lbl, true, true, 0);

            if let Some(ref eye) = img_eye_btn {
                body_row.pack_end(eye, false, false, 0);
            }
            content_col.pack_start(&body_row, false, false, 0);
        } else if item.item_type == "color" {
            let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let raw_c = item.text_content.as_deref().unwrap_or(&item.preview_text);
            let parsed_hex = parse_color_hex(raw_c).unwrap_or_else(|| "#FFFFFF".to_string());
            let swatch = build_color_swatch(&parsed_hex);
            top_row.pack_start(&swatch, false, false, 0);

            let col_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
            if !item.label.is_empty() {
                col_box.pack_start(&make_type_badge(&item.label, "label"), false, false, 0);
            }
            let title = gtk::Label::new(Some(raw_c.trim()));
            title.style_context().add_class("card-bold");
            title.set_xalign(0.0);
            title.set_ellipsize(pango::EllipsizeMode::End);
            col_box.pack_start(&title, false, false, 0);

            let sub = gtk::Label::new(Some(&format!("Color · {parsed_hex}")));
            sub.style_context().add_class("meta-label");
            sub.set_xalign(0.0);
            col_box.pack_start(&sub, false, false, 0);

            top_row.pack_start(&col_box, true, true, 0);
            pack_right_controls(&top_row);
            content_col.pack_start(&top_row, false, false, 0);
        } else if item.item_type == "file" {
            let badges_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            if !item.label.is_empty() {
                badges_row.pack_start(&make_type_badge(&item.label, "label"), false, false, 0);
            }
            badges_row.pack_start(&make_type_badge("FILE", "file"), false, false, 0);
            pack_right_controls(&badges_row);
            content_col.pack_start(&badges_row, false, false, 0);

            let frow = gtk::Box::new(gtk::Orientation::Horizontal, 9);
            frow.set_margin_top(2);
            let fico = svg_gtk_image("file_doc", "#E4E4E8", 24);
            fico.set_valign(gtk::Align::Center);
            frow.pack_start(&fico, false, false, 0);

            let raw_lines: Vec<&str> = item
                .preview_text
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .collect();
            let mut first_name = raw_lines
                .first()
                .and_then(|p| Path::new(p).file_name().and_then(|s| s.to_str()))
                .unwrap_or(if item.preview_text.is_empty() {
                    "File"
                } else {
                    &item.preview_text
                })
                .to_string();
            if raw_lines.len() > 1 {
                first_name.push_str(&format!(" (+{})", raw_lines.len() - 1));
            }

            let finfo = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let fn_lbl = gtk::Label::new(Some(&first_name));
            fn_lbl.style_context().add_class("card-bold");
            fn_lbl.set_xalign(0.0);
            fn_lbl.set_ellipsize(pango::EllipsizeMode::End);
            finfo.pack_start(&fn_lbl, false, false, 0);

            let mut fmeta = vec![
                format_size(item.size_bytes),
                format_relative_time(item.updated_at, now_secs),
            ];
            if !item.source_app.is_empty() {
                if let Some(first) = item.source_app.split_whitespace().next() {
                    fmeta.push(first.chars().take(18).collect());
                }
            }
            let fm_lbl = gtk::Label::new(Some(&fmeta.join("  ·  ")));
            fm_lbl.style_context().add_class("meta-label");
            fm_lbl.set_xalign(0.0);
            fm_lbl.set_ellipsize(pango::EllipsizeMode::End);
            finfo.pack_start(&fm_lbl, false, false, 0);

            frow.pack_start(&finfo, true, true, 0);
            content_col.pack_start(&frow, false, false, 0);
        } else {
            let has_badges =
                item.item_type == "code" || item.item_type == "url" || !item.label.is_empty();
            if has_badges {
                let badges_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                if !item.label.is_empty() {
                    badges_row.pack_start(&make_type_badge(&item.label, "label"), false, false, 0);
                }
                if item.item_type == "code" {
                    badges_row.pack_start(&make_type_badge("CODE", "code"), false, false, 0);
                } else if item.item_type == "url" {
                    badges_row.pack_start(&make_type_badge("LINK", "url"), false, false, 0);
                }
                pack_right_controls(&badges_row);
                content_col.pack_start(&badges_row, false, false, 0);
            }

            // Cap preview to 3 lines cleanly matching maxHeight(54)
            let preview_str: String = item
                .preview_text
                .lines()
                .take(3)
                .collect::<Vec<_>>()
                .join("\n");
            let preview = gtk::Label::new(Some(&preview_str));
            preview.set_xalign(0.0);
            preview.set_yalign(0.0);
            preview.set_line_wrap(true);
            preview.set_line_wrap_mode(pango::WrapMode::WordChar);
            preview.set_lines(3);
            preview.set_ellipsize(pango::EllipsizeMode::End);
            preview.set_max_width_chars(1);
            match item.item_type.as_str() {
                "code" => preview.style_context().add_class("card-code"),
                "url" => preview.style_context().add_class("card-url"),
                _ => preview.style_context().add_class("card-text"),
            }

            if has_badges {
                content_col.pack_start(&preview, false, false, 0);
            } else {
                // Sleek right-side glide on plain-text cards: left edge stays 100% static & zero vertical jump!
                let plain_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                plain_row.pack_start(&preview, true, true, 0);

                let rev = gtk::Revealer::new();
                rev.set_transition_type(gtk::RevealerTransitionType::SlideLeft);
                rev.set_transition_duration(135);
                rev.set_valign(gtk::Align::Start);
                rev.add(&actions_box);
                rev.set_reveal_child(false);

                plain_row.pack_end(&rev, false, false, 0);
                plain_row.pack_end(&index_lbl, false, false, 0);
                plain_row.pack_end(&pinned_indicator, false, false, 0);
                content_col.pack_start(&plain_row, false, false, 0);
                actions_revealer = Some(rev);
            }
        }

        // Metadata footer line inside card (omitted for FILE and IMAGE which show it inline)
        if item.item_type != "file" && item.item_type != "image" {
            let mut meta_parts: Vec<String> = Vec::new();
            if item.pinned {
                meta_parts.push("Pinned".to_string());
            }
            let char_cnt = if item.char_count > 0 {
                item.char_count
            } else {
                item.text_content.as_ref().map(|t| t.chars().count()).unwrap_or(0)
            };
            let line_cnt = if item.line_count > 0 {
                item.line_count
            } else {
                item.text_content
                    .as_ref()
                    .map(|t| t.matches('\n').count() + 1)
                    .unwrap_or(1)
            };
            if char_cnt > 0 {
                if line_cnt > 1 {
                    meta_parts.push(format!("{} chars · {line_cnt} lines", format_commas(char_cnt)));
                } else {
                    meta_parts.push(format!("{} chars", format_commas(char_cnt)));
                }
            }
            meta_parts.push(format_relative_time(item.updated_at, now_secs));
            if !item.source_app.is_empty() {
                if let Some(first) = item.source_app.split_whitespace().next() {
                    meta_parts.push(first.chars().take(18).collect());
                }
            }
            let meta_lbl = gtk::Label::new(Some(&meta_parts.join("  ·  ")));
            meta_lbl.style_context().add_class("meta-label");
            meta_lbl.set_xalign(0.0);
            meta_lbl.set_ellipsize(pango::EllipsizeMode::End);
            content_col.pack_start(&meta_lbl, false, false, 0);
        }

        inner_row.pack_start(&content_col, true, true, 0);

        let card = Self {
            widget: ebox.clone(),
            card_frame,
            inner_row,
            select_circle,
            pinned_indicator,
            index_lbl,
            img_eye_btn,
            actions_box,
            actions_revealer,
            has_quick_index: quick_index.is_some(),
            is_pinned: item.pinned,
            item_id,
            item_type: item.item_type.clone(),
            item_label: item.label.clone(),
            item_text: item.text_content.clone(),
            highlighted: hl_rc,
            multi_selected: ms_rc,
            selection_mode: sm_rc,
            hovered: hov_rc,
            callbacks,
        };

        card.sync_action_visibility(false);

        let pressed_btn1 = Rc::new(Cell::new(false));

        // Hover tracking (handles sibling child GtkButton input-only windows without flickering!)
        {
            let c = card.clone();
            ebox.connect_enter_notify_event(move |_, ev| {
                if ev.detail() == gdk::NotifyType::Inferior {
                    return glib::Propagation::Proceed;
                }
                c.hovered.set(true);
                c.sync_action_visibility(true);
                (c.callbacks.on_hover_entered)(c.item_id);
                glib::Propagation::Proceed
            });
        }
        {
            let c = card.clone();
            let pr = Rc::clone(&pressed_btn1);
            ebox.connect_leave_notify_event(move |w, ev| {
                if ev.detail() == gdk::NotifyType::Inferior {
                    return glib::Propagation::Proceed;
                }
                let (x, y) = ev.position();
                let alloc = w.allocation();
                if x > 1.0
                    && y > 1.0
                    && x < (alloc.width() as f64 - 1.0)
                    && y < (alloc.height() as f64 - 1.0)
                {
                    return glib::Propagation::Proceed;
                }
                pr.set(false);
                c.hovered.set(false);
                c.sync_action_visibility(true);
                glib::Propagation::Proceed
            });
        }

        // Left-click paste/copy/select (requires press+release inside card) & Right-click menu
        {
            let c = card.clone();
            let pr = Rc::clone(&pressed_btn1);
            ebox.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    pr.set(true);
                    return glib::Propagation::Stop;
                }
                if ev.button() == 3 {
                    pr.set(false);
                    c.show_context_menu(ev);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let c = card.clone();
            let pr = Rc::clone(&pressed_btn1);
            ebox.connect_button_release_event(move |w, ev| {
                if ev.button() == 1 && pr.replace(false) {
                    let (x, y) = ev.position();
                    let alloc = w.allocation();
                    if x >= 0.0
                        && y >= 0.0
                        && x <= alloc.width() as f64
                        && y <= alloc.height() as f64
                    {
                        let state = ev.state();
                        if state.contains(gdk::ModifierType::CONTROL_MASK) {
                            (c.callbacks.on_select_toggled)(c.item_id);
                        } else if state.contains(gdk::ModifierType::SHIFT_MASK) {
                            (c.callbacks.on_copy)(c.item_id);
                        } else {
                            (c.callbacks.on_paste)(c.item_id);
                        }
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }

        ebox.show_all();
        card.sync_action_visibility(false);
        card
    }

    fn sync_action_visibility(&self, animate: bool) {
        if self.selection_mode.get() {
            if let Some(ref rev) = self.actions_revealer {
                rev.set_transition_duration(0);
                rev.set_reveal_child(false);
            } else {
                self.actions_box.set_visible(false);
            }
            if let Some(ref eye) = self.img_eye_btn {
                eye.set_visible(true);
            }
            self.pinned_indicator.set_visible(self.is_pinned);
            self.index_lbl
                .set_visible(self.has_quick_index && !self.is_pinned && self.img_eye_btn.is_none());
            return;
        }

        let show_actions = self.hovered.get() || self.highlighted.get();
        if let Some(ref rev) = self.actions_revealer {
            rev.set_transition_duration(if animate { 135 } else { 0 });
            rev.set_reveal_child(show_actions);
        } else {
            self.actions_box.set_visible(show_actions);
        }

        if let Some(ref eye) = self.img_eye_btn {
            eye.set_visible(!show_actions);
        }
        self.pinned_indicator
            .set_visible(self.is_pinned && !show_actions);
        self.index_lbl
            .set_visible(self.has_quick_index && !show_actions && !self.is_pinned);
    }

    pub fn set_highlighted(&self, highlighted: bool) {
        if self.highlighted.get() == highlighted {
            return;
        }
        self.highlighted.set(highlighted);
        let sc = self.card_frame.style_context();
        if highlighted {
            sc.add_class("highlighted");
        } else {
            sc.remove_class("highlighted");
        }
        self.sync_action_visibility(true);
        self.card_frame.queue_draw();
    }

    pub fn set_multi_selected(&self, selected: bool, selection_mode: bool) {
        self.multi_selected.set(selected);
        self.selection_mode.set(selection_mode);
        self.select_circle.set_checked(selected);
        self.select_circle.widget.set_visible(selection_mode || selected);
        self.inner_row
            .set_margin_start(if selection_mode || selected { 10 } else { 19 });
        let sc = self.card_frame.style_context();
        if selected {
            sc.add_class("multi-selected");
        } else {
            sc.remove_class("multi-selected");
        }
        self.sync_action_visibility(false);
        self.card_frame.queue_draw();
    }

    fn show_context_menu(&self, ev: &gdk::EventButton) {
        let menu = gtk::Menu::new();
        let id = self.item_id;

        let mi_paste = menu_item_with_icon("clipboard", "#F2F2F5", "Paste now", false);
        {
            let cb = Rc::clone(&self.callbacks.on_paste);
            mi_paste.connect_activate(move |_| cb(id));
        }
        menu.append(&mi_paste);

        let mi_copy = menu_item_with_icon("copy", "#F2F2F5", "Copy only", false);
        {
            let cb = Rc::clone(&self.callbacks.on_copy);
            mi_copy.connect_activate(move |_| cb(id));
        }
        menu.append(&mi_copy);

        if self.item_type != "image" {
            let mi_tr = menu_item_with_icon("transform", "#F2F2F5", "Transform & Paste", false);
            let sub = gtk::Menu::new();
            for (mode, lbl) in [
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
            ] {
                let sm = gtk::MenuItem::with_label(lbl);
                let cb = Rc::clone(&self.callbacks.on_transform_paste);
                let m = mode.to_string();
                sm.connect_activate(move |_| cb(id, m.clone()));
                sub.append(&sm);
            }
            sub.show_all();
            mi_tr.set_submenu(Some(&sub));
            menu.append(&mi_tr);
        }

        menu.append(&gtk::SeparatorMenuItem::new());

        let mi_pin = menu_item_with_icon(
            if self.is_pinned { "pin_filled" } else { "pin" },
            "#F2F2F5",
            if self.is_pinned { "Unpin" } else { "Pin item" },
            false,
        );
        {
            let cb = Rc::clone(&self.callbacks.on_pin);
            mi_pin.connect_activate(move |_| cb(id));
        }
        menu.append(&mi_pin);

        let lbl_title = if !self.item_label.is_empty() {
            format!("Edit Label ({})…", self.item_label)
        } else {
            "Set Alias / Label…".to_string()
        };
        let mi_lbl = menu_item_with_icon("tag", "#F2F2F5", &lbl_title, false);
        {
            let cb = Rc::clone(&self.callbacks.on_label);
            mi_lbl.connect_activate(move |_| cb(id));
        }
        menu.append(&mi_lbl);

        let sel_title = if self.multi_selected.get() {
            "Unselect"
        } else {
            "Select for batch / queue"
        };
        let mi_sel = menu_item_with_icon("dump", "#F2F2F5", sel_title, false);
        {
            let cb = Rc::clone(&self.callbacks.on_select_toggled);
            mi_sel.connect_activate(move |_| cb(id));
        }
        menu.append(&mi_sel);

        if self.item_type == "image" {
            let mi_prev = menu_item_with_icon("eye", "#F2F2F5", "Preview image", false);
            let cb = Rc::clone(&self.callbacks.on_preview);
            mi_prev.connect_activate(move |_| cb(id));
            menu.append(&mi_prev);
        } else {
            let mi_edit = menu_item_with_icon("edit", "#F2F2F5", "Edit snippet", false);
            let cb = Rc::clone(&self.callbacks.on_edit);
            mi_edit.connect_activate(move |_| cb(id));
            menu.append(&mi_edit);
        }

        if self.item_type == "url" {
            let mi_open = menu_item_with_icon("external_link", "#F2F2F5", "Open in browser", false);
            let url_txt = self.item_text.clone().unwrap_or_default();
            mi_open.connect_activate(move |_| open_url_external(&url_txt));
            menu.append(&mi_open);
        }

        menu.append(&gtk::SeparatorMenuItem::new());

        let mi_del = menu_item_with_icon("trash", crate::styles::DANGER, "Delete", true);
        {
            let cb = Rc::clone(&self.callbacks.on_delete);
            mi_del.connect_activate(move |_| cb(id));
        }
        menu.append(&mi_del);

        menu.show_all();
        (self.callbacks.on_context_menu_open)(true);
        let on_done = Rc::clone(&self.callbacks.on_context_menu_open);
        menu.connect_deactivate(move |_| {
            let done_cb = Rc::clone(&on_done);
            glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                done_cb(false);
            });
        });
        menu.popup_at_pointer(Some(ev));
    }

    pub fn render_pin_icon_preview(&self) -> Option<cairo::ImageSurface> {
        render_svg_surface("pin_filled", "#F4F4F6", 15)
    }
}
