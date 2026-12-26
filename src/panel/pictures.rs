// Keep visible thumbnails and at most two neighbours on each side. Each panel runs at most one
// decode at a time even if the user scrolls past hundreds of large images.
use super::{Panel, viewer::Viewer};
use anyhow::Result;
use gpui::{App, AppContext, Context, RenderImage, Window};
use image::Frame;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{collections::HashMap, path::Path, sync::Arc};
use zhifan::CheckedPng;

// GPUI 0.2.2 can draw without presenting during rapid input. Blade may still
// have a pending upload referencing this atlas slot. Frame callbacks run
// *before* presentation, so allow one presentation between removal and eviction.
fn retire(window: &Window, image: Arc<RenderImage>) {
    window.on_next_frame(move |w, _| {
        w.on_next_frame(move |w, _| {
            let _ = w.drop_image(image);
        });
    });
}

struct Loading {
    id: i64,
    full: bool,
    cancelled: Arc<AtomicBool>,
}

impl Loading {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

const CARD_EDGE: u32 = 512;
const ROW_EDGE: u32 = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ThumbnailSpec {
    stamp: Option<i64>,
    edge: u32,
}

struct Thumbnail {
    origin: String,
    spec: ThumbnailSpec,
    image: Option<Arc<RenderImage>>,
}

// A panel has a single decoder. Visit the selection first, then its
// neighbours by distance, without allocating or changing presentation order.
pub(super) fn load_order(count: usize, selected: Option<usize>) -> impl Iterator<Item = usize> {
    let center = selected.filter(|&i| i < count).unwrap_or(0);
    (0..count).flat_map(move |distance| {
        let right = center.checked_add(distance).filter(|&i| i < count);
        let left = center.checked_sub(distance).filter(|_| distance != 0);
        right.into_iter().chain(left)
    })
}

// Reuse only completed neighbours. Never start speculative decodes.
pub(super) fn nearby(ids: &[i64], visible: std::ops::Range<usize>) -> &[i64] {
    if visible.is_empty() {
        return &[];
    }
    &ids[visible.start.saturating_sub(2)..visible.end.saturating_add(2).min(ids.len())]
}

type FullPhoto = Result<Arc<Photo>, String>;

#[derive(Default)]
pub(super) struct Pictures {
    thumbnails: HashMap<i64, Thumbnail>,
    full: Option<(i64, FullPhoto)>,
    pub viewer: Viewer,
    pub list_copy: Option<(i64, gpui::Task<()>)>,
    pub pending_copy: Option<(super::Command, std::time::Instant)>,
    loading: Option<Loading>,
    pub checking: Option<gpui::Task<()>>,
    pub candidate: Option<Candidate>,
}

pub(super) struct Photo {
    pub original: Arc<CheckedPng>,
    pub width: u32,
    pub height: u32,
    pub tiles: Vec<(u32, u32, Arc<RenderImage>)>,
}

impl Photo {
    fn build(
        mut pixels: image::RgbaImage,
        original: CheckedPng,
        keep: impl Fn() -> bool,
    ) -> Result<Self> {
        // Split at native resolution to stay below GPU texture limits on
        // long screenshots. Small images and thumbnails need no extra copy.
        const SIDE: u32 = 2048;
        let (width, height) = pixels.dimensions();
        let mut tiles = Vec::new();
        let tile = |data| Arc::new(RenderImage::new([Frame::new(data)]));
        anyhow::ensure!(keep(), "图片请求已取消");
        if width <= SIDE && height <= SIDE {
            tiles.push((0, 0, tile(pixels)));
        } else {
            for y in (0..height).step_by(SIDE as usize) {
                for x in (0..width).step_by(SIDE as usize) {
                    anyhow::ensure!(keep(), "图片请求已取消");
                    let part = image::imageops::crop(
                        &mut pixels,
                        x,
                        y,
                        SIDE.min(width - x),
                        SIDE.min(height - y),
                    )
                    .to_image();
                    tiles.push((x, y, tile(part)));
                }
            }
        }
        Ok(Self {
            original: Arc::new(original),
            width,
            height,
            tiles,
        })
    }
}

impl Pictures {
    pub fn get(&self, id: i64) -> Option<&Arc<RenderImage>> {
        self.thumbnails.get(&id)?.image.as_ref()
    }

