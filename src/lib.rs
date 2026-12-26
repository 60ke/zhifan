pub mod archive;
pub mod batch;
pub mod capture;
pub mod cleanup;
pub mod deletion;
pub mod edit;
mod recovery;
pub mod search;
pub mod sharing;
pub mod tags;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use std::path::PathBuf;

pub fn path() -> Result<PathBuf> {
    let dir = directories::ProjectDirs::from("", "zhifan", "zhifan")
        .context("缺少用户数据目录")?
        .data_local_dir()
        .to_owned();
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir)?;
    Ok(dir.join("history.db"))
}

pub struct History(Connection);

/// Exclusive boundary in newest-first order: creation time, promotion order, ID.
/// This position is never used as evidence of a sharing grant.
pub type SharedCursor = [i64; 3];

#[derive(Clone, Debug, serde::Serialize)]
pub struct Clip {
    pub id: i64,
    pub body: String,
    pub tags: String,
    pub favorite: bool,
    pub shared: bool,
    pub time: String,
    pub image: bool,
    #[serde(skip)]
    pub image_stamp: Option<i64>,
    #[serde(skip)]
    pub expires: Option<String>,
}

fn normalize(tags: &str) -> String {
    let mut unique = Vec::new();
    for tag in tags
        .split([' ', ',', '，', '\n'])
        .map(|t| t.trim().trim_start_matches('#'))
    {
        if !tag.is_empty() && !unique.contains(&tag) {
            unique.push(tag)
        }
    }
    unique.join(" ")
}

/// Check input bounds before allocating a decoded image or starting a write.
pub fn validate_png_bounds(bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() <= 8 * 1024 * 1024
            && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            && bytes.len() > 24,
        "无效或过大的 PNG"
    );
    let width = u32::from_be_bytes(bytes[16..20].try_into()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into()?);
    ensure!(
        width > 0 && height > 0 && width.saturating_mul(height) <= 12_000_000,
        "图片尺寸超限"
    );
    Ok(())
}

fn png_reader(
    bytes: &[u8],
    transform: png::Transformations,
) -> Result<png::Reader<std::io::Cursor<&[u8]>>> {
    validate_png_bounds(bytes)?;
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    decoder.ignore_checksums(false);
    decoder.set_transformations(transform);
    let reader = decoder.read_info().context("PNG 文件头无效")?;
    ensure!(
        reader.info().animation_control.is_none(),
        "暂不支持动态 PNG"
    );
    Ok(reader)
}

/// Clipboard capture and list copies don't need a raster.
fn validate_png(bytes: &[u8]) -> Result<()> {
    let mut reader = png_reader(bytes, png::Transformations::IDENTITY)?;
    while reader.next_row().context("PNG 像素数据损坏")?.is_some() {}
    reader.finish().context("PNG 不完整或校验失败")?;
    Ok(())
}

/// Collectors and previews can transfer validated bytes without a second decode.
#[derive(PartialEq)]
pub struct CheckedPng(Vec<u8>);

impl CheckedPng {
    pub fn new(bytes: Vec<u8>) -> Result<Self> {
        validate_png(&bytes)?;
        Ok(Self(bytes))
    }
    /// Decode once for display and validate through IEND before exposing the
    /// original compressed bytes for copying.
    pub fn decode(bytes: Vec<u8>) -> Result<(Self, image::RgbaImage)> {
        Self::decode_while(bytes, || true)
    }

