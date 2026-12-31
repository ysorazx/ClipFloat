//! Embedded curated expression datasets (736 emojis, 194 kaomojis/ASCII art, 121 symbols, starter GIFs).

use once_cell::sync::Lazy;
use serde::Deserialize;

use crate::config::GifRecord;

#[derive(Debug, Deserialize)]
pub struct ExpressionsDataset {
    pub emoji_categories: Vec<(String, Vec<(String, String)>)>,
    pub kaomoji_categories: Vec<(String, Vec<(String, String)>)>,
    pub symbol_categories: Vec<(String, Vec<(String, String)>)>,
    pub starter_gifs: Vec<GifRecord>,
}

pub static EXPRESSIONS: Lazy<ExpressionsDataset> = Lazy::new(|| {
    let raw = include_str!("../assets/expressions.json");
    serde_json::from_str(raw).expect("embedded expressions.json must be valid JSON")
});

/// Convert a Unicode emoji sequence to its Twemoji lowercase hyphen-separated hex codepoint string.
/// Matches Twemoji CDN convention: strips U+FE0F when no U+200D ZWJ is present.
pub fn emoji_to_twemoji_codepoint(emoji: &str) -> String {
    let has_zwj = emoji.chars().any(|c| c == '\u{200d}');
    let mut parts: Vec<String> = Vec::new();
    for ch in emoji.chars() {
        let cp = ch as u32;
        if cp == 0xFE0F && !has_zwj {
            continue;
        }
        parts.push(format!("{cp:x}"));
    }
    parts.join("-")
}
