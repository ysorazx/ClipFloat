//! Cross-Linux desktop bridge: dynamic dlopen FFI to libX11 + libXtst, plus graceful Wayland fallbacks.

use libc::{c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void};
use std::collections::HashMap;
use std::env;
use std::ffi::{CStr, CString};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr;
use std::thread;
use std::time::Duration;

const XA_WINDOW: c_ulong = 33;
const XA_CARDINAL: c_ulong = 6;
const XA_STRING: c_ulong = 31;
const CLIENT_MESSAGE: c_int = 33;
const SUBSTRUCTURE_REDIRECT_MASK: c_long = 1 << 20;
const SUBSTRUCTURE_NOTIFY_MASK: c_long = 1 << 19;

const XK_SHIFT_L: c_ulong = 0xFFE1;
const XK_SHIFT_R: c_ulong = 0xFFE2;
const XK_CONTROL_L: c_ulong = 0xFFE3;
const XK_CONTROL_R: c_ulong = 0xFFE4;
const XK_META_L: c_ulong = 0xFFE7;
const XK_META_R: c_ulong = 0xFFE8;
const XK_ALT_L: c_ulong = 0xFFE9;
const XK_ALT_R: c_ulong = 0xFFEA;
const XK_SUPER_L: c_ulong = 0xFFEB;
const XK_SUPER_R: c_ulong = 0xFFEC;
const XK_ISO_LEVEL3_SHIFT: c_ulong = 0xFE03;
const XK_PRINT: c_ulong = 0xFF61;
const XK_D: c_ulong = 0x0064;
const XK_V: c_ulong = 0x0076;

const MODIFIER_KEYSYMS: &[c_ulong] = &[
    XK_SUPER_L,
    XK_SUPER_R,
    XK_ALT_L,
    XK_ALT_R,
    XK_ISO_LEVEL3_SHIFT,
    XK_META_L,
    XK_META_R,
    XK_CONTROL_L,
    XK_CONTROL_R,
    XK_SHIFT_L,
    XK_SHIFT_R,
];

const TRIGGER_LETTER_KEYSYMS: &[c_ulong] = &[XK_V, XK_D];

const SCREENSHOT_PROCESS_NAMES: &[&str] = &[
    "gnome-screenshot",
    "flameshot",
    "spectacle",
    "scrot",
    "maim",
    "import",
    "xfce4-screenshooter",
    "xfce4-screensho",
    "grim",
    "slurp",
    "ksnip",
    "shutter",
    "obs",
    "simplescreenrecorder",
    "simplescreenrec",
    "kazam",
    "kooha",
    "peek",
    "xwd",
];

#[repr(C)]
struct XClientMessageEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    message_type: c_ulong,
    format: c_int,
    data: [c_long; 5],
    _pad: [u8; 96],
}

type XErrorHandler = extern "C" fn(*mut c_void, *mut c_void) -> c_int;
extern "C" fn silent_x11_error_handler(_dpy: *mut c_void, _ev: *mut c_void) -> c_int {
    0
}

struct X11Fns {
    _lib_x11: *mut c_void,
    _lib_xtst: *mut c_void,
    x_open_display: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    x_close_display: unsafe extern "C" fn(*mut c_void) -> c_int,
    x_set_error_handler: unsafe extern "C" fn(XErrorHandler) -> *mut c_void,
    x_default_root_window: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    x_intern_atom: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong,
    x_get_window_property: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        c_ulong,
        c_long,
        c_long,
        c_int,
        c_ulong,
        *mut c_ulong,
        *mut c_int,
        *mut c_ulong,
        *mut c_ulong,
        *mut *mut c_uchar,
    ) -> c_int,
    x_free: unsafe extern "C" fn(*mut c_void) -> c_int,
    x_get_selection_owner: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_ulong,
    x_query_tree: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        *mut c_ulong,
        *mut c_ulong,
        *mut *mut c_ulong,
        *mut c_uint,
    ) -> c_int,
    x_query_pointer: unsafe extern "C" fn(
        *mut c_void,
        c_ulong,
        *mut c_ulong,
        *mut c_ulong,
        *mut c_int,
        *mut c_int,
        *mut c_int,
        *mut c_int,
        *mut c_uint,
    ) -> c_int,
    x_send_event: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_long, *mut c_void) -> c_int,
    x_set_input_focus: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_ulong) -> c_int,
    x_flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    x_sync: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    x_keysym_to_keycode: unsafe extern "C" fn(*mut c_void, c_ulong) -> c_uchar,
    x_query_keymap: unsafe extern "C" fn(*mut c_void, *mut c_char) -> c_int,
    xtest_fake_key_event: unsafe extern "C" fn(*mut c_void, c_uint, c_int, c_ulong) -> c_int,
}

