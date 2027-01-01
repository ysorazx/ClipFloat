//! Comprehensive unit, security, concurrency & stress tests for ClipFloat Rust v4.0.0.

use flate2::write::GzEncoder;
use flate2::Compression;
use image::{ImageBuffer, Rgb};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use clipfloat::classifier::{
    classify_text, format_dump_text, git_ssh_to_https_url, is_image_file_path, is_media_viewer_app,
    is_sensitive_window_title, looks_like_password_or_secret, parse_color_hex, transform_text,
};
use clipfloat::config::{
    decode_escape_separator, encode_escape_separator, format_hotkey_label, ClipFloatConfig,
    GifRecord, CURRENT_CONFIG_VERSION,
};
use clipfloat::daemon::{
    file_uri_to_local_path, load_image_file_as_png, resolve_image_capture,
    run_startup_update_flow, should_run_startup_update_check, StartupUpdateOutcome,
};
use clipfloat::expressions_data::{emoji_to_twemoji_codepoint, EXPRESSIONS};
use clipfloat::hotkey_manager::{format_gvariant_str_list, parse_gvariant_str_list};
use clipfloat::icons::render_svg_pixbuf_2x;
use clipfloat::media_loader::{parse_giphy_public_html, parse_klipy_public_html};
use clipfloat::storage::ClipboardStore;
use clipfloat::uninstall::{perform_uninstall, UninstallPaths};
use clipfloat::updater::{parse_commits_atom, safe_extract_tarball, UpdateCheckResult};
use clipfloat::x11_bridge::{compute_popup_position, is_matching_app};

fn make_temp_dir(tag: &str) -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("clipfloat_rs_test_{tag}_{}_{ts}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_classifier_colors_urls_ssh_git_and_code() {
    assert_eq!(classify_text("#60CDFF"), "color");
    assert_eq!(classify_text("rgb(10, 20, 30)"), "color");
    assert_eq!(parse_color_hex("#abc").as_deref(), Some("#AABBCC"));
    assert_eq!(parse_color_hex("rgb(255, 0, 128)").as_deref(), Some("#FF0080"));

    assert_eq!(classify_text("https://github.com/ysorazx/ClipFloat"), "url");
    assert_eq!(classify_text("git@github.com:Praxis1337/Sauron.git"), "url");
    assert_eq!(classify_text("git@gitlab.com:org/sub/repo.git"), "url");
    assert_eq!(classify_text("ssh://git@github.com/ysorazx/ClipFloat.git"), "url");

    assert_eq!(
        git_ssh_to_https_url("git@github.com:Praxis1337/Sauron.git"),
        "https://github.com/Praxis1337/Sauron"
    );
    assert_eq!(
        git_ssh_to_https_url("ssh://git@gitlab.com/team/project.git"),
        "https://gitlab.com/team/project"
    );
    assert_eq!(
        git_ssh_to_https_url("https://example.com/a"),
        "https://example.com/a"
    );

    assert_eq!(
        classify_text("def fib(n):\n    return n if n < 2 else fib(n-1) + fib(n-2)"),
        "code"
    );
    assert_eq!(
        classify_text("fn main() {\n    println!(\"hello\");\n}"),
        "code"
    );
    assert_eq!(classify_text("hello world this is plain prose"), "text");
}

#[test]
fn test_password_secret_shield_and_dev_exemptions() {
    // Exemptions that must NEVER be blocked (even from browser!)
    assert!(!looks_like_password_or_secret("git@github.com:Praxis1337/Sauron.git", true));
    assert!(!looks_like_password_or_secret("git@gitlab.com:my-org/backend.git", true));
    assert!(!looks_like_password_or_secret("ssh://git@github.com/user/repo.git", true));
    assert!(!looks_like_password_or_secret("https://github.com/ysorazx/ClipFloat", true));
    assert!(!looks_like_password_or_secret("550e8400-e29b-41d4-a716-446655440000", true));
    assert!(!looks_like_password_or_secret(
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        true
    ));
    assert!(!looks_like_password_or_secret("#60CDFF", true));
    assert!(!looks_like_password_or_secret("Just a normal English sentence!", true));

    // Real secret patterns (assembled dynamically to avoid GitHub Push Protection false positives)
    let fake_gh = format!("{}_{}", "ghp", "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8");
    let fake_aws = format!("{}{}", "AKIA", "IOSFODNN7EXAMPLE");
    let fake_slack = format!("{}-1234567890-1234567890-abcdefghijklmnop", "xoxb");
    let fake_jwt = format!(
        "{}.{}.{}",
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
        "eyJzdWIiOiIxMjM0NTY3ODkwIn0",
        "SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"
    );
    let fake_pem = format!("-----BEGIN {} PRIVATE KEY-----\nMIIE...\n-----END {} PRIVATE KEY-----", "RSA", "RSA");

    assert!(looks_like_password_or_secret(&fake_gh, false));
    assert!(looks_like_password_or_secret(&fake_aws, false));
    assert!(looks_like_password_or_secret(&fake_slack, false));
    assert!(looks_like_password_or_secret(&fake_jwt, false));
    assert!(looks_like_password_or_secret(&fake_pem, false));

    // High-entropy browser password blocked when from_browser=true
    assert!(looks_like_password_or_secret("Tr0ub4dor&3!xK9#pQ2@", true));

    // Sensitive window titles
    assert!(is_sensitive_window_title("Bitwarden Vault"));
    assert!(is_sensitive_window_title("Saved Passwords — Zen Browser"));
    assert!(is_sensitive_window_title("KeePassXC - database.kdbx"));
    assert!(!is_sensitive_window_title("GitHub - ysorazx/ClipFloat"));
}

