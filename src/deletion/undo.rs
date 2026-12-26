//! One explicitly requested, short-lived in-memory copy. This path never
//! serializes permissions or draft contents and is not used by retention.
use super::{Review, remove};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const LIMIT: usize = 16 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(60);

struct Row {
    id: i64,
    origin: String,
    body: String,
    tags: String,
    favorite: bool,
    created: i64,
    ordinal: i64,
    png: Option<Vec<u8>>,
}

pub struct Undo {
    path: PathBuf,
    rows: Vec<Row>,
    start: Instant,
    wall: SystemTime,
}

impl Review {
    pub fn undo_blocker(&self) -> Option<&'static str> {
        if !self.drafts.is_empty() {
            Some("请先处理关联草稿，再使用可撤销删除")
        } else if self.records.len() > 1000 {
            Some("可撤销删除每批最多 1000 条")
        } else {
            None
        }
    }

    pub fn delete_with_undo(self, path: &Path, ids: &HashSet<i64>) -> Result<Undo> {
        if let Some(reason) = self.undo_blocker() {
            anyhow::bail!(reason);
        }
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.pragma_update(None, "secure_delete", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        self.verify(&tx, ids)?;
        let mut rows = Vec::with_capacity(ids.len());
        let mut remaining = LIMIT;
        {
            let mut query = tx.prepare(
                "SELECT body,tags,favorite,created,ordinal,png FROM clips
                 LEFT JOIN images USING(id) WHERE id=?",
            )?;
            for (id, record) in self.records {
                let mut cursor = query.query([id])?;
                let r = cursor
                    .next()?
                    .ok_or_else(|| anyhow::anyhow!("记录已变化，未删除"))?;
                for col in [0, 1, 5] {
                    let n = r.get_ref(col)?.as_bytes_or_null()?.map_or(0, <[u8]>::len);
                    remaining = remaining
                        .checked_sub(n)
                        .ok_or_else(|| anyhow::anyhow!("超过 16 MiB，未删除，请分批操作"))?;
                }
                rows.push(Row {
                    id,
                    origin: record.origin,
                    body: r.get(0)?,
                    tags: r.get(1)?,
                    favorite: r.get(2)?,
                    created: r.get(3)?,
                    ordinal: r.get(4)?,
                    png: r.get(5)?,
                });
            }
        }
        remove(&tx, ids)?;
        tx.commit()?;
        Ok(Undo {
            path: path.to_owned(),
            rows,
            start: Instant::now(),
            wall: SystemTime::now(),
        })
    }
}

impl Undo {
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    /// Identity only, so a post-restore filter never retains clipboard payloads.
    pub fn identities(&self) -> crate::search::Identities {
        self.rows.iter().map(|r| (r.id, r.origin.clone())).collect()
    }

    pub fn single_id(&self) -> Option<i64> {
        match self.rows.as_slice() {
            [row] => Some(row.id),
            _ => None,
        }
    }

    pub fn remaining(&self) -> Duration {
        TTL.saturating_sub(self.start.elapsed().max(self.wall.elapsed().unwrap_or(TTL)))
    }