unsafe fn load_sym<T>(handle: *mut c_void, name: &str) -> Option<T> {
    let cname = CString::new(name).ok()?;
    let sym = libc::dlsym(handle, cname.as_ptr());
    if sym.is_null() {
        return None;
    }
    Some(std::mem::transmute_copy(&sym))
}

unsafe fn dlopen_any(names: &[&str]) -> *mut c_void {
    for n in names {
        if let Ok(cn) = CString::new(*n) {
            let h = libc::dlopen(cn.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if !h.is_null() {
                return h;
            }
        }
    }
    ptr::null_mut()
}

pub fn which(bin: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn detect_session_type() -> String {
    if let Ok(sess) = env::var("XDG_SESSION_TYPE") {
        let s = sess.trim().to_lowercase();
        if s == "wayland" || s == "x11" {
            return s;
        }
    }
    if env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty()).is_some() {
        return "wayland".to_string();
    }
    "x11".to_string()
}

pub fn compute_popup_position(
    cursor_x: i32,
    cursor_y: i32,
    popup_w: i32,
    popup_h: i32,
    screen_x: i32,
    screen_y: i32,
    screen_w: i32,
    screen_h: i32,
    offset: i32,
    margin: i32,
) -> (i32, i32) {
    let mut x = cursor_x + offset;
    let mut y = cursor_y + offset;

    let right_limit = screen_x + screen_w - margin;
    let bottom_limit = screen_y + screen_h - margin;
    let left_limit = screen_x + margin;
    let top_limit = screen_y + margin;

    if x + popup_w > right_limit {
        let flipped_x = cursor_x - popup_w - offset;
        x = if flipped_x >= left_limit {
            flipped_x
        } else {
            right_limit - popup_w
        };
    }
    if y + popup_h > bottom_limit {
        let flipped_y = cursor_y - popup_h - offset;
        y = if flipped_y >= top_limit {
            flipped_y
        } else {
            bottom_limit - popup_h
        };
    }

    let max_x = left_limit.max(right_limit - popup_w);
    let max_y = top_limit.max(bottom_limit - popup_h);
    (x.clamp(left_limit, max_x), y.clamp(top_limit, max_y))
}

pub fn is_matching_app(wm_class: &str, app_list: &[String]) -> bool {
    if wm_class.is_empty() {
        return false;
    }
    let cleaned = wm_class.replace('\0', " ");
    let tokens: Vec<String> = cleaned
        .split_whitespace()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let targets: Vec<String> = app_list
        .iter()
        .map(|a| a.trim().to_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    for tok in &tokens {
        for target in &targets {
            if tok == target || tok.contains(target.as_str()) {
                return true;
            }
        }
    }
    false
}

pub struct X11Bridge {
    pub session_type: String,
    pub available: bool,
    fns: Option<X11Fns>,
    dpy: *mut c_void,
    root: c_ulong,
    atoms: HashMap<String, c_ulong>,
    wtype: Option<PathBuf>,
    ydotool: Option<PathBuf>,
}

impl X11Bridge {
    pub fn new() -> Self {
        let session_type = detect_session_type();
        let mut bridge = Self {
            session_type: session_type.clone(),
            available: false,
            fns: None,
            dpy: ptr::null_mut(),
            root: 0,
            atoms: HashMap::new(),
            wtype: which("wtype"),
            ydotool: which("ydotool"),
        };
        if session_type == "x11" || env::var_os("DISPLAY").filter(|v| !v.is_empty()).is_some() {
            bridge.init_libs();
        }
        bridge
    }

    pub fn is_wayland(&self) -> bool {
        self.session_type == "wayland"
    }

    pub fn can_auto_paste(&self) -> bool {
        if !self.is_wayland() && self.available {
            return true;
        }
        if self.is_wayland() {
            return self.wtype.is_some() || self.ydotool.is_some();
        }
        false
    }

    fn init_libs(&mut self) {
        unsafe {
            let lib_x11 = dlopen_any(&["libX11.so.6", "libX11.so"]);
            let lib_xtst = dlopen_any(&["libXtst.so.6", "libXtst.so"]);
            if lib_x11.is_null() || lib_xtst.is_null() {
                return;
            }
            let fns = match (
                load_sym(lib_x11, "XOpenDisplay"),
                load_sym(lib_x11, "XCloseDisplay"),
                load_sym(lib_x11, "XSetErrorHandler"),
                load_sym(lib_x11, "XDefaultRootWindow"),
                load_sym(lib_x11, "XInternAtom"),
                load_sym(lib_x11, "XGetWindowProperty"),
                load_sym(lib_x11, "XFree"),
                load_sym(lib_x11, "XGetSelectionOwner"),
                load_sym(lib_x11, "XQueryTree"),
                load_sym(lib_x11, "XQueryPointer"),
                load_sym(lib_x11, "XSendEvent"),
                load_sym(lib_x11, "XSetInputFocus"),
                load_sym(lib_x11, "XFlush"),
                load_sym(lib_x11, "XSync"),
                load_sym(lib_x11, "XKeysymToKeycode"),
                load_sym(lib_x11, "XQueryKeymap"),
                load_sym(lib_xtst, "XTestFakeKeyEvent"),
            ) {
                (
                    Some(x_open_display),
                    Some(x_close_display),
                    Some(x_set_error_handler),
                    Some(x_default_root_window),
                    Some(x_intern_atom),
                    Some(x_get_window_property),
                    Some(x_free),
                    Some(x_get_selection_owner),
                    Some(x_query_tree),
                    Some(x_query_pointer),
                    Some(x_send_event),
                    Some(x_set_input_focus),
                    Some(x_flush),
                    Some(x_sync),
                    Some(x_keysym_to_keycode),
                    Some(x_query_keymap),
                    Some(xtest_fake_key_event),
                ) => X11Fns {
                    _lib_x11: lib_x11,
                    _lib_xtst: lib_xtst,
                    x_open_display,
                    x_close_display,
                    x_set_error_handler,
                    x_default_root_window,
                    x_intern_atom,
                    x_get_window_property,
                    x_free,
                    x_get_selection_owner,
                    x_query_tree,
                    x_query_pointer,
                    x_send_event,
                    x_set_input_focus,
                    x_flush,
                    x_sync,
                    x_keysym_to_keycode,
                    x_query_keymap,
                    xtest_fake_key_event,
                },
                _ => return,
            };

            (fns.x_set_error_handler)(silent_x11_error_handler);
            let dpy = (fns.x_open_display)(ptr::null());
            if dpy.is_null() {
                return;
            }
            let root = (fns.x_default_root_window)(dpy);
            for name in [
                "_NET_ACTIVE_WINDOW",
                "WM_CLASS",
                "WM_NAME",
                "_NET_WM_NAME",
                "UTF8_STRING",
                "_NET_WM_PID",
                "CLIPBOARD",
                "_NET_WM_STATE",
                "_NET_WM_STATE_ABOVE",
                "_NET_WM_STATE_SKIP_TASKBAR",
                "_NET_WM_STATE_SKIP_PAGER",
            ] {
                if let Ok(cn) = CString::new(name) {
                    let atom = (fns.x_intern_atom)(dpy, cn.as_ptr(), 0);
                    self.atoms.insert(name.to_string(), atom);
                }
            }
            self.dpy = dpy;
            self.root = root;
            self.fns = Some(fns);
            self.available = true;
        }
    }

    pub fn close(&mut self) {
        if let Some(ref fns) = self.fns {
            if !self.dpy.is_null() {
                unsafe {
                    (fns.x_close_display)(self.dpy);
                }
                self.dpy = ptr::null_mut();
                self.available = false;
            }
        }
    }

    fn get_property(&self, win: c_ulong, atom_name: &str, req_type: c_ulong) -> (c_ulong, c_int, Vec<u8>) {
        let Some(ref fns) = self.fns else {
            return (0, 0, Vec::new());
        };
        if !self.available || win == 0 {
            return (0, 0, Vec::new());
        }
        let Some(&atom) = self.atoms.get(atom_name) else {
            return (0, 0, Vec::new());
        };
        let mut actual_type: c_ulong = 0;
        let mut actual_format: c_int = 0;
        let mut nitems: c_ulong = 0;
        let mut bytes_after: c_ulong = 0;
        let mut prop_ptr: *mut c_uchar = ptr::null_mut();
        let status = unsafe {
            (fns.x_get_window_property)(
                self.dpy,
                win,
                atom,
                0,
                1024,
                0,
                req_type,
                &mut actual_type,
                &mut actual_format,
                &mut nitems,
                &mut bytes_after,
                &mut prop_ptr,
            )
        };
        if status != 0 || prop_ptr.is_null() {
            return (0, 0, Vec::new());
        }
        let byte_len = match actual_format {
            8 => nitems as usize,
            16 => (nitems as usize) * 2,
            32 => (nitems as usize) * std::mem::size_of::<c_ulong>(),
            _ => 0,
        };
        let data = if byte_len > 0 {
            unsafe { std::slice::from_raw_parts(prop_ptr, byte_len).to_vec() }
        } else {
            Vec::new()
        };
        unsafe {
            (fns.x_free)(prop_ptr as *mut c_void);
        }
        (actual_type, actual_format, data)
    }

    pub fn get_pointer_pos(&self) -> Option<(i32, i32)> {
        if !self.available || self.is_wayland() {
            return None;
        }
        let fns = self.fns.as_ref()?;
        let (mut rr, mut cr) = (0 as c_ulong, 0 as c_ulong);
        let (mut rx, mut ry, mut wx, mut wy) = (0 as c_int, 0 as c_int, 0 as c_int, 0 as c_int);
        let mut mask: c_uint = 0;
        let ok = unsafe {
            (fns.x_query_pointer)(
                self.dpy,
                self.root,
                &mut rr,
                &mut cr,
                &mut rx,
                &mut ry,
                &mut wx,
                &mut wy,
                &mut mask,
            )
        };
        if ok == 0 {
            None
        } else {
            Some((rx, ry))
        }
    }

    pub fn is_left_button_pressed(&self) -> bool {
        if !self.available || self.is_wayland() {
            return false;
        }
        let Some(fns) = self.fns.as_ref() else {
            return false;
        };
        let (mut rr, mut cr) = (0 as c_ulong, 0 as c_ulong);
        let (mut rx, mut ry, mut wx, mut wy) = (0 as c_int, 0 as c_int, 0 as c_int, 0 as c_int);
        let mut mask: c_uint = 0;
        let ok = unsafe {
            (fns.x_query_pointer)(
                self.dpy,
                self.root,
                &mut rr,
                &mut cr,
                &mut rx,
                &mut ry,
                &mut wx,
                &mut wy,
                &mut mask,
            )
        };
        ok != 0 && (mask & (1 << 8)) != 0
    }

    pub fn get_active_window(&self) -> u64 {
        if !self.available || self.is_wayland() {
            return 0;
        }
        let (_, fmt, data) = self.get_property(self.root, "_NET_ACTIVE_WINDOW", XA_WINDOW);
        if fmt == 32 && data.len() >= std::mem::size_of::<c_ulong>() {
            let mut bytes = [0u8; std::mem::size_of::<c_ulong>()];
            bytes.copy_from_slice(&data[..std::mem::size_of::<c_ulong>()]);
            return c_ulong::from_ne_bytes(bytes) as u64;
        }
        0
    }

    fn parent_window(&self, win: c_ulong) -> Option<c_ulong> {
        let fns = self.fns.as_ref()?;
        let mut root_ret: c_ulong = 0;
        let mut parent_ret: c_ulong = 0;
        let mut children_ptr: *mut c_ulong = ptr::null_mut();
        let mut nchildren: c_uint = 0;
        let ok = unsafe {
            (fns.x_query_tree)(
                self.dpy,
                win,
                &mut root_ret,
                &mut parent_ret,
                &mut children_ptr,
                &mut nchildren,
            )
        };
        if !children_ptr.is_null() {
            unsafe {
                (fns.x_free)(children_ptr as *mut c_void);
            }
        }
        if ok == 0 || parent_ret == 0 || parent_ret == self.root || parent_ret == win {
            None
        } else {
            Some(parent_ret)
        }
    }

    pub fn get_window_wm_class(&self, win: u64) -> String {
        if !self.available || win == 0 || self.is_wayland() {
            return String::new();
        }
        let mut cur = win as c_ulong;
        for _ in 0..8 {
            let (_, fmt, data) = self.get_property(cur, "WM_CLASS", XA_STRING);
            if fmt == 8 && !data.is_empty() {
                let parts: Vec<String> = data
                    .split(|&b| b == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| String::from_utf8_lossy(s).to_string())
                    .collect();
                if !parts.is_empty() {
                    return parts.join(" ");
                }
            }

            let (_, pfmt, pdata) = self.get_property(cur, "_NET_WM_PID", XA_CARDINAL);
            if pfmt == 32 && pdata.len() >= std::mem::size_of::<c_ulong>() {
                let mut bytes = [0u8; std::mem::size_of::<c_ulong>()];
                bytes.copy_from_slice(&pdata[..std::mem::size_of::<c_ulong>()]);
                let pid = c_ulong::from_ne_bytes(bytes);
                if pid > 0 {
                    if let Ok(comm) = fs::read_to_string(format!("/proc/{pid}/comm")) {
                        let t = comm.trim();
                        if !t.is_empty() {
                            return t.to_string();
                        }
                    }
                }
            }

            match self.parent_window(cur) {
                Some(p) => cur = p,
                None => break,
            }
        }
        String::new()
    }

    pub fn get_window_title(&self, win: u64) -> String {
        if !self.available || win == 0 || self.is_wayland() {
            return String::new();
        }
        let utf8_atom = *self.atoms.get("UTF8_STRING").unwrap_or(&0);
        let mut cur = win as c_ulong;
        for _ in 0..8 {
            let (_, fmt, data) = self.get_property(cur, "_NET_WM_NAME", utf8_atom);
            if fmt == 8 && !data.is_empty() {
                let slice = data.split(|&b| b == 0).next().unwrap_or(&data);
                let title = String::from_utf8_lossy(slice).trim().to_string();
                if !title.is_empty() {
                    return title;
                }
            }
            let (_, fmt2, data2) = self.get_property(cur, "WM_NAME", 0);
            if fmt2 == 8 && !data2.is_empty() {
                let slice = data2.split(|&b| b == 0).next().unwrap_or(&data2);
                let title = String::from_utf8_lossy(slice).trim().to_string();
                if !title.is_empty() {
                    return title;
                }
            }
            match self.parent_window(cur) {
                Some(p) => cur = p,
                None => break,
            }
        }
        String::new()
    }

    pub fn get_clipboard_owner_window(&self) -> u64 {
        if !self.available || self.is_wayland() {
            return 0;
        }
        let Some(ref fns) = self.fns else {
            return 0;
        };
        let Some(&clip) = self.atoms.get("CLIPBOARD") else {
            return 0;
        };
        unsafe { (fns.x_get_selection_owner)(self.dpy, clip) as u64 }
    }

    pub fn get_clipboard_owner_class(&self) -> String {
        let owner = self.get_clipboard_owner_window();
        if owner == 0 {
            String::new()
        } else {
            self.get_window_wm_class(owner)
        }
    }

    pub fn get_clipboard_owner_title(&self) -> String {
        let owner = self.get_clipboard_owner_window();
        if owner != 0 {
            let t = self.get_window_title(owner);
            if !t.is_empty() {
                return t;
            }
        }
        let active = self.get_active_window();
        if active != 0 {
            self.get_window_title(active)
        } else {
            String::new()
        }
    }

    pub fn is_printscreen_pressed(&self) -> bool {
        if !self.available || self.is_wayland() {
            return false;
        }
        let Some(ref fns) = self.fns else {
            return false;
        };
        let kc = unsafe { (fns.x_keysym_to_keycode)(self.dpy, XK_PRINT) as usize };
        if kc == 0 {
            return false;
        }
        let mut keymap = [0 as c_char; 32];
        unsafe {
            (fns.x_query_keymap)(self.dpy, keymap.as_mut_ptr());
        }
        let byte_idx = kc / 8;
        byte_idx < 32 && ((keymap[byte_idx] as u8) & (1 << (kc % 8))) != 0
    }

    pub fn is_screenshot_window_class(wm_class: &str) -> bool {
        let low = wm_class.replace('\0', " ").to_lowercase();
        if low.trim().is_empty() {
            return false;
        }
        SCREENSHOT_PROCESS_NAMES
            .iter()
            .any(|&tool| low.contains(tool))
    }

    pub fn detect_active_screenshot_tool() -> Option<String> {
        let my_pid = std::process::id().to_string();
        let entries = fs::read_dir("/proc").ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == my_pid || !name.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(comm) = fs::read_to_string(entry.path().join("comm")) {
                let low = comm.trim().to_lowercase();
                if SCREENSHOT_PROCESS_NAMES.contains(&low.as_str()) {
                    return Some(low);
                }
            }
        }
        None
    }

    pub fn activate_window(&self, win: u64) -> bool {
        self.activate_window_with_time(win, 0, false)
    }

    pub fn activate_window_with_time(
        &self,
        win: u64,
        timestamp: u32,
        force_input_focus: bool,
    ) -> bool {
        if !self.available || win == 0 || self.is_wayland() {
            return false;
        }
        let Some(ref fns) = self.fns else {
            return false;
        };
        let Some(&atom) = self.atoms.get("_NET_ACTIVE_WINDOW") else {
            return false;
        };
        // source_indication = 2 (pager / WM action) prevents GNOME Mutter from
        // blocking activation with focus-stealing prevention ("is ready" toast).
        let mut ev = XClientMessageEvent {
            type_: CLIENT_MESSAGE,
            serial: 0,
            send_event: 1,
            display: self.dpy,
            window: win as c_ulong,
            message_type: atom,
            format: 32,
            data: [2, timestamp as c_long, 0, 0, 0],
            _pad: [0u8; 96],
        };
        unsafe {
            (fns.x_send_event)(
                self.dpy,
                self.root,
                0,
                SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
                (&mut ev as *mut XClientMessageEvent) as *mut c_void,
            );
            if force_input_focus {
                // RevertToParent = 2
                (fns.x_set_input_focus)(self.dpy, win as c_ulong, 2, timestamp as c_ulong);
            }
            (fns.x_flush)(self.dpy);
        }
        true
    }

    pub fn any_trigger_keys_pressed(&self) -> bool {
        if !self.available || self.is_wayland() {
            return false;
        }
        let Some(ref fns) = self.fns else {
            return false;
        };
        let mut keymap = [0 as c_char; 32];
        unsafe {
            (fns.x_query_keymap)(self.dpy, keymap.as_mut_ptr());
        }
        for &ks in MODIFIER_KEYSYMS.iter().chain(TRIGGER_LETTER_KEYSYMS.iter()) {
            let kc = unsafe { (fns.x_keysym_to_keycode)(self.dpy, ks) as usize };
            if kc > 0 {
                let byte_idx = kc / 8;
                if byte_idx < 32 && ((keymap[byte_idx] as u8) & (1 << (kc % 8))) != 0 {
                    return true;
                }
            }
        }
        false
    }

    fn release_held_modifiers(&self, extra_keycodes: &[u32]) -> bool {
        let Some(ref fns) = self.fns else {
            return false;
        };
        if !self.available {
            return false;
        }
        let mut keymap = [0 as c_char; 32];
        unsafe {
            (fns.x_query_keymap)(self.dpy, keymap.as_mut_ptr());
        }
        let mut keycodes: Vec<u32> = Vec::new();
        for &ks in MODIFIER_KEYSYMS {
            let kc = unsafe { (fns.x_keysym_to_keycode)(self.dpy, ks) as u32 };
            if kc > 0 && !keycodes.contains(&kc) {
                keycodes.push(kc);
            }
        }
        for &kc in extra_keycodes {
            if kc > 0 && !keycodes.contains(&kc) {
                keycodes.push(kc);
            }
        }
        let mut released = false;
        for kc in keycodes {
            let byte_idx = (kc as usize) / 8;
            let bit_mask = 1u8 << ((kc as usize) % 8);
            if byte_idx < 32 && ((keymap[byte_idx] as u8) & bit_mask) != 0 {
                unsafe {
                    (fns.xtest_fake_key_event)(self.dpy, kc, 0, 0);
                }
                released = true;
            }
        }
        if released {
            unsafe {
                (fns.x_sync)(self.dpy, 0);
            }
        }
        released
    }

    fn send_wayland_paste(&self, is_terminal: bool) -> bool {
        if let Some(ref wtype) = self.wtype {
            let args: &[&str] = if is_terminal {
                &["-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl"]
            } else {
                &["-M", "ctrl", "-k", "v", "-m", "ctrl"]
            };
            if let Ok(st) = Command::new(wtype)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
            {
                return st.success();
            }
        }
        if let Some(ref ydotool) = self.ydotool {
            let args: &[&str] = if is_terminal {
                &["key", "29:1", "42:1", "47:1", "47:0", "42:0", "29:0"]
            } else {
                &["key", "29:1", "47:1", "47:0", "29:0"]
            };
            if let Ok(st) = Command::new(ydotool)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
            {
                return st.success();
            }
        }
        false
    }

    pub fn send_paste_shortcut(&self, is_terminal: bool) -> bool {
        if self.is_wayland() {
            return self.send_wayland_paste(is_terminal);
        }
        if !self.available {
            return false;
        }
        let Some(ref fns) = self.fns else {
            return false;
        };
        let ctrl_kc = unsafe { (fns.x_keysym_to_keycode)(self.dpy, XK_CONTROL_L) as u32 };
        let shift_kc = unsafe { (fns.x_keysym_to_keycode)(self.dpy, XK_SHIFT_L) as u32 };
        let v_kc = unsafe { (fns.x_keysym_to_keycode)(self.dpy, XK_V) as u32 };
        if ctrl_kc == 0 || v_kc == 0 {
            return false;
        }
        let released = self.release_held_modifiers(&[v_kc]);
        thread::sleep(Duration::from_millis(if released { 25 } else { 10 }));

        unsafe {
            (fns.xtest_fake_key_event)(self.dpy, ctrl_kc, 1, 0);
            if is_terminal && shift_kc != 0 {
                (fns.xtest_fake_key_event)(self.dpy, shift_kc, 1, 0);
            }
            (fns.xtest_fake_key_event)(self.dpy, v_kc, 1, 0);
            (fns.x_sync)(self.dpy, 0);
        }
        thread::sleep(Duration::from_millis(25));
        unsafe {
            (fns.xtest_fake_key_event)(self.dpy, v_kc, 0, 0);
            if is_terminal && shift_kc != 0 {
                (fns.xtest_fake_key_event)(self.dpy, shift_kc, 0, 0);
            }
            (fns.xtest_fake_key_event)(self.dpy, ctrl_kc, 0, 0);
            (fns.x_sync)(self.dpy, 0);
        }
        true
    }
}

impl Default for X11Bridge {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for X11Bridge {
    fn drop(&mut self) {
        self.close();
    }
}

// Keep CStr used warning-free if extended
#[allow(dead_code)]
fn _cstr_unused(_: &CStr) {}
