// UI searches return ordered keys. Only visible cards fetch their previews.
use super::{Clip, History};
use anyhow::Result;
use chrono::NaiveDate;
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
    Untagged,
    Shared,
}

// Kept only for the full history window. Pack variable-length native and
// imported keys together to avoid one heap allocation per search result.
#[derive(Default)]
pub struct Origins {
    keys: String,
    offsets: std::collections::HashMap<i64, std::ops::Range<usize>>,
}

impl Origins {
    pub fn get(&self, id: i64) -> Option<&str> {
        self.keys.get(self.offsets.get(&id)?.clone())
    }
    pub(crate) fn check(&self, id: i64, origin: &str) -> Result<()> {
        anyhow::ensure!(self.get(id) == Some(origin), "选中记录已替换，请重新选择");
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn all(db: &Connection) -> Result<Self> {
        let mut origins = Self::default();
        Search::default().scan(db, &Search::default().compile()?, Some(&mut origins), None)?;
        Ok(origins)
    }
}

pub type Identities = std::sync::Arc<[(i64, String)]>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub text: String,
    pub favorites: bool,
    pub filter: Filter,
    pub restored: Option<Identities>,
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

    pub fn rolling(&self) -> bool {
        matches!(
            Dates::split(self.tag_prefix().1).0,
            Some(Dates::Relative(..))
        )
    }

    /// Keep the day visible in the query. A shortcut never becomes a
    /// rolling filter when the window is reopened after midnight.
    pub fn toggle_day(&self, day: NaiveDate) -> String {
        let (tags, rest) = self.tag_prefix();
        let (dates, phrase) = Dates::split(rest);
        let mut words: Vec<_> = tags.into_iter().map(|tag| format!("#{tag}")).collect();
        if dates != Some(Dates::Fixed(day, day)) {
            words.push(format!("@{day}"));
        } else if phrase.starts_with('#') || Dates::split(phrase).0.is_some() {
            // Removing the first date must not promote literal text to a filter.
            words.push(format!(r"\{phrase}"));
            return words.join(" ");
        }
        if !phrase.is_empty() {
            words.push(phrase.to_owned());
        }
        words.join(" ")
    }

    pub fn run(&self, path: &Path, alive: Weak<()>) -> Result<Vec<i64>> {
        Ok(self.run_with_matcher(path, alive, false)?.0)
    }

    pub fn run_with_matcher(
        &self,
        path: &Path,
        alive: Weak<()>,
        history: bool,
    ) -> Result<(Vec<i64>, Matcher, Origins)> {
        self.run_timed(path, alive, history, None)
    }

    /// Collect timestamps in the same SQLite snapshot and order as the IDs.
    pub fn run_timed(
        &self,
        path: &Path,
        alive: Weak<()>,
        history: bool,
        times: Option<&mut Vec<i64>>,
    ) -> Result<(Vec<i64>, Matcher, Origins)> {
        let conn = History::reader(path)?.0;
        conn.progress_handler(1000, Some(move || alive.strong_count() == 0));
        let matcher = self.compile()?;
        let mut origins = Origins::default();
        Ok((
            self.scan(&conn, &matcher, history.then_some(&mut origins), times)?,
            matcher,
            origins,
        ))
    }

    #[cfg(test)]
    fn ids(&self, conn: &Connection) -> Result<Vec<i64>> {
        self.scan(conn, &self.compile()?, None, None)
    }

