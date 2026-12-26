// Keep timed grants separate from the legacy shared flag. An older MCP reader
// must never interpret a temporary grant as a permanent one.
use super::History;
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};

pub(super) fn has_deadline(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('clips') WHERE name='share_until')",
        [],
        |r| r.get(0),
    )?)
}

pub(super) fn migrate(db: &Connection) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    if !has_deadline(&tx)? {
        tx.execute(
            "ALTER TABLE clips ADD COLUMN share_until INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    tx.execute_batch("CREATE INDEX IF NOT EXISTS clips_deadline ON clips(share_until) WHERE share_until>0;
    CREATE TRIGGER IF NOT EXISTS revoke_changed_share AFTER UPDATE OF body,tags ON clips
      WHEN (OLD.body IS NOT NEW.body OR OLD.tags IS NOT NEW.tags) AND (NEW.shared<>0 OR NEW.share_until<>0)
      BEGIN UPDATE clips SET shared=0,share_until=0 WHERE id=NEW.id; END;")?;
    tx.commit()?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Term {
    QuarterHour,
    Hour,
    UntilRevoked,
}

pub struct Review {
    id: i64,
    pub body: String,
    pub tags: String,
}

impl History {
    pub fn review(&self, id: i64) -> Result<Review> {
        ensure!(
            self.setting("mcp").as_deref() == Some("on"),
            "请先在设置中启用 MCP"
        );
        ensure!(!self.is_image(id)?, "图片不能共享");
        Ok(self
            .0
            .query_row("SELECT body,tags FROM clips WHERE id=?", [id], |r| {
                Ok(Review {
                    id,
                    body: r.get(0)?,
                    tags: r.get(1)?,
                })
            })?)
    }
    pub fn grant(&self, review: &Review, term: Term) -> Result<()> {
        let seconds = match term {
            Term::QuarterHour => 900,
            Term::Hour => 3600,
            Term::UntilRevoked => 0,
        };
        let updated=self.0.execute(
            "UPDATE clips SET shared=(?1=0), share_until=CASE WHEN ?1>0 THEN unixepoch()+?1 ELSE 0 END
             WHERE id=?2 AND body=?3 AND tags=?4 AND NOT EXISTS(SELECT 1 FROM images WHERE id=?2)
             AND (SELECT value FROM settings WHERE key='mcp')='on'",
            params![seconds,review.id,review.body,review.tags])?;
        ensure!(updated == 1, "内容或 MCP 设置已变化，请返回后重新确认");
        Ok(())
    }
    pub fn revoke(&self, id: i64) -> Result<()> {
        self.0
            .execute("UPDATE clips SET shared=0,share_until=0 WHERE id=?", [id])?;
        Ok(())
    }
    pub fn revoke_all(&self) -> Result<usize> {
        Ok(self.0.execute(
            "UPDATE clips SET shared=0,share_until=0 WHERE shared=1 OR share_until>0",
            [],
        )?)
    }
    // MCP checks the deadline in SQL on every read, even if the GUI isn't running.
    pub fn clear_expired_shares(&self) -> Result<usize> {
        if !self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM clips WHERE share_until>0 AND share_until<=unixepoch())",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(0);
        }
        Ok(self.0.execute(
            "UPDATE clips SET share_until=0 WHERE share_until>0 AND share_until<=unixepoch()",
            [],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiration_works_without_a_running_gui() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        let id = h.save(None, "公开内容", "设计")?;
        assert!(h.review(id).is_err());
        h.set("mcp", "on")?;
        let review = h.review(id)?;
        h.grant(&review, Term::QuarterHour)?;
        let (flag, left): (bool, i64) = h.0.query_row(
            "SELECT shared,share_until-unixepoch() FROM clips",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert!(!flag && (899..=900).contains(&left));
        assert!(h.list("", false)?[0].expires.is_some());
        assert_eq!(h.shared_query("")?.len(), 1);
        h.0.execute("UPDATE clips SET share_until=unixepoch()", [])?;
        assert!(h.shared_query("")?.is_empty());
        assert!(!h.list("", false)?[0].shared);
        assert_eq!(h.clear_expired_shares()?, 1);
        h.grant(&review, Term::Hour)?;
        assert_eq!(h.revoke_all()?, 1);
        assert!(h.shared_query("")?.is_empty());
        Ok(())
    }

    #[test]
    fn changed_snapshot_and_disabled_service_cannot_be_granted() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        h.set("mcp", "on")?;
        let id = h.save(None, "original", "a")?;
        let review = h.review(id)?;
        h.set("mcp", "off")?;
        assert!(h.grant(&review, Term::Hour).is_err());
        h.set("mcp", "on")?;
        h.save(Some(id), "edited", "a")?;
        assert!(h.grant(&review, Term::UntilRevoked).is_err());
        h.save(Some(id), "original", "b")?;
        assert!(h.grant(&review, Term::Hour).is_err());
        h.grant(&h.review(id)?, Term::Hour)?;
        h.0.execute("UPDATE clips SET tags='changed'", [])?;
        assert!(h.shared_query("")?.is_empty());
        Ok(())
    }
}
