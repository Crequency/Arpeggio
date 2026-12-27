use crate::crypto::Cipher;
use crate::i18n;
use anyhow::{anyhow, Result};
use chrono::{DateTime, Local, SecondsFormat, TimeDelta, Utc};
use rusqlite::{params_from_iter, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn log_storage_error(context: &str, err: impl std::fmt::Display) {
    let msg = format!("storage: {context}: {err}");
    crate::logging::error(&msg);
    eprintln!("{msg}");
}

fn temp_sibling_path(path: &Path, tag: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    os.push(format!(".{tag}-{}-{nanos}", std::process::id()));
    PathBuf::from(os)
}

fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = temp_sibling_path(path, "tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Best-effort cleanup of an image file and its thumbnail. Called only after
/// the owning DB change has committed; failures are logged, never fail the caller.
fn remove_image_with_thumb(path: &str) {
    if path.is_empty() {
        return;
    }
    let thumb = Path::new(path).with_extension("thumb.png");
    for sidecar in [PathBuf::from(path), thumb] {
        match fs::remove_file(&sidecar) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log_storage_error(&format!("remove image sidecar {}", sidecar.display()), e),
        }
    }
}

fn write_thumb_sidecar(image_path: &Path, content: &[u8]) {
    if let Ok(img) = image::load_from_memory(content) {
        let small = img.thumbnail(280, 280).to_rgba8();
        if small.width() > 0 && small.height() > 0 {
            let target = image_path.with_extension("thumb.png");
            if let Err(e) = small.save(&target) {
                log_storage_error(&format!("save thumbnail {}", target.display()), e);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipItem {
    pub id: i64,
    pub hash: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub preview: String,
    pub image_path: String,
    pub size: i64,
    pub char_count: i64,
    pub language: String,
    pub pinned: bool,
    pub favorite: bool,
    pub note: String,
    pub source_app: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default)]
pub struct ListQuery {
    pub keyword: String,
    pub kind: String,
    pub favorite: bool,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug)]
pub struct ListResult {
    pub items: Vec<ClipItem>,
    pub total: i64,
}

pub struct Repo {
    pub conn: Connection,
    pub cipher: Cipher,
    pub images: PathBuf,
}

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<ClipItem> {
    let pinned: i64 = row.get(8)?;
    let favorite: i64 = row.get(9)?;
    Ok(ClipItem {
        id: row.get(0)?,
        hash: row.get(1)?,
        kind: row.get(2)?,
        preview: row.get(3)?,
        image_path: row.get(4)?,
        size: row.get(5)?,
        char_count: row.get(6)?,
        language: row.get(7)?,
        pinned: pinned != 0,
        favorite: favorite != 0,
        note: row.get(10)?,
        source_app: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

const COLS: &str = "id,hash,type,preview,image_path,size,char_count,language,pinned,favorite,note,source_app,created_at,updated_at";

impl Repo {
    pub fn open(db_path: &Path, images: &Path, cipher: Cipher) -> Result<Self> {
        let conn = Connection::open(db_path)?;
        if let Err(e) = conn.busy_timeout(Duration::from_millis(5000)) {
            log_storage_error("set sqlite busy_timeout", e);
        }
        // 如果新库：创建与 Go 版兼容的 schema
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS clip_items (
                id integer PRIMARY KEY AUTOINCREMENT,
                hash text, type text, content blob, preview text, image_path text,
                size integer, char_count integer, language text,
                pinned numeric, favorite numeric, note text, source_app text,
                created_at datetime, updated_at datetime);
             CREATE UNIQUE INDEX IF NOT EXISTS idx_clip_items_hash ON clip_items(hash);
             CREATE INDEX IF NOT EXISTS idx_clip_items_created_at ON clip_items(created_at);
             CREATE INDEX IF NOT EXISTS idx_clip_items_favorite ON clip_items(favorite);
             CREATE INDEX IF NOT EXISTS idx_clip_items_pinned ON clip_items(pinned);
             CREATE INDEX IF NOT EXISTS idx_clip_items_type ON clip_items(type);
            ",
        )?;
        Ok(Self {
            conn,
            cipher,
            images: images.to_path_buf(),
        })
    }

    pub fn list(&self, q: &ListQuery) -> Result<ListResult> {
        let mut conds: Vec<&str> = Vec::new();
        let mut vals: Vec<rusqlite::types::Value> = Vec::new();
        if !q.kind.is_empty() {
            conds.push("type = ?");
            vals.push(q.kind.clone().into());
        }
        if q.favorite {
            conds.push("favorite = 1");
        }
        let kw = q.keyword.trim();
        if !kw.is_empty() {
            conds.push("preview LIKE ?");
            vals.push(format!("%{}%", kw).into());
        }
        let where_sql = if conds.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", conds.join(" AND "))
        };

        let total: i64 = self.conn.query_row(
            &format!("SELECT count(*) FROM clip_items{where_sql}"),
            params_from_iter(vals.iter()),
            |r| r.get(0),
        )?;

        let limit = if q.limit <= 0 { 50 } else { q.limit };
        let offset = if q.offset < 0 { 0 } else { q.offset };
        vals.push(limit.into());
        vals.push(offset.into());
        let sql = format!("SELECT {COLS} FROM clip_items{where_sql} ORDER BY pinned DESC, updated_at DESC LIMIT ? OFFSET ?");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(vals.iter()), row_to_item)?;
        let mut items = Vec::new();
        for r in rows {
            items.push(r?);
        }
        Ok(ListResult { items, total })
    }

    pub fn get_item(&self, id: i64) -> Result<Option<ClipItem>> {
        let sql = format!("SELECT {COLS} FROM clip_items WHERE id = ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = stmt.query_map([id], row_to_item)?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }

    /// 返回 (type, 明文内容)。图片返回磁盘上的 PNG 原始字节；文本/代码为解密后的 UTF-8。
    pub fn get_content(&self, id: i64) -> Result<(String, Vec<u8>)> {
        let row: Option<(String, Option<Vec<u8>>, String)> = self
            .conn
            .query_row(
                "SELECT type, content, image_path FROM clip_items WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((kind, content, image_path)) = row else {
            return Ok(("".into(), vec![]));
        };
        if kind == "image" && !image_path.is_empty() {
            let b = fs::read(&image_path)?;
            return Ok((kind, b));
        }
        // image 行的 content 合法地为 NULL。旧实现把它按 Vec<u8> 读取，
        // rusqlite 会报 “Invalid column type Null”，导致图片详情/复制得到 0 字节。
        let Some(content) = content else {
            return Ok((kind, vec![]));
        };
        if content.is_empty() {
            return Ok((kind, vec![]));
        }
        let pt = self.cipher.decrypt(&content)?;
        Ok((kind, pt))
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        let image_path = match self.get_item(id)? {
            Some(it) => it.image_path,
            None => String::new(),
        };
        // Commit the DB deletion first. Only after it succeeds is it safe to
        // unlink image files; the opposite order loses images if SQLite fails.
        self.conn
            .execute("DELETE FROM clip_items WHERE id=?1", [id])?;
        remove_image_with_thumb(&image_path);
        Ok(())
    }

    pub fn clear_non_kept(&self) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let paths: Vec<String> = {
            let mut stmt =
                tx.prepare("SELECT image_path FROM clip_items WHERE pinned = 0 AND favorite = 0")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                // Propagate row errors before anything is deleted.
                out.push(row?);
            }
            out
        };
        let n = tx.execute(
            "DELETE FROM clip_items WHERE pinned = 0 AND favorite = 0",
            [],
        )?;
        tx.commit()?;
        for p in &paths {
            remove_image_with_thumb(p);
        }
        Ok(n)
    }

    pub fn set_pinned(&self, id: i64, v: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE clip_items SET pinned=?1 WHERE id=?2",
            (if v { 1i64 } else { 0i64 }, id),
        )?;
        Ok(())
    }
    pub fn set_favorite(&self, id: i64, v: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE clip_items SET favorite=?1 WHERE id=?2",
            (if v { 1i64 } else { 0i64 }, id),
        )?;
        Ok(())
    }
    pub fn set_note(&self, id: i64, note: &str) -> Result<()> {
        self.conn
            .execute("UPDATE clip_items SET note=?1 WHERE id=?2", (note, id))?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM clip_items", [], |r| r.get(0))?)
    }

    /// 保存一次新的剪贴板捕获（与 Go 版 Save 语义兼容：相同 hash 刷新 updated_at）。
    pub fn save_capture(
        &self,
        kind: &str,
        content: Vec<u8>,
        preview: &str,
        size: i64,
        char_count: i64,
        language: &str,
    ) -> Result<Option<ClipItem>> {
        let hash = hex::encode(Sha256::digest(&content));
        let existing: Option<i64> = self
            .conn
            .query_row("SELECT id FROM clip_items WHERE hash=?1", [&hash], |r| {
                r.get(0)
            })
            .optional()?;
        let now = now_iso();
        if let Some(id) = existing {
            self.conn.execute(
                "UPDATE clip_items SET updated_at=?1 WHERE id=?2",
                (&now, id),
            )?;
            return Ok(self.get_item(id)?);
        }
        let mut created_image: Option<PathBuf> = None;
        let (content_col, image_path): (Option<Vec<u8>>, String) = if kind == "image" {
            fs::create_dir_all(&self.images)?;
            let fp = self.images.join(format!("{hash}.png"));
            write_file_atomic(&fp, &content)?;
            write_thumb_sidecar(&fp, &content);
            created_image = Some(fp.clone());
            (None, fp.to_string_lossy().to_string())
        } else if content.is_empty() {
            (None, String::new())
        } else {
            (Some(self.cipher.encrypt(&content)?), String::new())
        };
        let insert_result = self.conn.execute(
            "INSERT INTO clip_items (hash,type,content,preview,image_path,size,char_count,language,pinned,favorite,note,source_app,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0,0,'','',?9,?9)",
            rusqlite::params![hash, kind, content_col, preview, image_path, size, char_count, language, now],
        );
        if let Err(e) = insert_result {
            // The row was not stored; do not leave the just-written image
            // file behind as an orphan with no owning clip item. Re-query by
            // hash first: a concurrent writer may have inserted the winning
            // row and be using this same content-addressed file; in that case
            // (or if the check itself fails) never unlink it.
            if let Some(fp) = created_image {
                let no_owner = matches!(
                    self.conn
                        .query_row("SELECT id FROM clip_items WHERE hash=?1", [&hash], |r| {
                            r.get::<_, i64>(0)
                        })
                        .optional(),
                    Ok(None)
                );
                if no_owner {
                    remove_image_with_thumb(&fp.to_string_lossy());
                }
            }
            return Err(e.into());
        }
        let id = self.conn.last_insert_rowid();
        Ok(self.get_item(id)?)
    }

    /// 与旧版一致的裁剪：先按天数、再按条数（只裁 pinned=0 AND favorite=0）。
    pub fn prune(&self, max_items: i64, max_days: i64) -> Result<usize> {
        let mut ids: Vec<i64> = Vec::new();
        if max_days > 0 {
            // TimeDelta::days and DateTime - TimeDelta both panic on overflow
            // in chrono. Config values are clamped by Settings::load, but this
            // API must also stay fail-safe for direct/legacy callers.
            let cutoff = TimeDelta::try_days(max_days)
                .and_then(|delta| Local::now().checked_sub_signed(delta))
                .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Millis, true))
                .ok_or_else(|| anyhow!("prune: max_days out of supported range: {max_days}"))?;
            let mut stmt = self.conn.prepare(
                "SELECT id FROM clip_items WHERE pinned=0 AND favorite=0 AND updated_at < ?1",
            )?;
            let rows = stmt.query_map([&cutoff], |r| r.get::<_, i64>(0))?;
            for row in rows {
                ids.push(row?);
            }
        }
        if max_items > 0 {
            let mut stmt = self.conn.prepare("SELECT id FROM clip_items WHERE pinned=0 AND favorite=0 ORDER BY updated_at DESC LIMIT -1 OFFSET ?1")?;
            let rows = stmt.query_map([max_items], |r| r.get::<_, i64>(0))?;
            for row in rows {
                ids.push(row?);
            }
        }
        ids.sort();
        ids.dedup();
        let mut candidates: Vec<(i64, String)> = Vec::new();
        for id in ids {
            if let Some(it) = self.get_item(id)? {
                candidates.push((it.id, it.image_path));
            }
        }
        if candidates.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut deleted_paths: Vec<String> = Vec::new();
        for (id, path) in candidates {
            if tx.execute("DELETE FROM clip_items WHERE id=?1", [id])? > 0 {
                deleted_paths.push(path);
            }
        }
        tx.commit()?;
        let n = deleted_paths.len();
        for path in &deleted_paths {
            remove_image_with_thumb(path);
        }
        Ok(n)
    }
}

