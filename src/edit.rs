//! Optimistic editing across the dock, history window and other SQLite writers.
use super::{History, deletion::Review, normalize};
use anyhow::{Result, ensure};
use rusqlite::{Transaction, TransactionBehavior};
use std::collections::HashSet;

#[derive(PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub(crate) id: i64,
    pub(crate) origin: String,
    #[serde(skip)]
    pub(crate) revision: Option<String>,
    pub body: String,
    pub tags: String,
    pub image: bool,
    favorite: bool,
    shared: bool,
    until: i64,
    #[serde(default)]
    recorded: (i64, i64),
}

impl Snapshot {
    pub fn id(&self) -> i64 {
        self.id
    }
}

fn merge<'a>(field: &str, old: &str, current: &'a str, draft: &'a str) -> Result<&'a str> {
    if draft == old {
        return Ok(current);
    }
    ensure!(
        current == old || current == draft,
        "{field}已在其他窗口修改，草稿已保留，可另存为新记录"
    );
    Ok(draft)
}

impl History {
    pub fn begin_edit(&self, id: i64) -> Result<Snapshot> {
        self.0
            .query_row(
                "SELECT origin,body,tags,EXISTS(SELECT 1 FROM images WHERE id=clips.id),
             favorite,shared,share_until,created,ordinal FROM clips JOIN archive_ids ON clip_id=id WHERE id=?",
                [id],
                |r| {
                    Ok(Snapshot {
                        id,
                        origin: r.get(0)?,
                        revision: None,
                        body: r.get(1)?,
                        tags: r.get(2)?,
                        image: r.get(3)?,
                        favorite: r.get(4)?,
                        shared: r.get(5)?,
                        until: r.get(6)?,
                        recorded:(r.get(7)?,r.get(8)?),
                    })
                },
            )
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => anyhow::anyhow!("原记录已删除"),
                e => e.into(),
            })
    }

    pub fn commit_edit(&self, old: &Snapshot, body: &str, tags: &str) -> Result<()> {
        ensure!(tags.len() <= 4096, "标签过长");
        let tags = normalize(tags);
        // Acquire the write lock before reading the latest values. Never hold it
        // while the user is typing or waiting at a confirmation prompt.
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        let now = self.begin_edit(old.id)?;
        ensure!(
            old.origin == now.origin && old.image == now.image,
            "原记录已替换"
        );
        let body = merge("正文", &old.body, &now.body, body)?;
        let tags = merge("标签", &old.tags, &now.tags, &tags)?;
        if body != now.body || tags != now.tags {
            self.save(Some(old.id), body, tags)?;
        }
        self.forget_draft(old)?;
        tx.commit()?;
        Ok(())
    }

    pub fn copy_edit(&self, old: &Snapshot, body: &str, tags: &str) -> Result<i64> {
        // An image draft holds the caption, never the original PNG.
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        let id = self.save(None, body, tags)?;
        if old.image {
            ensure!(tx.execute(
            "INSERT INTO images SELECT ?,png FROM images JOIN archive_ids ON clip_id=id WHERE id=? AND origin=?",
            rusqlite::params![id,old.id,old.origin])?==1,"原图已删除或替换，无法另存图片");
        }
        self.forget_draft(old)?;
        tx.commit()?;
        Ok(id)
    }

    fn check_editor_snapshot(&self, old: &Snapshot) -> Result<()> {
        let mut current = self.begin_edit(old.id)?;
        current.revision = old.revision.clone();
        ensure!(*old == current, "记录已变化，请重新打开后确认删除");
        Ok(())
    }

    pub fn review_deletion(&self, old: &Snapshot) -> Result<Review> {
        let tx = self.0.unchecked_transaction()?;
        // Bind the review tokens to the content shown by this editor.
        self.check_editor_snapshot(old)?;
        let review = Review::read(&tx, &HashSet::from([old.id]))?;
        tx.commit()?;
        Ok(review)
    }

    pub fn delete_snapshot(&self, old: &Snapshot) -> Result<()> {
        self.confirm_deletion(old, self.review_deletion(old)?)
    }

    pub fn confirm_deletion(&self, old: &Snapshot, review: Review) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        self.check_editor_snapshot(old)?;
        review.verify(&tx, &HashSet::from([old.id]))?;
        self.delete_row(old.id)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn concurrent_windows() {
        let dir = tempfile::tempdir().unwrap();
        let open = || History::open(Connection::open(dir.path().join("db")).unwrap()).unwrap();
        let a = open();
        let b = open();
        let id = a.save(None, "first", "x").unwrap();
        let old = a.begin_edit(id).unwrap();
        b.save(Some(id), "first", "y").unwrap();
        a.commit_edit(&old, "second", "#x x").unwrap();
        assert!(a.commit_edit(&old, "third", "x").is_err());
        assert!(a.commit_edit(&old, "first", "z").is_err());
        assert!(a.review_deletion(&old).is_err());
        assert!(a.delete_snapshot(&old).is_err());
        let next = b.begin_edit(id).unwrap();
        assert_eq!((&*next.body, &*next.tags), ("second", "y"));
        b.save(Some(id), "third", "y").unwrap();
        a.commit_edit(&next, "second", "z").unwrap();
        assert_eq!(b.body(id).unwrap(), "third");
        let last = b.begin_edit(id).unwrap();
        assert_eq!(last.tags, "z");
        a.delete_snapshot(&last).unwrap();
        assert!(b.commit_edit(&last, "draft", "z").is_err());
        let new = b.copy_edit(&last, "draft", "z").unwrap();
        assert_eq!(a.body(new).unwrap(), "draft");
    }

    #[test]
    fn no_op_preserves_grant_and_failed_write_releases_lock() {
        let db = History::open(Connection::open_in_memory().unwrap()).unwrap();
        let id = db.save(None, "abc", "tag").unwrap();
        db.0.execute("UPDATE clips SET shared=1", []).unwrap();
        let old = db.begin_edit(id).unwrap();
        db.commit_edit(&old, "abc", "#tag tag").unwrap();
        assert!(db.commit_edit(&old, " ", "").is_err());
        assert!(db.begin_edit(id).unwrap().shared);
        db.0.execute("UPDATE clips SET favorite=1", []).unwrap();
        assert!(db.delete_snapshot(&old).is_err());
        db.commit_edit(&old, "updated", "tag").unwrap();
        let current = db.begin_edit(id).unwrap();
        assert!(current.favorite && !current.shared);
    }
}
