//! Async worker-pool media loader for Twemoji 72x72 PNGs & keyless/API GIF search with 50 MB LRU disk cache.

use once_cell::sync::Lazy;
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use regex::Regex;
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha256;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use crate::config::{get_emoji_cache_dir, get_gif_cache_dir, GifRecord};
use crate::expressions_data::emoji_to_twemoji_codepoint;

const USER_AGENT: &str = "ClipFloat/4.0 (Linux Clipboard Manager)";
const WEB_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

static GIPHY_ID_TITLE_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#""id":"([A-Za-z0-9]{8,24})"[^\n]{0,650}?"title":"([^"]{1,80})""#).unwrap()
});
static GIPHY_IMG_ALT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r#"https://media\d?\.giphy\.com/media/(?:[^/"\\]+/)?([A-Za-z0-9]{8,24})/(?:200w?|giphy)\.(?:gif|webp)"[^>]*?alt="([^"]*)""#,
    )
    .unwrap()
});
static KLIPY_TITLE_GIF_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#""title":"([^"]{1,64})"[^\n]{0,1200}?"(https://static\.klipy\.com/[^"]+\.gif)""#)
        .unwrap()
});
static SLUG_CLEAN_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-zA-Z0-9\s-]").unwrap());

const DISCOVER_TOPICS: &[&str] = &[
    "reactions",
    "memes",
    "funny-cat",
    "coding",
    "applause",
    "mind-blown",
    "celebrate",
    "anime",
];

fn html_unescape_basic(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

pub fn https_agent(timeout_secs: u64) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new().timeout(Duration::from_secs(timeout_secs));
    if let Ok(connector) = native_tls::TlsConnector::new() {
        builder = builder.tls_connector(Arc::new(connector));
    }
    builder.build()
}

pub fn http_get_bytes(url: &str, timeout_secs: u64, web_ua: bool, max_bytes: usize) -> Option<Vec<u8>> {
    let ua = if web_ua { WEB_USER_AGENT } else { USER_AGENT };
    let agent = https_agent(timeout_secs);
    let resp = agent
        .get(url)
        .set("User-Agent", ua)
        .set("Accept-Language", "en-US,en;q=0.9")
        .call()
        .ok()?;
    if resp.status() != 200 {
        return None;
    }
    if let Some(cl) = resp.header("Content-Length").and_then(|s| s.parse::<usize>().ok()) {
        if cl > max_bytes {
            return None;
        }
    }
    let mut reader = resp.into_reader().take((max_bytes + 1) as u64);
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf).ok()?;
    if buf.len() > max_bytes {
        return None;
    }
    Some(buf)
}

fn slugify_query(query: &str) -> String {
    let lowered = query.trim().to_lowercase();
    let cleaned = SLUG_CLEAN_RE.replace_all(&lowered, " ");
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    if parts.is_empty() {
        String::new()
    } else {
        utf8_percent_encode(&parts.join("-"), NON_ALPHANUMERIC)
            .to_string()
            .replace("%2D", "-")
    }
}

