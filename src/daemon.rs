//! Background X11 clipboard daemon with hardened Unix socket IPC, global Quick-Dump,
//! FIFO Paste Queue, media-viewer image capture, tray icon, and Liquid Graphite popup UI.

use gdk::prelude::*;
use gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use percent_encoding::percent_decode_str;
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::CString;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use crate::classifier::{
    format_dump_text, is_browser_app, is_file_manager_app, is_image_file_path,
    is_media_viewer_app, is_sensitive_window_title, looks_like_password_or_secret, FILE_URI_RE,
};
use crate::config::{
    format_hotkey_label, get_boot_id, get_data_dir, get_install_bin_dir, get_socket_path,
    ClipFloatConfig,
};
use crate::hotkey_manager::{register_dump_hotkey, register_gnome_hotkey};
use crate::media_loader::MediaLoader;
use crate::storage::{ClipboardItem, ClipboardStore};
use crate::styles::{cairo_rounded_rect, install_app_css, load_bundled_fonts};
use crate::ui_popup::{ClipFloatPopup, PopupCallbacks};
use crate::uninstall::{kill_clipfloat_processes, perform_uninstall, UninstallPaths};
use crate::updater::{
    apply_https_update, check_for_updates, last_update_applied_age_seconds, UpdateCheckResult,
};
use crate::x11_bridge::{compute_popup_position, is_matching_app, X11Bridge};

pub const PASSWORD_MIME_HINTS: &[&str] = &[
    "x-kde-passwordmanagerhint",
    "application/x-password",
    "text/x-password",
    "application/x-keepass",
    "x-special/gnome-copied-password",
    "org.nspasteboard.concealedtype",
    "org.freedesktop.portal.secret",
    "application/x-secret",
    "x-sensitive",
];

pub const RAW_IMAGE_MIMES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/bmp",
    "image/gif",
    "image/tiff",
];

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_posix_signal(_sig: libc::c_int) {
    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
}

// ── Image Encoding & Media-Viewer Capture Helpers ───────────────────────

/// Encode a GdkPixbuf to PNG bytes, smoothly downscaling oversized 4K images to fit `max_bytes`.
pub fn encode_pixbuf_to_png_within_limit(
    pb: &Pixbuf,
    max_bytes: usize,
) -> Option<(Vec<u8>, i32, i32)> {
    let mut cur = pb.clone();
    for _ in 0..10 {
        let raw = cur.save_to_bufferv("png", &[]).ok()?;
        if raw.is_empty() {
            return None;
        }
        if raw.len() <= max_bytes {
            return Some((raw, cur.width(), cur.height()));
        }
        if cur.width() <= 160 && cur.height() <= 160 {
            return None;
        }
        let ratio = (((max_bytes as f64) / (raw.len() as f64)).sqrt() * 0.90).clamp(0.40, 0.82);
        let nw = ((cur.width() as f64) * ratio).round().max(160.0) as i32;
        let nh = ((cur.height() as f64) * ratio).round().max(160.0) as i32;
        cur = cur.scale_simple(nw, nh, gdk_pixbuf::InterpType::Bilinear)?;
    }
    None
}

/// Safely decode a local image file (with EXIF auto-rotate & 100 MP decompression bomb guard)
/// into PNG bytes fitting `max_bytes`. Works both headless (pure Rust `image` crate) and in GTK.
pub fn load_image_file_as_png(
    file_path: &Path,
    max_bytes: usize,
) -> Option<(Vec<u8>, i32, i32)> {
    if !file_path.is_file() {
        return None;
    }
    let file_sz = fs::metadata(file_path).ok()?.len() as usize;
    let hard_cap = (50 * 1024 * 1024).max(max_bytes.saturating_mul(6));
    if file_sz == 0 || file_sz > hard_cap {
        return None;
    }

    // Try GdkPixbuf first (supports WebP, SVG, EXIF orientation, etc.)
    if let Some((_, w, h)) = Pixbuf::file_info(file_path) {
        if w <= 0 || h <= 0 || (w as u64).saturating_mul(h as u64) > 100_000_000 {
            return None;
        }
        if let Ok(pb) = Pixbuf::from_file(file_path) {
            let oriented = pb.apply_embedded_orientation().unwrap_or(pb);
            if let Some(res) = encode_pixbuf_to_png_within_limit(&oriented, max_bytes) {
                return Some(res);
            }
        }
    }

    // Pure-Rust `image` crate fallback (e.g. ICO, TIFF, or headless environments)
    let reader = image::io::Reader::open(file_path).ok()?.with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || (w as u64).saturating_mul(h as u64) > 100_000_000 {
        return None;
    }
    let mut img = image::io::Reader::open(file_path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    for _ in 0..10 {
        let mut out = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut out);
        if img.write_to(&mut cursor, image::ImageOutputFormat::Png).is_err() {
            return None;
        }
        if out.len() <= max_bytes {
            return Some((out, img.width() as i32, img.height() as i32));
        }
        if img.width() <= 160 && img.height() <= 160 {
            return None;
        }
        let ratio = (((max_bytes as f64) / (out.len() as f64)).sqrt() * 0.90).clamp(0.40, 0.82);
        let nw = ((img.width() as f64) * ratio).round().max(160.0) as u32;
        let nh = ((img.height() as f64) * ratio).round().max(160.0) as u32;
        img = img.resize(nw, nh, image::imageops::FilterType::Triangle);
    }
    None
}

/// Convert a `file:///...` URI to a local filesystem path (handling `%20` spaces cleanly).
pub fn file_uri_to_local_path(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    let rest = trimmed.strip_prefix("file://")?;
    let path_part = if let Some(after_host) = rest.strip_prefix("localhost/") {
        format!("/{after_host}")
    } else if rest.starts_with('/') {
        rest.to_string()
    } else {
        return None;
    };
    let decoded = percent_decode_str(&path_part).decode_utf8_lossy().to_string();
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

/// Decide whether a clipboard snapshot should be stored as a screenshot-like IMAGE item.
/// Returns `(capture_as_image, fallback_local_image_path)`.
pub fn resolve_image_capture(
    formats: &[String],
    has_html_img: bool,
    local_files: &[String],
    raw_stripped: &str,
    owner_class: &str,
) -> (bool, Option<String>) {
    let has_img = formats.iter().any(|f| {
        let low = f.to_lowercase();
        RAW_IMAGE_MIMES.contains(&low.as_str())
    });
    let viewer = is_media_viewer_app(owner_class);
    let file_mgr = !viewer && is_file_manager_app(owner_class);

    if has_img {
        if local_files.len() > 1 {
            return (false, None);
        }
        if local_files.len() == 1 {
            if is_image_file_path(&local_files[0]) || viewer {
                return (true, Some(local_files[0].clone()));
            }
            return (false, None);
        }
        if raw_stripped.is_empty() || viewer {
            return (true, None);
        }
        if has_html_img {
            return (true, None);
        }
        if raw_stripped.starts_with("http://") || raw_stripped.starts_with("https://") {
            let low = raw_stripped.to_lowercase();
            if [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".avif"]
                .iter()
                .any(|ext| low.contains(ext))
            {
                return (true, None);
            }
        }
        if is_image_file_path(raw_stripped) {
            let fb = if Path::new(raw_stripped).is_file() {
                Some(raw_stripped.to_string())
            } else {
                None
            };
            return (true, fb);
        }
        return (false, None);
    }

    // No image/* MIME target: check single local image file copied from a media viewer
    if local_files.len() == 1
        && Path::new(&local_files[0]).is_file()
        && is_image_file_path(&local_files[0])
        && (viewer || !file_mgr)
    {
        return (true, Some(local_files[0].clone()));
    }

    // Single file:/// URI in plain text from a media viewer
    if local_files.is_empty()
        && !raw_stripped.is_empty()
        && !raw_stripped.contains('\n')
        && FILE_URI_RE.is_match(raw_stripped)
    {
        if let Some(lf) = file_uri_to_local_path(raw_stripped) {
            if Path::new(&lf).is_file() && is_image_file_path(&lf) && (viewer || !file_mgr) {
                return (true, Some(lf));
            }
        }
    }

    (false, None)
}

// ── Unix Socket IPC Client & Non-Blocking Hardened Server ───────────────

pub fn send_ipc_command(cmd: &str, timeout_ms: u64) -> Option<String> {
    let sock_path = get_socket_path();
    if !sock_path.exists() {
        return None;
    }
    let mut stream = UnixStream::connect(&sock_path).ok()?;
    let dur = Some(Duration::from_millis(timeout_ms));
    let _ = stream.set_read_timeout(dur);
    let _ = stream.set_write_timeout(dur);
    stream
        .write_all(format!("{}\n", cmd.trim()).as_bytes())
        .ok()?;
    let mut buf = [0u8; 512];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => Some(String::from_utf8_lossy(&buf[..n]).trim().to_string()),
        Ok(_) => Some(String::new()),
        Err(_) => None,
    }
}

struct IpcRequest {
    cmd: String,
    reply_tx: mpsc::Sender<String>,
}

