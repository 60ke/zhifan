// UI searches return ordered keys. Only visible cards fetch their previews.
use super::{Clip, History};
use anyhow::Result;
use rusqlite::{Connection, params};
use std::{path::Path, sync::Weak};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Text,
    Images,
    Tagged,
    Shared,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub text: String,
    pub favorites: bool,
    pub filter: Filter,
}

impl Search {
    // Keep normal text searches literal. Leading #tags are ANDed, with a
    // remaining phrase matched in either the body or the tags.
    fn parts(&self) -> (Vec<&str>, &str) {
        let mut phrase = self.text.trim();
        let mut tags = Vec::new();
        while let Some(rest) = phrase.strip_prefix('#') {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            if end == 0 || tags.len() == 16 {
                break;
            }
            tags.push(&rest[..end]);
            phrase = rest[end..].trim_start();
        }
        (tags, phrase)
    }
    pub fn run(&self, path: &Path, alive: Weak<()>) -> Result<Vec<i64>> {
        let conn = History::reader(path)?.0;
        conn.progress_handler(1000, Some(move || alive.strong_count() == 0));
        self.ids(&conn)
    }

    fn ids(&self, conn: &Connection) -> Result<Vec<i64>> {
        let mut sql = String::from("SELECT id FROM clips WHERE 1");
        if self.favorites {
            sql.push_str(" AND favorite=1");
        }
        sql.push_str(match self.filter {
            Filter::All => "",
            Filter::Text => " AND NOT EXISTS(SELECT 1 FROM images WHERE images.id=clips.id)",
            Filter::Images => " AND EXISTS(SELECT 1 FROM images WHERE images.id=clips.id)",
            Filter::Tagged => " AND tags<>''",
            Filter::Shared => " AND (shared=1 OR share_until>unixepoch())",
        });
        let (mut terms, phrase) = self.parts();
        for _ in &terms {
            sql.push_str(" AND instr(' '||lower(tags)||' ',' '||lower(?)||' ')");
        }
        if !phrase.is_empty() {
            sql.push_str(" AND (instr(lower(body),lower(?)) OR instr(lower(tags),lower(?)))");
            terms.extend([phrase, phrase]);
        }
        sql.push_str(" ORDER BY created DESC,id DESC");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(terms), |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn preview(&self, history: &History, id: i64) -> Result<Clip> {
        let (_, phrase) = self.parts();
        let mut stmt=history.0.prepare_cached(
            "SELECT id, CASE WHEN pos>15 THEN '…'||substr(body,pos-14,299) ELSE substr(body,1,300) END,
              tags,favorite,(shared=1 OR share_until>unixepoch()),strftime('%m-%d %H:%M',created,'unixepoch','localtime'),
              EXISTS(SELECT 1 FROM images WHERE images.id=entry.id),
              CASE WHEN share_until>unixepoch() THEN strftime('%H:%M',share_until,'unixepoch','localtime') END
             FROM (SELECT *,CASE WHEN ?2='' THEN 0 ELSE instr(lower(body),lower(?2)) END AS pos
                   FROM clips WHERE id=?1) AS entry")?;
        Ok(stmt.query_row(params![id, phrase], Clip::from_row)?)
    }
}

impl Clip {
    pub(super) fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            body: r.get(1)?,
            tags: r.get(2)?,
            favorite: r.get(3)?,
            shared: r.get(4)?,
            time: r.get(5)?,
            image: r.get(6)?,
            expires: r.get(7)?,
        })
    }
}

impl History {
    pub fn list(&self, q: &str, favorites: bool) -> Result<Vec<Clip>> {
        let search = Search {
            text: q.into(),
            favorites,
            ..Default::default()
        };
        search
            .ids(&self.0)?
            .into_iter()
            .map(|id| search.preview(self, id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Arc, time::Instant};

    #[test]
    fn combinations_preserve_literal_text_and_full_body() {
        let h = History::open(Connection::open_in_memory().unwrap()).unwrap();
        let body = format!("{}登录页 100%_safe", "中文".repeat(800));
        let id = h.save(None, &body, "客户 设计 Rust").unwrap();
        h.save(None, "登录页 100%_safe", "客户 设计稿").unwrap();
        h.save(None, "登录页 100%_safe", "设计").unwrap();
        h.save(None, "登录页 100%_safe", "客户").unwrap();
        let mut q = Search {
            text: "#设计  #客户 #rust 登录页 100%_SAFE".into(),
            ..Default::default()
        };
        assert_eq!(q.ids(&h.0).unwrap(), vec![id]);
        let card = q.preview(&h, id).unwrap();
        assert!(card.body.starts_with('…') && card.body.contains("登录页"));
        assert!(card.body.chars().count() <= 300);
        assert_eq!(h.body(id).unwrap(), body);
        q.text = "%' OR 1=1 --".into();
        assert!(q.ids(&h.0).unwrap().is_empty());
    }

    #[test]
    fn filters_match_exact_types_and_favorites() {
        let h = History::open(Connection::open_in_memory().unwrap()).unwrap();
        let a = h.save(None, "a", "").unwrap();
        let b = h.save(None, "b", "tag").unwrap();
        let c = h
            .save_png(
                include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")),
                "图",
                "tag",
            )
            .unwrap();
        h.set("mcp", "on").unwrap();
        h.grant(&h.review(a).unwrap(), crate::sharing::Term::Hour)
            .unwrap();
        h.favorite(c).unwrap();
        h.0.execute("UPDATE clips SET created=42", []).unwrap();
        for (filter, expected) in [
            (Filter::All, vec![c, b, a]),
            (Filter::Text, vec![b, a]),
            (Filter::Images, vec![c]),
            (Filter::Tagged, vec![c, b]),
            (Filter::Shared, vec![a]),
        ] {
            let mut q = Search {
                filter,
                ..Default::default()
            };
            assert_eq!(q.ids(&h.0).unwrap(), expected);
            q.favorites = true;
            assert_eq!(
                q.ids(&h.0).unwrap(),
                expected.into_iter().filter(|i| *i == c).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn large_history_keeps_oldest_and_cancels_superseded_scans() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let h = History::open(Connection::open(&path).unwrap()).unwrap();
        h.0.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100000)
            INSERT INTO clips(body,created) SELECT CASE i WHEN 1 THEN 'oldest' ELSE 'row '||i END,i FROM n").unwrap();
        let active = Arc::new(());
        let mut q = Search::default();
        let start = Instant::now();
        let ids = q.run(&path, Arc::downgrade(&active)).unwrap();
        let elapsed = start.elapsed();
        assert_eq!(ids.len(), 100000);
        assert_eq!(ids[0], 100000);
        assert_eq!(ids[99999], 1);
        q.text = "oldest".into();
        let start = Instant::now();
        assert_eq!(q.run(&path, Arc::downgrade(&active)).unwrap(), vec![1]);
        eprintln!(
            "100k short rows: ordered IDs {elapsed:?}, text search {:?}",
            start.elapsed()
        );
        let cancelled = Arc::downgrade(&active);
        drop(active);
        let error = q.run(&path, cancelled).unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<rusqlite::Error>()
                .unwrap()
                .sqlite_error_code(),
            Some(rusqlite::ErrorCode::OperationInterrupted)
        );
    }
}