pub fn now_iso() -> String {
    Local::now().to_rfc3339_opts(SecondsFormat::Nanos, false)
}

pub fn parse_time(s: &str) -> Option<DateTime<chrono::FixedOffset>> {
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d);
    }
    if let Ok(d) = DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f%:z") {
        return Some(d);
    }
    None
}

#[allow(dead_code)]
pub fn format_time(s: &str) -> String {
    let Some(d) = parse_time(s) else {
        return String::new();
    };
    let now: DateTime<Utc> = Utc::now();
    let diff = now.signed_duration_since(d.with_timezone(&Utc));
    let secs = diff.num_seconds();
    if secs < 60 {
        format!("{}s 前", secs.max(0))
    } else if secs < 3600 {
        format!("{}m 前", secs / 60)
    } else if secs < 86400 {
        format!("{}h 前", secs / 3600)
    } else {
        d.format("%Y/%m/%d").to_string()
    }
}

pub fn format_size(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn type_label(kind: &str) -> &'static str {
    match kind {
        "text" => "纯文本",
        "image" => "图片",
        "link" => "链接",
        "code" => "代码",
        "file" => "文件",
        _ => "文本",
    }
}

pub fn language_label(lang: &str, kind: &str) -> String {
    if kind != "code" {
        return type_label(kind).into();
    }
    if lang.is_empty() {
        return "Code".into();
    }
    match lang.to_lowercase().as_str() {
        "javascript" => "JavaScript".into(),
        "typescript" => "TypeScript".into(),
        "python" => "Python".into(),
        "go" => "Go".into(),
        "java" => "Java".into(),
        "kotlin" => "Kotlin".into(),
        "swift" => "Swift".into(),
        "rust" => "Rust".into(),
        "c" => "C".into(),
        "c++" | "cpp" => "C++".into(),
        "csharp" => "C#".into(),
        "ruby" => "Ruby".into(),
        "php" => "PHP".into(),
        "shell" | "sh" => "Shell".into(),
        "bash" => "Bash".into(),
        "sql" => "SQL".into(),
        "json" => "JSON".into(),
        "yaml" => "YAML".into(),
        "xml" => "XML".into(),
        "html" => "HTML".into(),
        "css" => "CSS".into(),
        "scss" => "SCSS".into(),
        "markdown" => "Markdown".into(),
        "dockerfile" => "Dockerfile".into(),
        "makefile" => "Makefile".into(),
        "ini" => "INI".into(),
        "toml" => "TOML".into(),
        "diff" => "Diff".into(),
        "plaintext" => "Text".into(),
        other => {
            let mut c = other.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => "Code".into(),
            }
        }
    }
}

