//! Opt-in recovery. Only the two editors can access these slots. The original
//! snapshot is needed for conflict detection after a restart.
use crate::{History, edit::Snapshot};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS drafts(
        history INTEGER PRIMARY KEY CHECK(history IN (0,1)),
        revision TEXT NOT NULL UNIQUE, clip INTEGER NOT NULL, original TEXT NOT NULL,
        body TEXT NOT NULL, tags TEXT NOT NULL, expires INTEGER NOT NULL);
        CREATE TRIGGER IF NOT EXISTS remove_clip_drafts AFTER DELETE ON clips BEGIN
            DELETE FROM drafts WHERE clip=OLD.id;
        END;",
    )?;
    Ok(())
}

impl History {
    pub fn expire_drafts(&self) -> Result<usize> {
        Ok(self
            .0
            .execute("DELETE FROM drafts WHERE expires<=unixepoch()", [])?)
    }

    pub fn has_draft(&self, history: bool) -> Result<bool> {
        Ok(self
            .0
            .prepare("SELECT 1 FROM drafts WHERE history=? AND expires>unixepoch()")?
            .exists([history])?)
    }

    pub fn load_draft(&self, history: bool) -> Result<(Snapshot, String, String)> {
        let sql = "SELECT revision,original,body,tags FROM drafts
                   WHERE history=? AND expires>unixepoch()";
        let (revision, json, body, tags): (String, String, String, String) = self
            .0
            .query_row(sql, [history], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?
            .context("草稿已过期或已清除")?;
        let mut old: Snapshot = serde_json::from_str(&json)?;
        old.revision = Some(revision);
        Ok((old, body, tags))
    }

    pub fn forget_draft(&self, old: &Snapshot) -> Result<()> {
        if let Some(rev) = &old.revision {
            self.0
                .execute("DELETE FROM drafts WHERE revision=?", [rev])?;
        }
        Ok(())
    }

    pub fn checkpoint(
        &self,
        history: bool,
        old: &mut Snapshot,
        body: &str,
        tags: &str,
    ) -> Result<()> {
        if body == old.body && tags == old.tags {
            self.forget_draft(old)?;
            old.revision = None;
            return Ok(());
        }
        ensure!(
            body.len() <= 262144 && tags.len() <= 4096,
            "内容过长，最新修改未暂存"
        );
        // Match both the clip origin and the previous draft revision. Another
        // running client must never have its pending changes silently replaced.
        let revision: Option<String> = self
            .0
            .query_row(
                "INSERT INTO drafts(history,revision,clip,original,body,tags,expires)
             SELECT ?1,lower(hex(randomblob(16))),?2,?3,?4,?5,unixepoch()+86400
             WHERE EXISTS(SELECT 1 FROM archive_ids WHERE clip_id=?2 AND origin=?6)
             ON CONFLICT(history) DO UPDATE SET revision=excluded.revision,
               clip=excluded.clip,original=excluded.original,body=excluded.body,
               tags=excluded.tags,expires=excluded.expires
             WHERE drafts.revision=?7 OR drafts.expires<=unixepoch()
             RETURNING revision",
                params![
                    history,
                    old.id,
                    serde_json::to_string(old)?,
                    body,
                    tags,
                    old.origin,
                    old.revision
                ],
                |r| r.get(0),
            )
            .optional()?;
        old.revision = Some(revision.context("原记录已删除或已有其他草稿，最新修改未暂存")?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_is_private_and_preserves_the_edit_base() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let open = || History::open(Connection::open(dir.path().join("db"))?);
        let db = open()?;
        let id = db.save(None, "public", "tag")?;
        db.set("mcp", "on")?;
        db.0.execute("UPDATE clips SET shared=1", [])?;
        let mut old = db.begin_edit(id)?;
        db.checkpoint(false, &mut old, "private-draft", "tag")?;
        let mut other = db.begin_edit(id)?;
        assert!(
            db.checkpoint(false, &mut other, "overwrite", "tag")
                .is_err()
        );
        db.checkpoint(true, &mut other, "second-draft", "tag")?;
        drop(db);
        let db = open()?;
        assert_eq!(db.body(id)?, "public");
        assert!(db.shared_query("draft")?.is_empty());
        assert_eq!(db.shared_query("")?[0].body, "public");
        let out = dir.path().join("archive.json");
        db.export_archive(&out)?;
        assert!(!std::fs::read_to_string(out)?.contains("draft"));
        let (restored, body, tags) = db.load_draft(false)?;
        assert_eq!(body, "private-draft");
        db.save(Some(id), "concurrent", "tag")?;
        assert!(db.commit_edit(&restored, &body, &tags).is_err());
        assert!(db.has_draft(false)?);
        db.copy_edit(&restored, &body, &tags)?;
        assert!(!db.has_draft(false)? && db.has_draft(true)?);
        db.delete(id)?;
        assert!(!db.has_draft(true)?);
        Ok(())
    }
    #[test]
    fn clear_expire_and_undo() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        let id = db.save(None, "text", "")?;
        let mut s = db.begin_edit(id)?;
        db.checkpoint(false, &mut s, "", "")?;
        db.checkpoint(false, &mut s, "text", "")?;
        assert!(!db.has_draft(false)?);
        db.checkpoint(false, &mut s, "new", "")?;
        db.0.execute("UPDATE drafts SET expires=0", [])?;
        assert!(db.load_draft(false).is_err());
        assert_eq!(db.expire_drafts()?, 1);
        db.checkpoint(false, &mut s, "new", "")?;
        db.commit_edit(&s, "new", "")?;
        assert!(!db.has_draft(false)?);
        Ok(())
    }
}
