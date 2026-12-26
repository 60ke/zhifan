//! A deletion review contains only row identities, change tokens and counts.
//! It never pins a SQLite transaction while waiting for a user decision.
mod undo;
use super::History;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{collections::HashSet, path::Path};
pub use undo::Undo;

pub(super) fn migrate(db: &Connection) -> Result<()> {
    // Unedited text needs no extra row. Image bytes never cross the review
    // boundary, even for a selection containing thousands of large PNGs.
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS clip_changes(clip INTEGER PRIMARY KEY, stamp INTEGER NOT NULL);
        CREATE TRIGGER IF NOT EXISTS track_clip_edit AFTER UPDATE ON clips BEGIN
          INSERT INTO clip_changes VALUES(NEW.id, random())
            ON CONFLICT(clip) DO UPDATE SET stamp=excluded.stamp;
        END;
        CREATE TRIGGER IF NOT EXISTS track_image_insert AFTER INSERT ON images BEGIN
          INSERT INTO clip_changes VALUES(NEW.id, random())
            ON CONFLICT(clip) DO UPDATE SET stamp=excluded.stamp;
        END;
        CREATE TRIGGER IF NOT EXISTS track_image_edit AFTER UPDATE ON images BEGIN
          INSERT INTO clip_changes VALUES(NEW.id, random())
            ON CONFLICT(clip) DO UPDATE SET stamp=excluded.stamp;
        END;
        CREATE TRIGGER IF NOT EXISTS forget_clip_change AFTER DELETE ON clips BEGIN
          DELETE FROM clip_changes WHERE clip=OLD.id;
        END;",
    )?;
    Ok(())
}

#[derive(PartialEq)]
struct Record {
    origin: String,
    stamp: Option<i64>,
    image: bool,
}

#[derive(Default, PartialEq)]
pub struct Review {
    records: Vec<(i64, Record)>,
    drafts: Vec<(i64, String)>,
    favorites: usize,
    images: usize,
    shared: usize,
}

impl Review {
    pub fn summary(&self) -> String {
        format!(
            "收藏 {} · 图片 {} · 共享 {} · 暂存草稿 {}",
            self.favorites,
            self.images,
            self.shared,
            self.drafts.len()
        )
    }

    pub fn prepare_selection(
        path: &Path,
        ids: &HashSet<i64>,
        origins: &crate::search::Origins,
    ) -> Result<Self> {
        let review = Self::prepare(path, ids)?;
        for (id, record) in &review.records {
            origins.check(*id, &record.origin)?;
        }
        Ok(review)
    }

    pub fn prepare(path: &Path, ids: &HashSet<i64>) -> Result<Self> {
        let db = History::reader(path)?;
        let tx = db.0.unchecked_transaction()?;
        let review = Self::read(&tx, ids)?;
        tx.commit()?;
        Ok(review)
    }

    pub(super) fn read(db: &Connection, ids: &HashSet<i64>) -> Result<Self> {
        ensure!(!ids.is_empty(), "请先选择记录");
        let mut review = Self::default();
        let mut query = db.prepare(
            "SELECT a.origin, v.stamp, EXISTS(SELECT 1 FROM images WHERE id=c.id),
                    c.favorite, (c.shared=1 OR c.share_until>unixepoch())
             FROM clips c JOIN archive_ids a ON a.clip_id=c.id
             LEFT JOIN clip_changes v ON v.clip=c.id WHERE c.id=?",
        )?;
        let mut ordered: Vec<_> = ids.iter().copied().collect();
        ordered.sort_unstable();
        for id in ordered {
            let (record, favorite, shared) = query
                .query_row([id], |r| {
                    Ok((
                        Record {
                            origin: r.get(0)?,
                            stamp: r.get(1)?,
                            image: r.get(2)?,
                        },
                        r.get::<_, bool>(3)?,
                        r.get::<_, bool>(4)?,
                    ))
                })
                .optional()?
                .context("选中记录已删除，请重新核对")?;
            review.favorites += usize::from(favorite);
            review.images += usize::from(record.image);
            review.shared += usize::from(shared);
            review.records.push((id, record));
        }
        // There are at most two draft slots, one for each window.
        let mut drafts = db.prepare("SELECT clip,revision FROM drafts ORDER BY history")?;
        for item in drafts.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let item = item?;
            if ids.contains(&item.0) {
                review.drafts.push(item);
            }
        }
        Ok(review)
    }

    pub(super) fn verify(&self, db: &Connection, ids: &HashSet<i64>) -> Result<()> {
        ensure!(
            *self == Self::read(db, ids)?,
            "选中记录或草稿已变化，未删除，请重新核对"
        );
        Ok(())
    }

    pub fn confirm(self, path: &Path, ids: &HashSet<i64>) -> Result<usize> {
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.pragma_update(None, "secure_delete", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        self.verify(&tx, ids)?;
        let count = remove(&tx, ids)?;
        tx.commit()?;
        Ok(count)
    }
}

