//! Visual verification gallery renderer for ClipFloat Rust v4.0.0.
//! Runs inside a real GTK main loop so GDK FrameClock completes every layout pass cleanly.

use gtk::prelude::*;
use image::{ImageBuffer, Rgba};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use clipfloat::config::ClipFloatConfig;
use clipfloat::media_loader::MediaLoader;
use clipfloat::storage::ClipboardStore;
use clipfloat::styles::install_app_css;
use clipfloat::ui_installer::InstallerWindow;
use clipfloat::ui_popup::{
    ClipFloatPopup, PopupCallbacks, SHADOW_MARGIN, TAB_CLIPBOARD, TAB_EMOJI, TAB_GIF, TAB_KAOMOJI,
    TAB_SYMBOLS,
};
use clipfloat::x11_bridge::X11Bridge;

fn capture_window_with_backdrop(win: &gtk::Window, out_path: &PathBuf, striped: bool) {
    let w = win.allocated_width().max(200);
    let h = win.allocated_height().max(200);
    let mut alloc = win.allocation();
    if alloc.width() <= 1 || alloc.height() <= 1 {
        alloc = gtk::Allocation::new(0, 0, w, h);
    }
    win.size_allocate(&alloc);

    let surf = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
    let cr = cairo::Context::new(&surf).unwrap();
    cr.push_group();
    win.draw(&cr);
    let group = cr.pop_group().unwrap();

    if striped {
        // High-contrast striped + text backdrop to prove background-only panel opacity
        cr.set_source_rgba(18.0 / 255.0, 22.0 / 255.0, 30.0 / 255.0, 1.0);
        let _ = cr.paint();

        let stripe_w = 24.0;
        let mut x = -(h as f64);
        let mut idx = 0;
        while x < (w as f64) + (h as f64) {
            if idx % 3 == 0 {
                cr.set_source_rgba(106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0, 0.90);
            } else if idx % 3 == 1 {
                cr.set_source_rgba(245.0 / 255.0, 183.0 / 255.0, 73.0 / 255.0, 0.85);
            } else {
                cr.set_source_rgba(235.0 / 255.0, 238.0 / 255.0, 244.0 / 255.0, 0.85);
            }
            cr.move_to(x, 0.0);
            cr.line_to(x + stripe_w * 0.5, 0.0);
            cr.line_to(x + stripe_w * 0.5 + (h as f64) * 0.45, h as f64);
            cr.line_to(x + (h as f64) * 0.45, h as f64);
            cr.close_path();
            let _ = cr.fill();
            x += stripe_w;
            idx += 1;
        }

        cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(20.0);
        let mut y = 26.0;
        while y < h as f64 {
            cr.set_source_rgba(12.0 / 255.0, 14.0 / 255.0, 18.0 / 255.0, 0.95);
            cr.move_to(10.0, y + 1.0);
            let _ = cr.show_text("CLIPFLOAT OPACITY TEST 1234567890 ABCXYZ");
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
            cr.move_to(9.0, y);
            let _ = cr.show_text("CLIPFLOAT OPACITY TEST 1234567890 ABCXYZ");
            y += 32.0;
        }
    } else {
        cr.set_source_rgba(14.0 / 255.0, 15.0 / 255.0, 17.0 / 255.0, 1.0);
        let _ = cr.paint();
    }

    let _ = cr.set_source(&group);
    let _ = cr.paint();
    drop(cr);

    let mut f = fs::File::create(out_path).unwrap();
    surf.write_to_png(&mut f).unwrap();
    println!("Saved {} ({w}x{h})", out_path.display());
}

fn capture_window(win: &gtk::Window, out_path: &PathBuf) {
    capture_window_with_backdrop(win, out_path, false);
}