    pub fn full(&self, id: i64) -> Option<&FullPhoto> {
        self.full.as_ref().filter(|v| v.0 == id).map(|v| &v.1)
    }

    pub fn release(&mut self, cx: &mut App) {
        if let Some(job) = &self.loading {
            job.cancel();
        }
        self.checking = None;
        if let Some(candidate) = self.candidate.take() {
            cx.drop_image(candidate.thumbnail, None);
        }
        for image in self.thumbnails.drain().filter_map(|(_, item)| item.image) {
            cx.drop_image(image, None);
        }
        if let Some((_, Ok(photo))) = self.full.take() {
            for (_, _, tile) in &photo.tiles {
                cx.drop_image(tile.clone(), None);
            }
        }
    }

    pub fn retain(&mut self, visible: &[i64], nearby: &[i64], window: &mut Window) {
        if let Some(job) = &self.loading
            && !job.full
            && !visible.contains(&job.id)
        {
            job.cancel();
        }
        self.thumbnails.retain(|id, thumb| {
            if visible.contains(id) || (thumb.image.is_some() && nearby.contains(id)) {
                return true;
            }
            if let Some(image) = thumb.image.take() {
                retire(window, image);
            }
            false
        });
    }

    fn forget_thumbnail(&mut self, id: i64, w: &mut Window) {
        if let Some(job) = &self.loading
            && !job.full
            && job.id == id
        {
            job.cancel();
        }
        if let Some(thumb) = self.thumbnails.remove(&id)
            && let Some(image) = thumb.image
        {
            retire(w, image);
        }
    }

    // Validate even when the card is only passing through the viewport.
    // A cached thumbnail must never mask a replaced image or a text record.
    pub fn check_card(
        &mut self,
        card: &zhifan::Clip,
        origin: &str,
        vertical: bool,
        w: &mut Window,
    ) -> Option<ThumbnailSpec> {
        let spec = card.image.then_some(ThumbnailSpec {
            stamp: card.image_stamp,
            edge: if vertical { ROW_EDGE } else { CARD_EDGE },
        });
        if self
            .thumbnails
            .get(&card.id)
            .is_some_and(|thumb| thumb.origin != origin || Some(thumb.spec) != spec)
        {
            self.forget_thumbnail(card.id, w);
        }
        spec
    }

    pub fn close_preview(&mut self, window: &mut Window) {
        if let Some(job) = &self.loading
            && job.full
        {
            job.cancel();
        }
        self.pending_copy = None;
        if let Some((_, Ok(photo))) = self.full.take() {
            for (_, _, tile) in &photo.tiles {
                retire(window, tile.clone());
            }
        }
    }

