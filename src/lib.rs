pub mod archive;
pub mod batch;
pub mod capture;
pub mod edit;
mod recovery;
pub mod search;
pub mod sharing;
pub mod tags;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use std::path::PathBuf;

pub fn path() -> Result<PathBuf> {
    let dir = directories::ProjectDirs::from("", "zhifan", "zhifan")
        .context("缺少用户数据目录")?
        .data_local_dir()
        .to_owned();
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir)?;
    Ok(dir.join("history.db"))
}

pub struct History(Connection);
#[derive(Clone, Debug, serde::Serialize)]
pub struct Clip {
    pub id: i64,
    pub body: String,
    pub tags: String,
    pub favorite: bool,
    pub shared: bool,
    pub time: String,
    pub image: bool,
    #[serde(skip)]
    pub expires: Option<String>,
}

fn normalize(tags: &str) -> String {
    let mut unique = Vec::new();
    for tag in tags
        .split([' ', ',', '，', '\n'])
        .map(|t| t.trim().trim_start_matches('#'))
    {
        if !tag.is_empty() && !unique.contains(&tag) {
            unique.push(tag)
        }
    }
    unique.join(" ")
}

/// Check input bounds before allocating a decoded image or starting a write.
pub fn validate_png_bounds(bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() <= 8 * 1024 * 1024
            && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            && bytes.len() > 24,
        "无效或过大的 PNG"
    );
    let width = u32::from_be_bytes(bytes[16..20].try_into()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into()?);
    ensure!(
        width > 0 && height > 0 && width.saturating_mul(height) <= 12_000_000,
        "图片尺寸超限"
    );
    Ok(())
}

