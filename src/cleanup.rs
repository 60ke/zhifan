//! The confirmation dialog never holds a write lock. Reject a stale preview
//! even if the replacement records happen to have the same count.
use super::History;
use anyhow::{Result, ensure};
use rusqlite::{Transaction, TransactionBehavior};

pub struct Plan {
    action: &'static str,
    count: usize,
    cutoff: i64,
    changes: u64,
    version: i64,
}

impl Plan {
    pub fn action(&self) -> &'static str {
        self.action
    }
    pub fn count(&self) -> usize {
        self.count
    }
}

impl History {
    fn cutoff(&self, action: &str) -> Result<i64> {
        match action {
            "clear" | "revoke" => Ok(i64::MAX),
            "7" | "30" | "90" => {
                Ok(self
                    .0
                    .query_row("SELECT unixepoch()-?*86400", [action], |r| r.get(0))?)
            }
            _ => anyhow::bail!("无效保留期限"),
        }
    }
    // Read inside the archive transaction. A failed policy lookup must never
    // silently turn a limited retention period into unlimited export.
    pub(super) fn archive_cutoff(&self) -> Result<Option<i64>> {
        let policy: Option<String> = self.0.query_row(
            "SELECT (SELECT value FROM settings WHERE key='retention')",
            [],
            |row| row.get(0),
        )?;
        match policy.as_deref() {
            None | Some("forever") => Ok(None),
            Some(days @ ("7" | "30" | "90")) => Ok(Some(self.cutoff(days)?)),
            _ => anyhow::bail!("保留期限无效，请在设置中重新选择"),
        }
    }

    pub fn preview_cleanup(&self, action: &'static str) -> Result<Plan> {
        let tx = self.0.unchecked_transaction()?;
        let version = self.data_version()?;
        let cutoff = self.cutoff(action)?;
        let count = if action == "revoke" {
            tx.query_row(
                "SELECT count(*) FROM clips WHERE shared=1 OR share_until>0",
                [],
                |r| r.get(0),
            )?
        } else {
            tx.query_row(
                "SELECT count(*) FROM clips WHERE favorite=0 AND created<?",
                [cutoff],
                |r| r.get(0),
            )?
        };
        tx.commit()?;
        Ok(Plan {
            action,
            count,
            cutoff,
            changes: self.0.total_changes(),
            version,
        })
    }

    pub fn confirm_cleanup(&self, plan: Plan) -> Result<usize> {
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        ensure!(
            plan.changes == self.0.total_changes() && plan.version == self.data_version()?,
            "确认期间数据已变化，操作已取消，请重新核对"
        );
        let changed = if plan.action == "revoke" {
            self.revoke_all()?
        } else {
            if plan.action != "clear" {
                self.set("retention", plan.action)?;
            }
            self.remove_before(plan.cutoff)?
        };
        ensure!(changed == plan.count, "记录数量已变化，请重新核对");
        tx.commit()?;
        Ok(changed)
    }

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
        let action = self.setting("retention");
        let count = match (policy, action.as_deref()) {
            (Some("clear"), _) => self.remove_before(i64::MAX)?,
            (_, Some(days @ ("7" | "30" | "90"))) => self.remove_before(self.cutoff(days)?)?,
            _ => 0,
        };
        tx.commit()?;
        Ok(count)
    }

    fn remove_before(&self, cutoff: i64) -> Result<usize> {
        let count = self
            .0
            .execute("DELETE FROM clips WHERE favorite=0 AND created<?", [cutoff])?;
        if count > 0 {
            self.0.execute(
                "DELETE FROM images WHERE NOT EXISTS(SELECT 1 FROM clips WHERE clips.id=images.id)",
                [],
            )?;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    #[test]
    fn confirm_rejects_concurrent_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("db");
        let h = History::open(Connection::open(&path)?)?;
        let a = h.save(None, "a", "")?;
        let b = h.save(None, "b", "")?;
        h.favorite(a)?;
        let plan = h.preview_cleanup("clear")?;
        assert_eq!(plan.count, 1);
        h.save(None, "fresh", "")?;
        assert!(h.confirm_cleanup(plan).is_err());
        let next = h.preview_cleanup("clear")?;
        Connection::open(&path)?.execute("UPDATE clips SET body='changed' WHERE id=?", [b])?;
        assert!(h.confirm_cleanup(next).is_err());
        assert_eq!(h.list("", false)?.len(), 3);
        assert_eq!(h.confirm_cleanup(h.preview_cleanup("clear")?)?, 2);
        assert_eq!(h.body(a)?, "a");
        Ok(())
    }
    #[test]
    fn retention_and_revoke_are_separate() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        h.save(None, "old", "")?;
        h.0.execute("UPDATE clips SET created=unixepoch()-864000,shared=1", [])?;
        h.save(None, "new", "")?;
        let plan = h.preview_cleanup("7")?;
        assert_eq!(plan.count, 1);
        assert!(h.setting("retention").is_none());
        assert_eq!(h.confirm_cleanup(h.preview_cleanup("revoke")?)?, 1);
        assert!(h.confirm_cleanup(plan).is_err());
        assert!(h.setting("retention").is_none());
        assert_eq!(h.confirm_cleanup(h.preview_cleanup("7")?)?, 1);
        assert_eq!(h.setting("retention").as_deref(), Some("7"));
        Ok(())
    }
}
