"""CLI entrypoint for ClipFloat."""

from __future__ import annotations

import argparse
import subprocess
import sys
import time
from pathlib import Path

from . import __version__
from .config import ClipFloatConfig, get_data_dir
from .daemon import run_daemon, send_ipc_command
from .hotkey_manager import (
    install_autostart_entry,
    register_dump_hotkey,
    register_gnome_hotkey,
)
from .updater import apply_https_update, check_for_updates


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="clipfloat",
        description="ClipFloat — Floating Windows 11-style clipboard & expression panel for Linux X11.",
    )
    parser.add_argument("--version", action="version", version=f"ClipFloat {__version__}")

    parser.add_argument("--daemon", action="store_true", help="Run background clipboard daemon")
    parser.add_argument("--start", action="store_true", help="Start background daemon detached")
    parser.add_argument("--toggle", action="store_true", help="Toggle popup at mouse cursor")
    parser.add_argument("--show", action="store_true", help="Show popup at mouse cursor")
    parser.add_argument("--dump", action="store_true", help="Open Dump Everything drawer")
    parser.add_argument(
        "--quick-dump",
        action="store_true",
        help="Instantly dump & paste everything (or pop next item if Paste Queue is active)",
    )
    parser.add_argument(
        "--paste-next",
        action="store_true",
        help="Pop and paste the next item from the sequential Paste Queue",
    )
    parser.add_argument("--status", action="store_true", help="Show daemon status")
    parser.add_argument("--stop", action="store_true", help="Stop running daemon")
    parser.add_argument("--restart", action="store_true", help="Restart running daemon cleanly")
    parser.add_argument(
        "--check-update",
        action="store_true",
        help="Check GitHub (HTTPS, no SSH) for a newer ClipFloat version",
    )
    parser.add_argument(
        "--update",
        action="store_true",
        help="Download and install the latest ClipFloat over HTTPS and restart daemon",
    )
    parser.add_argument(
        "--setup-hotkey",
        metavar="BINDING",
        nargs="?",
        const="__from_config__",
        help="Register GNOME toggle hotkey (default: config hotkey, e.g. '<Super>v')",
    )
    parser.add_argument(
        "--setup-dump-hotkey",
        metavar="BINDING",
        nargs="?",
        const="__from_config__",
        help="Register GNOME global quick-dump hotkey (default: '<Super><Alt>v')",
    )
    parser.add_argument(
        "--setup-autostart",
        action="store_true",
        help="Write ~/.config/autostart/clipfloat.desktop",
    )
    parser.add_argument(
        "--show-dump",
        action="store_true",
        help="Used with --daemon to open Dump drawer immediately on launch",
    )

    args = parser.parse_args(argv)

    if args.setup_hotkey is not None:
        cfg = ClipFloatConfig.load()
        binding = cfg.hotkey if args.setup_hotkey == "__from_config__" else args.setup_hotkey
        cfg.hotkey = binding
        cfg.save()
        ok, msg = register_gnome_hotkey(binding)
        print(msg)
        return 0 if ok else 1

    if args.setup_dump_hotkey is not None:
        cfg = ClipFloatConfig.load()
        binding = (
            cfg.dump_hotkey
            if args.setup_dump_hotkey == "__from_config__"
            else args.setup_dump_hotkey
        )
        cfg.dump_hotkey = binding
        cfg.save()
        ok, msg = register_dump_hotkey(binding)
        print(msg)
        return 0 if ok else 1

    if args.setup_autostart:
        path = install_autostart_entry()
        print(f"Installed autostart entry: {path}")
        return 0

    if args.status:
        resp = send_ipc_command("status")
        if resp:
            print(resp)
            return 0
        print("stopped")
        return 1

    if args.check_update:
        res = check_for_updates()
        if not res.ok:
            print(f"Update check failed: {res.error}")
            return 1
        local_s = res.local_commit[:7] if res.local_commit else "unknown"
        remote_s = res.remote_commit[:7]
        if res.update_available:
            print(f"Update available! Local: v{res.local_version} ({local_s}) -> Remote: {remote_s} ({res.remote_message})")
        else:
            print(f"Up to date: v{res.local_version} ({remote_s})")
        return 0

    if args.update:
        print("Downloading & verifying latest ClipFloat over HTTPS...")
        ok, msg = apply_https_update()
        print(msg)
        if not ok:
            return 1
        send_ipc_command("stop", timeout=0.5)
        time.sleep(0.3)
        args.start = True

    if args.restart:
        send_ipc_command("stop", timeout=0.5)
        for _ in range(25):
            if send_ipc_command("status", timeout=0.15) is None:
                break
            time.sleep(0.1)
        args.start = True

    if args.stop:
        resp = send_ipc_command("stop")
        print(resp or "not running")
        return 0

    if args.start:
        existing = send_ipc_command("status", timeout=0.3)
        if existing and existing.startswith("running"):
            print(existing)
            return 0
        log_path = get_data_dir() / "daemon.log"
        # Rotate daemon.log if larger than 512 KB so home quota never bloats
        try:
            if log_path.is_file() and log_path.stat().st_size > 512 * 1024:
                old_log = log_path.with_suffix(".log.old")
                log_path.replace(old_log)
        except OSError:
            pass
        launcher = Path.home() / ".local" / "bin" / "clipfloat"
        cmd = (
            [str(launcher), "--daemon"]
            if launcher.exists()
            else [sys.executable, "-m", "clipfloat.main", "--daemon"]
        )
        with open(log_path, "ab") as log_f:
            subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=log_f,
                stderr=log_f,
                start_new_session=True,
                close_fds=True,
            )
        for _ in range(30):
            time.sleep(0.1)
            st = send_ipc_command("status", timeout=0.25)
            if st and st.startswith("running"):
                print(st)
                return 0
        print("failed to start daemon (check daemon.log)")
        return 1

    if args.paste_next:
        resp = send_ipc_command("paste-next")
        if resp is not None:
            return 0
        print("daemon not running")
        return 1

    if args.quick_dump and not args.daemon:
        if send_ipc_command("quick-dump") is not None:
            return 0
        return run_daemon(quick_dump_on_start=True)

    if args.toggle:
        if send_ipc_command("toggle") is not None:
            return 0
        return run_daemon(show_on_start=True)

    if args.dump:
        if send_ipc_command("dump") is not None:
            return 0
        return run_daemon(show_dump=True)

    if args.show and not args.daemon:
        if send_ipc_command("show") is not None:
            return 0
        return run_daemon(show_on_start=True)

    if args.daemon:
        return run_daemon(
            show_on_start=args.show,
            show_dump=args.show_dump,
            quick_dump_on_start=args.quick_dump,
        )

    if send_ipc_command("toggle") is not None:
        return 0
    return run_daemon(show_on_start=True)


if __name__ == "__main__":
    sys.exit(main())
