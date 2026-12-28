"""Native X11 bridge using ctypes (libX11 + libXtst).

Provides:
- Active window & WM_CLASS inspection (for terminal-aware paste & privacy shield)
- Clipboard selection owner inspection (for KeePassXC / password-manager exclusion)
- Global mouse cursor coordinates
- Safe EWMH window activation / focus restore
- Layout-aware synthetic Ctrl+V / Ctrl+Shift+V paste via libXtst
- Smart multi-monitor popup position clamping
"""

from __future__ import annotations

import ctypes
import time
from ctypes import POINTER, Structure, byref, c_char, c_char_p, c_int, c_long, c_ubyte, c_uint, c_ulong, c_void_p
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
XK_Alt_L = 0xFFE9
XK_Alt_R = 0xFFEA
XK_Super_L = 0xFFEB
XK_Super_R = 0xFFEC
XK_v = 0x0076

_MODIFIER_KEYSYMS = (
    XK_Super_L,
    XK_Super_R,
    XK_Alt_L,
    XK_Alt_R,
    XK_Control_L,
    XK_Control_R,
    XK_Shift_L,
    XK_Shift_R,
)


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

    # Flip horizontally if overflowing right edge
    if x + popup_w > right_limit:
        flipped_x = cursor_x - popup_w - offset
        x = flipped_x if flipped_x >= left_limit else right_limit - popup_w

    # Flip vertically if overflowing bottom edge
    if y + popup_h > bottom_limit:
        flipped_y = cursor_y - popup_h - offset
        y = flipped_y if flipped_y >= top_limit else bottom_limit - popup_h

    # Final hard clamp so popup never clips on tiny screens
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


class X11Bridge:
    """Wrapper around libX11 & libXtst for X11 window/clipboard/paste operations."""

    def __init__(self) -> None:
        self.available = False
        self._x11 = None
        self._xtst = None
        self._dpy: Optional[int] = None
        self._root: int = 0
        self._atoms: dict[str, int] = {}
        self._init_libs()

    def _init_libs(self) -> None:
        try:
            x11 = ctypes.CDLL("libX11.so.6")
            xtst = ctypes.CDLL("libXtst.so.6")
        except OSError:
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
                # Xlib uses sizeof(long) bytes per 32-bit format item on 64-bit Linux!
                byte_len = count * ctypes.sizeof(c_ulong)
            else:
                byte_len = 0
            data = ctypes.string_at(prop_ptr, byte_len) if byte_len > 0 else b""
            return int(actual_type.value), fmt, data
        finally:
            self._x11.XFree(prop_ptr)

    def get_pointer_pos(self) -> Optional[Tuple[int, int]]:
        if not self.available:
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
        if not self.available:
            return 0
        _, fmt, data = self._get_property(self._root, "_NET_ACTIVE_WINDOW", XA_WINDOW)
        if fmt == 32 and len(data) >= ctypes.sizeof(c_ulong):
            return int(c_ulong.from_buffer_copy(data[: ctypes.sizeof(c_ulong)]).value)
        return 0

    def get_window_wm_class(self, win: int) -> str:
        """Return WM_CLASS (or /proc/<pid>/comm fallback) for a window, walking up parent chain."""
        if not self.available or not win:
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

            # Walk up parent window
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
        if not self.available:
            return ""
        owner = int(self._x11.XGetSelectionOwner(self._dpy, self._atoms["CLIPBOARD"]))
        if not owner:
            return ""
        return self.get_window_wm_class(owner)

    def get_clipboard_owner_window(self) -> int:
        if not self.available:
            return 0
        return int(self._x11.XGetSelectionOwner(self._dpy, self._atoms["CLIPBOARD"]))

    def activate_window(self, win: int) -> bool:
        """Send EWMH _NET_ACTIVE_WINDOW client message to reliably focus a window on GNOME X11."""
        if not self.available or not win:
            return False
        ev = _XClientMessageEvent()
        ev.type = CLIENT_MESSAGE
        ev.send_event = 1
        ev.display = self._dpy
        ev.window = win
        ev.message_type = self._atoms["_NET_ACTIVE_WINDOW"]
        ev.format = 32
        ev.data[0] = 1  # application request
        ev.data[1] = CURRENT_TIME
        ev.data[2] = 0
        ev.data[3] = 0
        ev.data[4] = 0
        mask = SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK
        self._x11.XSendEvent(self._dpy, self._root, 0, mask, byref(ev))
        self._x11.XFlush(self._dpy)
        return True

    def _release_held_modifiers(self) -> None:
        if not self.available:
            return
        keymap = (c_char * 32)()
        self._x11.XQueryKeymap(self._dpy, keymap)
        raw = bytes(keymap)
        for keysym in _MODIFIER_KEYSYMS:
            kc = int(self._x11.XKeysymToKeycode(self._dpy, keysym))
            if kc > 0:
                byte_idx = kc // 8
                bit_mask = 1 << (kc % 8)
                if byte_idx < 32 and (raw[byte_idx] & bit_mask):
                    self._xtst.XTestFakeKeyEvent(self._dpy, kc, 0, 0)
        self._x11.XFlush(self._dpy)

    def send_paste_shortcut(self, is_terminal: bool = False) -> bool:
        """Synthesize Ctrl+V (or Ctrl+Shift+V for terminals) via XTest."""
        if not self.available:
            return False
        ctrl_kc = int(self._x11.XKeysymToKeycode(self._dpy, XK_Control_L))
        shift_kc = int(self._x11.XKeysymToKeycode(self._dpy, XK_Shift_L))
        v_kc = int(self._x11.XKeysymToKeycode(self._dpy, XK_v))
        if not ctrl_kc or not v_kc:
            return False

        self._release_held_modifiers()
        time.sleep(0.01)

        self._xtst.XTestFakeKeyEvent(self._dpy, ctrl_kc, 1, 0)
        if is_terminal and shift_kc:
            self._xtst.XTestFakeKeyEvent(self._dpy, shift_kc, 1, 0)
        self._xtst.XTestFakeKeyEvent(self._dpy, v_kc, 1, 0)
        self._x11.XFlush(self._dpy)
        time.sleep(0.015)

        self._xtst.XTestFakeKeyEvent(self._dpy, v_kc, 0, 0)
        if is_terminal and shift_kc:
            self._xtst.XTestFakeKeyEvent(self._dpy, shift_kc, 0, 0)
        self._xtst.XTestFakeKeyEvent(self._dpy, ctrl_kc, 0, 0)
        self._x11.XFlush(self._dpy)
        return True
