//! SQLite3 WAL + atomic disk blob storage for ClipFloat (100% compatible with existing history.db).

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::classifier::{classify_text, format_dump_text, make_preview};
use crate::config::{get_blobs_dir, get_db_path, ClipFloatConfig};

#[derive(Debug, Clone)]
pub struct ClipboardItem {
    pub id: i64,
    pub content_hash: String,
    pub item_type: String,
    pub text_content: Option<String>,
    pub preview_text: String,
    pub blob_path: Option<String>,
    pub mime_type: String,
    pub size_bytes: u64,
    pub image_width: u32,
    pub image_height: u32,
    pub source_app: String,
    pub pinned: bool,
    pub created_at: f64,
    pub updated_at: f64,
    pub use_count: i64,
    pub label: String,
    pub char_count: usize,
    pub line_count: usize,
}

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    content_hash TEXT NOT NULL,
    item_type TEXT NOT NULL,
    text_content TEXT,
    preview_text TEXT NOT NULL DEFAULT '',
    blob_path TEXT,
    mime_type TEXT NOT NULL DEFAULT 'text/plain',
    size_bytes INTEGER NOT NULL DEFAULT 0,
    image_width INTEGER NOT NULL DEFAULT 0,
    image_height INTEGER NOT NULL DEFAULT 0,
    source_app TEXT NOT NULL DEFAULT '',
    pinned INTEGER NOT NULL DEFAULT 0,
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL,
    use_count INTEGER NOT NULL DEFAULT 0,
    label TEXT NOT NULL DEFAULT '',
    char_count INTEGER NOT NULL DEFAULT 0,
    line_count INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_items_pinned_updated ON items(pinned DESC, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_items_updated ON items(updated_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_items_hash ON items(content_hash);
CREATE INDEX IF NOT EXISTS idx_items_type ON items(item_type);
"#;

pub fn now_unix() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn sha256_hex(prefix: &[u8], data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prefix);
    hasher.update(data);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[derive(Clone)]
pub struct ClipboardStore {
    pub db_path: PathBuf,
    pub blobs_dir: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl ClipboardStore {
    pub fn open(db_path: Option<PathBuf>, blobs_dir: Option<PathBuf>) -> rusqlite::Result<Self> {
        let db_path = db_path.unwrap_or_else(get_db_path);
        let blobs_dir = blobs_dir.unwrap_or_else(get_blobs_dir);
        if let Some(parent) = db_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::create_dir_all(&blobs_dir);

        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "PRAGMA busy_timeout=5000; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;",
        )?;
        conn.execute_batch(SCHEMA_SQL)?;
        Self::migrate_schema(&conn)?;

        let store = Self {
            db_path,
            blobs_dir,
            conn: Arc::new(Mutex::new(conn)),
        };
        store.cleanup_orphan_blobs();
        Ok(store)
    }

    fn migrate_schema(conn: &Connection) -> rusqlite::Result<()> {
        let mut stmt = conn.prepare("PRAGMA table_info(items)")?;
        let cols: HashSet<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .collect();
        let mut changed = false;
        if !cols.contains("label") {
            conn.execute("ALTER TABLE items ADD COLUMN label TEXT NOT NULL DEFAULT ''", [])?;
            changed = true;
        }
        if !cols.contains("char_count") {
            conn.execute(
                "ALTER TABLE items ADD COLUMN char_count INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
            changed = true;
        }
        if !cols.contains("line_count") {
            conn.execute(
                "ALTER TABLE items ADD COLUMN line_count INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
            changed = true;
        }
        if changed {
            conn.execute(
                "UPDATE items
                 SET char_count = LENGTH(text_content),
                     line_count = LENGTH(text_content) - LENGTH(REPLACE(text_content, char(10), '')) + 1
                 WHERE item_type != 'image' AND text_content IS NOT NULL AND char_count = 0",
                [],
            )?;
        }
        Ok(())
    }

    fn row_to_item(row: &Row<'_>) -> rusqlite::Result<ClipboardItem> {
        let text_content: Option<String> = row.get("text_content")?;
        let mut cc: i64 = row.get("char_count").unwrap_or(0);
        let mut lc: i64 = row.get("line_count").unwrap_or(1);
        if cc == 0 {
            if let Some(ref txt) = text_content {
                cc = txt.chars().count() as i64;
                lc = (txt.matches('\n').count() + 1) as i64;
            }
        }
        Ok(ClipboardItem {
            id: row.get("id")?,
            content_hash: row.get("content_hash")?,
            item_type: row.get("item_type")?,
            text_content,
            preview_text: row.get::<_, Option<String>>("preview_text")?.unwrap_or_default(),
            blob_path: row.get("blob_path")?,
            mime_type: row
                .get::<_, Option<String>>("mime_type")?
                .unwrap_or_else(|| "text/plain".to_string()),
            size_bytes: row.get::<_, i64>("size_bytes")?.max(0) as u64,
            image_width: row.get::<_, i64>("image_width")?.max(0) as u32,
            image_height: row.get::<_, i64>("image_height")?.max(0) as u32,
            source_app: row.get::<_, Option<String>>("source_app")?.unwrap_or_default(),
            pinned: row.get::<_, i64>("pinned")? != 0,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
            use_count: row.get::<_, i64>("use_count").unwrap_or(0),
            label: row.get::<_, Option<String>>("label").unwrap_or(None).unwrap_or_default(),
            char_count: cc.max(0) as usize,
            line_count: lc.max(1) as usize,
        })
    }

    pub fn resolve_blob_path(&self, item: &ClipboardItem) -> Option<PathBuf> {
        item.blob_path.as_ref().map(|b| self.blobs_dir.join(b))
    }

    fn write_blob_atomic(&self, blob_name: &str, data: &[u8]) -> std::io::Result<()> {
        let dest = self.blobs_dir.join(blob_name);
        let tmp = self
            .blobs_dir
            .join(format!(".{blob_name}.{}.tmp", std::process::id()));
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &dest)?;
        Ok(())
    }

    fn delete_blob_if_unused(&self, conn: &Connection, blob_name: Option<&str>) {
        let Some(name) = blob_name else {
            return;
        };
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM items WHERE blob_path = ?1",
                params![name],
                |r| r.get(0),
            )
            .unwrap_or(1);
        if count > 0 {
            return;
        }
        let target = self.blobs_dir.join(name);
        let _ = fs::remove_file(target);
    }

    pub fn cleanup_orphan_blobs(&self) -> usize {
        let active: HashSet<String> = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = match conn.prepare("SELECT blob_path FROM items WHERE blob_path IS NOT NULL") {
                Ok(s) => s,
                Err(_) => return 0,
            };
            stmt.query_map([], |r| r.get::<_, String>(0))
                .ok()
                .map(|rows| rows.filter_map(|r| r.ok()).collect())
                .unwrap_or_default()
        };
        let mut removed = 0;
        if let Ok(entries) = fs::read_dir(&self.blobs_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let fname = entry.file_name().to_string_lossy().to_string();
                    if !active.contains(&fname) || fname.ends_with(".tmp") {
                        if fs::remove_file(&path).is_ok() {
                            removed += 1;
                        }
                    }
                }
            }
        }
        removed
    }

    pub fn add_text(
        &self,
        text: &str,
        config: &ClipFloatConfig,
        source_app: &str,
        mime_type: &str,
        force_type: Option<&str>,
    ) -> Option<ClipboardItem> {
        if text.trim().is_empty() {
            return None;
        }
        let raw_bytes = text.as_bytes();
        let max_bytes = (config.max_item_size_mb * 1024.0 * 1024.0) as usize;
        if raw_bytes.len() > max_bytes {
            return None;
        }
        let content_hash = sha256_hex(b"text:", raw_bytes);
        let now = now_unix();

        let item_id: i64 = {
            let conn = self.conn.lock().unwrap();
            if config.deduplicate {
                let existing: Option<i64> = conn
                    .query_row(
                        "SELECT id FROM items WHERE content_hash = ?1 ORDER BY updated_at DESC LIMIT 1",
                        params![&content_hash],
                        |r| r.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten();
                if let Some(id) = existing {
                    let _ = conn.execute(
                        "UPDATE items SET updated_at = ?1, source_app = CASE WHEN ?2 != '' THEN ?2 ELSE source_app END WHERE id = ?3",
                        params![now, source_app, id],
                    );
                    drop(conn);
                    self.enforce_limits(config);
                    return self.get_item(id);
                }
            }

            let item_type = force_type.unwrap_or_else(|| classify_text(text));
            let preview = make_preview(text, 3, 240);
            let char_cnt = text.chars().count() as i64;
            let line_cnt = (text.matches('\n').count() + 1) as i64;

            if conn
                .execute(
                    "INSERT INTO items (
                        content_hash, item_type, text_content, preview_text,
                        blob_path, mime_type, size_bytes, image_width, image_height,
                        source_app, pinned, created_at, updated_at, use_count,
                        label, char_count, line_count
                    ) VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, 0, 0, ?7, 0, ?8, ?8, 0, '', ?9, ?10)",
                    params![
                        content_hash,
                        item_type,
                        text,
                        preview,
                        mime_type,
                        raw_bytes.len() as i64,
                        source_app,
                        now,
                        char_cnt,
                        line_cnt
                    ],
                )
                .is_err()
            {
                return None;
            }
            conn.last_insert_rowid()
        };

        self.enforce_limits(config);
        self.get_item(item_id)
    }

    pub fn add_image(
        &self,
        png_bytes: &[u8],
        width: u32,
        height: u32,
        config: &ClipFloatConfig,
        source_app: &str,
    ) -> Option<ClipboardItem> {
        if png_bytes.is_empty() {
            return None;
        }
        let max_bytes = (config.max_item_size_mb * 1024.0 * 1024.0) as usize;
        if png_bytes.len() > max_bytes {
            return None;
        }
        let content_hash = sha256_hex(b"img:", png_bytes);
        let now = now_unix();

        let item_id: i64 = {
            let conn = self.conn.lock().unwrap();
            if config.deduplicate {
                let existing: Option<(i64, Option<String>)> = conn
                    .query_row(
                        "SELECT id, blob_path FROM items WHERE content_hash = ?1 ORDER BY updated_at DESC LIMIT 1",
                        params![&content_hash],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .ok()
                    .flatten();
                if let Some((id, existing_blob)) = existing {
                    let blob_name =
                        existing_blob.unwrap_or_else(|| format!("{}.png", &content_hash[..24]));
                    if !self.blobs_dir.join(&blob_name).exists() {
                        let _ = self.write_blob_atomic(&blob_name, png_bytes);
                    }
                    let _ = conn.execute(
                        "UPDATE items SET updated_at = ?1, blob_path = ?2 WHERE id = ?3",
                        params![now, blob_name, id],
                    );
                    drop(conn);
                    self.enforce_limits(config);
                    return self.get_item(id);
                }
            }

            let blob_name = format!("{}.png", &content_hash[..24]);
            if self.write_blob_atomic(&blob_name, png_bytes).is_err() {
                return None;
            }
            let preview = format!("Image ({width}×{height})");

            if conn
                .execute(
                    "INSERT INTO items (
                        content_hash, item_type, text_content, preview_text,
                        blob_path, mime_type, size_bytes, image_width, image_height,
                        source_app, pinned, created_at, updated_at, use_count
                    ) VALUES (?1, 'image', NULL, ?2, ?3, 'image/png', ?4, ?5, ?6, ?7, 0, ?8, ?8, 0)",
                    params![
                        content_hash,
                        preview,
                        blob_name,
                        png_bytes.len() as i64,
                        width as i64,
                        height as i64,
                        source_app,
                        now
                    ],
                )
                .is_err()
            {
                return None;
            }
            conn.last_insert_rowid()
        };

        self.enforce_limits(config);
        self.get_item(item_id)
    }

    pub fn get_item(&self, item_id: i64) -> Option<ClipboardItem> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT * FROM items WHERE id = ?1",
            params![item_id],
            Self::row_to_item,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn get_latest_item(&self) -> Option<ClipboardItem> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT * FROM items ORDER BY updated_at DESC, id DESC LIMIT 1",
            [],
            Self::row_to_item,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn list_items(
        &self,
        category: &str,
        query: &str,
        limit: Option<usize>,
        lightweight: bool,
    ) -> Vec<ClipboardItem> {
        let mut clauses: Vec<String> = Vec::new();
        let mut bound_like: Option<String> = None;

        match category {
            "pinned" => clauses.push("pinned = 1".to_string()),
            "text" => clauses.push("item_type IN ('text', 'color', 'file')".to_string()),
            "images" => clauses.push("item_type = 'image'".to_string()),
            "code" => clauses.push("item_type = 'code'".to_string()),
            "links" => clauses.push("item_type IN ('url', 'file')".to_string()),
            _ => {}
        }

        let q = query.trim();
        if !q.is_empty() {
            let escaped = q
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            bound_like = Some(format!("%{escaped}%"));
            clauses.push(
                "(label LIKE ?1 ESCAPE '\\' OR text_content LIKE ?1 ESCAPE '\\' OR preview_text LIKE ?1 ESCAPE '\\' OR source_app LIKE ?1 ESCAPE '\\')"
                    .to_string(),
            );
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        let limit_sql = limit.map(|l| format!("LIMIT {l}")).unwrap_or_default();
        let cols_sql = if lightweight {
            "id, content_hash, item_type, \
             CASE WHEN item_type IN ('color', 'url', 'file') OR size_bytes <= 512 THEN text_content ELSE NULL END AS text_content, \
             preview_text, blob_path, mime_type, size_bytes, image_width, image_height, \
             source_app, pinned, created_at, updated_at, use_count, label, char_count, line_count"
        } else {
            "*"
        };

        let sql = format!(
            "SELECT {cols_sql} FROM items {where_sql} ORDER BY updated_at DESC, id DESC {limit_sql}"
        );
        let conn = self.conn.lock().unwrap();
        let mut stmt = match conn.prepare(&sql) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = if let Some(ref like) = bound_like {
            stmt.query_map(params![like], Self::row_to_item)
        } else {
            stmt.query_map([], Self::row_to_item)
        };
        rows.ok()
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    pub fn get_items_by_ids(&self, item_ids: &[i64]) -> Vec<ClipboardItem> {
        if item_ids.is_empty() {
            return Vec::new();
        }
        let placeholders = item_ids
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT * FROM items WHERE id IN ({placeholders}) ORDER BY updated_at DESC, id DESC"
        );
        let conn = self.conn.lock().unwrap();
        let mut stmt = match conn.prepare(&sql) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let params_refs: Vec<&dyn rusqlite::ToSql> = item_ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        stmt.query_map(params_refs.as_slice(), Self::row_to_item)
            .ok()
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    pub fn set_label(&self, item_id: i64, label: &str) -> Option<ClipboardItem> {
        let clean: String = label
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(36)
            .collect();
        {
            let conn = self.conn.lock().unwrap();
            let _ = conn.execute(
                "UPDATE items SET label = ?1 WHERE id = ?2",
                params![clean, item_id],
            );
        }
        self.get_item(item_id)
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN pinned = 0 THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN pinned = 1 THEN 1 ELSE 0 END), 0) FROM items",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?.max(0) as usize,
                    r.get::<_, i64>(1)?.max(0) as usize,
                    r.get::<_, i64>(2)?.max(0) as usize,
                ))
            },
        )
        .unwrap_or((0, 0, 0))
    }

    pub fn image_cache_bytes(&self) -> u64 {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM items WHERE item_type = 'image'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        .max(0) as u64
    }

    pub fn try_toggle_pin(&self, item_id: i64, max_pinned: i64) -> (Option<ClipboardItem>, bool) {
        let Some(item) = self.get_item(item_id) else {
            return (None, false);
        };
        if item.pinned {
            let conn = self.conn.lock().unwrap();
            let _ = conn.execute("UPDATE items SET pinned = 0 WHERE id = ?1", params![item_id]);
            drop(conn);
            return (self.get_item(item_id), false);
        }
        if max_pinned > 0 {
            let (_, _, pinned_cnt) = self.counts();
            if pinned_cnt as i64 >= max_pinned {
                return (Some(item), true);
            }
        }
        {
            let conn = self.conn.lock().unwrap();
            let _ = conn.execute("UPDATE items SET pinned = 1 WHERE id = ?1", params![item_id]);
        }
        (self.get_item(item_id), false)
    }

    pub fn toggle_pin(&self, item_id: i64, max_pinned: i64) -> Option<ClipboardItem> {
        self.try_toggle_pin(item_id, max_pinned).0
    }

    pub fn set_pinned(&self, item_ids: &[i64], pinned: bool, max_pinned: i64) -> (usize, usize) {
        if item_ids.is_empty() {
            return (0, 0);
        }
        let placeholders = item_ids
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(",");
        let params_refs: Vec<&dyn rusqlite::ToSql> = item_ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();

        if !pinned {
            let conn = self.conn.lock().unwrap();
            let sql = format!("UPDATE items SET pinned = 0 WHERE id IN ({placeholders}) AND pinned = 1");
            let changed = conn.execute(&sql, params_refs.as_slice()).unwrap_or(0);
            return (changed, 0);
        }

        let to_pin: Vec<i64> = {
            let conn = self.conn.lock().unwrap();
            let sql = format!(
                "SELECT id FROM items WHERE id IN ({placeholders}) AND pinned = 0 ORDER BY updated_at DESC, id DESC"
            );
            let mut stmt = match conn.prepare(&sql) {
                Ok(s) => s,
                Err(_) => return (0, 0),
            };
            stmt.query_map(params_refs.as_slice(), |r| r.get::<_, i64>(0))
                .ok()
                .map(|it| it.filter_map(|r| r.ok()).collect())
                .unwrap_or_default()
        };
        if to_pin.is_empty() {
            return (0, 0);
        }

        let mut skipped = 0usize;
        let mut selected = to_pin;
        if max_pinned > 0 {
            let (_, _, current_pinned) = self.counts();
            let avail = (max_pinned as usize).saturating_sub(current_pinned);
            if selected.len() > avail {
                skipped = selected.len() - avail;
                selected.truncate(avail);
            }
        }
        if selected.is_empty() {
            return (0, skipped);
        }

        let ph2 = selected
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(",");
        let p2: Vec<&dyn rusqlite::ToSql> = selected
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        let conn = self.conn.lock().unwrap();
        let changed = conn
            .execute(&format!("UPDATE items SET pinned = 1 WHERE id IN ({ph2})"), p2.as_slice())
            .unwrap_or(0);
        (changed, skipped)
    }

    pub fn update_text(
        &self,
        item_id: i64,
        new_text: &str,
        max_bytes: usize,
    ) -> Option<ClipboardItem> {
        let item = self.get_item(item_id)?;
        if item.item_type == "image" || new_text.trim().is_empty() {
            return None;
        }
        let raw = new_text.as_bytes();
        if raw.len() > max_bytes {
            return None;
        }
        let new_hash = sha256_hex(b"text:", raw);
        let new_type = classify_text(new_text);
        let preview = make_preview(new_text, 3, 240);
        let now = now_unix();
        {
            let conn = self.conn.lock().unwrap();
            let _ = conn.execute(
                "UPDATE items
                 SET text_content = ?1, preview_text = ?2, content_hash = ?3,
                     item_type = ?4, size_bytes = ?5, updated_at = ?6,
                     char_count = ?7, line_count = ?8
                 WHERE id = ?9",
                params![
                    new_text,
                    preview,
                    new_hash,
                    new_type,
                    raw.len() as i64,
                    now,
                    new_text.chars().count() as i64,
                    (new_text.matches('\n').count() + 1) as i64,
                    item_id
                ],
            );
        }
        self.get_item(item_id)
    }

    pub fn mark_used(&self, item_id: i64) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE items SET use_count = use_count + 1 WHERE id = ?1",
            params![item_id],
        );
    }

    pub fn checkpoint_wal(&self) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    pub fn delete_item(&self, item_id: i64) -> bool {
        let conn = self.conn.lock().unwrap();
        let blob: Option<Option<String>> = conn
            .query_row(
                "SELECT blob_path FROM items WHERE id = ?1",
                params![item_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        let Some(blob_opt) = blob else {
            return false;
        };
        let _ = conn.execute("DELETE FROM items WHERE id = ?1", params![item_id]);
        self.delete_blob_if_unused(&conn, blob_opt.as_deref());
        true
    }

    pub fn delete_items(&self, item_ids: &[i64]) -> usize {
        if item_ids.is_empty() {
            return 0;
        }
        let placeholders = item_ids
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(",");
        let params_refs: Vec<&dyn rusqlite::ToSql> = item_ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        let conn = self.conn.lock().unwrap();
        let blobs: Vec<String> = conn
            .prepare(&format!(
                "SELECT blob_path FROM items WHERE id IN ({placeholders}) AND blob_path IS NOT NULL"
            ))
            .ok()
            .and_then(|mut s| {
                s.query_map(params_refs.as_slice(), |r| r.get::<_, String>(0))
                    .ok()
                    .map(|it| it.filter_map(|r| r.ok()).collect())
            })
            .unwrap_or_default();
        let deleted = conn
            .execute(
                &format!("DELETE FROM items WHERE id IN ({placeholders})"),
                params_refs.as_slice(),
            )
            .unwrap_or(0);
        for b in &blobs {
            self.delete_blob_if_unused(&conn, Some(b.as_str()));
        }
        if deleted >= 20 {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
        deleted
    }

    pub fn clear_unpinned(&self) -> usize {
        let conn = self.conn.lock().unwrap();
        let blobs: Vec<String> = conn
            .prepare("SELECT blob_path FROM items WHERE pinned = 0 AND blob_path IS NOT NULL")
            .ok()
            .and_then(|mut s| {
                s.query_map([], |r| r.get::<_, String>(0))
                    .ok()
                    .map(|it| it.filter_map(|r| r.ok()).collect())
            })
            .unwrap_or_default();
        let deleted = conn
            .execute("DELETE FROM items WHERE pinned = 0", [])
            .unwrap_or(0);
        for b in &blobs {
            self.delete_blob_if_unused(&conn, Some(b.as_str()));
        }
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        deleted
    }

    pub fn clear_all(&self) -> usize {
        let conn = self.conn.lock().unwrap();
        let blobs: Vec<String> = conn
            .prepare("SELECT blob_path FROM items WHERE blob_path IS NOT NULL")
            .ok()
            .and_then(|mut s| {
                s.query_map([], |r| r.get::<_, String>(0))
                    .ok()
                    .map(|it| it.filter_map(|r| r.ok()).collect())
            })
            .unwrap_or_default();
        let deleted = conn.execute("DELETE FROM items", []).unwrap_or(0);
        for b in &blobs {
            self.delete_blob_if_unused(&conn, Some(b.as_str()));
        }
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        deleted
    }

    pub fn enforce_limits(&self, config: &ClipFloatConfig) -> usize {
        let mut deleted_total = 0usize;

        // 1. Pin count limit (unpin oldest excess pins)
        if config.max_pinned > 0 {
            let excess_pins: Vec<i64> = {
                let conn = self.conn.lock().unwrap();
                conn.prepare(
                    "SELECT id FROM items WHERE pinned = 1 ORDER BY updated_at DESC, id DESC LIMIT -1 OFFSET ?1",
                )
                .ok()
                .and_then(|mut s| {
                    s.query_map(params![config.max_pinned], |r| r.get::<_, i64>(0))
                        .ok()
                        .map(|it| it.filter_map(|r| r.ok()).collect())
                })
                .unwrap_or_default()
            };
            if !excess_pins.is_empty() {
                self.set_pinned(&excess_pins, false, 0);
            }
        }

        // 2. History count limit
        if config.max_history > 0 {
            let sql = if config.protect_pinned {
                "SELECT id FROM items WHERE pinned = 0 ORDER BY updated_at DESC, id DESC LIMIT -1 OFFSET ?1"
            } else {
                "SELECT id FROM items ORDER BY updated_at DESC, id DESC LIMIT -1 OFFSET ?1"
            };
            let excess_ids: Vec<i64> = {
                let conn = self.conn.lock().unwrap();
                conn.prepare(sql)
                    .ok()
                    .and_then(|mut s| {
                        s.query_map(params![config.max_history], |r| r.get::<_, i64>(0))
                            .ok()
                            .map(|it| it.filter_map(|r| r.ok()).collect())
                    })
                    .unwrap_or_default()
            };
            if !excess_ids.is_empty() {
                deleted_total += self.delete_items(&excess_ids);
            }
        }

        // 3. Image cache cap
        let cap_bytes = (config.max_image_cache_mb * 1024.0 * 1024.0) as u64;
        let mut total_img_bytes = self.image_cache_bytes();
        if total_img_bytes > cap_bytes {
            let where_pin = if config.protect_pinned {
                "AND pinned = 0"
            } else {
                ""
            };
            let candidates: Vec<(i64, u64)> = {
                let conn = self.conn.lock().unwrap();
                conn.prepare(&format!(
                    "SELECT id, size_bytes FROM items WHERE item_type = 'image' {where_pin} ORDER BY updated_at ASC, id ASC"
                ))
                .ok()
                .and_then(|mut s| {
                    s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?.max(0) as u64)))
                        .ok()
                        .map(|it| it.filter_map(|r| r.ok()).collect())
                })
                .unwrap_or_default()
            };
            let mut to_delete = Vec::new();
            for (id, sz) in candidates {
                if total_img_bytes <= cap_bytes {
                    break;
                }
                to_delete.push(id);
                total_img_bytes = total_img_bytes.saturating_sub(sz);
            }
            if !to_delete.is_empty() {
                deleted_total += self.delete_items(&to_delete);
            }
        }
        deleted_total
    }

    pub fn export_items(
        &self,
        items: &[ClipboardItem],
        dest_path: &Path,
        separator: &str,
        order: &str,
    ) -> std::io::Result<(usize, usize)> {
        let mut ordered: Vec<&ClipboardItem> = items.iter().collect();
        if order == "oldest_first" {
            ordered.sort_by(|a, b| {
                a.updated_at
                    .partial_cmp(&b.updated_at)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.id.cmp(&b.id))
            });
        } else {
            ordered.sort_by(|a, b| {
                b.updated_at
                    .partial_cmp(&a.updated_at)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.id.cmp(&a.id))
            });
        }

        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let images: Vec<&ClipboardItem> = ordered
            .iter()
            .copied()
            .filter(|it| it.item_type == "image" && it.blob_path.is_some())
            .collect();
        let mut img_copied = 0usize;
        if !images.is_empty() {
            let stem = dest_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("clipfloat");
            let img_dir = dest_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(format!("{stem}_images"));
            fs::create_dir_all(&img_dir)?;
            for (idx, it) in images.iter().enumerate() {
                if let Some(src) = self.resolve_blob_path(it) {
                    if src.is_file() {
                        let dst = img_dir.join(format!("image_{:03}.png", idx + 1));
                        fs::copy(&src, &dst)?;
                        img_copied += 1;
                    }
                }
            }
        }

        let ext = dest_path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("txt")
            .to_lowercase();

        if ext == "json" {
            #[derive(Serialize)]
            struct ExportRow<'a> {
                id: i64,
                #[serde(rename = "type")]
                item_type: &'a str,
                pinned: bool,
                text: &'a Option<String>,
                source_app: &'a str,
                blob: &'a Option<String>,
                size_bytes: u64,
                created_at: f64,
                updated_at: f64,
            }
            let payload: Vec<ExportRow<'_>> = ordered
                .iter()
                .map(|it| ExportRow {
                    id: it.id,
                    item_type: &it.item_type,
                    pinned: it.pinned,
                    text: &it.text_content,
                    source_app: &it.source_app,
                    blob: &it.blob_path,
                    size_bytes: it.size_bytes,
                    created_at: it.created_at,
                    updated_at: it.updated_at,
                })
                .collect();
            let text = serde_json::to_string_pretty(&payload)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            fs::write(dest_path, text)?;
            let text_cnt = ordered.iter().filter(|it| it.item_type != "image").count();
            return Ok((text_cnt, img_copied));
        }

        if ext == "md" {
            let mut parts = Vec::new();
            let mut text_cnt = 0usize;
            for (idx, it) in ordered.iter().enumerate() {
                if it.item_type == "image" {
                    parts.push(format!("<!-- Image #{}: {} -->", idx + 1, it.preview_text));
                } else {
                    text_cnt += 1;
                    let body = it.text_content.as_deref().unwrap_or("");
                    if it.item_type == "code" {
                        parts.push(format!("```\n{body}\n```"));
                    } else {
                        parts.push(body.to_string());
                    }
                }
            }
            fs::write(dest_path, parts.join(separator))?;
            return Ok((text_cnt, img_copied));
        }

        let (joined, text_cnt) = format_dump_text(items, separator, order);
        fs::write(dest_path, joined)?;
        Ok((text_cnt, img_copied))
    }
}
