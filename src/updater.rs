//! Zero-SSH GitHub HTTPS self-updater for ClipFloat (supports prebuilt release binary + source cargo build).

use flate2::read::GzDecoder;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tar::Archive;

use crate::config::{get_data_dir, get_install_bin_dir, home_dir};
use crate::self_install::ensure_local_bin_symlinks;
use crate::x11_bridge::which;
use crate::{BUILD_GIT_SHA, REPO, VERSION};

const MAX_DOWNLOAD_BYTES: usize = 40 * 1024 * 1024;
const MAX_TAR_FILES: usize = 600;
const MAX_TAR_UNCOMPRESSED_BYTES: u64 = 60 * 1024 * 1024;

static SHA40_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"([0-9a-fA-F]{40})").unwrap());
static ATOM_ENTRY_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<entry\b[^>]*>(.*?)</entry>").unwrap());
static ATOM_TAG_ID_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<id[^>]*>(.*?)</id>").unwrap());
static ATOM_TAG_TITLE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?s)<title[^>]*>(.*?)</title>").unwrap());
static ATOM_TAG_UPDATED_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?s)<updated[^>]*>(.*?)</updated>").unwrap());
static ATOM_LINK_HREF_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"<link[^>]*href="([^"]*commit/[0-9a-fA-F]{40})""#).unwrap());

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub ok: bool,
    pub update_available: bool,
    pub local_version: String,
    pub local_commit: String,
    pub remote_commit: String,
    pub remote_message: String,
    pub remote_date: String,
    pub error: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct VersionMeta {
    version: String,
    commit: String,
    updated_at: f64,
}

pub fn get_app_dir() -> PathBuf {
    get_data_dir().join("app")
}

pub fn get_version_file() -> PathBuf {
    let primary = get_data_dir().join(".version.json");
    if primary.is_file() {
        return primary;
    }
    let legacy = get_app_dir().join(".version.json");
    if legacy.is_file() {
        return legacy;
    }
    primary
}

pub fn read_local_version_info() -> (String, String) {
    let vfile = get_version_file();
    if let Ok(raw) = fs::read_to_string(&vfile) {
        if let Ok(meta) = serde_json::from_str::<VersionMeta>(&raw) {
            let v = if meta.version.is_empty() {
                VERSION.to_string()
            } else {
                meta.version
            };
            let sha = if meta.commit.is_empty() {
                BUILD_GIT_SHA.to_string()
            } else {
                meta.commit
            };
            return (v, sha);
        }
    }
    (VERSION.to_string(), BUILD_GIT_SHA.to_string())
}

pub fn write_local_version_info(version: &str, commit: &str, target_dir: Option<&Path>) {
    let dir = target_dir.map(PathBuf::from).unwrap_or_else(get_data_dir);
    let _ = fs::create_dir_all(&dir);
    let vfile = dir.join(".version.json");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let meta = VersionMeta {
        version: version.to_string(),
        commit: commit.to_string(),
        updated_at: now,
    };
    if let Ok(json) = serde_json::to_string_pretty(&meta) {
        let tmp = dir.join(format!(".version.{}.tmp", std::process::id()));
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &vfile);
        }
    }
}

