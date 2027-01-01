//! Interactive GTK3 widget-tree, overlay-free hit-testing, cursor-scoping, and drawer tests
//! for ClipFloat Rust v4.0.0.

use gdk::prelude::*;
use gtk::prelude::*;
use image::{ImageBuffer, Rgba};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clipfloat::config::{ClipFloatConfig, GifRecord};
use clipfloat::media_loader::MediaLoader;
use clipfloat::storage::ClipboardStore;
use clipfloat::styles::{install_app_css, ToggleSwitch};
use clipfloat::ui_popup::{
    ClipFloatPopup, PopupCallbacks, SHADOW_MARGIN, TAB_CLIPBOARD, TAB_EMOJI, TAB_GIF, TAB_KAOMOJI,
    TAB_SYMBOLS,
};
use clipfloat::uninstall::{perform_uninstall, UninstallPaths};
use clipfloat::x11_bridge::X11Bridge;

fn make_temp_dir(tag: &str) -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "clipfloat_ui_test_{tag}_{}_{ts}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn pump_gtk(ms: u64) {
    let deadline = std::time::Instant::now() + Duration::from_millis(ms);
    while std::time::Instant::now() < deadline {
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn count_overlays(widget: &gtk::Widget) -> usize {
    let mut n = if widget.is::<gtk::Overlay>() { 1 } else { 0 };
    if let Ok(container) = widget.clone().downcast::<gtk::Container>() {
        for child in container.children() {
            n += count_overlays(&child);
        }
    }
    n
}

fn count_widgets_with_class(widget: &gtk::Widget, class_name: &str) -> usize {
    let mut n = if widget.style_context().has_class(class_name) {
        1
    } else {
        0
    };
    if let Ok(container) = widget.clone().downcast::<gtk::Container>() {
        for child in container.children() {
            n += count_widgets_with_class(&child, class_name);
        }
    }
    n
}

fn count_click_swallowing_card_drawing_areas(widget: &gtk::Widget, inside_card: bool) -> usize {
    let now_inside = inside_card || widget.style_context().has_class("clipboard-card");
    let mut bad = 0;
    if now_inside && widget.is::<gtk::DrawingArea>() {
        // Only interactive SelectCircle (has BUTTON_PRESS_MASK) may be a DrawingArea inside a card;
        // decorative thumbnails / color swatches MUST be windowless so clicks paste the card!
        let mask = widget.events();
        if !mask.contains(gdk::EventMask::BUTTON_PRESS_MASK) {
            bad += 1;
        }
    }
    if let Ok(container) = widget.clone().downcast::<gtk::Container>() {
        for child in container.children() {
            bad += count_click_swallowing_card_drawing_areas(&child, now_inside);
        }
    }
    bad
}

fn find_blocking_overlay_drawing_areas(gw: &gdk::Window, parent_pass: bool) -> usize {
    let mut bad = 0;
    let cur_pass = gw.is_pass_through();
    if parent_pass && gw.is_visible() && !cur_pass {
        bad += 1;
    }
    for child in gw.children() {
        bad += find_blocking_overlay_drawing_areas(&child, cur_pass);
    }
    bad
}

fn collect_mapped_widgets_with_class(
    widget: &gtk::Widget,
    class_name: &str,
    out: &mut Vec<gtk::Widget>,
) {
    if widget.is_visible() && widget.is_mapped() && widget.style_context().has_class(class_name) {
        out.push(widget.clone());
    }
    if let Ok(container) = widget.clone().downcast::<gtk::Container>() {
        for child in container.children() {
            collect_mapped_widgets_with_class(&child, class_name, out);
        }
    }
}

fn collect_mapped_buttons_with_label_prefix(
    widget: &gtk::Widget,
    prefix: &str,
    out: &mut Vec<gtk::Button>,
) {
    if widget.is_visible() && widget.is_mapped() {
        if let Ok(btn) = widget.clone().downcast::<gtk::Button>() {
            if let Some(lbl) = btn.label() {
                if lbl.starts_with(prefix) {
                    out.push(btn);
                }
            }
        }
    }
    if let Ok(container) = widget.clone().downcast::<gtk::Container>() {
        for child in container.children() {
            collect_mapped_buttons_with_label_prefix(&child, prefix, out);
        }
    }
}

fn collect_mapped_gif_tiles(widget: &gtk::Widget, out: &mut Vec<gtk::DrawingArea>) {
    if widget.is_visible() && widget.is_mapped() {
        if let Ok(da) = widget.clone().downcast::<gtk::DrawingArea>() {
            if da.allocated_width() >= 100 && da.allocated_height() >= 90 {
                out.push(da);
            }
        }
    }
    if let Ok(container) = widget.clone().downcast::<gtk::Container>() {
        for child in container.children() {
            collect_mapped_gif_tiles(&child, out);
        }
    }
}

fn widget_rect_in_window(widget: &gtk::Widget, win: &gtk::Window) -> Option<(i32, i32, i32, i32)> {
    let (x, y) = widget.translate_coordinates(win, 0, 0)?;
    let w = widget.allocated_width();
    let h = widget.allocated_height();
    if w <= 0 || h <= 0 {
        return None;
    }
    Some((x, y, w, h))
}

#[derive(Clone, Copy)]
enum BackdropMode {
    SolidCyan,
    SolidMagenta,
    StripedCyanMagenta,
}

fn render_window_over_backdrop(
    win: &gtk::Window,
    mode: BackdropMode,
) -> (Vec<u8>, usize, i32, i32) {
    let w = win.allocated_width().max(412 + SHADOW_MARGIN * 2);
    let h = win.allocated_height().max(550 + SHADOW_MARGIN * 2);
    let mut alloc = win.allocation();
    if alloc.width() <= 1 || alloc.height() <= 1 {
        alloc = gtk::Allocation::new(0, 0, w, h);
    }
    win.size_allocate(&alloc);

    let mut surf = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
    {
        let cr = cairo::Context::new(&surf).unwrap();
        cr.push_group();
        win.draw(&cr);
        let group = cr.pop_group().unwrap();

        match mode {
            BackdropMode::SolidCyan => {
                cr.set_source_rgba(0.0, 1.0, 1.0, 1.0);
                let _ = cr.paint();
            }
            BackdropMode::SolidMagenta => {
                cr.set_source_rgba(1.0, 0.0, 1.0, 1.0);
                let _ = cr.paint();
            }
            BackdropMode::StripedCyanMagenta => {
                let stripe_h = 16.0;
                let mut y = 0.0;
                let mut idx = 0usize;
                while y < h as f64 {
                    if idx % 2 == 0 {
                        cr.set_source_rgba(0.0, 1.0, 1.0, 1.0);
                    } else {
                        cr.set_source_rgba(1.0, 0.0, 1.0, 1.0);
                    }
                    cr.rectangle(0.0, y, w as f64, stripe_h);
                    let _ = cr.fill();
                    y += stripe_h;
                    idx += 1;
                }
            }
        }

        let _ = cr.set_source(&group);
        let _ = cr.paint();
    }
    surf.flush();
    let stride = surf.stride() as usize;
    let data = surf.data().unwrap().to_vec();
    (data, stride, w, h)
}

fn sample_rgb(data: &[u8], stride: usize, x: i32, y: i32) -> (i32, i32, i32) {
    let off = (y as usize) * stride + (x as usize) * 4;
    let px = u32::from_ne_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
    let r = ((px >> 16) & 0xff) as i32;
    let g = ((px >> 8) & 0xff) as i32;
    let b = (px & 0xff) as i32;
    (r, g, b)
}

fn max_rgb_diff(a: (i32, i32, i32), b: (i32, i32, i32)) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs()).max((a.2 - b.2).abs())
}