#[test]
fn test_all_10_text_transforms() {
    assert_eq!(transform_text("a\n  b\n\tc", "strip_single_line").0.as_deref(), Some("a b c"));
    assert_eq!(transform_text("  hi  \n", "strip_trim").0.as_deref(), Some("hi"));
    assert_eq!(
        transform_text(r#"{"b":1,"a":2}"#, "minify_json").0.as_deref(),
        Some(r#"{"a":2,"b":1}"#)
    );
    assert!(transform_text(r#"{"a":1}"#, "pretty_json").0.unwrap().contains('\n'));
    assert!(transform_text("not json", "pretty_json").0.is_none());
    assert_eq!(transform_text("hello world!", "url_encode").0.as_deref(), Some("hello%20world%21"));
    assert_eq!(transform_text("hello%20world%21", "url_decode").0.as_deref(), Some("hello world!"));
    assert_eq!(transform_text("ClipFloat", "base64_encode").0.as_deref(), Some("Q2xpcEZsb2F0"));
    assert_eq!(transform_text("Q2xpcEZsb2F0", "base64_decode").0.as_deref(), Some("ClipFloat"));
    assert!(transform_text("!!!not-base64!!!", "base64_decode").0.is_none());
    assert_eq!(transform_text("AbC", "upper").0.as_deref(), Some("ABC"));
    assert_eq!(transform_text("AbC", "lower").0.as_deref(), Some("abc"));
}

#[test]
fn test_media_viewer_image_capture_and_4k_downscaling() {
    let tmp = make_temp_dir("img_cap");
    let sample_jpg = tmp.join("photo with space.jpg");

    // Generate a 2600x1600 noisy image whose uncompressed PNG exceeds 350 KB
    let img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_fn(2600, 1600, |x, y| {
        let r = ((x.wrapping_mul(37) ^ y.wrapping_mul(17)) & 0xFF) as u8;
        let g = ((x.wrapping_mul(13).wrapping_add(y.wrapping_mul(29))) & 0xFF) as u8;
        let b = (((x ^ y).wrapping_mul(53)) & 0xFF) as u8;
        Rgb([r, g, b])
    });
    img.save(&sample_jpg).unwrap();

    // 1. Media viewer (eog) with image/png + text/uri-list -> IMAGE
    let (cap, fb) = resolve_image_capture(
        &["image/png".to_string(), "text/uri-list".to_string()],
        false,
        &[sample_jpg.to_string_lossy().to_string()],
        "",
        "eog",
    );
    assert!(cap);
    assert_eq!(fb.as_deref(), Some(sample_jpg.to_string_lossy().as_ref()));

    // 2. Media viewer (loupe / gwenview) with ONLY text/uri-list (no image/*) -> IMAGE
    let (cap2, fb2) = resolve_image_capture(
        &["text/uri-list".to_string()],
        false,
        &[sample_jpg.to_string_lossy().to_string()],
        "",
        "loupe",
    );
    assert!(cap2);
    assert!(fb2.is_some());

    // 3. File manager (nautilus) copying a single image file (no image/*) -> stays FILE
    let (cap3, _) = resolve_image_capture(
        &["text/uri-list".to_string()],
        false,
        &[sample_jpg.to_string_lossy().to_string()],
        "",
        "org.gnome.nautilus",
    );
    assert!(!cap3);

    // 4. Multi-file copy -> FILE
    let (cap4, _) = resolve_image_capture(
        &["image/png".to_string(), "text/uri-list".to_string()],
        false,
        &[
            sample_jpg.to_string_lossy().to_string(),
            sample_jpg.to_string_lossy().to_string(),
        ],
        "",
        "eog",
    );
    assert!(!cap4);

    // 5. URI space decoding
    assert_eq!(
        file_uri_to_local_path("file:///home/user/My%20Photos/cat.png").as_deref(),
        Some("/home/user/My Photos/cat.png")
    );
    assert!(is_media_viewer_app("org.gnome.eog"));
    assert!(is_image_file_path("/tmp/shot.webp"));

    // 6. Auto-downscaling oversized photo to fit strict byte cap
    let cap_bytes = 280 * 1024;
    let res = load_image_file_as_png(&sample_jpg, cap_bytes);
    assert!(res.is_some(), "oversized image should auto-downscale cleanly");
    let (png_bytes, w, h) = res.unwrap();
    assert!(png_bytes.starts_with(b"\x89PNG"));
    assert!(png_bytes.len() <= cap_bytes);
    assert!(w < 2600 && h < 1600);

    // 7. Corrupt / empty file gracefully returns None
    let corrupt = tmp.join("corrupt.png");
    fs::write(&corrupt, b"not a real png at all").unwrap();
    assert!(load_image_file_as_png(&corrupt, 1024 * 1024).is_none());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_storage_windows_order_limits_sqli_and_concurrency() {
    let tmp = make_temp_dir("storage");
    let db = tmp.join("history.db");
    let blobs = tmp.join("blobs");
    let store = ClipboardStore::open(Some(db), Some(blobs.clone())).unwrap();

    let mut cfg = ClipFloatConfig::default();
    cfg.max_history = 5;
    cfg.max_pinned = 2;
    cfg.protect_pinned = true;

    // Add item 1 and pin it
    let i1 = store.add_text("pinned_one", &cfg, "code", "text/plain", None).unwrap();
    let (p1, hit1) = store.try_toggle_pin(i1.id, cfg.max_pinned);
    assert!(!hit1 && p1.unwrap().pinned);

    // Add item 2 and pin it
    std::thread::sleep(std::time::Duration::from_millis(5));
    let i2 = store.add_text("pinned_two", &cfg, "code", "text/plain", None).unwrap();
    let (p2, hit2) = store.try_toggle_pin(i2.id, cfg.max_pinned);
    assert!(!hit2 && p2.unwrap().pinned);

    // Item 3 cannot be pinned because max_pinned = 2
    std::thread::sleep(std::time::Duration::from_millis(5));
    let i3 = store.add_text("newest_unpinned", &cfg, "zen", "text/plain", None).unwrap();
    let (_, hit3) = store.try_toggle_pin(i3.id, cfg.max_pinned);
    assert!(hit3, "3rd pin must hit max_pinned=2 limit");

    // Strict Windows chronological order: newest_unpinned MUST be on top of older pinned items!
    let list = store.list_items("all", "", None, true);
    assert_eq!(list[0].preview_text, "newest_unpinned");
    assert_eq!(list[1].preview_text, "pinned_two");
    assert_eq!(list[2].preview_text, "pinned_one");

    // Add 7 more unpinned items -> oldest unpinned pruned down to max_history=5, both pinned survive!
    for k in 0..7 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        store
            .add_text(&format!("unpinned_{k}"), &cfg, "term", "text/plain", None)
            .unwrap();
    }
    let (total, unpinned, pinned) = store.counts();
    assert_eq!(pinned, 2);
    assert_eq!(unpinned, 5);
    assert_eq!(total, 7);

    // SQL injection & LIKE wildcard escaping
    let tricky = store
        .add_text("100% _wildcard_ ' OR 1=1 --", &cfg, "zen", "text/plain", None)
        .unwrap();
    let hits_pct = store.list_items("all", "100%", None, true);
    assert_eq!(hits_pct.len(), 1);
    assert_eq!(hits_pct[0].id, tricky.id);
    let hits_wild = store.list_items("all", "_wildcard_", None, true);
    assert_eq!(hits_wild.len(), 1);

    // Export .txt / .md / .json
    let all_full = store.list_items("all", "", None, false);
    let txt_out = tmp.join("export.txt");
    let json_out = tmp.join("export.json");
    let (tc, _) = store.export_items(&all_full, &txt_out, "\n", "oldest_first").unwrap();
    assert!(tc >= 5);
    assert!(txt_out.is_file());
    store.export_items(&all_full, &json_out, "\n", "newest_first").unwrap();
    let parsed: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&json_out).unwrap()).unwrap();
    assert!(parsed.is_array());

    // Multi-threaded stress hammering: 8 threads x 40 ops = 320 concurrent SQLite ops
    let mut cfg_big = ClipFloatConfig::default();
    cfg_big.max_history = 40;
    let cfg_arc = Arc::new(cfg_big);
    let mut handles = Vec::new();
    for t in 0..8 {
        let st = store.clone();
        let c = Arc::clone(&cfg_arc);
        handles.push(thread::spawn(move || {
            for j in 0..40 {
                let txt = format!("thread-{t}-item-{j}");
                if let Some(item) = st.add_text(&txt, &c, "stress", "text/plain", None) {
                    if j % 5 == 0 {
                        let _ = st.set_label(item.id, &format!("lbl-{t}"));
                    }
                    if j % 7 == 0 {
                        let _ = st.list_items("all", "thread", Some(20), true);
                    }
                }
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let (_, unp_after, _) = store.counts();
    assert!(unp_after <= 40);

    // Format dump ordering check
    let (joined, cnt) = format_dump_text(&all_full, " | ", "oldest_first");
    assert_eq!(cnt, all_full.len());
    assert!(joined.contains(" | "));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_config_corruption_fuzzing_and_roundtrip() {
    let tmp = make_temp_dir("cfg");
    let cfg_path = tmp.join("config.json");

    // Corrupt / truncated / non-object JSON must recover cleanly
    for bad in [
        "{not valid json",
        "[]",
        "\"just a string\"",
        "12345",
        r#"{"max_history": -999, "window_opacity": 99.0, "max_pinned": "oops"}"#,
    ] {
        fs::write(&cfg_path, bad).unwrap();
        let loaded = ClipFloatConfig::load(Some(cfg_path.clone()));
        assert!(loaded.window_opacity >= 0.60 && loaded.window_opacity <= 1.0);
        assert!(loaded.max_history >= 0);
        assert!(loaded.max_pinned >= 0);
    }

    // Roundtrip valid config
    let mut cfg = ClipFloatConfig::load(Some(cfg_path.clone()));
    cfg.max_history = 120;
    cfg.max_pinned = 20;
    cfg.clear_unpinned_on_lock = true;
    cfg.auto_clear_unpinned_minutes = 45;
    cfg.record_recent("emojis", "🔥");
    cfg.save().unwrap();

    let reloaded = ClipFloatConfig::load(Some(cfg_path));
    assert_eq!(reloaded.max_history, 120);
    assert_eq!(reloaded.max_pinned, 20);
    assert!(reloaded.clear_unpinned_on_lock);
    assert_eq!(reloaded.auto_clear_unpinned_minutes, 45);
    assert_eq!(reloaded.recent_emojis.first().map(|s| s.as_str()), Some("🔥"));

    assert_eq!(decode_escape_separator(r"\n\t"), "\n\t");
    assert_eq!(encode_escape_separator("\n\t"), r"\n\t");
    assert_eq!(format_hotkey_label("<Super><Alt>v"), "Win+Alt+V");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_updater_atom_parser_and_malicious_tar_rejection() {
    let sample_atom = br#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Grit::Commit/8866048deadbeef1234567890abcdef123456789</id>
    <title>feat: pure Rust rewrite v4.0.0</title>
    <updated>2026-12-31T05:00:00Z</updated>
  </entry>
</feed>"#;
    let (sha, msg, date) = parse_commits_atom(sample_atom);
    assert_eq!(sha, "8866048deadbeef1234567890abcdef123456789");
    assert_eq!(msg, "feat: pure Rust rewrite v4.0.0");
    assert_eq!(date, "2026-12-31");

    let tmp = make_temp_dir("upd_sec");

    // Helper to build an in-memory .tar.gz with arbitrary raw header paths
    let build_tar_gz = |entries: &[(&str, &[u8])]| -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
        {
            let mut builder = tar::Builder::new(&mut enc);
            for (path, content) in entries {
                let mut hdr = tar::Header::new_gnu();
                hdr.set_size(content.len() as u64);
                hdr.set_mode(0o644);
                // Write raw path bytes into header name field to test traversal
                let raw_name = hdr.as_gnu_mut().unwrap();
                let bytes = path.as_bytes();
                let n = bytes.len().min(raw_name.name.len());
                raw_name.name[..n].copy_from_slice(&bytes[..n]);
                hdr.set_cksum();
                builder.append(&hdr, &content[..]).unwrap();
            }
            builder.finish().unwrap();
        }
        enc.finish().unwrap()
    };

    // Path traversal attack must be rejected
    let evil_tar = build_tar_gz(&[("repo-main/../../pwned.txt", b"evil")]);
    let dest1 = tmp.join("d1");
    assert!(safe_extract_tarball(&evil_tar, &dest1, 600, 60 * 1024 * 1024).is_err());

    // Absolute path attack must be rejected
    let abs_tar = build_tar_gz(&[("/tmp/evil_abs.txt", b"evil")]);
    let dest2 = tmp.join("d2");
    assert!(safe_extract_tarball(&abs_tar, &dest2, 600, 60 * 1024 * 1024).is_err());

    // Safe tarball extracts cleanly
    let good_tar = build_tar_gz(&[("repo-main/Cargo.toml", b"[package]\nname = \"x\"\n")]);
    let dest3 = tmp.join("d3");
    let root = safe_extract_tarball(&good_tar, &dest3, 600, 60 * 1024 * 1024).unwrap();
    assert!(root.join("Cargo.toml").is_file());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_x11_positioning_hotkeys_icons_expressions_and_scrapers() {
    // Popup clamping on all 4 corners
    let (x, y) = compute_popup_position(1910, 1070, 412, 540, 0, 0, 1920, 1080, 12, 12);
    assert!(x >= 12 && x + 412 <= 1908);
    assert!(y >= 12 && y + 540 <= 1068);

    let (x2, y2) = compute_popup_position(-100, -50, 412, 540, 0, 0, 1920, 1080, 12, 12);
    assert!(x2 >= 12 && y2 >= 12);

    assert!(is_matching_app("Alacritty", &["alacritty".to_string()]));
    assert!(!is_matching_app("Firefox", &["alacritty".to_string()]));

    // GVariant list roundtrip
    assert!(parse_gvariant_str_list("@as []").is_empty());
    let paths = vec!["/a/b/".to_string(), "/c/d/".to_string()];
    assert_eq!(parse_gvariant_str_list(&format_gvariant_str_list(&paths)), paths);

    // Embedded dataset completeness
    let total_emojis: usize = EXPRESSIONS.emoji_categories.iter().map(|(_, v)| v.len()).sum();
    let total_kaomoji: usize = EXPRESSIONS.kaomoji_categories.iter().map(|(_, v)| v.len()).sum();
    let total_syms: usize = EXPRESSIONS.symbol_categories.iter().map(|(_, v)| v.len()).sum();
    assert!(total_emojis >= 730, "expected >=730 emojis, got {total_emojis}");
    assert!(total_kaomoji >= 190, "expected >=190 kaomojis, got {total_kaomoji}");
    assert!(total_syms >= 120, "expected >=120 symbols, got {total_syms}");
    assert!(EXPRESSIONS.starter_gifs.len() >= 12);

    assert_eq!(emoji_to_twemoji_codepoint("❤️"), "2764");
    assert_eq!(emoji_to_twemoji_codepoint("🔥"), "1f525");

    // All SVG icons render cleanly via librsvg/gdk-pixbuf
    for name in [
        "clipboard", "emoji", "gif", "kaomoji", "symbols", "dump", "bolt", "pause", "play",
        "tag", "transform", "keep_top", "settings", "search", "pin", "pin_filled", "copy",
        "edit", "eye", "trash", "external_link", "download", "back", "grip", "check", "plus",
        "star", "star_filled", "close", "file_doc", "github",
    ] {
        let pb = render_svg_pixbuf_2x(name, "#F4F4F6", 20);
        assert!(pb.is_some(), "SVG icon '{name}' failed to render");
    }

    // HTML public GIF scrapers
    let giphy_html = r#"{"id":"JIX9t2j0ZTN9S","title":"Cat Typing Fast"}"#;
    let g_res = parse_giphy_public_html(giphy_html, "cat");
    assert_eq!(g_res.len(), 1);
    assert_eq!(g_res[0].title, "Cat Typing Fast");

    let klipy_html = r#"{"title":"Happy Dance","url":"https://static.klipy.com/media/dance123.gif"}"#;
    let k_res = parse_klipy_public_html(klipy_html, "dance");
    assert_eq!(k_res.len(), 1);
    assert_eq!(k_res[0].title, "Happy Dance");
}

#[test]
fn test_r4_default_config_and_migration() {
    // 1. Fresh default config: auto_update ON, auto_check_updates_on_boot ON, clear_unpinned_on_boot ON
    let def = ClipFloatConfig::default();
    assert!(def.auto_update, "auto_update must default to true");
    assert!(
        def.auto_check_updates_on_boot,
        "auto_check_updates_on_boot must default to true"
    );
    assert!(
        def.clear_unpinned_on_boot,
        "clear_unpinned_on_boot must default to true ('Keep unpinned history across reboots' OFF)"
    );
    assert_eq!(def.config_version, CURRENT_CONFIG_VERSION);

    let tmp = make_temp_dir("r4_migration");
    let cfg_path = tmp.join("config.json");

    // 2. Old pre-v2 config.json lacking config_version, with old defaults + custom user settings
    let legacy_json = serde_json::json!({
        "max_history": 250,
        "max_pinned": 42,
        "clear_unpinned_on_boot": false,
        "auto_check_updates_on_boot": false,
        "auto_update": false,
        "window_opacity": 0.77,
        "hotkey": "<Control><Alt>v",
        "ignored_apps": ["keepassxc", "myvault"],
        "favorite_gifs": [{
            "id": "fav-1",
            "title": "Coding Cat",
            "preview_url": "https://example.com/cat_prev.gif",
            "full_url": "https://example.com/cat.gif",
            "tags": "cat"
        }]
    });
    fs::write(&cfg_path, serde_json::to_string_pretty(&legacy_json).unwrap()).unwrap();

    let migrated = ClipFloatConfig::load(Some(cfg_path.clone()));
    assert!(migrated.auto_update);
    assert!(migrated.auto_check_updates_on_boot);
    assert!(migrated.clear_unpinned_on_boot);
    assert_eq!(migrated.config_version, CURRENT_CONFIG_VERSION);
    assert_eq!(migrated.max_history, 250);
    assert_eq!(migrated.max_pinned, 42);
    assert!((migrated.window_opacity - 0.77).abs() < 1e-6);
    assert_eq!(migrated.hotkey, "<Control><Alt>v");
    assert_eq!(migrated.ignored_apps, vec!["keepassxc", "myvault"]);
    assert_eq!(
        migrated.favorite_gifs,
        vec![GifRecord {
            id: "fav-1".to_string(),
            title: "Coding Cat".to_string(),
            preview_url: "https://example.com/cat_prev.gif".to_string(),
            full_url: "https://example.com/cat.gif".to_string(),
            tags: "cat".to_string(),
        }]
    );

    // 3. Subsequent user toggles persist once config_version == CURRENT_CONFIG_VERSION
    let mut user_edited = ClipFloatConfig::load(Some(cfg_path.clone()));
    user_edited.auto_update = false;
    user_edited.clear_unpinned_on_boot = false;
    user_edited.save().unwrap();

    let reloaded = ClipFloatConfig::load(Some(cfg_path.clone()));
    assert!(!reloaded.auto_update);
    assert!(!reloaded.clear_unpinned_on_boot);
    assert_eq!(reloaded.config_version, CURRENT_CONFIG_VERSION);
    assert_eq!(reloaded.max_history, 250);

    // 4. Reinstall migration forces new defaults while preserving user settings
    let reinstalled = ClipFloatConfig::migrate_for_reinstall(Some(cfg_path.clone())).unwrap();
    assert!(reinstalled.auto_update);
    assert!(reinstalled.auto_check_updates_on_boot);
    assert!(reinstalled.clear_unpinned_on_boot);
    assert_eq!(reinstalled.config_version, CURRENT_CONFIG_VERSION);
    assert_eq!(reinstalled.max_history, 250);
    assert_eq!(reinstalled.hotkey, "<Control><Alt>v");
    assert_eq!(reinstalled.favorite_gifs.len(), 1);

    // 5. Partial / corrupt-field pre-v2 config falls back to from_value_lenient and STILL migrates
    let corrupt_legacy = serde_json::json!({
        "max_history": 180,
        "max_pinned": "not_a_number",
        "clear_unpinned_on_boot": false,
        "auto_check_updates_on_boot": false,
        "auto_update": false,
        "window_opacity": 0.81,
        "hotkey": "<Super><Shift>v"
    });
    fs::write(&cfg_path, serde_json::to_string(&corrupt_legacy).unwrap()).unwrap();

    let recovered = ClipFloatConfig::load(Some(cfg_path.clone()));
    assert!(recovered.auto_update);
    assert!(recovered.auto_check_updates_on_boot);
    assert!(recovered.clear_unpinned_on_boot);
    assert_eq!(recovered.config_version, CURRENT_CONFIG_VERSION);
    assert_eq!(recovered.max_history, 180);
    assert_eq!(recovered.hotkey, "<Super><Shift>v");
    assert!((recovered.window_opacity - 0.81).abs() < 1e-6);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_r4_immediate_startup_update_check_and_apply() {
    let default_cfg = ClipFloatConfig::default();

    // Runs on normal launch even if an old update was applied recently
    assert!(should_run_startup_update_check(&default_cfg, false, 1.0));
    assert!(should_run_startup_update_check(
        &default_cfg,
        false,
        f64::INFINITY
    ));
    // Skips only on --post-update restart within 45s
    assert!(!should_run_startup_update_check(&default_cfg, true, 10.0));
    assert!(!should_run_startup_update_check(&default_cfg, true, 45.0));
    assert!(should_run_startup_update_check(&default_cfg, true, 46.0));

    let mut off_cfg = ClipFloatConfig::default();
    off_cfg.auto_update = false;
    off_cfg.auto_check_updates_on_boot = false;
    assert!(!should_run_startup_update_check(&off_cfg, false, f64::INFINITY));

    // Immediate startup check + auto-apply when newer release is reported
    let checked = std::cell::Cell::new(false);
    let applied_sha = std::cell::RefCell::new(String::new());
    let t0 = std::time::Instant::now();
    let outcome = run_startup_update_flow(
        &default_cfg,
        false,
        f64::INFINITY,
        || {
            checked.set(true);
            UpdateCheckResult {
                ok: true,
                update_available: true,
                local_version: "4.0.0".to_string(),
                local_commit: "1111111".to_string(),
                remote_commit: "deadbeef1234567890".to_string(),
                remote_message: "feat: new release".to_string(),
                remote_date: "2026-12-31".to_string(),
                error: String::new(),
            }
        },
        |sha| {
            *applied_sha.borrow_mut() = sha.to_string();
            (true, "Updated to deadbee".to_string())
        },
    );
    let elapsed = t0.elapsed();
    assert!(
        elapsed.as_millis() < 500,
        "startup update check/apply must execute immediately (took {:?})",
        elapsed
    );
    assert!(checked.get());
    assert_eq!(applied_sha.borrow().as_str(), "deadbeef1234567890");
    assert_eq!(
        outcome,
        StartupUpdateOutcome::UpdateApplied("Updated to deadbee".to_string())
    );

    // Manual-only when auto_update=false & auto_check_updates_on_boot=true
    let mut manual_cfg = ClipFloatConfig::default();
    manual_cfg.auto_update = false;
    manual_cfg.auto_check_updates_on_boot = true;
    let applied_manual = std::cell::Cell::new(false);
    let out_manual = run_startup_update_flow(
        &manual_cfg,
        false,
        f64::INFINITY,
        || UpdateCheckResult {
            ok: true,
            update_available: true,
            local_version: "4.0.0".to_string(),
            local_commit: "1111111".to_string(),
            remote_commit: "cafebabe9999".to_string(),
            remote_message: "release".to_string(),
            remote_date: "2026-12-31".to_string(),
            error: String::new(),
        },
        |_| {
            applied_manual.set(true);
            (true, String::new())
        },
    );
    assert!(!applied_manual.get());
    assert_eq!(
        out_manual,
        StartupUpdateOutcome::UpdateAvailableManual("cafebabe9999".to_string())
    );

    // Post-update skip within 45s
    let out_skip = run_startup_update_flow(
        &default_cfg,
        true,
        5.0,
        || panic!("check_fn must not run during post-update cooldown"),
        |_| panic!("apply_fn must not run during post-update cooldown"),
    );
    assert_eq!(out_skip, StartupUpdateOutcome::Skipped);
}

#[test]
fn test_r3_isolated_uninstall_footprint_cleanup() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    struct PathGuard(Option<std::ffi::OsString>);
    impl Drop for PathGuard {
        fn drop(&mut self) {
            match self.0.take() {
                Some(v) => std::env::set_var("PATH", v),
                None => std::env::remove_var("PATH"),
            }
        }
    }

    let tmp = make_temp_dir("r3_uninstall");
    let home_dir = tmp.join("home");
    let bin_dir = home_dir.join(".local/bin");
    let config_home = home_dir.join(".config");
    let autostart_dir = config_home.join("autostart");
    let data_dir = home_dir.join(".local/share/clipfloat");
    let runtime_dir = tmp.join("runtime");
    let mock_bin = tmp.join("mock_bin");
    let source_repo = tmp.join("ClipFloat-source-repo");

    for d in [
        &bin_dir,
        &autostart_dir,
        &data_dir,
        &runtime_dir,
        &mock_bin,
        &source_repo,
    ] {
        fs::create_dir_all(d).unwrap();
    }
    fs::create_dir_all(data_dir.join("blobs")).unwrap();
    fs::create_dir_all(data_dir.join("gif_cache")).unwrap();
    fs::create_dir_all(data_dir.join("emoji_cache")).unwrap();
    fs::create_dir_all(data_dir.join("fonts")).unwrap();
    fs::create_dir_all(config_home.join("hypr")).unwrap();
    fs::create_dir_all(config_home.join("sway")).unwrap();
    fs::create_dir_all(config_home.join("i3")).unwrap();
    fs::create_dir_all(source_repo.join(".git")).unwrap();

    // Source repo files (MUST remain untouched!)
    fs::write(source_repo.join("Cargo.toml"), "[package]\nname = \"clipfloat\"\n").unwrap();
    fs::write(source_repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();

    // Binaries + staging + unrelated user binary
    fs::write(bin_dir.join("clipfloat"), b"bin").unwrap();
    fs::write(bin_dir.join("clipfloat-trigger"), b"trig").unwrap();
    fs::write(bin_dir.join(".clipfloat.new"), b"stage").unwrap();
    let other_bin = bin_dir.join("unrelated-user-tool");
    fs::write(&other_bin, b"keep").unwrap();

    // Autostart + unrelated autostart
    let autostart_file = autostart_dir.join("clipfloat.desktop");
    fs::write(&autostart_file, "[Desktop Entry]\nName=ClipFloat\n").unwrap();
    let other_autostart = autostart_dir.join("other-app.desktop");
    fs::write(&other_autostart, "[Desktop Entry]\nName=OtherApp\n").unwrap();

    // Data dir artifacts
    for f in [
        "history.db",
        "history.db-wal",
        "history.db-shm",
        "config.json",
        ".version.json",
        "daemon.log",
        "blobs/img1.png",
        "gif_cache/cat.gif",
        "emoji_cache/1f525.png",
        "fonts/Inter.ttf",
    ] {
        fs::write(data_dir.join(f), b"data").unwrap();
    }

    // Multi-DE hotkey configs containing both ClipFloat and unrelated user entries
    let kglobal = config_home.join("kglobalshortcutsrc");
    fs::write(
        &kglobal,
        "[kwin]\nSwitch to Desktop 1=Ctrl+F1,none,Switch to Desktop 1\n\n\
         [clipfloat.desktop]\n_k_friendly_name=ClipFloat\ntoggle=Meta+V,none,Toggle\n\n\
         [plasmashell]\nactivate=Meta+Space,none,Activate\n",
    )
    .unwrap();
    let khotkey = config_home.join("khotkeysrc");
    fs::write(
        &khotkey,
        "[Data_1]\nName=MyUserShortcut\n\n[Data_ClipFloat]\nCommandURL=clipfloat-trigger toggle\n",
    )
    .unwrap();
    let hypr = config_home.join("hypr/hyprland.conf");
    fs::write(
        &hypr,
        "bind = SUPER, T, exec, kitty\nbind = SUPER, V, exec, ~/.local/bin/clipfloat-trigger toggle\n",
    )
    .unwrap();
    let sway = config_home.join("sway/config");
    fs::write(
        &sway,
        "bindsym $mod+Return exec foot\nbindsym $mod+v exec clipfloat-trigger toggle\n",
    )
    .unwrap();
    let i3 = config_home.join("i3/config");
    fs::write(
        &i3,
        "bindsym $mod+d exec dmenu_run\nbindsym $mod+v exec clipfloat-trigger toggle\n",
    )
    .unwrap();
    let xbind = home_dir.join(".xbindkeysrc");
    fs::write(
        &xbind,
        "\"xterm\"\n  Mod4 + Return\n\"~/.local/bin/clipfloat-trigger toggle\"\n  Mod4 + v\n",
    )
    .unwrap();

    // Mock gsettings & xfconf-query scripts logging invocations
    let cmd_log = tmp.join("hotkey_cmds.log");
    let fake_gsettings = mock_bin.join("gsettings");
    fs::write(
        &fake_gsettings,
        format!(
            "#!/bin/sh\n\
             echo \"gsettings $*\" >> \"{}\"\n\
             if [ \"$1\" = \"get\" ] && [ \"$3\" = \"custom-keybindings\" ]; then\n\
               echo \"['/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clipfloat/', '/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/user0/']\"\n\
             elif [ \"$1\" = \"get\" ] && [ \"$3\" = \"custom-list\" ]; then\n\
               echo \"['clipfloat-toggle', 'user-slot']\"\n\
             elif [ \"$1\" = \"get\" ] && [ \"$2\" = \"org.mate.Marco.keybinding-commands\" ] && [ \"$3\" = \"command-10\" ]; then\n\
               echo \"'/home/u/.local/bin/clipfloat-trigger toggle'\"\n\
             fi\n\
             exit 0\n",
            cmd_log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fake_gsettings, fs::Permissions::from_mode(0o755)).unwrap();

    let fake_xfconf = mock_bin.join("xfconf-query");
    fs::write(
        &fake_xfconf,
        format!(
            "#!/bin/sh\n\
             echo \"xfconf-query $*\" >> \"{}\"\n\
             if echo \"$*\" | grep -q \"\\-l\"; then\n\
               echo \"/commands/custom/<Super>v clipfloat-trigger toggle\"\n\
               echo \"/commands/custom/<Super>t xfce4-terminal\"\n\
             fi\n\
             exit 0\n",
            cmd_log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fake_xfconf, fs::Permissions::from_mode(0o755)).unwrap();

    // Mock live IPC socket + child process to test stop_running_daemon = true
    let sock_path = runtime_dir.join("clipfloat.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();
    let mut sleeper = std::process::Command::new("sleep").arg("10").spawn().unwrap();
    let sleeper_pid = sleeper.id();
    let sock_clone = sock_path.clone();
    let ipc_srv = thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        for conn in listener.incoming().take(2) {
            let Ok(mut stream) = conn else { break };
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _ = reader.read_line(&mut line);
            if line.trim() == "status" {
                let _ = writeln!(stream, "running pid={sleeper_pid}");
            } else if line.trim() == "stop" {
                let _ = writeln!(stream, "ok");
                let _ = fs::remove_file(&sock_clone);
                break;
            }
        }
    });

    let paths = UninstallPaths {
        bin_dir: bin_dir.clone(),
        autostart_file: autostart_file.clone(),
        data_dir: data_dir.clone(),
        extra_dirs: Vec::new(),
        socket_paths: vec![sock_path.clone()],
        config_home: config_home.clone(),
        home_dir: home_dir.clone(),
    };

    let prev_path = std::env::var_os("PATH");
    let _path_guard = PathGuard(prev_path.clone());
    let new_path = match prev_path {
        Some(p) => format!("{}:{}", mock_bin.display(), p.to_string_lossy()),
        None => mock_bin.to_string_lossy().to_string(),
    };
    std::env::set_var("PATH", new_path);

    let report = perform_uninstall(&paths, true);
    drop(_path_guard);
    let _ = ipc_srv.join();
    let _ = sleeper.wait();

    assert!(report.errors.is_empty(), "unexpected errors: {:?}", report.errors);
    assert!(report.daemon_stopped);

    // Every targeted ClipFloat artifact is gone
    assert!(!bin_dir.join("clipfloat").exists());
    assert!(!bin_dir.join("clipfloat-trigger").exists());
    assert!(!bin_dir.join(".clipfloat.new").exists());
    assert!(!autostart_file.exists());
    assert!(!data_dir.exists());
    assert!(!sock_path.exists());

    // Unrelated user files & source repository remain intact!
    assert!(other_bin.is_file());
    assert!(other_autostart.is_file());
    assert!(source_repo.join("Cargo.toml").is_file());
    assert!(source_repo.join(".git/HEAD").is_file());

    // Hotkey configs cleaned of ClipFloat while preserving unrelated user entries
    let kg_after = fs::read_to_string(&kglobal).unwrap();
    assert!(!kg_after.to_lowercase().contains("clipfloat"));
    assert!(kg_after.contains("[kwin]"));
    assert!(kg_after.contains("[plasmashell]"));

    let kh_after = fs::read_to_string(&khotkey).unwrap();
    assert!(!kh_after.to_lowercase().contains("clipfloat"));
    assert!(kh_after.contains("MyUserShortcut"));

    let hypr_after = fs::read_to_string(&hypr).unwrap();
    assert!(!hypr_after.to_lowercase().contains("clipfloat"));
    assert!(hypr_after.contains("kitty"));

    let sway_after = fs::read_to_string(&sway).unwrap();
    assert!(!sway_after.to_lowercase().contains("clipfloat"));
    assert!(sway_after.contains("foot"));

    let i3_after = fs::read_to_string(&i3).unwrap();
    assert!(!i3_after.to_lowercase().contains("clipfloat"));
    assert!(i3_after.contains("dmenu_run"));

    let xb_after = fs::read_to_string(&xbind).unwrap();
    assert!(!xb_after.to_lowercase().contains("clipfloat"));
    assert!(!xb_after.contains("Mod4 + v"));
    assert!(xb_after.contains("\"xterm\""));
    assert!(xb_after.contains("Mod4 + Return"));

    // Mock gsettings / xfconf-query received cleanup calls
    let logged = fs::read_to_string(&cmd_log).unwrap();
    assert!(logged.contains("gsettings set org.gnome.settings-daemon.plugins.media-keys custom-keybindings"));
    assert!(logged.contains("gsettings set org.cinnamon.desktop.keybindings custom-list"));
    assert!(logged.contains("gsettings reset org.mate.Marco.keybinding-commands command-10"));
    assert!(logged.contains("xfconf-query -c xfce4-keyboard-shortcuts -p /commands/custom/<Super>v -r"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_cmdline_matcher_and_stubborn_legacy_python_daemon_kill() {
    use clipfloat::uninstall::{
        cmdline_is_clipfloat_process, perform_uninstall_with_options, UninstallPaths,
    };

    // Pure cmdline matcher unit assertions
    assert!(cmdline_is_clipfloat_process(&[
        "/usr/bin/python3".into(),
        "-m".into(),
        "clipfloat.main".into(),
        "--daemon".into(),
    ]));
    assert!(cmdline_is_clipfloat_process(&[
        "/home/u/.local/share/clipfloat/venv/bin/python3".into(),
        "/home/u/.local/share/clipfloat/app/clipfloat/main.py".into(),
    ]));
    assert!(cmdline_is_clipfloat_process(&[
        "/home/u/.local/bin/clipfloat".into(),
        "--daemon".into(),
    ]));
    assert!(cmdline_is_clipfloat_process(&[
        "/home/u/.local/bin/clipfloat-trigger".into(),
        "toggle".into(),
    ]));
    assert!(!cmdline_is_clipfloat_process(&[
        "/bin/bash".into(),
        "./install.sh".into(),
    ]));
    assert!(!cmdline_is_clipfloat_process(&[
        "/home/u/.local/bin/clipfloat".into(),
        "--uninstall".into(),
    ]));
    assert!(!cmdline_is_clipfloat_process(&[
        "/usr/bin/python3".into(),
        "-m".into(),
        "http.server".into(),
    ]));

    // End-to-end isolated stubborn legacy Python daemon kill + cargo/bin cleanup
    let tmp = make_temp_dir("legacy_kill");
    let home_dir = tmp.join("home");
    let bin_dir = home_dir.join(".local/bin");
    let cargo_bin = home_dir.join(".cargo/bin");
    let config_home = home_dir.join(".config");
    let autostart_dir = config_home.join("autostart");
    let data_dir = home_dir.join(".local/share/clipfloat");
    let runtime_dir = tmp.join("runtime");

    for d in [&bin_dir, &cargo_bin, &autostart_dir, &data_dir, &runtime_dir] {
        fs::create_dir_all(d).unwrap();
    }
    fs::create_dir_all(data_dir.join("app/clipfloat")).unwrap();
    fs::create_dir_all(data_dir.join("venv/bin")).unwrap();
    fs::write(bin_dir.join("clipfloat"), "#!/bin/sh\nexit 1\n").unwrap();
    fs::write(cargo_bin.join("clipfloat"), b"stale-cargo-bin").unwrap();
    fs::write(data_dir.join("app/clipfloat/main.py"), "print('old')\n").unwrap();
    fs::write(data_dir.join("venv/bin/python3"), b"fake").unwrap();

    // Spawn a real detached Python process ignoring SIGTERM so SIGKILL escalation is also tested!
    let mut stubborn = std::process::Command::new("python3")
        .env("HOME", &home_dir)
        .args([
            "-c",
            "import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); time.sleep(60)",
            "clipfloat.main",
            "--daemon",
        ])
        .spawn()
        .expect("python3 required to run legacy-daemon kill test");
    let stubborn_pid = stubborn.id() as libc::pid_t;
    std::thread::sleep(std::time::Duration::from_millis(120));

    let sock_path = runtime_dir.join("clipfloat.sock");
    fs::write(&sock_path, b"stale").unwrap();

    let paths = UninstallPaths {
        bin_dir: bin_dir.clone(),
        autostart_file: autostart_dir.join("clipfloat.desktop"),
        data_dir: data_dir.clone(),
        extra_dirs: Vec::new(),
        socket_paths: vec![sock_path.clone()],
        config_home: config_home.clone(),
        home_dir: home_dir.clone(),
    };

    let report = perform_uninstall_with_options(&paths, true, true, Some(&home_dir));
    let _ = stubborn.wait();

    assert!(report.errors.is_empty(), "errors: {:?}", report.errors);
    assert!(report.daemon_stopped, "stubborn legacy python daemon must be stopped");
    assert_ne!(
        unsafe { libc::kill(stubborn_pid, 0) },
        0,
        "stubborn legacy python daemon pid {stubborn_pid} must be completely dead"
    );
    assert!(!bin_dir.join("clipfloat").exists());
    assert!(!cargo_bin.join("clipfloat").exists());
    assert!(!data_dir.exists());
    assert!(!sock_path.exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_self_install_clean_wipe_legacy_migration_and_self_reinstall() {
    use clipfloat::self_install::{detect_existing_install, run_self_install, InstallPaths, SelfInstallOptions};
    use std::os::unix::fs::PermissionsExt;

    let tmp = make_temp_dir("self_install");
    let home = tmp.join("home");
    let runtime = tmp.join("runtime");
    let downloads = tmp.join("downloads");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&runtime).unwrap();
    fs::create_dir_all(&downloads).unwrap();

    // Create a fake downloaded standalone binary + optional sibling trigger
    let fake_dl = downloads.join("ClipFloat-linux-x86_64");
    let mut fake_elf = vec![0x7f, b'E', b'L', b'F'];
    fake_elf.extend_from_slice(&[0u8; 2048]);
    fs::write(&fake_dl, &fake_elf).unwrap();
    fs::set_permissions(&fake_dl, fs::Permissions::from_mode(0o755)).unwrap();

    let paths = InstallPaths::for_isolated_home(&home, runtime.join("clipfloat.sock"));

    // ── A. Seed legacy Python v3.x install + stale ~/.cargo/bin + old ~/.ClipFloat file ──
    fs::create_dir_all(paths.legacy_data_dir.join("app/clipfloat")).unwrap();
    fs::create_dir_all(paths.legacy_data_dir.join("venv/bin")).unwrap();
    fs::create_dir_all(&paths.local_bin_dir).unwrap();
    fs::create_dir_all(home.join(".cargo/bin")).unwrap();
    fs::create_dir_all(&paths.clipfloat_home).unwrap();

    fs::write(paths.legacy_data_dir.join("app/.version.json"), r#"{"version":"3.2.0"}"#).unwrap();
    fs::write(paths.local_bin_dir.join("clipfloat"), "#!/usr/bin/env python3\n").unwrap();
    fs::write(home.join(".cargo/bin/clipfloat"), b"stale").unwrap();
    fs::write(paths.clipfloat_home.join("stale_old.txt"), b"wipe-me").unwrap();

    let existing = detect_existing_install(&paths);
    assert!(existing.found);
    assert!(existing.is_legacy_python);
    assert_eq!(existing.version.as_deref(), Some("3.2.0"));

    let opts = SelfInstallOptions {
        source_exe: Some(fake_dl.clone()),
        keep_data: false,
        start_daemon: false,
        register_hotkeys: false,
        scan_proc: false,
        home_filter: Some(home.clone()),
        paths: paths.clone(),
    };
    let mut steps_seen = Vec::new();
    let rep = run_self_install(&opts, |p| steps_seen.push(p.step_index)).unwrap();
    assert!(rep.replaced_existing);
    assert!(!steps_seen.is_empty());

    // Legacy dirs & stale files completely wiped
    assert!(!paths.legacy_data_dir.exists());
    assert!(!home.join(".cargo/bin/clipfloat").exists());
    assert!(!paths.clipfloat_home.join("stale_old.txt").exists());

    // Hidden ~/.ClipFloat structure + executable binaries + ~/.local/bin symlinks
    assert!(paths.install_bin_dir.join("clipfloat").is_file());
    assert!(paths.install_bin_dir.join("clipfloat-trigger").is_file());
    assert_ne!(
        fs::metadata(paths.install_bin_dir.join("clipfloat"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
    assert_ne!(
        fs::metadata(paths.install_bin_dir.join("clipfloat-trigger"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
    assert_eq!(
        fs::read_link(paths.local_bin_dir.join("clipfloat")).unwrap(),
        paths.install_bin_dir.join("clipfloat")
    );
    assert_eq!(
        fs::read_link(paths.local_bin_dir.join("clipfloat-trigger")).unwrap(),
        paths.install_bin_dir.join("clipfloat-trigger")
    );
    assert!(paths.clipfloat_home.join("config.json").is_file());
    assert!(paths.clipfloat_home.join(".version.json").is_file());
    let autostart_txt = fs::read_to_string(&paths.autostart_file).unwrap();
    assert!(autostart_txt.contains(".ClipFloat/bin/clipfloat --daemon"));

    // ── B. Self-reinstall when source_exe IS ~/.ClipFloat/bin/clipfloat itself! ──
    let mut self_opts = opts.clone();
    self_opts.source_exe = Some(paths.install_bin_dir.join("clipfloat"));
    let rep_self = run_self_install(&self_opts, |_| {}).unwrap();
    assert!(rep_self.installed_bin.is_file());

    // ── C. --keep-data migration from legacy ~/.local/share/clipfloat -> ~/.ClipFloat ──
    fs::remove_dir_all(&paths.clipfloat_home).unwrap();
    fs::create_dir_all(paths.legacy_data_dir.join("blobs")).unwrap();
    fs::write(paths.legacy_data_dir.join("history.db"), b"fake-sqlite-db").unwrap();
    fs::write(paths.legacy_data_dir.join("blobs/pinned1.png"), b"png-data").unwrap();
    fs::write(
        paths.legacy_data_dir.join("config.json"),
        r#"{"max_history": 123, "auto_update": false, "clear_unpinned_on_boot": false}"#,
    )
    .unwrap();

    let mut mig_opts = opts.clone();
    mig_opts.keep_data = true;
    run_self_install(&mig_opts, |_| {}).unwrap();

    assert!(!paths.legacy_data_dir.exists(), "legacy dir should be cleaned after migration");
    assert_eq!(
        fs::read(paths.clipfloat_home.join("history.db")).unwrap(),
        b"fake-sqlite-db"
    );
    assert_eq!(
        fs::read(paths.clipfloat_home.join("blobs/pinned1.png")).unwrap(),
        b"png-data"
    );
    let migrated_cfg = ClipFloatConfig::load(Some(paths.clipfloat_home.join("config.json")));
    assert_eq!(migrated_cfg.max_history, 123);
    assert!(migrated_cfg.auto_update);
    assert!(migrated_cfg.clear_unpinned_on_boot);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_prebuilt_release_binary_verification() {
    use clipfloat::updater::verify_prebuilt_binary_bytes;
    use sha2::{Digest, Sha256};

    // Valid ELF >= 1024 bytes
    let mut good_elf = vec![0x7f, b'E', b'L', b'F'];
    good_elf.extend_from_slice(&[0x42u8; 2048]);
    let hex: String = Sha256::digest(&good_elf)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let sha_line = format!("{hex}  ClipFloat-linux-x86_64\n");

    assert!(verify_prebuilt_binary_bytes(&good_elf, &sha_line).is_ok());

    // Reject non-ELF (e.g. HTML 404 page)
    let html = b"<html>404 Not Found</html>".repeat(80);
    assert!(verify_prebuilt_binary_bytes(&html, &sha_line).is_err());

    // Reject short payload
    assert!(verify_prebuilt_binary_bytes(b"\x7fELFshort", &sha_line).is_err());

    // Reject wrong checksum
    let bad_sha = format!("{}  ClipFloat-linux-x86_64\n", "0".repeat(64));
    assert!(verify_prebuilt_binary_bytes(&good_elf, &bad_sha).is_err());

    // Reject malformed checksum format
    assert!(verify_prebuilt_binary_bytes(&good_elf, "not-a-sha256").is_err());
}
