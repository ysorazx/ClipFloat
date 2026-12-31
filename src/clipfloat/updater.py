"""Zero-SSH, zero-git GitHub HTTPS self-updater for ClipFloat (100% user-space)."""

from __future__ import annotations

import compileall
import io
import json
import os
import re
import shutil
import subprocess
import tarfile
import tempfile
import time
import urllib.request
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path
from typing import Optional, Tuple

from . import __repo__, __version__
from .config import get_data_dir

GITHUB_COMMIT_API = f"https://api.github.com/repos/{__repo__}/commits/main"
GITHUB_COMMITS_ATOM = f"https://github.com/{__repo__}/commits/main.atom"
GITHUB_TARBALL_URL = f"https://github.com/{__repo__}/archive/refs/heads/main.tar.gz"
USER_AGENT = f"ClipFloat/{__version__} (Linux User-Space Updater)"


@dataclass
class UpdateCheckResult:
    ok: bool
    update_available: bool
    local_version: str
    local_commit: str
    remote_commit: str
    remote_message: str
    remote_date: str
    error: str = ""
    is_dev_install: bool = False


def get_app_dir() -> Path:
    return get_data_dir() / "app"


def get_version_file() -> Path:
    return get_app_dir() / ".version.json"


def is_dev_install() -> bool:
    """Return True if running from a source repo outside ~/.local/share/clipfloat/app."""
    pkg_dir = Path(__file__).resolve().parent
    app_dir = get_app_dir().resolve()
    try:
        pkg_dir.relative_to(app_dir)
        return False
    except ValueError:
        return True


def read_local_version_info() -> Tuple[str, str]:
    """Return (version, commit_sha) for the installed ClipFloat build."""
    vfile = get_version_file()
    if vfile.is_file():
        try:
            data = json.loads(vfile.read_text(encoding="utf-8"))
            return str(data.get("version") or __version__), str(data.get("commit") or "")
        except Exception:
            pass

    # If running in a git checkout, read HEAD commit gracefully (optional, non-fatal)
    repo_root = Path(__file__).resolve().parent.parent.parent
    if (repo_root / ".git").exists() and shutil.which("git"):
        try:
            res = subprocess.run(
                ["git", "-C", str(repo_root), "rev-parse", "HEAD"],
                capture_output=True,
                text=True,
                timeout=3,
                check=False,
            )
            if res.returncode == 0 and res.stdout.strip():
                return __version__, res.stdout.strip()
        except Exception:
            pass

    return __version__, ""


def write_local_version_info(version: str, commit: str) -> None:
    vfile = get_version_file()
    vfile.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "version": version,
        "commit": commit,
        "updated_at": time.time(),
    }
    tmp = vfile.with_suffix(".tmp")
    tmp.write_text(json.dumps(payload, indent=2), encoding="utf-8")
    tmp.replace(vfile)


def last_update_applied_age_seconds() -> float:
    """Seconds since the last HTTPS update was installed (inf if unknown)."""
    vfile = get_version_file()
    if not vfile.is_file():
        return float("inf")
    try:
        data = json.loads(vfile.read_text(encoding="utf-8"))
        ts = float(data.get("updated_at") or 0.0)
        if ts > 0.0:
            return max(0.0, time.time() - ts)
    except Exception:
        pass
    return float("inf")


