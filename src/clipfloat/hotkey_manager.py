"""GNOME custom keybinding & XDG autostart registration (100% user-space, no sudo)."""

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


def _run_gsettings(*args: str) -> Tuple[bool, str]:
    if not shutil.which("gsettings"):
        return False, "gsettings not found"
    try:
        res = subprocess.run(
            ["gsettings", *args],
            capture_output=True,
            text=True,
            timeout=5,
            check=False,
        )
        return res.returncode == 0, (res.stdout or res.stderr).strip()
    except Exception as exc:
        return False, str(exc)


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


def _register_custom_shortcut(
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

    return True, f"Bound {binding} → {command}"


def register_gnome_hotkey(binding: str, command: str | None = None) -> Tuple[bool, str]:
    """Bind the popup toggle hotkey in GNOME custom keybindings."""
    trigger_cmd = command or str(Path.home() / ".local" / "bin" / "clipfloat-trigger")
    full_cmd = f"{trigger_cmd} toggle" if " " not in trigger_cmd else trigger_cmd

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

    return _register_custom_shortcut(
        CUSTOM_BINDING_PATH, "ClipFloat Clipboard", full_cmd, binding
    )


def register_dump_hotkey(binding: str, command: str | None = None) -> Tuple[bool, str]:
    """Bind the global Instant Dump Everything Anywhere hotkey in GNOME."""
    trigger_cmd = command or str(Path.home() / ".local" / "bin" / "clipfloat-trigger")
    full_cmd = f"{trigger_cmd} quick-dump" if " " not in trigger_cmd else trigger_cmd
    return _register_custom_shortcut(
        DUMP_BINDING_PATH, "ClipFloat Dump All Anywhere", full_cmd, binding
    )


def unregister_gnome_hotkey() -> None:
    ok, out = _run_gsettings(
        "get",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
    )
    if not ok:
        return
    remove = {CUSTOM_BINDING_PATH, DUMP_BINDING_PATH}
    paths = [p for p in _parse_gvariant_str_list(out) if p not in remove]
    _run_gsettings(
        "set",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
        _format_gvariant_str_list(paths),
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
