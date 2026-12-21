use crate::models::HistoryRecord;
use crate::storage::app_data_dir;
use base64::Engine as _;
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use std::path::Path;

pub struct Database {
    conn: Mutex<Connection>,
    img_dir: Option<std::path::PathBuf>,
}

impl Database {
    pub fn open_default() -> Result<Self, String> {
        let dir = app_data_dir();
        let img_dir = dir.join("temp_history_images");
        let _ = std::fs::create_dir_all(&img_dir);
        let path = dir.join("oxo.db");
        let mut db = Self::open_path(&path)?;
        db.img_dir = Some(img_dir);
        Ok(db)
    }

    pub fn open_path(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("sqlite open failed: {e}"))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA cache_size=-2048;
             PRAGMA temp_store=MEMORY;
             PRAGMA mmap_size=0;
             CREATE TABLE IF NOT EXISTS history (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               created_at INTEGER NOT NULL,
               kind TEXT NOT NULL,
               source_text TEXT NOT NULL,
               translated_text TEXT NOT NULL DEFAULT '',
               ocr_json TEXT,
               thumb_jpeg BLOB,
               engine TEXT NOT NULL DEFAULT '',
               provider TEXT NOT NULL DEFAULT '',
               duration_ms INTEGER NOT NULL DEFAULT 0,
               is_favorite INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS idx_history_created ON history(created_at DESC);
             CREATE TABLE IF NOT EXISTS translation_cache (
               hash BLOB PRIMARY KEY,
               provider TEXT NOT NULL,
               src_lang TEXT NOT NULL,
               tgt_lang TEXT NOT NULL,
               translated TEXT NOT NULL,
               hit_count INTEGER NOT NULL DEFAULT 1,
               updated_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_cache_updated ON translation_cache(updated_at);",
        )
        .map_err(|e| format!("sqlite schema init failed: {e}"))?;
        // Safe migration for existing oxo.db files lacking is_favorite
        let _ = conn.execute(
            "ALTER TABLE history ADD COLUMN is_favorite INTEGER NOT NULL DEFAULT 0",
            [],
        );
        Ok(Self {
            conn: Mutex::new(conn),
            img_dir: None,
        })
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "CREATE TABLE history (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               created_at INTEGER NOT NULL,
               kind TEXT NOT NULL,
               source_text TEXT NOT NULL,
               translated_text TEXT NOT NULL DEFAULT '',
               ocr_json TEXT,
               thumb_jpeg BLOB,
               engine TEXT NOT NULL DEFAULT '',
               provider TEXT NOT NULL DEFAULT '',
               duration_ms INTEGER NOT NULL DEFAULT 0,
               is_favorite INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE translation_cache (
               hash BLOB PRIMARY KEY,
               provider TEXT NOT NULL,
               src_lang TEXT NOT NULL,
               tgt_lang TEXT NOT NULL,
               translated TEXT NOT NULL,
               hit_count INTEGER NOT NULL DEFAULT 1,
               updated_at INTEGER NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            conn: Mutex::new(conn),
            img_dir: None,
        })
    }

    fn orig_img_path(&self, id: i64) -> Option<std::path::PathBuf> {
        self.img_dir.as_ref().map(|d| d.join(format!("{id}.png")))
    }

    fn remove_orphan_images(&self, conn: &Connection) -> usize {
        let Some(dir) = &self.img_dir else { return 0 };
        let mut keep = std::collections::HashSet::new();
        if let Ok(mut stmt) = conn.prepare("SELECT id FROM history") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, i64>(0)) {
                for id in rows.flatten() {
                    keep.insert(format!("{id}.png"));
                }
            }
        }
        let mut removed = 0usize;
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".png") && !keep.contains(&name) {
                    if std::fs::remove_file(e.path()).is_ok() {
                        removed += 1;
                    }
                }
            }
        }
        removed
    }

    pub fn get_original_image_bytes(&self, id: i64) -> Result<Vec<u8>, String> {
        let path = self
            .orig_img_path(id)
            .ok_or_else(|| "临时原图目录不可用".to_string())?;
        std::fs::read(&path).map_err(|_| "该记录的临时原图已过期或不存在".to_string())
    }

    pub fn add_history(
        &self,
        kind: &str,
        source_text: &str,
        translated_text: &str,
        ocr_json: Option<&str>,
        thumb_jpeg: Option<&[u8]>,
        orig_png: Option<&[u8]>,
        engine: &str,
        provider: &str,
        duration_ms: u64,
        max_records: usize,
        retention_days: u32,
    ) -> Result<i64, String> {
        let now = chrono::Utc::now().timestamp_millis();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO history (created_at, kind, source_text, translated_text, ocr_json, thumb_jpeg, engine, provider, duration_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                now,
                kind,
                source_text,
                translated_text,
                ocr_json,
                thumb_jpeg,
                engine,
                provider,
                duration_ms as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        let id = conn.last_insert_rowid();

        // Save temporary full-resolution original photo if provided
        if let (Some(png_bytes), Some(img_path)) = (orig_png, self.orig_img_path(id)) {
            let _ = std::fs::write(img_path, png_bytes);
        }

        // Retention & rolling cap cleanup (favorites are immune to auto-pruning & retention expiration)
        if retention_days > 0 {
            let cutoff = now - (retention_days as i64) * 86_400_000;
            let _ = conn.execute(
                "DELETE FROM history WHERE is_favorite = 0 AND created_at < ?1",
                params![cutoff],
            );
        }
        if max_records > 0 {
            let _ = conn.execute(
                "DELETE FROM history WHERE is_favorite = 0 AND id NOT IN (
                    SELECT id FROM history WHERE is_favorite = 0 ORDER BY created_at DESC, id DESC LIMIT ?1
                )",
                params![max_records as i64],
            );
        }
        self.remove_orphan_images(&conn);
        Ok(id)
    }

    pub fn update_history_translation(
        &self,
        id: i64,
        translated_text: &str,
        provider: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE history SET translated_text = ?1, provider = ?2 WHERE id = ?3",
            params![translated_text, provider, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn query_history(
        &self,
        kind: Option<&str>,
        search: Option<&str>,
        only_favorites: bool,
        limit: usize,
    ) -> Result<Vec<HistoryRecord>, String> {
        let conn = self.conn.lock();
        let mut sql = String::from(
            "SELECT id, created_at, kind, source_text, translated_text, engine, provider, duration_ms, thumb_jpeg, ocr_json, is_favorite
             FROM history WHERE 1=1",
        );
        let fav_filter = only_favorites || kind == Some("favorites");
        if fav_filter {
            sql.push_str(" AND is_favorite = 1");
        }
        let mut kind_filter = None;
        if let Some(k) = kind {
            if !k.is_empty() && k != "all" && k != "favorites" {
                sql.push_str(" AND kind = ?1");
                kind_filter = Some(k.to_string());
            }
        }
        let search_pat = search
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{s}%"));

        if search_pat.is_some() {
            if kind_filter.is_some() {
                sql.push_str(" AND (source_text LIKE ?2 OR translated_text LIKE ?2)");
            } else {
                sql.push_str(" AND (source_text LIKE ?1 OR translated_text LIKE ?1)");
            }
        }
        sql.push_str(" ORDER BY is_favorite DESC, created_at DESC, id DESC LIMIT ");
        sql.push_str(&limit.clamp(1, 500).to_string());

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let img_dir_ref = &self.img_dir;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<HistoryRecord> {
            let id: i64 = row.get(0)?;
            let thumb: Option<Vec<u8>> = row.get(8)?;
            let thumb_data_url = thumb
                .map(|b| {
                    format!(
                        "data:image/jpeg;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(b)
                    )
                })
                .unwrap_or_default();
            let has_original_image = img_dir_ref
                .as_ref()
                .map(|d| d.join(format!("{id}.png")).exists())
                .unwrap_or(false);
            Ok(HistoryRecord {
                id,
                created_at: row.get(1)?,
                kind: row.get(2)?,
                source_text: row.get(3)?,
                translated_text: row.get(4)?,
                engine: row.get(5)?,
                provider: row.get(6)?,
                duration_ms: row.get::<_, i64>(7)?.max(0) as u64,
                thumb_data_url,
                has_original_image,
                ocr_json: row.get(9)?,
                is_favorite: row.get::<_, i64>(10).unwrap_or(0) != 0,
            })
        };

        let rows = match (&kind_filter, &search_pat) {
            (Some(k), Some(s)) => stmt.query_map(params![k, s], map_row),
            (Some(k), None) => stmt.query_map(params![k], map_row),
            (None, Some(s)) => stmt.query_map(params![s], map_row),
            (None, None) => stmt.query_map([], map_row),
        }
        .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for item in rows {
            if let Ok(r) = item {
                out.push(r);
            }
        }
        Ok(out)
    }

    pub fn toggle_favorite(&self, id: i64) -> Result<bool, String> {
        let conn = self.conn.lock();
        let updated = conn
            .execute(
                "UPDATE history SET is_favorite = CASE WHEN is_favorite = 1 THEN 0 ELSE 1 END WHERE id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        if updated == 0 {
            return Err("记录不存在或已被删除".to_string());
        }
        let val: i64 = conn
            .query_row(
                "SELECT is_favorite FROM history WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(val != 0)
    }

    pub fn delete_history(&self, id: i64) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM history WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        if let Some(p) = self.orig_img_path(id) {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }

    pub fn clear_history(&self, keep_favorites: bool) -> Result<(), String> {
        let conn = self.conn.lock();
        if keep_favorites {
            conn.execute("DELETE FROM history WHERE is_favorite = 0", [])
                .map_err(|e| e.to_string())?;
        } else {
            conn.execute("DELETE FROM history", [])
                .map_err(|e| e.to_string())?;
        }
        self.remove_orphan_images(&conn);
        Ok(())
    }

    pub fn cache_get(&self, hash: &[u8; 32]) -> Option<(String, String)> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare("SELECT translated, provider FROM translation_cache WHERE hash = ?1")
            .ok()?;
        let res = stmt
            .query_row(params![hash.as_slice()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .ok();
        if res.is_some() {
            let now = chrono::Utc::now().timestamp_millis();
            let _ = conn.execute(
                "UPDATE translation_cache SET hit_count = hit_count + 1, updated_at = ?1 WHERE hash = ?2",
                params![now, hash.as_slice()],
            );
        }
        res
    }

    pub fn cache_put(&self, hash: &[u8; 32], provider: &str, src: &str, tgt: &str, translated: &str) {
        let now = chrono::Utc::now().timestamp_millis();
        let conn = self.conn.lock();
        let _ = conn.execute(
            "INSERT INTO translation_cache (hash, provider, src_lang, tgt_lang, translated, hit_count, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)
             ON CONFLICT(hash) DO UPDATE SET translated = excluded.translated, provider = excluded.provider, updated_at = excluded.updated_at",
            params![hash.as_slice(), provider, src, tgt, translated, now],
        );
        // Keep cache bounded to 10,000 entries
        let _ = conn.execute(
            "DELETE FROM translation_cache WHERE hash IN (
               SELECT hash FROM translation_cache ORDER BY updated_at DESC LIMIT -1 OFFSET 10000
             )",
            [],
        );
    }

    pub fn shrink_memory(&self) -> usize {
        let conn = self.conn.lock();
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA shrink_memory;");
        self.remove_orphan_images(&conn)
    }

    pub fn cache_stats(&self) -> usize {
        let conn = self.conn.lock();
        conn.query_row("SELECT COUNT(*) FROM translation_cache", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as usize
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM translation_cache", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_history_and_blake3_cache_no_collision() {
        let db = Database::open_in_memory().unwrap();
        let id = db
            .add_history("text", "Hello world", "你好世界", None, None, None, "winrt", "edge", 120, 10, 7)
            .unwrap();
        assert!(id > 0);
        let rows = db.query_history(None, Some("Hello"), false, 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].translated_text, "你好世界");
        assert!(!rows[0].is_favorite);

        // Verify two >120-char texts with identical prefix & length do NOT collide (fixes oxo-ocr Bug W5)
        let prefix = "A".repeat(130);
        let t1 = format!("{prefix}_END_ONE");
        let t2 = format!("{prefix}_END_TWO");
        assert_eq!(t1.len(), t2.len());
        let h1 = *blake3::hash(format!("edge\0en\0zh-CN\0{t1}").as_bytes()).as_bytes();
        let h2 = *blake3::hash(format!("edge\0en\0zh-CN\0{t2}").as_bytes()).as_bytes();
        assert_ne!(h1, h2);
        db.cache_put(&h1, "edge", "en", "zh-CN", "翻译一");
        db.cache_put(&h2, "edge", "en", "zh-CN", "翻译二");
        assert_eq!(db.cache_get(&h1).unwrap().0, "翻译一");
        assert_eq!(db.cache_get(&h2).unwrap().0, "翻译二");
    }

    #[test]
    fn enforces_50_record_cap_and_prunes_original_photos() {
        let tmp_dir = std::env::temp_dir().join(format!("oxo_test_{}", uuid::Uuid::new_v4()));
        let img_dir = tmp_dir.join("temp_history_images");
        std::fs::create_dir_all(&img_dir).unwrap();

        let mut db = Database::open_path(&tmp_dir.join("test.db")).unwrap();
        db.img_dir = Some(img_dir.clone());

        let fake_png = b"\x89PNG\r\n\x1a\nfake";
        for i in 1..=53 {
            db.add_history(
                "text",
                &format!("Src {i}"),
                &format!("Dst {i}"),
                None,
                None,
                Some(fake_png),
                "winrt",
                "youdao",
                25,
                50,
                30,
            )
            .unwrap();
        }

        let rows = db.query_history(None, None, false, 100).unwrap();
        assert_eq!(rows.len(), 50);
        assert_eq!(rows[0].source_text, "Src 53");
        assert!(rows[0].has_original_image);
        assert_eq!(db.get_original_image_bytes(rows[0].id).unwrap(), fake_png);

        // Oldest 3 records & their original PNG files must be pruned cleanly!
        assert!(!img_dir.join("1.png").exists());
        assert!(!img_dir.join("2.png").exists());
        assert!(!img_dir.join("3.png").exists());
        assert!(img_dir.join("53.png").exists());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn favorites_survive_50_record_pruning_and_clear() {
        let tmp_dir = std::env::temp_dir().join(format!("oxo_fav_test_{}", uuid::Uuid::new_v4()));
        let img_dir = tmp_dir.join("temp_history_images");
        std::fs::create_dir_all(&img_dir).unwrap();

        let mut db = Database::open_path(&tmp_dir.join("test.db")).unwrap();
        db.img_dir = Some(img_dir.clone());

        let fake_png = b"\x89PNG\r\n\x1a\nfav";
        let fav_id = db
            .add_history(
                "in_place",
                "Keep me forever",
                "永久收藏",
                None,
                None,
                Some(fake_png),
                "winrt",
                "youdao",
                18,
                50,
                30,
            )
            .unwrap();
        assert!(db.toggle_favorite(fav_id).unwrap());

        for i in 2..=54 {
            db.add_history(
                "text",
                &format!("Roll {i}"),
                &format!("滚动 {i}"),
                None,
                None,
                Some(fake_png),
                "winrt",
                "youdao",
                10,
                50,
                30,
            )
            .unwrap();
        }

        let favs = db.query_history(None, None, true, 100).unwrap();
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].id, fav_id);
        assert!(favs[0].is_favorite);
        assert!(img_dir.join(format!("{fav_id}.png")).exists());

        db.clear_history(true).unwrap();
        let after_partial_clear = db.query_history(None, None, false, 100).unwrap();
        assert_eq!(after_partial_clear.len(), 1);
        assert_eq!(after_partial_clear[0].id, fav_id);
        assert!(img_dir.join(format!("{fav_id}.png")).exists());

        db.clear_history(false).unwrap();
        assert!(db.query_history(None, None, false, 100).unwrap().is_empty());
        assert!(!img_dir.join(format!("{fav_id}.png")).exists());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
