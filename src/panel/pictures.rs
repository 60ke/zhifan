// Keep decoded pixels for the visible range only. Each panel runs at most one
// decode at a time even if the user scrolls past hundreds of large images.
use super::Panel;
use anyhow::{Result, ensure};
use gpui::{App, AppContext, Context, RenderImage, Window};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};
use std::{collections::HashMap, io::Cursor, path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct Pictures {
    thumbnails: HashMap<i64, Option<Arc<RenderImage>>>,
    full: Option<(i64, Option<Arc<RenderImage>>)>,
    busy: bool,
}

impl Pictures {
    pub fn get(&self, id: i64) -> Option<&Arc<RenderImage>> {
        self.thumbnails.get(&id)?.as_ref()
    }

    pub fn full(&self, id: i64) -> Option<&Option<Arc<RenderImage>>> {
        self.full.as_ref().filter(|v| v.0 == id).map(|v| &v.1)
    }

    pub fn release(&mut self, cx: &mut App) {
        for image in self.thumbnails.drain().filter_map(|(_, item)| item) {
            cx.drop_image(image, None);
        }
        if let Some((_, Some(image))) = self.full.take() {
            cx.drop_image(image, None);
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
        if let Some((_, Some(image))) = self.full.take() {
            let _ = window.drop_image(image);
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
                    decode(&bytes, full).map(Arc::new)
                })
                .await;
            let _ = weak.update(cx, |p, cx| {
                p.images.busy = false;
                if p.hidden {
                    return;
                }
                if full {
                    if p.preview.as_ref().is_some_and(|v| v.0 == id) {
                        p.images.full = Some((id, image.ok()));
                    }
                } else if p.cards.contains_key(&id) {
                    p.images.thumbnails.insert(id, image.ok());
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn decode(bytes: &[u8], full: bool) -> Result<RenderImage> {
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
    Ok(RenderImage::new([Frame::new(pixels)]))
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
        assert_eq!(thumb.as_bytes(0).unwrap().len(), 512 * 128 * 4);
        assert_eq!(&thumb.as_bytes(0).unwrap()[..4], &[35, 11, 240, 255]);
        assert_eq!(
            decode(buf.get_ref(), true)
                .unwrap()
                .as_bytes(0)
                .unwrap()
                .len(),
            1024 * 256 * 4
        );
        assert!(decode(&[0; 64], false).is_err());
    }
}
