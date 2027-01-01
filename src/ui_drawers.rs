//! Inline Fluent drawers inside ClipFloat: Dump All, Settings, Edit, and Image Preview.

use gdk::prelude::*;
use gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use once_cell::sync::Lazy;
use regex::Regex;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::classifier::{format_dump_text, format_size};
use crate::config::{
    decode_escape_separator, encode_escape_separator, format_hotkey_label, ClipFloatConfig,
};
use crate::{REPO as APP_REPO, VERSION as APP_VERSION};
use crate::hotkey_manager::{AVAILABLE_DUMP_HOTKEYS, AVAILABLE_HOTKEYS};
use crate::icons::svg_gtk_image;
use crate::storage::ClipboardItem;
use crate::styles::{cairo_rounded_rect, connect_draw_after, ToggleSwitch, ACCENT_TEXT};
use crate::ui_cards::{format_commas, open_url_external, set_named_cursor, set_pointer_cursor};
use crate::updater::{
    apply_https_update, check_for_updates, read_local_version_info, UpdateCheckResult,
};

static CODE_KW_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(?:def|return|if|elif|else|for|in|while|import|from|as|class|try|except|finally|with|yield|lambda|pass|break|continue|and|or|not|is|True|False|None|async|await|const|let|var|function|export|default|struct|enum|int|char|void|bool|float|double|fn|pub|impl|match|trait|use|mod|mut|ref|where|crate|self|Self)\b",
    )
    .unwrap()
});

/// Attach a 100% mouse-transparent Cairo top & bottom scroll-edge fade directly onto a
/// `GtkScrolledWindow` via `G_CONNECT_AFTER` — zero `GtkOverlay`, zero click-blocking `GdkWindow`!
pub fn attach_scroll_fade(
    scroll: &gtk::ScrolledWindow,
    top_h: f64,
    bot_h: f64,
    inset: f64,
    rgb: (f64, f64, f64),
) {
    attach_scroll_fade_with_opacity(scroll, top_h, bot_h, inset, rgb, Rc::new(|| 1.0));
}

/// Same as `attach_scroll_fade`, scaling fade alpha by `opacity_fn()` so translucent panel
/// shells do not receive dark opaque bands across card gaps.
pub fn attach_scroll_fade_with_opacity(
    scroll: &gtk::ScrolledWindow,
    top_h: f64,
    bot_h: f64,
    inset: f64,
    rgb: (f64, f64, f64),
    opacity_fn: Rc<dyn Fn() -> f64>,
) {
    let s_draw = scroll.clone();
    let (r, g, b) = (rgb.0 / 255.0, rgb.1 / 255.0, rgb.2 / 255.0);
    connect_draw_after(scroll, move |w_ref, cr| {
        let vadj = s_draw.vadjustment();
        let mx = (vadj.upper() - vadj.page_size()).max(0.0);
        if mx <= 1.0 {
            return;
        }
        let val = vadj.value();
        let w = w_ref.allocated_width() as f64;
        let h = w_ref.allocated_height() as f64;
        if w <= inset * 2.0 + 12.0 || h <= inset * 2.0 + 4.0 {
            return;
        }
        let shell_op = opacity_fn().clamp(0.0, 1.0);
        // Leave the scrollbar gutter and rounded outer border untouched
        let x0 = inset;
        let fade_w = (w - inset - 11.0).max(0.0);

        if val > 0.5 {
            let fh = top_h.min((h - inset * 2.0) * 0.25);
            let alpha = (225.0 / 255.0) * shell_op * (val / 18.0).min(1.0);
            let grad = cairo::LinearGradient::new(0.0, inset, 0.0, inset + fh);
            grad.add_color_stop_rgba(0.0, r, g, b, alpha);
            grad.add_color_stop_rgba(0.55, r, g, b, alpha * 0.42);
            grad.add_color_stop_rgba(1.0, r, g, b, 0.0);
            cr.rectangle(x0, inset, fade_w, fh);
            let _ = cr.set_source(&grad);
            let _ = cr.fill();
        }
        if val < mx - 0.5 {
            let fh = bot_h.min((h - inset * 2.0) * 0.25);
            let alpha = (230.0 / 255.0) * shell_op * ((mx - val) / 18.0).min(1.0);
            let y1 = h - inset;
            let grad = cairo::LinearGradient::new(0.0, y1 - fh, 0.0, y1);
            grad.add_color_stop_rgba(0.0, r, g, b, 0.0);
            grad.add_color_stop_rgba(0.48, r, g, b, alpha * 0.48);
            grad.add_color_stop_rgba(1.0, r, g, b, alpha);
            cr.rectangle(x0, y1 - fh, fade_w, fh);
            let _ = cr.set_source(&grad);
            let _ = cr.fill();
        }
    });

    let vadj = scroll.vadjustment();
    let s1 = scroll.clone();
    vadj.connect_value_changed(move |_| s1.queue_draw());
    let s2 = scroll.clone();
    vadj.connect_changed(move |_| s2.queue_draw());
}

fn attach_combo_popup_guard(combo: &gtk::ComboBoxText, on_toggle: Rc<dyn Fn(bool)>) {
    combo.connect_popup_shown_notify(move |c| {
        on_toggle(c.is_popup_shown());
    });
}

fn attach_entry_popup_guard(entry: &gtk::Entry, on_toggle: Rc<dyn Fn(bool)>) {
    entry.connect_populate_popup(move |_, popup| {
        on_toggle(true);
        let cb = Rc::clone(&on_toggle);
        popup.connect_hide(move |_| cb(false));
    });
}

fn attach_textview_popup_guard(tv: &gtk::TextView, on_toggle: Rc<dyn Fn(bool)>) {
    tv.connect_populate_popup(move |_, popup| {
        on_toggle(true);
        let cb = Rc::clone(&on_toggle);
        popup.connect_hide(move |_| cb(false));
    });
}

/// Prevent mouse-wheel scrolling in Settings from accidentally changing sliders, spinboxes, or combos!
fn make_scroll_safe(widget: &impl WidgetExt, parent_scroll: &gtk::ScrolledWindow) {
    let sc = parent_scroll.clone();
    widget.add_events(gdk::EventMask::SCROLL_MASK | gdk::EventMask::SMOOTH_SCROLL_MASK);
    widget.connect_scroll_event(move |_, ev| {
        let delta = match ev.direction() {
            gdk::ScrollDirection::Up => -44.0,
            gdk::ScrollDirection::Down => 44.0,
            gdk::ScrollDirection::Smooth => ev.delta().1 * 42.0,
            _ => 0.0,
        };
        if delta.abs() > 0.01 {
            let vadj = sc.vadjustment();
            let mx = (vadj.upper() - vadj.page_size()).max(0.0);
            vadj.set_value((vadj.value() + delta).clamp(0.0, mx));
        }
        glib::Propagation::Stop
    });
}

fn build_drawer_header(title: &str, on_back: Rc<dyn Fn()>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.set_margin_bottom(2);

    let back = gtk::Button::with_label("Back");
    back.style_context().add_class("secondary-btn");
    back.set_relief(gtk::ReliefStyle::None);
    back.set_can_focus(false);
    back.set_size_request(-1, 28);
    let ico = svg_gtk_image("back", "#F2F2F5", 13);
    back.set_image(Some(&ico));
    back.set_always_show_image(true);
    set_pointer_cursor(&back);
    back.connect_clicked(move |_| on_back());
    row.pack_start(&back, false, false, 0);

    let lbl = gtk::Label::new(Some(title));
    lbl.style_context().add_class("drawer-title");
    lbl.set_xalign(0.0);
    row.pack_start(&lbl, false, false, 0);
    row
}

// ── DumpDrawer ──────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct DumpDrawerCallbacks {
    pub on_back: Rc<dyn Fn()>,
    pub on_paste_all: Rc<dyn Fn(String, usize)>,
    pub on_copy_all: Rc<dyn Fn(String, usize)>,
    pub on_queue_all: Rc<dyn Fn(Vec<String>)>,
    pub on_export: Rc<dyn Fn(String, String, String)>,
    pub on_prefs_changed: Rc<dyn Fn(String, String, String)>,
    pub items_provider: Rc<dyn Fn(&str) -> Vec<ClipboardItem>>,
    pub on_child_popup_toggled: Rc<dyn Fn(bool)>,
}

struct DumpState {
    scope: String,
    order: String,
    separator: String,
    current_text: String,
    current_count: usize,
    current_ordered_texts: Vec<String>,
    syncing: bool,
}

#[derive(Clone)]
pub struct DumpDrawer {
    pub widget: gtk::Box,
    config: Rc<RefCell<ClipFloatConfig>>,
    callbacks: DumpDrawerCallbacks,
    hotkey_tip: gtk::Label,
    scope_btns: Rc<HashMap<String, gtk::Button>>,
    order_btns: Rc<HashMap<String, gtk::Button>>,
    sep_btns: Rc<Vec<(String, gtk::Button)>>,
    custom_sep: gtk::Entry,
    stats_lbl: gtk::Label,
    preview_buf: gtk::TextBuffer,
    img_note: gtk::Label,
    paste_btn: gtk::Button,
    copy_btn: gtk::Button,
    queue_btn: gtk::Button,
    export_btn: gtk::Button,
    state: Rc<RefCell<DumpState>>,
}

