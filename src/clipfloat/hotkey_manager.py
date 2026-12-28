"""Multi-DE user-space hotkey & XDG autostart registration (GNOME, Cinnamon, XFCE, MATE, KDE+)."""

from __future__ import annotations

import ast
import os
import shutil
import subprocess
from pathlib import Path
from typing import Tuple

CUSTOM_BINDING_PATH = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat/"
DUMP_BINDING_PATH = (
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat-dump/"
)
CINNAMON_TOGGLE_ID = "clipfloat-toggle"
CINNAMON_DUMP_ID = "clipfloat-dump"

AVAILABLE_HOTKEYS = [
    ("<Super>v", "Win + V  (Windows style)"),
    ("<Control><Alt>v", "Ctrl + Alt + V"),
    ("<Super><Shift>v", "Win + Shift + V"),
    ("<Alt>v", "Alt + V"),
]

AVAILABLE_DUMP_HOTKEYS = [
    ("<Super><Alt>v", "Win + Alt + V  (Recommended)"),
    ("<Control><Shift>d", "Ctrl + Shift + D"),
    ("<Super><Shift>d", "Win + Shift + D"),
    ("<Control><Alt>d", "Ctrl + Alt + D"),
    ("<Control>d", "Ctrl + D  (Overrides terminal EOF)"),
]


def detect_desktop() -> str:
    """Detect current Linux desktop environment in lowercase."""
    raw = " ".join(
        filter(
            None,
            [
                os.environ.get("XDG_CURRENT_DESKTOP", ""),
                os.environ.get("DESKTOP_SESSION", ""),
            ],
        )
    ).lower()
    if "cinnamon" in raw:
        return "cinnamon"
    if "xfce" in raw:
        return "xfce"
    if "mate" in raw:
        return "mate"
    if "kde" in raw or "plasma" in raw:
        return "kde"
    if "hyprland" in raw:
        return "hyprland"
    if "sway" in raw:
        return "sway"
    if "i3" in raw:
        return "i3"
    if "gnome" in raw or "ubuntu" in raw or "pop" in raw or "budgie" in raw or "zorin" in raw:
        return "gnome"
    return raw or "unknown"


def _run_cmd(cmd: list[str]) -> Tuple[bool, str]:
    if not shutil.which(cmd[0]):
        return False, f"{cmd[0]} not found"
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=5, check=False)
        return res.returncode == 0, (res.stdout or res.stderr).strip()
    except Exception as exc:
        return False, str(exc)


def _run_gsettings(*args: str) -> Tuple[bool, str]:
    return _run_cmd(["gsettings", *args])


def _parse_gvariant_str_list(raw: str) -> list[str]:
    text = raw.strip()
    if not text or text.startswith("@as"):
        return []
    try:
        val = ast.literal_eval(text)
        if isinstance(val, list):
            return [str(x) for x in val]
    except Exception:
        pass
    return []


def _format_gvariant_str_list(items: list[str]) -> str:
    if not items:
        return "[]"
    escaped = [item.replace("\\", "\\\\").replace("'", "\\'") for item in items]
    return "[" + ", ".join(f"'{s}'" for s in escaped) + "]"


def _to_xfce_binding(binding: str) -> str:
    return binding.replace("<Control>", "<Primary>")


def _register_gnome_custom(
    binding_path: str, name: str, command: str, binding: str
) -> Tuple[bool, str]:
    ok, out = _run_gsettings(
        "get",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
    )
    if not ok:
        return False, f"Cannot read GNOME keybindings: {out}"

    paths = _parse_gvariant_str_list(out)
    if binding_path not in paths:
        paths.append(binding_path)
        ok_set, err = _run_gsettings(
            "set",
            "org.gnome.settings-daemon.plugins.media-keys",
            "custom-keybindings",
            _format_gvariant_str_list(paths),
        )
        if not ok_set:
            return False, f"Failed to register custom keybinding path: {err}"

    schema = f"org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{binding_path}"
    for key, value in (("name", name), ("command", command), ("binding", binding)):
        ok_k, err_k = _run_gsettings("set", schema, key, value)
        if not ok_k:
            return False, f"Failed to set {key}: {err_k}"

    return True, f"Bound {binding} → {command} (GNOME)"


def _register_cinnamon_custom(
    slot_id: str, name: str, command: str, binding: str
) -> Tuple[bool, str]:
    ok, out = _run_gsettings("get", "org.cinnamon.desktop.keybindings", "custom-list")
    if not ok:
        return False, f"Cannot read Cinnamon keybindings: {out}"
    slots = _parse_gvariant_str_list(out)
    if slot_id not in slots:
        slots.append(slot_id)
        ok_s, err = _run_gsettings(
            "set",
            "org.cinnamon.desktop.keybindings",
            "custom-list",
            _format_gvariant_str_list(slots),
        )
        if not ok_s:
            return False, f"Cinnamon custom-list error: {err}"
    path = f"/org/cinnamon/desktop/keybindings/custom-keybindings/{slot_id}/"
    schema = f"org.cinnamon.desktop.keybindings.custom-keybinding:{path}"
    _run_gsettings("set", schema, "name", name)
    _run_gsettings("set", schema, "command", command)
    ok_b, err_b = _run_gsettings(
        "set", schema, "binding", _format_gvariant_str_list([binding])
    )
    if not ok_b:
        return False, f"Cinnamon binding error: {err_b}"
    return True, f"Bound {binding} → {command} (Cinnamon)"