pub fn last_update_applied_age_seconds() -> f64 {
    let vfile = get_version_file();
    let Ok(raw) = fs::read_to_string(&vfile) else {
        return f64::INFINITY;
    };
    let Ok(meta) = serde_json::from_str::<VersionMeta>(&raw) else {
        return f64::INFINITY;
    };
    if meta.updated_at <= 0.0 {
        return f64::INFINITY;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    (now - meta.updated_at).max(0.0)
}

fn https_get(url: &str, timeout_secs: u64, accept: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let agent = crate::media_loader::https_agent(timeout_secs);
    let resp = agent
        .get(url)
        .set("User-Agent", &format!("ClipFloat/{VERSION} (Linux Rust Updater)"))
        .set("Accept", accept)
        .call()
        .map_err(|e| e.to_string())?;
    if resp.status() != 200 {
        return Err(format!("HTTP {}", resp.status()));
    }
    if let Some(cl) = resp.header("Content-Length").and_then(|s| s.parse::<usize>().ok()) {
        if cl > max_bytes {
            return Err("Download exceeds size limit".to_string());
        }
    }
    let mut buf = Vec::new();
    resp.into_reader()
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > max_bytes {
        return Err("Download exceeds size limit".to_string());
    }
    Ok(buf)
}

pub fn parse_commits_atom(atom_bytes: &[u8]) -> (String, String, String) {
    let text = String::from_utf8_lossy(atom_bytes);
    let Some(entry_caps) = ATOM_ENTRY_RE.captures(&text) else {
        return (String::new(), String::new(), String::new());
    };
    let entry = &entry_caps[1];
    let mut sha = ATOM_TAG_ID_RE
        .captures(entry)
        .and_then(|c| c.get(1))
        .and_then(|m| SHA40_RE.captures(m.as_str()).map(|s| s[1].to_string()))
        .unwrap_or_default();
    if sha.is_empty() {
        sha = ATOM_LINK_HREF_RE
            .captures(entry)
            .and_then(|c| c.get(1))
            .and_then(|m| SHA40_RE.captures(m.as_str()).map(|s| s[1].to_string()))
            .unwrap_or_default();
    }
    let raw_title = ATOM_TAG_TITLE_RE
        .captures(entry)
        .map(|c| c[1].trim().to_string())
        .unwrap_or_else(|| "Latest release".to_string());
    let first_line: String = raw_title
        .lines()
        .next()
        .unwrap_or("Latest release")
        .trim()
        .replace("&amp;", "&")
        .chars()
        .take(72)
        .collect();
    let updated: String = ATOM_TAG_UPDATED_RE
        .captures(entry)
        .map(|c| c[1].trim().chars().take(10).collect())
        .unwrap_or_default();
    (sha, first_line, updated)
}

pub fn check_for_updates(timeout_secs: u64) -> UpdateCheckResult {
    let (local_ver, local_sha) = read_local_version_info();
    let mut remote_sha = String::new();
    let mut first_line = "Latest release".to_string();
    let mut date_str = String::new();
    let mut last_err = String::new();

    let api_url = format!("https://api.github.com/repos/{REPO}/commits/main");
    match https_get(&api_url, timeout_secs, "application/vnd.github+json", 2 * 1024 * 1024) {
        Ok(raw) => {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) {
                remote_sha = v["sha"].as_str().unwrap_or("").to_string();
                let raw_msg = v["commit"]["message"].as_str().unwrap_or("").trim();
                first_line = raw_msg
                    .lines()
                    .next()
                    .unwrap_or("Latest release")
                    .chars()
                    .take(72)
                    .collect();
                date_str = v["commit"]["committer"]["date"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(10)
                    .collect();
            }
        }
        Err(e) => last_err = e,
    }

    if remote_sha.is_empty() {
        let atom_url = format!("https://github.com/{REPO}/commits/main.atom");
        match https_get(
            &atom_url,
            timeout_secs,
            "application/atom+xml,application/xml;q=0.9,*/*;q=0.8",
            2 * 1024 * 1024,
        ) {
            Ok(raw) => {
                let (s, m, d) = parse_commits_atom(&raw);
                remote_sha = s;
                if !m.is_empty() {
                    first_line = m;
                }
                date_str = d;
            }
            Err(e) => {
                if last_err.is_empty() {
                    last_err = e;
                }
            }
        }
    }

    if remote_sha.is_empty() {
        return UpdateCheckResult {
            ok: false,
            update_available: false,
            local_version: local_ver,
            local_commit: local_sha,
            remote_commit: String::new(),
            remote_message: String::new(),
            remote_date: String::new(),
            error: if last_err.is_empty() {
                "Invalid response from GitHub".to_string()
            } else {
                last_err
            },
        };
    }

    let up_to_date = !local_sha.is_empty()
        && (remote_sha.starts_with(&local_sha) || local_sha.starts_with(&remote_sha));
    UpdateCheckResult {
        ok: true,
        update_available: !up_to_date,
        local_version: local_ver,
        local_commit: local_sha,
        remote_commit: remote_sha,
        remote_message: first_line,
        remote_date: date_str,
        error: String::new(),
    }
}

pub fn safe_extract_tarball(
    tar_bytes: &[u8],
    dest_dir: &Path,
    max_files: usize,
    max_total_bytes: u64,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let dest_resolved = fs::canonicalize(dest_dir).map_err(|e| e.to_string())?;

    let gz = GzDecoder::new(Cursor::new(tar_bytes));
    let mut archive = Archive::new(gz);
    let entries = archive.entries().map_err(|e| e.to_string())?;

    let mut file_count = 0usize;
    let mut total_size = 0u64;

    for entry_res in entries {
        file_count += 1;
        if file_count > max_files {
            return Err(format!("Archive contains too many entries (>{max_files})"));
        }
        let mut entry = entry_res.map_err(|e| e.to_string())?;
        let etype = entry.header().entry_type();
        if etype.is_symlink() || etype.is_hard_link() || etype.is_character_special() || etype.is_block_special() || etype.is_fifo() {
            continue;
        }
        let rel_path = entry.path().map_err(|e| e.to_string())?.into_owned();
        // Reject absolute paths or any '..' traversal component
        for comp in rel_path.components() {
            if matches!(comp, Component::RootDir | Component::Prefix(_) | Component::ParentDir) {
                return Err(format!(
                    "Unsafe archive entry rejected: {}",
                    rel_path.display()
                ));
            }
        }
        let sz = entry.header().size().map_err(|e| e.to_string())?;
        total_size = total_size.saturating_add(sz);
        if total_size > max_total_bytes {
            return Err("Archive exceeds safe uncompressed size limit".to_string());
        }

        let target = dest_resolved.join(&rel_path);
        if etype.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else if etype.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out_bytes = Vec::with_capacity(sz.min(4 * 1024 * 1024) as usize);
            entry
                .read_to_end(&mut out_bytes)
                .map_err(|e| e.to_string())?;
            fs::write(&target, &out_bytes).map_err(|e| e.to_string())?;
        }
    }

    let subdirs: Vec<PathBuf> = fs::read_dir(&dest_resolved)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    if subdirs.len() != 1 {
        return Err("Unexpected archive structure".to_string());
    }
    Ok(subdirs.into_iter().next().unwrap())
}