/// Start a hardened single-thread non-blocking `poll()` Unix-socket IPC server:
/// - Rejects stalled/idle clients after 1500 ms (zero FD exhaustion!)
/// - Caps incoming request bytes at 4096 bytes
/// - Handles burst floods cleanly without spawning unbounded OS threads.
fn start_ipc_server(
    sock_path: PathBuf,
    req_tx: mpsc::Sender<IpcRequest>,
    stop_flag: Arc<AtomicBool>,
) -> Option<thread::JoinHandle<()>> {
    let _ = fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).ok()?;
    let _ = fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o600));
    let _ = listener.set_nonblocking(true);

    let handle = thread::Builder::new()
        .name("clipfloat-ipc".to_string())
        .spawn(move || {
            struct Client {
                stream: UnixStream,
                buf: Vec<u8>,
                deadline: Instant,
            }
            let mut clients: Vec<Client> = Vec::new();
            let listen_fd = listener.as_raw_fd();

            while !stop_flag.load(Ordering::Relaxed) {
                let mut pfds = Vec::with_capacity(1 + clients.len());
                pfds.push(libc::pollfd {
                    fd: listen_fd,
                    events: libc::POLLIN,
                    revents: 0,
                });
                for c in &clients {
                    pfds.push(libc::pollfd {
                        fd: c.stream.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    });
                }

                let rc = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, 80) };
                if rc < 0 {
                    continue;
                }

                // Accept pending connections (cap concurrent open sockets to 64)
                if pfds[0].revents & libc::POLLIN != 0 {
                    loop {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                if clients.len() >= 64 {
                                    drop(stream);
                                    continue;
                                }
                                let _ = stream.set_nonblocking(true);
                                clients.push(Client {
                                    stream,
                                    buf: Vec::with_capacity(128),
                                    deadline: Instant::now() + Duration::from_millis(1500),
                                });
                            }
                            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                            Err(_) => break,
                        }
                    }
                }

                // Read ready clients & evict timed-out / completed ones
                let now = Instant::now();
                let mut idx = 0;
                while idx < clients.len() {
                    let revents = pfds.get(idx + 1).map(|p| p.revents).unwrap_or(0);
                    let mut done = false;
                    let mut dispatch_cmd: Option<String> = None;

                    if revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
                        let mut tmp = [0u8; 1024];
                        loop {
                            match clients[idx].stream.read(&mut tmp) {
                                Ok(0) => {
                                    done = true;
                                    if !clients[idx].buf.is_empty() {
                                        let s = String::from_utf8_lossy(&clients[idx].buf);
                                        dispatch_cmd = Some(
                                            s.lines().next().unwrap_or("").trim().to_lowercase(),
                                        );
                                    }
                                    break;
                                }
                                Ok(n) => {
                                    let room = 4096usize.saturating_sub(clients[idx].buf.len());
                                    clients[idx].buf.extend_from_slice(&tmp[..n.min(room)]);
                                    if clients[idx].buf.contains(&b'\n')
                                        || clients[idx].buf.len() >= 4096
                                    {
                                        let s = String::from_utf8_lossy(&clients[idx].buf);
                                        dispatch_cmd = Some(
                                            s.lines().next().unwrap_or("").trim().to_lowercase(),
                                        );
                                        done = true;
                                        break;
                                    }
                                }
                                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                                Err(_) => {
                                    done = true;
                                    break;
                                }
                            }
                        }
                    } else if now >= clients[idx].deadline {
                        done = true;
                    }

                    if let Some(cmd) = dispatch_cmd {
                        let (rtx, rrx) = mpsc::channel();
                        if req_tx.send(IpcRequest { cmd, reply_tx: rtx }).is_ok() {
                            if let Ok(reply) = rrx.recv_timeout(Duration::from_millis(800)) {
                                let _ = clients[idx].stream.set_nonblocking(false);
                                let _ = clients[idx]
                                    .stream
                                    .set_write_timeout(Some(Duration::from_millis(300)));
                                let _ = clients[idx].stream.write_all(reply.as_bytes());
                            }
                        }
                    }

                    if done {
                        clients.swap_remove(idx);
                    } else {
                        idx += 1;
                    }
                }
            }
            drop(listener);
            let _ = fs::remove_file(&sock_path);
        })
        .ok()?;
    Some(handle)
}

// ── CursorToast (non-focus-stealing Fluent pill near cursor) ────────────

#[derive(Clone)]
struct CursorToast {
    window: gtk::Window,
    lbl: gtk::Label,
    hide_gen: Rc<RefCell<u64>>,
}

impl CursorToast {
    fn new() -> Self {
        let win = gtk::Window::new(gtk::WindowType::Popup);
        win.set_decorated(false);
        win.set_keep_above(true);
        win.set_accept_focus(false);
        win.set_skip_taskbar_hint(true);
        win.set_skip_pager_hint(true);
        win.set_app_paintable(true);
        if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&win) {
            if let Some(vis) = screen.rgba_visual() {
                win.set_visual(Some(&vis));
            }
        }
        win.connect_draw(|w, cr| {
            cr.set_operator(cairo::Operator::Source);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
            let _ = cr.paint();
            cr.set_operator(cairo::Operator::Over);

            let aw = w.allocated_width() as f64;
            let ah = w.allocated_height() as f64;
            let rh = (ah - 1.5).max(1.0);
            cairo_rounded_rect(cr, 0.75, 0.75, (aw - 1.5).max(1.0), rh, rh / 2.0);
            cr.set_source_rgba(244.0 / 255.0, 244.0 / 255.0, 246.0 / 255.0, 252.0 / 255.0);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
            glib::Propagation::Proceed
        });

        let box_w = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        box_w.set_margin_start(16);
        box_w.set_margin_end(16);
        box_w.set_margin_top(7);
        box_w.set_margin_bottom(7);

        let lbl = gtk::Label::new(None);
        box_w.pack_start(&lbl, false, false, 0);
        win.add(&box_w);

        Self {
            window: win,
            lbl,
            hide_gen: Rc::new(RefCell::new(0)),
        }
    }

    fn show_message(&self, text: &str, x11: &X11Bridge, duration_ms: u64) {
        self.lbl.set_markup(&format!(
            "<span foreground='#111113' font_desc='Inter Bold 9.5'>{}</span>",
            glib::markup_escape_text(text)
        ));
        self.window.show_all();
        let (pref, _) = self.window.preferred_size();
        let w = pref.width.max(80);
        let h = pref.height.max(28);
        self.window.resize(w, h);

        let (cx, cy) = x11.get_pointer_pos().unwrap_or((400, 300));
        let (sx, sy, sw, sh) = gdk::Display::default()
            .and_then(|d| d.monitor_at_point(cx, cy).or_else(|| d.primary_monitor()))
            .map(|m| {
                let wa = m.workarea();
                (wa.x(), wa.y(), wa.width(), wa.height())
            })
            .unwrap_or((0, 0, 1920, 1080));

        let (tx, ty) = compute_popup_position(cx, cy, w, h, sx, sy, sw, sh, 16, 10);
        self.window.move_(tx, ty);

        let gen = {
            let mut g = self.hide_gen.borrow_mut();
            *g = g.wrapping_add(1);
            *g
        };
        let win = self.window.clone();
        let hg = Rc::clone(&self.hide_gen);
        glib::timeout_add_local_once(Duration::from_millis(duration_ms), move || {
            if *hg.borrow() == gen {
                win.hide();
            }
        });
    }
}

// ── System Tray via dlopen("libayatana-appindicator3.so.1") ─────────────

fn write_tray_icon_png() -> PathBuf {
    let icon_path = get_data_dir().join("clipfloat-tray.png");
    if let Ok(surf) = cairo::ImageSurface::create(cairo::Format::ARgb32, 64, 64) {
        if let Ok(cr) = cairo::Context::new(&surf) {
            cairo_rounded_rect(&cr, 4.0, 8.0, 56.0, 52.0, 12.0);
            cr.set_source_rgba(43.0 / 255.0, 43.0 / 255.0, 43.0 / 255.0, 1.0);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0, 1.0);
            cr.set_line_width(3.0);
            let _ = cr.stroke();

            cairo_rounded_rect(&cr, 20.0, 2.0, 24.0, 12.0, 5.0);
            cr.set_source_rgba(106.0 / 255.0, 204.0 / 255.0, 251.0 / 255.0, 1.0);
            let _ = cr.fill();

            cr.set_source_rgba(243.0 / 255.0, 243.0 / 255.0, 243.0 / 255.0, 1.0);
            cr.set_line_width(3.8);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.move_to(18.0, 28.0);
            cr.line_to(46.0, 28.0);
            cr.move_to(18.0, 39.0);
            cr.line_to(42.0, 39.0);
            cr.move_to(18.0, 50.0);
            cr.line_to(34.0, 50.0);
            let _ = cr.stroke();
        }
        if let Ok(mut f) = fs::File::create(&icon_path) {
            let _ = surf.write_to_png(&mut f);
        }
    }
    icon_path
}

struct TrayHandle {
    _menu: gtk::Menu,
    pause_item: gtk::CheckMenuItem,
    _indicator_ptr: *mut libc::c_void,
}