    pub fn restore(&mut self) -> Result<usize> {
        ensure!(!self.rows.is_empty(), "已恢复");
        let mut db = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(!self.remaining().is_zero(), "撤销已超时");
        {
            let mut insert=tx.prepare("INSERT INTO clips(id,body,tags,favorite,created,shared,share_until) VALUES(?,?,?,?,?,0,0)")?;
            let mut identity = tx.prepare("UPDATE archive_ids SET origin=? WHERE clip_id=?")?;
            // follow_promoted may assign a fresh position on INSERT.
            let mut order = tx.prepare("UPDATE clips SET ordinal=? WHERE id=?")?;
            let mut image = tx.prepare("INSERT INTO images(id,png) VALUES(?,?)")?;
            for row in &self.rows {
                insert.execute(params![
                    row.id,
                    row.body,
                    row.tags,
                    row.favorite,
                    row.created
                ])?;
                ensure!(
                    identity.execute(params![row.origin, row.id])? == 1,
                    "记录标识已变化"
                );
                order.execute(params![row.ordinal, row.id])?;
                if let Some(png) = &row.png {
                    image.execute(params![row.id, png])?;
                }
            }
        }
        tx.commit()?;
        let count = self.rows.len();
        self.rows.clear();
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{History, sharing::Term};

    #[test]
    fn restore_pixels_order_and_origin_without_access() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("db");
        let db = History::open(Connection::open(&path)?)?;
        let a = db.save(None, "文本 🔒", "tag")?;
        let b = db.save(None, "临时共享", "")?;
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let c = db.save_png(png, "截图", "设计")?;
        db.favorite(c)?;
        db.0.execute("UPDATE clips SET created=123,ordinal=id+5", [])?;
        db.set("mcp", "on")?;
        db.grant(&db.review(a)?, Term::UntilRevoked)?;
        db.grant(&db.review(b)?, Term::Hour)?;
        let origin = |id| {
            db.0.query_row(
                "SELECT origin FROM archive_ids WHERE clip_id=?",
                [id],
                |r| r.get::<_, String>(0),
            )
        };
        let original = origin(c)?;
        let ids = HashSet::from([a, b, c]);
        let mut undo = Review::prepare(&path, &ids)?.delete_with_undo(&path, &ids)?;
        assert_eq!(undo.count(), 3);
        assert!(db.body(a).is_err() && db.png(c).is_err());
        let fresh = db.save(None, "new", "")?;
        assert_eq!(undo.restore()?, 3);
        assert!(undo.restore().is_err());
        assert_eq!(db.body(fresh)?, "new");
        assert_eq!(db.body(a)?, "文本 🔒");
        assert_eq!(db.png(c)?, png);
        assert_eq!(origin(c)?, original);
        assert!(db.shared_query("")?.is_empty());
        assert_eq!(db.0.query_row("SELECT count(*) FROM clips WHERE created=123 AND ordinal=id+5 AND shared=0 AND share_until=0",[],|r| r.get::<_,i64>(0))?,3);
        assert_eq!(
            db.0.query_row(
                "SELECT tags FROM clips WHERE favorite=1 AND id=?",
                [c],
                |r| r.get::<_, String>(0)
            )?,
            "设计"
        );
        Ok(())
    }

    #[test]
    fn conflict_and_expiry_never_partially_restore() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("db");
        let db = History::open(Connection::open(&path)?)?;
        let a = db.save(None, "one", "")?;
        let b = db.save(None, "two", "")?;
        let ids = HashSet::from([a, b]);
        let mut undo = Review::prepare(&path, &ids)?.delete_with_undo(&path, &ids)?;
        let other = db.save(None, "imported", "")?;
        db.0.execute(
            "UPDATE archive_ids SET origin=? WHERE clip_id=?",
            params![undo.rows[1].origin, other],
        )?;
        assert!(undo.restore().is_err());
        assert!(db.body(a).is_err() && db.body(b).is_err());
        assert_eq!(db.body(other)?, "imported");
        db.0.execute("DELETE FROM clips WHERE id=?", [other])?;
        undo.wall -= TTL;
        assert!(undo.remaining().is_zero());
        assert!(undo.restore().is_err());
        assert!(db.body(a).is_err() && db.body(b).is_err());
        Ok(())
    }

    #[test]
    fn refuse_drafts_changes_and_over_budget_without_deletion() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("db");
        let db = History::open(Connection::open(&path)?)?;
        let a = db.save(None, "source", "")?;
        let ids = HashSet::from([a]);
        let prepare = || Review::prepare(&path, &ids);
        let review = prepare()?;
        db.favorite(a)?;
        assert!(review.delete_with_undo(&path, &ids).is_err());
        let mut draft = db.begin_edit(a)?;
        db.checkpoint(false, &mut draft, "unsaved", "")?;
        assert!(prepare()?.delete_with_undo(&path, &ids).is_err());
        assert!(db.has_draft(false)?);
        db.forget_draft(&draft)?;
        db.0.execute(
            "INSERT INTO images VALUES(?,zeroblob(?))",
            params![a, LIMIT],
        )?;
        let err = prepare()?.delete_with_undo(&path, &ids).err().unwrap();
        assert!(err.to_string().contains("16 MiB"));
        assert!(db.is_image(a)?);
        assert_eq!(db.body(a)?, "source");
        Ok(())
    }
}