fn extract_cargo_version(cargo_toml: &Path) -> String {
    if let Ok(txt) = fs::read_to_string(cargo_toml) {
        for line in txt.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("version") {
                if let Some((_, val)) = rest.split_once('=') {
                    let clean = val.trim().trim_matches('"').trim_matches('\'');
                    if !clean.is_empty() {
                        return clean.to_string();
                    }
                }
            }
        }
    }
    VERSION.to_string()
}

/// Verify a downloaded standalone Linux ELF binary against its companion `.sha256` file.
pub fn verify_prebuilt_binary_bytes(
    bin_bytes: &[u8],
    expected_sha256_line: &str,
) -> Result<(), String> {
    if bin_bytes.len() < 1024 || &bin_bytes[..4] != b"\x7fELF" {
        return Err("Downloaded prebuilt asset is not a valid Linux ELF binary".to_string());
    }
    let expected = expected_sha256_line
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid SHA-256 checksum file format".to_string());
    }
    let actual: String = Sha256::digest(bin_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != expected {
        return Err(format!(
            "SHA-256 mismatch (expected {}..., got {}...)",
            &expected[..12],
            &actual[..12]
        ));
    }
    Ok(())
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn try_apply_prebuilt_release_update(
    remote_commit: &str,
    bin_dir: &Path,
    target_app_dir: Option<&Path>,
    refresh_symlinks: bool,
) -> Option<(bool, String)> {
    let base = format!("https://github.com/{REPO}/releases/download/latest");
    let meta_bytes = https_get(&format!("{base}/release-meta.json"), 8, "application/json", 64 * 1024).ok()?;
    let meta_json: serde_json::Value = serde_json::from_slice(&meta_bytes).ok()?;
    let rel_ver = meta_json["version"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(VERSION)
        .to_string();
    let rel_commit = meta_json["commit"].as_str().unwrap_or("").trim().to_string();

    // If a specific newer commit was requested and the rolling release hasn't finished building it yet,
    // return None so the caller can fall back to source build (or wait cleanly).
    if !remote_commit.is_empty() && !rel_commit.is_empty() {
        let matches = rel_commit.starts_with(remote_commit) || remote_commit.starts_with(&rel_commit);
        if !matches {
            return None;
        }
    }

    let sha_bytes = https_get(
        &format!("{base}/ClipFloat-linux-x86_64.sha256"),
        10,
        "text/plain,*/*",
        4096,
    )
    .ok()?;
    let sha_text = String::from_utf8_lossy(&sha_bytes);

    let bin_bytes = match https_get(
        &format!("{base}/ClipFloat-linux-x86_64"),
        45,
        "application/octet-stream,*/*",
        MAX_DOWNLOAD_BYTES,
    ) {
        Ok(b) => b,
        Err(_) => return None,
    };

    if let Err(e) = verify_prebuilt_binary_bytes(&bin_bytes, &sha_text) {
        return Some((false, format!("Prebuilt binary verification failed: {e}")));
    }

    let stage = PathBuf::from(format!("/tmp/clipfloat-prebuilt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage);
    if fs::create_dir_all(&stage).is_err() {
        return None;
    }
    let staged_main = stage.join("clipfloat");
    let staged_trig = stage.join("clipfloat-trigger");
    if fs::write(&staged_main, &bin_bytes).is_err()
        || fs::set_permissions(&staged_main, fs::Permissions::from_mode(0o755)).is_err()
    {
        let _ = fs::remove_dir_all(&stage);
        return None;
    }

    // Extract matching native `clipfloat-trigger` embedded inside the single-file binary
    let _ = Command::new(&staged_main)
        .args(["--extract-trigger"])
        .arg(&staged_trig)
        .output();

    if let Err(e) = fs::create_dir_all(bin_dir) {
        let _ = fs::remove_dir_all(&stage);
        return Some((false, format!("Cannot create bin dir: {e}")));
    }

    let install_atomic = |src: &Path, dst_name: &str| -> Result<(), String> {
        let dst = bin_dir.join(dst_name);
        let staging = bin_dir.join(format!(".{dst_name}.{}.new", std::process::id()));
        fs::copy(src, &staging).map_err(|e| e.to_string())?;
        fs::set_permissions(&staging, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        fs::rename(&staging, &dst).map_err(|e| e.to_string())?;
        Ok(())
    };

    if let Err(e) = install_atomic(&staged_main, "clipfloat") {
        let _ = fs::remove_dir_all(&stage);
        return Some((false, format!("Install swap failed: {e}")));
    }
    if staged_trig.is_file() {
        let _ = install_atomic(&staged_trig, "clipfloat-trigger");
    }
    if refresh_symlinks {
        let _ = ensure_local_bin_symlinks(bin_dir, &home_dir().join(".local").join("bin"));
    }

    let final_sha = if !rel_commit.is_empty() {
        rel_commit
    } else {
        remote_commit.to_string()
    };
    write_local_version_info(&rel_ver, &final_sha, target_app_dir);
    if target_app_dir.is_none() {
        let legacy_vf = get_app_dir().join(".version.json");
        if legacy_vf.is_file() {
            let _ = fs::remove_file(&legacy_vf);
        }
    }
    let _ = fs::remove_dir_all(&stage);

    let short = if final_sha.len() >= 7 {
        &final_sha[..7]
    } else if !final_sha.is_empty() {
        &final_sha
    } else {
        "latest"
    };
    Some((true, format!("Updated to v{rel_ver} ({short})")))
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn try_apply_prebuilt_release_update(
    _remote_commit: &str,
    _bin_dir: &Path,
    _target_app_dir: Option<&Path>,
    _refresh_symlinks: bool,
) -> Option<(bool, String)> {
    None
}

pub fn apply_https_update(
    remote_commit: &str,
    tarball_bytes: Option<&[u8]>,
    target_app_dir: Option<&Path>,
    target_bin_dir: Option<&Path>,
) -> (bool, String) {
    let refresh_symlinks = target_bin_dir.is_none();
    let bin_dir = target_bin_dir
        .map(PathBuf::from)
        .unwrap_or_else(get_install_bin_dir);

    let mut commit_sha = remote_commit.to_string();
    if commit_sha.is_empty() && tarball_bytes.is_none() {
        let chk = check_for_updates(10);
        if chk.ok {
            commit_sha = chk.remote_commit;
        }
    }

    // Fast path: download verified prebuilt standalone binary from GitHub Releases (zero Cargo needed!)
    if tarball_bytes.is_none() {
        if let Some(res) =
            try_apply_prebuilt_release_update(&commit_sha, &bin_dir, target_app_dir, refresh_symlinks)
        {
            return res;
        }
    }

    let raw_tar = match tarball_bytes {
        Some(b) => b.to_vec(),
        None => {
            let url = format!("https://github.com/{REPO}/archive/refs/heads/main.tar.gz");
            match https_get(&url, 30, "*/*", MAX_DOWNLOAD_BYTES) {
                Ok(b) => b,
                Err(e) => return (false, format!("Download failed: {e}")),
            }
        }
    };

    let tmp_root = PathBuf::from(format!("/tmp/clipfloat-upd-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    let repo_dir = match safe_extract_tarball(
        &raw_tar,
        &tmp_root,
        MAX_TAR_FILES,
        MAX_TAR_UNCOMPRESSED_BYTES,
    ) {
        Ok(d) => d,
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp_root);
            return (false, format!("Extract failed: {e}"));
        }
    };

    let cargo_toml = repo_dir.join("Cargo.toml");
    if !cargo_toml.is_file() {
        let _ = fs::remove_dir_all(&tmp_root);
        return (false, "Downloaded archive is missing Cargo.toml".to_string());
    }
    let new_ver = extract_cargo_version(&cargo_toml);

    // Check if archive ships prebuilt binaries (`bin/clipfloat`) OR compile via cargo
    let prebuilt_main = repo_dir.join("bin/clipfloat");
    let prebuilt_trig = repo_dir.join("bin/clipfloat-trigger");
    let target_dir = PathBuf::from(format!("/tmp/clipfloat-upd-target-{}", std::process::id()));
    let cargo_home = PathBuf::from(format!("/tmp/clipfloat-upd-cargo-{}", std::process::id()));
    let (built_main, built_trig) = if prebuilt_main.is_file() {
        (prebuilt_main, prebuilt_trig)
    } else {
        let Some(cargo_bin) = which("cargo") else {
            let _ = fs::remove_dir_all(&tmp_root);
            return (
                false,
                "Prebuilt release not ready yet & cargo not installed — retry in 2 min".to_string(),
            );
        };
        let _ = fs::create_dir_all(&target_dir);
        let _ = fs::create_dir_all(&cargo_home);
        let status = Command::new(cargo_bin)
            .args(["build", "--release", "--locked", "--bins"])
            .current_dir(&repo_dir)
            .env("CARGO_TARGET_DIR", &target_dir)
            .env("CARGO_HOME", &cargo_home)
            .env("CLIPFLOAT_GIT_SHA", &commit_sha)
            .output();
        let _ = fs::remove_dir_all(&cargo_home);
        match status {
            Ok(out) if out.status.success() => (
                target_dir.join("release/clipfloat"),
                target_dir.join("release/clipfloat-trigger"),
            ),
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                let detail = err
                    .lines()
                    .find(|l| l.trim_start().starts_with("error"))
                    .or_else(|| err.lines().rev().find(|l| !l.trim().is_empty()))
                    .unwrap_or("build error")
                    .trim();
                let _ = fs::remove_dir_all(&tmp_root);
                let _ = fs::remove_dir_all(&target_dir);
                return (false, format!("Cargo build failed: {detail}"));
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp_root);
                let _ = fs::remove_dir_all(&target_dir);
                return (false, format!("Failed to invoke cargo: {e}"));
            }
        }
    };

    if !built_main.is_file() {
        let _ = fs::remove_dir_all(&tmp_root);
        let _ = fs::remove_dir_all(&target_dir);
        return (false, "Built clipfloat binary missing".to_string());
    }

    if let Err(e) = fs::create_dir_all(&bin_dir) {
        let _ = fs::remove_dir_all(&tmp_root);
        let _ = fs::remove_dir_all(&target_dir);
        return (false, format!("Cannot create bin dir: {e}"));
    }

    let install_atomic = |src: &Path, dst_name: &str| -> Result<(), String> {
        let dst = bin_dir.join(dst_name);
        let staging = bin_dir.join(format!(".{dst_name}.{}.new", std::process::id()));
        fs::copy(src, &staging).map_err(|e| e.to_string())?;
        fs::set_permissions(&staging, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        fs::rename(&staging, &dst).map_err(|e| e.to_string())?;
        Ok(())
    };

    if let Err(e) = install_atomic(&built_main, "clipfloat") {
        let _ = fs::remove_dir_all(&tmp_root);
        let _ = fs::remove_dir_all(&target_dir);
        return (false, format!("Install swap failed: {e}"));
    }
    if built_trig.is_file() {
        let _ = install_atomic(&built_trig, "clipfloat-trigger");
    }
    if refresh_symlinks {
        let _ = ensure_local_bin_symlinks(&bin_dir, &home_dir().join(".local").join("bin"));
    }

    write_local_version_info(&new_ver, &commit_sha, target_app_dir);
    if target_app_dir.is_none() {
        let legacy_vf = get_app_dir().join(".version.json");
        if legacy_vf.is_file() {
            let _ = fs::remove_file(&legacy_vf);
        }
    }
    let _ = fs::remove_dir_all(&tmp_root);
    let _ = fs::remove_dir_all(&target_dir);

    let short = if commit_sha.len() >= 7 {
        &commit_sha[..7]
    } else if !commit_sha.is_empty() {
        &commit_sha
    } else {
        "latest"
    };
    (true, format!("Updated to v{new_ver} ({short})"))
}