    pub fn request(
        &mut self,
        id: i64,
        origin: &str,
        thumbnail: Option<ThumbnailSpec>,
        path: &Path,
        w: &mut Window,
        cx: &Context<Panel>,
    ) {
        let full = thumbnail.is_none();
        let cached = if full {
            self.full(id).is_some()
        } else {
            self.thumbnails.contains_key(&id)
        };
        if let Some(job) = &self.loading {
            if full && (!job.full || job.id != id) {
                job.cancel();
            }
            // Keep the slot occupied until the worker acknowledges cancellation.
            return;
        }
        if cached {
            return;
        }
        let edge = thumbnail.map(|spec| {
            self.thumbnails.insert(
                id,
                Thumbnail {
                    origin: origin.to_owned(),
                    spec,
                    image: None,
                },
            );
            spec.edge
        });
        let cancelled = Arc::new(AtomicBool::new(false));
        self.loading = Some(Loading {
            id,
            full,
            cancelled: cancelled.clone(),
        });
        let path = path.to_owned();
        let origin = origin.to_owned();
        // Schedule decoding now so it can overlap the rest of this frame.
        // Only publishing the result needs to wait for the UI executor.
        let worker = cx.background_executor().spawn(async move {
            let keep = || !cancelled.load(Ordering::Relaxed);
            anyhow::ensure!(keep(), "图片请求已取消");
            let history = zhifan::History::reader(&path)?;
            let bytes = history.card_png(id, &origin)?;
            drop(history);
            let (original, pixels) = decode_while(bytes, edge, keep)?;
            Photo::build(pixels, original, keep)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let image = worker.await;
            let _ = weak.update_in(cx, |p, w, cx| {
                let Some(job) = p.images.loading.take() else {
                    return;
                };
                if job.cancelled.load(Ordering::Relaxed) {
                    if !full {
                        p.images.thumbnails.remove(&id);
                    }
                    cx.notify();
                    return;
                }
                if p.hidden {
                    return;
                }
                if full {
                    if p.preview.as_ref().is_some_and(|v| v.0 == id) {
                        p.images.full =
                            Some((id, image.map(Arc::new).map_err(|err| err.to_string())));
                        if let Some((action, pressed)) = p.images.pending_copy.take()
                            && w.is_window_active()
                            && p.focus.is_focused(w)
                            && p.active_clip() == Some(id)
                        {
                            if pressed.elapsed() < std::time::Duration::from_millis(500) {
                                p.trigger(action, w, cx);
                            } else {
                                p.message = "等待超时，请重新复制".into();
                            }
                        }
                    }
                } else if let Some(slot) = p.images.thumbnails.get_mut(&id) {
                    slot.image = image.ok().map(|photo| photo.tiles[0].2.clone());
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn decode(bytes: Vec<u8>, full: bool) -> Result<(CheckedPng, image::RgbaImage)> {
    decode_while(bytes, (!full).then_some(CARD_EDGE), || true)
}

fn decode_while(
    bytes: Vec<u8>,
    edge: Option<u32>,
    keep: impl Fn() -> bool,
) -> Result<(CheckedPng, image::RgbaImage)> {
    let (original, mut pixels) = CheckedPng::decode_sized_while(bytes, edge, &keep)?;
    convert_bgra(&mut pixels, keep)?;
    Ok((original, pixels))
}

fn convert_bgra(pixels: &mut image::RgbaImage, keep: impl Fn() -> bool) -> Result<()> {
    // Yield the decoder promptly even if the user leaves a full-size preview
    // after PNG validation, while its pixels are being prepared for GPUI.
    for block in pixels.as_chunks_mut::<4>().0.chunks_mut(65536) {
        anyhow::ensure!(keep(), "图片请求已取消");
        for pixel in block {
            pixel.swap(0, 2);
        }
    }
    Ok(())
}

pub(super) struct Repaired(pub i64);
impl gpui::EventEmitter<Repaired> for super::Model {}

pub(super) struct Candidate {
    pub plan: zhifan::archive::ImageRepair,
    pub thumbnail: Arc<RenderImage>,
    pub size: String,
}

impl Pictures {
    pub fn invalidate(&mut self, id: i64, w: &mut Window) {
        if matches!(self.pending_copy, Some((super::Command::Copy(clip) | super::Command::CopyOnly(clip), _)) if clip == id)
        {
            self.pending_copy = None;
        }
        if self.list_copy.as_ref().is_some_and(|(clip, _)| *clip == id) {
            self.list_copy = None;
        }
        if let Some(job) = &self.loading
            && job.id == id
        {
            job.cancel();
        }
        self.forget_thumbnail(id, w);
        if self.full(id).is_some() {
            self.close_preview(w);
        }
    }

    pub fn clear_repair(&mut self, w: &mut Window) {
        self.checking = None;
        if let Some(candidate) = self.candidate.take() {
            retire(w, candidate.thumbnail);
        }
    }
}

impl Panel {
    // The task owns the right to write. A new action, focus loss or hiding
    // the panel drops it, even if the worker is still validating a large PNG.
    pub(super) fn copy_list_image(
        &mut self,
        id: i64,
        origin: String,
        dismiss: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.model.read(cx).db_path.clone();
        let copy = cx.spawn_in(w, async move |weak, cx| {
            let result = cx
                .background_spawn(async move {
                    let db = zhifan::History::reader(&path)?;
                    super::Content::png(db.card_png(id, &origin)?)
                })
                .await;
            let _ = weak.update_in(cx, |p, w, cx| {
                p.images.list_copy = None;
                cx.notify();
                if p.hidden
                    || !w.is_window_active()
                    || !p.focus.is_focused(w)
                    || p.preview.is_some()
                    || p.location_missing
                    || p.row_index(id).is_none()
                {
                    return;
                }
                match result {
                    Ok(content) => {
                        if let Err(err) = p.finish_copy(content, dismiss, w, cx) {
                            p.message = err.to_string();
                        }
                    }
                    Err(err) => p.message = format!("未复制 · {err}"),
                }
            });
        });
        self.images.list_copy = Some((id, copy));
    }

    pub(super) fn choose_image_backup(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.images.checking.is_some() || self.archiving {
            return;
        }
        let input = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择原图所在的 JSON 备份".into()),
        });
        self.message = "请选择可信备份".into();
        cx.notify();
        let path = self.model.read(cx).db_path.clone();
        self.images.checking = Some(cx.spawn(async move |weak, cx| {
            let result: Result<Option<Candidate>> = async {
                let Some(backup) = input.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                weak.update(cx, |p, cx| {
                    p.message = "正在核对原图…".into();
                    cx.notify();
                })?;
                cx.background_spawn(async move {
                    let plan = zhifan::History::reader(&path)?.review_image_repair(id, &backup)?;
                    let bytes = plan.image();
                    let size = format!(
                        "{} × {}",
                        u32::from_be_bytes(bytes[16..20].try_into()?),
                        u32::from_be_bytes(bytes[20..24].try_into()?)
                    );
                    let (_, thumb) = decode(bytes.to_vec(), false)?;
                    let thumbnail = Arc::new(RenderImage::new([Frame::new(thumb)]));
                    Ok(Some(Candidate {
                        plan,
                        thumbnail,
                        size,
                    }))
                })
                .await
            }
            .await;
            let _ = weak.update(cx, |p, cx| {
                p.images.checking = None;
                if p.preview.as_ref().is_none_or(|v| v.0 != id) || p.hidden {
                    return;
                }
                match result {
                    Ok(Some(candidate)) => {
                        p.images.candidate = Some(candidate);
                        p.message.clear();
                    }
                    Ok(None) => p.message.clear(),
                    Err(err) => p.message = err.to_string(),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn resolve_repair(&mut self, confirm: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.images.checking = None;
        if let Some(candidate) = self.images.candidate.take() {
            retire(w, candidate.thumbnail);
            let id = candidate.plan.id();
            if confirm && self.preview.as_ref().is_some_and(|v| v.0 == id) {
                self.message = match self.model.read(cx).db.confirm_image_repair(candidate.plan) {
                    Ok(()) => {
                        self.model.update(cx, |_, cx| {
                            cx.emit(Repaired(id));
                            cx.notify();
                        });
                        "已恢复原图".into()
                    }
                    Err(e) => e.to_string(),
                };
                cx.notify();
                return;
            }
        }
        self.message = "已取消修复".into();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_precedes_neighbours_without_skipping_visible_cards() {
        let order = |n, selected| load_order(n, selected).collect::<Vec<_>>();
        assert_eq!(order(7, Some(3)), [3, 4, 2, 5, 1, 6, 0]);
        assert_eq!(order(4, Some(3)), [3, 2, 1, 0]);
        assert_eq!(order(3, Some(10)), [0, 1, 2]);
        assert_eq!(order(3, None), [0, 1, 2]);
        assert!(order(0, Some(0)).is_empty());
    }

    #[test]
    fn thumbnail_cache_tracks_only_two_neighbours_on_each_side() {
        let ids: Vec<_> = (0..100_000).collect();
        assert_eq!(nearby(&ids, 0..5), &ids[..7]);
        assert_eq!(nearby(&ids, 45..52), &ids[43..54]);
        assert_eq!(nearby(&ids, 99995..100000), &ids[99993..]);
        assert!(nearby(&ids, 5..5).is_empty());
        assert!(nearby(&[], 0..0).is_empty());
    }

    #[test]
    fn thumbnails_preserve_aspect_color_and_original() {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1024, 256, image::Rgba([240, 11, 35, 255]))
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let (original, thumb) = decode(buf.get_ref().clone(), false).unwrap();
        assert_eq!(original.bytes(), buf.get_ref());
        assert_eq!(thumb.as_raw().len(), 512 * 128 * 4);
        let (row_source, row) =
            decode_while(buf.get_ref().clone(), Some(ROW_EDGE), || true).unwrap();
        assert_eq!(row_source.bytes(), buf.get_ref());
        assert_eq!(row.dimensions(), (128, 32));
        assert_eq!(row.as_raw().len() * 16, thumb.as_raw().len());
        assert_eq!(&thumb.as_raw()[..4], &[35, 11, 240, 255]);
        assert_eq!(
            decode(buf.into_inner(), true).unwrap().1.as_raw().len(),
            1024 * 256 * 4
        );
        assert!(decode(vec![0; 64], false).is_err());
    }

    #[test]
    fn preview_rejects_bad_end_checksum() {
        let mut bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")).to_vec();
        *bytes.last_mut().unwrap() ^= 1;
        assert!(zhifan::CheckedPng::new(bytes.clone()).is_err());
        assert!(decode(bytes, true).is_err());
    }

    #[test]
    fn conversion_stops_before_processing_the_next_block() {
        let mut pixels = image::RgbaImage::from_pixel(512, 512, image::Rgba([1, 2, 3, 4]));
        let first = std::cell::Cell::new(true);
        assert!(convert_bgra(&mut pixels, || first.replace(false)).is_err());
        assert_eq!(pixels[(0, 0)].0, [3, 2, 1, 4]);
        assert_eq!(pixels[(511, 511)].0, [1, 2, 3, 4]);
    }

    #[test]
    fn tiled_pixels_match_across_edges() {
        let pixels = image::RgbaImage::from_fn(3, 4097, |x, y| {
            image::Rgba([x as u8, y as u8, (y >> 8) as u8, 255])
        });
        let mut buf = std::io::Cursor::new(Vec::new());
        pixels.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let original = CheckedPng::new(buf.get_ref().clone()).unwrap();
        let checks = std::cell::Cell::new(0);
        let cancelled = Photo::build(pixels.clone(), original, || {
            checks.set(checks.get() + 1);
            checks.get() <= 2
        });
        assert!(cancelled.is_err());
        assert_eq!(checks.get(), 3);
        let original = CheckedPng::new(buf.into_inner()).unwrap();
        let photo = Photo::build(pixels.clone(), original, || true).unwrap();
        assert_eq!(photo.tiles.len(), 3);
        let mut bytes = Vec::new();
        for (i, (x, y, tile)) in photo.tiles.iter().enumerate() {
            assert_eq!((*x, *y), (0, i as u32 * 2048));
            bytes.extend_from_slice(tile.as_bytes(0).unwrap());
        }
        assert_eq!(bytes, pixels.into_raw());
    }
}