def _https_get(
    url: str,
    timeout: float = 12.0,
    accept: str = "application/vnd.github+json",
    max_bytes: int = 25 * 1024 * 1024,
) -> bytes:
    req = urllib.request.Request(
        url,
        headers={
            "User-Agent": USER_AGENT,
            "Accept": accept,
        },
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        if resp.status != 200:
            raise RuntimeError(f"HTTP {resp.status}")
        cl = resp.headers.get("Content-Length")
        if cl and cl.isdigit() and int(cl) > max_bytes:
            raise RuntimeError("Download exceeds size limit")
        chunks = []
        total = 0
        while True:
            buf = resp.read(65536)
            if not buf:
                break
            total += len(buf)
            if total > max_bytes:
                raise RuntimeError("Download exceeds size limit")
            chunks.append(buf)
        return b"".join(chunks)


def _parse_commits_atom(atom_bytes: bytes) -> Tuple[str, str, str]:
    """Parse GitHub's public commits/main.atom feed (immune to api.github.com 60/hr IP rate limit)."""
    root = ET.fromstring(atom_bytes)
    ns = {"a": "http://www.w3.org/2005/Atom"}
    entry = root.find("a:entry", ns)
    if entry is None:
        entry = root.find("entry")
    if entry is None:
        return "", "", ""

    id_txt = (entry.findtext("a:id", "", ns) or entry.findtext("id", "")).strip()
    m = re.search(r"([0-9a-fA-F]{40})", id_txt)
    if not m:
        link = entry.find("a:link", ns)
        href = link.attrib.get("href", "") if link is not None else ""
        m = re.search(r"/commit/([0-9a-fA-F]{40})", href)
    sha = m.group(1) if m else ""
    title = (entry.findtext("a:title", "", ns) or entry.findtext("title", "")).strip()
    first_line = title.splitlines()[0] if title else "Latest release"
    updated = (entry.findtext("a:updated", "", ns) or entry.findtext("updated", "")).strip()[:10]
    return sha, first_line[:72], updated


def check_for_updates(timeout: float = 8.0) -> UpdateCheckResult:
    """Query GitHub for the latest commit on main (API + zero-rate-limit Atom feed fallback)."""
    local_ver, local_sha = read_local_version_info()
    dev = is_dev_install()
    remote_sha = ""
    first_line = "Latest release"
    date_str = ""
    last_err = ""

    # 1. Primary: GitHub public REST API
    try:
        raw = _https_get(GITHUB_COMMIT_API, timeout=timeout)
        data = json.loads(raw.decode("utf-8"))
        remote_sha = str(data.get("sha") or "")
        commit_obj = data.get("commit") or {}
        raw_msg = str(commit_obj.get("message") or "").strip()
        first_line = raw_msg.splitlines()[0] if raw_msg else "Latest release"
        date_str = str((commit_obj.get("committer") or {}).get("date") or "")[:10]
    except Exception as exc:
        last_err = str(exc)

    # 2. Fallback: GitHub public Atom feed (NO 60 req/hr shared-IP REST rate limit!)
    if not remote_sha:
        try:
            atom_raw = _https_get(
                GITHUB_COMMITS_ATOM,
                timeout=timeout,
                accept="application/atom+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            remote_sha, first_line, date_str = _parse_commits_atom(atom_raw)
        except Exception as exc2:
            if not last_err:
                last_err = str(exc2)

    if not remote_sha:
        return UpdateCheckResult(
            ok=False,
            update_available=False,
            local_version=local_ver,
            local_commit=local_sha,
            remote_commit="",
            remote_message="",
            remote_date="",
            error=last_err or "Invalid response from GitHub",
            is_dev_install=dev,
        )

    up_to_date = bool(local_sha) and (
        remote_sha.startswith(local_sha) or local_sha.startswith(remote_sha)
    )
    return UpdateCheckResult(
        ok=True,
        update_available=not up_to_date,
        local_version=local_ver,
        local_commit=local_sha,
        remote_commit=remote_sha,
        remote_message=first_line[:72],
        remote_date=date_str,
        is_dev_install=dev,
    )


def safe_extract_tarball(
    tar_bytes: bytes,
    dest_dir: Path,
    max_files: int = 600,
    max_total_bytes: int = 60 * 1024 * 1024,
) -> Path:
    """Safely extract a GitHub source tarball, rejecting traversal entries and tar bombs.

    Returns the extracted repository root folder path.
    """
    dest_resolved = dest_dir.resolve()
    with tarfile.open(fileobj=io.BytesIO(tar_bytes), mode="r:gz") as tf:
        members = tf.getmembers()
        if len(members) > max_files:
            raise RuntimeError(f"Archive contains too many entries ({len(members)})")
        safe_members = []
        total_size = 0
        for member in members:
            # Skip symlinks/hardlinks/devices for defense-in-depth
            if member.issym() or member.islnk() or member.isdev():
                continue
            target = (dest_resolved / member.name).resolve()
            try:
                target.relative_to(dest_resolved)
            except ValueError as exc:
                raise RuntimeError(f"Unsafe archive entry rejected: {member.name}") from exc
            total_size += max(0, int(member.size))
            if total_size > max_total_bytes:
                raise RuntimeError("Archive exceeds safe uncompressed size limit")
            safe_members.append(member)
        tf.extractall(dest_resolved, members=safe_members)

    subdirs = [p for p in dest_resolved.iterdir() if p.is_dir()]
    if len(subdirs) != 1:
        raise RuntimeError("Unexpected archive structure")
    return subdirs[0]


def _extract_version_from_init(init_file: Path) -> str:
    try:
        for line in init_file.read_text(encoding="utf-8").splitlines():
            if line.strip().startswith("__version__"):
                parts = line.split("=", 1)
                if len(parts) == 2:
                    return parts[1].strip().strip("\"'")
    except OSError:
        pass
    return __version__


def apply_https_update(
    remote_commit: str = "",
    tarball_bytes: Optional[bytes] = None,
    target_app_dir: Optional[Path] = None,
    target_bin_dir: Optional[Path] = None,
) -> Tuple[bool, str]:
    """Download and atomically install the latest ClipFloat from GitHub HTTPS tarball.

    Preserves history.db, blobs/, config.json, and caches. Requires zero SSH and zero sudo.
    """
    app_dir = target_app_dir or get_app_dir()
    bin_dir = target_bin_dir or (Path.home() / ".local" / "bin")

    try:
        if not remote_commit and tarball_bytes is None:
            chk = check_for_updates(timeout=10.0)
            if chk.ok:
                remote_commit = chk.remote_commit

        raw_tar = tarball_bytes if tarball_bytes is not None else _https_get(GITHUB_TARBALL_URL, timeout=30.0)

        with tempfile.TemporaryDirectory(prefix="clipfloat-upd-") as tmp:
            repo_dir = safe_extract_tarball(raw_tar, Path(tmp))
            new_pkg = repo_dir / "src" / "clipfloat"
            if not (new_pkg / "__init__.py").is_file() or not (new_pkg / "daemon.py").is_file():
                return False, "Downloaded package is missing required source files"

            # Verify every .py file compiles cleanly before touching live install
            if not compileall.compile_dir(str(new_pkg), quiet=1, force=True):
                return False, "Syntax validation failed on downloaded package"

            new_version = _extract_version_from_init(new_pkg / "__init__.py")

            # Clean __pycache__ before install
            for pc in new_pkg.rglob("__pycache__"):
                if pc.is_dir():
                    shutil.rmtree(pc, ignore_errors=True)

            # Atomic swap with backup rollback
            app_dir.mkdir(parents=True, exist_ok=True)
            live_pkg = app_dir / "clipfloat"
            staging_pkg = app_dir / "clipfloat.new"
            backup_pkg = app_dir / "clipfloat.bak"

            shutil.rmtree(staging_pkg, ignore_errors=True)
            shutil.rmtree(backup_pkg, ignore_errors=True)
            shutil.copytree(new_pkg, staging_pkg)

            try:
                if live_pkg.exists():
                    live_pkg.rename(backup_pkg)
                staging_pkg.rename(live_pkg)
                shutil.rmtree(backup_pkg, ignore_errors=True)
            except Exception as swap_err:
                if not live_pkg.exists() and backup_pkg.exists():
                    backup_pkg.rename(live_pkg)
                shutil.rmtree(staging_pkg, ignore_errors=True)
                return False, f"Install swap failed: {swap_err}"

            # Ensure ~/.local/bin/clipfloat points to the standalone app_dir and preserves venv Python
            bin_dir.mkdir(parents=True, exist_ok=True)
            launcher = bin_dir / "clipfloat"
            if launcher.exists() or target_bin_dir is not None:
                venv_py = get_data_dir() / "venv" / "bin" / "python3"
                if venv_py.is_file() and os.access(venv_py, os.X_OK):
                    py_bin = str(venv_py)
                elif os.sys.executable and os.path.isfile(os.sys.executable):
                    py_bin = os.sys.executable
                else:
                    py_bin = shutil.which("/usr/bin/python3") or "python3"
                launcher.write_text(
                    "#!/usr/bin/env bash\n"
                    f'export PYTHONPATH="{app_dir}${{PYTHONPATH:+:$PYTHONPATH}}"\n'
                    f'exec "{py_bin}" -m clipfloat.main "$@"\n',
                    encoding="utf-8",
                )
                os.chmod(launcher, 0o755)

            # Recompile instant C socket trigger if a C compiler is present
            trigger_c = repo_dir / "src" / "trigger" / "clipfloat_trigger.c"
            cc = shutil.which("gcc") or shutil.which("clang") or shutil.which("cc")
            if trigger_c.is_file() and cc:
                trigger_out = bin_dir / "clipfloat-trigger"
                trigger_tmp = bin_dir / "clipfloat-trigger.new"
                res = subprocess.run(
                    [cc, "-O2", "-Wall", "-Wextra", str(trigger_c), "-o", str(trigger_tmp)],
                    capture_output=True,
                    text=True,
                    timeout=15,
                    check=False,
                )
                if res.returncode == 0 and trigger_tmp.is_file():
                    os.chmod(trigger_tmp, 0o755)
                    trigger_tmp.replace(trigger_out)
                else:
                    trigger_tmp.unlink(missing_ok=True)

            # Record new version metadata
            vfile = app_dir / ".version.json"
            vfile.write_text(
                json.dumps(
                    {"version": new_version, "commit": remote_commit, "updated_at": time.time()},
                    indent=2,
                ),
                encoding="utf-8",
            )

        short = remote_commit[:7] if remote_commit else "latest"
        return True, f"Updated to v{new_version} ({short})"
    except Exception as exc:
        return False, f"Update failed: {exc}"