def _register_xfce_custom(command: str, binding: str) -> Tuple[bool, str]:
    xf_key = _to_xfce_binding(binding)
    prop = f"/commands/custom/{xf_key}"
    ok, err = _run_cmd(
        ["xfconf-query", "-c", "xfce4-keyboard-shortcuts", "-p", prop, "-n", "-t", "string", "-s", command]
    )
    if not ok:
        return False, f"XFCE shortcut error: {err}"
    return True, f"Bound {xf_key} → {command} (XFCE)"


def _register_mate_custom(slot: int, name: str, command: str, binding: str) -> Tuple[bool, str]:
    key_name = f"run-command-{slot}"
    cmd_key = f"command-{slot}"
    ok1, err1 = _run_gsettings("set", "org.mate.Marco.keybinding-commands", cmd_key, command)
    ok2, err2 = _run_gsettings("set", "org.mate.Marco.global-keybindings", key_name, binding)
    if not (ok1 and ok2):
        return False, f"MATE shortcut error: {err1 or err2}"
    return True, f"Bound {binding} → {command} (MATE)"


def register_gnome_hotkey(binding: str, command: str | None = None) -> Tuple[bool, str]:
    """Bind the popup toggle hotkey across supported Linux desktop environments."""
    trigger_cmd = command or str(Path.home() / ".local" / "bin" / "clipfloat-trigger")
    full_cmd = f"{trigger_cmd} toggle" if " " not in trigger_cmd else trigger_cmd
    de = detect_desktop()

    if de == "cinnamon":
        return _register_cinnamon_custom(CINNAMON_TOGGLE_ID, "ClipFloat Clipboard", full_cmd, binding)
    if de == "xfce":
        return _register_xfce_custom(full_cmd, binding)
    if de == "mate":
        return _register_mate_custom(10, "ClipFloat Clipboard", full_cmd, binding)

    if shutil.which("gsettings"):
        if binding.lower() == "<super>v":
            ok, out = _run_gsettings("get", "org.gnome.shell.keybindings", "toggle-message-tray")
            if ok:
                current = _parse_gvariant_str_list(out)
                updated = [k for k in current if k.lower() != "<super>v"]
                if not updated:
                    updated = ["<Super>m"]
                if updated != current:
                    _run_gsettings(
                        "set",
                        "org.gnome.shell.keybindings",
                        "toggle-message-tray",
                        _format_gvariant_str_list(updated),
                    )
        ok, msg = _register_gnome_custom(
            CUSTOM_BINDING_PATH, "ClipFloat Clipboard", full_cmd, binding
        )
        if ok:
            return ok, msg

    return False, f"Bind '{full_cmd}' to {binding} in your {de.upper()} shortcut settings"


def register_dump_hotkey(binding: str, command: str | None = None) -> Tuple[bool, str]:
    """Bind the global Instant Dump Everything Anywhere hotkey across supported DEs."""
    trigger_cmd = command or str(Path.home() / ".local" / "bin" / "clipfloat-trigger")
    full_cmd = f"{trigger_cmd} quick-dump" if " " not in trigger_cmd else trigger_cmd
    de = detect_desktop()

    if de == "cinnamon":
        return _register_cinnamon_custom(
            CINNAMON_DUMP_ID, "ClipFloat Dump All Anywhere", full_cmd, binding
        )
    if de == "xfce":
        return _register_xfce_custom(full_cmd, binding)
    if de == "mate":
        return _register_mate_custom(11, "ClipFloat Dump All Anywhere", full_cmd, binding)

    if shutil.which("gsettings"):
        ok, msg = _register_gnome_custom(
            DUMP_BINDING_PATH, "ClipFloat Dump All Anywhere", full_cmd, binding
        )
        if ok:
            return ok, msg

    return False, f"Bind '{full_cmd}' to {binding} in your {de.upper()} shortcut settings"


def unregister_gnome_hotkey() -> None:
    if shutil.which("gsettings"):
        ok, out = _run_gsettings(
            "get",
            "org.gnome.settings-daemon.plugins.media-keys",
            "custom-keybindings",
        )
        if ok:
            remove = {CUSTOM_BINDING_PATH, DUMP_BINDING_PATH}
            paths = [p for p in _parse_gvariant_str_list(out) if p not in remove]
            _run_gsettings(
                "set",
                "org.gnome.settings-daemon.plugins.media-keys",
                "custom-keybindings",
                _format_gvariant_str_list(paths),
            )
        ok_c, out_c = _run_gsettings("get", "org.cinnamon.desktop.keybindings", "custom-list")
        if ok_c:
            slots = [
                s
                for s in _parse_gvariant_str_list(out_c)
                if s not in (CINNAMON_TOGGLE_ID, CINNAMON_DUMP_ID)
            ]
            _run_gsettings(
                "set",
                "org.cinnamon.desktop.keybindings",
                "custom-list",
                _format_gvariant_str_list(slots),
            )


def install_autostart_entry(daemon_cmd: str | None = None) -> Path:
    """Create ~/.config/autostart/clipfloat.desktop for automatic launch on login."""
    autostart_dir = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "autostart"
    autostart_dir.mkdir(parents=True, exist_ok=True)
    desktop_file = autostart_dir / "clipfloat.desktop"
    exec_cmd = daemon_cmd or f"{Path.home() / '.local' / 'bin' / 'clipfloat'} --daemon"
    content = (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=ClipFloat\n"
        "Comment=Floating Windows-style clipboard manager\n"
        f"Exec={exec_cmd}\n"
        "Icon=edit-paste\n"
        "Terminal=false\n"
        "Categories=Utility;\n"
        "X-GNOME-Autostart-enabled=true\n"
        "X-GNOME-Autostart-Delay=2\n"
    )
    desktop_file.write_text(content, encoding="utf-8")
    return desktop_file
