// User-selected JSON files only. Never follow file URLs or import settings or sharing grants.
use super::History;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufWriter, Cursor, Read, Write},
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
    pub duplicates: usize,
    pub skipped: usize,
}
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "新增 {} 条，重复 {} 条，跳过 {} 条",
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
    ensure!(archive.items.len() <= MAX_ITEMS, "记录数超过 10 万条");
    ensure!(
        matches!(
            archive.format.as_deref(),
            Some("zhifan-1" | "pasto-linux-1")
        ) || (archive.format.is_none() && archive.schema_version == Some(1)),
        "不支持的备份版本"
    );
    Ok(archive)
}

fn decode(value: &str, limit: usize) -> Result<Vec<u8>> {
    ensure!(value.len() <= limit.div_ceil(3) * 4, "单条内容过大");
    let bytes = STANDARD.decode(value)?;
    ensure!(bytes.len() <= limit, "单条内容过大");
    Ok(bytes)
}

fn validate_png(bytes: &[u8]) -> Result<()> {
    let decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    ensure!(
        info.width.saturating_mul(info.height) <= 12_000_000 && info.animation_control.is_none(),
        "图片尺寸超限或为动画"
    );
    let size = reader.output_buffer_size().context("图片尺寸无效")?;
    ensure!(size <= 96_000_000, "图片过大");
    reader.next_frame(&mut vec![0; size])?;
    reader.finish()?;
    Ok(())
}

impl History {
    pub fn export_archive(&self, path: &Path) -> Result<usize> {
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut count = 0;
        {
            let mut writer = BufWriter::new(temp.as_file_mut());
            writer.write_all(br#"{"format":"zhifan-1","items":["#)?;
            let mut stmt=self.0.prepare("SELECT a.origin,c.created,c.body,c.tags,c.favorite,i.png FROM clips c
              JOIN archive_ids a ON a.clip_id=c.id LEFT JOIN images i ON i.id=c.id ORDER BY c.created,c.ordinal,c.id")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                ensure!(count < MAX_ITEMS, "记录数超过 10 万条");
                let mut item = Item {
                    id: row.get(0)?,
                    created_at: Some(row.get::<_, i64>(1)? as f64),
                    plain_text: Some(row.get(2)?),
                    tags: row.get(3)?,
                    favorite: row.get(4)?,
                    ..Default::default()
                };
                if let Some(png) = row.get::<_, Option<Vec<u8>>>(5)? {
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
            writer.write_all(b"]}")?;
            writer.flush()?;
        }
        temp.as_file().sync_all()?;
        temp.persist_noclobber(path)
            .context("无法保存，请使用未占用的新文件名")?;
        Ok(count)
    }

    pub fn import_archive(&self, path: &Path) -> Result<Report> {
        let archive = read(path)?;
        let native = archive.format.as_deref() == Some("zhifan-1");
        let boards: HashMap<_, _> = archive
            .pinboards
            .into_iter()
            .map(|b| (b.id, b.name))
            .collect();
        let tx = self.0.unchecked_transaction()?;
        let mut report = Report::default();
        for (index, item) in archive.items.into_iter().enumerate() {
            if item.is_deleted || (item.is_in_history == Some(false) && item.boards.is_empty()) {
                report.skipped += 1;
                continue;
            }
            ensure!(
                !item.id.is_empty() && item.id.len() <= 128,
                "第 {} 条标识无效",
                index + 1
            );
            let key = if native {
                item.id
            } else {
                format!("pasto:{}", item.id.to_ascii_lowercase())
            };
            if tx
                .prepare_cached("SELECT 1 FROM archive_ids WHERE origin=?")?
                .exists([&key])?
            {
                report.duplicates += 1;
                continue;
            }
            let created =
                item.created_at.context("缺少创建时间")? + if native { 0. } else { APPLE_EPOCH };
            ensure!((0.0..253402300800.0).contains(&created), "创建时间无效");
            let mut tags = if native { item.tags } else { String::new() };
            for name in item.boards.iter().filter_map(|id| boards.get(id)) {
                ensure!(tags.len() + name.len() <= 4096, "分组过长");
                tags.push(' ');
                tags.push_str(&name.replace([' ', ',', '，', '\n'], "_"));
            }
            let payload = |types: &[&str]| types.iter().find_map(|key| item.payloads.get(*key));
            let png = payload(&["image/png", "public.png"])
                .map(|s| decode(s, 8 * 1024 * 1024))
                .transpose()?;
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
            let id = self.save(None, &text, &tags)?;
            if let Some(data) = png {
                validate_png(&data).with_context(|| format!("第 {} 条 PNG 无效", index + 1))?;
                self.attach_png(id, &data)?;
            }
            tx.execute(
                "UPDATE clips SET created=?,favorite=?,ordinal=0 WHERE id=?",
                params![created as i64, item.favorite || !item.boards.is_empty(), id],
            )?;
            tx.execute(
                "UPDATE archive_ids SET origin=? WHERE clip_id=?",
                params![key, id],
            )?;
            report.added += 1;
        }
        tx.commit()?;
        Ok(report)
    }
}
