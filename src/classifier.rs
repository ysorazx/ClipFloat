//! Content classifier, secret/password detector, color/URL/code/file analyzer, and quick text transforms.

use base64::engine::general_purpose::STANDARD as B64_STANDARD;
use base64::Engine;
use once_cell::sync::Lazy;
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;

use crate::storage::ClipboardItem;

static HEX_COLOR_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$").unwrap());
static RGB_COLOR_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})(?:\s*,\s*([01](?:\.\d+)?|\.\d+))?\s*\)$").unwrap()
});
static HSL_COLOR_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^hsla?\(\s*(\d{1,3})(?:deg)?\s*,\s*(\d{1,3})%\s*,\s*(\d{1,3})%(?:\s*,\s*([01](?:\.\d+)?|\.\d+))?\s*\)$").unwrap()
});
pub static URL_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(?:https?|ftp|ssh)://\S+$").unwrap());
pub static SSH_SCP_URL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[A-Za-z0-9._-]+@[A-Za-z0-9.-]+(?:\.[A-Za-z]{2,}|\d+):[^\s]+$").unwrap());
pub static FILE_URI_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^file:///[^\r\n]+$").unwrap());

static CODE_PATTERNS: Lazy<[Regex; 3]> = Lazy::new(|| {
    [
        Regex::new(r"(?m)^\s*(?:#include|import\s+\w|from\s+\w+\s+import|def\s+\w+\(|class\s+\w+|fn\s+\w+|func\s+\w+|public\s+|private\s+|const\s+\w+\s*=|let\s+\w+\s*=|var\s+\w+\s*=|export\s+|SELECT\s+.+\s+FROM\s+)").unwrap(),
        Regex::new(r"(?m)^\s*(?:git|docker|kubectl|gcc|g\+\+|clang|make|cmake|cargo|npm|pip3?|python3?|chmod|chown|curl|ssh|scp|rsync|grep|awk|sed|find|systemctl|xprop|gsettings)\s+").unwrap(),
        Regex::new(r"(?m)(?:=>|->|::|!==|===|\{\s*\n|\n\s*\}|;\s*$)").unwrap(),
    ]
});

pub const IMAGE_FILE_EXTENSIONS: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".tif", ".tiff", ".ico", ".jfif", ".pbm",
    ".pgm", ".ppm", ".xbm", ".xpm", ".avif", ".heic", ".heif",
];

pub const BROWSER_APP_TOKENS: &[&str] = &[
    "firefox", "zen", "navigator", "chrome", "chromium", "brave", "vivaldi", "opera", "edge",
    "librewolf", "waterfox", "floorp", "epiphany", "falkon",
];

pub const FILE_MANAGER_APP_TOKENS: &[&str] = &[
    "nautilus", "dolphin", "thunar", "nemo", "pcmanfm", "caja", "spacefm", "krusader",
    "doublecmd", "konqueror", "ranger", "yazi",
];

pub const MEDIA_VIEWER_APP_TOKENS: &[&str] = &[
    "eog",
    "loupe",
    "gwenview",
    "ristretto",
    "nomacs",
    "feh",
    "sxiv",
    "nsxiv",
    "qimgv",
    "viewnior",
    "xviewer",
    "eom",
    "shotwell",
    "gthumb",
    "geeqie",
    "mirage",
    "pix",
    "imv",
    "swayimg",
    "phototonic",
    "lximage",
    "qview",
    "digikam",
    "oculante",
    "koko",
    "gimp",
    "krita",
    "inkscape",
    "darktable",
    "rawtherapee",
    "vlc",
    "mpv",
    "totem",
    "celluloid",
    "haruna",
    "smplayer",
    "image-viewer",
    "eye-of",
    "nautiluspreviewer",
    "sushi",
];

const SENSITIVE_TITLE_KEYWORDS: &[&str] = &[
    "about:logins",
    "logins and passwords",
    "passwords —",
    "passwords - ",
    "password manager",
    "google password manager",
    "saved passwords",
    "bitwarden",
    "1password",
    "proton pass",
    "lastpass",
    "dashlane",
    "nordpass",
    "keeper vault",
    "keepass",
    "vaultwarden",
    "keeweb",
    "enpass",
    "roboform",
    "icloud passwords",
];

