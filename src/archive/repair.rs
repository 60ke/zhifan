//! Only replace an invalid image for the same persistent archive identity.
//! Keep the reviewed bytes in memory and never reopen a path on confirmation.
use super::{decode, read};
use crate::{CheckedPng, History, validate_png, validate_png_bounds};
use anyhow::{Context, Result, ensure};
use rusqlite::params;
use std::path::Path;

pub struct ImageRepair {
    id: i64,
    origin: String,
    stamp: Option<i64>,
    old: Vec<u8>,
    new: CheckedPng,
}

impl ImageRepair {
    pub fn id(&self) -> i64 {
        self.id
    }
    pub fn image(&self) -> &[u8] {
        self.new.bytes()
    }
}

impl History {
    pub fn review_image_repair(&self, id: i64, path: &Path) -> Result<ImageRepair> {
        let (origin, stamp, old): (String, Option<i64>, Vec<u8>) = self
            .0
            .query_row(
                "SELECT a.origin,v.stamp,i.png FROM images i JOIN archive_ids a ON a.clip_id=i.id
             JOIN clips c ON c.id=i.id LEFT JOIN clip_changes v ON v.clip=i.id
             WHERE i.id=? AND length(i.png)<=8388608",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .context("本地图片不存在或超过大小限制")?;
        validate_png_bounds(&old).context("无法核对原图尺寸，保留本地记录")?;
        ensure!(validate_png(&old).is_err(), "本地 PNG 完整，无需修复");
        if let Ok(reader) = png::Decoder::new(std::io::Cursor::new(&old)).read_info() {
            ensure!(reader.info().animation_control.is_none(), "不替换动态 PNG");
        }
        let archive = read(path)?;
        let native = archive.format.as_deref() == Some("zhifan-1");
        let mut items = archive.items.into_iter().filter(|item| {
            if native {
                item.id == origin
            } else {
                origin
                    .strip_prefix("pasto:")
                    .is_some_and(|s| s.eq_ignore_ascii_case(&item.id))
            }
        });
        let item = items.next().context("备份中没有对应记录")?;
        ensure!(items.next().is_none(), "备份中存在重复标识，无法确认原图");
        ensure!(
            !item.is_deleted && (item.is_in_history != Some(false) || !item.boards.is_empty()),
            "备份记录已移除"
        );
        let data = item
            .payloads
            .get("image/png")
            .or_else(|| item.payloads.get("public.png"))
            .context("备份中没有原图")?;
        let new = CheckedPng::new(decode(data, 8 * 1024 * 1024)?).context("备份中的 PNG 无效")?;
        ensure!(old[..24] == new.bytes()[..24], "图片尺寸或文件头不匹配");
        Ok(ImageRepair {
            id,
            origin,
            stamp,
            old,
            new,
        })
    }

    pub fn confirm_image_repair(&self, plan: ImageRepair) -> Result<()> {
        let changed = self.0.execute(
            "UPDATE images SET png=?1 WHERE id=?2 AND png=?3
             AND (SELECT origin FROM archive_ids WHERE clip_id=?2)=?4
             AND (SELECT stamp FROM clip_changes WHERE clip=?2) IS ?5",
            params![plan.new.bytes(), plan.id, plan.old, plan.origin, plan.stamp],
        )?;
        ensure!(changed == 1, "记录已变化，修复已取消，请重新核对");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::json;
    use std::fs;
    const PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));

    #[test]
    fn only_confirmed_bytes_change_and_concurrent_edits_cancel() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let db = History::open(rusqlite::Connection::open(&path)?)?;
        let id = db.save_png(PNG, "原图", "old")?;
        let backup = dir.path().join("original.json");
        db.export_archive(&backup)?;
        assert!(db.review_image_repair(id, &backup).is_err());
        db.0.execute("UPDATE images SET png=?", [&PNG[..33]])?;
        db.save(Some(id), "新说明", "设计")?;
        let reader = History::reader(&path)?;
        let stale = reader.review_image_repair(id, &backup)?;
        db.favorite(id)?;
        assert!(db.confirm_image_repair(stale).is_err());
        assert_eq!(db.png(id)?, &PNG[..33]);
        let review = reader.review_image_repair(id, &backup)?;
        let snapshot = db.begin_edit(id)?;
        fs::write(&backup, "replaced after review")?;
        db.confirm_image_repair(review)?;
        assert_eq!(db.png(id)?, PNG);
        assert!(snapshot == db.begin_edit(id)?);
        assert_eq!(db.export_archive(&dir.path().join("fixed.json"))?, 1);
        Ok(())
    }

    #[test]
    fn legacy_id_must_be_unique_and_image_must_match_header() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let backup = dir.path().join("pasto.json");
        let db = History::open(rusqlite::Connection::open_in_memory()?)?;
        let item =
            json!({"id":"AbC","createdAt":300,"payloads":{"public.png":STANDARD.encode(PNG)}});
        let write = |items| {
            fs::write(
                &backup,
                json!({"schemaVersion":1,"items":items}).to_string(),
            )
        };
        write(json!([item]))?;
        db.import_archive(&backup)?;
        let id = db.list("", false)?[0].id;
        db.0.execute("UPDATE images SET png=?", [&PNG[..33]])?;
        for bad in [
            json!([item, item]),
            json!([]),
            json!([{"id":"abc","payloads":{"public.png":"AA=="}}]),
        ] {
            write(bad)?;
            assert!(db.review_image_repair(id, &backup).is_err());
        }
        write(json!([item]))?;
        let plan = db.review_image_repair(id, &backup)?;
        let mut other = PNG[..33].to_vec();
        other[19] ^= 1;
        db.0.execute("UPDATE images SET png=?", [&other])?;
        assert!(db.confirm_image_repair(plan).is_err());
        assert!(db.review_image_repair(id, &backup).is_err());
        assert_eq!(db.png(id)?, other);
        Ok(())
    }
}
