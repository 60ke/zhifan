mod repair;
pub use repair::ImageRepair;
// User-selected JSON files only. Never follow file URLs or import settings or sharing grants.
use super::{History, validate_png};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
};

const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ITEMS: usize = 100_000;
const APPLE_EPOCH: f64 = 978307200.0;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Archive {
    format: Option<String>,
    schema_version: Option<u32>,
    items: Vec<Item>,
    #[serde(default)]
    pinboards: Vec<Board>,
    #[serde(default, rename = "omittedPngIds")]
    omitted: Vec<i64>,
}
#[derive(Deserialize)]
struct Board {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Item {
    id: String,
    created_at: Option<f64>,
    plain_text: Option<String>,
    title: String,
    tags: String,
    favorite: bool,
    #[serde(rename = "pinboardIDs")]
    boards: Vec<String>,
    is_deleted: bool,
    is_in_history: Option<bool>,
    payloads: HashMap<String, String>,
}

#[derive(Default, Debug)]
pub struct Report {
    pub added: usize,
    pub images: usize,
    pub duplicates: usize,
    pub skipped: usize,
    pub expired: usize,
    pub omitted: usize,
}
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.omitted != 0 {
            write!(f, "部分备份 · 原库遗漏 {} 张图片 · ", self.omitted)?;
        }
        if self.expired > 0 {
            write!(f, "已跳过过期记录 {} 条 · ", self.expired)?;
        }
        write!(
            f,
            "新增 {} 条，重复 {} 条，共跳过 {} 条",
            self.added, self.duplicates, self.skipped
        )
    }
}

fn read(path: &Path) -> Result<Archive> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "请选择不超过 256 MiB 的 JSON 文件"
    );
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "备份文件过大");
    let archive: Archive = serde_json::from_slice(&bytes)
        .map_err(|e| anyhow::anyhow!("无效备份，行 {} 列 {}", e.line(), e.column()))?;
    ensure!(
        archive.items.len() + archive.omitted.len() <= MAX_ITEMS,
        "记录数超过 10 万条"
    );
    ensure!(
        matches!(
            archive.format.as_deref(),
            Some("zhifan-1" | "pasto-linux-1")
        ) || (archive.format.is_none() && archive.schema_version == Some(1)),
        "不支持的备份版本"
    );
    Ok(archive)
}

// Legacy IDs acquire a namespace on import. Reserve space for it when
// validating a subsequent native backup of a migrated record.
fn valid_id(id: &str, native: bool) -> bool {
    !id.is_empty() && (id.len() <= 128 || (native && id.starts_with("pasto:") && id.len() <= 134))
}

fn decode(value: &str, limit: usize) -> Result<Vec<u8>> {
    ensure!(value.len() <= limit.div_ceil(3) * 4, "单条内容过大");
    let bytes = STANDARD.decode(value)?;
    ensure!(bytes.len() <= limit, "单条内容过大");
    Ok(bytes)
}

pub struct ExportReport {
    pub count: usize,
    pub omitted: Vec<i64>,
    pub expired: usize,
}

impl History {
    pub fn export_archive(&self, path: &Path) -> Result<usize> {
        Ok(self.write_archive(path, false)?.count)
    }

    /// Explicit recovery only. Never downgrade an image caption to a text clip.
    pub fn export_recoverable(&self, path: &Path) -> Result<(usize, Vec<i64>)> {
        let report = self.write_archive(path, true)?;
        Ok((report.count, report.omitted))
    }

