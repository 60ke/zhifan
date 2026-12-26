//! Optimistic editing across the dock, history window and other SQLite writers.
use super::{CheckedPng, History, deletion::Review, normalize};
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

/// Only retain what the tag menu displays and the stable record identity.
#[derive(PartialEq, Eq)]
pub struct TagSnapshot {
    id: i64,
    origin: String,
    pub tags: String,
}

impl TagSnapshot {
    pub fn id(&self) -> i64 {
        self.id
    }

    pub fn matches(&self, edit: &Snapshot) -> bool {
        self.id == edit.id && self.origin == edit.origin && self.tags == edit.tags
    }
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

#[derive(Debug, PartialEq, Eq)]
pub enum EditOutcome {
    Saved,
    MergedTags,
}

// Original tags must survive in order on both sides. A rename, removal or
// reordering is ambiguous and must not be undone by a stale editor.
fn additions_only(old: &str, edited: &str) -> bool {
    let mut remaining = edited.split(' ');
    old.split(' ')
        .filter(|t| !t.is_empty())
        .all(|t| remaining.any(|item| item == t))
}

impl History {
    pub fn tag_snapshot(&self, id: i64) -> Result<TagSnapshot> {
        Ok(self.0.query_row(
            "SELECT origin,tags FROM clips JOIN archive_ids ON clip_id=id WHERE id=?",
            [id],
            |r| {
                Ok(TagSnapshot {
                    id,
                    origin: r.get(0)?,
                    tags: r.get(1)?,
                })
            },
        )?)
    }

    pub fn card_tags(&self, id: i64, expected: Option<&str>) -> Result<TagSnapshot> {
        let snapshot = self.tag_snapshot(id)?;
        ensure!(
            expected.is_none_or(|origin| origin == snapshot.origin),
            "记录已替换，请重新选择"
        );
        Ok(snapshot)
    }

    pub fn card_edit(&self, id: i64, expected: Option<&str>) -> Result<Snapshot> {
        let row = self.begin_edit(id)?;
        ensure!(
            expected.is_none_or(|origin| origin == row.origin),
            "记录已替换，请重新选择"
        );
        Ok(row)
    }

    pub fn card_content(&self, id: i64, expected: Option<&str>) -> Result<(String, bool, String)> {
        let row = self.card_edit(id, expected)?;
        Ok((row.body, row.image, row.origin))
    }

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

    pub fn commit_edit(&self, old: &Snapshot, body: &str, tags: &str) -> Result<EditOutcome> {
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
        let combined;
        let (tags, outcome) = if tags != old.tags
            && now.tags != old.tags
            && tags != now.tags
            && additions_only(&old.tags, &now.tags)
            && additions_only(&old.tags, &tags)
        {
            combined = normalize(&format!("{} {tags}", now.tags));
            ensure!(
                combined.len() <= 512,
                "合并后标签过长，请精简标签或另存为新记录"
            );
            (combined.as_str(), EditOutcome::MergedTags)
        } else {
            (
                merge("标签", &old.tags, &now.tags, &tags)?,
                EditOutcome::Saved,
            )
        };
        if body != now.body || tags != now.tags {
            self.save(Some(old.id), body, tags)?;
        }
        self.forget_draft(old)?;
        tx.commit()?;
        Ok(outcome)
    }

    pub fn copy_edit(&self, old: &Snapshot, body: &str, tags: &str) -> Result<i64> {
        let image = if old.image {
            Some(CheckedPng::new(self.png(old.id)?)?)
        } else {
            None
        };
        self.copy_checked_edit(old, body, tags, image.as_ref())
    }