impl DumpDrawer {
    pub fn new(config: Rc<RefCell<ClipFloatConfig>>, callbacks: DumpDrawerCallbacks) -> Self {
        let (init_scope, init_order, init_sep) = {
            let c = config.borrow();
            (
                c.dump_scope.clone(),
                c.dump_order.clone(),
                c.dump_separator.clone(),
            )
        };

        let lay = gtk::Box::new(gtk::Orientation::Vertical, 6);
        lay.set_margin_start(2);
        lay.set_margin_end(2);
        lay.set_margin_top(6);
        lay.set_margin_bottom(6);

        lay.pack_start(
            &build_drawer_header("Dump Everything at Once", Rc::clone(&callbacks.on_back)),
            false,
            false,
            0,
        );

        let hotkey_tip = gtk::Label::new(None);
        hotkey_tip.style_context().add_class("meta-label");
        hotkey_tip.set_xalign(0.0);
        hotkey_tip.set_line_wrap(true);
        lay.pack_start(&hotkey_tip, false, false, 0);

        let make_opt_group = |title: &str| -> (gtk::Box, gtk::Box) {
            let grp = gtk::Box::new(gtk::Orientation::Vertical, 4);
            grp.set_margin_top(2);
            let lbl = gtk::Label::new(Some(title));
            lbl.style_context().add_class("section-title");
            lbl.set_xalign(0.0);
            grp.pack_start(&lbl, false, false, 0);
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            grp.pack_start(&row, false, false, 0);
            (grp, row)
        };

        // Scope
        let (scope_grp, scope_row) = make_opt_group("WHAT TO DUMP");
        let mut scope_btns = HashMap::new();
        for (key, label) in [
            ("all", "All"),
            ("filtered", "Filtered"),
            ("pinned", "Pinned"),
            ("selected", "Selected"),
        ] {
            let btn = gtk::Button::with_label(label);
            btn.style_context().add_class("chip-btn");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            btn.set_size_request(-1, 24);
            set_pointer_cursor(&btn);
            scope_row.pack_start(&btn, false, false, 0);
            scope_btns.insert(key.to_string(), btn);
        }
        lay.pack_start(&scope_grp, false, false, 0);

        // Order
        let (order_grp, order_row) = make_opt_group("ORDER");
        let mut order_btns = HashMap::new();
        for (key, label) in [
            ("oldest_first", "Oldest → Newest"),
            ("newest_first", "Newest → Oldest"),
        ] {
            let btn = gtk::Button::with_label(label);
            btn.style_context().add_class("chip-btn");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            btn.set_size_request(-1, 24);
            set_pointer_cursor(&btn);
            order_row.pack_start(&btn, false, false, 0);
            order_btns.insert(key.to_string(), btn);
        }
        lay.pack_start(&order_grp, false, false, 0);

        // Separator + Custom
        let (sep_grp, sep_row) = make_opt_group("SEPARATOR");
        let mut sep_btns = Vec::new();
        for (label, val) in [
            ("Newline", "\n"),
            ("Blank Line", "\n\n"),
            ("Space", " "),
            ("Comma", ", "),
        ] {
            let btn = gtk::Button::with_label(label);
            btn.style_context().add_class("chip-btn");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            btn.set_size_request(-1, 24);
            set_pointer_cursor(&btn);
            sep_row.pack_start(&btn, false, false, 0);
            sep_btns.push((val.to_string(), btn));
        }

        let custom_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        custom_row.set_margin_top(2);
        let c_lbl = gtk::Label::new(Some("Custom:"));
        c_lbl.style_context().add_class("meta-label");
        custom_row.pack_start(&c_lbl, false, false, 0);
        let custom_sep = gtk::Entry::new();
        custom_sep.style_context().add_class("drawer-input");
        custom_sep.style_context().add_class("custom-sep-input");
        custom_sep.set_width_chars(1);
        custom_sep.set_size_request(-1, 28);
        custom_sep.set_text(&encode_escape_separator(&init_sep));
        custom_sep.set_placeholder_text(Some(r"e.g. \n  or  \t  or   --- "));
        attach_entry_popup_guard(&custom_sep, Rc::clone(&callbacks.on_child_popup_toggled));
        custom_row.pack_start(&custom_sep, true, true, 0);
        sep_grp.pack_start(&custom_row, false, false, 0);
        lay.pack_start(&sep_grp, false, false, 0);

        // Live Preview
        let prev_grp = gtk::Box::new(gtk::Orientation::Vertical, 5);
        prev_grp.set_margin_top(3);
        let prev_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let p_lbl = gtk::Label::new(Some("LIVE PREVIEW"));
        p_lbl.style_context().add_class("section-title");
        prev_hdr.pack_start(&p_lbl, false, false, 0);
        let stats_lbl = gtk::Label::new(Some("0 items"));
        stats_lbl.style_context().add_class("meta-label");
        prev_hdr.pack_end(&stats_lbl, false, false, 0);
        prev_grp.pack_start(&prev_hdr, false, false, 0);

        let preview_buf = gtk::TextBuffer::new(gtk::TextTagTable::NONE);
        let preview_tv = gtk::TextView::with_buffer(&preview_buf);
        preview_tv.style_context().add_class("dump-preview");
        preview_tv.set_editable(false);
        preview_tv.set_cursor_visible(false);
        preview_tv.set_wrap_mode(gtk::WrapMode::WordChar);

        let prev_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        prev_scroll.style_context().add_class("dump-preview-wrap");
        prev_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        prev_scroll.set_shadow_type(gtk::ShadowType::None);
        prev_scroll.set_propagate_natural_height(false);
        prev_scroll.set_propagate_natural_width(false);
        prev_scroll.set_size_request(-1, 64);
        prev_scroll.add(&preview_tv);
        attach_scroll_fade(&prev_scroll, 16.0, 18.0, 2.0, (29.0, 30.0, 32.0));
        prev_grp.pack_start(&prev_scroll, true, true, 0);

        let img_note = gtk::Label::new(None);
        img_note.style_context().add_class("meta-label");
        img_note.set_xalign(0.0);
        img_note.set_line_wrap(true);
        img_note.set_no_show_all(true);
        prev_grp.pack_start(&img_note, false, false, 0);
        lay.pack_start(&prev_grp, true, true, 0);

        // Action CTA 2-row grid
        let act_wrap = gtk::Box::new(gtk::Orientation::Vertical, 7);
        act_wrap.set_margin_top(2);

        let act_top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let paste_btn = gtk::Button::with_label("Paste All");
        paste_btn.style_context().add_class("primary-btn");
        paste_btn.set_relief(gtk::ReliefStyle::None);
        paste_btn.set_can_focus(false);
        paste_btn.set_size_request(-1, 34);
        let bolt = svg_gtk_image("bolt", ACCENT_TEXT, 14);
        paste_btn.set_image(Some(&bolt));
        paste_btn.set_always_show_image(true);
        set_pointer_cursor(&paste_btn);

        let copy_btn = gtk::Button::with_label("Copy All");
        copy_btn.style_context().add_class("secondary-btn");
        copy_btn.set_relief(gtk::ReliefStyle::None);
        copy_btn.set_can_focus(false);
        copy_btn.set_size_request(-1, 34);
        let copy_ico = svg_gtk_image("copy", "#F2F2F5", 14);
        copy_btn.set_image(Some(&copy_ico));
        copy_btn.set_always_show_image(true);
        set_pointer_cursor(&copy_btn);

        act_top.pack_start(&paste_btn, true, true, 0);
        act_top.pack_start(&copy_btn, false, false, 0);
        act_wrap.pack_start(&act_top, false, false, 0);

        let act_bot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        act_bot.set_homogeneous(true);
        let queue_btn = gtk::Button::with_label("Queue 1×1");
        queue_btn.style_context().add_class("secondary-btn");
        queue_btn.set_relief(gtk::ReliefStyle::None);
        queue_btn.set_can_focus(false);
        queue_btn.set_size_request(-1, 32);
        let q_ico = svg_gtk_image("dump", "#F2F2F5", 14);
        queue_btn.set_image(Some(&q_ico));
        queue_btn.set_always_show_image(true);
        queue_btn.set_tooltip_text(Some(
            "Load items into FIFO Paste Queue — Win+Alt+V pastes them one field at a time",
        ));
        set_pointer_cursor(&queue_btn);

        let export_btn = gtk::Button::with_label("Export");
        export_btn.style_context().add_class("secondary-btn");
        export_btn.set_relief(gtk::ReliefStyle::None);
        export_btn.set_can_focus(false);
        export_btn.set_size_request(-1, 32);
        let dl_ico = svg_gtk_image("download", "#F2F2F5", 14);
        export_btn.set_image(Some(&dl_ico));
        export_btn.set_always_show_image(true);
        set_pointer_cursor(&export_btn);

        act_bot.pack_start(&queue_btn, true, true, 0);
        act_bot.pack_start(&export_btn, true, true, 0);
        act_wrap.pack_start(&act_bot, false, false, 0);
        lay.pack_start(&act_wrap, false, false, 0);

        let scope_btns = Rc::new(scope_btns);
        let order_btns = Rc::new(order_btns);
        let sep_btns = Rc::new(sep_btns);

        let drawer = Self {
            widget: lay,
            config,
            callbacks,
            hotkey_tip,
            scope_btns: Rc::clone(&scope_btns),
            order_btns: Rc::clone(&order_btns),
            sep_btns: Rc::clone(&sep_btns),
            custom_sep: custom_sep.clone(),
            stats_lbl,
            preview_buf,
            img_note,
            paste_btn: paste_btn.clone(),
            copy_btn: copy_btn.clone(),
            queue_btn: queue_btn.clone(),
            export_btn: export_btn.clone(),
            state: Rc::new(RefCell::new(DumpState {
                scope: init_scope,
                order: init_order,
                separator: init_sep,
                current_text: String::new(),
                current_count: 0,
                current_ordered_texts: Vec::new(),
                syncing: false,
            })),
        };

        for (k, btn) in scope_btns.iter() {
            let d = drawer.clone();
            let key = k.clone();
            btn.connect_clicked(move |_| d.set_scope(&key));
        }
        for (k, btn) in order_btns.iter() {
            let d = drawer.clone();
            let key = k.clone();
            btn.connect_clicked(move |_| d.set_order(&key));
        }
        for (val, btn) in sep_btns.iter() {
            let d = drawer.clone();
            let s = val.clone();
            btn.connect_clicked(move |_| d.set_preset_sep(&s));
        }
        {
            let d = drawer.clone();
            custom_sep.connect_changed(move |entry| {
                if d.state.borrow().syncing {
                    return;
                }
                let sep = decode_escape_separator(&entry.text());
                d.state.borrow_mut().separator = sep;
                d.sync_chip_states();
                d.recompute_preview();
                d.emit_prefs();
            });
        }
        {
            let d = drawer.clone();
            paste_btn.connect_clicked(move |_| d.trigger_paste_all());
        }
        {
            let d = drawer.clone();
            copy_btn.connect_clicked(move |_| d.trigger_copy_all());
        }
        {
            let d = drawer.clone();
            queue_btn.connect_clicked(move |_| d.trigger_queue_all());
        }
        {
            let d = drawer.clone();
            export_btn.connect_clicked(move |_| {
                let st = d.state.borrow();
                (d.callbacks.on_export)(
                    st.scope.clone(),
                    st.separator.clone(),
                    st.order.clone(),
                );
            });
        }

        drawer
    }

    pub fn refresh(&self, selected_count: usize, force_scope: Option<&str>) {
        {
            let mut st = self.state.borrow_mut();
            if let Some(fs) = force_scope {
                st.scope = fs.to_string();
            } else if st.scope == "selected" && selected_count == 0 {
                st.scope = "all".to_string();
            }
        }
        let hk_lbl = format_hotkey_label(&self.config.borrow().dump_hotkey);
        self.hotkey_tip.set_text(&format!(
            "Tip: Press {hk_lbl} in any app (Discord, terminal, browser) to paste this instantly without opening ClipFloat."
        ));
        if let Some(sel_btn) = self.scope_btns.get("selected") {
            sel_btn.set_label(&if selected_count > 0 {
                format!("Selected ({selected_count})")
            } else {
                "Selected".to_string()
            });
            sel_btn.set_sensitive(selected_count > 0);
        }
        let sep_snapshot = self.state.borrow().separator.clone();
        self.state.borrow_mut().syncing = true;
        self.custom_sep
            .set_text(&encode_escape_separator(&sep_snapshot));
        self.custom_sep.select_region(0, 0);
        self.state.borrow_mut().syncing = false;
        self.sync_chip_states();
        self.recompute_preview();
    }