pub(super) fn remove(tx: &rusqlite::Transaction<'_>, ids: &HashSet<i64>) -> Result<usize> {
    let mut images = tx.prepare("DELETE FROM images WHERE id=?")?;
    let mut clips = tx.prepare("DELETE FROM clips WHERE id=?")?;
    for id in ids {
        images.execute([id])?;
        ensure!(clips.execute([id])? == 1, "记录已变化，未删除");
    }
    Ok(ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::Term;

    #[test]
    fn checked_batch_preserves_edits_and_ignores_unrelated_inserts() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("db");
        let h = History::open(Connection::open(&path)?)?;
        let a = h.save(None, "alpha", "a")?;
        let b = h.save_png(
            include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")),
            "beta",
            "",
        )?;
        let ids = HashSet::from([a, b]);
        let review = || Review::prepare(&path, &ids);
        let stale = review()?;
        h.save(Some(a), "changed", "a")?;
        assert!(stale.confirm(&path, &ids).is_err());
        assert!(h.is_image(b)?);
        let stale = review()?;
        h.0.execute(
            "UPDATE images SET png=zeroblob(length(png)) WHERE id=?",
            [b],
        )?;
        assert!(stale.confirm(&path, &ids).is_err());
        let stale = review()?;
        h.favorite(b)?;
        h.set("mcp", "on")?;
        h.grant(&h.review(a)?, Term::Hour)?;
        assert!(stale.confirm(&path, &ids).is_err());
        let stale = review()?;
        let mut draft = h.begin_edit(a)?;
        h.checkpoint(false, &mut draft, "draft", "a")?;
        assert!(stale.confirm(&path, &ids).is_err());
        assert!(h.has_draft(false)?);
        let plan = review()?;
        assert_eq!(plan.summary(), "收藏 1 · 图片 1 · 共享 1 · 暂存草稿 1");
        let fresh = h.save(None, "new", "")?;
        assert_eq!(plan.confirm(&path, &ids)?, 2);
        assert_eq!(h.body(fresh)?, "new");
        assert!(!h.has_draft(false)?);
        assert!(!h.is_image(b)?);
        assert_eq!(
            h.0.query_row("SELECT COUNT(*) FROM clip_changes", [], |r| r
                .get::<_, usize>(0))?,
            0
        );
        Ok(())
    }

    #[test]
    fn editor_rechecks_both_draft_slots() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        let id = h.save(None, "work", "")?;
        let editor = h.begin_edit(id)?;
        let mut other = h.begin_edit(id)?;
        h.checkpoint(true, &mut other, "before", "")?;
        let plan = h.review_deletion(&editor)?;
        h.checkpoint(true, &mut other, "newer", "")?;
        assert!(h.confirm_deletion(&editor, plan).is_err());
        assert_eq!(h.load_draft(true)?.1, "newer");
        let plan = h.review_deletion(&editor)?;
        h.confirm_deletion(&editor, plan)?;
        assert!(!h.has_draft(true)?);
        Ok(())
    }

    #[test]
    fn same_counts_different_rows_or_new_identity_cannot_be_confirmed() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("db");
        let h = History::open(Connection::open(&path)?)?;
        let a = h.save(None, "alpha", "")?;
        let b = h.save(None, "beta", "")?;
        let ids = HashSet::from([a]);
        assert!(
            Review::prepare(&path, &ids)?
                .confirm(&path, &HashSet::from([b]))
                .is_err()
        );
        let plan = Review::prepare(&path, &ids)?;
        h.delete(a)?;
        h.0.execute("INSERT INTO clips(id,body) VALUES(?,'replacement')", [a])?;
        assert!(plan.confirm(&path, &ids).is_err());
        assert_eq!(h.body(a)?, "replacement");
        Ok(())
    }
}
