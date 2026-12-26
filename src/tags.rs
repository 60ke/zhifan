//! Build an on-demand snapshot. Do not duplicate tags in a persistent index.
mod rename;
use crate::{History, search::literal};
use anyhow::{Result, ensure};
pub use rename::Rename;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Weak,
};

pub struct Tag {
    pub name: String,
    pub count: usize,
}

pub fn catalog(path: &Path, alive: Weak<()>) -> Result<Vec<Tag>> {
    let conn = History::reader(path)?.0;
    conn.progress_handler(1000, Some(move || alive.strong_count() == 0));
    let mut counts = HashMap::<String, usize>::new();
    let mut stmt = conn.prepare("SELECT tags FROM clips WHERE tags<>''")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let text = row.get_ref(0)?.as_str()?;
        // Old imports may contain a tag twice. Count clips, not occurrences.
        let mut seen = HashSet::new();
        for name in text.split_whitespace() {
            if seen.insert(name) {
                if let Some(n) = counts.get_mut(name) {
                    *n += 1
                } else {
                    counts.insert(name.to_owned(), 1);
                }
            }
        }
    }
    drop(rows);
    drop(stmt);
    drop(conn);
    let mut tags: Vec<_> = counts
        .into_iter()
        .map(|(name, count)| Tag { name, count })
        .collect();
    tags.sort_unstable_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    Ok(tags)
}

pub fn matching(tags: &[Tag], query: &str) -> Result<Vec<usize>> {
    let q = query.trim().trim_start_matches('#');
    if q.is_empty() {
        return Ok((0..tags.len()).collect());
    }
    let term = literal(q)?;
    // Prefer the requested spelling, then other whole-tag matches, prefixes
    // and substrings. Preserve frequency order within each group.
    let mut groups: [Vec<usize>; 4] = Default::default();
    for (i, tag) in tags.iter().enumerate() {
        if let Some(hit) = term.find(&tag.name) {
            let rank = if tag.name == q {
                0
            } else if hit.len() == tag.name.len() {
                1
            } else if hit.start() == 0 {
                2
            } else {
                3
            };
            groups[rank].push(i);
        }
    }
    Ok(groups.into_iter().flatten().collect())
}

pub fn edit_tags(value: &str) -> Vec<String> {
    crate::normalize(value)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

pub fn query(tags: &[String], phrase: &str) -> Result<String> {
    ensure!(tags.len() <= 16, "最多选择 16 个筛选标签");
    let mut text = tags
        .iter()
        .map(|t| format!("#{t}"))
        .collect::<Vec<_>>()
        .join(" ");
    if !phrase.is_empty() {
        if !text.is_empty() {
            text.push(' ')
        }
        // A seventeenth leading hash previously belonged to literal text.
        if phrase.starts_with('#') {
            text.push('\\')
        }
        text.push_str(phrase);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::Search;
    use rusqlite::Connection;
    use std::sync::Arc;
    #[test]
    fn counts_and_filtering() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("db");
        let h = History::open(Connection::open(&path)?)?;
        let a = h.save(None, "a", "设计 Rust Été")?;
        h.save(None, "b", "Rust 设计")?;
        h.save(None, "c", "设计稿")?;
        h.0.execute("UPDATE clips SET tags='设计 设计 Rust Été' WHERE id=?", [a])?;
        let alive = Arc::new(());
        let result = catalog(&path, Arc::downgrade(&alive))?;
        assert_eq!(
            result
                .iter()
                .map(|v| (&*v.name, v.count))
                .collect::<Vec<_>>(),
            [("Rust", 2), ("设计", 2), ("Été", 1), ("设计稿", 1)]
        );
        assert_eq!(matching(&result, "#ÉTÉ")?, [2]);
        assert_eq!(matching(&result, "设计")?, [1, 3]);
        assert!(matching(&result, ".*")?.is_empty());
        h.delete(a)?;
        assert_eq!(catalog(&path, Arc::downgrade(&alive))?.len(), 3);
        Ok(())
    }
    #[test]
    fn exact_spelling_has_priority() -> Result<()> {
        let tags = ["aux", "ux-team", "UX", "ux"].map(|s| Tag {
            name: s.into(),
            count: 1,
        });
        assert_eq!(matching(&tags, "ux")?, [3, 2, 1, 0]);
        Ok(())
    }

    #[test]
    fn preserve_phrase_and_escaping() -> Result<()> {
        let original = Search {
            text: r"#UI #设计  \#ffaa00".into(),
            ..Default::default()
        };
        let (tags, phrase) = original.tag_prefix();
        assert_eq!(tags, ["UI", "设计"]);
        assert_eq!(query(&["颜色".into()], phrase)?, r"#颜色 \#ffaa00");
        assert_eq!(query(&[], "#字面")?, r"\#字面");
        assert!(query(&vec!["tag".into(); 17], "").is_err());
        assert_eq!(edit_tags("Rust，#设计 Rust"), ["Rust", "设计"]);
        Ok(())
    }
}