fn verify_r1_gif_subtabs(popup: &ClipFloatPopup, cfg_rc: &Rc<RefCell<ClipFloatConfig>>) {
    popup.show_main_page();
    popup.click_master_tab_btn(TAB_CLIPBOARD);
    pump_gtk(60);
    let clip_heights = popup.filter_pill_heights();
    assert!(!clip_heights.is_empty(), "Clipboard filter pills must be visible");
    for &h in &clip_heights {
        assert!(h > 0 && h <= 26, "Clipboard filter pill height {h} out of range");
    }

    popup.click_master_tab_btn(TAB_EMOJI);
    pump_gtk(60);
    let mut emoji_pills = Vec::new();
    collect_mapped_widgets_with_class(
        popup.window.upcast_ref::<gtk::Widget>(),
        "filter-pill",
        &mut emoji_pills,
    );
    let emoji_heights: Vec<i32> = emoji_pills
        .iter()
        .map(|w| w.allocated_height())
        .filter(|&h| h > 0)
        .collect();
    assert!(!emoji_heights.is_empty(), "Emoji filter pills must be visible");
    for &h in &emoji_heights {
        assert!(h <= 26, "Emoji filter pill height {h} out of range");
    }

    popup.click_master_tab_btn(TAB_GIF);
    pump_gtk(80);
    let gif_heights = popup.gif_subtab_heights();
    assert_eq!(
        gif_heights.len(),
        5,
        "Expected all 5 visible GIF sub-tabs (Discover, History, Favs/Favorites, URL, +), got {:?}",
        gif_heights
    );
    let clip_ref = clip_heights[0];
    let emoji_ref = emoji_heights[0];
    for &gh in &gif_heights {
        assert!(
            gh > 0 && gh <= 26,
            "GIF sub-tab height {gh} must be <= 26px (all: {gif_heights:?})"
        );
        assert!(
            (gh - clip_ref).abs() <= 2,
            "GIF sub-tab height {gh}px differs by >2px from Clipboard filter pill {clip_ref}px"
        );
        assert!(
            (gh - emoji_ref).abs() <= 2,
            "GIF sub-tab height {gh}px differs by >2px from Emoji filter pill {emoji_ref}px"
        );
    }

    // Also test clear_history_btn height when visible in History mode
    cfg_rc.borrow_mut().recent_gifs.push(GifRecord {
        id: "hist-1".to_string(),
        title: "Sample".to_string(),
        preview_url: "https://example.com/a.gif".to_string(),
        full_url: "https://example.com/a.gif".to_string(),
        tags: "sample".to_string(),
    });
    let mut hist_btns = Vec::new();
    collect_mapped_buttons_with_label_prefix(
        popup.window.upcast_ref::<gtk::Widget>(),
        "Hist",
        &mut hist_btns,
    );
    assert!(!hist_btns.is_empty(), "History GIF sub-tab button not found");
    hist_btns[0].clicked();
    pump_gtk(60);

    let mut clear_btns = Vec::new();
    collect_mapped_buttons_with_label_prefix(
        popup.window.upcast_ref::<gtk::Widget>(),
        "Clear",
        &mut clear_btns,
    );
    assert!(
        !clear_btns.is_empty(),
        "GIF History Clear button must be visible when recent_gifs is non-empty"
    );
    let clear_h = clear_btns[0].allocated_height();
    assert!(
        clear_h > 0 && clear_h <= 26 && (clear_h - clip_ref).abs() <= 2,
        "GIF Clear button height {clear_h}px must match filter pills ({clip_ref}px) within 2px"
    );

    // Restore Discover mode and clean recent_gifs
    let mut disc_btns = Vec::new();
    collect_mapped_buttons_with_label_prefix(
        popup.window.upcast_ref::<gtk::Widget>(),
        "Discover",
        &mut disc_btns,
    );
    if let Some(b) = disc_btns.first() {
        b.clicked();
    }
    cfg_rc.borrow_mut().recent_gifs.clear();
    pump_gtk(50);
}