    /// Stop work on stale display requests. Partial images are never returned.
    pub fn decode_while(
        bytes: Vec<u8>,
        keep: impl Fn() -> bool,
    ) -> Result<(Self, image::RgbaImage)> {
        use png::Transformations as T;
        ensure!(keep(), "图片请求已取消");
        let mut reader = png_reader(&bytes, T::ALPHA | T::STRIP_16)?;
        let mut data = vec![0; reader.output_buffer_size().context("图片尺寸超限")?];
        let (width, height) = reader.info().size();
        let color = reader.output_color_type().0;
        if reader.info().interlaced {
            // Let the decoder assemble the Adam7 passes.
            reader.next_frame(&mut data).context("PNG 像素数据损坏")?;
        } else {
            let stride = reader.output_line_size(width).context("图片尺寸超限")?;
            for row in data.chunks_exact_mut(stride) {
                ensure!(keep(), "图片请求已取消");
                reader
                    .read_row(row)
                    .context("PNG 像素数据损坏")?
                    .context("PNG 缺少像素行")?;
            }
            // Flush the last IDAT before checking the rest of the stream.
            ensure!(
                reader.next_row().context("PNG 像素数据损坏")?.is_none(),
                "PNG 像素行超限"
            );
        }
        ensure!(keep(), "图片请求已取消");
        reader.finish().context("PNG 不完整或校验失败")?;
        drop(reader);
        let pixels = match color {
            png::ColorType::Rgba => image::RgbaImage::from_raw(width, height, data),
            png::ColorType::GrayscaleAlpha => image::GrayAlphaImage::from_raw(width, height, data)
                .map(|gray| image::DynamicImage::ImageLumaA8(gray).into_rgba8()),
            _ => None,
        }
        .context("PNG 颜色格式无效")?;
        Ok((Self(bytes), pixels))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

fn checked_tags(body: &str, tags: &str) -> Result<String> {
    ensure!(
        !body.trim().is_empty() && body.len() <= 262144,
        "内容为空或超过 256 KiB"
    );
    ensure!(tags.len() <= 4096, "标签过长");
    let tags = normalize(tags);
    ensure!(tags.len() <= 512, "标签过长");
    Ok(tags)
}

impl History {
    pub fn open(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS clips(
          id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL,
          tags TEXT DEFAULT '' NOT NULL, favorite INTEGER DEFAULT 0 NOT NULL,
          shared INTEGER DEFAULT 0 NOT NULL, created INTEGER DEFAULT(unixepoch()) NOT NULL);
        CREATE TABLE IF NOT EXISTS images(id INTEGER PRIMARY KEY, png BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS archive_ids(clip_id INTEGER PRIMARY KEY,origin TEXT UNIQUE NOT NULL);
        CREATE TRIGGER IF NOT EXISTS archive_insert AFTER INSERT ON clips BEGIN
          INSERT INTO archive_ids VALUES(NEW.id,lower(hex(randomblob(16))));
        END;
        CREATE TRIGGER IF NOT EXISTS archive_delete AFTER DELETE ON clips BEGIN
          DELETE FROM archive_ids WHERE clip_id=OLD.id;
        END;
        INSERT INTO archive_ids SELECT id,lower(hex(randomblob(16))) FROM clips
          WHERE NOT EXISTS(SELECT 1 FROM archive_ids WHERE clip_id=clips.id);",
        )?;
        sharing::migrate(&db)?;
        capture::migrate(&db)?;
        recovery::migrate(&db)?;
        deletion::migrate(&db)?;
        Ok(Self(db))
    }
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }
    pub fn setting(&self, key: &str) -> Option<String> {
        self.0
            .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                r.get(0)
            })
            .ok()
    }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        self.0
            .execute("INSERT OR REPLACE INTO settings VALUES(?,?)", [key, value])?;
        Ok(())
    }
    pub fn save(&self, id: Option<i64>, body: &str, tags: &str) -> Result<i64> {
        let tags = checked_tags(body, tags)?;
        if let Some(id) = id {
            // Sharing authorizes a snapshot. Never silently publish a subsequent edit.
            ensure!(
                self.0.execute(
                    "UPDATE clips SET body=?,tags=?,shared=0,share_until=0 WHERE id=?",
                    params![body, tags, id]
                )? == 1,
                "记录不存在"
            );
            Ok(id)
        } else {
            self.0.execute(
                "INSERT INTO clips(body,tags) VALUES(?,?)",
                params![body, tags],
            )?;
            Ok(self.0.last_insert_rowid())
        }
    }

    pub fn save_png(&self, bytes: &[u8], label: &str, tags: &str) -> Result<i64> {
        validate_png(bytes)?;
        self.save_valid_png(bytes, label, tags)
    }
    pub fn save_checked_png(&self, png: &CheckedPng, label: &str, tags: &str) -> Result<i64> {
        self.save_valid_png(png.bytes(), label, tags)
    }
    fn save_valid_png(&self, bytes: &[u8], label: &str, tags: &str) -> Result<i64> {
        let tx = self.0.unchecked_transaction()?;
        let id = self.save(None, label, tags)?;
        self.attach_png(id, bytes)?;
        tx.commit()?;
        Ok(id)
    }
    fn attach_png(&self, id: i64, bytes: &[u8]) -> Result<()> {
        validate_png_bounds(bytes)?;
        self.0
            .execute("INSERT INTO images VALUES(?,?)", params![id, bytes])?;
        Ok(())
    }
    pub fn duplicate(&self, source: i64, body: &str, tags: &str) -> Result<i64> {
        self.copy_edit(&self.begin_edit(source)?, body, tags)
    }
    pub fn clip_origin(&self, id: i64) -> Result<String> {
        Ok(self
            .0
            .prepare_cached("SELECT origin FROM archive_ids WHERE clip_id=?")?
            .query_row([id], |r| r.get(0))?)
    }

    pub fn same_clip(&self, id: i64, origin: &str) -> Result<bool> {
        Ok(self
            .0
            .prepare_cached("SELECT 1 FROM archive_ids WHERE clip_id=? AND origin=?")?
            .exists(params![id, origin])?)
    }

    // Bind the background PNG read to the card that requested it, including
    // the gap between dispatch and the worker opening its SQLite connection.
    pub fn card_png(&self, id: i64, origin: &str) -> Result<Vec<u8>> {
        let tx = self.0.unchecked_transaction()?;
        ensure!(self.same_clip(id, origin)?, "图片记录已替换，请重新选择");
        let bytes = self.png(id)?;
        tx.commit()?;
        Ok(bytes)
    }

    pub fn png(&self, id: i64) -> Result<Vec<u8>> {
        // Check the length in SQLite before materializing a legacy blob in memory.
        let bytes: Option<Vec<u8>> = self.0.query_row(
            "SELECT CASE WHEN length(png) <= 8388608 THEN png END FROM images WHERE id=?",
            [id],
            |r| r.get(0),
        )?;
        bytes.context("图片超过 8 MiB")
    }
    pub fn is_favorite(&self, id: i64) -> Result<bool> {
        Ok(self
            .0
            .query_row("SELECT favorite FROM clips WHERE id=?", [id], |r| r.get(0))?)
    }
    /// Set the requested state even if another window changed it since rendering.
    pub fn set_favorite(&self, id: i64, on: bool) -> Result<()> {
        self.set_card_favorite(id, on, None)
    }
    pub fn set_card_favorite(&self, id: i64, on: bool, expected: Option<&str>) -> Result<()> {
        let found = self.0.execute(
            "UPDATE clips SET favorite=?2 WHERE id=?1
            AND (?3 IS NULL OR EXISTS(SELECT 1 FROM archive_ids WHERE clip_id=?1 AND origin=?3))",
            params![id, on, expected],
        )?;
        ensure!(found == 1, "记录已删除或替换，请重新选择");
        Ok(())
    }
    pub fn favorite(&self, id: i64) -> Result<()> {
        self.0
            .execute("UPDATE clips SET favorite=NOT favorite WHERE id=?", [id])?;
        Ok(())
    }
    pub fn delete(&self, id: i64) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.delete_row(id)?;
        tx.commit()?;
        Ok(())
    }
    fn delete_row(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM images WHERE id=?", [id])?;
        self.0.execute("DELETE FROM clips WHERE id=?", [id])?;
        Ok(())
    }
    pub fn body(&self, id: i64) -> Result<String> {
        Ok(self
            .0
            .query_row("SELECT body FROM clips WHERE id=?", [id], |r| r.get(0))?)
    }
    pub fn is_image(&self, id: i64) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM images WHERE id=?)",
            [id],
            |r| r.get(0),
        )?)
    }
    // MCP has a separate, permission-gated query. It never uses UI search results.
    fn shared_query(&self, q: &str) -> Result<Vec<Clip>> {
        let matcher = search::Search {
            text: q.into(),
            ..Default::default()
        }
        .compile()?;
        self.shared_results(matcher, 20)
    }

    fn shared_results(&self, matcher: search::Matcher, limit: usize) -> Result<Vec<Clip>> {
        Ok(self.shared_rows(matcher, limit, None, false)?.0)
    }

    pub fn shared_page(
        matcher: search::Matcher,
        limit: usize,
        before: Option<SharedCursor>,
    ) -> Result<(Vec<Clip>, Option<SharedCursor>)> {
        Self::reader(&path()?)?.shared_rows(matcher, limit, before, true)
    }

    fn shared_rows(
        &self,
        matcher: search::Matcher,
        limit: usize,
        before: Option<SharedCursor>,
        lookahead: bool,
    ) -> Result<(Vec<Clip>, Option<SharedCursor>)> {
        ensure!((1..=20).contains(&limit), "无效结果数量");
        // Older databases have no promotion order. Use zero in the cursor
        // without requiring the GUI to migrate a read-only database.
        let promoted = capture::has_ordinal(&self.0)?;
        let ordinal = if promoted { "ordinal" } else { "0" };
        let mut sql = format!(
            "SELECT id,body,tags,favorite,1,strftime('%m-%d %H:%M',created,'unixepoch','localtime'),0,NULL,created,{ordinal} {}",
            self.shared_scope()?
        );
        let mut args = Vec::new();
        if let Some(cursor) = before {
            sql.push_str(&format!(" AND (created,{ordinal},id) < (?,?,?)"));
            args.extend(cursor);
        }
        matcher.append_condition(&self.0, &mut sql)?;
        if promoted {
            sql.push_str(" ORDER BY created DESC,ordinal DESC,id DESC LIMIT ?");
        } else {
            sql.push_str(" ORDER BY created DESC,id DESC LIMIT ?");
        }
        args.push(limit as i64 + i64::from(lookahead));
        let mut stmt = self.0.prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
        let mut items = Vec::with_capacity(limit);
        let mut last = None;
        while let Some(row) = rows.next()? {
            if items.len() == limit {
                return Ok((items, last));
            }
            let clip = Clip::from_row(row)?;
            if lookahead && items.len() + 1 == limit {
                last = Some([row.get(8)?, row.get(9)?, clip.id]);
            }
            items.push(clip);
        }
        Ok((items, None))
    }
    // Both search and direct reads check the grant in the same statement
    // that fetches the text. Do not trust an ID from an earlier search.
    fn shared_scope(&self) -> Result<String> {
        // Older installations have no deadlines until the GUI upgrades the database.
        let grant = if sharing::has_deadline(&self.0)? {
            "(shared=1 OR share_until>unixepoch())"
        } else {
            "shared=1"
        };
        Ok(format!("
        FROM clips WHERE {grant} AND NOT EXISTS(SELECT 1 FROM images WHERE images.id=clips.id)
        AND (SELECT value FROM settings WHERE key='mcp')='on'
        AND (favorite OR created >= unixepoch() - 86400 * COALESCE(
            (SELECT CAST(value AS INTEGER) FROM settings WHERE key='retention' AND value IN ('7','30','90')), 1000000))
        "))
    }

    pub fn shared_text(id: i64) -> Result<Option<String>> {
        Ok(Self::shared_content(id)?.map(|(body, _)| body))
    }

    // Read both fields from the very same authorized snapshot.
    pub fn shared_content(id: i64) -> Result<Option<(String, String)>> {
        use rusqlite::OptionalExtension;
        let db = Self::reader(&path()?)?;
        let sql = format!("SELECT body,tags {} AND clips.id=?", db.shared_scope()?);
        Ok(db
            .0
            .query_row(&sql, [id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?)
    }

    pub fn shared_limited(matcher: search::Matcher, limit: usize) -> Result<Vec<Clip>> {
        Self::reader(&path()?)?.shared_results(matcher, limit)
    }

    pub fn reader(path: &std::path::Path) -> Result<Self> {
        Ok(Self(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?))
    }
    pub fn shared_search(q: &str) -> Result<Vec<Clip>> {
        Self::reader(&path()?)?.shared_query(q)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn store() -> History {
        History::open(Connection::open_in_memory().unwrap()).unwrap()
    }
    #[test]
    fn preview_expands_colors_without_reencoding_original() -> Result<()> {
        use png::{BitDepth::*, ColorType::*};
        for (color, depth, input, rgba) in [
            (Grayscale, One, &[0x80][..], [255, 255, 255, 255]),
            (GrayscaleAlpha, Eight, &[51, 90], [51, 51, 51, 90]),
            (Indexed, One, &[0], [12, 45, 78, 123]),
            (
                Rgb,
                Sixteen,
                &[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc],
                [0x12, 0x56, 0x9a, 255],
            ),
        ] {
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
                encoder.set_color(color);
                encoder.set_depth(depth);
                if color == Indexed {
                    encoder.set_palette(vec![12, 45, 78]);
                    encoder.set_trns(vec![123]);
                }
                let mut writer = encoder.write_header()?;
                writer.write_image_data(input)?;
                writer.finish()?;
            }
            let (original, pixels) = CheckedPng::decode(bytes.clone())?;
            assert_eq!(pixels.get_pixel(0, 0).0, rgba, "{color:?}");
            assert_eq!(original.bytes(), bytes);
        }
        Ok(())
    }

    #[test]
    fn cancelled_decode_never_returns_partial_pixels() {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(32, 100)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        let checks = std::cell::Cell::new(0);
        let result = CheckedPng::decode_while(out.into_inner(), || {
            checks.set(checks.get() + 1);
            checks.get() < 10
        });
        assert!(matches!(result, Err(e) if e.to_string().contains("已取消")));
        assert_eq!(checks.get(), 10);
    }

    #[test]
    fn png_dimensions_are_bounded_before_capture() {
        let mut bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"))[..33].to_vec();
        assert!(validate_png_bounds(&bytes[..24]).is_err());
        for (w, h, allowed) in [
            (4000u32, 3000u32, true),
            (4001, 3000, false),
            (0, 128, false),
            (u32::MAX, 2, false),
        ] {
            bytes[16..20].copy_from_slice(&w.to_be_bytes());
            bytes[20..24].copy_from_slice(&h.to_be_bytes());
            assert_eq!(validate_png_bounds(&bytes).is_ok(), allowed);
        }
    }

    #[test]
    fn invalid_png_never_leaves_a_caption_or_archive_id() -> Result<()> {
        let h = store();
        let image = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let mut bad_crc = image.to_vec();
        let pos = bad_crc.windows(4).position(|b| b == b"IDAT").unwrap();
        let size = u32::from_be_bytes(bad_crc[pos - 4..pos].try_into()?) as usize;
        bad_crc[pos + 4 + size] ^= 1;
        for bytes in [&image[..33], &image[..image.len() - 10], &bad_crc[..]] {
            assert!(validate_png_bounds(bytes).is_ok());
            assert!(CheckedPng::new(bytes.to_vec()).is_err());
            assert!(h.save_png(bytes, "broken", "").is_err());
            assert!(h.capture(capture::Item::Png(bytes)).is_err());
        }
        for table in ["clips", "images", "archive_ids"] {
            assert_eq!(
                h.0.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))?,
                0
            );
        }
        let checked = CheckedPng::new(image.to_vec())?;
        let id = h.capture_checked_png(&checked)?;
        assert_eq!(h.png(id)?, image);
        Ok(())
    }

    #[test]
    fn oversized_stored_image_is_not_loaded() -> Result<()> {
        let db = store();
        let id = db.save(None, "photo", "")?;
        db.0.execute(
            "INSERT INTO images(id,png) VALUES(?,zeroblob(8388609))",
            [id],
        )?;
        assert!(db.png(id).unwrap_err().to_string().contains("8 MiB"));
        Ok(())
    }

    #[test]
    fn png_roundtrip() {
        let h = store();
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let id = h.save_png(png, "图片", "test").unwrap();
        assert_eq!(h.png(id).unwrap(), png);
        h.set("mcp", "on").unwrap();
        assert!(h.review(id).is_err());
        assert!(h.shared_query("").unwrap().is_empty());
        let snapshot = h.begin_edit(id).unwrap();
        let duplicate = h.duplicate(id, "副本", "新").unwrap();
        h.delete(id).unwrap();
        assert_eq!(h.png(duplicate).unwrap(), png);
        assert!(h.duplicate(id, "副本", "").is_err());
        assert!(h.png(id).is_err());
        assert!(h.copy_edit(&snapshot, "草稿", "").is_err());
        assert_eq!(
            h.0.query_row("SELECT count(*) FROM clips", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn search() {
        let h = store();
        let id = h.save(None, " Rust 设计\n", "#UI，设计 UI").unwrap();
        h.save(None, "其它", "设计稿").unwrap();
        assert_eq!(h.list("#设计", false).unwrap().len(), 1);
        assert_eq!(h.list("rust", false).unwrap()[0].tags, "UI 设计");
        h.favorite(id).unwrap();
        assert_eq!(h.list("", true).unwrap()[0].body, " Rust 设计\n");
        h.delete(id).unwrap();
        assert!(h.list("", true).unwrap().is_empty());
    }
    #[test]
    fn sharing_requires_two_grants_and_expires_on_edit() {
        let h = store();
        let id = h.save(None, "secret", "shared").unwrap();
        let exposed = || h.shared_query("").unwrap().len();
        h.set("mcp", "on").unwrap();
        assert_eq!(exposed(), 0);
        h.grant(&h.review(id).unwrap(), sharing::Term::UntilRevoked)
            .unwrap();
        assert_eq!(exposed(), 1);
        h.set("mcp", "off").unwrap();
        assert_eq!(exposed(), 0);
        h.save(Some(id), "changed", "").unwrap();
        h.set("mcp", "on").unwrap();
        assert_eq!(exposed(), 0);
    }
    #[test]
    fn cleanup_preserves_favorites_and_respects_age() {
        let h = store();
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let old = h.save_png(png, "图片", "").unwrap();
        let star = h.save(None, "keep", "").unwrap();
        h.favorite(star).unwrap();
        h.0.execute("UPDATE clips SET created=unixepoch()-864000", [])
            .unwrap();
        let current = h.save(None, "new", "").unwrap();
        assert_eq!(h.expire().unwrap(), 0);
        assert!(h.cleanup(Some("0")).is_err());
        assert_eq!(h.cleanup(Some("30")).unwrap(), 0);
        assert_eq!(h.cleanup(Some("7")).unwrap(), 1);
        assert!(h.png(old).is_err());
        assert_eq!(h.body(current).unwrap(), "new");
        assert_eq!(h.cleanup(Some("clear")).unwrap(), 1);
        assert_eq!(h.body(star).unwrap(), "keep");
        assert_eq!(h.setting("retention").unwrap(), "7");
        h.set("mcp", "on").unwrap();
        h.grant(&h.review(star).unwrap(), sharing::Term::UntilRevoked)
            .unwrap();
        assert_eq!(h.revoke_all().unwrap(), 1);
        assert!(!h.list("", false).unwrap()[0].shared);
    }
    #[test]
    fn invalid_edit_is_atomic() {
        let h = store();
        let id = h.save(None, "a", "").unwrap();
        assert!(h.save(Some(id), " ", "").is_err());
        assert_eq!(h.list("", false).unwrap()[0].body, "a");
    }
}
