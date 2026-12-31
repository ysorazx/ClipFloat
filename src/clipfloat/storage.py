"""SQLite3 + disk blob storage for ClipFloat with configurable limits & quota safety."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import sqlite3
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, List, Optional, Sequence, Tuple

from .classifier import classify_text, format_dump_text, make_preview
from .config import ClipFloatConfig, get_blobs_dir, get_db_path


@dataclass
class ClipboardItem:
    id: int
    content_hash: str
    item_type: str  # 'text' | 'code' | 'url' | 'color' | 'file' | 'image'
    text_content: Optional[str]
    preview_text: str
    blob_path: Optional[str]
    mime_type: str
    size_bytes: int
    image_width: int
    image_height: int
    source_app: str
    pinned: bool
    created_at: float
    updated_at: float
    use_count: int
    label: str = ""
    char_count: int = 0
    line_count: int = 1


SCHEMA_SQL = """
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
"""


class ClipboardStore:
    def __init__(
        self,
        db_path: Path | None = None,
        blobs_dir: Path | None = None,
    ) -> None:
        self.db_path = db_path or get_db_path()
        self.blobs_dir = blobs_dir or get_blobs_dir()
        self.db_path.parent.mkdir(parents=True, exist_ok=True)
        self.blobs_dir.mkdir(parents=True, exist_ok=True)

        self.conn = sqlite3.connect(str(self.db_path), timeout=5.0, check_same_thread=False)
        self.conn.row_factory = sqlite3.Row
        self.conn.execute("PRAGMA busy_timeout=5000;")
        self.conn.execute("PRAGMA journal_mode=WAL;")
        self.conn.execute("PRAGMA synchronous=NORMAL;")
        self.conn.executescript(SCHEMA_SQL)
        self._migrate_schema()
        self.conn.commit()
        self.cleanup_orphan_blobs()

    def _migrate_schema(self) -> None:
        """Add new columns idempotently for existing history.db files."""
        cols = {
            str(r["name"])
            for r in self.conn.execute("PRAGMA table_info(items)").fetchall()
        }
        changed = False
        if "label" not in cols:
            self.conn.execute("ALTER TABLE items ADD COLUMN label TEXT NOT NULL DEFAULT ''")
            changed = True
        if "char_count" not in cols:
            self.conn.execute("ALTER TABLE items ADD COLUMN char_count INTEGER NOT NULL DEFAULT 0")
            changed = True
        if "line_count" not in cols:
            self.conn.execute("ALTER TABLE items ADD COLUMN line_count INTEGER NOT NULL DEFAULT 1")
            changed = True
        if changed:
            self.conn.execute(
                """
                UPDATE items
                SET char_count = LENGTH(text_content),
                    line_count = LENGTH(text_content) - LENGTH(REPLACE(text_content, char(10), '')) + 1
                WHERE item_type != 'image' AND text_content IS NOT NULL AND char_count = 0
                """
            )

    def close(self) -> None:
        try:
            self.conn.close()
        except Exception:
            pass

    @staticmethod
    def _row_to_item(row: sqlite3.Row) -> ClipboardItem:
        keys = row.keys()
        txt = row["text_content"]
        cc = int(row["char_count"] or 0) if "char_count" in keys else 0
        lc = int(row["line_count"] or 1) if "line_count" in keys else 1
        if cc == 0 and txt:
            cc = len(txt)
            lc = txt.count("\n") + 1
        return ClipboardItem(
            id=int(row["id"]),
            content_hash=str(row["content_hash"]),
            item_type=str(row["item_type"]),
            text_content=txt,
            preview_text=str(row["preview_text"] or ""),
            blob_path=row["blob_path"],
            mime_type=str(row["mime_type"] or "text/plain"),
            size_bytes=int(row["size_bytes"] or 0),
            image_width=int(row["image_width"] or 0),
            image_height=int(row["image_height"] or 0),
            source_app=str(row["source_app"] or ""),
            pinned=bool(row["pinned"]),
            created_at=float(row["created_at"]),
            updated_at=float(row["updated_at"]),
            use_count=int(row["use_count"] or 0),
            label=str(row["label"] or "") if "label" in keys else "",
            char_count=cc,
            line_count=max(1, lc),
        )

    def resolve_blob_path(self, item: ClipboardItem) -> Optional[Path]:
        if not item.blob_path:
            return None
        return self.blobs_dir / item.blob_path

    def _delete_blob_file(self, blob_name: Optional[str]) -> None:
        if not blob_name:
            return
        # Only delete if no remaining row references this blob
        row = self.conn.execute(
            "SELECT COUNT(*) AS c FROM items WHERE blob_path = ?",
            (blob_name,),
        ).fetchone()
        if row and int(row["c"]) > 0:
            return
        target = self.blobs_dir / blob_name
        try:
            if target.is_file():
                target.unlink()
        except OSError:
            pass

    def _write_blob_atomic(self, blob_name: str, data: bytes) -> None:
        dest = self.blobs_dir / blob_name
        tmp = self.blobs_dir / f".{blob_name}.{os.getpid()}.tmp"
        tmp.write_bytes(data)
        tmp.replace(dest)

    def cleanup_orphan_blobs(self) -> int:
        rows = self.conn.execute(
            "SELECT blob_path FROM items WHERE blob_path IS NOT NULL"
        ).fetchall()
        active = {r["blob_path"] for r in rows}
        removed = 0
        for p in self.blobs_dir.iterdir():
            if p.is_file() and (p.name not in active or p.suffix == ".tmp"):
                try:
                    p.unlink()
                    removed += 1
                except OSError:
                    pass
        return removed

    def add_text(
        self,
        text: str,
        config: ClipFloatConfig,
        source_app: str = "",
        mime_type: str = "text/plain",
        force_type: Optional[str] = None,
    ) -> Optional[ClipboardItem]:
        if not text or not text.strip():
            return None
        raw_bytes = text.encode("utf-8")
        max_bytes = int(config.max_item_size_mb * 1024 * 1024)
        if len(raw_bytes) > max_bytes:
            return None

        content_hash = hashlib.sha256(b"text:" + raw_bytes).hexdigest()
        now = time.time()

        if config.deduplicate:
            existing = self.conn.execute(
                "SELECT * FROM items WHERE content_hash = ? ORDER BY updated_at DESC LIMIT 1",
                (content_hash,),
            ).fetchone()
            if existing is not None:
                self.conn.execute(
                    "UPDATE items SET updated_at = ?, source_app = CASE WHEN ? != '' THEN ? ELSE source_app END WHERE id = ?",
                    (now, source_app, source_app, existing["id"]),
                )
                self.conn.commit()
                self.enforce_limits(config)
                return self.get_item(int(existing["id"]))

        item_type = force_type or classify_text(text)
        preview = make_preview(text)
        char_cnt = len(text)
        line_cnt = text.count("\n") + 1
        cur = self.conn.execute(
            """
            INSERT INTO items (
                content_hash, item_type, text_content, preview_text,
                blob_path, mime_type, size_bytes, image_width, image_height,
                source_app, pinned, created_at, updated_at, use_count,
                label, char_count, line_count
            ) VALUES (?, ?, ?, ?, NULL, ?, ?, 0, 0, ?, 0, ?, ?, 0, '', ?, ?)
            """,
            (
                content_hash,
                item_type,
                text,
                preview,
                mime_type,
                len(raw_bytes),
                source_app,
                now,
                now,
                char_cnt,
                line_cnt,
            ),
        )
        item_id = int(cur.lastrowid)
        self.conn.commit()
        self.enforce_limits(config)
        return self.get_item(item_id)

    def add_image(
        self,
        png_bytes: bytes,
        width: int,
        height: int,
        config: ClipFloatConfig,
        source_app: str = "",
    ) -> Optional[ClipboardItem]:
        if not png_bytes:
            return None
        max_bytes = int(config.max_item_size_mb * 1024 * 1024)
        if len(png_bytes) > max_bytes:
            return None

        content_hash = hashlib.sha256(b"img:" + png_bytes).hexdigest()
        now = time.time()

        if config.deduplicate:
            existing = self.conn.execute(
                "SELECT * FROM items WHERE content_hash = ? ORDER BY updated_at DESC LIMIT 1",
                (content_hash,),
            ).fetchone()
            if existing is not None:
                # Ensure blob still exists on disk
                blob_name = existing["blob_path"] or f"{content_hash[:24]}.png"
                blob_file = self.blobs_dir / blob_name
                if not blob_file.exists():
                    self._write_blob_atomic(blob_name, png_bytes)
                self.conn.execute(
                    "UPDATE items SET updated_at = ?, blob_path = ? WHERE id = ?",
                    (now, blob_name, existing["id"]),
                )
                self.conn.commit()
                self.enforce_limits(config)
                return self.get_item(int(existing["id"]))

        blob_name = f"{content_hash[:24]}.png"
        self._write_blob_atomic(blob_name, png_bytes)
        preview = f"Image ({width}×{height})"

        cur = self.conn.execute(
            """
            INSERT INTO items (
                content_hash, item_type, text_content, preview_text,
                blob_path, mime_type, size_bytes, image_width, image_height,
                source_app, pinned, created_at, updated_at, use_count
            ) VALUES (?, 'image', NULL, ?, ?, 'image/png', ?, ?, ?, ?, 0, ?, ?, 0)
            """,
            (
                content_hash,
                preview,
                blob_name,
                len(png_bytes),
                width,
                height,
                source_app,
                now,
                now,
            ),
        )
        item_id = int(cur.lastrowid)
        self.conn.commit()
        self.enforce_limits(config)
        return self.get_item(item_id)

    def get_item(self, item_id: int) -> Optional[ClipboardItem]:
        row = self.conn.execute("SELECT * FROM items WHERE id = ?", (item_id,)).fetchone()
        return self._row_to_item(row) if row else None

    def get_latest_item(self) -> Optional[ClipboardItem]:
        row = self.conn.execute(
            "SELECT * FROM items ORDER BY updated_at DESC, id DESC LIMIT 1"
        ).fetchone()
        return self._row_to_item(row) if row else None

    def list_items(
        self,
        category: str = "all",
        query: str = "",
        limit: Optional[int] = None,
        lightweight: bool = False,
    ) -> List[ClipboardItem]:
        clauses: List[str] = []
        params: List[object] = []

        if category == "pinned":
            clauses.append("pinned = 1")
        elif category == "text":
            clauses.append("item_type IN ('text', 'color', 'file')")
        elif category == "images":
            clauses.append("item_type = 'image'")
        elif category == "code":
            clauses.append("item_type = 'code'")
        elif category == "links":
            clauses.append("item_type IN ('url', 'file')")

        q = query.strip()
        if q:
            escaped = q.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")
            like = f"%{escaped}%"
            clauses.append(
                "(label LIKE ? ESCAPE '\\' OR text_content LIKE ? ESCAPE '\\' "
                "OR preview_text LIKE ? ESCAPE '\\' OR source_app LIKE ? ESCAPE '\\')"
            )
            params.extend([like, like, like, like])

        where = f"WHERE {' AND '.join(clauses)}" if clauses else ""
        limit_sql = f"LIMIT {int(limit)}" if limit is not None else ""
        # In lightweight mode (popup list browsing), omit multi-KB text_content blobs from RAM
        # while keeping short texts, colors, URLs, files, previews, labels, and char/line counts.
        cols_sql = (
            """
            id, content_hash, item_type,
            CASE WHEN item_type IN ('color', 'url', 'file') OR size_bytes <= 512 THEN text_content ELSE NULL END AS text_content,
            preview_text, blob_path, mime_type, size_bytes, image_width, image_height,
            source_app, pinned, created_at, updated_at, use_count, label, char_count, line_count
            """
            if lightweight
            else "*"
        )
        # Strictly chronological (Windows 11 style): newest copies always at the top,
        # even above pinned items — older pinned items naturally settle toward the bottom.
        sql = f"""
            SELECT {cols_sql} FROM items
            {where}
            ORDER BY updated_at DESC, id DESC
            {limit_sql}
        """
        rows = self.conn.execute(sql, params).fetchall()
        return [self._row_to_item(r) for r in rows]

    def set_label(self, item_id: int, label: str) -> Optional[ClipboardItem]:
        """Assign or clear a short searchable alias/label on an item (great for pinned snippets)."""
        clean = " ".join((label or "").strip().split())[:36]
        self.conn.execute("UPDATE items SET label = ? WHERE id = ?", (clean, item_id))
        self.conn.commit()
        return self.get_item(item_id)

    def get_items_by_ids(self, item_ids: Sequence[int]) -> List[ClipboardItem]:
        if not item_ids:
            return []
        placeholders = ",".join("?" for _ in item_ids)
        rows = self.conn.execute(
            f"SELECT * FROM items WHERE id IN ({placeholders}) ORDER BY updated_at DESC, id DESC",
            list(item_ids),
        ).fetchall()
        return [self._row_to_item(r) for r in rows]

    def counts(self) -> Tuple[int, int, int]:
        """Return (total_count, unpinned_count, pinned_count)."""
        row = self.conn.execute(
            """
            SELECT
                COUNT(*) AS total,
                SUM(CASE WHEN pinned = 0 THEN 1 ELSE 0 END) AS unpinned,
                SUM(CASE WHEN pinned = 1 THEN 1 ELSE 0 END) AS pinned
            FROM items
            """
        ).fetchone()
        return (
            int(row["total"] or 0),
            int(row["unpinned"] or 0),
            int(row["pinned"] or 0),
        )

    def image_cache_bytes(self) -> int:
        row = self.conn.execute(
            "SELECT COALESCE(SUM(size_bytes), 0) AS s FROM items WHERE item_type = 'image'"
        ).fetchone()
        return int(row["s"] or 0)

    def try_toggle_pin(
        self, item_id: int, max_pinned: int = 15
    ) -> Tuple[Optional[ClipboardItem], bool]:
        """Toggle pin state while enforcing max_pinned (0 = unlimited).

        Returns (item, hit_limit). Never changes updated_at so chronological order is preserved.
        """
        item = self.get_item(item_id)
        if not item:
            return None, False
        if item.pinned:
            self.conn.execute("UPDATE items SET pinned = 0 WHERE id = ?", (item_id,))
            self.conn.commit()
            return self.get_item(item_id), False

        if max_pinned > 0:
            _, _, pinned_cnt = self.counts()
            if pinned_cnt >= max_pinned:
                return item, True

        self.conn.execute("UPDATE items SET pinned = 1 WHERE id = ?", (item_id,))
        self.conn.commit()
        return self.get_item(item_id), False

    def toggle_pin(self, item_id: int, max_pinned: int = 0) -> Optional[ClipboardItem]:
        item, _hit = self.try_toggle_pin(item_id, max_pinned=max_pinned)
        return item

    def set_pinned(
        self, item_ids: Iterable[int], pinned: bool, max_pinned: int = 0
    ) -> Tuple[int, int]:
        """Batch pin/unpin items respecting max_pinned. Returns (changed_count, skipped_count)."""
        ids = list(item_ids)
        if not ids:
            return 0, 0
        if not pinned:
            placeholders = ",".join("?" for _ in ids)
            cur = self.conn.execute(
                f"UPDATE items SET pinned = 0 WHERE id IN ({placeholders}) AND pinned = 1",
                ids,
            )
            self.conn.commit()
            return int(cur.rowcount or 0), 0

        # Pinning: only count items not already pinned
        placeholders = ",".join("?" for _ in ids)
        rows = self.conn.execute(
            f"SELECT id FROM items WHERE id IN ({placeholders}) AND pinned = 0 ORDER BY updated_at DESC, id DESC",
            ids,
        ).fetchall()
        to_pin = [int(r["id"]) for r in rows]
        if not to_pin:
            return 0, 0

        skipped = 0
        if max_pinned > 0:
            _, _, current_pinned = self.counts()
            available = max(0, max_pinned - current_pinned)
            if len(to_pin) > available:
                skipped = len(to_pin) - available
                to_pin = to_pin[:available]

        if not to_pin:
            return 0, skipped

        ph2 = ",".join("?" for _ in to_pin)
        cur = self.conn.execute(
            f"UPDATE items SET pinned = 1 WHERE id IN ({ph2})",
            to_pin,
        )
        self.conn.commit()
        return int(cur.rowcount or 0), skipped

    def update_text(
        self,
        item_id: int,
        new_text: str,
        max_bytes: int = 25 * 1024 * 1024,
    ) -> Optional[ClipboardItem]:
        item = self.get_item(item_id)
        if not item or item.item_type == "image" or not new_text or not new_text.strip():
            return None
        raw = new_text.encode("utf-8")
        if len(raw) > max_bytes:
            return None
        new_hash = hashlib.sha256(b"text:" + raw).hexdigest()
        new_type = classify_text(new_text)
        preview = make_preview(new_text)
        self.conn.execute(
            """
            UPDATE items
            SET text_content = ?, preview_text = ?, content_hash = ?,
                item_type = ?, size_bytes = ?, updated_at = ?,
                char_count = ?, line_count = ?
            WHERE id = ?
            """,
            (
                new_text,
                preview,
                new_hash,
                new_type,
                len(raw),
                time.time(),
                len(new_text),
                new_text.count("\n") + 1,
                item_id,
            ),
        )
        self.conn.commit()
        return self.get_item(item_id)

    def mark_used(self, item_id: int) -> None:
        # Increment usage count without reordering chronological copy history
        self.conn.execute(
            "UPDATE items SET use_count = use_count + 1 WHERE id = ?",
            (item_id,),
        )
        self.conn.commit()

    def delete_item(self, item_id: int) -> bool:
        row = self.conn.execute("SELECT blob_path FROM items WHERE id = ?", (item_id,)).fetchone()
        if not row:
            return False
        blob = row["blob_path"]
        self.conn.execute("DELETE FROM items WHERE id = ?", (item_id,))
        self.conn.commit()
        self._delete_blob_file(blob)
        return True

    def checkpoint_wal(self) -> None:
        """Truncate SQLite WAL file so disk & mapped memory don't grow unboundedly."""
        try:
            self.conn.execute("PRAGMA wal_checkpoint(TRUNCATE);")
        except sqlite3.Error:
            pass

    def delete_items(self, item_ids: Iterable[int]) -> int:
        ids = list(item_ids)
        if not ids:
            return 0
        placeholders = ",".join("?" for _ in ids)
        blobs = [
            r["blob_path"]
            for r in self.conn.execute(
                f"SELECT blob_path FROM items WHERE id IN ({placeholders}) AND blob_path IS NOT NULL",
                ids,
            ).fetchall()
        ]
        cur = self.conn.execute(f"DELETE FROM items WHERE id IN ({placeholders})", ids)
        self.conn.commit()
        for b in blobs:
            self._delete_blob_file(b)
        if cur.rowcount and cur.rowcount >= 20:
            self.checkpoint_wal()
        return cur.rowcount

    def clear_unpinned(self) -> int:
        blobs = [
            r["blob_path"]
            for r in self.conn.execute(
                "SELECT blob_path FROM items WHERE pinned = 0 AND blob_path IS NOT NULL"
            ).fetchall()
        ]
        cur = self.conn.execute("DELETE FROM items WHERE pinned = 0")
        self.conn.commit()
        for b in blobs:
            self._delete_blob_file(b)
        self.checkpoint_wal()
        return cur.rowcount

    def clear_all(self) -> int:
        blobs = [
            r["blob_path"]
            for r in self.conn.execute(
                "SELECT blob_path FROM items WHERE blob_path IS NOT NULL"
            ).fetchall()
        ]
        cur = self.conn.execute("DELETE FROM items")
        self.conn.commit()
        for b in blobs:
            self._delete_blob_file(b)
        self.checkpoint_wal()
        return cur.rowcount

    def enforce_limits(self, config: ClipFloatConfig) -> int:
        """Prune excess items according to user's max_pinned, max_history & max_image_cache_mb."""
        deleted_total = 0

        # 1. Pin count limit (if user lowered max_pinned, unpin oldest excess pinned items)
        if config.max_pinned > 0:
            excess_pins = self.conn.execute(
                """
                SELECT id FROM items
                WHERE pinned = 1
                ORDER BY updated_at DESC, id DESC
                LIMIT -1 OFFSET ?
                """,
                (config.max_pinned,),
            ).fetchall()
            if excess_pins:
                ep_ids = [int(r["id"]) for r in excess_pins]
                ph = ",".join("?" for _ in ep_ids)
                self.conn.execute(f"UPDATE items SET pinned = 0 WHERE id IN ({ph})", ep_ids)
                self.conn.commit()

        # 2. History count limit
        if config.max_history > 0:
            if config.protect_pinned:
                rows = self.conn.execute(
                    """
                    SELECT id, blob_path FROM items
                    WHERE pinned = 0
                    ORDER BY updated_at DESC, id DESC
                    LIMIT -1 OFFSET ?
                    """,
                    (config.max_history,),
                ).fetchall()
            else:
                rows = self.conn.execute(
                    """
                    SELECT id, blob_path FROM items
                    ORDER BY updated_at DESC, id DESC
                    LIMIT -1 OFFSET ?
                    """,
                    (config.max_history,),
                ).fetchall()
            if rows:
                ids = [int(r["id"]) for r in rows]
                deleted_total += self.delete_items(ids)

        # 3. Image cache storage cap (protect home-dir quota)
        cap_bytes = int(config.max_image_cache_mb * 1024 * 1024)
        total_img_bytes = self.image_cache_bytes()
        if total_img_bytes > cap_bytes:
            where_pin = "AND pinned = 0" if config.protect_pinned else ""
            candidates = self.conn.execute(
                f"""
                SELECT id, size_bytes FROM items
                WHERE item_type = 'image' {where_pin}
                ORDER BY updated_at ASC, id ASC
                """
            ).fetchall()
            to_delete: List[int] = []
            for row in candidates:
                if total_img_bytes <= cap_bytes:
                    break
                to_delete.append(int(row["id"]))
                total_img_bytes -= int(row["size_bytes"] or 0)
            if to_delete:
                deleted_total += self.delete_items(to_delete)

        return deleted_total

    def export_items(
        self,
        items: Sequence[ClipboardItem],
        dest_path: Path,
        separator: str = "\n",
        order: str = "oldest_first",
    ) -> Tuple[int, int]:
        """Export clipboard items to .txt, .md, or .json (and copy image blobs if present).

        Returns (text_count, image_count).
        """
        ordered = (
            sorted(items, key=lambda x: (x.updated_at, x.id))
            if order == "oldest_first"
            else sorted(items, key=lambda x: (x.updated_at, x.id), reverse=True)
        )
        suffix = dest_path.suffix.lower()
        dest_path.parent.mkdir(parents=True, exist_ok=True)

        images = [it for it in ordered if it.item_type == "image" and it.blob_path]
        img_copied = 0
        if images:
            img_dir = dest_path.parent / f"{dest_path.stem}_images"
            img_dir.mkdir(parents=True, exist_ok=True)
            for idx, it in enumerate(images, start=1):
                src = self.resolve_blob_path(it)
                if src and src.is_file():
                    shutil.copy2(src, img_dir / f"image_{idx:03d}.png")
                    img_copied += 1

        if suffix == ".json":
            payload = []
            for it in ordered:
                payload.append(
                    {
                        "id": it.id,
                        "type": it.item_type,
                        "pinned": it.pinned,
                        "text": it.text_content,
                        "source_app": it.source_app,
                        "blob": it.blob_path,
                        "size_bytes": it.size_bytes,
                        "created_at": it.created_at,
                        "updated_at": it.updated_at,
                    }
                )
            dest_path.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
            text_count = sum(1 for it in ordered if it.item_type != "image")
            return text_count, img_copied

        if suffix == ".md":
            parts = []
            text_count = 0
            for idx, it in enumerate(ordered, start=1):
                if it.item_type == "image":
                    parts.append(f"<!-- Image #{idx}: {it.preview_text} -->")
                    continue
                text_count += 1
                if it.item_type == "code":
                    parts.append(f"```\n{it.text_content or ''}\n```")
                else:
                    parts.append(it.text_content or "")
            dest_path.write_text(separator.join(parts), encoding="utf-8")
            return text_count, img_copied

        joined, text_count = format_dump_text(list(ordered), separator=separator, order=order)
        dest_path.write_text(joined, encoding="utf-8")
        return text_count, img_copied