pub fn parse_giphy_public_html(raw_html: &str, query_tags: &str) -> Vec<GifRecord> {
    let text = raw_html.replace(r#"\""#, "\"");
    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    for caps in GIPHY_ID_TITLE_RE.captures_iter(&text) {
        let gid = caps[1].to_string();
        if !seen.insert(gid.clone()) {
            continue;
        }
        let title = html_unescape_basic(&caps[2]).trim().to_string();
        let clean = if title.is_empty() {
            "GIF".to_string()
        } else {
            title.chars().take(38).collect()
        };
        entries.push(GifRecord {
            id: format!("gpub-{gid}"),
            title: clean,
            preview_url: format!("https://media.giphy.com/media/{gid}/200w.gif"),
            full_url: format!("https://media.giphy.com/media/{gid}/giphy.gif"),
            tags: query_tags.to_string(),
        });
    }

    if entries.len() < 5 {
        for caps in GIPHY_IMG_ALT_RE.captures_iter(&text) {
            let gid = caps[1].to_string();
            if !seen.insert(gid.clone()) {
                continue;
            }
            let alt = html_unescape_basic(&caps[2]).trim().to_string();
            let clean = if alt.is_empty() {
                "GIF".to_string()
            } else {
                alt.chars().take(38).collect()
            };
            entries.push(GifRecord {
                id: format!("gpub-{gid}"),
                title: clean,
                preview_url: format!("https://media.giphy.com/media/{gid}/200w.gif"),
                full_url: format!("https://media.giphy.com/media/{gid}/giphy.gif"),
                tags: query_tags.to_string(),
            });
        }
    }
    entries
}

pub fn parse_klipy_public_html(raw_html: &str, query_tags: &str) -> Vec<GifRecord> {
    let text = raw_html.replace(r#"\""#, "\"");
    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    for caps in KLIPY_TITLE_GIF_RE.captures_iter(&text) {
        let gif_url = caps[2].to_string();
        if !seen.insert(gif_url.clone()) {
            continue;
        }
        let title = html_unescape_basic(&caps[1]).trim().to_string();
        let clean = if title.is_empty() {
            "GIF".to_string()
        } else {
            title.chars().take(38).collect()
        };
        let mut h = Sha1::new();
        h.update(gif_url.as_bytes());
        let dig = h.finalize();
        let id_hex: String = dig.iter().take(6).map(|b| format!("{b:02x}")).collect();
        entries.push(GifRecord {
            id: format!("kpub-{id_hex}"),
            title: clean,
            preview_url: gif_url.clone(),
            full_url: gif_url,
            tags: query_tags.to_string(),
        });
    }
    entries
}

pub fn search_public_gifs(query: &str, page: usize) -> (Vec<GifRecord>, bool, Option<String>) {
    let q = query.trim();
    let slug = slugify_query(q);
    if !slug.is_empty() {
        let k_query = utf8_percent_encode(q, NON_ALPHANUMERIC).to_string();
        if page == 0 {
            let mut entries = http_get_bytes(
                &format!("https://giphy.com/search/{slug}"),
                9,
                true,
                10 * 1024 * 1024,
            )
            .map(|raw| parse_giphy_public_html(&String::from_utf8_lossy(&raw), q))
            .unwrap_or_default();
            if entries.is_empty() {
                entries = http_get_bytes(
                    &format!("https://klipy.com/search/{k_query}"),
                    9,
                    true,
                    10 * 1024 * 1024,
                )
                .map(|raw| parse_klipy_public_html(&String::from_utf8_lossy(&raw), q))
                .unwrap_or_default();
            }
            if entries.is_empty() {
                return (
                    Vec::new(),
                    false,
                    Some("No GIFs found (check connection or try another term)".to_string()),
                );
            }
            return (entries, true, None);
        }
        if page == 1 {
            let mut entries = http_get_bytes(
                &format!("https://klipy.com/search/{k_query}"),
                9,
                true,
                10 * 1024 * 1024,
            )
            .map(|raw| parse_klipy_public_html(&String::from_utf8_lossy(&raw), q))
            .unwrap_or_default();
            if entries.is_empty() {
                entries = http_get_bytes(
                    &format!("https://giphy.com/search/{slug}-gif"),
                    9,
                    true,
                    10 * 1024 * 1024,
                )
                .map(|raw| parse_giphy_public_html(&String::from_utf8_lossy(&raw), q))
                .unwrap_or_default();
            }
            return (entries, true, None);
        }
        let suffixes = ["reaction", "meme", "funny"];
        let s_idx = page - 2;
        if s_idx < suffixes.len() {
            let ext_slug = format!("{slug}-{}", suffixes[s_idx]);
            let entries = http_get_bytes(
                &format!("https://giphy.com/search/{ext_slug}"),
                9,
                true,
                10 * 1024 * 1024,
            )
            .map(|raw| parse_giphy_public_html(&String::from_utf8_lossy(&raw), q))
            .unwrap_or_default();
            return (entries, s_idx + 1 < suffixes.len(), None);
        }
        return (Vec::new(), false, None);
    }

    if page == 0 {
        let entries = http_get_bytes(
            "https://giphy.com/trending-gifs",
            9,
            true,
            10 * 1024 * 1024,
        )
        .map(|raw| parse_giphy_public_html(&String::from_utf8_lossy(&raw), "trending"))
        .unwrap_or_default();
        return (entries, true, None);
    }
    let t_idx = page - 1;
    if t_idx < DISCOVER_TOPICS.len() {
        let topic = DISCOVER_TOPICS[t_idx];
        let entries = if t_idx % 2 == 0 {
            http_get_bytes(
                &format!("https://giphy.com/search/{topic}"),
                9,
                true,
                10 * 1024 * 1024,
            )
            .map(|raw| parse_giphy_public_html(&String::from_utf8_lossy(&raw), topic))
            .unwrap_or_default()
        } else {
            http_get_bytes(
                &format!("https://klipy.com/search/{topic}"),
                9,
                true,
                10 * 1024 * 1024,
            )
            .map(|raw| parse_klipy_public_html(&String::from_utf8_lossy(&raw), topic))
            .unwrap_or_default()
        };
        return (entries, t_idx + 1 < DISCOVER_TOPICS.len(), None);
    }
    (Vec::new(), false, None)
}

pub fn search_remote_gifs(
    provider: &str,
    api_key: &str,
    query: &str,
    limit: usize,
    page: usize,
    cursor: &str,
) -> (Vec<GifRecord>, String, bool, Option<String>) {
    let key = api_key.trim();
    if key.is_empty() {
        let (entries, has_more, err) = search_public_gifs(query, page);
        return (entries, (page + 1).to_string(), has_more, err);
    }
    let q = query.trim();
    if provider == "giphy" {
        let offset = cursor.parse::<usize>().unwrap_or(page * limit);
        let url = if q.is_empty() {
            format!(
                "https://api.giphy.com/v1/gifs/trending?api_key={}&limit={limit}&offset={offset}&rating=pg-13",
                utf8_percent_encode(key, NON_ALPHANUMERIC)
            )
        } else {
            format!(
                "https://api.giphy.com/v1/gifs/search?api_key={}&q={}&limit={limit}&offset={offset}&rating=pg-13",
                utf8_percent_encode(key, NON_ALPHANUMERIC),
                utf8_percent_encode(q, NON_ALPHANUMERIC)
            )
        };
        let Some(raw) = http_get_bytes(&url, 8, false, 10 * 1024 * 1024) else {
            return (
                Vec::new(),
                String::new(),
                false,
                Some("GIPHY request failed (check API key or network)".to_string()),
            );
        };
        let Ok(data) = serde_json::from_slice::<serde_json::Value>(&raw) else {
            return (Vec::new(), String::new(), false, Some("Invalid GIPHY JSON".to_string()));
        };
        let mut out = Vec::new();
        if let Some(arr) = data.get("data").and_then(|v| v.as_array()) {
            for item in arr {
                let imgs = &item["images"];
                let prev = imgs["fixed_width_small"]["url"]
                    .as_str()
                    .or_else(|| imgs["fixed_width"]["url"].as_str())
                    .or_else(|| imgs["original"]["url"].as_str())
                    .unwrap_or("");
                let full = imgs["original"]["url"].as_str().unwrap_or(prev);
                if !prev.is_empty() && !full.is_empty() {
                    let title = item["title"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("GIF")
                        .chars()
                        .take(40)
                        .collect();
                    out.push(GifRecord {
                        id: item["id"].as_str().unwrap_or(full).to_string(),
                        title,
                        preview_url: prev.to_string(),
                        full_url: full.to_string(),
                        tags: q.to_string(),
                    });
                }
            }
        }
        let next_off = offset + out.len();
        let total = data["pagination"]["total_count"].as_u64().unwrap_or(0) as usize;
        let has_more = !out.is_empty() && (total == 0 || next_off < total);
        return (out, next_off.to_string(), has_more, None);
    }

    // Default: KLIPY v2
    let endpoint = if q.is_empty() { "featured" } else { "search" };
    let mut url = format!(
        "https://api.klipy.com/v2/{endpoint}?key={}&limit={limit}&contentfilter=low",
        utf8_percent_encode(key, NON_ALPHANUMERIC)
    );
    if !q.is_empty() {
        url.push_str(&format!("&q={}", utf8_percent_encode(q, NON_ALPHANUMERIC)));
    }
    if !cursor.is_empty() {
        url.push_str(&format!("&pos={}", utf8_percent_encode(cursor, NON_ALPHANUMERIC)));
    }
    let Some(raw) = http_get_bytes(&url, 8, false, 10 * 1024 * 1024) else {
        return (
            Vec::new(),
            String::new(),
            false,
            Some("KLIPY request failed (check API key or network)".to_string()),
        );
    };
    let Ok(data) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return (Vec::new(), String::new(), false, Some("Invalid KLIPY JSON".to_string()));
    };
    let mut out = Vec::new();
    if let Some(arr) = data.get("results").and_then(|v| v.as_array()) {
        for item in arr {
            let fmts = &item["media_formats"];
            let prev_obj = fmts
                .get("tinygif")
                .or_else(|| fmts.get("mediumgif"))
                .or_else(|| fmts.get("gif"));
            let full_obj = fmts
                .get("gif")
                .or_else(|| fmts.get("mediumgif"))
                .or(prev_obj);
            let prev = prev_obj.and_then(|v| v["url"].as_str()).unwrap_or("");
            let full = full_obj.and_then(|v| v["url"].as_str()).unwrap_or(prev);
            if !prev.is_empty() && !full.is_empty() {
                let tags = item["tags"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let title = item["title"]
                    .as_str()
                    .or_else(|| item["content_description"].as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("GIF")
                    .chars()
                    .take(40)
                    .collect();
                out.push(GifRecord {
                    id: item["id"].as_str().unwrap_or(full).to_string(),
                    title,
                    preview_url: prev.to_string(),
                    full_url: full.to_string(),
                    tags,
                });
            }
        }
    }
    let next_pos = data["next"].as_str().unwrap_or("").to_string();
    let has_more = !next_pos.is_empty() && !out.is_empty();
    (out, next_pos, has_more, None)
}

#[derive(Debug, Clone)]
pub enum MediaEvent {
    EmojiReady {
        emoji: String,
        path: PathBuf,
    },
    GifFileReady {
        url: String,
        path: PathBuf,
    },
    GifSearchPageReady {
        request_id: u64,
        page: usize,
        results: Vec<GifRecord>,
        next_cursor: String,
        has_more: bool,
        error: String,
    },
}

enum Job {
    Emoji(String),
    Gif(String),
    GifSearch {
        request_id: u64,
        provider: String,
        api_key: String,
        query: String,
        page: usize,
        cursor: String,
        limit: usize,
    },
}

struct MediaInner {
    emoji_dir: PathBuf,
    gif_dir: PathBuf,
    max_gif_cache_bytes: AtomicU64,
    stopped: AtomicBool,
    inflight_emoji: Mutex<HashSet<String>>,
    inflight_gif: Mutex<HashSet<String>>,
    prune_lock: Mutex<()>,
    event_tx: Mutex<mpsc::Sender<MediaEvent>>,
}

#[derive(Clone)]
pub struct MediaLoader {
    inner: Arc<MediaInner>,
    job_tx: Arc<Mutex<Option<mpsc::Sender<Job>>>>,
    event_rx: Arc<Mutex<mpsc::Receiver<MediaEvent>>>,
}

impl MediaLoader {
    pub fn new(max_gif_cache_mb: f64) -> Self {
        let emoji_dir = get_emoji_cache_dir();
        let gif_dir = get_gif_cache_dir();
        let cap = ((max_gif_cache_mb.max(10.0)) * 1024.0 * 1024.0) as u64;
        let (event_tx, event_rx) = mpsc::channel();
        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let job_rx = Arc::new(Mutex::new(job_rx));

        let inner = Arc::new(MediaInner {
            emoji_dir,
            gif_dir,
            max_gif_cache_bytes: AtomicU64::new(cap),
            stopped: AtomicBool::new(false),
            inflight_emoji: Mutex::new(HashSet::new()),
            inflight_gif: Mutex::new(HashSet::new()),
            prune_lock: Mutex::new(()),
            event_tx: Mutex::new(event_tx),
        });

        for idx in 0..6 {
            let rx_clone = Arc::clone(&job_rx);
            let inner_clone = Arc::clone(&inner);
            let _ = thread::Builder::new()
                .name(format!("clipfloat-media-{idx}"))
                .spawn(move || loop {
                    let job = {
                        let guard = rx_clone.lock().unwrap();
                        guard.recv()
                    };
                    match job {
                        Ok(j) => {
                            if inner_clone.stopped.load(Ordering::Relaxed) {
                                break;
                            }
                            Self::execute_job(&inner_clone, j);
                        }
                        Err(_) => break,
                    }
                });
        }

        let loader = Self {
            inner,
            job_tx: Arc::new(Mutex::new(Some(job_tx))),
            event_rx: Arc::new(Mutex::new(event_rx)),
        };
        loader.prune_gif_cache();
        loader
    }

    pub fn drain_events(&self) -> Vec<MediaEvent> {
        let mut out = Vec::new();
        if let Ok(rx) = self.event_rx.lock() {
            while let Ok(ev) = rx.try_recv() {
                out.push(ev);
            }
        }
        out
    }

    pub fn set_gif_cache_limit_mb(&self, mb: f64) {
        let cap = ((mb.max(10.0)) * 1024.0 * 1024.0) as u64;
        self.inner.max_gif_cache_bytes.store(cap, Ordering::Relaxed);
        self.prune_gif_cache();
    }

    pub fn gif_cache_bytes(&self) -> u64 {
        let mut total = 0u64;
        if let Ok(entries) = fs::read_dir(&self.inner.gif_dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("gif") {
                    if let Ok(md) = p.metadata() {
                        total += md.len();
                    }
                }
            }
        }
        total
    }

    pub fn shutdown(&self) {
        self.inner.stopped.store(true, Ordering::Relaxed);
        if let Ok(mut tx) = self.job_tx.lock() {
            *tx = None;
        }
    }

    pub fn get_cached_emoji_path(&self, emoji: &str) -> Option<PathBuf> {
        let cp = emoji_to_twemoji_codepoint(emoji);
        let p = self.inner.emoji_dir.join(format!("{cp}.png"));
        if p.is_file() && p.metadata().map(|m| m.len() > 100).unwrap_or(false) {
            Some(p)
        } else {
            None
        }
    }

    pub fn request_emoji(&self, emoji: &str) -> Option<PathBuf> {
        if let Some(p) = self.get_cached_emoji_path(emoji) {
            return Some(p);
        }
        if self.inner.stopped.load(Ordering::Relaxed) {
            return None;
        }
        {
            let mut inf = self.inner.inflight_emoji.lock().unwrap();
            if !inf.insert(emoji.to_string()) {
                return None;
            }
        }
        if let Ok(guard) = self.job_tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send(Job::Emoji(emoji.to_string()));
            }
        }
        None
    }

    fn gif_cache_path(gif_dir: &Path, url: &str) -> PathBuf {
        let mut h = Sha256::new();
        h.update(url.as_bytes());
        let dig = h.finalize();
        let hex: String = dig.iter().take(12).map(|b| format!("{b:02x}")).collect();
        gif_dir.join(format!("{hex}.gif"))
    }

    pub fn get_cached_gif_path(&self, url: &str) -> Option<PathBuf> {
        if url.is_empty() {
            return None;
        }
        if let Some(rest) = url.strip_prefix("file://") {
            let decoded = percent_decode_str(rest).decode_utf8_lossy().to_string();
            let p = PathBuf::from(decoded);
            return if p.is_file() { Some(p) } else { None };
        }
        if url.starts_with('/') {
            let p = PathBuf::from(url);
            return if p.is_file() { Some(p) } else { None };
        }
        let p = Self::gif_cache_path(&self.inner.gif_dir, url);
        if p.is_file() && p.metadata().map(|m| m.len() > 100).unwrap_or(false) {
            // Touch mtime for LRU ordering
            let _ = touch_file(&p);
            Some(p)
        } else {
            None
        }
    }

    pub fn request_gif_file(&self, url: &str) -> Option<PathBuf> {
        if let Some(p) = self.get_cached_gif_path(url) {
            return Some(p);
        }
        if self.inner.stopped.load(Ordering::Relaxed)
            || !(url.starts_with("http://") || url.starts_with("https://"))
        {
            return None;
        }
        {
            let mut inf = self.inner.inflight_gif.lock().unwrap();
            if !inf.insert(url.to_string()) {
                return None;
            }
        }
        if let Ok(guard) = self.job_tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send(Job::Gif(url.to_string()));
            }
        }
        None
    }

    pub fn request_gif_search(
        &self,
        request_id: u64,
        provider: &str,
        api_key: &str,
        query: &str,
        page: usize,
        cursor: &str,
        limit: usize,
    ) {
        if self.inner.stopped.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(guard) = self.job_tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send(Job::GifSearch {
                    request_id,
                    provider: provider.to_string(),
                    api_key: api_key.to_string(),
                    query: query.to_string(),
                    page,
                    cursor: cursor.to_string(),
                    limit,
                });
            }
        }
    }

    pub fn prune_gif_cache(&self) {
        Self::prune_gif_cache_inner(&self.inner);
    }

    fn prune_gif_cache_inner(inner: &MediaInner) {
        let _guard = inner.prune_lock.lock().unwrap();
        let cap = inner.max_gif_cache_bytes.load(Ordering::Relaxed);
        let mut stats: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let mut total = 0u64;
        let Ok(entries) = fs::read_dir(&inner.gif_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let ext = p.extension().and_then(|s| s.to_str());
            if ext == Some("tmp") {
                if let Ok(md) = p.metadata() {
                    if let Ok(mt) = md.modified() {
                        if SystemTime::now()
                            .duration_since(mt)
                            .unwrap_or_default()
                            .as_secs()
                            > 60
                        {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
                continue;
            }
            if ext == Some("gif") {
                if let Ok(md) = p.metadata() {
                    let sz = md.len();
                    let mt = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    total += sz;
                    stats.push((mt, sz, p));
                }
            }
        }
        if total <= cap {
            return;
        }
        stats.sort_by_key(|(mt, _, _)| *mt);
        let target = (cap as f64 * 0.85) as u64;
        for (_, sz, p) in stats {
            if total <= target {
                break;
            }
            if fs::remove_file(&p).is_ok() {
                total = total.saturating_sub(sz);
            }
        }
    }

    fn execute_job(inner: &MediaInner, job: Job) {
        match job {
            Job::Emoji(emoji) => {
                let cp = emoji_to_twemoji_codepoint(&emoji);
                let url = format!("https://cdn.jsdelivr.net/gh/jdecked/twemoji@latest/assets/72x72/{cp}.png");
                let dest = inner.emoji_dir.join(format!("{cp}.png"));
                if !inner.stopped.load(Ordering::Relaxed) {
                    if let Some(data) = http_get_bytes(&url, 6, false, 512 * 1024) {
                        if data.starts_with(b"\x89PNG") {
                            let tmp = inner
                                .emoji_dir
                                .join(format!(".{cp}.{}.tmp", std::process::id()));
                            if fs::write(&tmp, &data).is_ok() && fs::rename(&tmp, &dest).is_ok() {
                                if !inner.stopped.load(Ordering::Relaxed) {
                                    if let Ok(tx) = inner.event_tx.lock() {
                                        let _ = tx.send(MediaEvent::EmojiReady {
                                            emoji: emoji.clone(),
                                            path: dest,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                inner.inflight_emoji.lock().unwrap().remove(&emoji);
            }
            Job::Gif(url) => {
                let dest = Self::gif_cache_path(&inner.gif_dir, &url);
                if !inner.stopped.load(Ordering::Relaxed) {
                    if let Some(data) = http_get_bytes(&url, 9, false, 10 * 1024 * 1024) {
                        if data.len() > 100 {
                            let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
                            if fs::write(&tmp, &data).is_ok() && fs::rename(&tmp, &dest).is_ok() {
                                if !inner.stopped.load(Ordering::Relaxed) {
                                    if let Ok(tx) = inner.event_tx.lock() {
                                        let _ = tx.send(MediaEvent::GifFileReady {
                                            url: url.clone(),
                                            path: dest,
                                        });
                                    }
                                }
                                Self::prune_gif_cache_inner(inner);
                            }
                        }
                    }
                }
                inner.inflight_gif.lock().unwrap().remove(&url);
            }
            Job::GifSearch {
                request_id,
                provider,
                api_key,
                query,
                page,
                cursor,
                limit,
            } => {
                if inner.stopped.load(Ordering::Relaxed) {
                    return;
                }
                let (results, next_cursor, has_more, err) =
                    search_remote_gifs(&provider, &api_key, &query, limit, page, &cursor);
                if !inner.stopped.load(Ordering::Relaxed) {
                    if let Ok(tx) = inner.event_tx.lock() {
                        let _ = tx.send(MediaEvent::GifSearchPageReady {
                            request_id,
                            page,
                            results,
                            next_cursor,
                            has_more,
                            error: err.unwrap_or_default(),
                        });
                    }
                }
            }
        }
    }
}

fn touch_file(path: &Path) -> std::io::Result<()> {
    let cpath = std::ffi::CString::new(path.to_string_lossy().as_bytes())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    unsafe {
        libc::utimensat(libc::AT_FDCWD, cpath.as_ptr(), std::ptr::null(), 0);
    }
    Ok(())
}