    fn sync_chip_states(&self) {
        let st = self.state.borrow();
        for (k, btn) in self.scope_btns.iter() {
            let sc = btn.style_context();
            if *k == st.scope {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
        for (k, btn) in self.order_btns.iter() {
            let sc = btn.style_context();
            if *k == st.order {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
        for (val, btn) in self.sep_btns.iter() {
            let sc = btn.style_context();
            if *val == st.separator {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
    }

    fn emit_prefs(&self) {
        let st = self.state.borrow();
        (self.callbacks.on_prefs_changed)(
            st.scope.clone(),
            st.separator.clone(),
            st.order.clone(),
        );
    }

    fn set_scope(&self, scope: &str) {
        self.state.borrow_mut().scope = scope.to_string();
        self.sync_chip_states();
        self.recompute_preview();
        self.emit_prefs();
    }

    fn set_order(&self, order: &str) {
        self.state.borrow_mut().order = order.to_string();
        self.sync_chip_states();
        self.recompute_preview();
        self.emit_prefs();
    }

    fn set_preset_sep(&self, sep: &str) {
        {
            let mut st = self.state.borrow_mut();
            st.separator = sep.to_string();
            st.syncing = true;
        }
        self.custom_sep.set_text(&encode_escape_separator(sep));
        self.state.borrow_mut().syncing = false;
        self.sync_chip_states();
        self.recompute_preview();
        self.emit_prefs();
    }

    fn recompute_preview(&self) {
        let (scope, sep, order) = {
            let st = self.state.borrow();
            (st.scope.clone(), st.separator.clone(), st.order.clone())
        };
        let items = (self.callbacks.items_provider)(&scope);
        let (joined, text_count) = format_dump_text(&items, &sep, &order);
        let img_count = items.iter().filter(|it| it.item_type == "image").count();

        let mut text_items: Vec<&ClipboardItem> = items
            .iter()
            .filter(|it| it.item_type != "image" && it.text_content.is_some())
            .collect();
        if order == "oldest_first" {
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
        let ordered_texts: Vec<String> = text_items
            .into_iter()
            .filter_map(|it| it.text_content.clone())
            .collect();

        if text_count == 0 {
            self.preview_buf.set_text("(No text items in this scope)");
        } else if joined.chars().count() > 4000 {
            let mut snippet: String = joined.chars().take(4000).collect();
            snippet.push_str("\n… (preview truncated)");
            self.preview_buf.set_text(&snippet);
        } else {
            self.preview_buf.set_text(&joined);
        }

        self.stats_lbl.set_text(&format!(
            "{text_count} text items · {} chars",
            format_commas(joined.chars().count())
        ));
        if img_count > 0 {
            self.img_note.set_text(&format!(
                "Note: {img_count} image(s) skipped — use Export to save images too."
            ));
            self.img_note.set_visible(true);
        } else {
            self.img_note.set_visible(false);
        }

        let has_text = text_count > 0;
        self.paste_btn.set_sensitive(has_text);
        self.copy_btn.set_sensitive(has_text);
        self.queue_btn.set_sensitive(has_text);
        self.export_btn.set_sensitive(!items.is_empty());

        let mut st = self.state.borrow_mut();
        st.current_text = joined;
        st.current_count = text_count;
        st.current_ordered_texts = ordered_texts;
    }

    pub fn trigger_paste_all(&self) {
        let (txt, cnt) = {
            let st = self.state.borrow();
            (st.current_text.clone(), st.current_count)
        };
        if cnt > 0 {
            (self.callbacks.on_paste_all)(txt, cnt);
        }
    }

    pub fn trigger_copy_all(&self) {
        let (txt, cnt) = {
            let st = self.state.borrow();
            (st.current_text.clone(), st.current_count)
        };
        if cnt > 0 {
            (self.callbacks.on_copy_all)(txt, cnt);
        }
    }

    pub fn trigger_queue_all(&self) {
        let texts = self.state.borrow().current_ordered_texts.clone();
        if !texts.is_empty() {
            (self.callbacks.on_queue_all)(texts);
        }
    }

    pub fn clear_buffers(&self) {
        let mut st = self.state.borrow_mut();
        st.current_text.clear();
        st.current_count = 0;
        st.current_ordered_texts.clear();
        self.preview_buf.set_text("");
    }
}

// ── SettingsDrawer ──────────────────────────────────────────────────────

#[derive(Clone)]
pub struct SettingsDrawerCallbacks {
    pub on_back: Rc<dyn Fn()>,
    pub on_config_updated: Rc<dyn Fn()>,
    pub on_gif_config_updated: Rc<dyn Fn()>,
    pub on_opacity_preview: Rc<dyn Fn(f64)>,
    pub on_hotkey_apply: Rc<dyn Fn(String)>,
    pub on_dump_hotkey_apply: Rc<dyn Fn(String)>,
    pub on_clear_unpinned: Rc<dyn Fn()>,
    pub on_clear_all: Rc<dyn Fn()>,
    pub on_restart_after_update: Rc<dyn Fn()>,
    pub on_update_badge_changed: Rc<dyn Fn(bool)>,
    pub on_auto_update_enabled: Rc<dyn Fn()>,
    pub on_uninstall_requested: Rc<dyn Fn()>,
    pub on_child_popup_toggled: Rc<dyn Fn(bool)>,
}

struct SettingsState {
    syncing: bool,
    confirm_clear_all: bool,
    pending_remote_sha: String,
    update_busy: bool,
    limit_dragging: bool,
    pin_dragging: bool,
    opacity_save_gen: u64,
    limit_commit_gen: u64,
    ignored_save_gen: u64,
    gif_key_save_gen: u64,
}

#[derive(Clone)]
pub struct SettingsDrawer {
    pub widget: gtk::Box,
    config: Rc<RefCell<ClipFloatConfig>>,
    callbacks: SettingsDrawerCallbacks,
    usage_lbl: gtk::Label,
    limit_slider: gtk::Scale,
    limit_spin: gtk::SpinButton,
    preset_btns: Rc<Vec<(i64, gtk::Button)>>,
    pin_slider: gtk::Scale,
    pin_spin: gtk::SpinButton,
    pin_preset_btns: Rc<Vec<(i64, gtk::Button)>>,
    protect_pinned: ToggleSwitch,
    hotkey_combo: gtk::ComboBoxText,
    dump_hk_combo: gtk::ComboBoxText,
    max_item_spin: gtk::SpinButton,
    max_cache_spin: gtk::SpinButton,
    max_gif_spin: gtk::SpinButton,
    opacity_slider: gtk::Scale,
    opacity_val_lbl: gtk::Label,
    block_browser_pw: ToggleSwitch,
    anti_screenshot: ToggleSwitch,
    auto_clear_idle: ToggleSwitch,
    idle_min_spin: gtk::SpinButton,
    clear_on_lock: ToggleSwitch,
    ignored_edit: gtk::Entry,
    gif_prov_combo: gtk::ComboBoxText,
    gif_key_edit: gtk::Entry,
    auto_paste: ToggleSwitch,
    keep_on_boot: ToggleSwitch,
    dedup: ToggleSwitch,
    persist_x11: ToggleSwitch,
    upd_ver_lbl: gtk::Label,
    upd_status_lbl: gtk::Label,
    check_on_boot: ToggleSwitch,
    auto_update: ToggleSwitch,
    check_upd_btn: gtk::Button,
    apply_upd_btn: gtk::Button,
    clear_all_btn: gtk::Button,
    uninstall_btn: gtk::Button,
    state: Rc<RefCell<SettingsState>>,
}

impl SettingsDrawer {
    pub fn new(config: Rc<RefCell<ClipFloatConfig>>, callbacks: SettingsDrawerCallbacks) -> Self {
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 8);
        outer.set_margin_start(2);
        outer.set_margin_end(2);
        outer.set_margin_top(10);
        outer.set_margin_bottom(6);

        outer.pack_start(
            &build_drawer_header("Settings", Rc::clone(&callbacks.on_back)),
            false,
            false,
            0,
        );

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_shadow_type(gtk::ShadowType::None);
        scroll.set_propagate_natural_height(false);
        scroll.set_propagate_natural_width(false);
        scroll.set_can_focus(false);

        let lay = gtk::Box::new(gtk::Orientation::Vertical, 6);
        lay.set_margin_end(5);
        lay.set_margin_bottom(4);

        let make_section = |title: &str| -> gtk::Box {
            let box_w = gtk::Box::new(gtk::Orientation::Vertical, 5);
            box_w.style_context().add_class("settings-section");
            let lbl = gtk::Label::new(Some(title));
            lbl.style_context().add_class("section-title");
            lbl.set_xalign(0.0);
            box_w.pack_start(&lbl, false, false, 0);
            box_w
        };

        let toggle_row = |label: &str, sw: &ToggleSwitch| -> gtk::Box {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let lbl_ebox = gtk::EventBox::new();
            lbl_ebox.set_visible_window(false);
            lbl_ebox.add_events(
                gdk::EventMask::BUTTON_PRESS_MASK
                    | gdk::EventMask::BUTTON_RELEASE_MASK
                    | gdk::EventMask::LEAVE_NOTIFY_MASK,
            );
            set_pointer_cursor(&lbl_ebox);
            let lbl = gtk::Label::new(Some(label));
            lbl.set_xalign(0.0);
            lbl.set_line_wrap(true);
            lbl_ebox.add(&lbl);

            let pressed = Rc::new(Cell::new(false));
            {
                let pr = Rc::clone(&pressed);
                lbl_ebox.connect_button_press_event(move |_, ev| {
                    if ev.button() == 1 {
                        pr.set(true);
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
            }
            {
                let pr = Rc::clone(&pressed);
                let sw_click = sw.clone();
                lbl_ebox.connect_button_release_event(move |w, ev| {
                    if ev.button() == 1 && pr.replace(false) {
                        let (x, y) = ev.position();
                        let alloc = w.allocation();
                        if x >= 0.0
                            && y >= 0.0
                            && x <= alloc.width() as f64
                            && y <= alloc.height() as f64
                        {
                            sw_click.toggle();
                        }
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
            }
            {
                let pr = Rc::clone(&pressed);
                lbl_ebox.connect_leave_notify_event(move |_, _| {
                    pr.set(false);
                    glib::Propagation::Proceed
                });
            }

            row.pack_start(&lbl_ebox, true, true, 0);
            row.pack_end(&sw.widget, false, false, 0);
            row
        };

        let cfg_snap = config.borrow().clone();

        // ── 1. History & Pin Limits ──
        let sec_limit = make_section("HISTORY & PIN LIMITS");
        let usage_lbl = gtk::Label::new(None);
        usage_lbl.style_context().add_class("meta-label");
        usage_lbl.set_xalign(0.0);
        usage_lbl.set_line_wrap(true);
        sec_limit.pack_start(&usage_lbl, false, false, 0);

        let lbl_hist = gtk::Label::new(Some("Max unpinned copies (newest always at top):"));
        lbl_hist.style_context().add_class("meta-label");
        lbl_hist.set_xalign(0.0);
        lbl_hist.set_line_wrap(true);
        sec_limit.pack_start(&lbl_hist, false, false, 0);

        let limit_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let limit_slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, 5.0, 500.0, 1.0);
        limit_slider.set_draw_value(false);
        make_scroll_safe(&limit_slider, &scroll);
        let limit_spin = gtk::SpinButton::with_range(5.0, 10000.0, 1.0);
        limit_spin.style_context().add_class("drawer-spin");
        limit_spin.set_size_request(78, 28);
        make_scroll_safe(&limit_spin, &scroll);
        limit_row.pack_start(&limit_slider, true, true, 0);
        limit_row.pack_end(&limit_spin, false, false, 0);
        sec_limit.pack_start(&limit_row, false, false, 0);

        let preset_row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        let mut preset_btns = Vec::new();
        for (val, text) in [(25, "25"), (50, "50"), (100, "100"), (250, "250"), (0, "∞ Unlimited")] {
            let btn = gtk::Button::with_label(text);
            btn.style_context().add_class("chip-btn");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            set_pointer_cursor(&btn);
            preset_row.pack_start(&btn, false, false, 0);
            preset_btns.push((val, btn));
        }
        sec_limit.pack_start(&preset_row, false, false, 0);

        let lbl_pin =
            gtk::Label::new(Some("Max pinned items (protected at bottom over time, default 15):"));
        lbl_pin.style_context().add_class("meta-label");
        lbl_pin.set_xalign(0.0);
        lbl_pin.set_line_wrap(true);
        sec_limit.pack_start(&lbl_pin, false, false, 0);

        let pin_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let pin_slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 100.0, 1.0);
        pin_slider.set_draw_value(false);
        make_scroll_safe(&pin_slider, &scroll);
        let pin_spin = gtk::SpinButton::with_range(1.0, 500.0, 1.0);
        pin_spin.style_context().add_class("drawer-spin");
        pin_spin.set_size_request(78, 28);
        make_scroll_safe(&pin_spin, &scroll);
        pin_row.pack_start(&pin_slider, true, true, 0);
        pin_row.pack_end(&pin_spin, false, false, 0);
        sec_limit.pack_start(&pin_row, false, false, 0);

        let pin_preset_row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        let mut pin_preset_btns = Vec::new();
        for (val, text) in [(5, "5"), (15, "15"), (30, "30"), (50, "50"), (0, "∞ Unlimited")] {
            let btn = gtk::Button::with_label(text);
            btn.style_context().add_class("chip-btn");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            set_pointer_cursor(&btn);
            pin_preset_row.pack_start(&btn, false, false, 0);
            pin_preset_btns.push((val, btn));
        }
        sec_limit.pack_start(&pin_preset_row, false, false, 0);

        let protect_pinned = ToggleSwitch::new(cfg_snap.protect_pinned);
        sec_limit.pack_start(
            &toggle_row("Protect pinned items from limit", &protect_pinned),
            false,
            false,
            0,
        );
        lay.pack_start(&sec_limit, false, false, 0);

        // ── 2. Global Hotkeys ──
        let sec_hk = make_section("GLOBAL HOTKEYS (WORK ANYWHERE)");
        let lbl_pop = gtk::Label::new(Some("Open ClipFloat popup:"));
        lbl_pop.style_context().add_class("meta-label");
        lbl_pop.set_xalign(0.0);
        sec_hk.pack_start(&lbl_pop, false, false, 0);

        let hk_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let hotkey_combo = gtk::ComboBoxText::new();
        hotkey_combo.style_context().add_class("drawer-combo");
        for (binding, label) in AVAILABLE_HOTKEYS {
            hotkey_combo.append(Some(binding), label);
        }
        make_scroll_safe(&hotkey_combo, &scroll);
        attach_combo_popup_guard(&hotkey_combo, Rc::clone(&callbacks.on_child_popup_toggled));
        let apply_hk = gtk::Button::with_label("Apply");
        apply_hk.style_context().add_class("secondary-btn");
        apply_hk.set_relief(gtk::ReliefStyle::None);
        apply_hk.set_can_focus(false);
        set_pointer_cursor(&apply_hk);
        hk_row.pack_start(&hotkey_combo, true, true, 0);
        hk_row.pack_end(&apply_hk, false, false, 0);
        sec_hk.pack_start(&hk_row, false, false, 0);

        let lbl_dump = gtk::Label::new(Some(
            "Instant Dump Everything (no popup — works in Discord, etc.):",
        ));
        lbl_dump.style_context().add_class("meta-label");
        lbl_dump.set_xalign(0.0);
        lbl_dump.set_line_wrap(true);
        sec_hk.pack_start(&lbl_dump, false, false, 0);

        let dhk_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let dump_hk_combo = gtk::ComboBoxText::new();
        dump_hk_combo.style_context().add_class("drawer-combo");
        for (binding, label) in AVAILABLE_DUMP_HOTKEYS {
            dump_hk_combo.append(Some(binding), label);
        }
        make_scroll_safe(&dump_hk_combo, &scroll);
        attach_combo_popup_guard(&dump_hk_combo, Rc::clone(&callbacks.on_child_popup_toggled));
        let apply_dhk = gtk::Button::with_label("Apply");
        apply_dhk.style_context().add_class("secondary-btn");
        apply_dhk.set_relief(gtk::ReliefStyle::None);
        apply_dhk.set_can_focus(false);
        set_pointer_cursor(&apply_dhk);
        dhk_row.pack_start(&dump_hk_combo, true, true, 0);
        dhk_row.pack_end(&apply_dhk, false, false, 0);
        sec_hk.pack_start(&dhk_row, false, false, 0);
        lay.pack_start(&sec_hk, false, false, 0);

        // ── 3. Storage Quota & Appearance ──
        let sec_quota = make_section("STORAGE QUOTA & APPEARANCE");
        let make_spin_row = |title: &str, min: f64, max: f64, step: f64, digits: u32| -> (gtk::Box, gtk::SpinButton) {
            let r = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let l = gtk::Label::new(Some(title));
            l.set_xalign(0.0);
            let sp = gtk::SpinButton::with_range(min, max, step);
            sp.set_digits(digits);
            sp.style_context().add_class("drawer-spin");
            sp.set_size_request(90, 27);
            make_scroll_safe(&sp, &scroll);
            r.pack_start(&l, true, true, 0);
            r.pack_end(&sp, false, false, 0);
            (r, sp)
        };
        let (r_item, max_item_spin) = make_spin_row("Max single item size (MB)", 0.5, 100.0, 1.0, 1);
        let (r_cache, max_cache_spin) = make_spin_row("Max total image cache (MB)", 5.0, 500.0, 10.0, 0);
        let (r_gif, max_gif_spin) = make_spin_row("Max GIF cache (MB)", 10.0, 500.0, 10.0, 0);
        sec_quota.pack_start(&r_item, false, false, 0);
        sec_quota.pack_start(&r_cache, false, false, 0);
        sec_quota.pack_start(&r_gif, false, false, 0);

        let op_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let l_op = gtk::Label::new(Some("Panel Opacity"));
        l_op.set_xalign(0.0);
        let opacity_val_lbl = gtk::Label::new(Some("98%"));
        opacity_val_lbl.style_context().add_class("meta-label");
        op_row.pack_start(&l_op, true, true, 0);
        op_row.pack_end(&opacity_val_lbl, false, false, 0);
        sec_quota.pack_start(&op_row, false, false, 0);

        let opacity_slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, 60.0, 100.0, 1.0);
        opacity_slider.set_draw_value(false);
        make_scroll_safe(&opacity_slider, &scroll);
        sec_quota.pack_start(&opacity_slider, false, false, 0);
        lay.pack_start(&sec_quota, false, false, 0);

        // ── 4. Privacy & Security Shield ──
        let sec_priv = make_section("PRIVACY & SECURITY SHIELD");
        let block_browser_pw = ToggleSwitch::new(cfg_snap.block_browser_passwords);
        sec_priv.pack_start(
            &toggle_row("Never save browser & vault passwords", &block_browser_pw),
            false,
            false,
            0,
        );
        let pw_note = gtk::Label::new(Some(
            "Skips saving passwords from browser vaults, password managers & secret tokens — immediate Ctrl+V paste still works.",
        ));
        pw_note.style_context().add_class("meta-label");
        pw_note.set_xalign(0.0);
        pw_note.set_line_wrap(true);
        sec_priv.pack_start(&pw_note, false, false, 0);

        let anti_screenshot = ToggleSwitch::new(cfg_snap.anti_screenshot);
        sec_priv.pack_start(
            &toggle_row("Anti-Screenshot Shield (auto-hide & mask)", &anti_screenshot),
            false,
            false,
            0,
        );
        let ss_note = gtk::Label::new(Some(
            "Hides/masks ClipFloat on PrintScreen, capture tools & focus loss. Note: Linux X11 & root/sudo have kernel screen access no user-space app can block.",
        ));
        ss_note.style_context().add_class("meta-label");
        ss_note.set_xalign(0.0);
        ss_note.set_line_wrap(true);
        sec_priv.pack_start(&ss_note, false, false, 0);

        let auto_clear_idle = ToggleSwitch::new(cfg_snap.auto_clear_unpinned_enabled);
        sec_priv.pack_start(
            &toggle_row("Auto-clear unpinned after inactivity", &auto_clear_idle),
            false,
            false,
            0,
        );

        let (idle_row, idle_min_spin) =
            make_spin_row("Inactivity timeout (minutes)", 1.0, 480.0, 1.0, 0);
        sec_priv.pack_start(&idle_row, false, false, 0);

        let clear_on_lock = ToggleSwitch::new(cfg_snap.clear_unpinned_on_lock);
        sec_priv.pack_start(
            &toggle_row("Clear unpinned when screen locks", &clear_on_lock),
            false,
            false,
            0,
        );
        lay.pack_start(&sec_priv, false, false, 0);

        // ── 5. Ignored Apps ──
        let sec_ign = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        sec_ign.style_context().add_class("settings-section");
        let ign_lbl = gtk::Label::new(Some("Ignored apps (comma-separated):"));
        let ignored_edit = gtk::Entry::new();
        ignored_edit.style_context().add_class("drawer-input");
        ignored_edit.set_width_chars(1);
        attach_entry_popup_guard(&ignored_edit, Rc::clone(&callbacks.on_child_popup_toggled));
        sec_ign.pack_start(&ign_lbl, false, false, 0);
        sec_ign.pack_start(&ignored_edit, true, true, 0);
        lay.pack_start(&sec_ign, false, false, 0);

        // ── 6. GIF Live Search (Optional API key) ──
        let sec_gif = make_section("GIF LIVE SEARCH (OPTIONAL API KEY)");
        let g_hint = gtk::Label::new(Some(
            "Keyless live GIF search & 50 MB cache work out of the box. Optionally add your own KLIPY or GIPHY key:",
        ));
        g_hint.style_context().add_class("meta-label");
        g_hint.set_xalign(0.0);
        g_hint.set_line_wrap(true);
        sec_gif.pack_start(&g_hint, false, false, 0);

        let gif_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let gif_prov_combo = gtk::ComboBoxText::new();
        gif_prov_combo.style_context().add_class("drawer-combo");
        gif_prov_combo.append(Some("klipy"), "KLIPY (Free Tenor alternative)");
        gif_prov_combo.append(Some("giphy"), "GIPHY (Free beta key)");
        make_scroll_safe(&gif_prov_combo, &scroll);
        attach_combo_popup_guard(&gif_prov_combo, Rc::clone(&callbacks.on_child_popup_toggled));

        let gif_key_edit = gtk::Entry::new();
        gif_key_edit.style_context().add_class("drawer-input");
        gif_key_edit.set_width_chars(1);
        gif_key_edit.set_placeholder_text(Some("Optional API key…"));
        gif_key_edit.set_visibility(false);
        attach_entry_popup_guard(&gif_key_edit, Rc::clone(&callbacks.on_child_popup_toggled));
        gif_row.pack_start(&gif_prov_combo, true, true, 0);
        gif_row.pack_start(&gif_key_edit, true, true, 0);
        sec_gif.pack_start(&gif_row, false, false, 0);
        lay.pack_start(&sec_gif, false, false, 0);

        // ── 7. Behavior ──
        let sec_beh = make_section("BEHAVIOR");
        let auto_paste = ToggleSwitch::new(cfg_snap.auto_paste);
        let keep_on_boot = ToggleSwitch::new(!cfg_snap.clear_unpinned_on_boot);
        let dedup = ToggleSwitch::new(cfg_snap.deduplicate);
        let persist_x11 = ToggleSwitch::new(cfg_snap.enable_x11_persistence);
        sec_beh.pack_start(
            &toggle_row("Auto-paste on click / Enter (terminal-aware)", &auto_paste),
            false,
            false,
            0,
        );
        sec_beh.pack_start(
            &toggle_row("Keep unpinned history across reboots", &keep_on_boot),
            false,
            false,
            0,
        );
        sec_beh.pack_start(
            &toggle_row("Deduplicate & bump repeats to top", &dedup),
            false,
            false,
            0,
        );
        sec_beh.pack_start(
            &toggle_row("Keep clipboard alive when source app closes", &persist_x11),
            false,
            false,
            0,
        );
        lay.pack_start(&sec_beh, false, false, 0);

        // ── 8. App Updates & Cleanup ──
        let sec_upd = make_section("APP UPDATES (GITHUB HTTPS)");
        let ver_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let upd_ver_lbl = gtk::Label::new(None);
        upd_ver_lbl.style_context().add_class("meta-label");
        upd_ver_lbl.set_xalign(0.0);
        let upd_status_lbl = gtk::Label::new(Some("HTTPS · No SSH required"));
        upd_status_lbl.style_context().add_class("meta-label");
        ver_row.pack_start(&upd_ver_lbl, true, true, 0);
        ver_row.pack_end(&upd_status_lbl, false, false, 0);
        sec_upd.pack_start(&ver_row, false, false, 0);

        let check_on_boot = ToggleSwitch::new(cfg_snap.auto_check_updates_on_boot);
        let auto_update = ToggleSwitch::new(cfg_snap.auto_update);
        sec_upd.pack_start(
            &toggle_row("Check for updates on login & reboot", &check_on_boot),
            false,
            false,
            0,
        );
        sec_upd.pack_start(
            &toggle_row("Auto-install updates automatically", &auto_update),
            false,
            false,
            0,
        );

        let upd_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        upd_btns.set_homogeneous(true);
        let check_upd_btn = gtk::Button::with_label("Check for Updates");
        check_upd_btn.style_context().add_class("secondary-btn");
        check_upd_btn.set_relief(gtk::ReliefStyle::None);
        check_upd_btn.set_can_focus(false);
        check_upd_btn.set_size_request(-1, 30);
        set_pointer_cursor(&check_upd_btn);

        let apply_upd_btn = gtk::Button::with_label("Install Update");
        apply_upd_btn.style_context().add_class("white-btn");
        apply_upd_btn.set_relief(gtk::ReliefStyle::None);
        apply_upd_btn.set_can_focus(false);
        apply_upd_btn.set_size_request(-1, 30);
        set_pointer_cursor(&apply_upd_btn);
        upd_btns.pack_start(&check_upd_btn, true, true, 0);
        upd_btns.pack_start(&apply_upd_btn, true, true, 0);
        sec_upd.pack_start(&upd_btns, false, false, 0);

        let danger_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        danger_row.set_homogeneous(true);
        let btn_unp = gtk::Button::with_label("Clear Unpinned");
        btn_unp.style_context().add_class("danger-btn");
        btn_unp.set_relief(gtk::ReliefStyle::None);
        btn_unp.set_can_focus(false);
        btn_unp.set_size_request(-1, 30);
        set_pointer_cursor(&btn_unp);

        let clear_all_btn = gtk::Button::with_label("Clear All History");
        clear_all_btn.style_context().add_class("danger-btn");
        clear_all_btn.set_relief(gtk::ReliefStyle::None);
        clear_all_btn.set_can_focus(false);
        clear_all_btn.set_size_request(-1, 30);
        set_pointer_cursor(&clear_all_btn);
        danger_row.pack_start(&btn_unp, true, true, 0);
        danger_row.pack_start(&clear_all_btn, true, true, 0);
        sec_upd.pack_start(&danger_row, false, false, 0);
        lay.pack_start(&sec_upd, false, false, 0);

        // ── 9. About & GitHub ──
        let sec_about = make_section("ABOUT");
        let about_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let about_name = gtk::Label::new(Some(&format!("ClipFloat v{APP_VERSION}")));
        about_name.style_context().add_class("card-bold");
        let about_lic = gtk::Label::new(Some("MIT License · User-space Linux · Rust"));
        about_lic.style_context().add_class("meta-label");
        about_hdr.pack_start(&about_name, false, false, 0);
        about_hdr.pack_end(&about_lic, false, false, 0);
        sec_about.pack_start(&about_hdr, false, false, 0);

        let about_desc = gtk::Label::new(Some(
            "Floating Liquid-Graphite clipboard & expression panel — pure Rust, zero sudo, privacy-first.",
        ));
        about_desc.style_context().add_class("meta-label");
        about_desc.set_xalign(0.0);
        about_desc.set_line_wrap(true);
        sec_about.pack_start(&about_desc, false, false, 0);

        let gh_btn = gtk::Button::with_label(&format!("  GitHub  ·  {APP_REPO}  ↗"));
        gh_btn.style_context().add_class("secondary-btn");
        gh_btn.set_relief(gtk::ReliefStyle::None);
        gh_btn.set_can_focus(false);
        gh_btn.set_size_request(-1, 32);
        let gh_ico = svg_gtk_image("github", "#F4F4F6", 15);
        gh_btn.set_image(Some(&gh_ico));
        gh_btn.set_always_show_image(true);
        gh_btn.set_tooltip_text(Some(&format!("Open https://github.com/{APP_REPO}")));
        set_pointer_cursor(&gh_btn);
        gh_btn.connect_clicked(|_| open_url_external(&format!("https://github.com/{APP_REPO}")));
        sec_about.pack_start(&gh_btn, false, false, 0);
        lay.pack_start(&sec_about, false, false, 0);

        // ── 10. Uninstall ──
        let sec_uninst = make_section("UNINSTALL");
        let uninst_desc = gtk::Label::new(Some(
            "Stops ClipFloat and removes ~/.ClipFloat (binaries, history, caches, config), ~/.local/bin symlinks, autostart entry, IPC socket, and desktop hotkeys (source repositories are never touched).",
        ));
        uninst_desc.style_context().add_class("meta-label");
        uninst_desc.set_xalign(0.0);
        uninst_desc.set_line_wrap(true);
        sec_uninst.pack_start(&uninst_desc, false, false, 0);

        let uninstall_btn = gtk::Button::with_label("Uninstall ClipFloat...");
        uninstall_btn.style_context().add_class("danger-btn");
        uninstall_btn.set_relief(gtk::ReliefStyle::None);
        uninstall_btn.set_can_focus(false);
        uninstall_btn.set_size_request(-1, 32);
        set_pointer_cursor(&uninstall_btn);
        sec_uninst.pack_start(&uninstall_btn, false, false, 0);
        lay.pack_start(&sec_uninst, false, false, 0);

        scroll.add(&lay);
        outer.pack_start(&scroll, true, true, 0);

        let preset_btns = Rc::new(preset_btns);
        let pin_preset_btns = Rc::new(pin_preset_btns);

        let drawer = Self {
            widget: outer,
            config,
            callbacks,
            usage_lbl,
            limit_slider: limit_slider.clone(),
            limit_spin: limit_spin.clone(),
            preset_btns: Rc::clone(&preset_btns),
            pin_slider: pin_slider.clone(),
            pin_spin: pin_spin.clone(),
            pin_preset_btns: Rc::clone(&pin_preset_btns),
            protect_pinned: protect_pinned.clone(),
            hotkey_combo: hotkey_combo.clone(),
            dump_hk_combo: dump_hk_combo.clone(),
            max_item_spin: max_item_spin.clone(),
            max_cache_spin: max_cache_spin.clone(),
            max_gif_spin: max_gif_spin.clone(),
            opacity_slider: opacity_slider.clone(),
            opacity_val_lbl,
            block_browser_pw: block_browser_pw.clone(),
            anti_screenshot: anti_screenshot.clone(),
            auto_clear_idle: auto_clear_idle.clone(),
            idle_min_spin: idle_min_spin.clone(),
            clear_on_lock: clear_on_lock.clone(),
            ignored_edit: ignored_edit.clone(),
            gif_prov_combo: gif_prov_combo.clone(),
            gif_key_edit: gif_key_edit.clone(),
            auto_paste: auto_paste.clone(),
            keep_on_boot: keep_on_boot.clone(),
            dedup: dedup.clone(),
            persist_x11: persist_x11.clone(),
            upd_ver_lbl,
            upd_status_lbl,
            check_on_boot: check_on_boot.clone(),
            auto_update: auto_update.clone(),
            check_upd_btn: check_upd_btn.clone(),
            apply_upd_btn: apply_upd_btn.clone(),
            clear_all_btn: clear_all_btn.clone(),
            uninstall_btn: uninstall_btn.clone(),
            state: Rc::new(RefCell::new(SettingsState {
                syncing: false,
                confirm_clear_all: false,
                pending_remote_sha: String::new(),
                update_busy: false,
                limit_dragging: false,
                pin_dragging: false,
                opacity_save_gen: 0,
                limit_commit_gen: 0,
                ignored_save_gen: 0,
                gif_key_save_gen: 0,
            })),
        };

        // Wire non-destructive limit sliders & spinboxes
        {
            let st = Rc::clone(&drawer.state);
            limit_slider.connect_button_press_event(move |_, _| {
                st.borrow_mut().limit_dragging = true;
                glib::Propagation::Proceed
            });
        }
        {
            let d = drawer.clone();
            limit_slider.connect_button_release_event(move |_, _| {
                d.state.borrow_mut().limit_dragging = false;
                d.commit_limit_change();
                glib::Propagation::Proceed
            });
        }
        {
            let d = drawer.clone();
            limit_slider.connect_value_changed(move |sc| {
                if d.state.borrow().syncing {
                    return;
                }
                let val = sc.value().round() as i64;
                d.state.borrow_mut().syncing = true;
                d.limit_spin.set_value(val as f64);
                d.state.borrow_mut().syncing = false;
                d.config.borrow_mut().max_history = val;
                d.sync_preset_chips();
                if !d.state.borrow().limit_dragging {
                    d.schedule_limit_commit();
                }
            });
        }
        {
            let d = drawer.clone();
            limit_spin.connect_value_changed(move |sp| {
                if d.state.borrow().syncing {
                    return;
                }
                let val = sp.value().round() as i64;
                d.state.borrow_mut().syncing = true;
                d.limit_slider.set_value((val.min(500)) as f64);
                d.state.borrow_mut().syncing = false;
                d.config.borrow_mut().max_history = val;
                d.sync_preset_chips();
                d.commit_limit_change();
            });
        }
        for (val, btn) in preset_btns.iter() {
            let d = drawer.clone();
            let v = *val;
            btn.connect_clicked(move |_| d.apply_limit_preset(v));
        }

        // Pin limits
        {
            let st = Rc::clone(&drawer.state);
            pin_slider.connect_button_press_event(move |_, _| {
                st.borrow_mut().pin_dragging = true;
                glib::Propagation::Proceed
            });
        }
        {
            let d = drawer.clone();
            pin_slider.connect_button_release_event(move |_, _| {
                d.state.borrow_mut().pin_dragging = false;
                d.commit_limit_change();
                glib::Propagation::Proceed
            });
        }
        {
            let d = drawer.clone();
            pin_slider.connect_value_changed(move |sc| {
                if d.state.borrow().syncing {
                    return;
                }
                let val = sc.value().round() as i64;
                d.state.borrow_mut().syncing = true;
                d.pin_spin.set_value(val as f64);
                d.state.borrow_mut().syncing = false;
                d.config.borrow_mut().max_pinned = val;
                d.sync_pin_preset_chips();
                if !d.state.borrow().pin_dragging {
                    d.schedule_limit_commit();
                }
            });
        }
        {
            let d = drawer.clone();
            pin_spin.connect_value_changed(move |sp| {
                if d.state.borrow().syncing {
                    return;
                }
                let val = sp.value().round() as i64;
                d.state.borrow_mut().syncing = true;
                d.pin_slider.set_value((val.min(100)) as f64);
                d.state.borrow_mut().syncing = false;
                d.config.borrow_mut().max_pinned = val;
                d.sync_pin_preset_chips();
                d.commit_limit_change();
            });
        }
        for (val, btn) in pin_preset_btns.iter() {
            let d = drawer.clone();
            let v = *val;
            btn.connect_clicked(move |_| d.apply_pin_preset(v));
        }

        // Hotkeys
        {
            let d = drawer.clone();
            apply_hk.connect_clicked(move |_| {
                if let Some(id) = d.hotkey_combo.active_id() {
                    let b = id.to_string();
                    {
                        let mut cfg = d.config.borrow_mut();
                        cfg.hotkey = b.clone();
                        let _ = cfg.save();
                    }
                    (d.callbacks.on_hotkey_apply)(b);
                }
            });
        }
        {
            let d = drawer.clone();
            apply_dhk.connect_clicked(move |_| {
                if let Some(id) = d.dump_hk_combo.active_id() {
                    let b = id.to_string();
                    {
                        let mut cfg = d.config.borrow_mut();
                        cfg.dump_hotkey = b.clone();
                        let _ = cfg.save();
                    }
                    (d.callbacks.on_dump_hotkey_apply)(b);
                }
            });
        }

        // Quota & Opacity
        for sp in [&max_item_spin, &max_cache_spin, &max_gif_spin] {
            let d = drawer.clone();
            sp.connect_value_changed(move |_| {
                if d.state.borrow().syncing {
                    return;
                }
                {
                    let mut cfg = d.config.borrow_mut();
                    cfg.max_item_size_mb = d.max_item_spin.value();
                    cfg.max_image_cache_mb = d.max_cache_spin.value();
                    cfg.max_gif_cache_mb = d.max_gif_spin.value();
                    let _ = cfg.save();
                }
                (d.callbacks.on_config_updated)();
            });
        }
        {
            let d = drawer.clone();
            opacity_slider.connect_value_changed(move |sc| {
                if d.state.borrow().syncing {
                    return;
                }
                let pct = sc.value().round() as i32;
                d.opacity_val_lbl.set_text(&format!("{pct}%"));
                let val = (pct as f64) / 100.0;
                d.config.borrow_mut().window_opacity = val;
                (d.callbacks.on_opacity_preview)(val);
                let gen = {
                    let mut st = d.state.borrow_mut();
                    st.opacity_save_gen = st.opacity_save_gen.wrapping_add(1);
                    st.opacity_save_gen
                };
                let d2 = d.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(220), move || {
                    if d2.state.borrow().opacity_save_gen == gen {
                        let _ = d2.config.borrow_mut().save();
                    }
                });
            });
        }

        // Idle timeout
        {
            let d = drawer.clone();
            idle_min_spin.connect_value_changed(move |sp| {
                if d.state.borrow().syncing {
                    return;
                }
                {
                    let mut cfg = d.config.borrow_mut();
                    cfg.auto_clear_unpinned_minutes = sp.value().round() as i64;
                    let _ = cfg.save();
                }
                (d.callbacks.on_config_updated)();
            });
        }

        // Ignored apps (debounced live auto-save + Enter + focus-out, dirty-checked)
        {
            let d = drawer.clone();
            ignored_edit.connect_changed(move |_| {
                if d.state.borrow().syncing {
                    return;
                }
                let gen = {
                    let mut st = d.state.borrow_mut();
                    st.ignored_save_gen = st.ignored_save_gen.wrapping_add(1);
                    st.ignored_save_gen
                };
                let d_deb = d.clone();
                glib::timeout_add_local_once(Duration::from_millis(450), move || {
                    if d_deb.state.borrow().ignored_save_gen == gen {
                        d_deb.save_ignored_apps();
                    }
                });
            });
            let d1 = drawer.clone();
            ignored_edit.connect_activate(move |_| d1.save_ignored_apps());
            let d2 = drawer.clone();
            ignored_edit.connect_focus_out_event(move |_, _| {
                d2.save_ignored_apps();
                glib::Propagation::Proceed
            });
        }

        // GIF API (debounced live auto-save + provider change + Enter + focus-out, dirty-checked)
        {
            let d = drawer.clone();
            gif_prov_combo.connect_changed(move |_| d.save_gif_config());
            let d1 = drawer.clone();
            gif_key_edit.connect_changed(move |_| {
                if d1.state.borrow().syncing {
                    return;
                }
                let gen = {
                    let mut st = d1.state.borrow_mut();
                    st.gif_key_save_gen = st.gif_key_save_gen.wrapping_add(1);
                    st.gif_key_save_gen
                };
                let d_deb = d1.clone();
                glib::timeout_add_local_once(Duration::from_millis(450), move || {
                    if d_deb.state.borrow().gif_key_save_gen == gen {
                        d_deb.save_gif_config();
                    }
                });
            });
            let d2 = drawer.clone();
            gif_key_edit.connect_activate(move |_| d2.save_gif_config());
            let d3 = drawer.clone();
            gif_key_edit.connect_focus_out_event(move |_, _| {
                d3.save_gif_config();
                glib::Propagation::Proceed
            });
        }

        // All ToggleSwitches
        for sw in [
            &protect_pinned,
            &block_browser_pw,
            &anti_screenshot,
            &auto_clear_idle,
            &clear_on_lock,
            &auto_paste,
            &keep_on_boot,
            &dedup,
            &persist_x11,
            &check_on_boot,
            &auto_update,
        ] {
            let d = drawer.clone();
            sw.connect_toggled(move |_| d.on_toggle_changed());
        }

        // Updates & Danger cleanup
        {
            let d = drawer.clone();
            check_upd_btn.connect_clicked(move |_| d.trigger_check_updates());
        }
        {
            let d = drawer.clone();
            apply_upd_btn.connect_clicked(move |_| d.trigger_apply_update());
        }
        {
            let cb = Rc::clone(&drawer.callbacks.on_clear_unpinned);
            btn_unp.connect_clicked(move |_| cb());
        }
        {
            let d = drawer.clone();
            clear_all_btn.connect_clicked(move |_| {
                let confirmed = {
                    let mut st = d.state.borrow_mut();
                    if !st.confirm_clear_all {
                        st.confirm_clear_all = true;
                        false
                    } else {
                        st.confirm_clear_all = false;
                        true
                    }
                };
                if !confirmed {
                    d.clear_all_btn.set_label("Confirm Wipe All?");
                } else {
                    d.clear_all_btn.set_label("Clear All History");
                    (d.callbacks.on_clear_all)();
                }
            });
        }
        {
            let cb = Rc::clone(&drawer.callbacks.on_uninstall_requested);
            uninstall_btn.connect_clicked(move |_| cb());
        }

        drawer
    }

    pub fn uninstall_btn(&self) -> gtk::Button {
        self.uninstall_btn.clone()
    }

    /// Cancel any debounced background save timers (e.g. before uninstalling so config.json
    /// cannot be recreated after deletion).
    pub fn cancel_pending_saves(&self) {
        let mut st = self.state.borrow_mut();
        st.opacity_save_gen = st.opacity_save_gen.wrapping_add(1);
        st.limit_commit_gen = st.limit_commit_gen.wrapping_add(1);
        st.ignored_save_gen = st.ignored_save_gen.wrapping_add(1);
        st.gif_key_save_gen = st.gif_key_save_gen.wrapping_add(1);
    }

    /// Update only the storage usage summary label without clobbering unapplied combos or typed text.
    pub fn update_usage_only(&self, unpinned: usize, pinned: usize, img_bytes: u64) {
        let cfg = self.config.borrow();
        let lim_str = if cfg.max_history == 0 {
            "∞".to_string()
        } else {
            cfg.max_history.to_string()
        };
        let pin_str = if cfg.max_pinned == 0 {
            "∞".to_string()
        } else {
            cfg.max_pinned.to_string()
        };
        self.usage_lbl.set_text(&format!(
            "Storing {unpinned} / {lim_str} unpinned · {pinned} / {pin_str} pinned · {} images",
            format_size(img_bytes)
        ));
    }

    /// Commit any typed SpinButton numbers and pending text entries when leaving Settings
    /// (important because Back/header buttons use can_focus=false so entries don't get focus-out).
    pub fn flush_pending_edits(&self) {
        if self.state.borrow().syncing {
            return;
        }
        for sp in [
            &self.limit_spin,
            &self.pin_spin,
            &self.max_item_spin,
            &self.max_cache_spin,
            &self.max_gif_spin,
            &self.idle_min_spin,
        ] {
            if sp.is_sensitive() {
                sp.update();
            }
        }
        self.save_ignored_apps();
        self.save_gif_config();
    }

    pub fn refresh(&self, unpinned: usize, pinned: usize, img_bytes: u64) {
        {
            let mut st = self.state.borrow_mut();
            st.syncing = true;
            st.confirm_clear_all = false;
        }
        self.clear_all_btn.set_label("Clear All History");
        self.update_usage_only(unpinned, pinned, img_bytes);

        let cfg = self.config.borrow().clone();

        let is_unlim = cfg.max_history == 0;
        self.limit_slider.set_sensitive(!is_unlim);
        self.limit_spin.set_sensitive(!is_unlim);
        if !is_unlim {
            self.limit_slider
                .set_value(cfg.max_history.clamp(5, 500) as f64);
            self.limit_spin.set_value(cfg.max_history.max(5) as f64);
        }
        self.sync_preset_chips();

        let pin_unlim = cfg.max_pinned == 0;
        self.pin_slider.set_sensitive(!pin_unlim);
        self.pin_spin.set_sensitive(!pin_unlim);
        if !pin_unlim {
            self.pin_slider
                .set_value(cfg.max_pinned.clamp(1, 100) as f64);
            self.pin_spin.set_value(cfg.max_pinned.max(1) as f64);
        }
        self.sync_pin_preset_chips();

        self.protect_pinned.set_checked(cfg.protect_pinned, false);
        self.auto_paste.set_checked(cfg.auto_paste, false);
        self.keep_on_boot
            .set_checked(!cfg.clear_unpinned_on_boot, false);
        self.dedup.set_checked(cfg.deduplicate, false);
        self.persist_x11
            .set_checked(cfg.enable_x11_persistence, false);
        self.block_browser_pw
            .set_checked(cfg.block_browser_passwords, false);
        self.anti_screenshot.set_checked(cfg.anti_screenshot, false);
        self.auto_clear_idle
            .set_checked(cfg.auto_clear_unpinned_enabled, false);
        self.idle_min_spin
            .set_value(cfg.auto_clear_unpinned_minutes as f64);
        self.idle_min_spin
            .set_sensitive(cfg.auto_clear_unpinned_enabled);
        self.clear_on_lock
            .set_checked(cfg.clear_unpinned_on_lock, false);
        self.check_on_boot
            .set_checked(cfg.auto_check_updates_on_boot, false);
        self.auto_update.set_checked(cfg.auto_update, false);

        self.max_item_spin.set_value(cfg.max_item_size_mb);
        self.max_cache_spin.set_value(cfg.max_image_cache_mb);
        self.max_gif_spin.set_value(cfg.max_gif_cache_mb);

        let pct = (cfg.window_opacity * 100.0).round() as i32;
        self.opacity_slider.set_value(pct as f64);
        self.opacity_val_lbl.set_text(&format!("{pct}%"));

        self.hotkey_combo.set_active_id(Some(&cfg.hotkey));
        self.dump_hk_combo.set_active_id(Some(&cfg.dump_hotkey));
        self.gif_prov_combo.set_active_id(Some(&cfg.gif_provider));
        self.gif_key_edit.set_text(&cfg.gif_api_key);
        self.ignored_edit.set_text(&cfg.ignored_apps.join(", "));

        let (ver, sha) = read_local_version_info();
        let short_sha = if sha.is_empty() {
            "standalone".to_string()
        } else {
            sha.chars().take(7).collect()
        };
        self.upd_ver_lbl
            .set_text(&format!("Installed: ClipFloat v{ver} ({short_sha})"));

        self.state.borrow_mut().syncing = false;
    }

    fn sync_preset_chips(&self) {
        let cur = self.config.borrow().max_history;
        for (val, btn) in self.preset_btns.iter() {
            let sc = btn.style_context();
            if *val == cur {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
    }

    fn sync_pin_preset_chips(&self) {
        let cur = self.config.borrow().max_pinned;
        for (val, btn) in self.pin_preset_btns.iter() {
            let sc = btn.style_context();
            if *val == cur {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
    }

    fn schedule_limit_commit(&self) {
        let gen = {
            let mut st = self.state.borrow_mut();
            st.limit_commit_gen = st.limit_commit_gen.wrapping_add(1);
            st.limit_commit_gen
        };
        let d = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(260), move || {
            if d.state.borrow().limit_commit_gen == gen {
                d.commit_limit_change();
            }
        });
    }

    fn commit_limit_change(&self) {
        let _ = self.config.borrow_mut().save();
        (self.callbacks.on_config_updated)();
    }

    fn apply_limit_preset(&self, val: i64) {
        self.config.borrow_mut().max_history = val;
        let is_unlim = val == 0;
        self.state.borrow_mut().syncing = true;
        self.limit_slider.set_sensitive(!is_unlim);
        self.limit_spin.set_sensitive(!is_unlim);
        if !is_unlim {
            self.limit_slider.set_value((val.min(500)) as f64);
            self.limit_spin.set_value(val as f64);
        }
        self.state.borrow_mut().syncing = false;
        self.sync_preset_chips();
        self.commit_limit_change();
    }

    fn apply_pin_preset(&self, val: i64) {
        self.config.borrow_mut().max_pinned = val;
        let is_unlim = val == 0;
        self.state.borrow_mut().syncing = true;
        self.pin_slider.set_sensitive(!is_unlim);
        self.pin_spin.set_sensitive(!is_unlim);
        if !is_unlim {
            self.pin_slider.set_value((val.min(100)) as f64);
            self.pin_spin.set_value(val as f64);
        }
        self.state.borrow_mut().syncing = false;
        self.sync_pin_preset_chips();
        self.commit_limit_change();
    }

    fn on_toggle_changed(&self) {
        if self.state.borrow().syncing {
            return;
        }
        let became_auto_upd = {
            let mut cfg = self.config.borrow_mut();
            let prev = cfg.auto_update;
            cfg.protect_pinned = self.protect_pinned.is_checked();
            cfg.auto_paste = self.auto_paste.is_checked();
            cfg.clear_unpinned_on_boot = !self.keep_on_boot.is_checked();
            cfg.deduplicate = self.dedup.is_checked();
            cfg.enable_x11_persistence = self.persist_x11.is_checked();
            cfg.block_browser_passwords = self.block_browser_pw.is_checked();
            cfg.anti_screenshot = self.anti_screenshot.is_checked();
            cfg.auto_clear_unpinned_enabled = self.auto_clear_idle.is_checked();
            cfg.clear_unpinned_on_lock = self.clear_on_lock.is_checked();
            cfg.auto_check_updates_on_boot = self.check_on_boot.is_checked();
            cfg.auto_update = self.auto_update.is_checked();
            let _ = cfg.save();
            cfg.auto_update && !prev
        };
        self.idle_min_spin
            .set_sensitive(self.auto_clear_idle.is_checked());
        (self.callbacks.on_config_updated)();
        if became_auto_upd {
            (self.callbacks.on_auto_update_enabled)();
        }
    }

    fn save_ignored_apps(&self) {
        if self.state.borrow().syncing {
            return;
        }
        let raw = self.ignored_edit.text().to_string();
        let apps: Vec<String> = raw
            .split(',')
            .map(|a| a.trim().to_lowercase())
            .filter(|a| !a.is_empty())
            .collect();
        let changed = {
            let mut cfg = self.config.borrow_mut();
            if cfg.ignored_apps == apps {
                false
            } else {
                cfg.ignored_apps = apps;
                let _ = cfg.save();
                true
            }
        };
        if changed {
            (self.callbacks.on_config_updated)();
        }
    }

    fn save_gif_config(&self) {
        if self.state.borrow().syncing {
            return;
        }
        let new_prov = self.gif_prov_combo.active_id().map(|s| s.to_string());
        let new_key = self.gif_key_edit.text().trim().to_string();
        let changed = {
            let mut cfg = self.config.borrow_mut();
            let prov_changed = new_prov
                .as_deref()
                .map(|p| p != cfg.gif_provider)
                .unwrap_or(false);
            let key_changed = new_key != cfg.gif_api_key;
            if !prov_changed && !key_changed {
                false
            } else {
                if let Some(p) = new_prov {
                    cfg.gif_provider = p;
                }
                cfg.gif_api_key = new_key;
                let _ = cfg.save();
                true
            }
        };
        if changed {
            (self.callbacks.on_gif_config_updated)();
        }
    }

    pub fn trigger_check_updates(&self) {
        {
            let mut st = self.state.borrow_mut();
            if st.update_busy {
                return;
            }
            st.update_busy = true;
        }
        self.check_upd_btn.set_sensitive(false);
        self.apply_upd_btn.set_sensitive(false);
        self.upd_status_lbl.set_text("Checking GitHub for updates…");

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(check_for_updates(8));
        });

        let d = self.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            if let Ok(res) = rx.try_recv() {
                d.apply_update_check_result(&res);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    pub fn apply_update_check_result(&self, res: &UpdateCheckResult) {
        self.state.borrow_mut().update_busy = false;
        self.check_upd_btn.set_sensitive(true);
        self.apply_upd_btn.set_sensitive(true);
        if !res.ok {
            let err_short: String = res.error.chars().take(52).collect();
            self.upd_status_lbl
                .set_text(&format!("Check failed: {err_short}"));
            return;
        }
        self.state.borrow_mut().pending_remote_sha = res.remote_commit.clone();
        let short: String = res.remote_commit.chars().take(7).collect();
        if res.update_available {
            self.upd_status_lbl.set_markup(
                "<span foreground='#6ACCFB' weight='bold'>Update available</span>",
            );
            self.upd_status_lbl
                .set_tooltip_text(Some(&format!("{short}: {}", res.remote_message)));
            self.apply_upd_btn.set_label("Install Update");
            (self.callbacks.on_update_badge_changed)(true);
        } else {
            self.upd_status_lbl.set_markup(&format!(
                "<span foreground='#6CCB5F' weight='bold'>Up to date ({short})</span>"
            ));
            self.upd_status_lbl
                .set_tooltip_text(Some(&format!("{short} · {}", res.remote_date)));
            self.apply_upd_btn.set_label("Reinstall Latest");
            (self.callbacks.on_update_badge_changed)(false);
        }
    }

    fn trigger_apply_update(&self) {
        let sha = {
            let mut st = self.state.borrow_mut();
            if st.update_busy {
                return;
            }
            st.update_busy = true;
            st.pending_remote_sha.clone()
        };
        self.check_upd_btn.set_sensitive(false);
        self.apply_upd_btn.set_sensitive(false);
        self.upd_status_lbl
            .set_text("Downloading & building latest release…");

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(apply_https_update(&sha, None, None, None));
        });

        let d = self.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
            if let Ok((ok, msg)) = rx.try_recv() {
                d.state.borrow_mut().update_busy = false;
                d.check_upd_btn.set_sensitive(true);
                d.apply_upd_btn.set_sensitive(true);
                if ok {
                    (d.callbacks.on_update_badge_changed)(false);
                    d.upd_status_lbl.set_markup(&format!(
                        "<span foreground='#6CCB5F'>{} — restarting…</span>",
                        glib::markup_escape_text(&msg)
                    ));
                    (d.callbacks.on_restart_after_update)();
                } else {
                    let short: String = msg.chars().take(72).collect();
                    d.upd_status_lbl.set_markup(&format!(
                        "<span foreground='#FFA0A0'>{}</span>",
                        glib::markup_escape_text(&short)
                    ));
                }
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
}

// ── EditDrawer (sky-cyan keyword highlighting + Save & Paste / Save) ────

#[derive(Clone)]
pub struct EditDrawer {
    pub widget: gtk::Box,
    item_id: Rc<Cell<i64>>,
    editor: gtk::TextView,
    buf: gtk::TextBuffer,
    kw_tag: gtk::TextTag,
    on_save: Rc<dyn Fn(i64, String, bool)>,
}

impl EditDrawer {
    pub fn new(
        on_back: Rc<dyn Fn()>,
        on_save: Rc<dyn Fn(i64, String, bool)>,
        on_child_popup_toggled: Rc<dyn Fn(bool)>,
    ) -> Self {
        let lay = gtk::Box::new(gtk::Orientation::Vertical, 10);
        lay.set_margin_start(2);
        lay.set_margin_end(2);
        lay.set_margin_top(10);
        lay.set_margin_bottom(10);

        lay.pack_start(&build_drawer_header("Edit Snippet", on_back), false, false, 0);

        let tag_table = gtk::TextTagTable::new();
        let kw_tag = gtk::TextTag::new(Some("kw"));
        kw_tag.set_foreground(Some("#6ACCFB"));
        tag_table.add(&kw_tag);

        let buf = gtk::TextBuffer::new(Some(&tag_table));
        let editor = gtk::TextView::with_buffer(&buf);
        editor.style_context().add_class("drawer-editor");
        editor.set_wrap_mode(gtk::WrapMode::WordChar);
        attach_textview_popup_guard(&editor, on_child_popup_toggled);

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.style_context().add_class("drawer-editor-wrap");
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_shadow_type(gtk::ShadowType::None);
        scroll.set_propagate_natural_height(false);
        scroll.set_propagate_natural_width(false);
        scroll.add(&editor);
        lay.pack_start(&scroll, true, true, 0);

        let btn_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        btn_row.set_homogeneous(true);
        let save_paste = gtk::Button::with_label("Save & Paste");
        save_paste.style_context().add_class("white-btn");
        save_paste.set_relief(gtk::ReliefStyle::None);
        save_paste.set_can_focus(false);
        save_paste.set_size_request(-1, 38);
        set_pointer_cursor(&save_paste);

        let save_only = gtk::Button::with_label("Save");
        save_only.style_context().add_class("secondary-btn");
        save_only.set_relief(gtk::ReliefStyle::None);
        save_only.set_can_focus(false);
        save_only.set_size_request(-1, 38);
        set_pointer_cursor(&save_only);

        btn_row.pack_start(&save_paste, true, true, 0);
        btn_row.pack_start(&save_only, true, true, 0);
        lay.pack_start(&btn_row, false, false, 0);

        let item_id = Rc::new(Cell::new(-1i64));
        let drawer = Self {
            widget: lay,
            item_id: Rc::clone(&item_id),
            editor,
            buf: buf.clone(),
            kw_tag: kw_tag.clone(),
            on_save: Rc::clone(&on_save),
        };

        // Live sky-cyan keyword highlighting
        {
            let tag = kw_tag.clone();
            buf.connect_changed(move |b| Self::highlight_buffer(b, &tag));
        }
        {
            let d = drawer.clone();
            let cb = Rc::clone(&on_save);
            save_paste.connect_clicked(move |_| {
                let id = d.item_id.get();
                if id > 0 {
                    cb(id, d.current_text(), true);
                }
            });
        }
        {
            let d = drawer.clone();
            let cb = Rc::clone(&on_save);
            save_only.connect_clicked(move |_| {
                let id = d.item_id.get();
                if id > 0 {
                    cb(id, d.current_text(), false);
                }
            });
        }
        drawer
    }

    fn highlight_buffer(buf: &gtk::TextBuffer, tag: &gtk::TextTag) {
        let (start, end) = buf.bounds();
        buf.remove_tag(tag, &start, &end);
        let text = buf.text(&start, &end, true).unwrap_or_default();
        if text.len() > 200_000 {
            return;
        }
        for m in CODE_KW_RE.find_iter(&text) {
            let char_start = text[..m.start()].chars().count() as i32;
            let char_end = char_start + m.as_str().chars().count() as i32;
            let s_it = buf.iter_at_offset(char_start);
            let e_it = buf.iter_at_offset(char_end);
            buf.apply_tag(tag, &s_it, &e_it);
        }
    }

    fn current_text(&self) -> String {
        let (s, e) = self.buf.bounds();
        self.buf
            .text(&s, &e, true)
            .map(|g| g.to_string())
            .unwrap_or_default()
    }

    pub fn trigger_save_and_paste(&self) {
        let id = self.item_id.get();
        if id > 0 {
            (self.on_save)(id, self.current_text(), true);
        }
    }

    pub fn load_item(&self, item: &ClipboardItem) {
        self.item_id.set(item.id);
        self.buf.set_text(item.text_content.as_deref().unwrap_or(""));
        Self::highlight_buffer(&self.buf, &self.kw_tag);
        self.editor.grab_focus();
    }

    pub fn clear_buffers(&self) {
        self.item_id.set(-1);
        self.buf.set_text("");
    }
}

// ── ImagePreviewDrawer (rounded Cairo preview — click image to expand 75% lightbox) ──

struct LightboxState {
    pixbuf: Option<Pixbuf>,
    scaled: Option<Pixbuf>,
    scaled_key: (i32, i32),
    empty_text: String,
    hovered: bool,
    image_rect: (f64, f64, f64, f64),
}

#[derive(Clone)]
pub struct ImagePreviewDrawer {
    pub widget: gtk::Box,
    item_id: Rc<Cell<i64>>,
    canvas: gtk::DrawingArea,
    meta_lbl: gtk::Label,
    state: Rc<RefCell<LightboxState>>,
    on_expand: Rc<dyn Fn(i64)>,
}

impl ImagePreviewDrawer {
    pub fn new(
        on_back: Rc<dyn Fn()>,
        on_paste: Rc<dyn Fn(i64)>,
        on_copy: Rc<dyn Fn(i64)>,
        on_save: Rc<dyn Fn(i64)>,
        on_expand: Rc<dyn Fn(i64)>,
    ) -> Self {
        let lay = gtk::Box::new(gtk::Orientation::Vertical, 10);
        lay.set_margin_start(2);
        lay.set_margin_end(2);
        lay.set_margin_top(10);
        lay.set_margin_bottom(10);

        lay.pack_start(
            &build_drawer_header("Image Preview", on_back),
            false,
            false,
            0,
        );

        let state = Rc::new(RefCell::new(LightboxState {
            pixbuf: None,
            scaled: None,
            scaled_key: (0, 0),
            empty_text: String::new(),
            hovered: false,
            image_rect: (0.0, 0.0, 0.0, 0.0),
        }));

        let canvas = gtk::DrawingArea::new();
        canvas.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK,
        );
        set_named_cursor(&canvas, "zoom-in");
        canvas.set_tooltip_text(Some("Click image to expand full view"));

        let st_draw = Rc::clone(&state);
        canvas.connect_draw(move |da, cr| {
            let w = da.allocated_width() as f64;
            let h = da.allocated_height() as f64;
            let mut st = st_draw.borrow_mut();

            if st.pixbuf.is_none() {
                st.image_rect = (0.0, 0.0, 0.0, 0.0);
                cairo_rounded_rect(cr, 4.0, 4.0, (w - 8.0).max(1.0), (h - 8.0).max(1.0), 12.0);
                cr.set_source_rgba(30.0 / 255.0, 31.0 / 255.0, 34.0 / 255.0, 1.0);
                let _ = cr.fill_preserve();
                cr.set_source_rgba(1.0, 1.0, 1.0, 42.0 / 255.0);
                cr.set_line_width(1.0);
                let _ = cr.stroke();
                let msg = if st.empty_text.is_empty() {
                    "Image file missing"
                } else {
                    &st.empty_text
                };
                cr.set_source_rgba(142.0 / 255.0, 144.0 / 255.0, 152.0 / 255.0, 1.0);
                cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                cr.set_font_size(12.0);
                if let Ok(ext) = cr.text_extents(msg) {
                    cr.move_to((w - ext.width()) / 2.0, (h + ext.height()) / 2.0);
                    let _ = cr.show_text(msg);
                }
                return glib::Propagation::Proceed;
            }

            let avail_w = (w as i32 - 2).max(40);
            let avail_h = (h as i32 - 6).max(40);
            let key = (avail_w, avail_h);
            if st.scaled.is_none() || st.scaled_key != key {
                if let Some(ref src) = st.pixbuf {
                    let sw = src.width() as f64;
                    let sh = src.height() as f64;
                    if sw > 0.0 && sh > 0.0 {
                        let scale = ((avail_w * 2) as f64 / sw).min((avail_h * 2) as f64 / sh);
                        let nw = (sw * scale).round().max(2.0) as i32;
                        let nh = (sh * scale).round().max(2.0) as i32;
                        st.scaled = src.scale_simple(nw, nh, gdk_pixbuf::InterpType::Bilinear);
                        st.scaled_key = key;
                    }
                }
            }

            let hovered = st.hovered;
            let mut rect_out = (0.0, 0.0, 0.0, 0.0);
            if let Some(ref sc) = st.scaled {
                let dw = sc.width() as f64 / 2.0;
                let dh = sc.height() as f64 / 2.0;
                let x = (w - dw) / 2.0;
                let y = (h - dh) / 2.0;
                rect_out = (x, y, dw, dh);

                let _ = cr.save();
                cairo_rounded_rect(cr, x, y, dw, dh, 12.0);
                cr.clip();
                cr.translate(x, y);
                cr.scale(0.5, 0.5);
                cr.set_source_pixbuf(sc, 0.0, 0.0);
                let _ = cr.paint();
                let _ = cr.restore();

                cairo_rounded_rect(cr, x, y, dw, dh, 12.0);
                if hovered {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 120.0 / 255.0);
                    cr.set_line_width(1.35);
                } else {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 62.0 / 255.0);
                    cr.set_line_width(1.1);
                }
                let _ = cr.stroke();

                if hovered && dw >= 104.0 && dh >= 40.0 {
                    let badge_txt = "Click to expand";
                    cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                    cr.set_font_size(11.0);
                    if let Ok(ext) = cr.text_extents(badge_txt) {
                        let pw = ext.width() + 18.0;
                        let ph = 24.0;
                        let px = x + dw - pw - 8.0;
                        let py = y + dh - ph - 8.0;
                        cairo_rounded_rect(cr, px, py, pw, ph, 12.0);
                        cr.set_source_rgba(16.0 / 255.0, 17.0 / 255.0, 20.0 / 255.0, 0.84);
                        let _ = cr.fill_preserve();
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.30);
                        cr.set_line_width(1.0);
                        let _ = cr.stroke();
                        cr.set_source_rgba(246.0 / 255.0, 246.0 / 255.0, 249.0 / 255.0, 1.0);
                        cr.move_to(px + 9.0, py + (ph + ext.height()) / 2.0 - 1.0);
                        let _ = cr.show_text(badge_txt);
                    }
                }
            }
            st.image_rect = rect_out;
            glib::Propagation::Proceed
        });
        lay.pack_start(&canvas, true, true, 0);

        let meta_lbl = gtk::Label::new(None);
        meta_lbl.style_context().add_class("meta-label");
        lay.pack_start(&meta_lbl, false, false, 0);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let p_btn = gtk::Button::with_label("Paste Image");
        p_btn.style_context().add_class("white-btn");
        p_btn.set_relief(gtk::ReliefStyle::None);
        p_btn.set_can_focus(false);
        p_btn.set_size_request(-1, 36);
        let p_ico = svg_gtk_image("clipboard", "#111113", 15);
        p_btn.set_image(Some(&p_ico));
        p_btn.set_always_show_image(true);
        set_pointer_cursor(&p_btn);

        let c_btn = gtk::Button::with_label("Copy");
        c_btn.style_context().add_class("secondary-btn");
        c_btn.set_relief(gtk::ReliefStyle::None);
        c_btn.set_can_focus(false);
        c_btn.set_size_request(-1, 36);
        let c_ico = svg_gtk_image("copy", "#F2F2F5", 14);
        c_btn.set_image(Some(&c_ico));
        c_btn.set_always_show_image(true);
        set_pointer_cursor(&c_btn);

        let s_btn = gtk::Button::with_label("Save");
        s_btn.style_context().add_class("secondary-btn");
        s_btn.set_relief(gtk::ReliefStyle::None);
        s_btn.set_can_focus(false);
        s_btn.set_size_request(-1, 36);
        let s_ico = svg_gtk_image("download", "#F2F2F5", 14);
        s_btn.set_image(Some(&s_ico));
        s_btn.set_always_show_image(true);
        set_pointer_cursor(&s_btn);

        row.pack_start(&p_btn, true, true, 0);
        row.pack_start(&c_btn, false, false, 0);
        row.pack_start(&s_btn, false, false, 0);
        lay.pack_start(&row, false, false, 0);

        let item_id = Rc::new(Cell::new(-1i64));
        let pressed = Rc::new(Cell::new(false));
        {
            let st_h = Rc::clone(&state);
            canvas.connect_enter_notify_event(move |da, _| {
                st_h.borrow_mut().hovered = true;
                da.queue_draw();
                glib::Propagation::Proceed
            });
        }
        {
            let st_h = Rc::clone(&state);
            let pr = Rc::clone(&pressed);
            canvas.connect_leave_notify_event(move |da, _| {
                pr.set(false);
                st_h.borrow_mut().hovered = false;
                da.queue_draw();
                glib::Propagation::Proceed
            });
        }
        {
            let pr = Rc::clone(&pressed);
            canvas.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    pr.set(true);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let pr = Rc::clone(&pressed);
            let st_c = Rc::clone(&state);
            let id_ref = Rc::clone(&item_id);
            let expand_cb = Rc::clone(&on_expand);
            canvas.connect_button_release_event(move |w, ev| {
                if ev.button() == 1 && pr.replace(false) {
                    let (x, y) = ev.position();
                    let aw = w.allocated_width() as f64;
                    let ah = w.allocated_height() as f64;
                    if x >= 0.0
                        && y >= 0.0
                        && x <= aw
                        && y <= ah
                        && st_c.borrow().pixbuf.is_some()
                    {
                        let id = id_ref.get();
                        if id > 0 {
                            expand_cb(id);
                        }
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let id_ref = Rc::clone(&item_id);
            p_btn.connect_clicked(move |_| {
                let id = id_ref.get();
                if id > 0 {
                    on_paste(id);
                }
            });
        }
        {
            let id_ref = Rc::clone(&item_id);
            c_btn.connect_clicked(move |_| {
                let id = id_ref.get();
                if id > 0 {
                    on_copy(id);
                }
            });
        }
        {
            let id_ref = Rc::clone(&item_id);
            s_btn.connect_clicked(move |_| {
                let id = id_ref.get();
                if id > 0 {
                    on_save(id);
                }
            });
        }

        Self {
            widget: lay,
            item_id,
            canvas,
            meta_lbl,
            state,
            on_expand,
        }
    }

    pub fn trigger_expand(&self) {
        let id = self.item_id.get();
        if id > 0 && self.state.borrow().pixbuf.is_some() {
            (self.on_expand)(id);
        }
    }

    pub fn load_item(&self, item: &ClipboardItem, blob_path: Option<&Path>) {
        self.item_id.set(item.id);
        self.meta_lbl.set_text(&format!(
            "{} × {} px  ·  {}  ·  Click image to expand",
            item.image_width,
            item.image_height,
            format_size(item.size_bytes)
        ));
        let pb = blob_path
            .and_then(|p| if p.is_file() { Pixbuf::from_file(p).ok() } else { None });
        {
            let mut st = self.state.borrow_mut();
            st.pixbuf = pb;
            st.scaled = None;
            st.scaled_key = (0, 0);
            st.hovered = false;
            st.empty_text = "Image file missing".to_string();
        }
        self.canvas.queue_draw();
    }

    pub fn clear_preview(&self) {
        self.item_id.set(-1);
        {
            let mut st = self.state.borrow_mut();
            st.pixbuf = None;
            st.scaled = None;
            st.scaled_key = (0, 0);
            st.hovered = false;
            st.image_rect = (0.0, 0.0, 0.0, 0.0);
            st.empty_text.clear();
        }
        self.meta_lbl.set_text("");
    }
}

// ── ImageLightboxWindow (centered 75% Liquid-Graphite screen lightbox) ───

#[derive(Clone)]
pub struct ImageLightboxCallbacks {
    pub on_close: Rc<dyn Fn()>,
    pub on_paste: Rc<dyn Fn(i64)>,
    pub on_copy: Rc<dyn Fn(i64)>,
    pub on_save: Rc<dyn Fn(i64)>,
}

struct FullLightboxState {
    pixbuf: Option<Pixbuf>,
    scaled: Option<Pixbuf>,
    scaled_key: (i32, i32),
    frame_w: i32,
    frame_h: i32,
    fade_gen: u64,
    shown_at: Instant,
}

#[derive(Clone)]
pub struct ImageLightboxWindow {
    pub window: gtk::Window,
    frame_box: gtk::Box,
    canvas: gtk::DrawingArea,
    meta_lbl: gtk::Label,
    hint_lbl: gtk::Label,
    item_id: Rc<Cell<i64>>,
    state: Rc<RefCell<FullLightboxState>>,
    callbacks: ImageLightboxCallbacks,
}

impl ImageLightboxWindow {
    pub fn new(callbacks: ImageLightboxCallbacks) -> Self {
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("ClipFloat Image Lightbox");
        window.set_decorated(false);
        window.set_keep_above(true);
        window.set_skip_taskbar_hint(true);
        window.set_skip_pager_hint(true);
        window.set_type_hint(gdk::WindowTypeHint::Utility);
        window.set_accept_focus(true);
        window.set_app_paintable(true);
        window.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::KEY_PRESS_MASK,
        );

        if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&window) {
            if let Some(visual) = screen.rgba_visual() {
                window.set_visual(Some(&visual));
            }
        }

        let state = Rc::new(RefCell::new(FullLightboxState {
            pixbuf: None,
            scaled: None,
            scaled_key: (0, 0),
            frame_w: 960,
            frame_h: 640,
            fade_gen: 0,
            shown_at: Instant::now(),
        }));

        // Centered Liquid-Graphite frame inside the full-monitor dimmed backdrop
        let frame_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
        frame_box.set_halign(gtk::Align::Center);
        frame_box.set_valign(gtk::Align::Center);
        frame_box.set_margin_start(0);
        frame_box.set_margin_end(0);
        frame_box.set_margin_top(0);
        frame_box.set_margin_bottom(0);

        let frame_inner = gtk::Box::new(gtk::Orientation::Vertical, 10);
        frame_inner.set_margin_start(14);
        frame_inner.set_margin_end(14);
        frame_inner.set_margin_top(14);
        frame_inner.set_margin_bottom(12);
        frame_box.pack_start(&frame_inner, true, true, 0);

        let canvas = gtk::DrawingArea::new();
        {
            let st_draw = Rc::clone(&state);
            canvas.connect_draw(move |da, cr| {
                let w = da.allocated_width() as f64;
                let h = da.allocated_height() as f64;
                if w <= 4.0 || h <= 4.0 {
                    return glib::Propagation::Proceed;
                }
                let mut st = st_draw.borrow_mut();
                if st.pixbuf.is_none() {
                    return glib::Propagation::Proceed;
                }

                let avail_w = (w as i32 - 4).max(40);
                let avail_h = (h as i32 - 4).max(40);
                let key = (avail_w, avail_h);
                if st.scaled.is_none() || st.scaled_key != key {
                    if let Some(ref src) = st.pixbuf {
                        let sw = src.width() as f64;
                        let sh = src.height() as f64;
                        if sw > 0.0 && sh > 0.0 {
                            let scale = ((avail_w * 2) as f64 / sw)
                                .min((avail_h * 2) as f64 / sh)
                                .min(5.0);
                            let nw = (sw * scale).round().max(2.0) as i32;
                            let nh = (sh * scale).round().max(2.0) as i32;
                            st.scaled =
                                src.scale_simple(nw, nh, gdk_pixbuf::InterpType::Bilinear);
                            st.scaled_key = key;
                        }
                    }
                }

                if let Some(ref sc) = st.scaled {
                    let dw = sc.width() as f64 / 2.0;
                    let dh = sc.height() as f64 / 2.0;
                    let x = (w - dw) / 2.0;
                    let y = (h - dh) / 2.0;

                    let _ = cr.save();
                    cairo_rounded_rect(cr, x, y, dw, dh, 12.0);
                    cr.clip();
                    cr.translate(x, y);
                    cr.scale(0.5, 0.5);
                    cr.set_source_pixbuf(sc, 0.0, 0.0);
                    let _ = cr.paint();
                    let _ = cr.restore();

                    cairo_rounded_rect(cr, x, y, dw, dh, 12.0);
                    cr.set_source_rgba(1.0, 1.0, 1.0, 56.0 / 255.0);
                    cr.set_line_width(1.1);
                    let _ = cr.stroke();
                }
                glib::Propagation::Proceed
            });
        }
        frame_inner.pack_start(&canvas, true, true, 0);

        // Sleek bottom bar inside the centered frame
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let left_meta = gtk::Box::new(gtk::Orientation::Vertical, 1);
        left_meta.set_valign(gtk::Align::Center);
        let meta_lbl = gtk::Label::new(None);
        meta_lbl.style_context().add_class("footer-label");
        meta_lbl.set_xalign(0.0);
        meta_lbl.set_ellipsize(pango::EllipsizeMode::End);
        let hint_lbl = gtk::Label::new(Some("Click outside frame or press Esc to return"));
        hint_lbl.style_context().add_class("meta-label");
        hint_lbl.set_xalign(0.0);
        hint_lbl.set_ellipsize(pango::EllipsizeMode::End);
        left_meta.pack_start(&meta_lbl, false, false, 0);
        left_meta.pack_start(&hint_lbl, false, false, 0);
        bar.pack_start(&left_meta, true, true, 0);

        let p_btn = gtk::Button::with_label("Paste Image");
        p_btn.style_context().add_class("white-btn");
        p_btn.set_relief(gtk::ReliefStyle::None);
        p_btn.set_can_focus(false);
        p_btn.set_size_request(-1, 34);
        let p_ico = svg_gtk_image("clipboard", "#111113", 15);
        p_btn.set_image(Some(&p_ico));
        p_btn.set_always_show_image(true);
        set_pointer_cursor(&p_btn);

        let c_btn = gtk::Button::with_label("Copy");
        c_btn.style_context().add_class("secondary-btn");
        c_btn.set_relief(gtk::ReliefStyle::None);
        c_btn.set_can_focus(false);
        c_btn.set_size_request(-1, 34);
        let c_ico = svg_gtk_image("copy", "#F2F2F5", 14);
        c_btn.set_image(Some(&c_ico));
        c_btn.set_always_show_image(true);
        set_pointer_cursor(&c_btn);

        let s_btn = gtk::Button::with_label("Save");
        s_btn.style_context().add_class("secondary-btn");
        s_btn.set_relief(gtk::ReliefStyle::None);
        s_btn.set_can_focus(false);
        s_btn.set_size_request(-1, 34);
        let s_ico = svg_gtk_image("download", "#F2F2F5", 14);
        s_btn.set_image(Some(&s_ico));
        s_btn.set_always_show_image(true);
        set_pointer_cursor(&s_btn);

        let close_btn = gtk::Button::new();
        close_btn.style_context().add_class("secondary-btn");
        close_btn.set_relief(gtk::ReliefStyle::None);
        close_btn.set_can_focus(false);
        close_btn.set_size_request(34, 34);
        close_btn.set_tooltip_text(Some("Close preview (Esc)"));
        let x_ico = svg_gtk_image("close", "#F2F2F5", 14);
        close_btn.set_image(Some(&x_ico));
        close_btn.set_always_show_image(true);
        set_pointer_cursor(&close_btn);

        bar.pack_end(&close_btn, false, false, 0);
        bar.pack_end(&s_btn, false, false, 0);
        bar.pack_end(&c_btn, false, false, 0);
        bar.pack_end(&p_btn, false, false, 0);
        frame_inner.pack_start(&bar, false, false, 0);

        window.add(&frame_box);

        // Paint translucent dark glass backdrop scrim + centered Liquid Graphite Glass frame
        {
            let fb_draw = frame_box.clone();
            window.connect_draw(move |win, cr| {
                let total_w = win.allocated_width() as f64;
                let total_h = win.allocated_height() as f64;

                cr.set_operator(cairo::Operator::Source);
                cr.set_source_rgba(8.0 / 255.0, 9.0 / 255.0, 12.0 / 255.0, 0.74);
                let _ = cr.paint();
                cr.set_operator(cairo::Operator::Over);

                let a = fb_draw.allocation();
                let fx = a.x() as f64;
                let fy = a.y() as f64;
                let fw = a.width() as f64;
                let fh = a.height() as f64;
                if fw <= 20.0 || fh <= 20.0 || total_w <= 20.0 || total_h <= 20.0 {
                    return glib::Propagation::Proceed;
                }

                // Soft layered drop shadow behind the centered frame
                for i in (1..=10).rev() {
                    let spread = (i as f64) * 2.1;
                    let step_alpha = 0.048 * (11.0 - i as f64) / 10.0;
                    cairo_rounded_rect(
                        cr,
                        fx - spread * 0.7,
                        fy + 6.0 - spread * 0.45,
                        fw + spread * 1.4,
                        fh + spread * 1.2,
                        17.0 + spread * 0.45,
                    );
                    cr.set_source_rgba(0.0, 0.0, 0.0, step_alpha);
                    let _ = cr.fill();
                }

                let rad = 16.5;
                // Deep obsidian matte graphite frame base
                cairo_rounded_rect(cr, fx, fy, fw, fh, rad);
                cr.set_source_rgba(23.0 / 255.0, 24.0 / 255.0, 26.0 / 255.0, 0.99);
                let _ = cr.fill();

                // Clipped studio top-left frost bloom inside frame
                let _ = cr.save();
                cairo_rounded_rect(cr, fx, fy, fw, fh, rad);
                cr.clip();

                let bloom = cairo::RadialGradient::new(
                    fx,
                    fy,
                    0.0,
                    fx,
                    fy,
                    fw.max(fh) * 0.58,
                );
                bloom.add_color_stop_rgba(
                    0.00,
                    118.0 / 255.0,
                    119.0 / 255.0,
                    122.0 / 255.0,
                    102.0 / 255.0,
                );
                bloom.add_color_stop_rgba(
                    0.32,
                    72.0 / 255.0,
                    73.0 / 255.0,
                    76.0 / 255.0,
                    48.0 / 255.0,
                );
                bloom.add_color_stop_rgba(1.00, 23.0 / 255.0, 24.0 / 255.0, 26.0 / 255.0, 0.0);
                cr.rectangle(fx, fy, fw, fh);
                let _ = cr.set_source(&bloom);
                let _ = cr.fill();

                let _ = cr.restore();

                // Outer feathered silver bezel halo + specular silver rim
                cairo_rounded_rect(cr, fx - 0.75, fy - 0.75, fw + 1.5, fh + 1.5, 17.25);
                cr.set_source_rgba(216.0 / 255.0, 218.0 / 255.0, 224.0 / 255.0, 56.0 / 255.0);
                cr.set_line_width(1.0);
                let _ = cr.stroke();

                cairo_rounded_rect(cr, fx, fy, fw, fh, rad);
                cr.set_source_rgba(88.0 / 255.0, 90.0 / 255.0, 95.0 / 255.0, 230.0 / 255.0);
                cr.set_line_width(1.15);
                let _ = cr.stroke();

                cairo_rounded_rect(cr, fx, fy, fw, fh, rad);
                let tb_rim = cairo::LinearGradient::new(fx, fy, fx, fy + fh);
                tb_rim.add_color_stop_rgba(0.00, 228.0 / 255.0, 230.0 / 255.0, 234.0 / 255.0, 230.0 / 255.0);
                tb_rim.add_color_stop_rgba(0.14, 140.0 / 255.0, 142.0 / 255.0, 148.0 / 255.0, 48.0 / 255.0);
                tb_rim.add_color_stop_rgba(0.86, 140.0 / 255.0, 142.0 / 255.0, 148.0 / 255.0, 48.0 / 255.0);
                tb_rim.add_color_stop_rgba(1.00, 206.0 / 255.0, 208.0 / 255.0, 214.0 / 255.0, 210.0 / 255.0);
                cr.set_line_width(1.2);
                let _ = cr.set_source(&tb_rim);
                let _ = cr.stroke();

                glib::Propagation::Proceed
            });
        }

        let item_id = Rc::new(Cell::new(-1i64));
        let lb = Self {
            window: window.clone(),
            frame_box: frame_box.clone(),
            canvas,
            meta_lbl,
            hint_lbl,
            item_id,
            state,
            callbacks,
        };

        // Click anywhere outside the centered frame exits right back to ClipFloat!
        {
            let lb_c = lb.clone();
            let fb_hit = frame_box.clone();
            window.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    let (x, y) = ev.position();
                    let a = fb_hit.allocation();
                    let inside = x >= a.x() as f64
                        && x <= (a.x() + a.width()) as f64
                        && y >= a.y() as f64
                        && y <= (a.y() + a.height()) as f64;
                    if !inside {
                        lb_c.close();
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }

        // Escape exits back to ClipFloat; Enter pastes the image
        {
            let lb_k = lb.clone();
            window.connect_key_press_event(move |_, ev| {
                let kv = ev.keyval();
                if kv == gdk::keys::constants::Escape {
                    lb_k.close();
                    return glib::Propagation::Stop;
                }
                if kv == gdk::keys::constants::Return || kv == gdk::keys::constants::KP_Enter {
                    let id = lb_k.item_id.get();
                    if id > 0 {
                        lb_k.close_silent();
                        (lb_k.callbacks.on_paste)(id);
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        // Action buttons
        {
            let lb_b = lb.clone();
            close_btn.connect_clicked(move |_| lb_b.close());
        }
        {
            let lb_b = lb.clone();
            p_btn.connect_clicked(move |_| {
                let id = lb_b.item_id.get();
                if id > 0 {
                    lb_b.close_silent();
                    (lb_b.callbacks.on_paste)(id);
                }
            });
        }
        {
            let lb_b = lb.clone();
            c_btn.connect_clicked(move |_| {
                let id = lb_b.item_id.get();
                if id > 0 {
                    (lb_b.callbacks.on_copy)(id);
                    lb_b.hint_lbl.set_text("Copied to clipboard! Click outside or press Esc to return");
                }
            });
        }
        {
            let lb_b = lb.clone();
            s_btn.connect_clicked(move |_| {
                let id = lb_b.item_id.get();
                if id > 0 {
                    lb_b.close_silent();
                    (lb_b.callbacks.on_save)(id);
                }
            });
        }

        lb
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn frame_size(&self) -> (i32, i32) {
        let st = self.state.borrow();
        (st.frame_w, st.frame_h)
    }

    pub fn frame_allocation(&self) -> gtk::Allocation {
        self.frame_box.allocation()
    }

    pub fn shown_elapsed_secs(&self) -> f64 {
        self.state.borrow().shown_at.elapsed().as_secs_f64()
    }

    pub fn open(
        &self,
        item: &ClipboardItem,
        blob_path: Option<&Path>,
        mon_rect: (i32, i32, i32, i32),
        animate: bool,
    ) -> bool {
        let pb = blob_path
            .and_then(|p| if p.is_file() { Pixbuf::from_file(p).ok() } else { None });
        let Some(pb) = pb else {
            return false;
        };

        let (mx, my, mw, mh) = (
            mon_rect.0,
            mon_rect.1,
            mon_rect.2.max(640),
            mon_rect.3.max(480),
        );
        let max_fw = ((mw as f64) * 0.75).round().max(480.0) as i32;
        let max_fh = ((mh as f64) * 0.75).round().max(380.0) as i32;

        let iw = pb.width().max(1) as f64;
        let ih = pb.height().max(1) as f64;
        let avail_w = (max_fw - 28).max(200) as f64;
        let avail_h = (max_fh - 82).max(160) as f64;
        let scale = (avail_w / iw).min(avail_h / ih).min(2.5);
        let disp_w = (iw * scale).round() as i32;
        let disp_h = (ih * scale).round() as i32;
        let fw = (disp_w + 28).clamp(520.min(max_fw), max_fw);
        let fh = (disp_h + 82).clamp(340.min(max_fh), max_fh);

        self.item_id.set(item.id);
        self.meta_lbl.set_text(&format!(
            "{} × {} px  ·  {}",
            item.image_width,
            item.image_height,
            format_size(item.size_bytes)
        ));
        self.hint_lbl
            .set_text("Click outside frame or press Esc to return");

        let gen = {
            let mut st = self.state.borrow_mut();
            st.pixbuf = Some(pb);
            st.scaled = None;
            st.scaled_key = (0, 0);
            st.frame_w = fw;
            st.frame_h = fh;
            st.shown_at = Instant::now();
            st.fade_gen = st.fade_gen.wrapping_add(1);
            st.fade_gen
        };

        self.frame_box.set_size_request(fw, fh);
        self.window.set_size_request(mw, mh);
        self.window.set_default_size(mw, mh);
        self.window.resize(mw, mh);
        self.window.move_(mx, my);
        self.window.set_opacity(if animate { 0.0 } else { 1.0 });
        self.window.show_all();
        self.window.resize(mw, mh);
        self.window.move_(mx, my);
        self.canvas.queue_draw();
        self.window.queue_draw();

        if animate {
            let win_fade = self.window.clone();
            let st_fade = Rc::clone(&self.state);
            let start = Instant::now();
            glib::timeout_add_local(Duration::from_millis(16), move || {
                if !win_fade.is_visible() || st_fade.borrow().fade_gen != gen {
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
        }
        true
    }

    pub fn close_silent(&self) {
        self.item_id.set(-1);
        {
            let mut st = self.state.borrow_mut();
            st.fade_gen = st.fade_gen.wrapping_add(1);
            st.pixbuf = None;
            st.scaled = None;
            st.scaled_key = (0, 0);
        }
        if self.window.is_visible() {
            self.window.hide();
        }
    }

    pub fn close(&self) {
        let was_vis = self.window.is_visible();
        self.close_silent();
        if was_vis {
            (self.callbacks.on_close)();
        }
    }
}
