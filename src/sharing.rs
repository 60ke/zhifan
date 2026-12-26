// Keep timed grants separate from the legacy shared flag. An older MCP reader
// must never interpret a temporary grant as a permanent one.
use super::History;
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};

// The first clause matches the partial index. A timed grant can expire
// without any write, so the second clause must check the live clock.
pub(super) const ACTIVE_GRANT: &str =
    "(shared=1 OR share_until>0) AND (shared=1 OR share_until>unixepoch())";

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
    CREATE INDEX IF NOT EXISTS clips_grants_recent ON clips(created,ordinal,id)
      WHERE shared=1 OR share_until>0;
    -- A clip can cross the retention cutoff between hourly cleanups. Neither
    -- starring it nor extending retention may make an old grant visible again.
    CREATE TRIGGER IF NOT EXISTS revoke_aged_favorite AFTER UPDATE OF favorite ON clips
      WHEN NEW.favorite<>OLD.favorite AND (NEW.shared<>0 OR NEW.share_until<>0)
        AND OLD.created < unixepoch()-86400*(SELECT CAST(value AS INTEGER) FROM settings
          WHERE key='retention' AND value IN ('7','30','90'))
      BEGIN UPDATE clips SET shared=0,share_until=0 WHERE id=NEW.id; END;
    CREATE TRIGGER IF NOT EXISTS revoke_aged_retention BEFORE INSERT ON settings
      WHEN NEW.key='retention' AND EXISTS(SELECT 1 FROM settings WHERE key='retention'
        AND value IN ('7','30','90') AND value<>NEW.value)
      BEGIN
        UPDATE clips SET shared=0,share_until=0 WHERE favorite=0
          AND (shared<>0 OR share_until<>0) AND created < unixepoch()-86400*
          (SELECT CAST(value AS INTEGER) FROM settings WHERE key='retention');
      END;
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
    origin: String,
    pub body: String,
    pub tags: String,
}

impl History {
    pub fn review(&self, id: i64) -> Result<Review> {
        self.review_card(id, None)
    }

    pub fn review_card(&self, id: i64, expected: Option<&str>) -> Result<Review> {
        ensure!(
            self.setting("mcp").as_deref() == Some("on"),
            "请先在设置中启用 MCP"
        );
        let row = self.card_edit(id, expected)?;
        ensure!(!row.image, "图片不能共享");
        Ok(Review {
            id,
            origin: row.origin,
            body: row.body,
            tags: row.tags,
        })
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
             AND EXISTS(SELECT 1 FROM archive_ids WHERE clip_id=?2 AND origin=?5)
             AND (favorite OR created>=unixepoch()-86400*COALESCE(
                (SELECT CAST(value AS INTEGER) FROM settings WHERE key='retention'
                 AND value IN ('7','30','90')),1000000))
             AND (SELECT value FROM settings WHERE key='mcp')='on'",
            params![seconds,review.id,review.body,review.tags,review.origin])?;
        ensure!(
            updated == 1,
            "未共享，请返回列表重新核对记录、保留期限与 MCP 设置"
        );
        Ok(())
    }
    pub fn revoke(&self, id: i64) -> Result<()> {
        self.revoke_card(id, None)
    }
    pub fn revoke_card(&self, id: i64, expected: Option<&str>) -> Result<()> {
        let changed = self.0.execute(
            "UPDATE clips SET shared=0,share_until=0 WHERE id=?1
            AND (?2 IS NULL OR EXISTS(SELECT 1 FROM archive_ids WHERE clip_id=?1 AND origin=?2))",
            params![id, expected],
        )?;
        ensure!(changed == 1, "记录已删除或替换，请重新选择");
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
    fn identical_replacement_cannot_inherit_an_open_review_or_card_actions() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        h.set("mcp", "on")?;
        let id = h.save(None, "same", "same")?;
        let review = h.review(id)?;
        let old = Some(review.origin.as_str());
        h.delete(id)?;
        h.0.execute(
            "INSERT INTO clips(id,body,tags) VALUES(?,'same','same')",
            [id],
        )?;
        for term in [Term::QuarterHour, Term::Hour, Term::UntilRevoked] {
            assert!(h.grant(&review, term).is_err());
        }
        assert!(h.shared_query("")?.is_empty());
        assert!(h.review_card(id, old).is_err());
        assert!(h.card_edit(id, old).is_err());
        assert!(h.card_tags(id, old).is_err());
        assert!(h.set_card_favorite(id, true, old).is_err());
        assert!(!h.is_favorite(id)?);
        let fresh = h.review(id)?;
        let current = Some(fresh.origin.as_str());
        h.set_card_favorite(id, true, current)?;
        h.grant(&fresh, Term::Hour)?;
        assert!(h.revoke_card(id, old).is_err());
        assert_eq!(h.shared_query("")?.len(), 1);
        h.revoke_card(id, current)?;
        assert!(h.shared_query("")?.is_empty());
        Ok(())
    }

    #[test]
    fn longer_retention_does_not_grant_access_again() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        h.set("mcp", "on")?;
        h.cleanup(Some("7"))?;
        let old = h.save(None, "old", "")?;
        let kept = h.save(None, "kept", "")?;
        h.favorite(kept)?;
        for id in [old, kept] {
            h.grant(&h.review(id)?, Term::Hour)?;
        }
        h.0.execute("UPDATE clips SET created=unixepoch()-8*86400", [])?;
        assert_eq!(h.shared_query("")?.len(), 1);
        h.confirm_cleanup(h.preview_cleanup("30")?)?;
        assert_eq!(h.list("", false)?.len(), 2);
        assert_eq!(h.shared_query("")?.len(), 1);
        assert_eq!(h.shared_query("")?[0].id, kept);
        Ok(())
    }

    #[test]
    fn changing_favorites_does_not_restore_retention_hidden_shares() -> Result<()> {
        use crate::batch::Change;
        use std::collections::HashSet;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let h = History::open(Connection::open(&path)?)?;
        h.set("mcp", "on")?;
        h.set("retention", "7")?;
        let old = h.save(None, "old", "")?;
        let timed = h.save(None, "timed", "")?;
        let recent = h.save(None, "recent", "")?;
        h.grant(&h.review(old)?, Term::UntilRevoked)?;
        for id in [timed, recent] {
            h.grant(&h.review(id)?, Term::Hour)?;
        }
        h.0.execute(
            "UPDATE clips SET created=unixepoch()-8*86400 WHERE id<>?",
            [recent],
        )?;
        assert_eq!(h.shared_query("")?.len(), 1);
        h.favorite(old)?;
        assert!(h.shared_query("old")?.is_empty());
        let ids = HashSet::from([timed, recent]);
        let origins = crate::search::Origins::all(&h.0)?;
        assert_eq!(
            History::apply_batch(&path, &ids, Change::Favorite(true), "", &origins)?,
            2
        );
        assert_eq!(h.shared_query("")?.len(), 1);
        assert_eq!(h.shared_query("")?[0].id, recent);
        h.grant(&h.review(timed)?, Term::UntilRevoked)?;
        assert_eq!(h.shared_query("")?.len(), 2);
        History::apply_batch(&path, &ids, Change::Favorite(false), "", &origins)?;
        assert!(!h.list("timed", false)?[0].shared);
        assert!(h.grant(&h.review(timed)?, Term::Hour).is_err());
        assert_eq!(h.shared_query("")?[0].id, recent);
        Ok(())
    }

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
