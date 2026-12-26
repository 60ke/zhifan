//! Optional duplicate handling for automatic captures. Explicit saves create new clips.
use crate::{CheckedPng, History, validate_png};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

#[derive(Clone, Copy)]
pub enum Item<'a> {
    Text(&'a str),
    Png(&'a [u8]),
}

pub(super) fn has_ordinal(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('clips') WHERE name='ordinal')",
        [],
        |r| r.get(0),
    )?)
}

pub(super) fn migrate(db: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    if !has_ordinal(&tx)? {
        tx.execute(
            "ALTER TABLE clips ADD COLUMN ordinal INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    // Imported timestamps and MCP clients use whole seconds. Resolve ties
    // without changing IDs, faking future times or rewriting old timestamps.
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS clips_recent ON clips(created,ordinal,id);
        CREATE TRIGGER IF NOT EXISTS follow_promoted AFTER INSERT ON clips
        WHEN EXISTS(SELECT 1 FROM clips WHERE created=NEW.created AND ordinal>0)
        BEGIN
          UPDATE clips SET ordinal=(SELECT max(ordinal)+1 FROM clips WHERE created=NEW.created)
          WHERE id=NEW.id;
        END;",
    )?;
    tx.commit()?;
    Ok(())
}

impl<'a> Item<'a> {
    fn bytes(self) -> &'a [u8] {
        match self {
            Self::Text(s) => s.as_bytes(),
            Self::Png(p) => p,
        }
    }
    fn matches(self, db: &Connection, id: i64) -> Result<bool> {
        let (table, column) = match self {
            Self::Text(_) => ("clips", "body"),
            Self::Png(_) => ("images", "png"),
        };
        // Compare the stored bytes in place. No persistent content digest and
        // no full-size allocation for each candidate.
        let blob = db.blob_open("main", table, column, id, true)?;
        let bytes = self.bytes();
        if blob.len() != bytes.len() {
            return Ok(false);
        }
        let mut buf = [0; 16384];
        // Files from the same source can share both a long header and a
        // length. Reject different tails before reading the entire body.
        let mut chunks = bytes.chunks(buf.len()).enumerate();
        let tail = chunks.next_back();
        for (index, chunk) in tail.into_iter().chain(chunks) {
            let offset = index * buf.len();
            blob.read_at_exact(&mut buf[..chunk.len()], offset)?;
            if &buf[..chunk.len()] != chunk {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl History {
    fn recent_match(&self, item: Item<'_>) -> Result<Option<i64>> {
        let image = matches!(item, Item::Png(_));
        // Do not revive a grant on an entry already hidden by retention.
        let mut stmt = self.0.prepare(
            "SELECT id,EXISTS(SELECT 1 FROM images WHERE images.id=clips.id),
                favorite OR created>=unixepoch()-86400*COALESCE(
                    (SELECT CAST(value AS INTEGER) FROM settings WHERE key='retention'
                     AND value IN ('7','30','90')),1000000)
            FROM clips ORDER BY created DESC,ordinal DESC,id DESC LIMIT 100",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id = row.get(0)?;
            if row.get::<_, bool>(1)? == image
                && row.get::<_, bool>(2)?
                && item.matches(&self.0, id)?
            {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
    pub fn capture(&self, item: Item<'_>) -> Result<i64> {
        match item {
            Item::Text(body) => ensure!(
                !body.trim().is_empty() && body.len() <= 262144,
                "内容为空或超过 256 KiB"
            ),
            Item::Png(bytes) => validate_png(bytes)?,
        }
        self.capture_validated(item)
    }
    pub fn capture_checked_png(&self, png: &CheckedPng) -> Result<i64> {
        self.capture_validated(Item::Png(png.bytes()))
    }
    fn capture_validated(&self, item: Item<'_>) -> Result<i64> {
        // A keep hit only needs a read snapshot. If a competing writer
        // prevents upgrading it, release the snapshot and recheck the policy
        // and match under the normal write lock before changing anything.
        let mut tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Deferred)?;
        let id = match self.apply_capture(item) {
            Err(error)
                if error
                    .downcast_ref::<rusqlite::Error>()
                    .and_then(rusqlite::Error::sqlite_error_code)
                    == Some(rusqlite::ErrorCode::DatabaseBusy) =>
            {
                tx.rollback()?;
                tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
                self.apply_capture(item)?
            }
            result => result?,
        };
        tx.commit()?;
        Ok(id)
    }

    fn apply_capture(&self, item: Item<'_>) -> Result<i64> {
        // A failed read must not silently switch the user's policy to "new".
        let policy = self
            .0
            .query_row("SELECT value FROM settings WHERE key='repeat'", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()?;
        let id = if matches!(policy.as_deref(), Some("recent" | "keep"))
            && let Some(id) = self.recent_match(item)?
        {
            if policy.as_deref() == Some("recent") {
                self.0.execute(
                    "UPDATE clips SET created=unixepoch(),ordinal=(
                        SELECT COALESCE(max(ordinal),0)+1 FROM clips WHERE created=unixepoch()
                    ) WHERE id=?",
                    [id],
                )?;
            }
            id
        } else {
            match item {
                Item::Text(text) => self.save(None, text, "")?,
                Item::Png(bytes) => {
                    let id = self.save(None, "图片 PNG", "")?;
                    self.attach_png(id, bytes)?;
                    id
                }
            }
        };
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::{Item::*, *};
    use crate::sharing::Term;
    fn store() -> Result<History> {
        let h = History::open(Connection::open_in_memory()?)?;
        h.set("repeat", "recent")?;
        Ok(h)
    }
    #[test]
    fn default_and_manual_copies_stay_distinct() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        let first = h.capture(Text("内容"))?;
        h.capture(Text("second"))?;
        let last = h.capture(Text("内容"))?;
        assert_ne!(first, last);
        h.set("repeat", "recent")?;
        assert_eq!(h.capture(Text("内容"))?, last);
        let manual = h.save(None, "内容", "")?;
        assert_ne!(manual, last);
        assert_eq!(h.capture(Text("内容"))?, manual);
        assert_ne!(h.capture(Text("内容 "))?, manual);
        assert_eq!(h.list("", false)?.len(), 5);
        Ok(())
    }
    #[test]
    fn keep_does_not_write_or_refresh_shared_records() -> Result<()> {
        let h = store()?;
        h.set("repeat", "keep")?;
        h.set("mcp", "on")?;
        let text = h.save(None, "one", "设计")?;
        h.grant(&h.review(text)?, Term::Hour)?;
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let image = h.save_png(bytes, "caption", "原图")?;
        h.0.execute("UPDATE clips SET created=unixepoch()-3600", [])?;
        let newest = h.capture(Text("two"))?;
        let before = h.0.total_changes();
        assert_eq!(h.capture(Text("one"))?, text);
        assert_eq!(h.capture(Png(bytes))?, image);
        assert_eq!(h.0.total_changes(), before);
        assert_eq!(h.list("", false)?[0].id, newest);
        assert_eq!(h.shared_query("")?[0].id, text);
        assert_ne!(h.capture(Text("caption"))?, image);
        assert_ne!(h.save(None, "one", "")?, text);
        Ok(())
    }

    #[test]
    fn keep_hit_needs_no_writer_and_miss_rechecks_after_contention() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let h = History::open(Connection::open(&path)?)?;
        h.set("repeat", "keep")?;
        let first = h.save(None, "one", "")?;
        let other = Connection::open(&path)?;
        other.execute_batch("BEGIN IMMEDIATE; INSERT INTO clips(body) VALUES('two');")?;
        let second = other.last_insert_rowid();
        let before = h.local_changes();
        h.0.busy_timeout(std::time::Duration::ZERO)?;
        assert_eq!(h.capture(Text("one"))?, first);
        assert_eq!(h.local_changes(), before);
        // A lock upgrade can fail immediately even with a busy timeout.
        h.0.busy_timeout(std::time::Duration::from_secs(3))?;

        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            other.execute_batch("COMMIT")
        });
        let result = h.capture(Text("two"));
        writer.join().unwrap()?;
        assert_eq!(result?, second);
        assert_eq!(h.local_changes(), before);
        assert_eq!(h.list("", false)?.len(), 2);
        Ok(())
    }

    #[test]
    fn keep_skips_only_visible_recent_matches() -> Result<()> {
        let h = store()?;
        h.set("repeat", "keep")?;
        h.set("retention", "7")?;
        let old = h.save(None, "expired", "")?;
        h.0.execute("UPDATE clips SET created=unixepoch()-864000", [])?;
        assert_ne!(h.capture(Text("expired"))?, old);
        let outside = h.save(None, "outside", "")?;
        let inside = h.save(None, "inside", "")?;
        for _ in 0..99 {
            h.save(None, "filler", "")?;
        }
        assert_eq!(h.capture(Text("inside"))?, inside);
        assert_ne!(h.capture(Text("outside"))?, outside);
        Ok(())
    }

    #[test]
    fn stable_identity_metadata_and_order() -> Result<()> {
        let h = store()?;
        h.set("mcp", "on")?;
        let first = h.save(None, "one", "设计")?;
        h.favorite(first)?;
        h.grant(&h.review(first)?, Term::Hour)?;
        let deadline = || {
            h.0.query_row("SELECT share_until FROM clips WHERE id=?", [first], |r| {
                r.get::<_, i64>(0)
            })
        };
        let before = deadline()?;
        let mut draft = h.begin_edit(first)?;
        h.checkpoint(false, &mut draft, "recover", "设计")?;
        let second = h.capture(Text("two"))?;
        h.grant(&h.review(second)?, Term::UntilRevoked)?;
        assert_eq!(h.capture(Text("one"))?, first);
        assert_eq!(deadline()?, before);
        assert_eq!(h.shared_query("")?[0].id, first);
        assert_eq!(h.list("", true)?[0].tags, "设计");
        assert!(h.delete_snapshot(&draft).is_err());
        assert_eq!(h.load_draft(false)?.1, "recover");
        let third = h.capture(Text("three"))?;
        assert_eq!(
            h.list("", false)?.iter().map(|c| c.id).collect::<Vec<_>>(),
            [third, first, second]
        );
        assert_eq!(h.capture(Text("two"))?, second);
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("backup.json");
        h.export_archive(&path)?;
        let restored = store()?;
        restored.import_archive(&path)?;
        assert_eq!(
            restored
                .list("", false)?
                .iter()
                .map(|c| &*c.body)
                .collect::<Vec<_>>(),
            ["two", "three", "one"]
        );
        Ok(())
    }
    #[test]
    fn honors_window_and_expired_grants() -> Result<()> {
        let h = store()?;
        h.set("mcp", "on")?;
        h.set("retention", "7")?;
        let old = h.save(None, "old", "")?;
        h.grant(&h.review(old)?, Term::UntilRevoked)?;
        h.0.execute("UPDATE clips SET created=unixepoch()-864000", [])?;
        assert!(h.shared_query("")?.is_empty());
        assert_ne!(h.capture(Text("old"))?, old);
        assert!(h.shared_query("")?.is_empty());
        let outside = h.save(None, "outside", "")?;
        let inside = h.save(None, "inside", "")?;
        for _ in 0..99 {
            h.save(None, "filler", "")?;
        }
        assert_eq!(h.capture(Text("inside"))?, inside);
        assert_ne!(h.capture(Text("outside"))?, outside);
        Ok(())
    }
    #[test]
    fn png_and_text_are_distinct_and_all_bytes_matter() -> Result<()> {
        let h = store()?;
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let id = h.save_png(png, "caption", "image")?;
        assert_ne!(h.capture(Text("caption"))?, id);
        assert_eq!(h.capture(Png(png))?, id);
        assert_eq!(h.body(id)?, "caption");
        let prefix = "汉".repeat(22000);
        let a = format!("{prefix}a");
        let b = format!("{prefix}b");
        let one = h.capture(Text(&a))?;
        assert_ne!(h.capture(Text(&b))?, one);
        assert_eq!(h.capture(Text(&a))?, one);
        assert_eq!(h.png(id)?, png);
        Ok(())
    }
}