fn main() {
    gtk::init().expect("gtk::init failed");
    install_app_css();

    let out_dir = PathBuf::from("/tmp/cf_rs_gallery");
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let tmp_db = out_dir.join("demo.db");
    let tmp_blobs = out_dir.join("blobs");
    let store = ClipboardStore::open(Some(tmp_db), Some(tmp_blobs)).unwrap();
    let mut cfg = ClipFloatConfig::default();
    cfg.window_width = 412;
    cfg.window_height = 550;

    // Seed showcase items matching the golden Graphite reference!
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
    store.set_label(ssh.id, "ssh-42");

    std::thread::sleep(Duration::from_millis(5));
    let mut img_buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(480, 260);
    for (x, y, px) in img_buf.enumerate_pixels_mut() {
        let bg = (28 + (x * 40 / 480)) as u8;
        let curve_y = 130.0 + (x as f64 / 28.0).sin() * 48.0 - (x as f64 / 9.0);
        if ((y as f64) - curve_y).abs() < 3.0 {
            *px = Rgba([106, 204, 251, 255]);
        } else if (y as f64) > curve_y {
            *px = Rgba([bg, bg + 14, bg + 28, 255]);
        } else {
            *px = Rgba([bg, bg + 2, bg + 5, 255]);
        }
    }
    let mut png_bytes = Vec::new();
    {
        let mut cur = std::io::Cursor::new(&mut png_bytes);
        image::DynamicImage::ImageRgba8(img_buf)
            .write_to(&mut cur, image::ImageOutputFormat::Png)
            .unwrap();
    }
    let img_item = store.add_image(&png_bytes, 480, 260, &cfg, "zen").unwrap();
    std::thread::sleep(Duration::from_millis(5));
    let img_buf2: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(320, 180, Rgba([58, 92, 128, 255]));
    let mut png_bytes2 = Vec::new();
    {
        let mut cur = std::io::Cursor::new(&mut png_bytes2);
        image::DynamicImage::ImageRgba8(img_buf2)
            .write_to(&mut cur, image::ImageOutputFormat::Png)
            .unwrap();
    }
    let _img_item2 = store.add_image(&png_bytes2, 320, 180, &cfg, "eog").unwrap();

    std::thread::sleep(Duration::from_millis(5));
    store.add_text("#60CDFF", &cfg, "code", "text/plain", None);
    std::thread::sleep(Duration::from_millis(5));
    store.add_text(
        "https://github.com/ysorazx/ClipFloat",
        &cfg,
        "zen",
        "text/plain",
        None,
    );
    std::thread::sleep(Duration::from_millis(5));
    store.add_text(
        "git@github.com:Praxis1337/Sauron.git",
        &cfg,
        "zen",
        "text/plain",
        None,
    );
    std::thread::sleep(Duration::from_millis(5));
    let code_item = store
        .add_text(
            "def fib(n):\n    return n if n < 2 else fib(n-1) + fib(n-2)",
            &cfg,
            "code",
            "text/plain",
            None,
        )
        .unwrap();

    let cfg_rc = Rc::new(RefCell::new(cfg));
    let x11_rc = Rc::new(RefCell::new(X11Bridge::new()));
    let media = MediaLoader::new(50.0);

    let noop_cbs = PopupCallbacks {
        on_paste_item: Rc::new(|_| {}),
        on_copy_item: Rc::new(|_| {}),
        on_paste_text: Rc::new(|_, _| {}),
        on_copy_text: Rc::new(|_, _| {}),
        on_paste_expression: Rc::new(|_| {}),
        on_paste_gif_image: Rc::new(|_| {}),
        on_pause_toggled: Rc::new(|_| {}),
        on_hotkey_apply: Rc::new(|_| {}),
        on_dump_hotkey_apply: Rc::new(|_| {}),
        on_history_cleared: Rc::new(|| {}),
        on_restart_requested: Rc::new(|| {}),
        on_queue_items: Rc::new(|_| {}),
        on_queue_clear: Rc::new(|| {}),
        on_queue_paste_next: Rc::new(|| {}),
        on_privacy_settings_changed: Rc::new(|| {}),
        on_auto_update_enabled: Rc::new(|| {}),
        on_uninstall_confirmed: Rc::new(|| {}),
    };

    let popup = ClipFloatPopup::new(store.clone(), cfg_rc, x11_rc, media.clone(), noop_cbs);
    popup.window.resize(412 + SHADOW_MARGIN * 2, 550 + SHADOW_MARGIN * 2);
    popup.window.move_(60, 60);
    popup.window.show();
    popup.window.set_opacity(1.0);

    let installer = InstallerWindow::new_for_preview();
    installer.window.move_(520, 60);

    let steps: Vec<(&'static str, Box<dyn Fn(&ClipFloatPopup)>)> = vec![
        (
            "01_clipboard.png",
            Box::new(|p| {
                p.set_queue_state(3, 3);
                p.switch_master_tab(TAB_CLIPBOARD);
            }),
        ),
        (
            "02_emoji.png",
            Box::new(|p| {
                p.set_queue_state(0, 0);
                p.switch_master_tab(TAB_EMOJI);
            }),
        ),
        (
            "03_gif.png",
            Box::new(|p| {
                p.switch_master_tab(TAB_GIF);
            }),
        ),
        (
            "04_kaomoji.png",
            Box::new(|p| {
                p.switch_master_tab(TAB_KAOMOJI);
            }),
        ),
        (
            "05_symbols.png",
            Box::new(|p| {
                p.switch_master_tab(TAB_SYMBOLS);
            }),
        ),
        (
            "06_dump.png",
            Box::new(|p| {
                p.open_dump_drawer(None);
            }),
        ),
        (
            "07_settings.png",
            Box::new(|p| {
                p.open_settings_drawer();
            }),
        ),
        (
            "08_edit.png",
            Box::new(move |p| {
                p.open_edit_for_preview(code_item.id);
            }),
        ),
        (
            "09_image_preview.png",
            Box::new(move |p| {
                p.open_image_preview_for_preview(img_item.id);
            }),
        ),
        (
            "10_image_lightbox.png",
            Box::new(move |p| {
                p.open_image_preview_for_preview(img_item.id);
                let _ = p.open_image_lightbox_for_preview(img_item.id, Some((0, 0, 1280, 720)));
            }),
        ),
        (
            "11_images_filter.png",
            Box::new(|p| {
                p.show_main_page();
                p.switch_master_tab(TAB_CLIPBOARD);
                p.click_filter_pill("images");
            }),
        ),
        (
            "12_privacy_curtain.png",
            Box::new(|p| {
                p.click_filter_pill("all");
                p.show_privacy_curtain_for_preview();
            }),
        ),
        (
            "13_panel_opacity.png",
            Box::new(|p| {
                p.dismiss();
                p.window.show();
                p.window.set_opacity(1.0);
                p.show_main_page();
                p.switch_master_tab(TAB_CLIPBOARD);
                p.set_queue_state(2, 2);
                p.click_filter_pill("all");
                p.set_panel_opacity(0.68);
            }),
        ),
        (
            "14_installer_welcome.png",
            Box::new(|p| {
                p.dismiss();
            }),
        ),
        (
            "15_installer_progress.png",
            Box::new(|_| {}),
        ),
        (
            "16_installer_ready.png",
            Box::new(|_| {}),
        ),
    ];

    let step_idx = Rc::new(RefCell::new(0usize));
    let phase_capture = Rc::new(RefCell::new(false));
    let steps = Rc::new(steps);
    let p_loop = popup.clone();
    let inst_loop = installer.clone();
    let media_done = media.clone();

    glib::timeout_add_local(Duration::from_millis(240), move || {
        let idx = *step_idx.borrow();
        if idx >= steps.len() {
            p_loop.set_panel_opacity(0.99);
            p_loop.close_image_lightbox();
            inst_loop.window.hide();
            media_done.shutdown();
            println!("Gallery complete!");
            gtk::main_quit();
            return glib::ControlFlow::Break;
        }
        let mut cap = phase_capture.borrow_mut();
        if !*cap {
            (steps[idx].1)(&p_loop);
            match steps[idx].0 {
                "14_installer_welcome.png" => {
                    inst_loop.window.show_all();
                    inst_loop.show_welcome_for_preview(Some(
                        "Replaces existing ClipFloat v3.x (clean wipe & upgrade)",
                    ));
                }
                "15_installer_progress.png" => {
                    inst_loop.window.show_all();
                    inst_loop.show_progress_for_preview();
                }
                "16_installer_ready.png" => {
                    inst_loop.window.show_all();
                    inst_loop.show_ready_for_preview();
                }
                _ => {}
            }
            *cap = true;
        } else {
            if steps[idx].0 == "01_clipboard.png" {
                println!("Clipboard filter pill heights: {:?}", p_loop.filter_pill_heights());
            } else if steps[idx].0 == "03_gif.png" {
                println!("GIF sub-tab heights: {:?}", p_loop.gif_subtab_heights());
            }
            if steps[idx].0 == "10_image_lightbox.png" {
                let lb_win = p_loop.image_lightbox_window();
                capture_window(&lb_win, &out_dir.join(steps[idx].0));
                p_loop.close_image_lightbox();
            } else if steps[idx].0 == "13_panel_opacity.png" {
                capture_window_with_backdrop(&p_loop.window, &out_dir.join(steps[idx].0), true);
            } else if steps[idx].0.starts_with("14_installer")
                || steps[idx].0.starts_with("15_installer")
                || steps[idx].0.starts_with("16_installer")
            {
                capture_window(&inst_loop.window, &out_dir.join(steps[idx].0));
            } else {
                capture_window(&p_loop.window, &out_dir.join(steps[idx].0));
            }
            *cap = false;
            *step_idx.borrow_mut() = idx + 1;
        }
        glib::ControlFlow::Continue
    });

    gtk::main();
}
