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
};
use clipfloat::daemon::{file_uri_to_local_path, load_image_file_as_png, resolve_image_capture};
use clipfloat::expressions_data::{emoji_to_twemoji_codepoint, EXPRESSIONS};
use clipfloat::hotkey_manager::{format_gvariant_str_list, parse_gvariant_str_list};
use clipfloat::icons::render_svg_pixbuf_2x;
use clipfloat::media_loader::{parse_giphy_public_html, parse_klipy_public_html};
use clipfloat::storage::ClipboardStore;
use clipfloat::updater::{parse_commits_atom, safe_extract_tarball};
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
