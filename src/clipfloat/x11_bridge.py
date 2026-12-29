"""Cross-Linux desktop bridge (native X11 libX11 + libXtst, plus graceful Wayland fallbacks).

Provides:
- Session detection (X11 vs Wayland)
- Active window & WM_CLASS inspection (for terminal-aware paste & privacy shield)
- Clipboard selection owner inspection (for KeePassXC / password-manager exclusion)
- Global mouse cursor coordinates
- Safe EWMH window activation / focus restore
- Layout-aware synthetic Ctrl+V / Ctrl+Shift+V paste (XTest on X11; wtype/ydotool on Wayland)
- Smart multi-monitor popup position clamping
"""

from __future__ import annotations

import ctypes
import ctypes.util
import os
import shutil
import subprocess
import time
from ctypes import (
    POINTER,
    Structure,
    byref,
    c_char,
    c_char_p,
    c_int,
    c_long,
    c_ubyte,
    c_uint,
    c_ulong,
    c_void_p,
)
from pathlib import Path
from typing import Iterable, Optional, Tuple

# X11 constants
XA_WINDOW = 33
XA_CARDINAL = 6
XA_STRING = 31
CLIENT_MESSAGE = 33
SUBSTRUCTURE_REDIRECT_MASK = 1 << 20
SUBSTRUCTURE_NOTIFY_MASK = 1 << 19
CURRENT_TIME = 0

# KeySyms
XK_Shift_L = 0xFFE1
XK_Shift_R = 0xFFE2
XK_Control_L = 0xFFE3
XK_Control_R = 0xFFE4
XK_Meta_L = 0xFFE7
XK_Meta_R = 0xFFE8
XK_Alt_L = 0xFFE9
XK_Alt_R = 0xFFEA
XK_Super_L = 0xFFEB
XK_Super_R = 0xFFEC
XK_ISO_Level3_Shift = 0xFE03
XK_Print = 0xFF61
XK_d = 0x0064
XK_v = 0x0076

SCREENSHOT_PROCESS_NAMES = frozenset(
    {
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
    }
)

_MODIFIER_KEYSYMS = (
    XK_Super_L,
    XK_Super_R,
    XK_Alt_L,
    XK_Alt_R,
    XK_ISO_Level3_Shift,
    XK_Meta_L,
    XK_Meta_R,
    XK_Control_L,
    XK_Control_R,
    XK_Shift_L,
    XK_Shift_R,
)

_TRIGGER_LETTER_KEYSYMS = (
    XK_v,
    XK_d,
)


def detect_session_type() -> str:
    """Return 'wayland' or 'x11' based on standard Linux desktop env vars."""
    sess = os.environ.get("XDG_SESSION_TYPE", "").strip().lower()
    if sess in ("wayland", "x11"):
        return sess
    if os.environ.get("WAYLAND_DISPLAY"):
        return "wayland"
    return "x11"


class _XClientMessageEvent(Structure):
    """64-bit safe XClientMessageEvent padded to full XEvent union size (192 bytes)."""

    _fields_ = [
        ("type", c_int),
        ("serial", c_ulong),
        ("send_event", c_int),
        ("display", c_void_p),
        ("window", c_ulong),
        ("message_type", c_ulong),
        ("format", c_int),
        ("data", c_long * 5),
        ("_pad", c_char * 96),
    ]


_XErrorHandlerFunc = ctypes.CFUNCTYPE(c_int, c_void_p, c_void_p)


def _silent_x11_error_handler(_display: c_void_p, _event: c_void_p) -> int:
    """Prevent BadWindow / BadMatch errors from aborting the daemon."""
    return 0


_ERROR_HANDLER_REF = _XErrorHandlerFunc(_silent_x11_error_handler)


def compute_popup_position(
    cursor_x: int,
    cursor_y: int,
    popup_w: int,
    popup_h: int,
    screen_x: int,
    screen_y: int,
    screen_w: int,
    screen_h: int,
    offset: int = 14,
    margin: int = 12,
) -> Tuple[int, int]:
    """Compute ideal popup (x, y) near mouse cursor, cleanly clamped inside monitor bounds."""
    x = cursor_x + offset
    y = cursor_y + offset

    right_limit = screen_x + screen_w - margin
    bottom_limit = screen_y + screen_h - margin
    left_limit = screen_x + margin
    top_limit = screen_y + margin

    if x + popup_w > right_limit:
        flipped_x = cursor_x - popup_w - offset
        x = flipped_x if flipped_x >= left_limit else right_limit - popup_w

    if y + popup_h > bottom_limit:
        flipped_y = cursor_y - popup_h - offset
        y = flipped_y if flipped_y >= top_limit else bottom_limit - popup_h

    x = max(left_limit, min(x, max(left_limit, right_limit - popup_w)))
    y = max(top_limit, min(y, max(top_limit, bottom_limit - popup_h)))
    return int(x), int(y)


