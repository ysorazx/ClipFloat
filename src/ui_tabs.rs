//! Windows 11-style master expression tabs: Emoji (736), Modern GIFs, Kaomoji & ASCII Art (194), Symbols.

use gdk::prelude::*;
use gdk_pixbuf::{Pixbuf, PixbufAnimation, PixbufAnimationIter};
use gtk::prelude::*;
use sha1::{Digest as Sha1Digest, Sha1};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::config::{ClipFloatConfig, GifRecord};
use crate::expressions_data::EXPRESSIONS;
use crate::icons::{pixbuf_to_hidpi_surface, render_svg_surface, svg_gtk_image};
use crate::media_loader::MediaLoader;
use crate::styles::{cairo_rounded_rect, PIN_GOLD};
use crate::ui_cards::set_pointer_cursor;

// ── Bounded 256-entry LRU Emoji HiDPI surface cache (<1 MB RAM) ─────────

struct BoundedEmojiCache {
    max: usize,
    map: HashMap<String, cairo::ImageSurface>,
    order: VecDeque<String>,
}

impl BoundedEmojiCache {
    fn new(max: usize) -> Self {
        Self {
            max,
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&mut self, path: &Path) -> Option<cairo::ImageSurface> {
        let key = path.to_string_lossy().to_string();
        if let Some(s) = self.map.get(&key) {
            return Some(s.clone());
        }
        let pb = Pixbuf::from_file(path).ok()?;
        let surf = pixbuf_to_hidpi_surface(&pb, 26, 26)?;
        self.map.insert(key.clone(), surf.clone());
        self.order.push_back(key);
        while self.order.len() > self.max {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        Some(surf)
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

thread_local! {
    static EMOJI_CACHE: RefCell<BoundedEmojiCache> = RefCell::new(BoundedEmojiCache::new(256));
}

pub fn clear_emoji_surface_cache() {
    EMOJI_CACHE.with(|c| c.borrow_mut().clear());
}

fn scroll_widget_into_view(scroll: &gtk::ScrolledWindow, child: &impl WidgetExt) {
    let vadj = scroll.vadjustment();
    if let Some(vp) = scroll.child() {
        if let Some((_, y)) = child.translate_coordinates(&vp, 0, 0) {
            let ch = child.allocated_height() as f64;
            let top = y as f64;
            let bot = top + ch;
            let val = vadj.value();
            let page = vadj.page_size();
            if top < val + 12.0 {
                vadj.set_value((top - 12.0).max(0.0));
            } else if bot > val + page - 18.0 {
                vadj.set_value((bot - page + 18.0).max(0.0));
            }
        }
    }
}

fn clear_container(container: &impl ContainerExt) {
    for child in container.children() {
        container.remove(&child);
    }
}

// ── HorizontalPillBar ───────────────────────────────────────────────────

#[derive(Clone)]
pub struct HorizontalPillBar {
    pub widget: gtk::Box,
    scroll: gtk::ScrolledWindow,
    inner: gtk::Box,
    left_btn: gtk::Button,
    right_btn: gtk::Button,
}

impl HorizontalPillBar {
    pub fn new(spacing: i32) -> Self {
        let outer = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        outer.set_size_request(-1, 24);

        let left_btn = gtk::Button::with_label("‹");
        left_btn.style_context().add_class("pill-arrow");
        left_btn.set_relief(gtk::ReliefStyle::None);
        left_btn.set_can_focus(false);
        left_btn.set_size_request(19, 22);
        left_btn.set_no_show_all(true);
        set_pointer_cursor(&left_btn);

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        scroll.set_shadow_type(gtk::ShadowType::None);
        scroll.set_size_request(-1, 24);
        scroll.set_min_content_width(40);
        scroll.set_propagate_natural_width(false);
        scroll.set_propagate_natural_height(false);
        scroll.set_can_focus(false);

        let inner = gtk::Box::new(gtk::Orientation::Horizontal, spacing);
        scroll.add(&inner);

        let right_btn = gtk::Button::with_label("›");
        right_btn.style_context().add_class("pill-arrow");
        right_btn.set_relief(gtk::ReliefStyle::None);
        right_btn.set_can_focus(false);
        right_btn.set_size_request(19, 22);
        right_btn.set_no_show_all(true);
        set_pointer_cursor(&right_btn);

        outer.pack_start(&left_btn, false, false, 0);
        outer.pack_start(&scroll, true, true, 0);
        outer.pack_start(&right_btn, false, false, 0);

        let bar = Self {
            widget: outer,
            scroll: scroll.clone(),
            inner,
            left_btn: left_btn.clone(),
            right_btn: right_btn.clone(),
        };

        let b_left = bar.clone();
        left_btn.connect_clicked(move |_| b_left.scroll_by(-130.0));
        let b_right = bar.clone();
        right_btn.connect_clicked(move |_| b_right.scroll_by(130.0));

        // Convert vertical mouse wheel into horizontal strip scrolling
        let b_wheel = bar.clone();
        scroll.add_events(gdk::EventMask::SCROLL_MASK | gdk::EventMask::SMOOTH_SCROLL_MASK);
        scroll.connect_scroll_event(move |_, ev| {
            let delta = match ev.direction() {
                gdk::ScrollDirection::Up | gdk::ScrollDirection::Left => -60.0,
                gdk::ScrollDirection::Down | gdk::ScrollDirection::Right => 60.0,
                gdk::ScrollDirection::Smooth => {
                    let (dx, dy) = ev.delta();
                    let d = if dy.abs() > 0.01 { dy } else { dx };
                    d * 50.0
                }
                _ => 0.0,
            };
            b_wheel.scroll_by(delta);
            glib::Propagation::Stop
        });

        let hadj = scroll.hadjustment();
        let b_v = bar.clone();
        hadj.connect_value_changed(move |_| {
            let b = b_v.clone();
            glib::idle_add_local_once(move || b.update_arrows());
        });
        let b_c = bar.clone();
        hadj.connect_changed(move |_| {
            let b = b_c.clone();
            glib::idle_add_local_once(move || b.update_arrows());
        });

        let b_alloc = bar.clone();
        scroll.connect_size_allocate(move |_, _| {
            let b = b_alloc.clone();
            glib::idle_add_local_once(move || b.update_arrows());
        });

        bar
    }

    pub fn add_widget(&self, w: &impl IsA<gtk::Widget>) {
        self.inner.pack_start(w, false, false, 0);
        let b = self.clone();
        glib::idle_add_local_once(move || b.update_arrows());
    }

    pub fn ensure_widget_visible(&self, w: &impl WidgetExt) {
        let hadj = self.scroll.hadjustment();
        if let Some((x, _)) = w.translate_coordinates(&self.inner, 0, 0) {
            let cw = w.allocated_width() as f64;
            let left = x as f64;
            let right = left + cw;
            let val = hadj.value();
            let page = hadj.page_size();
            if left < val + 24.0 {
                hadj.set_value((left - 24.0).max(0.0));
            } else if right > val + page - 24.0 {
                hadj.set_value((right - page + 24.0).max(0.0));
            }
        }
        self.update_arrows();
    }

    fn scroll_by(&self, delta: f64) {
        let hadj = self.scroll.hadjustment();
        let max_v = (hadj.upper() - hadj.page_size()).max(0.0);
        hadj.set_value((hadj.value() + delta).clamp(0.0, max_v));
        self.update_arrows();
    }

    pub fn update_arrows(&self) {
        let hadj = self.scroll.hadjustment();
        let mx = (hadj.upper() - hadj.page_size()).max(0.0);
        let val = hadj.value();
        let want_left = mx > 4.0 && val > 2.0;
        let want_right = mx > 4.0 && val < mx - 2.0;
        if self.left_btn.is_visible() != want_left {
            self.left_btn.set_visible(want_left);
        }
        if self.right_btn.is_visible() != want_right {
            self.right_btn.set_visible(want_right);
        }
    }
}

// ── Shared Tab Callbacks ────────────────────────────────────────────────

#[derive(Clone)]
pub struct ExpressionTabCallbacks {
    pub on_insert: Rc<dyn Fn(String)>,
    pub on_hover_hint: Rc<dyn Fn(String)>,
    pub on_toast: Rc<dyn Fn(String)>,
}

// ── EmojiTab (736 emojis, 8 cols, 96-per-batch pagination) ──────────────

struct EmojiState {
    category: String,
    query: String,
    indexed: Vec<(String, String, String)>,
    all_items: Vec<(String, String)>,
    name_by_emoji: HashMap<String, String>,
    pending_items: Vec<(String, String)>,
    rendered_count: usize,
    tile_map: HashMap<String, gtk::Button>,
    tile_list: Vec<gtk::Button>,
    kb_idx: usize,
    grid: Option<gtk::Grid>,
}

#[derive(Clone)]
pub struct EmojiTab {
    pub widget: gtk::Box,
    config: Rc<RefCell<ClipFloatConfig>>,
    media: MediaLoader,
    callbacks: ExpressionTabCallbacks,
    cat_bar: HorizontalPillBar,
    cat_btns: Rc<HashMap<String, gtk::Button>>,
    clear_recent_btn: gtk::Button,
    scroll: gtk::ScrolledWindow,
    state: Rc<RefCell<EmojiState>>,
}

impl EmojiTab {
    const COLS: usize = 8;
    const PAGE_SIZE: usize = 96;

    pub fn new(
        config: Rc<RefCell<ClipFloatConfig>>,
        media: MediaLoader,
        callbacks: ExpressionTabCallbacks,
    ) -> Self {
        let data = &*EXPRESSIONS;
        let mut indexed = Vec::new();
        let mut all_items = Vec::new();
        let mut name_by_emoji = HashMap::new();
        for (cat_name, items) in &data.emoji_categories {
            let cat_l = cat_name.to_lowercase();
            for (text, keywords) in items {
                indexed.push((text.clone(), keywords.clone(), cat_l.clone()));
                all_items.push((text.clone(), keywords.clone()));
                name_by_emoji
                    .entry(text.clone())
                    .or_insert_with(|| keywords.clone());
            }
        }

        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let bar_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);

        let cat_bar = HorizontalPillBar::new(4);
        let mut cat_btns = HashMap::new();
        let mut cat_names: Vec<String> = vec!["All".to_string(), "Recent".to_string()];
        for (cat_name, _) in &data.emoji_categories {
            cat_names.push(cat_name.clone());
        }

        for cat in &cat_names {
            let short = match cat.as_str() {
                "Smileys" => "Faces",
                "Activities" => "Games",
                other => other,
            };
            let btn = gtk::Button::with_label(short);
            btn.style_context().add_class("filter-pill");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            set_pointer_cursor(&btn);
            cat_bar.add_widget(&btn);
            cat_btns.insert(cat.clone(), btn);
        }
        bar_row.pack_start(&cat_bar.widget, true, true, 0);

        let clear_recent_btn = gtk::Button::with_label("Clear");
        clear_recent_btn.style_context().add_class("chip-btn");
        clear_recent_btn.set_relief(gtk::ReliefStyle::None);
        clear_recent_btn.set_can_focus(false);
        clear_recent_btn.set_tooltip_text(Some("Clear recent emojis"));
        clear_recent_btn.set_no_show_all(true);
        set_pointer_cursor(&clear_recent_btn);
        bar_row.pack_end(&clear_recent_btn, false, false, 0);
        root.pack_start(&bar_row, false, false, 0);

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_shadow_type(gtk::ShadowType::None);
        scroll.set_propagate_natural_height(false);
        scroll.set_propagate_natural_width(false);
        scroll.set_can_focus(false);
        root.pack_start(&scroll, true, true, 0);

        let cat_btns = Rc::new(cat_btns);
        let state = Rc::new(RefCell::new(EmojiState {
            category: "All".to_string(),
            query: String::new(),
            indexed,
            all_items,
            name_by_emoji,
            pending_items: Vec::new(),
            rendered_count: 0,
            tile_map: HashMap::new(),
            tile_list: Vec::new(),
            kb_idx: 0,
            grid: None,
        }));

        let tab = Self {
            widget: root,
            config,
            media,
            callbacks,
            cat_bar,
            cat_btns: Rc::clone(&cat_btns),
            clear_recent_btn: clear_recent_btn.clone(),
            scroll: scroll.clone(),
            state,
        };

        for (cat, btn) in cat_btns.iter() {
            let t = tab.clone();
            let c = cat.clone();
            btn.connect_clicked(move |_| t.set_category(&c));
        }

        {
            let t = tab.clone();
            clear_recent_btn.connect_clicked(move |_| {
                t.config.borrow_mut().clear_recent_emojis();
                t.sync_cats();
                t.refresh(None);
                (t.callbacks.on_toast)("Cleared recent emojis".to_string());
            });
        }

        {
            let t = tab.clone();
            let vadj = scroll.vadjustment();
            vadj.connect_value_changed(move |adj| {
                let mx = (adj.upper() - adj.page_size()).max(0.0);
                if mx > 0.0 && adj.value() >= mx - 160.0 {
                    t.append_batch(Self::PAGE_SIZE);
                }
            });
        }

        tab.sync_cats();
        tab
    }

    fn sync_cats(&self) {
        let cur_cat = self.state.borrow().category.clone();
        for (cat, btn) in self.cat_btns.iter() {
            let sc = btn.style_context();
            if *cat == cur_cat {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
        let has_recent = !self.config.borrow().recent_emojis.is_empty();
        self.clear_recent_btn
            .set_visible(cur_cat == "Recent" && has_recent);
    }

    fn set_category(&self, cat: &str) {
        self.state.borrow_mut().category = cat.to_string();
        self.sync_cats();
        if let Some(btn) = self.cat_btns.get(cat) {
            self.cat_bar.ensure_widget_visible(btn);
        }
        self.refresh(None);
    }

    pub fn set_query(&self, q: &str) {
        self.refresh(Some(q));
    }

    pub fn refresh(&self, query: Option<&str>) {
        if let Some(q) = query {
            self.state.borrow_mut().query = q.to_string();
        }
        self.sync_cats();

        let items: Vec<(String, String)> = {
            let st = self.state.borrow();
            let q = st.query.trim().to_lowercase();
            let cfg = self.config.borrow();
            if !q.is_empty() {
                let tokens: Vec<&str> = q.split_whitespace().collect();
                st.indexed
                    .iter()
                    .filter(|(e, kw, cat_l)| {
                        let kw_l = kw.to_lowercase();
                        q == *e || tokens.iter().all(|t| kw_l.contains(t) || cat_l.contains(t))
                    })
                    .map(|(e, kw, _)| (e.clone(), kw.clone()))
                    .collect()
            } else if st.category == "Recent" {
                cfg.recent_emojis
                    .iter()
                    .map(|e| {
                        (
                            e.clone(),
                            st.name_by_emoji
                                .get(e)
                                .cloned()
                                .unwrap_or_else(|| "recent".to_string()),
                        )
                    })
                    .collect()
            } else if st.category == "All" {
                let recent_top: Vec<String> = cfg.recent_emojis.iter().take(8).cloned().collect();
                let recent_set: HashSet<&str> = recent_top.iter().map(|s| s.as_str()).collect();
                let mut out: Vec<(String, String)> = recent_top
                    .iter()
                    .map(|e| {
                        (
                            e.clone(),
                            st.name_by_emoji
                                .get(e)
                                .cloned()
                                .unwrap_or_else(|| "recent".to_string()),
                        )
                    })
                    .collect();
                for (e, kw) in &st.all_items {
                    if !recent_set.contains(e.as_str()) {
                        out.push((e.clone(), kw.clone()));
                    }
                }
                out
            } else {
                EXPRESSIONS
                    .emoji_categories
                    .iter()
                    .find(|(name, _)| *name == st.category)
                    .map(|(_, items)| items.clone())
                    .unwrap_or_default()
            }
        };

        clear_container(&self.scroll);
        let grid = gtk::Grid::new();
        grid.set_column_spacing(4);
        grid.set_row_spacing(5);
        grid.set_margin_top(2);
        grid.set_margin_end(4);
        grid.set_margin_bottom(6);
        grid.set_halign(gtk::Align::Center);
        grid.set_valign(gtk::Align::Start);

        {
            let mut st = self.state.borrow_mut();
            st.tile_map.clear();
            st.tile_list.clear();
            st.kb_idx = 0;
            st.pending_items = items;
            st.rendered_count = 0;
            st.grid = Some(grid.clone());
        }

        if self.state.borrow().pending_items.is_empty() {
            let st = self.state.borrow();
            let msg = if st.category == "Recent" && st.query.trim().is_empty() {
                "No recent emojis yet — click any emoji to insert!"
            } else {
                "No matching emojis"
            };
            let lbl = gtk::Label::new(Some(msg));
            lbl.style_context().add_class("meta-label");
            lbl.set_margin_top(36);
            lbl.set_line_wrap(true);
            lbl.set_justify(gtk::Justification::Center);
            grid.attach(&lbl, 0, 0, Self::COLS as i32, 1);
            grid.show_all();
            self.scroll.add(&grid);
            return;
        }

        self.scroll.add(&grid);
        self.append_batch(Self::PAGE_SIZE);
        grid.show_all();
        self.scroll.vadjustment().set_value(0.0);
    }

    fn append_batch(&self, count: usize) -> usize {
        let (start, end, batch, grid) = {
            let st = self.state.borrow();
            let Some(ref g) = st.grid else {
                return 0;
            };
            let start = st.rendered_count;
            let end = st.pending_items.len().min(start + count);
            if start >= end {
                return 0;
            }
            (start, end, st.pending_items[start..end].to_vec(), g.clone())
        };

        let mut new_buttons = Vec::with_capacity(end - start);
        for (offset, (emoji, kw)) in batch.into_iter().enumerate() {
            let idx = start + offset;
            let btn = gtk::Button::new();
            btn.style_context().add_class("emoji-tile");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            btn.set_size_request(40, 42);
            set_pointer_cursor(&btn);

            let first_word = kw.split_whitespace().next().unwrap_or("Emoji");
            let mut chars = first_word.chars();
            let nice = match chars.next() {
                Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                None => "Emoji".to_string(),
            };
            btn.set_tooltip_text(Some(&format!("{nice}  ({kw})")));

            if let Some(cached) = self.media.request_emoji(&emoji) {
                Self::apply_png_surface(&btn, &cached);
            } else {
                let short: String = nice.chars().take(3).collect();
                btn.set_label(&short);
            }

            {
                let t = self.clone();
                let em = emoji.clone();
                btn.connect_clicked(move |_| t.pick_emoji(&em));
            }
            {
                let cb = Rc::clone(&self.callbacks.on_hover_hint);
                let hint = kw.clone();
                btn.connect_enter_notify_event(move |_, _| {
                    cb(hint.clone());
                    glib::Propagation::Proceed
                });
            }

            grid.attach(&btn, (idx % Self::COLS) as i32, (idx / Self::COLS) as i32, 1, 1);
            btn.show_all();
            new_buttons.push((emoji, btn));
        }

        {
            let mut st = self.state.borrow_mut();
            for (em, btn) in new_buttons {
                st.tile_map.insert(em, btn.clone());
                st.tile_list.push(btn);
            }
            st.rendered_count = end;
        }
        if start == 0 {
            self.apply_kb_focus(0, false);
        }
        end - start
    }

    fn apply_png_surface(btn: &gtk::Button, path: &Path) {
        if let Some(surf) = EMOJI_CACHE.with(|c| c.borrow_mut().get(path)) {
            btn.set_label("");
            let img = gtk::Image::from_surface(Some(&surf));
            btn.set_image(Some(&img));
            btn.set_always_show_image(true);
            img.show();
        }
    }

    pub fn on_emoji_png_ready(&self, emoji: &str, path: &Path) {
        let btn = self.state.borrow().tile_map.get(emoji).cloned();
        if let Some(b) = btn {
            Self::apply_png_surface(&b, path);
        }
    }

    fn pick_emoji(&self, emoji: &str) {
        self.config.borrow_mut().record_recent("emojis", emoji);
        (self.callbacks.on_insert)(emoji.to_string());
    }

    fn apply_kb_focus(&self, target_idx: usize, emit_hint: bool) {
        let total = self.state.borrow().pending_items.len();
        if total == 0 {
            return;
        }
        let mut new_idx = target_idx.min(total - 1);
        while new_idx >= self.state.borrow().tile_list.len() {
            if self.append_batch(Self::PAGE_SIZE) == 0 {
                break;
            }
        }
        let (old_btn, cur_btn, hint) = {
            let mut st = self.state.borrow_mut();
            if st.tile_list.is_empty() {
                return;
            }
            new_idx = new_idx.min(st.tile_list.len() - 1);
            let old = st.tile_list.get(st.kb_idx).cloned();
            st.kb_idx = new_idx;
            let cur = st.tile_list.get(new_idx).cloned();
            let h = st.pending_items.get(new_idx).map(|(_, k)| k.clone());
            (old, cur, h)
        };
        if let Some(b) = old_btn {
            b.style_context().remove_class("kb-focused");
        }
        if let Some(b) = cur_btn {
            b.style_context().add_class("kb-focused");
            scroll_widget_into_view(&self.scroll, &b);
        }
        if emit_hint {
            if let Some(h) = hint {
                (self.callbacks.on_hover_hint)(h);
            }
        }
    }

    pub fn move_selection(&self, dc: i32, dr: i32) -> bool {
        let total = self.state.borrow().pending_items.len();
        if total == 0 {
            return false;
        }
        let cur = self.state.borrow().kb_idx as i32;
        let next = (cur + dc + dr * Self::COLS as i32).clamp(0, (total as i32) - 1) as usize;
        self.apply_kb_focus(next, true);
        true
    }

    pub fn activate_current(&self) -> bool {
        let em = {
            let st = self.state.borrow();
            st.pending_items.get(st.kb_idx).map(|(e, _)| e.clone())
        };
        if let Some(e) = em {
            self.pick_emoji(&e);
            return true;
        }
        false
    }
}

// ── ModernGifTile (cover-cropped rounded Cairo tile, viewport-only animation) ─

struct GifTileInner {
    entry: GifRecord,
    is_fav: bool,
    hovered: bool,
    kb_focused: bool,
    star_hovered: bool,
    gif_path: Option<PathBuf>,
    still_pix: Option<Pixbuf>,
    anim: Option<PixbufAnimation>,
    iter: Option<PixbufAnimationIter>,
    active: bool,
}

#[derive(Clone)]
struct ModernGifTile {
    widget: gtk::DrawingArea,
    inner: Rc<RefCell<GifTileInner>>,
}

impl ModernGifTile {
    fn new(
        entry: GifRecord,
        is_fav: bool,
        local_path: Option<PathBuf>,
        on_click: Rc<dyn Fn(GifRecord)>,
        on_fav: Rc<dyn Fn(GifRecord)>,
    ) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(-1, 114);
        area.set_hexpand(true);
        area.set_tooltip_text(Some(&entry.title));
        area.add_events(
            gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::POINTER_MOTION_MASK
                | gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK,
        );
        set_pointer_cursor(&area);

        let inner = Rc::new(RefCell::new(GifTileInner {
            entry,
            is_fav,
            hovered: false,
            kb_focused: false,
            star_hovered: false,
            gif_path: None,
            still_pix: None,
            anim: None,
            iter: None,
            active: false,
        }));

        let star_surf_filled = render_svg_surface("star_filled", PIN_GOLD, 13);
        let star_surf_outline = render_svg_surface("star", "#F4F4F6", 13);

        let in_draw = Rc::clone(&inner);
        area.connect_draw(move |da, cr| {
            let st = in_draw.borrow();
            let w = da.allocated_width() as f64;
            let h = da.allocated_height() as f64;
            if w <= 2.0 || h <= 2.0 {
                return glib::Propagation::Proceed;
            }

            let _ = cr.save();
            cairo_rounded_rect(cr, 0.75, 0.75, w - 1.5, h - 1.5, 11.0);
            cr.clip();

            cr.set_source_rgba(37.0 / 255.0, 38.0 / 255.0, 41.0 / 255.0, 1.0);
            let _ = cr.paint();

            let frame_pb = st
                .iter
                .as_ref()
                .map(|it| it.pixbuf())
                .or_else(|| st.still_pix.clone());

            if let Some(pb) = frame_pb {
                let pw = pb.width() as f64;
                let ph = pb.height() as f64;
                if pw > 0.0 && ph > 0.0 {
                    let scale = (w / pw).max(h / ph);
                    let dw = pw * scale;
                    let dh = ph * scale;
                    let ox = (w - dw) / 2.0;
                    let oy = (h - dh) / 2.0;
                    let _ = cr.save();
                    cr.translate(ox, oy);
                    cr.scale(scale, scale);
                    cr.set_source_pixbuf(&pb, 0.0, 0.0);
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
            } else if !(st.hovered || st.kb_focused) {
                cr.set_source_rgba(142.0 / 255.0, 144.0 / 255.0, 152.0 / 255.0, 1.0);
                cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                cr.set_font_size(11.0);
                let label: String = st.entry.title.chars().take(18).collect();
                if let Ok(ext) = cr.text_extents(&label) {
                    cr.move_to((w - ext.width()) / 2.0, (h + ext.height()) / 2.0);
                    let _ = cr.show_text(&label);
                }
            }

            if st.hovered || st.kb_focused {
                let scrim_h = 42.0;
                let grad = cairo::LinearGradient::new(0.0, h - scrim_h, 0.0, h);
                grad.add_color_stop_rgba(0.0, 12.0 / 255.0, 12.0 / 255.0, 16.0 / 255.0, 0.0);
                grad.add_color_stop_rgba(1.0, 10.0 / 255.0, 10.0 / 255.0, 14.0 / 255.0, 228.0 / 255.0);
                cr.rectangle(0.0, h - scrim_h, w, scrim_h);
                let _ = cr.set_source(&grad);
                let _ = cr.fill();

                cr.set_source_rgba(248.0 / 255.0, 250.0 / 255.0, 252.0 / 255.0, 1.0);
                cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                cr.set_font_size(11.0);
                let title: String = st.entry.title.chars().take(22).collect();
                cr.move_to(9.0, h - 10.0);
                let _ = cr.show_text(&title);
            }

            if st.is_fav || st.hovered || st.kb_focused {
                let cx = w - 19.0;
                let cy = 19.0;
                cr.new_sub_path();
                cr.arc(cx, cy, 12.0, 0.0, std::f64::consts::TAU);
                if st.star_hovered {
                    cr.set_source_rgba(32.0 / 255.0, 34.0 / 255.0, 38.0 / 255.0, 1.0);
                } else {
                    cr.set_source_rgba(22.0 / 255.0, 23.0 / 255.0, 26.0 / 255.0, 1.0);
                }
                let _ = cr.fill_preserve();
                cr.set_source_rgba(82.0 / 255.0, 84.0 / 255.0, 90.0 / 255.0, 1.0);
                cr.set_line_width(1.0);
                let _ = cr.stroke();

                let surf = if st.is_fav {
                    &star_surf_filled
                } else {
                    &star_surf_outline
                };
                if let Some(ref s) = surf {
                    let _ = cr.set_source_surface(s, cx - 6.5, cy - 6.5);
                    let _ = cr.paint();
                }
            }

            let _ = cr.restore();

            cairo_rounded_rect(cr, 0.75, 0.75, w - 1.5, h - 1.5, 11.0);
            if st.hovered || st.kb_focused {
                cr.set_source_rgba(106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0, 1.0);
                cr.set_line_width(2.0);
            } else {
                cr.set_source_rgba(67.0 / 255.0, 68.0 / 255.0, 72.0 / 255.0, 1.0);
                cr.set_line_width(1.0);
            }
            let _ = cr.stroke();
            glib::Propagation::Proceed
        });

        let tile = Self {
            widget: area.clone(),
            inner: Rc::clone(&inner),
        };

        let pressed_btn1 = Rc::new(std::cell::Cell::new(false));
        {
            let t = tile.clone();
            area.connect_enter_notify_event(move |_, _| {
                t.inner.borrow_mut().hovered = true;
                t.widget.queue_draw();
                glib::Propagation::Proceed
            });
        }
        {
            let t = tile.clone();
            let pr = Rc::clone(&pressed_btn1);
            area.connect_leave_notify_event(move |_, _| {
                pr.set(false);
                {
                    let mut st = t.inner.borrow_mut();
                    st.hovered = false;
                    st.star_hovered = false;
                }
                t.widget.queue_draw();
                glib::Propagation::Proceed
            });
        }
        {
            let t = tile.clone();
            area.connect_motion_notify_event(move |w, ev| {
                let (x, y) = ev.position();
                let aw = w.allocated_width() as f64;
                let in_star = x >= aw - 31.0 && x <= aw - 7.0 && y >= 7.0 && y <= 31.0;
                let changed = {
                    let mut st = t.inner.borrow_mut();
                    if st.star_hovered != in_star {
                        st.star_hovered = in_star;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    t.widget.queue_draw();
                }
                glib::Propagation::Proceed
            });
        }
        {
            let pr = Rc::clone(&pressed_btn1);
            area.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    pr.set(true);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let t = tile.clone();
            let pr = Rc::clone(&pressed_btn1);
            area.connect_button_release_event(move |w, ev| {
                if ev.button() == 1 && pr.replace(false) {
                    let (x, y) = ev.position();
                    let aw = w.allocated_width() as f64;
                    let ah = w.allocated_height() as f64;
                    if x >= 0.0 && y >= 0.0 && x <= aw && y <= ah {
                        let entry = t.inner.borrow().entry.clone();
                        let in_star = x >= aw - 31.0 && x <= aw - 7.0 && y >= 7.0 && y <= 31.0;
                        if in_star {
                            on_fav(entry);
                        } else {
                            on_click(entry);
                        }
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }

        if let Some(p) = local_path {
            tile.set_gif_file(&p);
        }
        tile
    }

    fn set_gif_file(&self, path: &Path) {
        let mut st = self.inner.borrow_mut();
        st.gif_path = Some(path.to_path_buf());
        st.anim = None;
        st.iter = None;
        if let Ok(anim) = PixbufAnimation::from_file(path) {
            let static_pb = anim.static_image();
            if let Some(pb) = static_pb {
                let sw = pb.width() as f64;
                let sh = pb.height() as f64;
                if sw > 0.0 && sh > 0.0 {
                    let scale = (220.0 / sw).max(140.0 / sh).min(1.0);
                    let nw = (sw * scale).round().max(2.0) as i32;
                    let nh = (sh * scale).round().max(2.0) as i32;
                    st.still_pix = pb.scale_simple(nw, nh, gdk_pixbuf::InterpType::Bilinear);
                }
            }
            if st.active && !anim.is_static_image() {
                st.iter = Some(anim.iter(Some(std::time::SystemTime::now())));
                st.anim = Some(anim);
            }
        }
        drop(st);
        self.widget.queue_draw();
    }

    fn set_playing(&self, playing: bool) {
        let mut st = self.inner.borrow_mut();
        if st.active == playing {
            return;
        }
        st.active = playing;
        if playing {
            if st.anim.is_none() {
                if let Some(ref p) = st.gif_path {
                    if let Ok(anim) = PixbufAnimation::from_file(p) {
                        if !anim.is_static_image() {
                            st.iter = Some(anim.iter(Some(std::time::SystemTime::now())));
                            st.anim = Some(anim);
                        }
                    }
                }
            }
        } else {
            // Destroy animation handles immediately when offscreen/hidden (0 leaked FDs/RAM)
            st.iter = None;
            st.anim = None;
        }
    }

    fn advance_frame(&self) {
        let changed = {
            let st = self.inner.borrow();
            if !st.active {
                false
            } else if let Some(ref it) = st.iter {
                it.advance(std::time::SystemTime::now())
            } else {
                false
            }
        };
        if changed {
            self.widget.queue_draw();
        }
    }

    fn set_favorite(&self, is_fav: bool) {
        let mut st = self.inner.borrow_mut();
        if st.is_fav != is_fav {
            st.is_fav = is_fav;
            drop(st);
            self.widget.queue_draw();
        }
    }

    fn set_kb_focused(&self, focused: bool) {
        let mut st = self.inner.borrow_mut();
        if st.kb_focused != focused {
            st.kb_focused = focused;
            drop(st);
            self.widget.queue_draw();
        }
    }

    fn entry(&self) -> GifRecord {
        self.inner.borrow().entry.clone()
    }
}

// ── GifTab ──────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct GifTabCallbacks {
    pub on_paste_url: Rc<dyn Fn(String)>,
    pub on_paste_image: Rc<dyn Fn(PathBuf)>,
    pub on_open_settings: Rc<dyn Fn()>,
    pub on_toast: Rc<dyn Fn(String)>,
    pub on_child_popup_toggled: Rc<dyn Fn(bool)>,
}

struct GifState {
    mode: String,
    query: String,
    search_req_id: u64,
    search_debounce_gen: u64,
    pool: Vec<GifRecord>,
    seen_urls: HashSet<String>,
    rendered_count: usize,
    remote_page: usize,
    remote_cursor: String,
    has_more_remote: bool,
    fetching_remote: bool,
    remote_error: String,
    tiles_by_url: HashMap<String, Vec<ModernGifTile>>,
    all_tiles: Vec<ModernGifTile>,
    kb_idx: usize,
    playing: bool,
    ticker_gen: u64,
    grid: Option<gtk::Grid>,
    status_lbl: Option<gtk::Label>,
    load_more_btn: Option<gtk::Button>,
}

#[derive(Clone)]
pub struct GifTab {
    pub widget: gtk::Box,
    config: Rc<RefCell<ClipFloatConfig>>,
    media: MediaLoader,
    callbacks: GifTabCallbacks,
    browse_btn: gtk::Button,
    hist_btn: gtk::Button,
    fav_btn: gtk::Button,
    clear_hist_btn: gtk::Button,
    paste_mode_btn: gtk::Button,
    add_btn: gtk::Button,
    add_bar: gtk::Box,
    add_url: gtk::Entry,
    add_title: gtk::Entry,
    scroll: gtk::ScrolledWindow,
    api_link: gtk::Button,
    state: Rc<RefCell<GifState>>,
}

impl GifTab {
    const PAGE_SIZE: usize = 10;

    pub fn new(
        config: Rc<RefCell<ClipFloatConfig>>,
        media: MediaLoader,
        callbacks: GifTabCallbacks,
    ) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);

        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        top.set_size_request(-1, 24);

        let browse_btn = gtk::Button::with_label("Discover");
        browse_btn.style_context().add_class("filter-pill");
        browse_btn.set_relief(gtk::ReliefStyle::None);
        browse_btn.set_can_focus(false);
        browse_btn.set_valign(gtk::Align::Center);
        set_pointer_cursor(&browse_btn);

        let hist_btn = gtk::Button::with_label("History");
        hist_btn.style_context().add_class("filter-pill");
        hist_btn.set_relief(gtk::ReliefStyle::None);
        hist_btn.set_can_focus(false);
        hist_btn.set_valign(gtk::Align::Center);
        set_pointer_cursor(&hist_btn);

        let fav_btn = gtk::Button::with_label("Favorites");
        fav_btn.style_context().add_class("filter-pill");
        fav_btn.set_relief(gtk::ReliefStyle::None);
        fav_btn.set_can_focus(false);
        fav_btn.set_valign(gtk::Align::Center);
        set_pointer_cursor(&fav_btn);

        top.pack_start(&browse_btn, false, false, 0);
        top.pack_start(&hist_btn, false, false, 0);
        top.pack_start(&fav_btn, false, false, 0);

        let add_btn = gtk::Button::new();
        add_btn.style_context().add_class("gif-add-btn");
        add_btn.set_relief(gtk::ReliefStyle::None);
        add_btn.set_can_focus(false);
        add_btn.set_size_request(24, 24);
        add_btn.set_valign(gtk::Align::Center);
        add_btn.set_tooltip_text(Some("Add a custom GIF URL to Favorites"));
        let plus_img = svg_gtk_image("plus", "#E5E5E5", 12);
        add_btn.set_image(Some(&plus_img));
        add_btn.set_always_show_image(true);
        set_pointer_cursor(&add_btn);

        let paste_mode_btn = gtk::Button::with_label("URL");
        paste_mode_btn.style_context().add_class("gif-mode-pill");
        paste_mode_btn.set_relief(gtk::ReliefStyle::None);
        paste_mode_btn.set_can_focus(false);
        paste_mode_btn.set_valign(gtk::Align::Center);
        paste_mode_btn.set_tooltip_text(Some(
            "URL mode pastes the GIF link (native Discord embed) · IMG mode pastes image frame",
        ));
        set_pointer_cursor(&paste_mode_btn);

        let clear_hist_btn = gtk::Button::with_label("Clear");
        clear_hist_btn.style_context().add_class("chip-btn");
        clear_hist_btn.set_relief(gtk::ReliefStyle::None);
        clear_hist_btn.set_can_focus(false);
        clear_hist_btn.set_valign(gtk::Align::Center);
        clear_hist_btn.set_tooltip_text(Some("Clear GIF history"));
        clear_hist_btn.set_no_show_all(true);
        set_pointer_cursor(&clear_hist_btn);

        top.pack_end(&add_btn, false, false, 0);
        top.pack_end(&paste_mode_btn, false, false, 0);
        top.pack_end(&clear_hist_btn, false, false, 0);
        root.pack_start(&top, false, false, 0);

        // Collapsible add custom GIF URL bar
        let add_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        add_bar.style_context().add_class("settings-section");
        add_bar.set_no_show_all(true);
        let add_url = gtk::Entry::new();
        add_url.style_context().add_class("drawer-input");
        add_url.set_width_chars(1);
        add_url.set_placeholder_text(Some("URL"));
        let add_title = gtk::Entry::new();
        add_title.style_context().add_class("drawer-input");
        add_title.set_width_chars(1);
        add_title.set_placeholder_text(Some("Name"));
        for e in [&add_url, &add_title] {
            let cb = Rc::clone(&callbacks.on_child_popup_toggled);
            e.connect_populate_popup(move |_, popup| {
                cb(true);
                let cb_done = Rc::clone(&cb);
                popup.connect_hide(move |_| cb_done(false));
            });
        }
        let save_btn = gtk::Button::with_label("Save");
        save_btn.style_context().add_class("white-chip-btn");
        save_btn.set_relief(gtk::ReliefStyle::None);
        save_btn.set_can_focus(false);
        set_pointer_cursor(&save_btn);
        add_bar.pack_start(&add_url, true, true, 0);
        add_bar.pack_start(&add_title, true, true, 0);
        add_bar.pack_start(&save_btn, false, false, 0);
        add_url.show();
        add_title.show();
        save_btn.show();
        root.pack_start(&add_bar, false, false, 0);

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_shadow_type(gtk::ShadowType::None);
        scroll.set_propagate_natural_height(false);
        scroll.set_propagate_natural_width(false);
        scroll.set_can_focus(false);
        root.pack_start(&scroll, true, true, 0);

        let api_link = gtk::Button::with_label(
            "Live search active · Optional: add KLIPY / GIPHY API key →",
        );
        api_link.style_context().add_class("link-btn");
        api_link.set_relief(gtk::ReliefStyle::None);
        api_link.set_can_focus(false);
        api_link.set_halign(gtk::Align::Start);
        api_link.set_no_show_all(true);
        set_pointer_cursor(&api_link);
        root.pack_start(&api_link, false, false, 0);

        let state = Rc::new(RefCell::new(GifState {
            mode: "browse".to_string(),
            query: String::new(),
            search_req_id: 0,
            search_debounce_gen: 0,
            pool: Vec::new(),
            seen_urls: HashSet::new(),
            rendered_count: 0,
            remote_page: 0,
            remote_cursor: String::new(),
            has_more_remote: true,
            fetching_remote: false,
            remote_error: String::new(),
            tiles_by_url: HashMap::new(),
            all_tiles: Vec::new(),
            kb_idx: 0,
            playing: false,
            ticker_gen: 0,
            grid: None,
            status_lbl: None,
            load_more_btn: None,
        }));

        let tab = Self {
            widget: root,
            config,
            media,
            callbacks,
            browse_btn: browse_btn.clone(),
            hist_btn: hist_btn.clone(),
            fav_btn: fav_btn.clone(),
            clear_hist_btn: clear_hist_btn.clone(),
            paste_mode_btn: paste_mode_btn.clone(),
            add_btn: add_btn.clone(),
            add_bar: add_bar.clone(),
            add_url: add_url.clone(),
            add_title: add_title.clone(),
            scroll: scroll.clone(),
            api_link: api_link.clone(),
            state,
        };

        {
            let t = tab.clone();
            browse_btn.connect_clicked(move |_| t.set_mode("browse"));
        }
        {
            let t = tab.clone();
            hist_btn.connect_clicked(move |_| t.set_mode("history"));
        }
        {
            let t = tab.clone();
            fav_btn.connect_clicked(move |_| t.set_mode("favorites"));
        }
        {
            let t = tab.clone();
            clear_hist_btn.connect_clicked(move |_| {
                t.config.borrow_mut().clear_recent_gifs();
                t.sync_controls();
                t.reset_view();
                (t.callbacks.on_toast)("Cleared GIF history".to_string());
            });
        }
        {
            let t = tab.clone();
            paste_mode_btn.connect_clicked(move |_| {
                let next_mode = {
                    let mut cfg = t.config.borrow_mut();
                    cfg.gif_paste_mode = if cfg.gif_paste_mode == "url" {
                        "image".to_string()
                    } else {
                        "url".to_string()
                    };
                    let _ = cfg.save();
                    cfg.gif_paste_mode.clone()
                };
                t.sync_controls();
                (t.callbacks.on_toast)(if next_mode == "url" {
                    "GIFs paste as Discord URL".to_string()
                } else {
                    "GIFs paste as image".to_string()
                });
            });
        }
        {
            let ab = add_bar.clone();
            let au = add_url.clone();
            add_btn.connect_clicked(move |_| {
                let vis = !ab.is_visible();
                ab.set_visible(vis);
                if vis {
                    au.grab_focus();
                }
            });
        }
        {
            let t = tab.clone();
            save_btn.connect_clicked(move |_| t.save_custom_gif());
        }
        {
            let t = tab.clone();
            add_url.connect_activate(move |_| t.save_custom_gif());
        }
        {
            let t = tab.clone();
            add_title.connect_activate(move |_| t.save_custom_gif());
        }
        {
            let cb = Rc::clone(&tab.callbacks.on_open_settings);
            api_link.connect_clicked(move |_| cb());
        }
        {
            let t = tab.clone();
            let vadj = scroll.vadjustment();
            vadj.connect_value_changed(move |adj| {
                t.sync_visible_movies();
                let mx = (adj.upper() - adj.page_size()).max(0.0);
                if mx > 0.0 && adj.value() >= mx - 120.0 {
                    t.load_more_batch();
                }
            });
        }

        tab.sync_controls();
        tab
    }

    pub fn subtab_widgets(&self) -> Vec<gtk::Widget> {
        vec![
            self.browse_btn.clone().upcast(),
            self.hist_btn.clone().upcast(),
            self.fav_btn.clone().upcast(),
            self.paste_mode_btn.clone().upcast(),
            self.add_btn.clone().upcast(),
        ]
    }

    pub fn clear_history_btn(&self) -> gtk::Button {
        self.clear_hist_btn.clone()
    }

    pub fn has_input_focus(&self) -> bool {
        self.add_bar.is_visible() && (self.add_url.has_focus() || self.add_title.has_focus())
    }

    pub fn set_animations_active(&self, active: bool) {
        let gen = {
            let mut st = self.state.borrow_mut();
            st.playing = active;
            st.ticker_gen = st.ticker_gen.wrapping_add(1);
            st.ticker_gen
        };
        self.sync_visible_movies();
        if active {
            let t = self.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(45), move || {
                let keep_going = {
                    let st = t.state.borrow();
                    st.playing && st.ticker_gen == gen
                };
                if !keep_going {
                    return glib::ControlFlow::Break;
                }
                let tiles = t.state.borrow().all_tiles.clone();
                for tile in tiles {
                    tile.advance_frame();
                }
                glib::ControlFlow::Continue
            });
        }
    }

    fn sync_visible_movies(&self) {
        let (playing, tiles) = {
            let st = self.state.borrow();
            (st.playing, st.all_tiles.clone())
        };
        if !playing {
            for tile in &tiles {
                tile.set_playing(false);
            }
            return;
        }
        let vadj = self.scroll.vadjustment();
        let vp_h = vadj.page_size().max(360.0);
        let vis_top = vadj.value() - 120.0;
        let vis_bot = vadj.value() + vp_h + 120.0;
        for (idx, tile) in tiles.iter().enumerate() {
            let row = (idx / 2) as f64;
            let tile_top = row * 122.0;
            let tile_bot = tile_top + 114.0;
            tile.set_playing(tile_bot >= vis_top && tile_top <= vis_bot);
        }
    }

    fn sync_controls(&self) {
        let mode = self.state.borrow().mode.clone();
        let cfg = self.config.borrow();
        let hist_cnt = cfg.recent_gifs.len();
        let fav_cnt = cfg.favorite_gifs.len();
        let show_clear = mode == "history" && hist_cnt > 0;

        self.hist_btn.set_label(&if show_clear {
            format!("Hist ({hist_cnt})")
        } else if hist_cnt > 0 {
            format!("History ({hist_cnt})")
        } else {
            "History".to_string()
        });
        self.fav_btn.set_label(&if fav_cnt > 0 {
            format!("Favs ({fav_cnt})")
        } else {
            "Favorites".to_string()
        });

        for (btn, active) in [
            (&self.browse_btn, mode == "browse"),
            (&self.hist_btn, mode == "history"),
            (&self.fav_btn, mode == "favorites"),
        ] {
            let sc = btn.style_context();
            if active {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
        self.clear_hist_btn.set_visible(show_clear);
        self.paste_mode_btn
            .set_label(if cfg.gif_paste_mode == "url" { "URL" } else { "IMG" });
        self.api_link
            .set_visible(mode == "browse" && cfg.gif_api_key.trim().is_empty());
    }

    fn set_mode(&self, mode: &str) {
        self.state.borrow_mut().mode = mode.to_string();
        self.sync_controls();
        self.refresh(None);
    }

    fn save_custom_gif(&self) {
        let url = self.add_url.text().trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with('/')) {
            (self.callbacks.on_toast)("Enter a valid http(s) GIF URL".to_string());
            return;
        }
        let title_raw = self.add_title.text().trim().to_string();
        let title: String = if title_raw.is_empty() {
            "Custom GIF".to_string()
        } else {
            title_raw.chars().take(32).collect()
        };
        let mut h = Sha1::new();
        h.update(url.as_bytes());
        let dig = h.finalize();
        let id_hex: String = dig.iter().take(6).map(|b| format!("{b:02x}")).collect();
        let entry = GifRecord {
            id: format!("fav-{id_hex}"),
            title: title.clone(),
            preview_url: url.clone(),
            full_url: url.clone(),
            tags: title.to_lowercase(),
        };
        {
            let mut cfg = self.config.borrow_mut();
            cfg.favorite_gifs.retain(|g| g.full_url != url);
            cfg.favorite_gifs.insert(0, entry);
            let _ = cfg.save();
        }
        self.add_url.set_text("");
        self.add_title.set_text("");
        self.add_bar.set_visible(false);
        self.set_mode("favorites");
        (self.callbacks.on_toast)("Saved to Favorite GIFs".to_string());
    }

    pub fn set_query(&self, query: &str) {
        let (mode, gen) = {
            let mut st = self.state.borrow_mut();
            st.query = query.to_string();
            st.search_debounce_gen = st.search_debounce_gen.wrapping_add(1);
            (st.mode.clone(), st.search_debounce_gen)
        };
        if mode == "browse" {
            let t = self.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(320), move || {
                let st = t.state.borrow();
                if st.search_debounce_gen == gen && st.mode == "browse" {
                    drop(st);
                    t.reset_view();
                }
            });
        } else {
            self.reset_view();
        }
    }

    pub fn refresh(&self, query: Option<&str>) {
        if let Some(q) = query {
            self.state.borrow_mut().query = q.to_string();
        }
        self.sync_controls();
        self.reset_view();
    }

    fn reset_view(&self) {
        {
            let mut st = self.state.borrow_mut();
            for tile in &st.all_tiles {
                tile.set_playing(false);
            }
            st.all_tiles.clear();
            st.kb_idx = 0;
            st.tiles_by_url.clear();
            st.pool.clear();
            st.seen_urls.clear();
            st.rendered_count = 0;
            st.remote_page = 0;
            st.remote_cursor.clear();
            st.has_more_remote = st.mode == "browse";
            st.fetching_remote = false;
            st.remote_error.clear();
            st.search_req_id = st.search_req_id.wrapping_add(1);
        }

        clear_container(&self.scroll);
        let host = gtk::Box::new(gtk::Orientation::Vertical, 8);
        host.set_margin_top(2);
        host.set_margin_end(6);
        host.set_margin_bottom(8);

        let grid = gtk::Grid::new();
        grid.set_column_spacing(8);
        grid.set_row_spacing(8);
        grid.set_column_homogeneous(true);
        host.pack_start(&grid, false, false, 0);

        let status_lbl = gtk::Label::new(None);
        status_lbl.style_context().add_class("meta-label");
        status_lbl.set_line_wrap(true);
        status_lbl.set_justify(gtk::Justification::Center);
        status_lbl.set_margin_top(10);
        status_lbl.set_margin_bottom(10);
        status_lbl.set_no_show_all(true);
        host.pack_start(&status_lbl, false, false, 0);

        let load_more_btn = gtk::Button::with_label("Load 10 more GIFs");
        load_more_btn.style_context().add_class("white-btn");
        load_more_btn.set_relief(gtk::ReliefStyle::None);
        load_more_btn.set_can_focus(false);
        load_more_btn.set_no_show_all(true);
        set_pointer_cursor(&load_more_btn);
        {
            let t = self.clone();
            load_more_btn.connect_clicked(move |_| t.load_more_batch());
        }
        host.pack_start(&load_more_btn, false, false, 0);

        {
            let mut st = self.state.borrow_mut();
            st.grid = Some(grid);
            st.status_lbl = Some(status_lbl);
            st.load_more_btn = Some(load_more_btn);
        }
        host.show_all();
        self.scroll.add(&host);
        self.scroll.vadjustment().set_value(0.0);

        let (mode, q) = {
            let st = self.state.borrow();
            (st.mode.clone(), st.query.trim().to_lowercase())
        };

        if mode == "favorites" {
            let entries: Vec<GifRecord> = self
                .config
                .borrow()
                .favorite_gifs
                .iter()
                .filter(|e| {
                    q.is_empty()
                        || e.title.to_lowercase().contains(&q)
                        || e.tags.to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            self.enqueue_entries(entries);
            if self.state.borrow().pool.is_empty() {
                self.show_status(
                    "No favorite GIFs yet — hover any GIF and click ★ or press + to add a URL",
                );
            } else {
                self.append_batch(Self::PAGE_SIZE);
            }
            return;
        }

        if mode == "history" {
            let entries: Vec<GifRecord> = self
                .config
                .borrow()
                .recent_gifs
                .iter()
                .filter(|e| {
                    q.is_empty()
                        || e.title.to_lowercase().contains(&q)
                        || e.tags.to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            self.enqueue_entries(entries);
            if self.state.borrow().pool.is_empty() {
                self.show_status(
                    "No GIF history yet — GIFs you insert from Discover or Search show up here",
                );
            } else {
                self.append_batch(Self::PAGE_SIZE);
            }
            return;
        }

        let no_api_key = self.config.borrow().gif_api_key.trim().is_empty();
        if q.is_empty() && no_api_key {
            self.enqueue_entries(EXPRESSIONS.starter_gifs.clone());
            self.append_batch(Self::PAGE_SIZE);
            self.update_footer_controls();
        } else {
            let raw_q = self.state.borrow().query.trim().to_string();
            let msg = if raw_q.is_empty() {
                "Loading GIFs…".to_string()
            } else {
                format!("Searching GIFs for “{raw_q}”…")
            };
            self.show_status(&msg);
            self.fetch_next_remote_page();
        }
    }

    fn enqueue_entries(&self, entries: Vec<GifRecord>) -> usize {
        let mut st = self.state.borrow_mut();
        let mut added = 0;
        for e in entries {
            let key = if !e.full_url.is_empty() {
                e.full_url.clone()
            } else {
                e.preview_url.clone()
            };
            if key.is_empty() || !st.seen_urls.insert(key) {
                continue;
            }
            st.pool.push(e);
            added += 1;
        }
        added
    }

    fn append_batch(&self, count: usize) -> usize {
        let fav_urls: HashSet<String> = self
            .config
            .borrow()
            .favorite_gifs
            .iter()
            .map(|g| g.full_url.clone())
            .collect();

        let (start, end, batch, grid) = {
            let st = self.state.borrow();
            let Some(ref g) = st.grid else {
                return 0;
            };
            let start = st.rendered_count;
            let end = st.pool.len().min(start + count);
            if start >= end {
                return 0;
            }
            (start, end, st.pool[start..end].to_vec(), g.clone())
        };

        let mut added_tiles = Vec::new();
        for (offset, entry) in batch.into_iter().enumerate() {
            let idx = start + offset;
            let local = self.media.request_gif_file(&entry.preview_url);
            let is_fav = fav_urls.contains(&entry.full_url);
            let t_click = self.clone();
            let t_fav = self.clone();
            let tile = ModernGifTile::new(
                entry.clone(),
                is_fav,
                local,
                Rc::new(move |e| t_click.on_tile_clicked(e)),
                Rc::new(move |e| t_fav.on_toggle_fav(e)),
            );
            grid.attach(&tile.widget, (idx % 2) as i32, (idx / 2) as i32, 1, 1);
            tile.widget.show_all();
            added_tiles.push((entry.preview_url, tile));
        }

        {
            let mut st = self.state.borrow_mut();
            for (url, tile) in added_tiles {
                st.tiles_by_url
                    .entry(url)
                    .or_default()
                    .push(tile.clone());
                st.all_tiles.push(tile);
            }
            st.rendered_count = end;
        }
        self.sync_visible_movies();
        self.update_footer_controls();
        if start == 0 {
            self.apply_kb_focus(0);
        }
        end - start
    }

    fn show_status(&self, msg: &str) {
        if let Some(ref lbl) = self.state.borrow().status_lbl {
            lbl.set_text(msg);
            lbl.set_visible(!msg.is_empty());
        }
    }

    fn update_footer_controls(&self) {
        let (has_buffered, can_load_more, fetching, rendered, err, lmb) = {
            let st = self.state.borrow();
            let hb = st.rendered_count < st.pool.len();
            let clm = hb || (st.mode == "browse" && st.has_more_remote);
            (
                hb,
                clm,
                st.fetching_remote,
                st.rendered_count,
                st.remote_error.clone(),
                st.load_more_btn.clone(),
            )
        };
        let _ = has_buffered;
        if fetching {
            self.show_status(if rendered > 0 {
                "Loading 10 more GIFs…"
            } else {
                "Searching GIFs…"
            });
            if let Some(b) = lmb {
                b.set_visible(false);
            }
        } else if rendered == 0 && !err.is_empty() {
            self.show_status(&err);
            if let Some(b) = lmb {
                b.set_visible(false);
            }
        } else if can_load_more && rendered > 0 {
            self.show_status("");
            if let Some(b) = lmb {
                b.set_visible(true);
            }
        } else {
            if rendered > 0 {
                self.show_status("");
            }
            if let Some(b) = lmb {
                b.set_visible(false);
            }
        }
    }

    fn fetch_next_remote_page(&self) {
        let (req_id, page, cursor, query) = {
            let mut st = self.state.borrow_mut();
            if st.fetching_remote || !st.has_more_remote || st.mode != "browse" {
                return;
            }
            st.fetching_remote = true;
            (
                st.search_req_id,
                st.remote_page,
                st.remote_cursor.clone(),
                st.query.clone(),
            )
        };
        self.update_footer_controls();
        let (prov, key) = {
            let cfg = self.config.borrow();
            (cfg.gif_provider.clone(), cfg.gif_api_key.clone())
        };
        self.media
            .request_gif_search(req_id, &prov, &key, &query, page, &cursor, Self::PAGE_SIZE);
    }

    pub fn on_remote_page_ready(
        &self,
        req_id: u64,
        page: usize,
        results: Vec<GifRecord>,
        next_cursor: String,
        has_more: bool,
        err: String,
    ) {
        let valid = {
            let mut st = self.state.borrow_mut();
            if req_id != st.search_req_id || st.mode != "browse" {
                false
            } else {
                st.fetching_remote = false;
                st.remote_page = page + 1;
                st.remote_cursor = next_cursor;
                st.has_more_remote = has_more;
                st.remote_error = err.clone();
                true
            }
        };
        if !valid {
            return;
        }
        let added = self.enqueue_entries(results);
        if added > 0 {
            self.append_batch(Self::PAGE_SIZE);
        } else if self.state.borrow().rendered_count == 0 {
            let q = self.state.borrow().query.trim().to_lowercase();
            let local_matches: Vec<GifRecord> = EXPRESSIONS
                .starter_gifs
                .iter()
                .filter(|e| {
                    q.is_empty()
                        || e.title.to_lowercase().contains(&q)
                        || e.tags.to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            if !local_matches.is_empty() {
                self.enqueue_entries(local_matches);
                self.append_batch(Self::PAGE_SIZE);
            } else {
                let raw_q = self.state.borrow().query.trim().to_string();
                let msg = if err.is_empty() {
                    format!("No GIFs found for “{raw_q}”")
                } else {
                    err
                };
                self.show_status(&msg);
            }
        } else if has_more && err.is_empty() {
            self.fetch_next_remote_page();
            return;
        }
        self.update_footer_controls();
    }

    pub fn on_gif_file_ready(&self, url: &str, path: &Path) {
        let tiles = self
            .state
            .borrow()
            .tiles_by_url
            .get(url)
            .cloned()
            .unwrap_or_default();
        for tile in tiles {
            tile.set_gif_file(path);
        }
        self.sync_visible_movies();
    }

    pub fn load_more_batch(&self) {
        let (has_buf, need_remote) = {
            let st = self.state.borrow();
            let hb = st.rendered_count < st.pool.len();
            let nr = st.mode == "browse" && st.has_more_remote && !st.fetching_remote;
            (hb, nr)
        };
        if has_buf {
            self.append_batch(Self::PAGE_SIZE);
            let should_prefetch = {
                let st = self.state.borrow();
                st.mode == "browse"
                    && (st.pool.len().saturating_sub(st.rendered_count)) < Self::PAGE_SIZE
                    && st.has_more_remote
                    && !st.fetching_remote
            };
            if should_prefetch {
                self.fetch_next_remote_page();
            }
        } else if need_remote {
            self.fetch_next_remote_page();
        }
    }

    fn on_toggle_fav(&self, entry: GifRecord) {
        let is_fav = {
            let mut cfg = self.config.borrow_mut();
            let exists = cfg.favorite_gifs.iter().any(|g| g.full_url == entry.full_url);
            if exists {
                cfg.favorite_gifs.retain(|g| g.full_url != entry.full_url);
                let _ = cfg.save();
                false
            } else {
                cfg.favorite_gifs.insert(0, entry.clone());
                let _ = cfg.save();
                true
            }
        };
        (self.callbacks.on_toast)(if is_fav {
            "Added to Favorites".to_string()
        } else {
            "Removed from Favorites".to_string()
        });
        self.sync_controls();
        if self.state.borrow().mode == "favorites" {
            self.reset_view();
        } else {
            let tiles = self.state.borrow().all_tiles.clone();
            for tile in tiles {
                if tile.entry().full_url == entry.full_url {
                    tile.set_favorite(is_fav);
                }
            }
        }
    }

    fn on_tile_clicked(&self, entry: GifRecord) {
        let paste_mode = {
            let mut cfg = self.config.borrow_mut();
            cfg.record_recent_gif(entry.clone());
            cfg.gif_paste_mode.clone()
        };
        self.sync_controls();
        if paste_mode == "image" {
            if let Some(cached) = self.media.get_cached_gif_path(&entry.preview_url) {
                (self.callbacks.on_paste_image)(cached);
                return;
            }
        }
        (self.callbacks.on_paste_url)(entry.full_url);
    }

    fn apply_kb_focus(&self, target_idx: usize) {
        if target_idx >= self.state.borrow().all_tiles.len() {
            self.load_more_batch();
        }
        let (old_tile, cur_tile) = {
            let mut st = self.state.borrow_mut();
            if st.all_tiles.is_empty() {
                return;
            }
            let new_idx = target_idx.min(st.all_tiles.len() - 1);
            let old = st.all_tiles.get(st.kb_idx).cloned();
            st.kb_idx = new_idx;
            let cur = st.all_tiles.get(new_idx).cloned();
            (old, cur)
        };
        if let Some(t) = old_tile {
            t.set_kb_focused(false);
        }
        if let Some(t) = cur_tile {
            t.set_kb_focused(true);
            scroll_widget_into_view(&self.scroll, &t.widget);
        }
    }

    pub fn move_selection(&self, dc: i32, dr: i32) -> bool {
        let len = self.state.borrow().all_tiles.len();
        if len == 0 {
            return false;
        }
        let cur = self.state.borrow().kb_idx as i32;
        let next = (cur + dc + dr * 2).max(0) as usize;
        self.apply_kb_focus(next);
        true
    }

    pub fn activate_current(&self) -> bool {
        let entry = {
            let st = self.state.borrow();
            st.all_tiles.get(st.kb_idx).map(|t| t.entry())
        };
        if let Some(e) = entry {
            self.on_tile_clicked(e);
            return true;
        }
        false
    }
}

// ── KaomojiTab (194+ items, 2-col + full-width ASCII art/banners) ───────

struct KaomojiState {
    category: String,
    query: String,
    indexed: Vec<(String, String, String)>,
    all_items: Vec<(String, String)>,
    kw_by_art: HashMap<String, String>,
    rendered: Vec<(String, String, gtk::Button)>,
    kb_idx: usize,
}

#[derive(Clone)]
pub struct KaomojiTab {
    pub widget: gtk::Box,
    config: Rc<RefCell<ClipFloatConfig>>,
    callbacks: ExpressionTabCallbacks,
    cat_bar: HorizontalPillBar,
    cat_btns: Rc<HashMap<String, gtk::Button>>,
    clear_recent_btn: gtk::Button,
    scroll: gtk::ScrolledWindow,
    state: Rc<RefCell<KaomojiState>>,
}

impl KaomojiTab {
    pub fn new(config: Rc<RefCell<ClipFloatConfig>>, callbacks: ExpressionTabCallbacks) -> Self {
        let data = &*EXPRESSIONS;
        let mut indexed = Vec::new();
        let mut all_items = Vec::new();
        let mut kw_by_art = HashMap::new();
        for (cat_name, items) in &data.kaomoji_categories {
            let cat_l = cat_name.to_lowercase();
            for (text, keywords) in items {
                indexed.push((text.clone(), keywords.clone(), cat_l.clone()));
                all_items.push((text.clone(), keywords.clone()));
                kw_by_art
                    .entry(text.clone())
                    .or_insert_with(|| keywords.clone());
            }
        }

        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let bar_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let cat_bar = HorizontalPillBar::new(5);
        let mut cat_btns = HashMap::new();
        let mut names = vec!["All".to_string(), "Recent".to_string()];
        for (cat_name, _) in &data.kaomoji_categories {
            names.push(cat_name.clone());
        }
        for cat in &names {
            let btn = gtk::Button::with_label(cat);
            btn.style_context().add_class("filter-pill");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            set_pointer_cursor(&btn);
            cat_bar.add_widget(&btn);
            cat_btns.insert(cat.clone(), btn);
        }
        bar_row.pack_start(&cat_bar.widget, true, true, 0);

        let clear_recent_btn = gtk::Button::with_label("Clear");
        clear_recent_btn.style_context().add_class("chip-btn");
        clear_recent_btn.set_relief(gtk::ReliefStyle::None);
        clear_recent_btn.set_can_focus(false);
        clear_recent_btn.set_tooltip_text(Some("Clear recent kaomojis"));
        clear_recent_btn.set_no_show_all(true);
        set_pointer_cursor(&clear_recent_btn);
        bar_row.pack_end(&clear_recent_btn, false, false, 0);
        root.pack_start(&bar_row, false, false, 0);

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_shadow_type(gtk::ShadowType::None);
        scroll.set_propagate_natural_height(false);
        scroll.set_propagate_natural_width(false);
        scroll.set_can_focus(false);
        root.pack_start(&scroll, true, true, 0);

        let cat_btns = Rc::new(cat_btns);
        let state = Rc::new(RefCell::new(KaomojiState {
            category: "All".to_string(),
            query: String::new(),
            indexed,
            all_items,
            kw_by_art,
            rendered: Vec::new(),
            kb_idx: 0,
        }));

        let tab = Self {
            widget: root,
            config,
            callbacks,
            cat_bar,
            cat_btns: Rc::clone(&cat_btns),
            clear_recent_btn: clear_recent_btn.clone(),
            scroll,
            state,
        };

        for (cat, btn) in cat_btns.iter() {
            let t = tab.clone();
            let c = cat.clone();
            btn.connect_clicked(move |_| t.set_category(&c));
        }
        {
            let t = tab.clone();
            clear_recent_btn.connect_clicked(move |_| {
                t.config.borrow_mut().clear_recent_kaomojis();
                t.sync_cats();
                t.refresh(None);
                (t.callbacks.on_toast)("Cleared recent kaomojis".to_string());
            });
        }
        tab.sync_cats();
        tab
    }

    fn sync_cats(&self) {
        let cur = self.state.borrow().category.clone();
        for (cat, btn) in self.cat_btns.iter() {
            let sc = btn.style_context();
            if *cat == cur {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
        self.clear_recent_btn
            .set_visible(cur == "Recent" && !self.config.borrow().recent_kaomojis.is_empty());
    }

    fn set_category(&self, cat: &str) {
        self.state.borrow_mut().category = cat.to_string();
        self.sync_cats();
        if let Some(btn) = self.cat_btns.get(cat) {
            self.cat_bar.ensure_widget_visible(btn);
        }
        self.refresh(None);
    }

    pub fn set_query(&self, q: &str) {
        self.refresh(Some(q));
    }

    pub fn refresh(&self, query: Option<&str>) {
        if let Some(q) = query {
            self.state.borrow_mut().query = q.to_string();
        }
        self.sync_cats();

        let items: Vec<(String, String)> = {
            let st = self.state.borrow();
            let q = st.query.trim().to_lowercase();
            let cfg = self.config.borrow();
            if !q.is_empty() {
                let tokens: Vec<&str> = q.split_whitespace().collect();
                st.indexed
                    .iter()
                    .filter(|(art, kw, cat_l)| {
                        let kw_l = kw.to_lowercase();
                        let art_l = art.to_lowercase();
                        tokens
                            .iter()
                            .all(|t| kw_l.contains(t) || cat_l.contains(t) || art_l.contains(t))
                    })
                    .map(|(a, kw, _)| (a.clone(), kw.clone()))
                    .collect()
            } else if st.category == "Recent" {
                cfg.recent_kaomojis
                    .iter()
                    .map(|k| {
                        (
                            k.clone(),
                            st.kw_by_art
                                .get(k)
                                .cloned()
                                .unwrap_or_else(|| "recent".to_string()),
                        )
                    })
                    .collect()
            } else if st.category == "All" {
                st.all_items.clone()
            } else {
                EXPRESSIONS
                    .kaomoji_categories
                    .iter()
                    .find(|(name, _)| *name == st.category)
                    .map(|(_, items)| items.clone())
                    .unwrap_or_default()
            }
        };

        clear_container(&self.scroll);
        let grid = gtk::Grid::new();
        grid.set_column_spacing(8);
        grid.set_row_spacing(8);
        grid.set_column_homogeneous(true);
        grid.set_margin_top(3);
        grid.set_margin_end(4);
        grid.set_margin_bottom(8);
        grid.set_valign(gtk::Align::Start);

        {
            let mut st = self.state.borrow_mut();
            st.rendered.clear();
            st.kb_idx = 0;
        }

        if items.is_empty() {
            let lbl = gtk::Label::new(Some("No matching kaomojis or ASCII art"));
            lbl.style_context().add_class("meta-label");
            lbl.set_margin_top(36);
            grid.attach(&lbl, 0, 0, 2, 1);
            grid.show_all();
            self.scroll.add(&grid);
            return;
        }

        let mut row = 0i32;
        let mut col = 0i32;
        let mut row_h = 0i32;
        let mut pending: Option<gtk::Button> = None;
        let mut rendered = Vec::with_capacity(items.len());

        for (art, kw) in items {
            let lines: Vec<&str> = art.lines().collect();
            let is_multiline = lines.len() > 1;
            let max_line = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
            let is_divider = !is_multiline
                && ["═", "─", "━", "▀", "▓", "«"]
                    .iter()
                    .any(|ch| art.contains(ch));
            let is_full_width = is_divider || max_line > 19;
            let h = if is_multiline {
                ((lines.len() as i32) * 14 + 16).max(69)
            } else {
                40
            };

            let btn = gtk::Button::with_label(&art);
            btn.style_context()
                .add_class(if is_multiline { "ascii-art-tile" } else { "kaomoji-tile" });
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            btn.set_hexpand(true);
            btn.set_tooltip_text(Some(&kw));
            set_pointer_cursor(&btn);

            {
                let t = self.clone();
                let a = art.clone();
                btn.connect_clicked(move |_| t.pick_kaomoji(&a));
            }
            {
                let cb = Rc::clone(&self.callbacks.on_hover_hint);
                let hint = kw.clone();
                btn.connect_enter_notify_event(move |_, _| {
                    cb(hint.clone());
                    glib::Propagation::Proceed
                });
            }

            if is_full_width {
                if pending.is_some() {
                    row += 1;
                    col = 0;
                    row_h = 0;
                    pending = None;
                }
                btn.set_size_request(-1, h);
                grid.attach(&btn, 0, row, 2, 1);
                row += 1;
            } else if col == 0 {
                btn.set_size_request(-1, h);
                grid.attach(&btn, 0, row, 1, 1);
                pending = Some(btn.clone());
                row_h = h;
                col = 1;
            } else {
                let matched_h = row_h.max(h);
                if let Some(prev) = pending.take() {
                    prev.set_size_request(-1, matched_h);
                }
                btn.set_size_request(-1, matched_h);
                grid.attach(&btn, 1, row, 1, 1);
                row += 1;
                col = 0;
                row_h = 0;
            }
            rendered.push((art, kw, btn));
        }

        self.state.borrow_mut().rendered = rendered;
        grid.show_all();
        self.scroll.add(&grid);
        self.scroll.vadjustment().set_value(0.0);
        self.apply_kb_focus(0, false);
    }

    fn pick_kaomoji(&self, kao: &str) {
        self.config.borrow_mut().record_recent("kaomojis", kao);
        (self.callbacks.on_insert)(kao.to_string());
    }

    fn apply_kb_focus(&self, target_idx: usize, emit_hint: bool) {
        let (old_btn, cur_btn, hint) = {
            let mut st = self.state.borrow_mut();
            if st.rendered.is_empty() {
                return;
            }
            let new_idx = target_idx.min(st.rendered.len() - 1);
            let old = st.rendered.get(st.kb_idx).map(|x| x.2.clone());
            st.kb_idx = new_idx;
            let cur = st.rendered.get(new_idx).map(|x| (x.2.clone(), x.1.clone()));
            (old, cur.as_ref().map(|x| x.0.clone()), cur.map(|x| x.1))
        };
        if let Some(b) = old_btn {
            b.style_context().remove_class("kb-focused");
        }
        if let Some(b) = cur_btn {
            b.style_context().add_class("kb-focused");
            scroll_widget_into_view(&self.scroll, &b);
        }
        if emit_hint {
            if let Some(h) = hint {
                (self.callbacks.on_hover_hint)(h);
            }
        }
    }

    pub fn move_selection(&self, dc: i32, dr: i32) -> bool {
        let (len, cur, is_wide) = {
            let st = self.state.borrow();
            let wide = st
                .rendered
                .get(st.kb_idx)
                .map(|(art, _, _)| art.lines().map(|l| l.chars().count()).max().unwrap_or(0) > 19)
                .unwrap_or(false);
            (st.rendered.len(), st.kb_idx as i32, wide)
        };
        if len == 0 {
            return false;
        }
        let step = if dc != 0 {
            dc
        } else if is_wide {
            dr
        } else {
            dr * 2
        };
        let next = (cur + step).clamp(0, (len as i32) - 1) as usize;
        self.apply_kb_focus(next, true);
        true
    }

    pub fn activate_current(&self) -> bool {
        let art = {
            let st = self.state.borrow();
            st.rendered.get(st.kb_idx).map(|x| x.0.clone())
        };
        if let Some(a) = art {
            self.pick_kaomoji(&a);
            return true;
        }
        false
    }
}

// ── SymbolsTab (7 symmetric columns, 48x50 tiles) ───────────────────────

struct SymbolsState {
    category: String,
    query: String,
    indexed: Vec<(String, String, String)>,
    all_items: Vec<(String, String)>,
    name_by_sym: HashMap<String, String>,
    rendered: Vec<(String, String, gtk::Button)>,
    kb_idx: usize,
}

#[derive(Clone)]
pub struct SymbolsTab {
    pub widget: gtk::Box,
    config: Rc<RefCell<ClipFloatConfig>>,
    callbacks: ExpressionTabCallbacks,
    cat_bar: HorizontalPillBar,
    cat_btns: Rc<HashMap<String, gtk::Button>>,
    clear_recent_btn: gtk::Button,
    scroll: gtk::ScrolledWindow,
    state: Rc<RefCell<SymbolsState>>,
}

impl SymbolsTab {
    const COLS: usize = 7;

    pub fn new(config: Rc<RefCell<ClipFloatConfig>>, callbacks: ExpressionTabCallbacks) -> Self {
        let data = &*EXPRESSIONS;
        let mut indexed = Vec::new();
        let mut all_items = Vec::new();
        let mut name_by_sym = HashMap::new();
        for (cat_name, items) in &data.symbol_categories {
            let cat_l = cat_name.to_lowercase();
            for (text, keywords) in items {
                indexed.push((text.clone(), keywords.clone(), cat_l.clone()));
                all_items.push((text.clone(), keywords.clone()));
                name_by_sym
                    .entry(text.clone())
                    .or_insert_with(|| keywords.clone());
            }
        }

        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let bar_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let cat_bar = HorizontalPillBar::new(3);
        let mut cat_btns = HashMap::new();
        let mut names = vec!["All".to_string(), "Recent".to_string()];
        for (cat_name, _) in &data.symbol_categories {
            names.push(cat_name.clone());
        }
        for cat in &names {
            let short = match cat.as_str() {
                "Checks & UI" => "UI",
                "Punctuation" => "Punct",
                other => other,
            };
            let btn = gtk::Button::with_label(short);
            btn.style_context().add_class("filter-pill");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            set_pointer_cursor(&btn);
            cat_bar.add_widget(&btn);
            cat_btns.insert(cat.clone(), btn);
        }
        bar_row.pack_start(&cat_bar.widget, true, true, 0);

        let clear_recent_btn = gtk::Button::with_label("Clear");
        clear_recent_btn.style_context().add_class("chip-btn");
        clear_recent_btn.set_relief(gtk::ReliefStyle::None);
        clear_recent_btn.set_can_focus(false);
        clear_recent_btn.set_tooltip_text(Some("Clear recent symbols"));
        clear_recent_btn.set_no_show_all(true);
        set_pointer_cursor(&clear_recent_btn);
        bar_row.pack_end(&clear_recent_btn, false, false, 0);
        root.pack_start(&bar_row, false, false, 0);

        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_shadow_type(gtk::ShadowType::None);
        scroll.set_propagate_natural_height(false);
        scroll.set_propagate_natural_width(false);
        scroll.set_can_focus(false);
        root.pack_start(&scroll, true, true, 0);

        let cat_btns = Rc::new(cat_btns);
        let state = Rc::new(RefCell::new(SymbolsState {
            category: "All".to_string(),
            query: String::new(),
            indexed,
            all_items,
            name_by_sym,
            rendered: Vec::new(),
            kb_idx: 0,
        }));

        let tab = Self {
            widget: root,
            config,
            callbacks,
            cat_bar,
            cat_btns: Rc::clone(&cat_btns),
            clear_recent_btn: clear_recent_btn.clone(),
            scroll,
            state,
        };

        for (cat, btn) in cat_btns.iter() {
            let t = tab.clone();
            let c = cat.clone();
            btn.connect_clicked(move |_| t.set_category(&c));
        }
        {
            let t = tab.clone();
            clear_recent_btn.connect_clicked(move |_| {
                t.config.borrow_mut().clear_recent_symbols();
                t.sync_cats();
                t.refresh(None);
                (t.callbacks.on_toast)("Cleared recent symbols".to_string());
            });
        }
        tab.sync_cats();
        tab
    }

    fn sync_cats(&self) {
        let cur = self.state.borrow().category.clone();
        for (cat, btn) in self.cat_btns.iter() {
            let sc = btn.style_context();
            if *cat == cur {
                sc.add_class("active");
            } else {
                sc.remove_class("active");
            }
        }
        self.clear_recent_btn
            .set_visible(cur == "Recent" && !self.config.borrow().recent_symbols.is_empty());
    }

    fn set_category(&self, cat: &str) {
        self.state.borrow_mut().category = cat.to_string();
        self.sync_cats();
        if let Some(btn) = self.cat_btns.get(cat) {
            self.cat_bar.ensure_widget_visible(btn);
        }
        self.refresh(None);
    }

    pub fn set_query(&self, q: &str) {
        self.refresh(Some(q));
    }

    pub fn refresh(&self, query: Option<&str>) {
        if let Some(q) = query {
            self.state.borrow_mut().query = q.to_string();
        }
        self.sync_cats();

        let items: Vec<(String, String)> = {
            let st = self.state.borrow();
            let q = st.query.trim().to_lowercase();
            let cfg = self.config.borrow();
            if !q.is_empty() {
                let tokens: Vec<&str> = q.split_whitespace().collect();
                st.indexed
                    .iter()
                    .filter(|(s, n, cat_l)| {
                        let n_l = n.to_lowercase();
                        q == *s || tokens.iter().all(|t| n_l.contains(t) || cat_l.contains(t))
                    })
                    .map(|(s, n, _)| (s.clone(), n.clone()))
                    .collect()
            } else if st.category == "Recent" {
                cfg.recent_symbols
                    .iter()
                    .map(|s| {
                        (
                            s.clone(),
                            st.name_by_sym
                                .get(s)
                                .cloned()
                                .unwrap_or_else(|| "recent".to_string()),
                        )
                    })
                    .collect()
            } else if st.category == "All" {
                st.all_items.clone()
            } else {
                EXPRESSIONS
                    .symbol_categories
                    .iter()
                    .find(|(name, _)| *name == st.category)
                    .map(|(_, items)| items.clone())
                    .unwrap_or_default()
            }
        };

        clear_container(&self.scroll);
        let grid = gtk::Grid::new();
        grid.set_column_spacing(6);
        grid.set_row_spacing(7);
        grid.set_margin_top(4);
        grid.set_margin_end(4);
        grid.set_margin_bottom(8);
        grid.set_halign(gtk::Align::Center);
        grid.set_valign(gtk::Align::Start);

        {
            let mut st = self.state.borrow_mut();
            st.rendered.clear();
            st.kb_idx = 0;
        }

        if items.is_empty() {
            let lbl = gtk::Label::new(Some("No matching symbols"));
            lbl.style_context().add_class("meta-label");
            lbl.set_margin_top(36);
            grid.attach(&lbl, 0, 0, Self::COLS as i32, 1);
            grid.show_all();
            self.scroll.add(&grid);
            return;
        }

        let mut rendered = Vec::with_capacity(items.len());
        for (idx, (sym, name)) in items.into_iter().enumerate() {
            let nice = title_case(&name);
            let btn = gtk::Button::with_label(&sym);
            btn.style_context().add_class("symbol-tile");
            btn.set_relief(gtk::ReliefStyle::None);
            btn.set_can_focus(false);
            btn.set_size_request(48, 50);
            btn.set_tooltip_text(Some(&nice));
            set_pointer_cursor(&btn);

            {
                let t = self.clone();
                let s = sym.clone();
                btn.connect_clicked(move |_| t.pick_symbol(&s));
            }
            {
                let cb = Rc::clone(&self.callbacks.on_hover_hint);
                let h = nice.clone();
                btn.connect_enter_notify_event(move |_, _| {
                    cb(h.clone());
                    glib::Propagation::Proceed
                });
            }

            grid.attach(&btn, (idx % Self::COLS) as i32, (idx / Self::COLS) as i32, 1, 1);
            rendered.push((sym, nice, btn));
        }

        self.state.borrow_mut().rendered = rendered;
        grid.show_all();
        self.scroll.add(&grid);
        self.scroll.vadjustment().set_value(0.0);
        self.apply_kb_focus(0, false);
    }

    fn pick_symbol(&self, sym: &str) {
        self.config.borrow_mut().record_recent("symbols", sym);
        (self.callbacks.on_insert)(sym.to_string());
    }

    fn apply_kb_focus(&self, target_idx: usize, emit_hint: bool) {
        let (old_btn, cur_btn, hint) = {
            let mut st = self.state.borrow_mut();
            if st.rendered.is_empty() {
                return;
            }
            let new_idx = target_idx.min(st.rendered.len() - 1);
            let old = st.rendered.get(st.kb_idx).map(|x| x.2.clone());
            st.kb_idx = new_idx;
            let cur = st.rendered.get(new_idx).map(|x| (x.2.clone(), x.1.clone()));
            (old, cur.as_ref().map(|x| x.0.clone()), cur.map(|x| x.1))
        };
        if let Some(b) = old_btn {
            b.style_context().remove_class("kb-focused");
        }
        if let Some(b) = cur_btn {
            b.style_context().add_class("kb-focused");
            scroll_widget_into_view(&self.scroll, &b);
        }
        if emit_hint {
            if let Some(h) = hint {
                (self.callbacks.on_hover_hint)(h);
            }
        }
    }

    pub fn move_selection(&self, dc: i32, dr: i32) -> bool {
        let len = self.state.borrow().rendered.len();
        if len == 0 {
            return false;
        }
        let cur = self.state.borrow().kb_idx as i32;
        let next = (cur + dc + dr * Self::COLS as i32).clamp(0, (len as i32) - 1) as usize;
        self.apply_kb_focus(next, true);
        true
    }

    pub fn activate_current(&self) -> bool {
        let sym = {
            let st = self.state.borrow();
            st.rendered.get(st.kb_idx).map(|x| x.0.clone())
        };
        if let Some(s) = sym {
            self.pick_symbol(&s);
            return true;
        }
        false
    }
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(c) => format!("{}{}", c.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
