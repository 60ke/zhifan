//! Rename an exact spelling across history, independently of the current search.
//! Recheck the affected records under a write lock before changing any of them.
use crate::History;
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use std::path::Path;

#[derive(PartialEq)]
struct Entry {
    id: i64,
    origin: String,
    stamp: Option<i64>,
    shared: bool,
}

#[derive(PartialEq)]
pub struct Rename {
    from: String,
    to: String,
    entries: Vec<Entry>,
    existing: usize,
    overlap: usize,
    grants: usize,
}

fn replace(tags: &str, from: &str, to: &str) -> String {
    let mut emitted = false;
    tags.split_whitespace()
        .filter_map(|name| {
            if name != from && name != to {
                Some(name)
            } else if emitted {
                None
            } else {
                emitted = true;
                Some(to)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Rename {
    pub fn prepare(path: &Path, from: &str, to: &str) -> Result<Self> {
        let to = to.trim().trim_start_matches('#');
        ensure!(
            !from.is_empty()
                && !to.is_empty()
                && !to.contains(['，', ','])
                && !to.contains(char::is_control)
                && !to.contains(char::is_whitespace),
            "请输入一个标签，不能包含空格、逗号或控制字符"
        );
        ensure!(from != to, "请输入不同的标签名");
        ensure!(to.len() <= 512, "新名称超过 512 字节");
        Self::read(&History::reader(path)?.0, from, to)
    }

    fn read(db: &Connection, from: &str, to: &str) -> Result<Self> {
        let mut result = Self {
            from: from.into(),
            to: to.into(),
            entries: vec![],
            existing: 0,
            overlap: 0,
            grants: 0,
        };
        let mut stmt=db.prepare(
            "SELECT c.tags,c.id,a.origin,v.stamp,(c.shared=1 OR c.share_until>unixepoch())
             FROM clips c JOIN archive_ids a ON a.clip_id=c.id LEFT JOIN clip_changes v ON v.clip=c.id
             WHERE instr(c.tags,?1)>0 OR instr(c.tags,?2)>0 ORDER BY c.id")?;
        let mut rows = stmt.query([from, to])?;
        while let Some(row) = rows.next()? {
            let tags = row.get_ref(0)?.as_str()?;
            let existing = tags.split_whitespace().any(|t| t == to);
            result.existing += usize::from(existing);
            if !tags.split_whitespace().any(|t| t == from) {
                continue;
            }
            ensure!(
                replace(tags, from, to).len() <= 512,
                "改名后有记录的标签超过 512 字节，请缩短名称"
            );
            let entry = Entry {
                id: row.get(1)?,
                origin: row.get(2)?,
                stamp: row.get(3)?,
                shared: row.get(4)?,
            };
            result.overlap += usize::from(existing);
            result.grants += usize::from(entry.shared);
            result.entries.push(entry);
        }
        ensure!(
            !result.entries.is_empty(),
            "原标签已不存在，请重新打开标签列表"
        );
        Ok(result)
    }

    pub fn destination(&self) -> &str {
        &self.to
    }
    pub fn merging(&self) -> bool {
        self.existing > 0
    }
    pub fn summary(&self) -> String {
        format!(
            "修改 {} 条 · 其中 {} 条需去重 · 撤销 {} 条 MCP 共享",
            self.entries.len(),
            self.overlap,
            self.grants
        )
    }
    pub fn confirm(self, path: &Path) -> Result<usize> {
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            self == Self::read(&tx, &self.from, &self.to)?,
            "标签或记录已变化，未修改，请重新核对"
        );
        {
            let mut read = tx.prepare("SELECT tags FROM clips WHERE id=?")?;
            let mut update =
                tx.prepare("UPDATE clips SET tags=?,shared=0,share_until=0 WHERE id=?")?;
            for entry in &self.entries {
                let tags = read.query_row([entry.id], |row| row.get::<_, String>(0))?;
                let tags = replace(&tags, &self.from, &self.to);
                ensure!(
                    update.execute(params![tags, entry.id])? == 1,
                    "记录已变化，未修改"
                );
            }
        }
        tx.commit()?;
        Ok(self.entries.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::Term;

    #[test]
    fn exact_case_and_overlap_preserve_other_tags_and_shares() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("db");
        let h = History::open(Connection::open(&path)?)?;
        h.set("mcp", "on")?;
        let a = h.save(None, "a", "UX ux code design")?;
        let b = h.save(None, "b", "design ux extra")?;
        let c = h.save(None, "c", "UX ux2 design")?;
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let d = h.save_png(png, "caption", "ux 图片")?;
        h.favorite(d)?;
        for id in [a, b, c] {
            h.grant(
                &h.review(id)?,
                if id == a {
                    Term::Hour
                } else {
                    Term::UntilRevoked
                },
            )?;
        }
        let plan = Rename::prepare(&path, "ux", " #design ")?;
        assert!(plan.merging());
        assert_eq!(
            plan.summary(),
            "修改 3 条 · 其中 2 条需去重 · 撤销 2 条 MCP 共享"
        );
        let other = h.save(None, "unrelated", "ux2")?;
        assert_eq!(plan.confirm(&path)?, 3);
        assert_eq!(h.begin_edit(a)?.tags, "UX design code");
        assert_eq!(h.begin_edit(b)?.tags, "design extra");
        assert_eq!(h.begin_edit(c)?.tags, "UX ux2 design");
        assert_eq!(h.begin_edit(d)?.tags, "design 图片");
        assert_eq!(h.begin_edit(other)?.tags, "ux2");
        assert_eq!(h.png(d)?, png);
        assert!(
            h.0.query_row("SELECT favorite FROM clips WHERE id=?", [d], |r| r
                .get::<_, bool>(0))?
        );
        let shared = h.shared_query("")?;
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].id, c);
        Ok(())
    }

    #[test]
    fn membership_edits_and_grants_require_a_new_review() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("db");
        let h = History::open(Connection::open(&path)?)?;
        h.set("mcp", "on")?;
        let a = h.save(None, "a", "测试")?;
        let review = || Rename::prepare(&path, "测试", "测试组");
        let stale = review()?;
        let b = h.save(None, "b", "测试")?;
        assert!(stale.confirm(&path).is_err());
        let stale = review()?;
        h.grant(&h.review(b)?, Term::Hour)?;
        assert!(stale.confirm(&path).is_err());
        let stale = review()?;
        h.save(Some(a), "revised", "测试")?;
        assert!(stale.confirm(&path).is_err());
        let stale = review()?;
        h.save(None, "target", "测试组")?;
        assert!(stale.confirm(&path).is_err());
        assert_eq!(h.begin_edit(a)?.tags, "测试");
        assert_eq!(h.begin_edit(b)?.tags, "测试");
        assert_eq!(h.shared_query("")?.len(), 1);
        assert_eq!(review()?.confirm(&path)?, 2);
        Ok(())
    }

    #[test]
    fn invalid_name_or_any_oversize_row_leaves_history_untouched() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("db");
        let h = History::open(Connection::open(&path)?)?;
        let a = h.save(None, "a", "x")?;
        h.save(None, "b", &format!("x {}", "z".repeat(510)))?;
        for bad in ["", "##", "x", "a b", "a，b", "a,b", "a\tb", "abc"] {
            assert!(Rename::prepare(&path, "x", bad).is_err());
        }
        assert_eq!(h.begin_edit(a)?.tags, "x");
        let plan = Rename::prepare(&path, "x", "X")?;
        assert!(!plan.merging());
        assert_eq!(plan.confirm(&path)?, 2);
        Ok(())
    }
}