fn setup_appindicator_tray(
    on_open: Rc<dyn Fn()>,
    on_dump: Rc<dyn Fn()>,
    on_pause: Rc<dyn Fn()>,
    on_updates: Rc<dyn Fn()>,
    on_quit: Rc<dyn Fn()>,
) -> Option<TrayHandle> {
    let icon_path = write_tray_icon_png();
    let menu = gtk::Menu::new();

    let mi_open = gtk::MenuItem::with_label("Open ClipFloat");
    mi_open.connect_activate(move |_| on_open());
    menu.append(&mi_open);

    let mi_dump = gtk::MenuItem::with_label("Dump Everything…");
    mi_dump.connect_activate(move |_| on_dump());
    menu.append(&mi_dump);

    menu.append(&gtk::SeparatorMenuItem::new());

    let mi_pause = gtk::CheckMenuItem::with_label("Pause Capture");
    let pause_cb = Rc::clone(&on_pause);
    mi_pause.connect_activate(move |_| pause_cb());
    menu.append(&mi_pause);

    let mi_upd = gtk::MenuItem::with_label("Check for Updates…");
    mi_upd.connect_activate(move |_| on_updates());
    menu.append(&mi_upd);

    menu.append(&gtk::SeparatorMenuItem::new());

    let mi_quit = gtk::MenuItem::with_label("Quit ClipFloat");
    mi_quit.connect_activate(move |_| on_quit());
    menu.append(&mi_quit);

    menu.show_all();

    let lib_names = ["libayatana-appindicator3.so.1", "libappindicator3.so.1"];
    let mut handle: *mut libc::c_void = std::ptr::null_mut();
    for name in lib_names {
        let c = CString::new(name).unwrap();
        let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if !h.is_null() {
            handle = h;
            break;
        }
    }
    if handle.is_null() {
        return None;
    }

    unsafe {
        let new_sym = libc::dlsym(handle, b"app_indicator_new\0".as_ptr() as *const libc::c_char);
        let set_status_sym = libc::dlsym(
            handle,
            b"app_indicator_set_status\0".as_ptr() as *const libc::c_char,
        );
        let set_menu_sym = libc::dlsym(
            handle,
            b"app_indicator_set_menu\0".as_ptr() as *const libc::c_char,
        );
        let set_title_sym = libc::dlsym(
            handle,
            b"app_indicator_set_title\0".as_ptr() as *const libc::c_char,
        );
        if new_sym.is_null() || set_status_sym.is_null() || set_menu_sym.is_null() {
            return None;
        }

        let ai_new: unsafe extern "C" fn(
            *const libc::c_char,
            *const libc::c_char,
            libc::c_int,
        ) -> *mut libc::c_void = std::mem::transmute(new_sym);
        let ai_set_status: unsafe extern "C" fn(*mut libc::c_void, libc::c_int) =
            std::mem::transmute(set_status_sym);
        let ai_set_menu: unsafe extern "C" fn(*mut libc::c_void, *mut libc::c_void) =
            std::mem::transmute(set_menu_sym);

        let id_c = CString::new("clipfloat-tray").unwrap();
        let ico_c = CString::new(icon_path.to_string_lossy().as_bytes()).unwrap();
        // APP_INDICATOR_CATEGORY_APPLICATION_STATUS = 0
        let ind = ai_new(id_c.as_ptr(), ico_c.as_ptr(), 0);
        if ind.is_null() {
            return None;
        }
        // APP_INDICATOR_STATUS_ACTIVE = 1
        ai_set_status(ind, 1);
        if !set_title_sym.is_null() {
            let ai_set_title: unsafe extern "C" fn(*mut libc::c_void, *const libc::c_char) =
                std::mem::transmute(set_title_sym);
            let title_c = CString::new("ClipFloat Clipboard Manager").unwrap();
            ai_set_title(ind, title_c.as_ptr());
        }
        use glib::translate::ToGlibPtr;
        let menu_ptr: *mut gtk::ffi::GtkMenu = menu.to_glib_none().0;
        ai_set_menu(ind, menu_ptr as *mut libc::c_void);

        Some(TrayHandle {
            _menu: menu,
            pause_item: mi_pause,
            _indicator_ptr: ind,
        })
    }
}

// ── Main Daemon Coordinator ─────────────────────────────────────────────

struct DaemonState {
    paused: bool,
    syncing_tray_pause: bool,
    shutting_down: bool,
    ignore_until: Instant,
    last_internal_hash: String,
    internal_hash_until: Instant,
    my_clip_owner_win: u64,
    last_owner_win: u64,
    skip_persist_owner: u64,
    prev_win: u64,
    prev_class: String,
    last_activity_at: Instant,
    prev_auto_clear_idle_enabled: bool,
    paste_seq: u64,
    popup_open_count: u64,
    clip_timer_gen: u64,
    empty_restore_gen: u64,
    paste_queue: VecDeque<String>,
    queue_total: usize,
    auto_upd_in_flight: bool,
    lock_stop_flag: Arc<AtomicBool>,
    lock_child: Arc<std::sync::Mutex<Option<Child>>>,
    ipc_stop_flag: Arc<AtomicBool>,
    ipc_thread: Option<thread::JoinHandle<()>>,
    tray: Option<TrayHandle>,
}

#[derive(Clone)]
pub struct ClipFloatDaemon {
    config: Rc<RefCell<ClipFloatConfig>>,
    store: ClipboardStore,
    x11: Rc<RefCell<X11Bridge>>,
    media: MediaLoader,
    clipboard: gtk::Clipboard,
    toast: CursorToast,
    popup: ClipFloatPopup,
    state: Rc<RefCell<DaemonState>>,
}