impl History {
    pub fn open(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS clips(
          id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL,
          tags TEXT DEFAULT '' NOT NULL, favorite INTEGER DEFAULT 0 NOT NULL,
          shared INTEGER DEFAULT 0 NOT NULL, created INTEGER DEFAULT(unixepoch()) NOT NULL);
        CREATE TABLE IF NOT EXISTS images(id INTEGER PRIMARY KEY, png BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS archive_ids(clip_id INTEGER PRIMARY KEY,origin TEXT UNIQUE NOT NULL);
        CREATE TRIGGER IF NOT EXISTS archive_insert AFTER INSERT ON clips BEGIN
          INSERT INTO archive_ids VALUES(NEW.id,lower(hex(randomblob(16))));
        END;
        CREATE TRIGGER IF NOT EXISTS archive_delete AFTER DELETE ON clips BEGIN
          DELETE FROM archive_ids WHERE clip_id=OLD.id;
        END;
        INSERT INTO archive_ids SELECT id,lower(hex(randomblob(16))) FROM clips
          WHERE NOT EXISTS(SELECT 1 FROM archive_ids WHERE clip_id=clips.id);",
        )?;
        sharing::migrate(&db)?;
        capture::migrate(&db)?;
        recovery::migrate(&db)?;
        Ok(Self(db))
    }
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }
    pub fn setting(&self, key: &str) -> Option<String> {
        self.0
            .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                r.get(0)
            })
            .ok()
    }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        self.0
            .execute("INSERT OR REPLACE INTO settings VALUES(?,?)", [key, value])?;
        Ok(())
    }
    pub fn save(&self, id: Option<i64>, body: &str, tags: &str) -> Result<i64> {
        ensure!(
            !body.trim().is_empty() && body.len() <= 262144,
            "内容为空或超过 256 KiB"
        );
        ensure!(tags.len() <= 4096, "标签过长");
        let tags = normalize(tags);
        ensure!(tags.len() <= 512, "标签过长");
        if let Some(id) = id {
            // Sharing authorizes a snapshot. Never silently publish a subsequent edit.
            ensure!(
                self.0.execute(
                    "UPDATE clips SET body=?,tags=?,shared=0,share_until=0 WHERE id=?",
                    params![body, tags, id]
                )? == 1,
                "记录不存在"
            );
            Ok(id)
        } else {
            self.0.execute(
                "INSERT INTO clips(body,tags) VALUES(?,?)",
                params![body, tags],
            )?;
            Ok(self.0.last_insert_rowid())
        }
    }

    pub fn save_png(&self, bytes: &[u8], label: &str, tags: &str) -> Result<i64> {
        let tx = self.0.unchecked_transaction()?;
        let id = self.save(None, label, tags)?;
        self.attach_png(id, bytes)?;
        tx.commit()?;
        Ok(id)
    }
    fn attach_png(&self, id: i64, bytes: &[u8]) -> Result<()> {
        validate_png_bounds(bytes)?;
        self.0
            .execute("INSERT INTO images VALUES(?,?)", params![id, bytes])?;
        Ok(())
    }
    pub fn duplicate(&self, source: i64, body: &str, tags: &str) -> Result<i64> {
        self.copy_edit(&self.begin_edit(source)?, body, tags)
    }
    pub fn png(&self, id: i64) -> Result<Vec<u8>> {
        Ok(self
            .0
            .query_row("SELECT png FROM images WHERE id=?", [id], |r| r.get(0))?)
    }
    pub fn favorite(&self, id: i64) -> Result<()> {
        self.0
            .execute("UPDATE clips SET favorite=NOT favorite WHERE id=?", [id])?;
        Ok(())
    }
    // Retention is opt-in and never deletes favorites. Keep image data and metadata atomic.
    pub fn expire(&self) -> Result<usize> {
        match self.setting("retention").as_deref() {
            Some("7" | "30" | "90") => self.cleanup(None),
            _ => Ok(0),
        }
    }
    pub fn cleanup(&self, policy: Option<&str>) -> Result<usize> {
        let tx = self.0.unchecked_transaction()?;
        if let Some(days) = policy
            && days != "clear"
        {
            ensure!(
                matches!(days, "forever" | "7" | "30" | "90"),
                "无效保留期限"
            );
            self.set("retention", days)?;
        }
        let seconds = if policy == Some("clear") {
            -1
        } else {
            match self.setting("retention").as_deref() {
                Some("7") => 7 * 86400,
                Some("30") => 30 * 86400,
                Some("90") => 90 * 86400,
                _ => {
                    tx.commit()?;
                    return Ok(0);
                }
            }
        };
        let count = tx.execute(
            "DELETE FROM clips WHERE favorite=0 AND (?1<0 OR created<unixepoch()-?1)",
            [seconds],
        )?;
        if count > 0 {
            tx.execute(
                "DELETE FROM images WHERE NOT EXISTS(SELECT 1 FROM clips WHERE clips.id=images.id)",
                [],
            )?;
        }
        tx.commit()?;
        Ok(count)
    }
    pub fn delete(&self, id: i64) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.delete_row(id)?;
        tx.commit()?;
        Ok(())
    }
    fn delete_row(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM images WHERE id=?", [id])?;
        self.0.execute("DELETE FROM clips WHERE id=?", [id])?;
        Ok(())
    }
    pub fn body(&self, id: i64) -> Result<String> {
        Ok(self
            .0
            .query_row("SELECT body FROM clips WHERE id=?", [id], |r| r.get(0))?)
    }
    pub fn is_image(&self, id: i64) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM images WHERE id=?)",
            [id],
            |r| r.get(0),
        )?)
    }
    // MCP has a separate, permission-gated query. It never uses UI search results.
    fn shared_query(&self, q: &str) -> Result<Vec<Clip>> {
        let matcher = search::Search {
            text: q.into(),
            ..Default::default()
        }
        .compile()?;
        // Older installations have no deadlines until the GUI upgrades the database.
        let grant = if sharing::has_deadline(&self.0)? {
            "(shared=1 OR share_until>unixepoch())"
        } else {
            "shared=1"
        };
        let mut sql=format!("SELECT id,body,tags,favorite,1,strftime('%m-%d %H:%M',created,'unixepoch','localtime'),0,NULL
        FROM clips WHERE {grant} AND NOT EXISTS(SELECT 1 FROM images WHERE images.id=clips.id)
        AND (SELECT value FROM settings WHERE key='mcp')='on'
        AND (favorite OR created >= unixepoch() - 86400 * COALESCE(
            (SELECT CAST(value AS INTEGER) FROM settings WHERE key='retention' AND value IN ('7','30','90')), 1000000))
        ");
        matcher.append_condition(&self.0, &mut sql)?;
        if capture::has_ordinal(&self.0)? {
            sql.push_str(" ORDER BY created DESC,ordinal DESC,id DESC LIMIT 20");
        } else {
            sql.push_str(" ORDER BY created DESC,id DESC LIMIT 20");
        }
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map([], Clip::from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn reader(path: &std::path::Path) -> Result<Self> {
        Ok(Self(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?))
    }
    pub fn shared_search(q: &str) -> Result<Vec<Clip>> {
        Self::reader(&path()?)?.shared_query(q)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> History {
        History::open(Connection::open_in_memory().unwrap()).unwrap()
    }
    #[test]
    fn png_dimensions_are_bounded_before_capture() {
        let mut bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"))[..33].to_vec();
        assert!(validate_png_bounds(&bytes[..24]).is_err());
        for (w, h, allowed) in [
            (4000u32, 3000u32, true),
            (4001, 3000, false),
            (0, 128, false),
            (u32::MAX, 2, false),
        ] {
            bytes[16..20].copy_from_slice(&w.to_be_bytes());
            bytes[20..24].copy_from_slice(&h.to_be_bytes());
            assert_eq!(validate_png_bounds(&bytes).is_ok(), allowed);
        }
    }

    #[test]
    fn png_roundtrip() {
        let h = store();
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let id = h.save_png(png, "图片", "test").unwrap();
        assert_eq!(h.png(id).unwrap(), png);
        h.set("mcp", "on").unwrap();
        assert!(h.review(id).is_err());
        assert!(h.shared_query("").unwrap().is_empty());
        let snapshot = h.begin_edit(id).unwrap();
        let duplicate = h.duplicate(id, "副本", "新").unwrap();
        h.delete(id).unwrap();
        assert_eq!(h.png(duplicate).unwrap(), png);
        assert!(h.duplicate(id, "副本", "").is_err());
        assert!(h.png(id).is_err());
        assert!(h.copy_edit(&snapshot, "草稿", "").is_err());
        assert_eq!(
            h.0.query_row("SELECT count(*) FROM clips", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn search() {
        let h = store();
        let id = h.save(None, " Rust 设计\n", "#UI，设计 UI").unwrap();
        h.save(None, "其它", "设计稿").unwrap();
        assert_eq!(h.list("#设计", false).unwrap().len(), 1);
        assert_eq!(h.list("rust", false).unwrap()[0].tags, "UI 设计");
        h.favorite(id).unwrap();
        assert_eq!(h.list("", true).unwrap()[0].body, " Rust 设计\n");
        h.delete(id).unwrap();
        assert!(h.list("", true).unwrap().is_empty());
    }
    #[test]
    fn sharing_requires_two_grants_and_expires_on_edit() {
        let h = store();
        let id = h.save(None, "secret", "shared").unwrap();
        let exposed = || h.shared_query("").unwrap().len();
        h.set("mcp", "on").unwrap();
        assert_eq!(exposed(), 0);
        h.grant(&h.review(id).unwrap(), sharing::Term::UntilRevoked)
            .unwrap();
        assert_eq!(exposed(), 1);
        h.set("mcp", "off").unwrap();
        assert_eq!(exposed(), 0);
        h.save(Some(id), "changed", "").unwrap();
        h.set("mcp", "on").unwrap();
        assert_eq!(exposed(), 0);
    }
    #[test]
    fn cleanup_preserves_favorites_and_respects_age() {
        let h = store();
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let old = h.save_png(png, "图片", "").unwrap();
        let star = h.save(None, "keep", "").unwrap();
        h.favorite(star).unwrap();
        h.0.execute("UPDATE clips SET created=unixepoch()-864000", [])
            .unwrap();
        let current = h.save(None, "new", "").unwrap();
        assert_eq!(h.expire().unwrap(), 0);
        assert!(h.cleanup(Some("0")).is_err());
        assert_eq!(h.cleanup(Some("30")).unwrap(), 0);
        assert_eq!(h.cleanup(Some("7")).unwrap(), 1);
        assert!(h.png(old).is_err());
        assert_eq!(h.body(current).unwrap(), "new");
        assert_eq!(h.cleanup(Some("clear")).unwrap(), 1);
        assert_eq!(h.body(star).unwrap(), "keep");
        assert_eq!(h.setting("retention").unwrap(), "7");
        h.set("mcp", "on").unwrap();
        h.grant(&h.review(star).unwrap(), sharing::Term::UntilRevoked)
            .unwrap();
        assert_eq!(h.revoke_all().unwrap(), 1);
        assert!(!h.list("", false).unwrap()[0].shared);
    }
    #[test]
    fn invalid_edit_is_atomic() {
        let h = store();
        let id = h.save(None, "a", "").unwrap();
        assert!(h.save(Some(id), " ", "").is_err());
        assert_eq!(h.list("", false).unwrap()[0].body, "a");
    }
}