    /// Validate pixels before taking the write lock. Bind the insert to the
    /// exact bytes checked by the worker, even if a repair kept the same ID.
    pub fn copy_checked_edit(
        &self,
        old: &Snapshot,
        body: &str,
        tags: &str,
        image: Option<&CheckedPng>,
    ) -> Result<i64> {
        ensure!(old.image == image.is_some(), "原图校验未完成");
        let tx = Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        let id = self.save(None, body, tags)?;
        if let Some(png) = image {
            ensure!(
                tx.execute(
                    "INSERT INTO images SELECT ?1,i.png FROM images i
                 JOIN archive_ids a ON a.clip_id=i.id
                 WHERE i.id=?2 AND a.origin=?3 AND i.png=?4",
                    rusqlite::params![id, old.id, old.origin, png.bytes()]
                )? == 1,
                "原图已删除或替换，未另存图片"
            );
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
    fn displayed_card_rejects_reused_id_during_text_and_png_reads() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        let id = db.save(None, "initial", "")?;
        let matcher = crate::search::Search::default().compile()?;
        let (_, origin) = matcher.card(&db, id)?;
        db.save(Some(id), "edited", "")?;
        assert_eq!(db.card_content(id, Some(&origin))?.0, "edited");
        db.delete(id)?;
        db.0.execute("INSERT INTO clips(id,body) VALUES(?,'replacement')", [id])?;
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        db.attach_png(id, png)?;
        assert!(!db.same_clip(id, &origin)?);
        assert!(db.card_content(id, Some(&origin)).is_err());
        assert!(db.card_png(id, &origin).is_err());
        let (_, fresh) = matcher.card(&db, id)?;
        assert!(db.card_content(id, Some(&fresh))?.1);
        assert_eq!(db.card_png(id, &fresh)?, png);
        Ok(())
    }

    #[test]
    fn tag_menu_tracks_origin_and_labels_only() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        let id = db.save(None, "initial", "设计")?;
        let menu = db.tag_snapshot(id)?;
        db.save(Some(id), "updated", "设计")?;
        db.set_favorite(id, true)?;
        assert!(menu.matches(&db.begin_edit(id)?));
        assert!(menu == db.tag_snapshot(id)?);
        db.save(Some(id), "updated", "设计 工作")?;
        assert!(!menu.matches(&db.begin_edit(id)?));
        assert!(menu != db.tag_snapshot(id)?);
        db.delete(id)?;
        assert!(db.tag_snapshot(id).is_err());
        db.0.execute(
            "INSERT INTO clips(id,body,tags) VALUES(?,'initial','设计')",
            [id],
        )?;
        assert!(!menu.matches(&db.begin_edit(id)?));
        assert!(menu != db.tag_snapshot(id)?);
        Ok(())
    }

    #[test]
    fn concurrent_additions_keep_order_and_revoke_only_on_change() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        for base in ["", "工作 资料"] {
            let id = db.save(None, "initial", base)?;
            let old = db.begin_edit(id)?;
            let first = format!("AI {base} 知返");
            db.commit_edit(&old, "changed", &first)?;
            db.0.execute("UPDATE clips SET shared=1 WHERE id=?", [id])?;
            db.commit_edit(&old, "initial", &format!("{base} #AI"))?;
            assert!(db.begin_edit(id)?.shared);
            let result = db.commit_edit(&old, "initial", &format!("{base} #知返，设计 AI ai"))?;
            assert_eq!(result, EditOutcome::MergedTags);
            let current = db.begin_edit(id)?;
            assert_eq!(current.tags, normalize(&format!("{first} 设计 ai")));
            assert_eq!(current.body, "changed");
            assert!(!current.shared);
        }
        Ok(())
    }

    #[test]
    fn ambiguous_tags_or_overflow_preserve_protected_draft() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        for (first, second) in [
            ("a".to_string(), "a b c".to_string()),
            ("a b c".into(), "a renamed".into()),
            ("b a".into(), "a b c".into()),
            (
                format!("a b {}", "x".repeat(300)),
                format!("a b {}", "y".repeat(300)),
            ),
        ] {
            let id = db.save(None, "before", "a b")?;
            let mut old = db.begin_edit(id)?;
            db.checkpoint(false, &mut old, "draft", &second)?;
            db.save(Some(id), "before", &first)?;
            let (snapshot, body, tags) = db.load_draft(false)?;
            assert!(db.commit_edit(&snapshot, &body, &tags).is_err());
            let current = db.begin_edit(id)?;
            assert_eq!(current.body, "before");
            assert_eq!(current.tags, first);
            assert_eq!(db.load_draft(false)?.2, second);
            db.forget_draft(&snapshot)?;
        }
        Ok(())
    }

    #[test]
    fn image_copy_rejects_corruption_and_replacement_without_losing_draft() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let id = db.save_png(bytes, "source", "")?;
        let mut old = db.begin_edit(id)?;
        db.checkpoint(true, &mut old, "caption", "tag")?;
        let checked = CheckedPng::new(db.png(id)?)?;
        db.0.execute("UPDATE images SET png=substr(png,1,33)", [])?;
        assert!(db.copy_edit(&old, "caption", "tag").is_err());
        db.0.execute("UPDATE images SET png=zeroblob(8388609)", [])?;
        assert!(db.copy_edit(&old, "caption", "tag").is_err());
        db.0.execute(
            "UPDATE images SET png=?",
            [include_bytes!("../design/B0.png").as_slice()],
        )?;
        assert!(
            db.copy_checked_edit(&old, "caption", "tag", Some(&checked))
                .is_err()
        );
        assert!(db.copy_checked_edit(&old, "caption", "tag", None).is_err());
        assert_eq!(db.load_draft(true)?.1, "caption");
        assert_eq!(db.list("", false)?.len(), 1);
        db.0.execute("UPDATE images SET png=?", [bytes.as_slice()])?;
        let copy = db.copy_checked_edit(&old, "caption", "tag", Some(&checked))?;
        assert_eq!(db.png(copy)?, bytes);
        assert!(!db.has_draft(true)?);
        Ok(())
    }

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