fn sha256_hex(prefix: &[u8], payload: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(prefix);
    h.update(payload);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupUpdateOutcome {
    Skipped,
    CheckFailed(String),
    UpToDate(String),
    UpdateAvailableManual(String),
    UpdateApplied(String),
    UpdateApplyFailed(String),
}

/// Decide whether the daemon should run an update check immediately upon startup.
/// Skips only when both boot-check and auto-update are disabled, OR immediately after
/// an in-place auto-update restart (`post_update == true` within 45s of applying).
pub fn should_run_startup_update_check(
    cfg: &ClipFloatConfig,
    post_update: bool,
    last_applied_age_secs: f64,
) -> bool {
    if !(cfg.auto_check_updates_on_boot || cfg.auto_update) {
        return false;
    }
    if post_update && last_applied_age_secs <= 45.0 {
        return false;
    }
    true
}

/// Execute the startup update check + immediate auto-apply flow with injectable check/apply hooks.
pub fn run_startup_update_flow<FCheck, FApply>(
    cfg: &ClipFloatConfig,
    post_update: bool,
    last_applied_age_secs: f64,
    check_fn: FCheck,
    apply_fn: FApply,
) -> StartupUpdateOutcome
where
    FCheck: FnOnce() -> UpdateCheckResult,
    FApply: FnOnce(&str) -> (bool, String),
{
    if !should_run_startup_update_check(cfg, post_update, last_applied_age_secs) {
        return StartupUpdateOutcome::Skipped;
    }
    let res = check_fn();
    if !res.ok {
        return StartupUpdateOutcome::CheckFailed(res.error);
    }
    if !res.update_available {
        return StartupUpdateOutcome::UpToDate(res.remote_commit);
    }
    if !cfg.auto_update {
        return StartupUpdateOutcome::UpdateAvailableManual(res.remote_commit);
    }
    let (ok, msg) = apply_fn(&res.remote_commit);
    if ok {
        StartupUpdateOutcome::UpdateApplied(msg)
    } else {
        StartupUpdateOutcome::UpdateApplyFailed(msg)
    }
}

impl ClipFloatDaemon {
    pub fn new() -> Self {
        install_app_css();
        let mut cfg = ClipFloatConfig::load(None);
        let store =
            ClipboardStore::open(None, None).expect("failed to initialize ClipFloat SQLite store");

        // Handle boot policy
        let cur_boot = get_boot_id();
        if !cur_boot.is_empty() && !cfg.last_boot_id.is_empty() && cur_boot != cfg.last_boot_id {
            if cfg.clear_unpinned_on_boot {
                store.clear_unpinned();
            }
        }
        if !cur_boot.is_empty() && cur_boot != cfg.last_boot_id {
            cfg.last_boot_id = cur_boot;
            let _ = cfg.save();
        }
        store.enforce_limits(&cfg);

        let max_gif_mb = cfg.max_gif_cache_mb;
        let config = Rc::new(RefCell::new(cfg));
        let x11 = Rc::new(RefCell::new(X11Bridge::new()));
        let media = MediaLoader::new(max_gif_mb);
        let clipboard = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        let toast = CursorToast::new();

        let daemon_slot: Rc<RefCell<Option<ClipFloatDaemon>>> = Rc::new(RefCell::new(None));

        let popup_cbs = {
            let d_pi = Rc::clone(&daemon_slot);
            let d_ci = Rc::clone(&daemon_slot);
            let d_pt = Rc::clone(&daemon_slot);
            let d_ct = Rc::clone(&daemon_slot);
            let d_pe = Rc::clone(&daemon_slot);
            let d_pg = Rc::clone(&daemon_slot);
            let d_pa = Rc::clone(&daemon_slot);
            let d_hk = Rc::clone(&daemon_slot);
            let d_dh = Rc::clone(&daemon_slot);
            let d_hc = Rc::clone(&daemon_slot);
            let d_rs = Rc::clone(&daemon_slot);
            let d_qi = Rc::clone(&daemon_slot);
            let d_qc = Rc::clone(&daemon_slot);
            let d_qn = Rc::clone(&daemon_slot);
            let d_pr = Rc::clone(&daemon_slot);
            let d_au = Rc::clone(&daemon_slot);
            let d_un = Rc::clone(&daemon_slot);
            PopupCallbacks {
                on_paste_item: Rc::new(move |id| {
                    if let Some(d) = d_pi.borrow().as_ref() {
                        d.on_paste_item(id);
                    }
                }),
                on_copy_item: Rc::new(move |id| {
                    if let Some(d) = d_ci.borrow().as_ref() {
                        d.on_copy_item(id);
                    }
                }),
                on_paste_text: Rc::new(move |txt, _cnt| {
                    if let Some(d) = d_pt.borrow().as_ref() {
                        d.push_raw_text_to_clipboard(&txt);
                        d.perform_auto_paste();
                    }
                }),
                on_copy_text: Rc::new(move |txt, _cnt| {
                    if let Some(d) = d_ct.borrow().as_ref() {
                        d.push_raw_text_to_clipboard(&txt);
                    }
                }),
                on_paste_expression: Rc::new(move |txt| {
                    if let Some(d) = d_pe.borrow().as_ref() {
                        d.push_raw_text_to_clipboard(&txt);
                        d.perform_auto_paste();
                    }
                }),
                on_paste_gif_image: Rc::new(move |path| {
                    if let Some(d) = d_pg.borrow().as_ref() {
                        d.on_paste_gif_image(&path);
                    }
                }),
                on_pause_toggled: Rc::new(move |paused| {
                    if let Some(d) = d_pa.borrow().as_ref() {
                        d.on_pause_toggled(paused);
                    }
                }),
                on_hotkey_apply: Rc::new(move |b| {
                    if let Some(d) = d_hk.borrow().as_ref() {
                        d.on_apply_hotkey(&b);
                    }
                }),
                on_dump_hotkey_apply: Rc::new(move |b| {
                    if let Some(d) = d_dh.borrow().as_ref() {
                        d.on_apply_dump_hotkey(&b);
                    }
                }),
                on_history_cleared: Rc::new(move || {
                    if let Some(d) = d_hc.borrow().as_ref() {
                        let mut st = d.state.borrow_mut();
                        st.last_internal_hash.clear();
                        st.internal_hash_until = Instant::now();
                    }
                }),
                on_restart_requested: Rc::new(move || {
                    if let Some(d) = d_rs.borrow().as_ref() {
                        d.restart_in_place();
                    }
                }),
                on_queue_items: Rc::new(move |texts| {
                    if let Some(d) = d_qi.borrow().as_ref() {
                        d.set_paste_queue(texts);
                    }
                }),
                on_queue_clear: Rc::new(move || {
                    if let Some(d) = d_qc.borrow().as_ref() {
                        d.clear_paste_queue();
                    }
                }),
                on_queue_paste_next: Rc::new(move || {
                    if let Some(d) = d_qn.borrow().as_ref() {
                        d.pop_and_paste_next();
                    }
                }),
                on_privacy_settings_changed: Rc::new(move || {
                    if let Some(d) = d_pr.borrow().as_ref() {
                        d.sync_lock_watcher();
                        let enabled = d.config.borrow().auto_clear_unpinned_enabled;
                        let became_enabled = {
                            let mut st = d.state.borrow_mut();
                            let prev = st.prev_auto_clear_idle_enabled;
                            st.prev_auto_clear_idle_enabled = enabled;
                            enabled && !prev
                        };
                        if became_enabled {
                            d.touch_activity();
                        }
                    }
                }),
                on_auto_update_enabled: Rc::new(move || {
                    if let Some(d) = d_au.borrow().as_ref() {
                        d.schedule_boot_update_check(1);
                    }
                }),
                on_uninstall_confirmed: Rc::new(move || {
                    if let Some(d) = d_un.borrow().as_ref() {
                        d.uninstall_and_quit();
                    }
                }),
            }
        };

        let popup = ClipFloatPopup::new(
            store.clone(),
            Rc::clone(&config),
            Rc::clone(&x11),
            media.clone(),
            popup_cbs,
        );

        let now = Instant::now();
        let ipc_stop = Arc::new(AtomicBool::new(false));
        let (ipc_tx, ipc_rx) = mpsc::channel::<IpcRequest>();
        let ipc_thread = start_ipc_server(get_socket_path(), ipc_tx, Arc::clone(&ipc_stop));

        let init_auto_clear = config.borrow().auto_clear_unpinned_enabled;
        let state = Rc::new(RefCell::new(DaemonState {
            paused: false,
            syncing_tray_pause: false,
            shutting_down: false,
            ignore_until: now,
            last_internal_hash: String::new(),
            internal_hash_until: now,
            my_clip_owner_win: 0,
            last_owner_win: 0,
            skip_persist_owner: 0,
            prev_win: 0,
            prev_class: String::new(),
            last_activity_at: now,
            prev_auto_clear_idle_enabled: init_auto_clear,
            paste_seq: 0,
            popup_open_count: 0,
            clip_timer_gen: 0,
            empty_restore_gen: 0,
            paste_queue: VecDeque::new(),
            queue_total: 0,
            auto_upd_in_flight: false,
            lock_stop_flag: Arc::new(AtomicBool::new(false)),
            lock_child: Arc::new(std::sync::Mutex::new(None)),
            ipc_stop_flag: ipc_stop,
            ipc_thread,
            tray: None,
        }));

        let daemon = Self {
            config,
            store,
            x11,
            media,
            clipboard: clipboard.clone(),
            toast,
            popup,
            state,
        };
        *daemon_slot.borrow_mut() = Some(daemon.clone());

        // Setup tray icon (AppIndicator3)
        {
            let d1 = daemon.clone();
            let d2 = daemon.clone();
            let d3 = daemon.clone();
            let d4 = daemon.clone();
            let d5 = daemon.clone();
            daemon.state.borrow_mut().tray = setup_appindicator_tray(
                Rc::new(move || d1.show_popup(false)),
                Rc::new(move || d2.show_popup(true)),
                Rc::new(move || {
                    if !d3.state.borrow().syncing_tray_pause {
                        d3.popup.toggle_pause();
                    }
                }),
                Rc::new(move || {
                    d4.show_popup(false);
                    d4.popup.open_settings_drawer();
                    d4.popup.trigger_check_updates();
                }),
                Rc::new(move || d5.shutdown()),
            );
        }

        // Clipboard owner-change listener
        {
            let d = daemon.clone();
            clipboard.connect_local("owner-change", false, move |_| {
                d.on_clipboard_changed();
                None
            });
        }

        // Poll IPC channel every 15ms for ultra-responsive hotkey toggle/dump
        {
            let d = daemon.clone();
            glib::timeout_add_local(Duration::from_millis(15), move || {
                while let Ok(req) = ipc_rx.try_recv() {
                    let reply = d.handle_ipc_command(&req.cmd);
                    let _ = req.reply_tx.send(reply);
                }
                if SHUTDOWN_REQUESTED.load(Ordering::Relaxed) {
                    d.shutdown();
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
        }

        // X11 owner persistence watchdog (900ms)
        {
            let d = daemon.clone();
            glib::timeout_add_local(Duration::from_millis(900), move || {
                if d.state.borrow().shutting_down {
                    return glib::ControlFlow::Break;
                }
                d.check_x11_owner();
                glib::ControlFlow::Continue
            });
        }

        // Inactivity auto-clear check every 30s
        {
            let d = daemon.clone();
            glib::timeout_add_local(Duration::from_secs(30), move || {
                if d.state.borrow().shutting_down {
                    return glib::ControlFlow::Break;
                }
                d.check_idle_expiry();
                glib::ControlFlow::Continue
            });
        }

        // Screen-lock watcher
        daemon.sync_lock_watcher();

        // Seed initial clipboard after 300ms
        {
            let d = daemon.clone();
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                d.capture_clipboard();
            });
        }

        // Automatic update check immediately on startup (0s delay; skipped only right after
        // an in-place auto-update restart within 45s to avoid restart loops).
        let post_update = std::env::var("CLIPFLOAT_POST_UPDATE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
            || std::env::args().any(|a| a == "--post-update");
        let should_check = {
            let cfg = daemon.config.borrow();
            should_run_startup_update_check(&cfg, post_update, last_update_applied_age_seconds())
        };
        if should_check {
            daemon.schedule_boot_update_check(1);
        }

        // Periodic 4-hour background update check
        {
            let d = daemon.clone();
            glib::timeout_add_local(Duration::from_secs(4 * 3600), move || {
                if d.state.borrow().shutting_down {
                    return glib::ControlFlow::Break;
                }
                let cfg = d.config.borrow();
                if cfg.auto_check_updates_on_boot || cfg.auto_update {
                    drop(cfg);
                    d.schedule_boot_update_check(1);
                }
                glib::ControlFlow::Continue
            });
        }

        daemon
    }

    // ── IPC Dispatch ──

    fn handle_ipc_command(&self, cmd: &str) -> String {
        match cmd {
            "toggle" => {
                self.toggle_popup();
                "OK\n".to_string()
            }
            "show" => {
                self.show_popup(false);
                "OK\n".to_string()
            }
            "hide" => {
                self.popup.dismiss();
                "OK\n".to_string()
            }
            "dump" => {
                self.show_popup(true);
                "OK\n".to_string()
            }
            "quick-dump" => {
                self.touch_activity();
                self.global_quick_dump();
                "OK\n".to_string()
            }
            "paste-next" => {
                self.touch_activity();
                self.pop_and_paste_next();
                "OK\n".to_string()
            }
            "open-count" => {
                let cnt = self.state.borrow().popup_open_count;
                format!("{cnt}\n")
            }
            "status" => {
                let (total, unpinned, pinned) = self.store.counts();
                let mh = self.config.borrow().max_history;
                let lim = if mh == 0 {
                    "unlimited".to_string()
                } else {
                    mh.to_string()
                };
                format!(
                    "running pid={} total={} unpinned={} pinned={} limit={}\n",
                    std::process::id(),
                    total,
                    unpinned,
                    pinned,
                    lim
                )
            }
            "stop" => {
                let d = self.clone();
                glib::timeout_add_local_once(Duration::from_millis(40), move || d.shutdown());
                "stopping\n".to_string()
            }
            other => format!("unknown:{other}\n"),
        }
    }

    // ── Popup, Global Quick-Dump & FIFO Paste Queue ──

    fn touch_activity(&self) {
        self.state.borrow_mut().last_activity_at = Instant::now();
    }

    fn own_window_xid(&self) -> u64 {
        let Some(gdk_win) = self.popup.window.window() else {
            return 0;
        };
        if gdk_win.type_().name() != "GdkX11Window" {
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
            let ptr: *mut gdk::ffi::GdkWindow = gdk_win.to_glib_none().0;
            f(ptr) as u64
        }
    }

    fn remember_active_window(&self) {
        let win = self.x11.borrow().get_active_window();
        if win != 0 && win != self.own_window_xid() {
            let cls = self.x11.borrow().get_window_wm_class(win);
            let mut st = self.state.borrow_mut();
            st.prev_win = win;
            st.prev_class = cls;
        }
    }

    pub fn toggle_popup(&self) {
        if self.popup.is_visible() {
            self.popup.dismiss();
        } else {
            self.show_popup(false);
        }
    }

    pub fn show_popup(&self, open_dump: bool) {
        self.touch_activity();
        {
            let mut st = self.state.borrow_mut();
            st.popup_open_count = st.popup_open_count.wrapping_add(1);
        }
        if !self.popup.is_visible() {
            self.remember_active_window();
        }
        self.popup.show_at_cursor(open_dump);
    }

    fn schedule_auto_paste(
        &self,
        is_term: bool,
        min_delay_ms: u64,
        restore_focus: bool,
        on_done: Option<Rc<dyn Fn()>>,
        max_wait_ms: u64,
    ) {
        let seq = {
            let mut st = self.state.borrow_mut();
            st.paste_seq = st.paste_seq.wrapping_add(1);
            st.paste_seq
        };
        let deadline = Instant::now() + Duration::from_millis(max_wait_ms.max(250));
        let waited = Rc::new(std::cell::Cell::new(false));

        let d = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(min_delay_ms.max(20)), move || {
            d.poll_paste_ready(seq, is_term, restore_focus, deadline, waited, on_done);
        });
    }

    fn poll_paste_ready(
        &self,
        seq: u64,
        is_term: bool,
        restore_focus: bool,
        deadline: Instant,
        waited: Rc<std::cell::Cell<bool>>,
        on_done: Option<Rc<dyn Fn()>>,
    ) {
        if self.state.borrow().paste_seq != seq {
            return;
        }
        if self.x11.borrow().any_trigger_keys_pressed() && Instant::now() < deadline {
            waited.set(true);
            let d = self.clone();
            glib::timeout_add_local_once(Duration::from_millis(25), move || {
                d.poll_paste_ready(seq, is_term, restore_focus, deadline, waited, on_done);
            });
            return;
        }

        let fire = {
            let d = self.clone();
            move || {
                if d.state.borrow().paste_seq != seq {
                    return;
                }
                let prev_win = d.state.borrow().prev_win;
                if prev_win != 0
                    && (restore_focus || d.x11.borrow().get_active_window() != prev_win)
                {
                    d.x11.borrow().activate_window(prev_win);
                }
                d.x11.borrow().send_paste_shortcut(is_term);
                if let Some(ref cb) = on_done {
                    cb();
                }
            }
        };

        if waited.get() {
            glib::timeout_add_local_once(Duration::from_millis(35), fire);
        } else {
            fire();
        }
    }

    fn set_paste_queue(&self, texts: Vec<String>) {
        let clean: VecDeque<String> = texts.into_iter().filter(|t| !t.is_empty()).collect();
        let total = clean.len();
        {
            let mut st = self.state.borrow_mut();
            st.paste_queue = clean;
            st.queue_total = total;
        }
        self.popup.set_queue_state(total, total);
        if total > 0 {
            let hk = format_hotkey_label(&self.config.borrow().dump_hotkey);
            self.toast.show_message(
                &format!("Queued {total} — {hk} pastes 1 by 1"),
                &self.x11.borrow(),
                1700,
            );
        }
    }

    fn clear_paste_queue(&self) {
        {
            let mut st = self.state.borrow_mut();
            st.paste_queue.clear();
            st.queue_total = 0;
        }
        self.popup.set_queue_state(0, 0);
    }

    pub fn pop_and_paste_next(&self) {
        let was_visible = self.popup.is_visible();
        if was_visible {
            self.popup.dismiss();
        } else {
            self.remember_active_window();
        }

        let (next_opt, remaining, done_num, total) = {
            let mut st = self.state.borrow_mut();
            let item = st.paste_queue.pop_front();
            let rem = st.paste_queue.len();
            let dn = st.queue_total.saturating_sub(rem).max(1);
            let tot = st.queue_total.max(dn);
            if rem == 0 {
                st.queue_total = 0;
            }
            (item, rem, dn, tot)
        };
        self.popup
            .set_queue_state(remaining, self.state.borrow().queue_total);

        let Some(next_text) = next_opt else {
            self.toast
                .show_message("Paste Queue is empty", &self.x11.borrow(), 1250);
            return;
        };

        self.push_raw_text_to_clipboard(&next_text);
        let (prev_win, prev_class) = {
            let st = self.state.borrow();
            (st.prev_win, st.prev_class.clone())
        };
        let (is_term, delay_ms) = {
            let c = self.config.borrow();
            (
                is_matching_app(&prev_class, &c.terminal_apps),
                c.paste_delay_ms.max(90) as u64,
            )
        };
        if was_visible && prev_win != 0 {
            self.x11.borrow().activate_window(prev_win);
        }
        if self.x11.borrow().can_auto_paste() {
            let msg = if remaining == 0 {
                format!("Pasted {done_num}/{total} · Queue done")
            } else {
                format!("Pasted {done_num}/{total} · {remaining} left")
            };
            let d = self.clone();
            self.schedule_auto_paste(
                is_term,
                delay_ms,
                was_visible,
                Some(Rc::new(move || {
                    d.toast.show_message(&msg, &d.x11.borrow(), 1300);
                })),
                900,
            );
        } else {
            self.toast.show_message(
                &format!("Copied {done_num}/{total} — press Ctrl+V"),
                &self.x11.borrow(),
                1300,
            );
        }
    }

    pub fn global_quick_dump(&self) {
        if !self.state.borrow().paste_queue.is_empty() {
            self.pop_and_paste_next();
            return;
        }

        let was_visible = self.popup.is_visible();
        if was_visible {
            self.popup.dismiss();
        } else {
            self.remember_active_window();
        }

        let (scope, sep, order, delay_ms) = {
            let c = self.config.borrow();
            (
                c.dump_scope.clone(),
                c.dump_separator.clone(),
                c.dump_order.clone(),
                c.paste_delay_ms.max(90) as u64,
            )
        };
        let cat = if scope == "pinned" { "pinned" } else { "all" };
        let items = self.store.list_items(cat, "", None, false);
        let (joined, count) = format_dump_text(&items, &sep, &order);
        if count == 0 {
            self.toast
                .show_message("Clipboard is empty", &self.x11.borrow(), 1250);
            return;
        }

        self.push_raw_text_to_clipboard(&joined);
        let (prev_win, prev_class) = {
            let st = self.state.borrow();
            (st.prev_win, st.prev_class.clone())
        };
        let is_term = is_matching_app(&prev_class, &self.config.borrow().terminal_apps);
        if was_visible && prev_win != 0 {
            self.x11.borrow().activate_window(prev_win);
        }
        if self.x11.borrow().can_auto_paste() {
            let msg = format!("Dumped {count} item{}", if count == 1 { "" } else { "s" });
            let d = self.clone();
            self.schedule_auto_paste(
                is_term,
                delay_ms,
                was_visible,
                Some(Rc::new(move || {
                    d.toast.show_message(&msg, &d.x11.borrow(), 1250);
                })),
                900,
            );
        } else {
            self.toast.show_message(
                &format!(
                    "Copied {count} item{} — press Ctrl+V",
                    if count == 1 { "" } else { "s" }
                ),
                &self.x11.borrow(),
                1250,
            );
        }
    }

    // ── Clipboard Watching & X11 Persistence ──

    fn on_clipboard_changed(&self) {
        let gen = {
            let mut st = self.state.borrow_mut();
            st.empty_restore_gen = st.empty_restore_gen.wrapping_add(1);
            if st.shutting_down || Instant::now() < st.ignore_until {
                return;
            }
            st.clip_timer_gen = st.clip_timer_gen.wrapping_add(1);
            st.clip_timer_gen
        };
        let d = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(55), move || {
            if d.state.borrow().clip_timer_gen == gen {
                d.capture_clipboard();
            }
        });
    }

    fn schedule_empty_restore(&self) {
        let gen = {
            let mut st = self.state.borrow_mut();
            st.empty_restore_gen = st.empty_restore_gen.wrapping_add(1);
            st.empty_restore_gen
        };
        let d = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(140), move || {
            if d.state.borrow().empty_restore_gen == gen {
                d.restore_if_still_empty();
            }
        });
    }

    fn restore_if_still_empty(&self) {
        {
            let st = self.state.borrow();
            if st.paused
                || st.shutting_down
                || !self.config.borrow().enable_x11_persistence
                || Instant::now() < st.ignore_until
            {
                return;
            }
        }
        let targets = self.clipboard.wait_for_targets().unwrap_or_default();
        if !targets.is_empty() {
            return;
        }
        if let Some(latest) = self.store.get_latest_item() {
            self.push_item_to_clipboard(&latest);
        }
    }

    fn check_x11_owner(&self) {
        if !self.x11.borrow().available || Instant::now() < self.state.borrow().ignore_until {
            return;
        }
        let owner = self.x11.borrow().get_clipboard_owner_window();
        let (last_owner, skip_owner, my_owner, paused) = {
            let st = self.state.borrow();
            (
                st.last_owner_win,
                st.skip_persist_owner,
                st.my_clip_owner_win,
                st.paused,
            )
        };
        if owner == 0 && last_owner != 0 {
            if last_owner == skip_owner {
                self.state.borrow_mut().skip_persist_owner = 0;
            } else if self.config.borrow().enable_x11_persistence && !paused {
                self.schedule_empty_restore();
            }
        } else if owner != 0 && owner != last_owner {
            {
                let mut st = self.state.borrow_mut();
                st.empty_restore_gen = st.empty_restore_gen.wrapping_add(1);
            }
            if owner != my_owner {
                let gen = {
                    let mut st = self.state.borrow_mut();
                    st.clip_timer_gen = st.clip_timer_gen.wrapping_add(1);
                    st.clip_timer_gen
                };
                let d = self.clone();
                glib::timeout_add_local_once(Duration::from_millis(75), move || {
                    if d.state.borrow().clip_timer_gen == gen {
                        d.capture_clipboard();
                    }
                });
            }
        }
        self.state.borrow_mut().last_owner_win = owner;
    }

    fn is_recent_internal_hash(&self, h: &str) -> bool {
        let st = self.state.borrow();
        !h.is_empty() && st.last_internal_hash == h && Instant::now() < st.internal_hash_until
    }

    fn is_sensitive_source(
        &self,
        formats: &[String],
        source_app: &str,
        source_title: &str,
        raw_text: &str,
    ) -> bool {
        for orig in formats {
            let lf = orig.to_lowercase();
            for &hint in PASSWORD_MIME_HINTS {
                if lf.contains(hint) {
                    if hint == "x-kde-passwordmanagerhint" {
                        let atom = gdk::Atom::intern(orig);
                        if let Some(sd) = self.clipboard.wait_for_contents(&atom) {
                            let val = String::from_utf8_lossy(&sd.data())
                                .trim()
                                .to_lowercase();
                            if matches!(val.as_str(), "false" | "0" | "public" | "none") {
                                continue;
                            }
                        }
                    }
                    return true;
                }
            }
        }
        let cfg = self.config.borrow();
        if is_matching_app(source_app, &cfg.ignored_apps) {
            return true;
        }
        if cfg.block_browser_passwords {
            if is_sensitive_window_title(source_title) {
                return true;
            }
            if !raw_text.is_empty()
                && looks_like_password_or_secret(raw_text, is_browser_app(source_app))
            {
                return true;
            }
        }
        false
    }

    fn capture_clipboard(&self) {
        {
            let st = self.state.borrow();
            if st.paused || st.shutting_down || Instant::now() < st.ignore_until {
                return;
            }
        }

        let targets = self.clipboard.wait_for_targets().unwrap_or_default();
        let formats: Vec<String> = targets.iter().map(|a| a.name().to_string()).collect();

        if formats.is_empty() {
            if self.config.borrow().enable_x11_persistence {
                self.schedule_empty_restore();
            }
            return;
        }

        let (owner_win, mut owner_class, mut owner_title) = {
            let x = self.x11.borrow();
            (
                x.get_clipboard_owner_window(),
                x.get_clipboard_owner_class(),
                x.get_clipboard_owner_title(),
            )
        };
        if owner_class.is_empty() {
            let x = self.x11.borrow();
            let active = x.get_active_window();
            if active != 0 && active != self.own_window_xid() {
                owner_class = x.get_window_wm_class(active);
                if owner_title.is_empty() {
                    owner_title = x.get_window_title(active);
                }
            }
        }

        let raw_text = self
            .clipboard
            .wait_for_text()
            .map(|g| g.to_string())
            .unwrap_or_default();

        if self.is_sensitive_source(&formats, &owner_class, &owner_title, &raw_text) {
            let mut st = self.state.borrow_mut();
            st.skip_persist_owner = owner_win;
            st.last_owner_win = owner_win;
            return;
        }

        self.state.borrow_mut().skip_persist_owner = 0;
        self.touch_activity();

        // 1. Extract local file paths from text/uri-list or x-special/gnome-copied-files
        let mut local_files: Vec<String> = Vec::new();
        let mut raw_uris: Vec<String> = Vec::new();
        if formats.iter().any(|f| f.eq_ignore_ascii_case("text/uri-list")) {
            let atom = gdk::Atom::intern("text/uri-list");
            if let Some(sd) = self.clipboard.wait_for_contents(&atom) {
                let data = sd.data();
                let s = String::from_utf8_lossy(&data);
                for ln in s.lines() {
                    let t = ln.trim();
                    if t.is_empty() || t.starts_with('#') {
                        continue;
                    }
                    if let Some(lf) = file_uri_to_local_path(t) {
                        if Path::new(&lf).exists() {
                            local_files.push(lf);
                        }
                    } else {
                        raw_uris.push(t.to_string());
                    }
                }
            }
        }
        if local_files.is_empty()
            && formats
                .iter()
                .any(|f| f.eq_ignore_ascii_case("x-special/gnome-copied-files"))
        {
            let atom = gdk::Atom::intern("x-special/gnome-copied-files");
            if let Some(sd) = self.clipboard.wait_for_contents(&atom) {
                let data = sd.data();
                let s = String::from_utf8_lossy(&data);
                for ln in s.lines().skip(1) {
                    if let Some(lf) = file_uri_to_local_path(ln.trim()) {
                        if Path::new(&lf).exists() {
                            local_files.push(lf);
                        }
                    }
                }
            }
        }

        let has_html_img = if formats.iter().any(|f| f.eq_ignore_ascii_case("text/html")) {
            let atom = gdk::Atom::intern("text/html");
            self.clipboard
                .wait_for_contents(&atom)
                .map(|sd| {
                    String::from_utf8_lossy(&sd.data())
                        .to_lowercase()
                        .contains("<img")
                })
                .unwrap_or(false)
        } else {
            false
        };

        let raw_stripped = raw_text.trim();
        let max_bytes = (self.config.borrow().max_item_size_mb * 1024.0 * 1024.0) as usize;
        let (capture_img, fallback_img_file) = resolve_image_capture(
            &formats,
            has_html_img,
            &local_files,
            raw_stripped,
            &owner_class,
        );

        let mut saved: Option<ClipboardItem> = None;

        if capture_img {
            let mut encoded: Option<(Vec<u8>, i32, i32)> = None;
            if let Some(pb) = self.clipboard.wait_for_image() {
                encoded = encode_pixbuf_to_png_within_limit(&pb, max_bytes);
            }
            if encoded.is_none() {
                // Fallback to raw image/* MIME payload via PixbufLoader
                for target in RAW_IMAGE_MIMES {
                    if let Some(orig) = formats.iter().find(|f| f.eq_ignore_ascii_case(target)) {
                        let atom = gdk::Atom::intern(orig);
                        if let Some(sd) = self.clipboard.wait_for_contents(&atom) {
                            let bytes = sd.data();
                            if !bytes.is_empty() && bytes.len() <= 50 * 1024 * 1024 {
                                let loader = gdk_pixbuf::PixbufLoader::new();
                                if loader.write(&bytes).is_ok() && loader.close().is_ok() {
                                    if let Some(pb) = loader.pixbuf() {
                                        encoded = encode_pixbuf_to_png_within_limit(&pb, max_bytes);
                                        if encoded.is_some() {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if encoded.is_none() {
                if let Some(ref fb) = fallback_img_file {
                    encoded = load_image_file_as_png(Path::new(fb), max_bytes);
                }
            }
            if let Some((png_bytes, img_w, img_h)) = encoded {
                let h = sha256_hex(b"img:", &png_bytes);
                if !self.is_recent_internal_hash(&h) {
                    self.state.borrow_mut().last_internal_hash.clear();
                    let cfg = self.config.borrow();
                    saved = self.store.add_image(
                        &png_bytes,
                        img_w.max(0) as u32,
                        img_h.max(0) as u32,
                        &cfg,
                        &owner_class,
                    );
                }
            }
        } else if !local_files.is_empty() {
            let joined = local_files.join("\n");
            let h = sha256_hex(b"text:", joined.as_bytes());
            if !self.is_recent_internal_hash(&h) {
                self.state.borrow_mut().last_internal_hash.clear();
                let cfg = self.config.borrow();
                saved = self.store.add_text(
                    &joined,
                    &cfg,
                    &owner_class,
                    "text/uri-list",
                    Some("file"),
                );
            }
        } else if !raw_uris.is_empty() && raw_stripped.is_empty() {
            let joined = raw_uris.join("\n");
            let h = sha256_hex(b"text:", joined.as_bytes());
            if !self.is_recent_internal_hash(&h) {
                self.state.borrow_mut().last_internal_hash.clear();
                let cfg = self.config.borrow();
                saved = self.store.add_text(
                    &joined,
                    &cfg,
                    &owner_class,
                    "text/uri-list",
                    Some("file"),
                );
            }
        } else if !raw_stripped.is_empty() {
            let h = sha256_hex(b"text:", raw_text.as_bytes());
            if !self.is_recent_internal_hash(&h) {
                self.state.borrow_mut().last_internal_hash.clear();
                let cfg = self.config.borrow();
                saved = self
                    .store
                    .add_text(&raw_text, &cfg, &owner_class, "text/plain", None);
            }
        }

        self.state.borrow_mut().last_owner_win = self.x11.borrow().get_clipboard_owner_window();
        if saved.is_some() && self.popup.is_visible() {
            self.popup.refresh_list();
        }
    }

    // ── Clipboard Writing & Terminal-Aware Auto-Paste ──

    fn mark_internal_write(&self, content_hash: &str) {
        let now = Instant::now();
        let owner = self.x11.borrow().get_clipboard_owner_window();
        let mut st = self.state.borrow_mut();
        st.ignore_until = now + Duration::from_millis(250);
        st.last_internal_hash = content_hash.to_string();
        st.internal_hash_until = now + Duration::from_millis(1250);
        if owner != 0 {
            st.my_clip_owner_win = owner;
            st.last_owner_win = owner;
        }
    }

    fn push_item_to_clipboard(&self, item: &ClipboardItem) -> bool {
        {
            let now = Instant::now();
            let mut st = self.state.borrow_mut();
            st.ignore_until = now + Duration::from_millis(250);
            st.last_internal_hash = item.content_hash.clone();
            st.internal_hash_until = now + Duration::from_millis(1250);
        }

        if item.item_type == "image" {
            let Some(blob) = self.store.resolve_blob_path(item) else {
                return false;
            };
            let Ok(pb) = Pixbuf::from_file(&blob) else {
                return false;
            };
            self.clipboard.set_image(&pb);
            self.mark_internal_write(&item.content_hash);
            return true;
        }

        if item.item_type == "file" {
            if let Some(ref txt) = item.text_content {
                let lines: Vec<&str> = txt
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty())
                    .collect();
                let mut uris = Vec::new();
                for ln in &lines {
                    let path_str = if ln.starts_with("file://") {
                        file_uri_to_local_path(ln).unwrap_or_default()
                    } else {
                        (*ln).to_string()
                    };
                    if !path_str.is_empty() && Path::new(&path_str).exists() {
                        let enc = percent_encoding::utf8_percent_encode(
                            &path_str,
                            percent_encoding::CONTROLS,
                        )
                        .to_string()
                        .replace(' ', "%20");
                        uris.push(format!("file://{enc}"));
                    }
                }
                if !uris.is_empty() && uris.len() == lines.len() {
                    let uri_list = format!("{}\r\n", uris.join("\r\n"));
                    let gnome_payload = format!("copy\n{}", uris.join("\n"));
                    let plain = txt.clone();
                    let targets = [
                        gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::empty(), 0),
                        gtk::TargetEntry::new(
                            "x-special/gnome-copied-files",
                            gtk::TargetFlags::empty(),
                            1,
                        ),
                        gtk::TargetEntry::new("UTF8_STRING", gtk::TargetFlags::empty(), 2),
                        gtk::TargetEntry::new("text/plain;charset=utf-8", gtk::TargetFlags::empty(), 2),
                    ];
                    self.clipboard.set_with_data(&targets, move |_, sd, info| {
                        match info {
                            0 => {
                                sd.set(&sd.target(), 8, uri_list.as_bytes());
                            }
                            1 => {
                                sd.set(&sd.target(), 8, gnome_payload.as_bytes());
                            }
                            _ => {
                                let _ = sd.set_text(&plain);
                            }
                        }
                    });
                    self.mark_internal_write(&item.content_hash);
                    return true;
                }
            }
        }

        if let Some(ref txt) = item.text_content {
            self.clipboard.set_text(txt);
            self.mark_internal_write(&item.content_hash);
            return true;
        }
        false
    }

    fn push_raw_text_to_clipboard(&self, text: &str) {
        let h = sha256_hex(b"text:", text.as_bytes());
        {
            let now = Instant::now();
            let mut st = self.state.borrow_mut();
            st.ignore_until = now + Duration::from_millis(250);
            st.last_internal_hash = h.clone();
            st.internal_hash_until = now + Duration::from_millis(1250);
        }
        self.clipboard.set_text(text);
        self.mark_internal_write(&h);
    }

    fn perform_auto_paste(&self) {
        let (auto_paste, delay_ms, is_term, prev_win) = {
            let c = self.config.borrow();
            let st = self.state.borrow();
            (
                c.auto_paste,
                c.paste_delay_ms.max(20) as u64,
                is_matching_app(&st.prev_class, &c.terminal_apps),
                st.prev_win,
            )
        };
        if !auto_paste {
            self.toast
                .show_message("Copied — press Ctrl+V", &self.x11.borrow(), 1100);
            return;
        }
        if !self.x11.borrow().can_auto_paste() {
            self.toast
                .show_message("Copied — press Ctrl+V", &self.x11.borrow(), 1100);
            return;
        }
        if prev_win != 0 {
            self.x11.borrow().activate_window(prev_win);
        }
        self.schedule_auto_paste(is_term, delay_ms, true, None, 900);
    }

    fn on_paste_item(&self, item_id: i64) {
        let Some(item) = self.store.get_item(item_id) else {
            return;
        };
        self.store.mark_used(item_id);
        if self.push_item_to_clipboard(&item) {
            self.perform_auto_paste();
        }
    }

    fn on_copy_item(&self, item_id: i64) {
        if let Some(item) = self.store.get_item(item_id) {
            self.push_item_to_clipboard(&item);
        }
    }

    fn on_paste_gif_image(&self, path: &Path) {
        let Ok(pb) = Pixbuf::from_file(path) else {
            return;
        };
        let png_bytes = pb.save_to_bufferv("png", &[]).unwrap_or_default();
        let gif_h = sha256_hex(b"img:", &png_bytes);
        let raw_gif = fs::read(path)
            .ok()
            .filter(|b| b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a"));

        {
            let now = Instant::now();
            let mut st = self.state.borrow_mut();
            st.ignore_until = now + Duration::from_millis(250);
            st.last_internal_hash = gif_h.clone();
            st.internal_hash_until = now + Duration::from_millis(1250);
        }

        if let Some(gif_bytes) = raw_gif {
            let targets = [
                gtk::TargetEntry::new("image/gif", gtk::TargetFlags::empty(), 0),
                gtk::TargetEntry::new("image/png", gtk::TargetFlags::empty(), 1),
            ];
            let pb_clone = pb.clone();
            self.clipboard.set_with_data(&targets, move |_, sd, info| {
                if info == 0 {
                    sd.set(&sd.target(), 8, &gif_bytes);
                } else {
                    let _ = sd.set_pixbuf(&pb_clone);
                }
            });
        } else {
            self.clipboard.set_image(&pb);
        }
        self.mark_internal_write(&gif_h);
        self.perform_auto_paste();
    }

    // ── Shared-PC Privacy: Idle Expiry & Screen-Lock Wipeout ──

    fn check_idle_expiry(&self) {
        let (enabled, mins) = {
            let c = self.config.borrow();
            (c.auto_clear_unpinned_enabled, c.auto_clear_unpinned_minutes)
        };
        if !enabled {
            return;
        }
        let limit_secs = (mins.max(1) as u64) * 60;
        if self.state.borrow().last_activity_at.elapsed().as_secs() >= limit_secs {
            self.wipe_unpinned_silently();
            self.touch_activity();
        }
    }

    fn wipe_unpinned_silently(&self) {
        let (_, unpinned, _) = self.store.counts();
        if unpinned == 0 {
            return;
        }
        self.store.clear_unpinned();
        self.state.borrow_mut().last_internal_hash.clear();
        if self.popup.is_visible() {
            self.popup.refresh_list();
        }
    }

    fn sync_lock_watcher(&self) {
        if self.config.borrow().clear_unpinned_on_lock {
            self.start_lock_watcher();
        } else {
            self.stop_lock_watcher();
        }
    }

    fn start_lock_watcher(&self) {
        let (stop_flag, child_arc) = {
            let st = self.state.borrow();
            if st.lock_child.lock().unwrap().is_some() {
                return;
            }
            st.lock_stop_flag.store(false, Ordering::Relaxed);
            (Arc::clone(&st.lock_stop_flag), Arc::clone(&st.lock_child))
        };

        let (tx, rx) = mpsc::channel::<()>();
        let _ = thread::Builder::new()
            .name("clipfloat-lock-watch".to_string())
            .spawn(move || {
                let Ok(mut child) = Command::new("dbus-monitor")
                    .args([
                        "--session",
                        "type='signal',interface='org.gnome.ScreenSaver',member='ActiveChanged'",
                        "type='signal',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
                        "type='signal',interface='org.cinnamon.ScreenSaver',member='ActiveChanged'",
                        "type='signal',interface='org.mate.ScreenSaver',member='ActiveChanged'",
                    ])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    return;
                };
                let Some(stdout) = child.stdout.take() else {
                    let _ = child.kill();
                    return;
                };
                *child_arc.lock().unwrap() = Some(child);

                let reader = BufReader::new(stdout);
                let mut expect_bool = false;
                for line in reader.lines().flatten() {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let s = line.trim();
                    if s.contains("member=ActiveChanged") {
                        expect_bool = true;
                    } else if expect_bool && s.contains("boolean true") {
                        expect_bool = false;
                        let _ = tx.send(());
                    } else if expect_bool && s.contains("boolean false") {
                        expect_bool = false;
                    }
                }
                if let Some(mut c) = child_arc.lock().unwrap().take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            });

        let d = self.clone();
        let stop_check = Arc::clone(&self.state.borrow().lock_stop_flag);
        glib::timeout_add_local(Duration::from_millis(500), move || {
            if stop_check.load(Ordering::Relaxed) || d.state.borrow().shutting_down {
                return glib::ControlFlow::Break;
            }
            while rx.try_recv().is_ok() {
                d.wipe_unpinned_silently();
            }
            glib::ControlFlow::Continue
        });
    }

    fn stop_lock_watcher(&self) {
        let child_opt = {
            let st = self.state.borrow();
            st.lock_stop_flag.store(true, Ordering::Relaxed);
            let x = st.lock_child.lock().unwrap().take();
            x
        };
        if let Some(mut c) = child_opt {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    // ── Boot & Auto-Update Checks ──

    fn schedule_boot_update_check(&self, attempt: u8) {
        let (tx, rx) = mpsc::channel::<UpdateCheckResult>();
        let _ = thread::Builder::new()
            .name("clipfloat-boot-update".to_string())
            .spawn(move || {
                let _ = tx.send(check_for_updates(10));
            });

        let d = self.clone();
        glib::timeout_add_local(Duration::from_millis(120), move || {
            if d.state.borrow().shutting_down {
                return glib::ControlFlow::Break;
            }
            if let Ok(res) = rx.try_recv() {
                d.on_boot_update_checked(res, attempt);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn on_boot_update_checked(&self, res: UpdateCheckResult, attempt: u8) {
        if self.state.borrow().shutting_down {
            return;
        }
        if !res.ok {
            eprintln!(
                "[clipfloat] update check (attempt {attempt}) failed: {}",
                res.error
            );
            let retry_secs = match attempt {
                1 => Some(20),
                2 => Some(60),
                _ => None,
            };
            if let Some(secs) = retry_secs {
                let d = self.clone();
                glib::timeout_add_local_once(Duration::from_secs(secs), move || {
                    d.schedule_boot_update_check(attempt + 1);
                });
            }
            return;
        }

        self.popup.set_update_available(&res);
        let should_auto = res.update_available
            && self.config.borrow().auto_update
            && !self.state.borrow().auto_upd_in_flight;
        if should_auto {
            self.state.borrow_mut().auto_upd_in_flight = true;
            let sha = res.remote_commit.clone();
            eprintln!(
                "[clipfloat] auto-updating to {}...",
                sha.chars().take(7).collect::<String>()
            );
            let (tx, rx) = mpsc::channel();
            let _ = thread::Builder::new()
                .name("clipfloat-auto-upd".to_string())
                .spawn(move || {
                    let _ = tx.send(apply_https_update(&sha, None, None, None));
                });
            let d = self.clone();
            glib::timeout_add_local(Duration::from_millis(120), move || {
                if d.state.borrow().shutting_down {
                    return glib::ControlFlow::Break;
                }
                if let Ok((ok, msg)) = rx.try_recv() {
                    d.state.borrow_mut().auto_upd_in_flight = false;
                    eprintln!("[clipfloat] auto-update finished (ok={ok}): {msg}");
                    if ok {
                        d.toast.show_message(
                            &format!("{msg} — restarting"),
                            &d.x11.borrow(),
                            1800,
                        );
                        let d2 = d.clone();
                        glib::timeout_add_local_once(Duration::from_millis(300), move || {
                            d2.restart_in_place();
                        });
                    }
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        }
    }

    // ── Settings / Tray / Restart / Shutdown ──

    fn on_pause_toggled(&self, paused: bool) {
        let pause_item = {
            let mut st = self.state.borrow_mut();
            st.paused = paused;
            st.syncing_tray_pause = true;
            st.tray.as_ref().map(|t| t.pause_item.clone())
        };
        if let Some(item) = pause_item {
            item.set_active(paused);
        }
        self.state.borrow_mut().syncing_tray_pause = false;
    }

    fn on_apply_hotkey(&self, binding: &str) {
        let (ok, msg) = register_gnome_hotkey(binding, None);
        if ok {
            self.popup.show_toast(
                &format!("Popup hotkey: {}", format_hotkey_label(binding)),
                2800,
            );
        } else {
            let short: String = msg.chars().take(36).collect();
            self.popup
                .show_toast(&format!("Hotkey error: {short}"), 3200);
        }
    }

    fn on_apply_dump_hotkey(&self, binding: &str) {
        let (ok, msg) = register_dump_hotkey(binding, None);
        if ok {
            self.popup.update_hints();
            self.popup.show_toast(
                &format!("Dump hotkey: {}", format_hotkey_label(binding)),
                2800,
            );
        } else {
            let short: String = msg.chars().take(36).collect();
            self.popup
                .show_toast(&format!("Hotkey error: {short}"), 3200);
        }
    }

    pub fn restart_in_place(&self) {
        let installed = get_install_bin_dir().join("clipfloat");
        let exe = if installed.is_file() {
            installed
        } else {
            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("clipfloat"))
        };
        let _ = Command::new(exe)
            .arg("--restart")
            .env("CLIPFLOAT_POST_UPDATE", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let d = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(120), move || d.shutdown());
    }

    pub fn uninstall_and_quit(&self) {
        self.popup.cancel_pending_saves();
        {
            let mut st = self.state.borrow_mut();
            if st.shutting_down {
                return;
            }
            st.shutting_down = true;
            st.ipc_stop_flag.store(true, Ordering::SeqCst);
        }
        self.popup.hide_without_saving();
        self.stop_lock_watcher();
        self.media.shutdown();
        let ipc_handle = self.state.borrow_mut().ipc_thread.take();
        if let Some(h) = ipc_handle {
            let _ = h.join();
        }
        let paths = UninstallPaths::from_env();
        // Also terminate any stray older/duplicate ClipFloat processes (self_pid is automatically skipped)
        let _ = kill_clipfloat_processes(&[], true, None);
        let _ = perform_uninstall(&paths, false);
        self.x11.borrow_mut().close();
        gtk::main_quit();
    }

    pub fn shutdown(&self) {
        {
            let mut st = self.state.borrow_mut();
            if st.shutting_down {
                return;
            }
            st.shutting_down = true;
            st.ipc_stop_flag.store(true, Ordering::SeqCst);
        }
        self.stop_lock_watcher();
        self.media.shutdown();
        let ipc_handle = self.state.borrow_mut().ipc_thread.take();
        if let Some(h) = ipc_handle {
            let _ = h.join();
        }
        let _ = fs::remove_file(get_socket_path());
        self.x11.borrow_mut().close();
        gtk::main_quit();
    }
}

pub fn run_daemon(
    show_on_start: bool,
    show_dump: bool,
    quick_dump_on_start: bool,
) -> i32 {
    if let Some(existing) = send_ipc_command("status", 350) {
        if existing.starts_with("running") {
            if quick_dump_on_start {
                let _ = send_ipc_command("quick-dump", 500);
            } else if show_dump {
                let _ = send_ipc_command("dump", 500);
            } else if show_on_start {
                let _ = send_ipc_command("show", 500);
            }
            return 0;
        }
    }

    if gtk::init().is_err() {
        eprintln!("[clipfloat] Failed to initialize GTK3 display.");
        return 1;
    }

    load_bundled_fonts();

    unsafe {
        libc::signal(libc::SIGINT, handle_posix_signal as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handle_posix_signal as libc::sighandler_t);
    }

    let daemon = ClipFloatDaemon::new();

    if quick_dump_on_start {
        let d = daemon.clone();
        glib::timeout_add_local_once(Duration::from_millis(150), move || d.global_quick_dump());
    } else if show_dump {
        let d = daemon.clone();
        glib::timeout_add_local_once(Duration::from_millis(150), move || d.show_popup(true));
    } else if show_on_start {
        let d = daemon.clone();
        glib::timeout_add_local_once(Duration::from_millis(150), move || d.show_popup(false));
    }

    gtk::main();
    0
}
