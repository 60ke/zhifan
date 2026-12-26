// Keep decoded pixels for the visible range only. Each panel runs at most one
// decode at a time even if the user scrolls past hundreds of large images.
use super::{Panel, viewer::Viewer};
use anyhow::{Result, ensure};
use gpui::{App, AppContext, Context, RenderImage, Window};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};
use std::{collections::HashMap, io::Cursor, path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct Pictures {
    thumbnails: HashMap<i64, Option<Arc<RenderImage>>>,
    full: Option<(i64, Option<Arc<Photo>>)>,
    pub viewer: Viewer,
    busy: bool,
}

pub(super) struct Photo {
    pub width: u32,
    pub height: u32,
    pub tiles: Vec<(u32, u32, Arc<RenderImage>)>,
}

impl Photo {
    fn new(mut pixels: image::RgbaImage) -> Self {
        // Split at native resolution to stay below GPU texture limits on
        // long screenshots. Small images and thumbnails need no extra copy.
        const SIDE: u32 = 2048;
        let (width, height) = pixels.dimensions();
        let mut tiles = Vec::new();
        let tile = |data| Arc::new(RenderImage::new([Frame::new(data)]));
        if width <= SIDE && height <= SIDE {
            tiles.push((0, 0, tile(pixels)));
        } else {
            for y in (0..height).step_by(SIDE as usize) {
                for x in (0..width).step_by(SIDE as usize) {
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
        Self {
            width,
            height,
            tiles,
        }
    }
}

impl Pictures {
    pub fn get(&self, id: i64) -> Option<&Arc<RenderImage>> {
        self.thumbnails.get(&id)?.as_ref()
    }

    pub fn full(&self, id: i64) -> Option<&Option<Arc<Photo>>> {
        self.full.as_ref().filter(|v| v.0 == id).map(|v| &v.1)
    }

    pub fn release(&mut self, cx: &mut App) {
        for image in self.thumbnails.drain().filter_map(|(_, item)| item) {
            cx.drop_image(image, None);
        }
        if let Some((_, Some(photo))) = self.full.take() {
            for (_, _, tile) in &photo.tiles {
                cx.drop_image(tile.clone(), None);
            }
        }
    }

    pub fn retain(&mut self, visible: &[i64], window: &mut Window) {
        self.thumbnails.retain(|id, image| {
            if visible.contains(id) {
                return true;
            }
            if let Some(image) = image.take() {
                let _ = window.drop_image(image);
            }
            false
        });
    }

    pub fn close_preview(&mut self, window: &mut Window) {
        if let Some((_, Some(photo))) = self.full.take() {
            for (_, _, tile) in &photo.tiles {
                let _ = window.drop_image(tile.clone());
            }
        }
    }

    pub fn request(&mut self, id: i64, full: bool, path: &Path, cx: &Context<Panel>) {
        let cached = if full {
            self.full(id).is_some()
        } else {
            self.thumbnails.contains_key(&id)
        };
        if self.busy || cached {
            return;
        }
        self.busy = true;
        let path = path.to_owned();
        cx.spawn(async move |weak, cx| {
            let image = cx
                .background_spawn(async move {
                    let history = zhifan::History::reader(&path)?;
                    let bytes = history.png(id)?;
                    drop(history);
                    decode(&bytes, full).map(Photo::new)
                })
                .await;
            let _ = weak.update(cx, |p, cx| {
                p.images.busy = false;
                if p.hidden {
                    return;
                }
                if full {
                    if p.preview.as_ref().is_some_and(|v| v.0 == id) {
                        p.images.full = Some((id, image.ok().map(Arc::new)));
                    }
                } else if p.cards.contains_key(&id) {
                    p.images
                        .thumbnails
                        .insert(id, image.ok().map(|photo| photo.tiles[0].2.clone()));
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn decode(bytes: &[u8], full: bool) -> Result<image::RgbaImage> {
    ensure!(bytes.len() <= 8 * 1024 * 1024, "图片过大");
    let decoder =
        ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png).into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!(width.saturating_mul(height) <= 12_000_000, "图片尺寸超限");
    let original = DynamicImage::from_decoder(decoder)?;
    let mut pixels = if !full && width.max(height) > 512 {
        original.thumbnail(512, 512).into_rgba8()
    } else {
        original.into_rgba8()
    };
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumbnails_preserve_aspect_color_and_original() {
        let mut buf = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1024, 256, image::Rgba([240, 11, 35, 255]))
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let thumb = decode(buf.get_ref(), false).unwrap();
        assert_eq!(thumb.as_raw().len(), 512 * 128 * 4);
        assert_eq!(&thumb.as_raw()[..4], &[35, 11, 240, 255]);
        assert_eq!(
            decode(buf.get_ref(), true).unwrap().as_raw().len(),
            1024 * 256 * 4
        );
        assert!(decode(&[0; 64], false).is_err());
    }

    #[test]
    fn tiled_pixels_match_across_edges() {
        let pixels = image::RgbaImage::from_fn(3, 4097, |x, y| {
            image::Rgba([x as u8, y as u8, (y >> 8) as u8, 255])
        });
        let photo = Photo::new(pixels.clone());
        assert_eq!(photo.tiles.len(), 3);
        let mut bytes = Vec::new();
        for (i, (x, y, tile)) in photo.tiles.iter().enumerate() {
            assert_eq!((*x, *y), (0, i as u32 * 2048));
            bytes.extend_from_slice(tile.as_bytes(0).unwrap());
        }
        assert_eq!(bytes, pixels.into_raw());
    }
}
