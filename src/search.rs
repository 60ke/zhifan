// UI searches return ordered keys. Only visible cards fetch their previews.
use super::{Clip, History};
use anyhow::Result;
use regex::{Regex, RegexBuilder};
use rusqlite::{Connection, functions::FunctionFlags};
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
    pub fn tag_prefix(&self) -> (Vec<&str>, &str) {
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

    fn parts(&self) -> (Vec<&str>, &str) {
        let (tags, mut phrase) = self.tag_prefix();
        // Escape just the leading hash of a literal phrase, e.g. a color value.
        if phrase.starts_with(r"\#") {
            phrase = &phrase[1..];
        }
        (tags, phrase)
    }
    pub fn run(&self, path: &Path, alive: Weak<()>) -> Result<Vec<i64>> {
        Ok(self.run_with_matcher(path, alive)?.0)
    }

    pub fn run_with_matcher(&self, path: &Path, alive: Weak<()>) -> Result<(Vec<i64>, Matcher)> {
        let conn = History::reader(path)?.0;
        conn.progress_handler(1000, Some(move || alive.strong_count() == 0));
        let matcher = self.compile()?;
        Ok((self.scan(&conn, &matcher)?, matcher))
    }

    #[cfg(test)]
    fn ids(&self, conn: &Connection) -> Result<Vec<i64>> {
        self.scan(conn, &self.compile()?)
    }

    fn scan(&self, conn: &Connection, matcher: &Matcher) -> Result<Vec<i64>> {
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
        matcher.clone().append_condition(conn, &mut sql)?;
        sql.push_str(" ORDER BY created DESC,ordinal DESC,id DESC");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn compile(&self) -> Result<Matcher> {
        let (tags, phrase) = self.parts();
        Ok(Matcher {
            tags: tags.into_iter().map(literal).collect::<Result<_>>()?,
            phrase: (!phrase.is_empty()).then(|| literal(phrase)).transpose()?,
        })
    }

    pub fn preview(&self, history: &History, id: i64) -> Result<Clip> {
        self.compile()?.preview(history, id)
    }
}

pub(crate) fn literal(text: &str) -> Result<Regex> {
    // Simple Unicode case folding, including Greek final sigma. User input
    // is always literal, even when it looks like a regular expression.
    Ok(RegexBuilder::new(&regex::escape(text))
        .case_insensitive(true)
        .build()?)
}

#[derive(Default, Clone)]
pub struct Matcher {
    tags: Vec<Regex>,
    phrase: Option<Regex>,
}

impl Matcher {
    fn matches(&self, body: &str, tags: &str) -> bool {
        self.tags.iter().all(|term| {
            tags.split_whitespace()
                .any(|tag| term.find(tag).is_some_and(|m| m.range() == (0..tag.len())))
        }) && self
            .phrase
            .as_ref()
            .is_none_or(|needle| needle.is_match(body) || needle.is_match(tags))
    }

    // Each background search and MCP request owns its read connection.
    // Keep permission checks and LIMIT in the calling SQL statement.
    pub(super) fn append_condition(self, conn: &Connection, sql: &mut String) -> Result<()> {
        if self.tags.is_empty() && self.phrase.is_none() {
            return Ok(());
        }
        conn.create_scalar_function(
            "zhifan_match",
            2,
            FunctionFlags::SQLITE_UTF8
                | FunctionFlags::SQLITE_DETERMINISTIC
                | FunctionFlags::SQLITE_DIRECTONLY,
            move |ctx| {
                let body = ctx.get_raw(0);
                let tags = ctx.get_raw(1);
                Ok(self.matches(body.as_str()?, tags.as_str()?))
            },
        )?;
        sql.push_str(" AND zhifan_match(body,tags)");
        Ok(())
    }

    pub fn highlights(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        self.phrase
            .iter()
            .flat_map(|re| re.find_iter(text).map(|m| m.range()))
            .collect()
    }

    pub fn tag_matches(&self, tag: &str) -> bool {
        self.tags
            .iter()
            .any(|re| re.find(tag).is_some_and(|m| m.range() == (0..tag.len())))
            || self.phrase.as_ref().is_some_and(|re| re.is_match(tag))
    }

    pub fn preview(&self, history: &History, id: i64) -> Result<Clip> {
        let mut stmt=history.0.prepare_cached(
            "SELECT id, CASE WHEN ?2 THEN body ELSE substr(body,1,300) END,
              tags,favorite,(shared=1 OR share_until>unixepoch()),strftime('%m-%d %H:%M',created,'unixepoch','localtime'),
              EXISTS(SELECT 1 FROM images WHERE images.id=clips.id),
              CASE WHEN share_until>unixepoch() THEN strftime('%H:%M',share_until,'unixepoch','localtime') END
             FROM clips WHERE id=?1")?;
        let mut clip = stmt.query_row((id, self.phrase.is_some()), Clip::from_row)?;
        if let Some(re) = &self.phrase {
            let offset = re.find(&clip.body).map_or(0, |m| m.start());
            let start = clip.body[..offset]
                .char_indices()
                .rev()
                .nth(13)
                .map_or(0, |(i, _)| i);
            // A short prefix usually fits the history row. Avoid replacing
            // just one or two characters with an ellipsis.
            if start > 0
                && (clip.body[..offset].chars().nth(27).is_some()
                    || clip.body[..offset].contains('\n'))
            {
                clip.body = std::iter::once('…')
                    .chain(clip.body[start..].chars().take(299))
                    .collect();
            } else if let Some((end, _)) = clip.body.char_indices().nth(300) {
                clip.body.truncate(end);
                clip.body.shrink_to_fit();
            }
        }
        Ok(clip)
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
        let matcher = search.compile()?;
        search
            .scan(&self.0, &matcher)?
            .into_iter()
            .map(|id| matcher.preview(self, id))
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
    fn unicode_cards_and_mcp_match_the_same_literal_terms() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        db.set("mcp", "on")?;
        let body = format!("{}🏔️Résumé [A.*] ΣΟΣ", "中文".repeat(500));
        let id = db.save(None, &body, "设计 Été")?;
        db.grant(&db.review(id)?, crate::sharing::Term::Hour)?;
        let partial = db.save(None, &body, "设计 Été稿")?;
        db.grant(&db.review(partial)?, crate::sharing::Term::Hour)?;
        let hidden = db.save(None, &body, "设计 Été")?;
        let q = "#ÉTÉ #设计 RÉSUMÉ [a.*] σος";
        let results = db.list(q, false)?;
        assert_eq!(
            results.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![hidden, id]
        );
        let matcher = Search {
            text: q.into(),
            ..Default::default()
        }
        .compile()?;
        assert!(matcher.tag_matches("été") && !matcher.tag_matches("été稿"));
        let text = &results[0].body;
        assert!(text.starts_with('…'));
        let hits = matcher.highlights(text);
        assert_eq!(
            hits.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(),
            ["Résumé [A.*] ΣΟΣ"]
        );
        let shared = db.shared_query(q)?;
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].body, body);
        assert_eq!(shared[0].id, id);
        assert!(db.shared_query("#ÉTÉ #设计 RÉSUMÉ [a.abc]")?.is_empty());
        Ok(())
    }

    #[test]
    fn leading_hash_can_be_literal() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        let short = "用快捷键唤醒面板后，输入 / 开始搜索。";
        db.save(None, short, "")?;
        assert_eq!(db.list("搜索", false)?[0].body, short);
        let color = db.save(None, "#FFAA00", "设计")?;
        let tag = db.save(None, "标签", "FFAA00")?;
        assert_eq!(db.list("#ffaa00", false)?[0].id, tag);
        for q in [r"\#ffaa00", r"#设计 \#FFAA00"] {
            let results = db.list(q, false)?;
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].id, color);
        }
        Ok(())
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