fn verify_r2_background_only_opacity(popup: &ClipFloatPopup) {
    popup.window.set_opacity(1.0);
    popup.set_panel_opacity(0.68);
    assert!((popup.panel_opacity() - 0.68).abs() < 1e-6);
    assert!(
        (popup.window_opacity() - 1.0).abs() < 1e-6,
        "window_opacity must remain 1.0 when panel_opacity is 0.68"
    );

    // 1. Clipboard tab verification
    popup.show_main_page();
    popup.click_master_tab_btn(TAB_CLIPBOARD);
    popup.click_filter_pill("all");
    pump_gtk(90);

    let (cyan_c, stride_c, w_c, h_c) =
        render_window_over_backdrop(&popup.window, BackdropMode::SolidCyan);
    let (mag_c, _, _, _) =
        render_window_over_backdrop(&popup.window, BackdropMode::SolidMagenta);
    let (stripe_c, _, _, _) =
        render_window_over_backdrop(&popup.window, BackdropMode::StripedCyanMagenta);

    // Shell pixel outside cards/pills (inside outer 14px horizontal shell padding) must blend
    let shell_x = SHADOW_MARGIN + 7;
    let shell_y = h_c / 2;
    let shell_cyan = sample_rgb(&cyan_c, stride_c, shell_x, shell_y);
    let shell_mag = sample_rgb(&mag_c, stride_c, shell_x, shell_y);
    assert!(
        shell_mag.0 - shell_cyan.0 >= 50,
        "Background shell at ({shell_x},{shell_y}) must be translucent (cyan={shell_cyan:?}, mag={shell_mag:?})"
    );
    let stripe_a = sample_rgb(&stripe_c, stride_c, shell_x, 16 * 10 + 8);
    let stripe_b = sample_rgb(&stripe_c, stride_c, shell_x, 16 * 11 + 8);
    assert!(
        max_rgb_diff(stripe_a, stripe_b) >= 35,
        "Striped backdrop should visibly show through translucent shell ({stripe_a:?} vs {stripe_b:?})"
    );

    // Active white filter pill ("All") must be 100% opaque (zero bleed-through)
    let mut active_pills = Vec::new();
    collect_mapped_widgets_with_class(
        popup.window.upcast_ref::<gtk::Widget>(),
        "filter-pill",
        &mut active_pills,
    );
    let active_pill = active_pills
        .into_iter()
        .find(|w| w.style_context().has_class("active"))
        .expect("Active Clipboard filter pill must exist");
    let (px, py, pw, ph) = widget_rect_in_window(&active_pill, &popup.window).unwrap();
    let pill_c = sample_rgb(&cyan_c, stride_c, px + 5.min(pw / 2), py + ph / 2);
    let pill_m = sample_rgb(&mag_c, stride_c, px + 5.min(pw / 2), py + ph / 2);
    assert_eq!(
        max_rgb_diff(pill_c, pill_m),
        0,
        "Active filter pill must be 100% opaque with zero bleed-through (cyan={pill_c:?}, mag={pill_m:?})"
    );

    // First clipboard card interior must be 100% opaque
    let mut cards = Vec::new();
    collect_mapped_widgets_with_class(
        popup.window.upcast_ref::<gtk::Widget>(),
        "clipboard-card",
        &mut cards,
    );
    assert!(!cards.is_empty(), "Expected visible clipboard cards");
    let (cx, cy, cw, ch) = cards
        .iter()
        .filter_map(|w| widget_rect_in_window(w, &popup.window))
        .find(|&(x, y, cw, ch)| {
            x >= SHADOW_MARGIN && y >= 0 && x + cw <= w_c - SHADOW_MARGIN && y + ch <= h_c - SHADOW_MARGIN - 36
        })
        .expect("Expected at least one on-screen clipboard card");
    let card_sx = cx + (cw / 2).max(8);
    let card_sy = cy + (ch - 6).max(4);
    let card_c = sample_rgb(&cyan_c, stride_c, card_sx, card_sy);
    let card_m = sample_rgb(&mag_c, stride_c, card_sx, card_sy);
    assert_eq!(
        max_rgb_diff(card_c, card_m),
        0,
        "Clipboard card must be 100% opaque with zero bleed-through (cyan={card_c:?}, mag={card_m:?})"
    );

    // 2. GIF tab verification (active white "Discover" pill + GIF tile + translucent shell)
    popup.click_master_tab_btn(TAB_GIF);
    pump_gtk(100);

    let (cyan_g, stride_g, w_g, h_g) =
        render_window_over_backdrop(&popup.window, BackdropMode::SolidCyan);
    let (mag_g, _, _, _) =
        render_window_over_backdrop(&popup.window, BackdropMode::SolidMagenta);
    let _ = (w_c, w_g);

    let gif_shell_c = sample_rgb(&cyan_g, stride_g, SHADOW_MARGIN + 7, h_g / 2);
    let gif_shell_m = sample_rgb(&mag_g, stride_g, SHADOW_MARGIN + 7, h_g / 2);
    assert!(
        gif_shell_m.0 - gif_shell_c.0 >= 50,
        "GIF tab shell must remain translucent (cyan={gif_shell_c:?}, mag={gif_shell_m:?})"
    );

    let mut gif_active_pills = Vec::new();
    collect_mapped_widgets_with_class(
        popup.window.upcast_ref::<gtk::Widget>(),
        "filter-pill",
        &mut gif_active_pills,
    );
    let discover_pill = gif_active_pills
        .into_iter()
        .find(|w| w.style_context().has_class("active"))
        .expect("Active GIF Discover pill must exist");
    let (dx, dy, dw, dh) = widget_rect_in_window(&discover_pill, &popup.window).unwrap();
    let disc_c = sample_rgb(&cyan_g, stride_g, dx + 5.min(dw / 2), dy + dh / 2);
    let disc_m = sample_rgb(&mag_g, stride_g, dx + 5.min(dw / 2), dy + dh / 2);
    assert_eq!(
        max_rgb_diff(disc_c, disc_m),
        0,
        "Active Discover GIF pill must be 100% opaque (cyan={disc_c:?}, mag={disc_m:?})"
    );

    let mut gif_tiles = Vec::new();
    collect_mapped_gif_tiles(popup.window.upcast_ref::<gtk::Widget>(), &mut gif_tiles);
    assert!(!gif_tiles.is_empty(), "Expected visible ModernGifTile widgets");
    let (tx, ty, tw, th) = gif_tiles
        .iter()
        .filter_map(|da| widget_rect_in_window(da.upcast_ref::<gtk::Widget>(), &popup.window))
        .find(|&(x, y, tw, th)| {
            x >= SHADOW_MARGIN && y >= 0 && x + tw <= w_g - SHADOW_MARGIN && y + th <= h_g - SHADOW_MARGIN - 36
        })
        .expect("Expected at least one on-screen ModernGifTile");
    let tile_c = sample_rgb(&cyan_g, stride_g, tx + tw / 2, ty + th / 2);
    let tile_m = sample_rgb(&mag_g, stride_g, tx + tw / 2, ty + th / 2);
    assert_eq!(
        max_rgb_diff(tile_c, tile_m),
        0,
        "GIF tile must be 100% opaque with zero bleed-through (cyan={tile_c:?}, mag={tile_m:?})"
    );

    popup.set_panel_opacity(0.99);
    popup.window.set_opacity(0.0);
}