    fn scan(
        &self,
        conn: &Connection,
        matcher: &Matcher,
        mut origins: Option<&mut Origins>,
        mut times: Option<&mut Vec<i64>>,
    ) -> Result<Vec<i64>> {
        let mut sql = String::from(if origins.is_some() {
            "SELECT id,created,a.origin FROM clips LEFT JOIN archive_ids a ON a.clip_id=clips.id WHERE 1"
        } else {
            "SELECT id,created FROM clips WHERE 1"
        });
        // Match both parts: a deleted local ID may have since been reused.
        let mut params = Vec::new();
        if let Some(rows) = &self.restored {
            sql.push_str(
                " AND id IN (
                SELECT a.clip_id FROM json_each(?1) AS entry
                JOIN archive_ids AS a ON a.clip_id=json_extract(entry.value,'$[0]')
                AND a.origin=json_extract(entry.value,'$[1]'))",
            );
            params.push(serde_json::to_string(rows.as_ref())?);
        }
        match self.filter {
            Filter::All | Filter::Tagged | Filter::Untagged => (),
            Filter::Text => {
                sql.push_str(" AND NOT EXISTS(SELECT 1 FROM images WHERE images.id=clips.id)")
            }
            Filter::Images => {
                sql.push_str(" AND EXISTS(SELECT 1 FROM images WHERE images.id=clips.id)")
            }
            Filter::Shared => {
                sql.push_str(" AND ");
                sql.push_str(crate::sharing::ACTIVE_GRANT);
            }
        }
        matcher.clone().append_condition(conn, &mut sql)?;
        sql.push_str(" ORDER BY created DESC,ordinal DESC,id DESC");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params), |r| {
            let id = r.get(0)?;
            if let Some(times) = times.as_deref_mut() {
                times.push(r.get(1)?);
            }
            if let Some(map) = origins.as_deref_mut() {
                let start = map.keys.len();
                map.keys.push_str(r.get_ref(2)?.as_str()?);
                map.offsets.insert(id, start..map.keys.len());
            }
            Ok(id)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn compile(&self) -> Result<Matcher> {
        let (tags, rest) = self.tag_prefix();
        let (dates, mut phrase) = Dates::split(rest);
        if phrase.starts_with(r"\#") || phrase.starts_with(r"\@") {
            phrase = &phrase[1..];
        }
        Ok(Matcher {
            favorite: self.favorites.then_some(true),
            tagged: match self.filter {
                Filter::Tagged => Some(true),
                Filter::Untagged => Some(false),
                _ => None,
            },
            dates,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dates {
    Fixed(NaiveDate, NaiveDate),
    // Inclusive offsets in calendar days before today, not 24-hour periods.
    Relative(u64, u64),
}

impl Dates {
    fn split(input: &str) -> (Option<Self>, &str) {
        let end = input.find(char::is_whitespace).unwrap_or(input.len());
        let Some(token) = input[..end].strip_prefix('@') else {
            return (None, input);
        };
        let relative = match token {
            "今天" | "today" => Some(Self::Relative(0, 0)),
            "昨天" | "yesterday" => Some(Self::Relative(1, 1)),
            "近7天" | "7d" => Some(Self::Relative(6, 0)),
            "近30天" | "30d" => Some(Self::Relative(29, 0)),
            _ => None,
        };
        if relative.is_some() {
            return (relative, input[end..].trim_start());
        }
        let (first, last) = token.split_once("..").unwrap_or((token, token));
        let parse = |s: &str| {
            let day = s.parse::<NaiveDate>().ok()?;
            (s.len() == 10 && day.to_string() == s).then_some(day)
        };
        match (parse(first), parse(last)) {
            (Some(a), Some(b)) => (Some(Self::Fixed(a, b)), input[end..].trim_start()),
            _ => (None, input),
        }
    }

    fn bounds(self, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        match self {
            Self::Fixed(first, last) => (first, last),
            Self::Relative(first, last) => (
                today - chrono::Days::new(first),
                today - chrono::Days::new(last),
            ),
        }
    }

    fn constrain(self, sql: &mut String) {
        let (first, last) = self.bounds(chrono::Local::now().date_naive());
        // Bound the index scan before checking exact calendar days using
        // the same SQLite localtime conversion as the displayed timestamps.
        // Only validated calendar values and computed integers enter SQL.
        let midnight = |day: NaiveDate| day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let low = midnight(first) - 86400;
        let high = midnight(last) + 2 * 86400;
        sql.push_str(&format!(" AND created >= {low} AND created < {high} AND date(created,'unixepoch','localtime') BETWEEN '{first}' AND '{last}'"));
    }
}

#[derive(Default, Clone)]
pub struct Matcher {
    favorite: Option<bool>,
    tagged: Option<bool>,
    dates: Option<Dates>,
    tags: Vec<Regex>,
    phrase: Option<Regex>,
}

impl Matcher {
    /// Omitted fields leave the corresponding state unrestricted.
    pub fn with_metadata(mut self, favorite: Option<bool>, tagged: Option<bool>) -> Self {
        self.favorite = favorite;
        self.tagged = tagged;
        self
    }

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
        // Exact tags cannot match an untagged row. Avoid scanning the
        // whole history for this common transition between filters.
        if self.tagged == Some(false) && !self.tags.is_empty() {
            sql.push_str(" AND 0");
            return Ok(());
        }
        if let Some(favorite) = self.favorite {
            sql.push_str(if favorite {
                " AND favorite=1"
            } else {
                " AND favorite=0"
            });
        }
        if let Some(tagged) = self.tagged {
            sql.push_str(if tagged {
                " AND tags<>''"
            } else {
                " AND tags=''"
            });
        }
        if let Some(dates) = self.dates {
            dates.constrain(sql);
        }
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

    /// Prefer the complete first match when the excerpt has room for it.
    /// Return a Unicode scalar offset, not a UTF-8 byte index.
    pub fn excerpt_offset(&self, text: &str, length: usize) -> usize {
        let Some(hit) = self.phrase.as_ref().and_then(|re| re.find(text)) else {
            return 0;
        };
        let context = length
            .saturating_sub(hit.as_str().chars().count())
            .min(length / 4)
            .min(48);
        text[..hit.start()]
            .chars()
            .count()
            .saturating_sub(context)
            .min(text.chars().count().saturating_sub(length))
    }

    pub fn highlights(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        self.phrase
            .iter()
            .flat_map(|re| re.find_iter(text).map(|m| m.range()))
            .collect()
    }

    fn exact_tag(&self, tag: &str) -> bool {
        self.tags
            .iter()
            .any(|re| re.find(tag).is_some_and(|m| m.range() == (0..tag.len())))
    }

    pub fn tag_matches(&self, tag: &str) -> bool {
        self.exact_tag(tag) || self.phrase.as_ref().is_some_and(|re| re.is_match(tag))
    }

    /// Build presentation labels only. A literal phrase can span several
    /// adjacent tags, so match the stored string before inserting '#' marks.
    pub fn card_tags(&self, tags: &str) -> (String, Vec<std::ops::Range<usize>>) {
        let mut labels = String::new();
        let mut ranges = Vec::new();
        let mut others = String::new();
        let mut hits = self
            .phrase
            .iter()
            .flat_map(|re| re.find_iter(tags))
            .peekable();
        let mut offset = 0;
        for tag in tags.split_whitespace() {
            let start = offset + tags[offset..].find(tag).unwrap();
            offset = start + tag.len();
            while hits.peek().is_some_and(|m| m.end() <= start) {
                hits.next();
            }
            let matches = hits.peek().is_some_and(|m| m.start() < offset) || self.exact_tag(tag);
            let dest = if matches { &mut labels } else { &mut others };
            let from = dest.len();
            dest.push('#');
            dest.push_str(tag);
            if matches {
                ranges.push(from..dest.len());
            }
            dest.push(' ');
        }
        if labels.is_empty() {
            return (others, ranges);
        }
        labels.push_str(&others);
        (labels, ranges)
    }

    pub fn preview(&self, history: &History, id: i64) -> Result<Clip> {
        Ok(self.card(history, id)?.0)
    }

    pub fn card(&self, history: &History, id: i64) -> Result<(Clip, String)> {
        let mut stmt=history.0.prepare_cached(
            "SELECT id, CASE WHEN ?2 THEN body ELSE substr(body,1,300) END,
              tags,favorite,(shared=1 OR share_until>unixepoch()),strftime('%m-%d %H:%M',created,'unixepoch','localtime'),
              EXISTS(SELECT 1 FROM images WHERE images.id=clips.id),
              CASE WHEN share_until>unixepoch() THEN strftime('%H:%M',share_until,'unixepoch','localtime') END, a.origin,
              (SELECT stamp FROM clip_changes WHERE clip=clips.id)
             FROM clips JOIN archive_ids a ON a.clip_id=clips.id WHERE id=?1")?;
        let (mut clip, origin) = stmt.query_row((id, self.phrase.is_some()), |r| {
            let mut card = Clip::from_row(r)?;
            card.image_stamp = r.get(9)?;
            Ok((card, r.get(8)?))
        })?;
        if let Some(re) = &self.phrase {
            let offset = re.find(&clip.body).map_or(0, |m| m.start());
            let prefix = &clip.body[..offset];
            // A few blank lines can hide the match even on a short card.
            // Bound the backwards scan, including for 256 KiB clips.
            let context = prefix.char_indices().rev().nth(13).map_or(0, |(i, _)| i);
            let start = if let Some(index) = prefix[context..].rfind(['\r', '\n']) {
                context + index + 1
            } else if prefix.chars().nth(27).is_some() || prefix.contains(['\r', '\n']) {
                context
            } else {
                0
            };
            if start > 0 {
                clip.body = std::iter::once('…')
                    .chain(clip.body[start..].chars().take(299))
                    .collect();
            } else if let Some((end, _)) = clip.body.char_indices().nth(300) {
                clip.body.truncate(end);
                clip.body.shrink_to_fit();
            }
        }
        Ok((clip, origin))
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
            image_stamp: None,
            expires: r.get(7)?,
        })
    }
}

impl History {
    pub fn created_at(&self, id: i64) -> Result<i64> {
        Ok(self
            .0
            .query_row("SELECT created FROM clips WHERE id=?1", [id], |row| {
                row.get(0)
            })?)
    }

    pub fn list(&self, q: &str, favorites: bool) -> Result<Vec<Clip>> {
        let search = Search {
            text: q.into(),
            favorites,
            ..Default::default()
        };
        let matcher = search.compile()?;
        search
            .scan(&self.0, &matcher, None, None)?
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
    fn sparse_grants_do_not_scan_private_history() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        h.set("mcp", "on")?;
        h.0.execute_batch(
            "WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<5000)
             INSERT INTO clips(id,body,created) SELECT i,'item',unixepoch()-5000+i FROM seq;
             UPDATE clips SET shared=1 WHERE id=1;
             UPDATE clips SET share_until=unixepoch()+3600 WHERE id=2;
             UPDATE clips SET share_until=unixepoch()-1 WHERE id=3;",
        )?;
        // Bound SQLite work instead of wall time. A full scan of 5,000
        // rows exceeds this budget even with short, unfiltered text.
        h.0.progress_handler(10000, Some(|| true));
        let search = Search {
            filter: Filter::Shared,
            ..Default::default()
        };
        assert_eq!(search.ids(&h.0)?, [2, 1]);
        let (first, cursor) = h.shared_rows(search.compile()?, 1, None, true)?;
        assert_eq!(first[0].id, 2);
        assert!(cursor.is_some());
        let (rest, end) = h.shared_rows(search.compile()?, 1, cursor, true)?;
        assert_eq!(rest[0].id, 1);
        assert!(end.is_none());
        Ok(())
    }

    #[test]
    fn restored_scope_excludes_new_rows_and_reused_ids() -> Result<()> {
        let path = tempfile::tempdir()?;
        let file = path.path().join("db");
        let h = History::open(Connection::open(&file)?)?;
        let a = h.save(None, "alpha", "work")?;
        let b = h.save(None, "beta", "work")?;
        let ids = std::collections::HashSet::from([a, b]);
        let mut undo =
            crate::deletion::Review::prepare(&file, &ids)?.delete_with_undo(&file, &ids)?;
        let mut q = Search {
            restored: Some(undo.identities()),
            ..Search::default()
        };
        assert!(q.ids(&h.0)?.is_empty());
        undo.restore()?;
        h.save(None, "another alpha", "work")?;
        assert_eq!(q.ids(&h.0)?, vec![b, a]);
        q.text = "#work alpha".into();
        assert_eq!(q.ids(&h.0)?, vec![a]);
        h.delete(a)?;
        h.0.execute(
            "INSERT INTO clips(id,body,tags) VALUES(?,'alpha','work')",
            [a],
        )?;
        assert!(q.ids(&h.0)?.is_empty());
        Ok(())
    }

    #[test]
    fn local_calendar_boundaries_and_shared_dates() -> Result<()> {
        // Run in TZ=America/New_York as well to exercise 23 and 25 hour days.
        let h = History::open(Connection::open_in_memory()?)?;
        h.set("mcp", "on")?;
        for (day, next) in [("2024-03-10", "2024-03-11"), ("2024-11-03", "2024-11-04")] {
            let mut ids = vec![];
            for (date, delta) in [(day, -1), (day, 0), (next, -1), (next, 0)] {
                let id = h.save(None, "Work note", "产品")?;
                h.0.execute(
                    "UPDATE clips SET created=unixepoch(?1,'utc')+?2 WHERE id=?3",
                    rusqlite::params![date, delta, id],
                )?;
                ids.push(id);
            }
            h.grant(&h.review(ids[1])?, crate::sharing::Term::Hour)?;
            let query = format!("#产品 @{day} work");
            let matched = h.list(&query, false)?;
            assert_eq!(
                matched.iter().map(|c| c.id).collect::<Vec<_>>(),
                [ids[2], ids[1]]
            );
            let shared = h.shared_query(&query)?;
            assert_eq!(shared.len(), 1);
            assert_eq!(shared[0].id, ids[1]);
            assert_eq!(h.list(&format!("@{day}..{next}"), false)?.len(), 3);
            assert!(h.list(&format!("@{next}..{day}"), false)?.is_empty());
            assert!(h.list(&format!("@{day}"), true)?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn rolling_calendar_filters_preserve_fixed_and_literal_dates() -> Result<()> {
        let today = NaiveDate::from_ymd_opt(2024, 3, 1).unwrap();
        for (zh, en, start, end) in [
            ("今天", "today", "2024-03-01", "2024-03-01"),
            ("昨天", "yesterday", "2024-02-29", "2024-02-29"),
            ("近7天", "7d", "2024-02-24", "2024-03-01"),
            ("近30天", "30d", "2024-02-01", "2024-03-01"),
        ] {
            for token in [zh, en] {
                let q = Search {
                    text: format!("#工作 @{token} 日报"),
                    ..Default::default()
                };
                assert!(q.rolling());
                assert_eq!(
                    q.compile()?.dates.unwrap().bounds(today),
                    (start.parse()?, end.parse()?)
                );
                assert_eq!(q.toggle_day(today), "#工作 @2024-03-01 日报");
            }
        }
        for text in [
            r"\@今天",
            "@今天开会",
            "@7days",
            "@2024-03-01",
            "hello @today",
        ] {
            assert!(
                !Search {
                    text: text.into(),
                    ..Default::default()
                }
                .rolling()
            );
        }
        let q = Search {
            text: "@2024-03-01 @今天".into(),
            ..Default::default()
        };
        assert_eq!(q.toggle_day(today), r"\@今天");
        Ok(())
    }

    #[test]
    fn rolling_search_includes_both_local_boundaries() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        for days in [-30, -29, -7, -6, -1, 0, 1] {
            let id = h.save(None, &format!("日报 {days}"), "工作")?;
            h.0.execute("UPDATE clips SET created=unixepoch('now','localtime','start of day',?1,'+12 hours','utc') WHERE id=?2",
                rusqlite::params![format!("{days} days"), id])?;
        }
        for (token, count) in [("today", 1), ("昨天", 1), ("近7天", 3), ("30d", 5)] {
            assert_eq!(h.list(&format!("#工作 @{token} 日报"), false)?.len(), count);
        }
        h.save(None, "@今天", "")?;
        assert_eq!(h.list(r"\@今天", false)?.len(), 1);
        Ok(())
    }

    #[test]
    fn day_shortcuts_preserve_literal_queries_and_tags() -> Result<()> {
        let day = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        let toggle = |q: &str| {
            Search {
                text: q.into(),
                ..Default::default()
            }
            .toggle_day(day)
        };
        for text in [
            "",
            r"#设计 \@2024-03-06",
            "#客户 #设计 搜索 内容",
            "@2023-02-29",
            "@home",
        ] {
            assert_eq!(toggle(&toggle(text)), text);
        }
        assert_eq!(toggle("#设计 @2024-02-29 #色值"), r"#设计 \#色值");
        assert_eq!(toggle("@2024-02-29 @2024-03-06"), r"\@2024-03-06");
        let h = History::open(Connection::open_in_memory()?)?;
        h.save(None, "@2024-03-06 @2023-02-29", "")?;
        assert_eq!(h.list(r"\@2024-03-06", false)?.len(), 1);
        assert_eq!(h.list("@2023-02-29", false)?.len(), 1);
        Ok(())
    }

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
        let (labels, marks) = matcher.card_tags("été稿 été");
        assert_eq!(labels, "#été #été稿 ");
        assert_eq!(marks.len(), 1);
        assert_eq!(&labels[marks[0].clone()], "#été");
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
    fn cards_reveal_multiline_hits_without_changing_copied_text() -> Result<()> {
        let db = History::open(Connection::open_in_memory()?)?;
        let q = Search {
            text: "#设计 résumé".into(),
            ..Default::default()
        }
        .compile()?;
        for prefix in ["\n", "注释\r\n\r\n", "多行\r", &"数据\n".repeat(400)] {
            let body = format!("{prefix}客户 Résumé\n{}", "尾".repeat(400));
            let id = db.save(None, &body, "项目 其他 设计")?;
            let card = q.preview(&db, id)?;
            assert!(card.body.starts_with("…客户 Résumé"));
            assert_eq!(card.body.chars().count(), 300);
            assert_eq!(&card.body[q.highlights(&card.body)[0].clone()], "Résumé");
            assert_eq!(db.body(id)?, body);
            assert_eq!(card.tags, "项目 其他 设计");
        }
        Ok(())
    }

    #[test]
    fn tag_only_hits_move_forward_as_a_group() -> Result<()> {
        let tags = "前缀 Rust 颜色 客户 ÉTÉ 设计 尾";
        let q = Search {
            text: "#设计 客户 été".into(),
            ..Default::default()
        }
        .compile()?;
        assert!(q.matches("hello", tags));
        let (labels, ranges) = q.card_tags(tags);
        assert_eq!(labels, "#客户 #ÉTÉ #设计 #前缀 #Rust #颜色 #尾 ");
        assert_eq!(
            ranges.into_iter().map(|r| &labels[r]).collect::<Vec<_>>(),
            ["#客户", "#ÉTÉ", "#设计"]
        );
        let (labels, ranges) = Matcher::default().card_tags(tags);
        assert_eq!(labels, "#前缀 #Rust #颜色 #客户 #ÉTÉ #设计 #尾 ");
        assert!(ranges.is_empty());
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
    fn shared_metadata_filters_never_replace_grants() -> Result<()> {
        let h = History::open(Connection::open_in_memory()?)?;
        h.set("mcp", "on")?;
        let shared = h.save(None, "shared", "项目")?;
        let private = h.save(None, "private", "项目")?;
        h.set_favorite(shared, true)?;
        h.set_favorite(private, true)?;
        h.grant(&h.review(shared)?, crate::sharing::Term::Hour)?;
        let query = || {
            let matcher = Search {
                text: "#项目".into(),
                favorites: true,
                filter: Filter::Tagged,
                ..Default::default()
            }
            .compile()?;
            h.shared_results(matcher, 1)
        };
        assert_eq!(query()?[0].id, shared);
        h.set_favorite(shared, false)?;
        assert!(query()?.is_empty());
        h.set_favorite(shared, true)?;
        assert_eq!(query()?[0].id, shared);
        h.save(Some(shared), "shared", "项目 新标签")?;
        assert!(query()?.is_empty());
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
            (Filter::Untagged, vec![a]),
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