static EXPLICIT_SECRET_PATTERNS: Lazy<Vec<Regex>> = Lazy::new(|| {
    [
        r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----",
        r"^(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}$",
        r"^github_pat_[A-Za-z0-9_]{20,}$",
        r"^glpat-[A-Za-z0-9_-]{20,}$",
        r"^sk(?:_live|_test|-proj|-ant)-[A-Za-z0-9_-]{16,}$",
        r"^xox[baprs]-[A-Za-z0-9-]{16,}$",
        r"^AKIA[0-9A-Z]{16}$",
        r"^AIzaSy[0-9A-Za-z_-]{33}$",
        r"^eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}$",
    ]
    .iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});

static HEX_OR_UUID_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9a-fA-F-]+$").unwrap());
static SIMPLE_EMAIL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$").unwrap());
static VERSION_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^v?\d+\.\d+(?:\.\d+)?(?:[-+][A-Za-z0-9.-]+)?$").unwrap());
static DOMAIN_OR_HOST_PATH_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(?:localhost|[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+)(?::\d{1,5})?(?:/\S*)?$").unwrap()
});
static DOCKER_TAG_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[a-z0-9][a-z0-9._/-]*:[A-Za-z0-9._-]{1,64}$").unwrap());
static ISO_DATETIME_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?$").unwrap()
});
static REPO_OR_RELPATH_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"^(?:@[A-Za-z0-9._-]+/[A-Za-z0-9._-]+(?:@[A-Za-z0-9._+-]+)?|[A-Za-z0-9._-]+/[A-Za-z0-9._-]+(?:\.[A-Za-z0-9]{1,8}|:[A-Za-z0-9._-]+)?)$",
    )
    .unwrap()
});

const KNOWN_BENIGN_EXTS: &[&str] = &[
    ".git", ".py", ".js", ".ts", ".tsx", ".jsx", ".c", ".h", ".cpp", ".hpp", ".rs", ".go", ".java",
    ".md", ".txt", ".json", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".conf", ".sh", ".zsh",
    ".bash", ".pdf", ".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".bmp", ".zip", ".tar",
    ".gz", ".xz", ".html", ".css", ".sql", ".db", ".log", ".csv",
];

pub fn is_browser_app(source_app: &str) -> bool {
    let low = source_app.to_lowercase();
    BROWSER_APP_TOKENS.iter().any(|t| low.contains(t))
}

pub fn is_file_manager_app(source_app: &str) -> bool {
    let low = source_app.to_lowercase();
    FILE_MANAGER_APP_TOKENS.iter().any(|t| low.contains(t))
}

pub fn is_media_viewer_app(source_app: &str) -> bool {
    let low = source_app.to_lowercase();
    MEDIA_VIEWER_APP_TOKENS.iter().any(|t| low.contains(t))
}

pub fn is_image_file_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_lowercase();
    IMAGE_FILE_EXTENSIONS.iter().any(|ext| low.ends_with(ext))
}

pub fn is_sensitive_window_title(title: &str) -> bool {
    let low = title.trim().to_lowercase();
    if low.is_empty() {
        return false;
    }
    SENSITIVE_TITLE_KEYWORDS.iter().any(|kw| low.contains(kw))
}

pub fn git_ssh_to_https_url(text: &str) -> String {
    let s = text.trim();
    if SSH_SCP_URL_RE.is_match(s) {
        if let Some((user_host, repo_raw)) = s.split_once(':') {
            if let Some((_, host)) = user_host.split_once('@') {
                let mut repo = repo_raw.trim_start_matches('/').to_string();
                if repo.ends_with(".git") {
                    repo.truncate(repo.len() - 4);
                }
                return format!("https://{host}/{repo}");
            }
        }
    }
    if s.to_lowercase().starts_with("ssh://") {
        if let Ok(parsed) = url::Url::parse(s) {
            if let Some(host) = parsed.host_str() {
                let mut repo = parsed.path().trim_start_matches('/').to_string();
                if repo.ends_with(".git") {
                    repo.truncate(repo.len() - 4);
                }
                return format!("https://{host}/{repo}");
            }
        }
    }
    s.to_string()
}