def is_matching_app(wm_class: str, app_list: Iterable[str]) -> bool:
    """Check whether a window's WM_CLASS or process name matches any entry in app_list."""
    if not wm_class:
        return False
    tokens = [t.strip().lower() for t in wm_class.replace("\x00", " ").split() if t.strip()]
    targets = [a.strip().lower() for a in app_list if a.strip()]
    for tok in tokens:
        for target in targets:
            if tok == target or target in tok:
                return True
    return False


def _load_shared_lib(preferred_soname: str, short_name: str) -> Optional[ctypes.CDLL]:
    """Load a shared library portably across Debian/Ubuntu/Fedora/Arch/NixOS/Alpine."""
    for candidate in (preferred_soname, ctypes.util.find_library(short_name)):
        if not candidate:
            continue
        try:
            return ctypes.CDLL(candidate)
        except OSError:
            continue
    return None


class X11Bridge:
    """Native X11 bridge (libX11 + libXtst) with graceful Wayland tool fallbacks."""

    def __init__(self) -> None:
        self.session_type = detect_session_type()
        self.available = False
        self._x11 = None
        self._xtst = None
        self._dpy: Optional[int] = None
        self._root: int = 0
        self._atoms: dict[str, int] = {}
        self._wtype = shutil.which("wtype")
        self._ydotool = shutil.which("ydotool")
        if self.session_type == "x11" or os.environ.get("DISPLAY"):
            self._init_libs()

    @property
    def is_wayland(self) -> bool:
        return self.session_type == "wayland"

    def can_auto_paste(self) -> bool:
        if not self.is_wayland and self.available:
            return True
        if self.is_wayland:
            return bool(self._wtype or self._ydotool)
        return False

    def _init_libs(self) -> None:
        x11 = _load_shared_lib("libX11.so.6", "X11")
        xtst = _load_shared_lib("libXtst.so.6", "Xtst")
        if not x11 or not xtst:
            return

        x11.XOpenDisplay.argtypes = [c_char_p]
        x11.XOpenDisplay.restype = c_void_p
        x11.XCloseDisplay.argtypes = [c_void_p]
        x11.XCloseDisplay.restype = c_int
        x11.XSetErrorHandler.argtypes = [_XErrorHandlerFunc]
        x11.XSetErrorHandler.restype = c_void_p
        x11.XDefaultRootWindow.argtypes = [c_void_p]
        x11.XDefaultRootWindow.restype = c_ulong
        x11.XInternAtom.argtypes = [c_void_p, c_char_p, c_int]
        x11.XInternAtom.restype = c_ulong
        x11.XGetWindowProperty.argtypes = [
            c_void_p,
            c_ulong,
            c_ulong,
            c_long,
            c_long,
            c_int,
            c_ulong,
            POINTER(c_ulong),
            POINTER(c_int),
            POINTER(c_ulong),
            POINTER(c_ulong),
            POINTER(POINTER(c_ubyte)),
        ]
        x11.XGetWindowProperty.restype = c_int
        x11.XFree.argtypes = [c_void_p]
        x11.XFree.restype = c_int
        x11.XGetSelectionOwner.argtypes = [c_void_p, c_ulong]
        x11.XGetSelectionOwner.restype = c_ulong
        x11.XQueryTree.argtypes = [
            c_void_p,
            c_ulong,
            POINTER(c_ulong),
            POINTER(c_ulong),
            POINTER(POINTER(c_ulong)),
            POINTER(c_uint),
        ]
        x11.XQueryTree.restype = c_int
        x11.XQueryPointer.argtypes = [
            c_void_p,
            c_ulong,
            POINTER(c_ulong),
            POINTER(c_ulong),
            POINTER(c_int),
            POINTER(c_int),
            POINTER(c_int),
            POINTER(c_int),
            POINTER(c_uint),
        ]
        x11.XQueryPointer.restype = c_int
        x11.XSendEvent.argtypes = [c_void_p, c_ulong, c_int, c_long, c_void_p]
        x11.XSendEvent.restype = c_int
        x11.XFlush.argtypes = [c_void_p]
        x11.XFlush.restype = c_int
        x11.XSync.argtypes = [c_void_p, c_int]
        x11.XSync.restype = c_int
        x11.XKeysymToKeycode.argtypes = [c_void_p, c_ulong]
        x11.XKeysymToKeycode.restype = c_ubyte
        x11.XQueryKeymap.argtypes = [c_void_p, c_char * 32]
        x11.XQueryKeymap.restype = c_int

        xtst.XTestFakeKeyEvent.argtypes = [c_void_p, c_uint, c_int, c_ulong]
        xtst.XTestFakeKeyEvent.restype = c_int

        x11.XSetErrorHandler(_ERROR_HANDLER_REF)
        dpy = x11.XOpenDisplay(None)
        if not dpy:
            return

        self._x11 = x11
        self._xtst = xtst
        self._dpy = dpy
        self._root = int(x11.XDefaultRootWindow(dpy))
        for name in (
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
        ):
            self._atoms[name] = int(x11.XInternAtom(dpy, name.encode("ascii"), 0))
        self.available = True

    def close(self) -> None:
        if self._x11 and self._dpy:
            try:
                self._x11.XCloseDisplay(self._dpy)
            except Exception:
                pass
            self._dpy = None
            self.available = False

    def _get_property(self, win: int, atom_name: str, req_type: int = 0) -> Tuple[int, int, bytes]:
        if not self.available or not win:
            return 0, 0, b""
        atom = self._atoms.get(atom_name)
        if not atom:
            return 0, 0, b""
        actual_type = c_ulong(0)
        actual_format = c_int(0)
        nitems = c_ulong(0)
        bytes_after = c_ulong(0)
        prop_ptr = POINTER(c_ubyte)()
        status = self._x11.XGetWindowProperty(
            self._dpy,
            win,
            atom,
            0,
            1024,
            0,
            req_type,
            byref(actual_type),
            byref(actual_format),
            byref(nitems),
            byref(bytes_after),
            byref(prop_ptr),
        )
        if status != 0 or not prop_ptr:
            return 0, 0, b""
        try:
            fmt = int(actual_format.value)
            count = int(nitems.value)
            if fmt == 8:
                byte_len = count
            elif fmt == 16:
                byte_len = count * 2
            elif fmt == 32:
                byte_len = count * ctypes.sizeof(c_ulong)
            else:
                byte_len = 0
            data = ctypes.string_at(prop_ptr, byte_len) if byte_len > 0 else b""
            return int(actual_type.value), fmt, data
        finally:
            self._x11.XFree(prop_ptr)

    def get_pointer_pos(self) -> Optional[Tuple[int, int]]:
        if not self.available or self.is_wayland:
            return None
        root_ret = c_ulong(0)
        child_ret = c_ulong(0)
        rx = c_int(0)
        ry = c_int(0)
        wx = c_int(0)
        wy = c_int(0)
        mask = c_uint(0)
        ok = self._x11.XQueryPointer(
            self._dpy,
            self._root,
            byref(root_ret),
            byref(child_ret),
            byref(rx),
            byref(ry),
            byref(wx),
            byref(wy),
            byref(mask),
        )
        if not ok:
            return None
        return int(rx.value), int(ry.value)

    def get_active_window(self) -> int:
        if not self.available or self.is_wayland:
            return 0
        _, fmt, data = self._get_property(self._root, "_NET_ACTIVE_WINDOW", XA_WINDOW)
        if fmt == 32 and len(data) >= ctypes.sizeof(c_ulong):
            return int(c_ulong.from_buffer_copy(data[: ctypes.sizeof(c_ulong)]).value)
        return 0

    def get_window_wm_class(self, win: int) -> str:
        """Return WM_CLASS (or /proc/<pid>/comm fallback) for a window, walking up parent chain."""
        if not self.available or not win or self.is_wayland:
            return ""
        cur = win
        for _ in range(8):
            _, fmt, data = self._get_property(cur, "WM_CLASS", XA_STRING)
            if fmt == 8 and data:
                parts = [p.decode("utf-8", errors="ignore") for p in data.split(b"\x00") if p]
                if parts:
                    return " ".join(parts)

            _, pfmt, pdata = self._get_property(cur, "_NET_WM_PID", XA_CARDINAL)
            if pfmt == 32 and len(pdata) >= ctypes.sizeof(c_ulong):
                pid = int(c_ulong.from_buffer_copy(pdata[: ctypes.sizeof(c_ulong)]).value)
                if pid > 0:
                    try:
                        comm = Path(f"/proc/{pid}/comm").read_text(encoding="utf-8").strip()
                        if comm:
                            return comm
                    except OSError:
                        pass

            root_ret = c_ulong(0)
            parent_ret = c_ulong(0)
            children_ptr = POINTER(c_ulong)()
            nchildren = c_uint(0)
            ok = self._x11.XQueryTree(
                self._dpy,
                cur,
                byref(root_ret),
                byref(parent_ret),
                byref(children_ptr),
                byref(nchildren),
            )
            if children_ptr:
                self._x11.XFree(children_ptr)
            parent = int(parent_ret.value)
            if not ok or parent == 0 or parent == self._root or parent == cur:
                break
            cur = parent
        return ""

    def get_window_title(self, win: int) -> str:
        """Return _NET_WM_NAME (UTF-8) or WM_NAME for a window, walking up parent chain."""
        if not self.available or not win or self.is_wayland:
            return ""
        cur = win
        utf8_atom = self._atoms.get("UTF8_STRING", 0)
        for _ in range(8):
            _, fmt, data = self._get_property(cur, "_NET_WM_NAME", utf8_atom)
            if fmt == 8 and data:
                title = data.split(b"\x00", 1)[0].decode("utf-8", errors="ignore").strip()
                if title:
                    return title
            _, fmt2, data2 = self._get_property(cur, "WM_NAME", 0)
            if fmt2 == 8 and data2:
                title = data2.split(b"\x00", 1)[0].decode("utf-8", errors="ignore").strip()
                if title:
                    return title

            root_ret = c_ulong(0)
            parent_ret = c_ulong(0)
            children_ptr = POINTER(c_ulong)()
            nchildren = c_uint(0)
            ok = self._x11.XQueryTree(
                self._dpy,
                cur,
                byref(root_ret),
                byref(parent_ret),
                byref(children_ptr),
                byref(nchildren),
            )
            if children_ptr:
                self._x11.XFree(children_ptr)
            parent = int(parent_ret.value)
            if not ok or parent == 0 or parent == self._root or parent == cur:
                break
            cur = parent
        return ""

    def get_clipboard_owner_class(self) -> str:
        if not self.available or self.is_wayland:
            return ""
        owner = int(self._x11.XGetSelectionOwner(self._dpy, self._atoms["CLIPBOARD"]))
        if not owner:
            return ""
        return self.get_window_wm_class(owner)

    def get_clipboard_owner_title(self) -> str:
        if not self.available or self.is_wayland:
            return ""
        owner = int(self._x11.XGetSelectionOwner(self._dpy, self._atoms["CLIPBOARD"]))
        if owner:
            title = self.get_window_title(owner)
            if title:
                return title
        active = self.get_active_window()
        return self.get_window_title(active) if active else ""

    def is_printscreen_pressed(self) -> bool:
        """Check live X11 keymap to see if the PrintScreen key is currently pressed."""
        if not self.available or self.is_wayland:
            return False
        kc = int(self._x11.XKeysymToKeycode(self._dpy, XK_Print))
        if kc <= 0:
            return False
        keymap = (c_char * 32)()
        self._x11.XQueryKeymap(self._dpy, keymap)
        raw = bytes(keymap)
        byte_idx = kc // 8
        return byte_idx < 32 and bool(raw[byte_idx] & (1 << (kc % 8)))

    @staticmethod
    def detect_active_screenshot_tool() -> Optional[str]:
        """Fast /proc comm scan for active screenshot or screen-recording tools."""
        my_pid = str(os.getpid())
        try:
            with os.scandir("/proc") as entries:
                for entry in entries:
                    name = entry.name
                    if not name.isdigit() or name == my_pid:
                        continue
                    try:
                        comm = Path(entry.path, "comm").read_text(encoding="utf-8", errors="ignore").strip().lower()
                        if comm in SCREENSHOT_PROCESS_NAMES:
                            return comm
                    except OSError:
                        continue
        except OSError:
            pass
        return None

    def get_clipboard_owner_window(self) -> int:
        if not self.available or self.is_wayland:
            return 0
        return int(self._x11.XGetSelectionOwner(self._dpy, self._atoms["CLIPBOARD"]))

    def activate_window(self, win: int) -> bool:
        """Send EWMH _NET_ACTIVE_WINDOW client message to reliably focus a window on X11."""
        if not self.available or not win or self.is_wayland:
            return False
        ev = _XClientMessageEvent()
        ev.type = CLIENT_MESSAGE
        ev.send_event = 1
        ev.display = self._dpy
        ev.window = win
        ev.message_type = self._atoms["_NET_ACTIVE_WINDOW"]
        ev.format = 32
        ev.data[0] = 1
        ev.data[1] = CURRENT_TIME
        ev.data[2] = 0
        ev.data[3] = 0
        ev.data[4] = 0
        mask = SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK
        self._x11.XSendEvent(self._dpy, self._root, 0, mask, byref(ev))
        self._x11.XFlush(self._dpy)
        return True

    def any_trigger_keys_pressed(
        self, extra_keysyms: Iterable[int] = _TRIGGER_LETTER_KEYSYMS
    ) -> bool:
        """Return True if any modifier or hotkey letter (e.g. Super/Alt/Ctrl/Shift/V/D) is held."""
        if not self.available or self.is_wayland:
            return False
        keymap = (c_char * 32)()
        self._x11.XQueryKeymap(self._dpy, keymap)
        raw = bytes(keymap)
        for keysym in (*_MODIFIER_KEYSYMS, *extra_keysyms):
            kc = int(self._x11.XKeysymToKeycode(self._dpy, keysym))
            if kc > 0:
                byte_idx = kc // 8
                if byte_idx < 32 and (raw[byte_idx] & (1 << (kc % 8))):
                    return True
        return False

    def _release_held_modifiers(self, extra_keycodes: Iterable[int] = ()) -> bool:
        """Release any currently-held modifiers (and target keycodes like V) before synthetic Ctrl+V."""
        if not self.available:
            return False
        keymap = (c_char * 32)()
        self._x11.XQueryKeymap(self._dpy, keymap)
        raw = bytes(keymap)
        keycodes: list[int] = []
        for keysym in _MODIFIER_KEYSYMS:
            kc = int(self._x11.XKeysymToKeycode(self._dpy, keysym))
            if kc > 0 and kc not in keycodes:
                keycodes.append(kc)
        for kc in extra_keycodes:
            if kc > 0 and kc not in keycodes:
                keycodes.append(int(kc))

        released = False
        for kc in keycodes:
            byte_idx = kc // 8
            bit_mask = 1 << (kc % 8)
            if byte_idx < 32 and (raw[byte_idx] & bit_mask):
                self._xtst.XTestFakeKeyEvent(self._dpy, kc, 0, 0)
                released = True
        if released:
            self._x11.XSync(self._dpy, 0)
        return released

    def _send_wayland_paste(self, is_terminal: bool = False) -> bool:
        try:
            if self._wtype:
                cmd = (
                    [self._wtype, "-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl"]
                    if is_terminal
                    else [self._wtype, "-M", "ctrl", "-k", "v", "-m", "ctrl"]
                )
                res = subprocess.run(cmd, timeout=2, check=False, capture_output=True)
                return res.returncode == 0
            if self._ydotool:
                # Linux input event codes: 29=KEY_LEFTCTRL, 42=KEY_LEFTSHIFT, 47=KEY_V
                seq = (
                    ["29:1", "42:1", "47:1", "47:0", "42:0", "29:0"]
                    if is_terminal
                    else ["29:1", "47:1", "47:0", "29:0"]
                )
                res = subprocess.run(
                    [self._ydotool, "key", *seq], timeout=2, check=False, capture_output=True
                )
                return res.returncode == 0
        except Exception:
            return False
        return False

    def send_paste_shortcut(self, is_terminal: bool = False) -> bool:
        """Synthesize Ctrl+V (or Ctrl+Shift+V for terminals) on X11 or Wayland."""
        if self.is_wayland:
            return self._send_wayland_paste(is_terminal=is_terminal)

        if not self.available:
            return False
        ctrl_kc = int(self._x11.XKeysymToKeycode(self._dpy, XK_Control_L))
        shift_kc = int(self._x11.XKeysymToKeycode(self._dpy, XK_Shift_L))
        v_kc = int(self._x11.XKeysymToKeycode(self._dpy, XK_v))
        if not ctrl_kc or not v_kc:
            return False

        # Release any stuck modifier OR V key (X11 ignores KeyPress on an already-down keycode!)
        released = self._release_held_modifiers(extra_keycodes=(v_kc,))
        time.sleep(0.025 if released else 0.01)

        self._xtst.XTestFakeKeyEvent(self._dpy, ctrl_kc, 1, 0)
        if is_terminal and shift_kc:
            self._xtst.XTestFakeKeyEvent(self._dpy, shift_kc, 1, 0)
        self._xtst.XTestFakeKeyEvent(self._dpy, v_kc, 1, 0)
        self._x11.XSync(self._dpy, 0)
        time.sleep(0.025)

        self._xtst.XTestFakeKeyEvent(self._dpy, v_kc, 0, 0)
        if is_terminal and shift_kc:
            self._xtst.XTestFakeKeyEvent(self._dpy, shift_kc, 0, 0)
        self._xtst.XTestFakeKeyEvent(self._dpy, ctrl_kc, 0, 0)
        self._x11.XSync(self._dpy, 0)
        return True
