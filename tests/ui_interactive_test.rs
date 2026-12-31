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

use clipfloat::config::ClipFloatConfig;
use clipfloat::media_loader::MediaLoader;
use clipfloat::storage::ClipboardStore;
use clipfloat::styles::{install_app_css, ToggleSwitch};
use clipfloat::ui_popup::{
    ClipFloatPopup, PopupCallbacks, SHADOW_MARGIN, TAB_CLIPBOARD, TAB_EMOJI, TAB_GIF, TAB_KAOMOJI,
    TAB_SYMBOLS,
};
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

#[test]
fn test_gtk3_popup_interactive_and_overlay_free() {
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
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

    // 8. Redundant standalone img-eye-btn must be completely removed from image cards
    assert_eq!(
        count_widgets_with_class(popup.window.upcast_ref::<gtk::Widget>(), "img-eye-btn"),
        0,
        "Redundant img-eye-btn should not exist on image cards!"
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

    // 11. Privacy Curtain preview + dismiss cleanup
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