fn shannon_entropy(s: &str) -> f64 {
    let n = s.chars().count();
    if n == 0 {
        return 0.0;
    }
    let mut counts: HashMap<char, usize> = HashMap::new();
    for ch in s.chars() {
        *counts.entry(ch).or_insert(0) += 1;
    }
    let nf = n as f64;
    counts
        .values()
        .map(|&c| {
            let p = c as f64 / nf;
            -p * p.log2()
        })
        .sum()
}

pub fn looks_like_password_or_secret(text: &str, from_browser: bool) -> bool {
    let s = text.trim();
    if s.is_empty() {
        return false;
    }
    for pat in EXPLICIT_SECRET_PATTERNS.iter() {
        if pat.is_match(s) {
            return true;
        }
    }

    let char_len = s.chars().count();
    if !(8..=64).contains(&char_len) || s.chars().any(|c| c.is_whitespace()) {
        return false;
    }

    if s.contains("://")
        || s.starts_with('/')
        || s.starts_with("~/")
        || s.starts_with("./")
        || s.starts_with("../")
        || parse_color_hex(s).is_some()
    {
        return false;
    }
    if HEX_OR_UUID_RE.is_match(s)
        || SIMPLE_EMAIL_RE.is_match(s)
        || VERSION_RE.is_match(s)
        || SSH_SCP_URL_RE.is_match(s)
        || DOMAIN_OR_HOST_PATH_RE.is_match(s)
        || DOCKER_TAG_RE.is_match(s)
        || ISO_DATETIME_RE.is_match(s)
    {
        return false;
    }
    if REPO_OR_RELPATH_RE.is_match(s) {
        let low = s.to_lowercase();
        if KNOWN_BENIGN_EXTS.iter().any(|ext| low.ends_with(ext)) || s.starts_with('@') {
            return false;
        }
        let chars: Vec<char> = s.chars().collect();
        let seg_transitions = chars
            .windows(2)
            .filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit())
            .count();
        if seg_transitions <= 2 {
            return false;
        }
    }
    if ["()", "[]", "{}", "->", "=>", "::", "==", "!=", ";"]
        .iter()
        .any(|tok| s.contains(tok))
    {
        return false;
    }
    if s.matches('/').count() >= 2 {
        return false;
    }

    let has_upper = s.chars().any(|c| c.is_uppercase());
    let has_lower = s.chars().any(|c| c.is_lowercase());
    let has_digit = s.chars().any(|c| c.is_ascii_digit());
    let has_symbol = s.chars().any(|c| !c.is_alphanumeric());
    let classes =
        (has_upper as u8) + (has_lower as u8) + (has_digit as u8) + (has_symbol as u8);
    if classes < 3 {
        return false;
    }

    let entropy = shannon_entropy(s);
    if classes == 4 && char_len >= 10 && entropy >= 3.2 {
        return true;
    }

    if from_browser && char_len >= 12 && entropy >= 3.5 {
        if has_symbol
            && s.chars()
                .any(|c| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.'))
        {
            return true;
        }
        if has_upper && has_lower && has_digit {
            let chars: Vec<char> = s.chars().collect();
            let transitions = chars
                .windows(2)
                .filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit())
                .count();
            if transitions >= 3 {
                return true;
            }
        }
    }
    false
}