/// 带语言参数的 metaParts；语言只影响展示文案，不影响数据库内容。
pub fn meta_parts_lang(it: &ClipItem, lang: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if it.kind == "code" {
        parts.push(language_label(&it.language, "code"));
    } else {
        parts.push(i18n::type_label(lang, &it.kind));
    }
    if (it.kind == "image" || it.kind == "file") && it.size != 0 {
        parts.push(format_size(it.size));
    }
    if it.kind == "file" && it.char_count != 0 {
        parts.push(i18n::file_count(lang, it.char_count));
    } else if it.char_count != 0 && it.kind != "image" {
        parts.push(i18n::char_count(lang, it.char_count));
    }
    let time = parse_time(&it.updated_at)
        .map(|d| {
            let now: DateTime<Utc> = Utc::now();
            let secs = now
                .signed_duration_since(d.with_timezone(&Utc))
                .num_seconds();
            i18n::time_ago(lang, secs, &d.format("%Y/%m/%d").to_string())
        })
        .unwrap_or_default();
    if !time.is_empty() {
        parts.push(time);
    }
    parts
}

/// 复刻前端的 metaParts：类型/语言 · 大小 · 字符数/文件数 · 时间
#[allow(dead_code)]
pub fn meta_parts(it: &ClipItem) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if it.kind == "code" {
        parts.push(language_label(&it.language, "code"));
    } else {
        parts.push(type_label(&it.kind).to_string());
    }
    if (it.kind == "image" || it.kind == "file") && it.size != 0 {
        parts.push(format_size(it.size));
    }
    if it.kind == "file" && it.char_count != 0 {
        parts.push(format!("{} 个文件", it.char_count));
    } else if it.char_count != 0 && it.kind != "image" {
        parts.push(format!("{} 个字符", it.char_count));
    }
    parts.push(format_time(&it.updated_at));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_repo(name: &str) -> (PathBuf, Repo) {
        let dir = std::env::temp_dir().join(format!(
            "arpeggio-storage-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let repo = Repo::open(
            &dir.join("test.db"),
            &dir.join("images"),
            Cipher::new(&[7u8; 32]).unwrap(),
        )
        .unwrap();
        (dir, repo)
    }

    #[test]
    fn size_formatting() {
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1024 * 1024), "1.0 MB");
        assert_eq!(format_size(12), "12 B");
    }

    #[test]
    fn time_parse_formats() {
        assert!(parse_time("2026-12-21T03:00:00Z").is_some());
        assert!(parse_time("2026-12-21 03:00:00+08:00").is_some());
        assert!(parse_time("not-a-time").is_none());
    }

    #[test]
    fn get_content_handles_image_rows_with_null_blob() {
        let dir =
            std::env::temp_dir().join(format!("arpeggio-storage-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let repo = Repo::open(
            &dir.join("test.db"),
            &dir.join("images"),
            Cipher::new(&[7u8; 32]).unwrap(),
        )
        .unwrap();
        // 与真实 image 捕获一致：content 列为 NULL，图片文件保存在 image_path。
        let item = repo
            .save_capture("image", vec![1, 2, 3, 4], "preview", 4, 0, "")
            .unwrap();
        let (kind, bytes) = repo.get_content(item.unwrap().id).unwrap();
        assert_eq!(kind, "image");
        assert_eq!(bytes, vec![1, 2, 3, 4]);
        drop(repo);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_rejects_extreme_max_days_without_panicking() {
        let (dir, repo) = test_repo("prune-extreme");
        repo.save_capture("text", b"hello".to_vec(), "hello", 5, 5, "")
            .unwrap()
            .unwrap();
        assert_eq!(repo.prune(100, 30).unwrap(), 0);
        for bad in [100_000_000i64, 200_000_000_000_000_000i64] {
            let err = repo.prune(100, bad).unwrap_err();
            assert!(
                err.to_string().contains("max_days out of supported range"),
                "unexpected error: {err:#}"
            );
        }
        assert_eq!(repo.count().unwrap(), 1);
        drop(repo);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn db_delete_failure_keeps_image_files_until_commit_succeeds() {
        let (dir, repo) = test_repo("db-delete-failure");
        let item = repo
            .save_capture("image", vec![1, 2, 3, 4], "preview", 4, 0, "")
            .unwrap()
            .unwrap();
        let image_path = PathBuf::from(&item.image_path);
        assert!(image_path.exists());

        repo.conn
            .execute_batch(
                "CREATE TRIGGER block_delete BEFORE DELETE ON clip_items BEGIN SELECT RAISE(ABORT, 'blocked delete'); END;",
            )
            .unwrap();
        let err = repo.delete(item.id).unwrap_err();
        assert!(format!("{err:#}").contains("blocked delete"), "{err:#}");
        assert!(image_path.exists(), "image must survive a failed DB delete");
        assert!(repo.get_item(item.id).unwrap().is_some());
        assert_eq!(repo.get_content(item.id).unwrap().1, vec![1, 2, 3, 4]);

        let err = repo.clear_non_kept().unwrap_err();
        assert!(format!("{err:#}").contains("blocked delete"), "{err:#}");
        assert!(
            image_path.exists(),
            "clear must not remove files when DELETE fails"
        );
        assert_eq!(repo.count().unwrap(), 1);

        repo.conn
            .execute_batch("DROP TRIGGER block_delete;")
            .unwrap();
        assert_eq!(repo.clear_non_kept().unwrap(), 1);
        assert!(!image_path.exists());
        drop(repo);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_insert_cleans_up_orphan_image_file() {
        let (dir, repo) = test_repo("orphan-image");
        repo.conn
            .execute_batch(
                "CREATE TRIGGER block_insert BEFORE INSERT ON clip_items BEGIN SELECT RAISE(ABORT, 'blocked insert'); END;",
            )
            .unwrap();
        let err = repo
            .save_capture("image", vec![9, 8, 7, 6], "preview", 4, 0, "")
            .unwrap_err();
        assert!(format!("{err:#}").contains("blocked insert"), "{err:#}");
        let leftovers: Vec<String> = fs::read_dir(dir.join("images"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(leftovers.is_empty(), "orphan files left: {leftovers:?}");
        assert_eq!(repo.count().unwrap(), 0);
        drop(repo);
        let _ = fs::remove_dir_all(&dir);
    }
}