fn verify_r3_settings_uninstall(
    popup: &ClipFloatPopup,
    uninstall_calls: &Rc<Cell<usize>>,
    uninstall_action: &Rc<RefCell<Option<Box<dyn Fn()>>>>,
) {
    let tmp = make_temp_dir("ui_uninstall");
    let home_dir = tmp.join("home");
    let bin_dir = home_dir.join(".local/bin");
    let config_home = home_dir.join(".config");
    let autostart_file = config_home.join("autostart/clipfloat.desktop");
    let data_dir = home_dir.join(".local/share/clipfloat");
    let sock_path = tmp.join("clipfloat.sock");
    let i3_cfg = config_home.join("i3/config");
    let source_repo = tmp.join("clipfloat-repo");

    fs::create_dir_all(&bin_dir).unwrap();
    fs::create_dir_all(autostart_file.parent().unwrap()).unwrap();
    fs::create_dir_all(&data_dir).unwrap();
    fs::create_dir_all(i3_cfg.parent().unwrap()).unwrap();
    fs::create_dir_all(&source_repo).unwrap();

    fs::write(bin_dir.join("clipfloat"), b"bin").unwrap();
    fs::write(bin_dir.join("clipfloat-trigger"), b"trig").unwrap();
    fs::write(&autostart_file, "[Desktop Entry]\nName=ClipFloat\n").unwrap();
    fs::write(data_dir.join("history.db"), b"db").unwrap();
    fs::write(data_dir.join("config.json"), "{}").unwrap();
    fs::write(&sock_path, b"sock").unwrap();
    fs::write(
        &i3_cfg,
        "bindsym $mod+Return exec xterm\nbindsym $mod+v exec clipfloat-trigger toggle\n",
    )
    .unwrap();
    fs::write(source_repo.join("Cargo.toml"), "[package]\nname=\"clipfloat\"\n").unwrap();

    let paths = UninstallPaths {
        bin_dir: bin_dir.clone(),
        autostart_file: autostart_file.clone(),
        data_dir: data_dir.clone(),
        extra_dirs: Vec::new(),
        socket_paths: vec![sock_path.clone()],
        config_home: config_home.clone(),
        home_dir: home_dir.clone(),
    };
    *uninstall_action.borrow_mut() = Some(Box::new(move || {
        let rep = perform_uninstall(&paths, false);
        assert!(rep.errors.is_empty(), "uninstall errors: {:?}", rep.errors);
    }));

    // Open Settings drawer and click Uninstall
    popup.click_settings_btn();
    pump_gtk(40);
    assert_eq!(popup.current_page_name(), "settings");

    // 1. Cancel keeps everything intact
    popup.click_uninstall_btn();
    pump_gtk(40);
    let dlg_cancel = popup
        .active_uninstall_dialog()
        .expect("Uninstall confirmation dialog must open");
    assert!(dlg_cancel.is_visible());
    dlg_cancel.set_opacity(0.0);
    dlg_cancel.move_(-5000, -5000);
    popup.respond_uninstall_dialog(gtk::ResponseType::Cancel);
    pump_gtk(40);
    assert!(popup.active_uninstall_dialog().is_none());
    assert_eq!(uninstall_calls.get(), 0);
    assert!(bin_dir.join("clipfloat").is_file());
    assert!(data_dir.join("history.db").is_file());

    // 2. DeleteEvent (window close button) keeps everything intact
    popup.click_uninstall_btn();
    pump_gtk(40);
    let dlg_del = popup
        .active_uninstall_dialog()
        .expect("Uninstall confirmation dialog must reopen");
    assert!(dlg_del.is_visible());
    dlg_del.set_opacity(0.0);
    dlg_del.move_(-5000, -5000);
    let ev = gdk::Event::new(gdk::EventType::Delete);
    let _: bool = dlg_del.emit_by_name("delete-event", &[&ev]);
    pump_gtk(40);
    assert!(popup.active_uninstall_dialog().is_none());
    assert_eq!(uninstall_calls.get(), 0);
    assert!(bin_dir.join("clipfloat-trigger").is_file());
    assert!(autostart_file.is_file());

    // 3. Accept triggers on_uninstall_confirmed and removes isolated footprint while keeping source_repo
    popup.click_uninstall_btn();
    pump_gtk(40);
    let dlg_ok = popup
        .active_uninstall_dialog()
        .expect("Uninstall confirmation dialog must open for Accept");
    assert!(dlg_ok.is_visible());
    dlg_ok.set_opacity(0.0);
    dlg_ok.move_(-5000, -5000);
    popup.respond_uninstall_dialog(gtk::ResponseType::Accept);
    pump_gtk(40);
    assert!(popup.active_uninstall_dialog().is_none());
    assert_eq!(uninstall_calls.get(), 1);

    assert!(!bin_dir.join("clipfloat").exists());
    assert!(!bin_dir.join("clipfloat-trigger").exists());
    assert!(!autostart_file.exists());
    assert!(!data_dir.exists());
    assert!(!sock_path.exists());
    let i3_after = fs::read_to_string(&i3_cfg).unwrap();
    assert!(!i3_after.contains("clipfloat"));
    assert!(i3_after.contains("xterm"));
    assert!(source_repo.join("Cargo.toml").is_file());

    *uninstall_action.borrow_mut() = None;
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_gtk3_popup_interactive_and_overlay_free() {
    let has_broadway = std::env::var("GDK_BACKEND").ok().as_deref() == Some("broadway")
        && std::env::var_os("BROADWAY_DISPLAY").is_some();
    if !has_broadway
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        eprintln!("[skip] No DISPLAY available in headless sandbox; run with X11 display to verify GTK3 UI.");
        return;
    }
    if gtk::init().is_err() {
        eprintln!("[skip] gtk::init() unavailable in this environment.");
        return;
    }

    install_app_css();
    let tmp = make_temp_dir("popup");
    let store = ClipboardStore::open(Some(tmp.join("test.db")), Some(tmp.join("blobs"))).unwrap();

    let mut cfg = ClipFloatConfig::default();
    cfg.path = Some(tmp.join("config.json"));
    cfg.window_width = 412;
    cfg.window_height = 550;

    // Seed 6 diverse clipboard items
    let ssh = store
        .add_text(
            "ssh -i ~/.ssh/id_ed25519 user@cluster.42.fr",
            &cfg,
            "terminator",
            "text/plain",
            None,
        )
        .unwrap();
    store.try_toggle_pin(ssh.id, 15);
    std::thread::sleep(Duration::from_millis(4));

    let img_buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(64, 48, Rgba([106, 204, 251, 255]));
    let mut png_bytes = Vec::new();
    {
        let mut cur = std::io::Cursor::new(&mut png_bytes);
        image::DynamicImage::ImageRgba8(img_buf)
            .write_to(&mut cur, image::ImageOutputFormat::Png)
            .unwrap();
    }
    let img_item = store.add_image(&png_bytes, 64, 48, &cfg, "eog").unwrap();
    std::thread::sleep(Duration::from_millis(4));

    store.add_text("#60CDFF", &cfg, "code", "text/plain", None).unwrap();
    std::thread::sleep(Duration::from_millis(4));
    store
        .add_text("https://github.com/ysorazx/ClipFloat", &cfg, "zen", "text/plain", None)
        .unwrap();
    std::thread::sleep(Duration::from_millis(4));
    store
        .add_text("Plain prose clipboard entry", &cfg, "zen", "text/plain", None)
        .unwrap();
    std::thread::sleep(Duration::from_millis(4));
    store
        .add_text(
            "def fib(n):\n    return n if n < 2 else fib(n-1) + fib(n-2)",
            &cfg,
            "code",
            "text/plain",
            None,
        )
        .unwrap();

    let paused_events = Rc::new(RefCell::new(Vec::<bool>::new()));
    let paused_log = Rc::clone(&paused_events);
    let uninstall_calls = Rc::new(Cell::new(0usize));
    let uninstall_calls_cb = Rc::clone(&uninstall_calls);
    let uninstall_action: Rc<RefCell<Option<Box<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let uninstall_action_cb = Rc::clone(&uninstall_action);
    let cbs = PopupCallbacks {
        on_paste_item: Rc::new(|_| {}),
        on_copy_item: Rc::new(|_| {}),
        on_paste_text: Rc::new(|_, _| {}),
        on_copy_text: Rc::new(|_, _| {}),
        on_paste_expression: Rc::new(|_| {}),
        on_paste_gif_image: Rc::new(|_| {}),
        on_pause_toggled: Rc::new(move |b| paused_log.borrow_mut().push(b)),
        on_hotkey_apply: Rc::new(|_| {}),
        on_dump_hotkey_apply: Rc::new(|_| {}),
        on_history_cleared: Rc::new(|| {}),
        on_restart_requested: Rc::new(|| {}),
        on_queue_items: Rc::new(|_| {}),
        on_queue_clear: Rc::new(|| {}),
        on_queue_paste_next: Rc::new(|| {}),
        on_privacy_settings_changed: Rc::new(|| {}),
        on_auto_update_enabled: Rc::new(|| {}),
        on_uninstall_confirmed: Rc::new(move || {
            uninstall_calls_cb.set(uninstall_calls_cb.get() + 1);
            if let Some(ref f) = *uninstall_action_cb.borrow() {
                f();
            }
        }),
    };

    let cfg_rc = Rc::new(RefCell::new(cfg));
    let x11_rc = Rc::new(RefCell::new(X11Bridge::new()));
    let media = MediaLoader::new(50.0);
    let popup = ClipFloatPopup::new(
        store.clone(),
        Rc::clone(&cfg_rc),
        x11_rc,
        media.clone(),
        cbs,
    );

    // Keep off-screen and non-focus-stealing during automated inspection
    popup.window.set_accept_focus(false);
    popup.window.set_opacity(0.0);
    popup.window.move_(-5000, -5000);
    popup.window.show();
    popup.refresh_list();
    pump_gtk(120);

    // 1. ONLY root_overlay (for hidden PrivacyCurtain) may exist — ZERO click-blocking GtkOverlays
    //    on MasterTabButton, HeaderActionButton, ClipboardCard, or ScrolledWindow scroll fades!
    let overlay_count = count_overlays(popup.window.upcast_ref::<gtk::Widget>());
    assert_eq!(
        overlay_count, 1,
        "Expected strictly 1 GtkOverlay (root_overlay for PrivacyCurtain), found {overlay_count}"
    );

    // 2. Verify NO visible pass_through=false GdkWindow sits inside a pass_through=true wrapper
    if let Some(root_gw) = popup.window.window() {
        let bad = find_blocking_overlay_drawing_areas(&root_gw, false);
        assert_eq!(bad, 0, "Found {bad} click-blocking overlay GdkWindows!");
        // Top-level window cursor must NEVER be corrupted by child widgets
        assert!(
            root_gw.cursor().is_none(),
            "Top-level GtkWindow cursor was polluted by a child widget!"
        );
    }

    // 3. Minimum preferred width must fit inside configured default (412 + 28 = 440px)!
    let (min_w, _) = popup.window.preferred_width();
    assert!(
        min_w <= 412 + SHADOW_MARGIN * 2,
        "Popup minimum width ({min_w}px) exceeds configured 412px shell ({}px with shadow)!",
        412 + SHADOW_MARGIN * 2
    );

    // 4. All 5 Master Tab buttons must click & switch cleanly
    for tab in [TAB_EMOJI, TAB_GIF, TAB_KAOMOJI, TAB_SYMBOLS, TAB_CLIPBOARD] {
        popup.click_master_tab_btn(tab);
        pump_gtk(30);
        assert_eq!(popup.active_master_tab(), tab);
        assert_eq!(popup.current_page_name(), "main");
    }

    // 5. Dump, Settings, Pause, Keep-on-Top header buttons
    popup.click_dump_btn();
    pump_gtk(30);
    assert_eq!(popup.current_page_name(), "dump");
    popup.click_dump_btn();
    pump_gtk(30);
    assert_eq!(popup.current_page_name(), "main");

    popup.click_settings_btn();
    pump_gtk(30);
    assert_eq!(popup.current_page_name(), "settings");
    popup.click_settings_btn();
    pump_gtk(30);
    assert_eq!(popup.current_page_name(), "main");

    popup.click_pause_btn();
    assert!(popup.is_paused());
    popup.click_pause_btn();
    assert!(!popup.is_paused());
    assert_eq!(*paused_events.borrow(), vec![true, false]);

    popup.click_keep_btn();
    assert!(popup.is_keep_open());
    popup.click_keep_btn();
    assert!(!popup.is_keep_open());

    // 6. Filter pills & Search filtering
    assert_eq!(popup.visible_item_count(), 6);
    popup.click_filter_pill("pinned");
    assert_eq!(popup.visible_item_count(), 1);
    popup.click_filter_pill("images");
    assert_eq!(popup.visible_item_count(), 1);
    popup.click_filter_pill("links");
    assert_eq!(popup.visible_item_count(), 1);
    popup.click_filter_pill("code");
    assert_eq!(popup.visible_item_count(), 2); // fib + ssh command
    popup.click_filter_pill("all");
    assert_eq!(popup.visible_item_count(), 6);

    popup.search_entry().set_text("fib");
    pump_gtk(90);
    assert_eq!(popup.visible_item_count(), 1);
    popup.search_entry().set_text("");
    pump_gtk(60);
    assert_eq!(popup.visible_item_count(), 6);

    // 7. ToggleSwitch direct-input widget & child popup 100ms focus-handoff grace window
    let sw = ToggleSwitch::new(false);
    let toggled_val = Rc::new(Cell::new(false));
    let tv_c = Rc::clone(&toggled_val);
    sw.connect_toggled(move |v| tv_c.set(v));
    assert!(!sw.is_checked());
    sw.toggle();
    assert!(sw.is_checked());
    assert!(toggled_val.get());

    assert!(!popup.has_open_child_popup());
    popup.set_child_popup_open(true);
    assert!(popup.has_open_child_popup());
    popup.set_child_popup_open(false);
    // Guard stays active briefly so closing Settings dropdowns never dismisses ClipFloat
    assert!(popup.has_open_child_popup());
    pump_gtk(140);
    assert!(!popup.has_open_child_popup());

    // 8. Redundant standalone img-eye-btn must be completely removed from image cards,
    //    AND decorative thumbnails / color swatches must NOT be click-swallowing DrawingAreas!
    assert_eq!(
        count_widgets_with_class(popup.window.upcast_ref::<gtk::Widget>(), "img-eye-btn"),
        0,
        "Redundant img-eye-btn should not exist on image cards!"
    );
    assert_eq!(
        count_click_swallowing_card_drawing_areas(popup.window.upcast_ref::<gtk::Widget>(), false),
        0,
        "Found click-swallowing GtkDrawingArea inside ClipboardCard (blocks clicking image thumbnails / color swatches)!"
    );

    // 9. Inline Image Preview -> Click-to-Expand centered 75% screen Lightbox
    popup.open_image_preview_for_preview(img_item.id);
    pump_gtk(30);
    assert_eq!(popup.current_page_name(), "img_preview");
    assert!(!popup.is_image_lightbox_visible());

    assert!(popup.open_image_lightbox_for_preview(img_item.id, Some((0, 0, 1280, 720))));
    // Keep off-screen/transparent during automated test so it never flashes on user desktop
    let lb_win = popup.image_lightbox_window();
    lb_win.set_opacity(0.0);
    lb_win.move_(-5000, -5000);
    pump_gtk(120);
    assert!(popup.is_image_lightbox_visible());
    assert!(
        popup.has_open_child_popup(),
        "modal_open must guard ClipFloat while ImageLightbox is open"
    );
    let (fw, fh) = popup.image_lightbox_frame_size();
    assert!(fw >= 500 && fw <= (1280.0 * 0.75) as i32 + 2);
    assert!(fh >= 340 && fh <= (720.0 * 0.75) as i32 + 2);
    assert_eq!(
        (lb_win.allocated_width(), lb_win.allocated_height()),
        (1280, 720),
        "ImageLightbox window must allocate full monitor rect (1280x720)!"
    );

    popup.close_image_lightbox();
    pump_gtk(30);
    assert!(!popup.is_image_lightbox_visible());
    // Refocus grace window holds modal_open briefly so Mutter focus handoff cannot dismiss ClipFloat
    assert!(popup.has_open_child_popup());
    assert!(popup.is_visible(), "Closing lightbox must return to ClipFloat, not dismiss it!");
    pump_gtk(150);
    assert!(!popup.has_open_child_popup());
    assert!(popup.is_visible(), "ClipFloat must stay open after lightbox refocus settles!");
    assert_eq!(popup.current_page_name(), "img_preview");

    // 10. Verify default anti_screenshot is OFF and Panel Opacity applies cleanly
    assert!(!cfg_rc.borrow().anti_screenshot);
    popup.window.set_opacity(0.82);
    assert!((popup.window_opacity() - 0.82).abs() < 0.02);

    // 11. R1: GIF sub-tabs match compact filter pills across Clipboard & Emoji tabs
    verify_r1_gif_subtabs(&popup, &cfg_rc);

    // 12. R2: Background-only panel opacity (translucent shell + 100% opaque foreground)
    verify_r2_background_only_opacity(&popup);

    // 13. R3: Settings Uninstall confirmation dialog (Cancel / DeleteEvent / Accept)
    verify_r3_settings_uninstall(&popup, &uninstall_calls, &uninstall_action);

    // 14. Privacy Curtain preview + dismiss cleanup
    popup.show_privacy_curtain_for_preview();
    assert!(popup.is_privacy_curtain_visible());
    popup.dismiss();
    assert!(!popup.is_visible());
    assert!(!popup.is_privacy_curtain_visible());
    assert!(!popup.is_image_lightbox_visible());

    media.shutdown();
    popup.window.close();
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_updater_writes_primary_version_json() {
    use clipfloat::updater::{apply_https_update, read_local_version_info};
    use flate2::write::GzEncoder;
    use flate2::Compression;

    let tmp = make_temp_dir("upd_ver");
    let fake_data = tmp.join("data");
    let fake_bin = tmp.join("bin");
    fs::create_dir_all(&fake_data).unwrap();
    fs::create_dir_all(&fake_bin).unwrap();

    // Build a tiny prebuilt tarball containing Cargo.toml + bin/clipfloat + bin/clipfloat-trigger
    let mut tar_buf = Vec::new();
    {
        let enc = GzEncoder::new(&mut tar_buf, Compression::fast());
        let mut ar = tar::Builder::new(enc);
        let cargo_toml = b"[package]\nname = \"clipfloat\"\nversion = \"4.0.1\"\n";
        let mut h1 = tar::Header::new_gnu();
        h1.set_size(cargo_toml.len() as u64);
        h1.set_mode(0o644);
        h1.set_cksum();
        ar.append_data(&mut h1, "ClipFloat-main/Cargo.toml", &cargo_toml[..]).unwrap();

        let fake_exe = b"#!/bin/sh\necho ok\n";
        let mut h2 = tar::Header::new_gnu();
        h2.set_size(fake_exe.len() as u64);
        h2.set_mode(0o755);
        h2.set_cksum();
        ar.append_data(&mut h2, "ClipFloat-main/bin/clipfloat", &fake_exe[..]).unwrap();

        let mut h3 = tar::Header::new_gnu();
        h3.set_size(fake_exe.len() as u64);
        h3.set_mode(0o755);
        h3.set_cksum();
        ar.append_data(&mut h3, "ClipFloat-main/bin/clipfloat-trigger", &fake_exe[..]).unwrap();
        ar.finish().unwrap();
    }

    let (ok, msg) = apply_https_update(
        "deadbeef1234567890abcdef1234567890abcdef",
        Some(&tar_buf),
        Some(&fake_data),
        Some(&fake_bin),
    );
    assert!(ok, "apply_https_update failed: {msg}");
    assert!(fake_bin.join("clipfloat").is_file());
    assert!(fake_bin.join("clipfloat-trigger").is_file());
    let vf = fake_data.join(".version.json");
    assert!(vf.is_file(), ".version.json must be written to target dir");
    let raw = fs::read_to_string(&vf).unwrap();
    assert!(raw.contains("4.0.1") && raw.contains("deadbeef1234567890abcdef"));
    let _ = read_local_version_info();
    let _ = fs::remove_dir_all(&tmp);
}