    pub fn write_archive(&self, path: &Path, skip_invalid_png: bool) -> Result<ExportReport> {
        let tx = self.0.unchecked_transaction()?;
        let cutoff = self.archive_cutoff()?;
        // Filter before sorting so aged image blobs never enter the export sorter.
        let expired = match cutoff {
            Some(limit) => tx.query_row(
                "SELECT count(*) FROM clips WHERE favorite=0 AND created<?",
                [limit],
                |r| r.get(0),
            )?,
            None => 0,
        };
        let mut omitted = Vec::new();
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut count = 0;
        {
            let mut writer = BufWriter::new(temp.as_file_mut());
            writer.write_all(br#"{"format":"zhifan-1","items":["#)?;
            // Never pass oversized blobs through the sorter. NULL means text;
            // a malformed image must instead take the invalid PNG path.
            let mut stmt = tx.prepare(
                "SELECT a.origin,c.created,c.body,c.tags,c.favorite,
                 CASE WHEN i.id IS NULL THEN NULL
                      WHEN typeof(i.png)='blob' AND length(i.png)<=8388608 THEN i.png
                      ELSE X'' END,c.id FROM clips c
                 LEFT JOIN archive_ids a ON a.clip_id=c.id LEFT JOIN images i ON i.id=c.id
                 WHERE ?1 IS NULL OR c.favorite<>0 OR c.created>=?1
                 ORDER BY c.created,c.ordinal,c.id",
            )?;
            let mut rows = stmt.query([cutoff])?;
            while let Some(row) = rows.next()? {
                ensure!(count + omitted.len() < MAX_ITEMS, "记录数超过 10 万条");
                let id: i64 = row.get(6)?;
                let png = row.get_ref(5)?.as_blob_or_null()?;
                if let Some(data) = png
                    && let Err(error) = validate_png(data)
                {
                    if !skip_invalid_png {
                        return Err(error).with_context(|| {
                            format!("本地 ID {id} 的 PNG 无效，可选择跳过坏图导出")
                        });
                    }
                    omitted.push(id);
                    continue;
                }
                let mut item = Item {
                    id: row.get(0)?,
                    created_at: Some(row.get::<_, i64>(1)? as f64),
                    plain_text: Some(row.get(2)?),
                    tags: row.get(3)?,
                    favorite: row.get(4)?,
                    ..Default::default()
                };
                ensure!(valid_id(&item.id, true), "本地 ID {id} 的标识无效");
                ensure!(
                    (0..253402300800_i64).contains(&row.get::<_, i64>(1)?),
                    "本地 ID {id} 的创建时间无效"
                );
                super::checked_tags(item.plain_text.as_deref().unwrap_or_default(), &item.tags)
                    .with_context(|| format!("本地 ID {id} 的文本或标签无效"))?;
                if let Some(png) = png {
                    item.payloads
                        .insert("image/png".into(), STANDARD.encode(png));
                }
                if count > 0 {
                    writer.write_all(b",")?;
                }
                serde_json::to_writer(&mut writer, &item)?;
                count += 1;
                ensure!(
                    writer.get_ref().metadata()?.len() + writer.buffer().len() as u64 + 2
                        <= MAX_BYTES,
                    "备份超过 256 MiB"
                );
            }
            ensure!(
                count > 0 || omitted.is_empty(),
                "全部图片均无法导出，未创建空备份"
            );
            writer.write_all(b"]")?;
            if !omitted.is_empty() {
                writer.write_all(br#","omittedPngIds":"#)?;
                serde_json::to_writer(&mut writer, &omitted)?;
            }
            writer.write_all(b"}")?;
            writer.flush()?;
            ensure!(
                writer.get_ref().metadata()?.len() <= MAX_BYTES,
                "备份超过 256 MiB"
            );
        }
        tx.commit()?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(path)
            .context("无法保存，请使用未占用的新文件名")?;
        Ok(ExportReport {
            count,
            omitted,
            expired,
        })
    }

    pub fn import_archive(&self, path: &Path) -> Result<Report> {
        let archive = read(path)?;
        let tx = self.0.unchecked_transaction()?;
        let report = process(archive, Some(self))?;
        tx.commit()?;
        Ok(report)
    }
}

/// Check the archive in isolation. Local duplicates must not hide broken payloads.
pub fn verify(path: &Path) -> Result<Report> {
    process(read(path)?, None)
}

fn process(archive: Archive, target: Option<&History>) -> Result<Report> {
    let cutoff = target.map(History::archive_cutoff).transpose()?.flatten();
    let native = archive.format.as_deref() == Some("zhifan-1");
    let boards: HashMap<_, _> = archive
        .pinboards
        .into_iter()
        .map(|b| (b.id, b.name))
        .collect();
    let mut seen = HashSet::new();
    let mut report = Report {
        omitted: archive.omitted.len(),
        ..Report::default()
    };
    for (index, item) in archive.items.into_iter().enumerate() {
        if item.is_deleted || (item.is_in_history == Some(false) && item.boards.is_empty()) {
            report.skipped += 1;
            continue;
        }
        ensure!(valid_id(&item.id, native), "第 {} 条标识无效", index + 1);
        let key = if native {
            item.id
        } else {
            format!("pasto:{}", item.id.to_ascii_lowercase())
        };
        if let Some(db) = target
            && db
                .0
                .prepare_cached("SELECT 1 FROM archive_ids WHERE origin=?")?
                .exists([&key])?
        {
            report.duplicates += 1;
            continue;
        }
        let created = item
            .created_at
            .with_context(|| format!("第 {} 条缺少创建时间", index + 1))?
            + if native { 0. } else { APPLE_EPOCH };
        ensure!(
            (0.0..253402300800.0).contains(&created),
            "第 {} 条创建时间无效",
            index + 1
        );
        let mut tags = if native { item.tags } else { String::new() };
        for name in item.boards.iter().filter_map(|id| boards.get(id)) {
            ensure!(tags.len() + name.len() <= 4096, "分组过长");
            tags.push(' ');
            tags.push_str(&name.replace([' ', ',', '，', '\n'], "_"));
        }
        let payload = |types: &[&str]| types.iter().find_map(|key| item.payloads.get(*key));
        let png = payload(&["image/png", "public.png"])
            .map(|s| decode(s, 8 * 1024 * 1024))
            .transpose()
            .with_context(|| format!("第 {} 条 PNG 编码无效", index + 1))?;
        let mut text = item.plain_text.unwrap_or_default();
        if text.trim().is_empty() {
            if png.is_some() {
                text = if item.title.trim().is_empty() {
                    "图片 PNG".into()
                } else {
                    item.title
                };
            } else if let Some(value) = payload(&[
                "public.utf8-plain-text",
                "text/plain;charset=utf-8",
                "text/plain",
                "UTF8_STRING",
                "text/uri-list",
            ]) {
                text = String::from_utf8(decode(value, 262144)?)?;
            }
        }
        if text.trim().is_empty() && !native {
            report.skipped += 1;
            continue;
        }
        if let Some(data) = &png {
            validate_png(data).with_context(|| format!("第 {} 条 PNG 无效", index + 1))?;
        }
        let favorite = item.favorite || !item.boards.is_empty();
        if !favorite && cutoff.is_some_and(|limit| (created as i64) < limit) {
            super::checked_tags(&text, &tags)
                .with_context(|| format!("第 {} 条文本或标签无效", index + 1))?;
            report.expired += 1;
            report.skipped += 1;
            continue;
        }
        if let Some(db) = target {
            let id = db.save(None, &text, &tags)?;
            if let Some(data) = &png {
                db.attach_png(id, data)?;
            }
            db.0.execute(
                "UPDATE clips SET created=?,favorite=?,ordinal=0 WHERE id=?",
                params![created as i64, favorite, id],
            )?;
            db.0.execute(
                "UPDATE archive_ids SET origin=? WHERE clip_id=?",
                params![key, id],
            )?;
        } else {
            super::checked_tags(&text, &tags)
                .with_context(|| format!("第 {} 条文本或标签无效", index + 1))?;
            if !seen.insert(key) {
                report.duplicates += 1;
                continue;
            }
        }
        report.images += usize::from(png.is_some());
        report.added += 1;
    }
    Ok(report)
}