pub fn parse_color_hex(text: &str) -> Option<String> {
    let s = text.trim();
    if s.is_empty() || s.len() > 48 {
        return None;
    }
    if HEX_COLOR_RE.is_match(s) {
        let body = &s[1..];
        if body.len() == 3 || body.len() == 4 {
            let bs: Vec<char> = body.chars().collect();
            return Some(
                format!(
                    "#{0}{0}{1}{1}{2}{2}",
                    bs[0], bs[1], bs[2]
                )
                .to_uppercase(),
            );
        }
        return Some(format!("#{}", &body[..6]).to_uppercase());
    }
    if let Some(caps) = RGB_COLOR_RE.captures(s) {
        let r: u16 = caps[1].parse().ok()?;
        let g: u16 = caps[2].parse().ok()?;
        let b: u16 = caps[3].parse().ok()?;
        if r <= 255 && g <= 255 && b <= 255 {
            return Some(format!("#{r:02X}{g:02X}{b:02X}"));
        }
    }
    if let Some(caps) = HSL_COLOR_RE.captures(s) {
        let h: u16 = caps[1].parse().ok()?;
        let sat: u16 = caps[2].parse().ok()?;
        let light: u16 = caps[3].parse().ok()?;
        if h <= 360 && sat <= 100 && light <= 100 {
            let (r, g, b) = hsl_to_rgb(h as f64 / 360.0, sat as f64 / 100.0, light as f64 / 100.0);
            return Some(format!("#{r:02X}{g:02X}{b:02X}"));
        }
    }
    None
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue2rgb = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let r = (hue2rgb(h + 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (hue2rgb(h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue2rgb(h - 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    (r, g, b)
}

pub fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = crate::config::home_dir();
        return home.join(rest).to_string_lossy().to_string();
    }
    path.to_string()
}

pub fn classify_text(text: &str) -> &'static str {
    let stripped = text.trim();
    if stripped.is_empty() {
        return "text";
    }
    if parse_color_hex(stripped).is_some() {
        return "color";
    }
    let lines: Vec<&str> = stripped.lines().collect();
    if lines.len() == 1 {
        if URL_RE.is_match(stripped) || SSH_SCP_URL_RE.is_match(stripped) {
            return "url";
        }
        if FILE_URI_RE.is_match(stripped) {
            return "file";
        }
        if (stripped.starts_with('/') || stripped.starts_with("~/"))
            && !stripped.contains(' ')
            && stripped.len() < 260
        {
            let expanded = expand_tilde(stripped);
            if Path::new(&expanded).exists() {
                return "file";
            }
        }
    }

    let non_empty: Vec<&str> = lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if !non_empty.is_empty() && non_empty.iter().all(|l| FILE_URI_RE.is_match(l)) {
        return "file";
    }

    let mut code_score = 0;
    for (idx, pat) in CODE_PATTERNS.iter().enumerate() {
        if pat.is_match(stripped) {
            code_score += 1;
            if idx == 1 {
                return "code";
            }
        }
    }
    if code_score >= 1
        && (lines.len() >= 2
            || ["(", "{", ";", "|", "&&", "==", "->"]
                .iter()
                .any(|tok| stripped.contains(tok)))
    {
        return "code";
    }
    if lines.len() >= 3 {
        let indented = lines
            .iter()
            .filter(|ln| ln.starts_with("  ") || ln.starts_with('\t'))
            .count();
        if indented >= 2
            && ["{", "}", ";", "():", "=>", "def ", "return "]
                .iter()
                .any(|tok| stripped.contains(tok))
        {
            return "code";
        }
    }
    "text"
}

pub fn make_preview(text: &str, max_lines: usize, max_chars: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return String::new();
    }
    let mut clipped = Vec::with_capacity(max_lines.min(lines.len()));
    for line in lines.iter().take(max_lines) {
        let cleaned = line.trim_end();
        if cleaned.chars().count() > 100 {
            let mut s: String = cleaned.chars().take(97).collect();
            s.push_str("...");
            clipped.push(s);
        } else {
            clipped.push(cleaned.to_string());
        }
    }
    let mut preview = clipped.join("\n");
    if preview.chars().count() > max_chars {
        let mut s: String = preview.chars().take(max_chars.saturating_sub(3)).collect();
        s.push_str("...");
        preview = s;
    } else if lines.len() > max_lines {
        preview.push_str(" …");
    }
    preview
}

pub fn format_size(num_bytes: u64) -> String {
    if num_bytes < 1024 {
        format!("{num_bytes} B")
    } else if num_bytes < 1024 * 1024 {
        format!("{:.1} KB", num_bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", num_bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn format_relative_time(timestamp: f64, now: f64) -> String {
    let delta = ((now - timestamp).max(0.0)) as u64;
    if delta < 5 {
        "just now".to_string()
    } else if delta < 60 {
        format!("{delta}s ago")
    } else if delta < 3600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86400 {
        format!("{}h ago", delta / 3600)
    } else if delta < 86400 * 30 {
        format!("{}d ago", delta / 86400)
    } else {
        format!("{}mo ago", delta / (86400 * 30))
    }
}

pub fn format_dump_text(
    items: &[ClipboardItem],
    separator: &str,
    order: &str,
) -> (String, usize) {
    let mut text_items: Vec<&ClipboardItem> = items
        .iter()
        .filter(|it| it.item_type != "image" && it.text_content.is_some())
        .collect();
    if order == "oldest_first" {
        text_items.sort_by(|a, b| {
            a.updated_at
                .partial_cmp(&b.updated_at)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.id.cmp(&b.id))
        });
    } else {
        text_items.sort_by(|a, b| {
            b.updated_at
                .partial_cmp(&a.updated_at)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.id.cmp(&a.id))
        });
    }
    let count = text_items.len();
    let joined = text_items
        .into_iter()
        .filter_map(|it| it.text_content.as_deref())
        .collect::<Vec<_>>()
        .join(separator);
    (joined, count)
}

pub fn transform_text(text: &str, mode: &str) -> (Option<String>, String) {
    match mode {
        "strip_single_line" => {
            let joined = text
                .lines()
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let collapsed = joined.split_whitespace().collect::<Vec<_>>().join(" ");
            (Some(collapsed), "Trimmed to single line".to_string())
        }
        "strip_trim" => {
            let out = text
                .lines()
                .map(|ln| ln.trim())
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string();
            (Some(out), "Trimmed whitespace".to_string())
        }
        "upper" => (Some(text.to_uppercase()), "Converted to UPPERCASE".to_string()),
        "lower" => (Some(text.to_lowercase()), "Converted to lowercase".to_string()),
        "pretty_json" => match serde_json::from_str::<serde_json::Value>(text) {
            Ok(val) => match serde_json::to_string_pretty(&val) {
                Ok(pretty) => (Some(pretty), "Pretty-printed JSON".to_string()),
                Err(e) => (None, format!("Invalid JSON: {}", &e.to_string().chars().take(42).collect::<String>())),
            },
            Err(e) => (
                None,
                format!(
                    "Invalid JSON: {}",
                    e.to_string().chars().take(42).collect::<String>()
                ),
            ),
        },
        "minify_json" => match serde_json::from_str::<serde_json::Value>(text) {
            Ok(val) => match serde_json::to_string(&val) {
                Ok(min) => (Some(min), "Minified JSON".to_string()),
                Err(e) => (None, format!("Invalid JSON: {}", &e.to_string().chars().take(42).collect::<String>())),
            },
            Err(e) => (
                None,
                format!(
                    "Invalid JSON: {}",
                    e.to_string().chars().take(42).collect::<String>()
                ),
            ),
        },
        "url_decode" => {
            let dec = percent_decode_str(text).decode_utf8_lossy().to_string();
            (Some(dec), "URL-decoded".to_string())
        }
        "url_encode" => {
            let enc = utf8_percent_encode(text.trim(), NON_ALPHANUMERIC).to_string();
            (Some(enc), "URL-encoded".to_string())
        }
        "base64_decode" => {
            let mut raw: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            let pad = (4 - (raw.len() % 4)) % 4;
            for _ in 0..pad {
                raw.push('=');
            }
            match B64_STANDARD
                .decode(raw.as_bytes())
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
            {
                Some(dec) => (Some(dec), "Base64-decoded".to_string()),
                None => (None, "Not valid UTF-8 Base64".to_string()),
            }
        }
        "base64_encode" => {
            let enc = B64_STANDARD.encode(text.as_bytes());
            (Some(enc), "Base64-encoded".to_string())
        }
        _ => (None, format!("Unknown transform: {mode}")),
    }
}
