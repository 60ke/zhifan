// A batch acts on a snapshot of stable clip IDs, never row positions.
use super::{History, normalize};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use std::{collections::HashSet, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Favorite(bool),
    AddTags,
    RemoveTags,
    Revoke,
    Delete,
}

impl History {
    pub fn apply_batch(
        path: &Path,
        ids: &HashSet<i64>,
        change: Change,
        tags: &str,
    ) -> Result<usize> {
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.pragma_update(None, "secure_delete", true)?;
        Self::apply(&mut db, ids, change, tags)
    }

    fn apply(db: &mut Connection, ids: &HashSet<i64>, change: Change, tags: &str) -> Result<usize> {
        ensure!(!ids.is_empty(), "请先选择记录");
        ensure!(tags.len() <= 4096, "标签过长");
        let tags = normalize(tags);
        if matches!(change, Change::AddTags | Change::RemoveTags) {
            ensure!(!tags.is_empty(), "请输入标签");
            ensure!(tags.len() <= 512, "标签过长");
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut count = 0;
        {
            let mut read = tx.prepare(
                "SELECT tags,favorite,(shared=1 OR share_until>0) FROM clips WHERE id=?",
            )?;
            let mut write = tx.prepare(match change {
                Change::Favorite(_) => "UPDATE clips SET favorite=?2 WHERE id=?1",
                Change::Revoke => "UPDATE clips SET shared=0,share_until=0 WHERE id=?1",
                Change::Delete => "DELETE FROM clips WHERE id=?1",
                Change::AddTags | Change::RemoveTags => {
                    "UPDATE clips SET tags=?2, shared=0,share_until=0 WHERE id=?1"
                }
            })?;
            let mut remove_image = tx.prepare("DELETE FROM images WHERE id=?")?;
            let removed: HashSet<_> = tags.split_whitespace().collect();
            for &id in ids {
                let (old, star, shared): (String, bool, bool) = read
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(|e| {
                        if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
                            anyhow::anyhow!("选中记录已变化，请重新选择")
                        } else {
                            e.into()
                        }
                    })?;
                count += match change {
                    Change::Favorite(on) if star != on => write.execute(params![id, on])?,
                    Change::Revoke if shared => write.execute([id])?,
                    Change::Delete => {
                        remove_image.execute([id])?;
                        write.execute([id])?
                    }
                    Change::AddTags | Change::RemoveTags => {
                        let new = if change == Change::AddTags {
                            normalize(&format!("{old} {tags}"))
                        } else {
                            old.split_whitespace()
                                .filter(|v| !removed.contains(v))
                                .collect::<Vec<_>>()
                                .join(" ")
                        };
                        ensure!(new.len() <= 512, "合并后标签过长，本次未修改任何记录");
                        if new == old {
                            continue;
                        }
                        write.execute(params![id, new])?
                    }
                    _ => 0,
                };
            }
        }
        tx.commit()?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Change::*;

    #[test]
    fn batch_edits_only_selected_and_revokes_changed_shares() -> Result<()> {
        let mut h = History::open(Connection::open_in_memory()?)?;
        let a = h.save(None, "a", "设计")?;
        let b = h.save(None, "b", "客户 设计")?;
        let c = h.save(None, "c", "客户")?;
        h.set("mcp", "on")?;
        for id in [a, b, c] {
            h.grant(&h.review(id)?, crate::sharing::Term::Hour)?;
        }
        let ids = HashSet::from([a, b]);
        assert_eq!(History::apply(&mut h.0, &ids, AddTags, "#客户，客户")?, 1);
        let rows = h.list("", false)?;
        assert!(rows[0].shared && rows[1].shared && !rows[2].shared);
        assert_eq!(rows[2].tags, "设计 客户");
        assert_eq!(History::apply(&mut h.0, &ids, Favorite(true), "")?, 2);
        assert_eq!(h.list("", true)?.len(), 2);
        assert_eq!(History::apply(&mut h.0, &ids, Revoke, "")?, 1);
        assert_eq!(History::apply(&mut h.0, &ids, RemoveTags, "客户")?, 2);
        assert_eq!(h.list("#客户", false)?[0].id, c);
        assert_eq!(History::apply(&mut h.0, &ids, Favorite(false), "")?, 2);
        Ok(())
    }

    #[test]
    fn batch_is_atomic_and_deletes_image_and_archive_id() -> Result<()> {
        let mut h = History::open(Connection::open_in_memory()?)?;
        let a = h.save(None, "a", "")?;
        let b = h.save_png(
            include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")),
            "png",
            &"x".repeat(512),
        )?;
        let ids = HashSet::from([a, b]);
        assert!(History::apply(&mut h.0, &ids, AddTags, "extra").is_err());
        assert!(h.list("#extra", false)?.is_empty());
        assert!(History::apply(&mut h.0, &HashSet::from([a, b, 999]), Delete, "").is_err());
        assert!(h.is_image(b)?);
        assert_eq!(History::apply(&mut h.0, &ids, Delete, "")?, 2);
        assert!(!h.is_image(b)?);
        assert_eq!(
            h.0.query_row("SELECT count(*) FROM archive_ids", [], |r| r
                .get::<_, usize>(0))?,
            0
        );
        Ok(())
    }
}
