//! Reduce non-interlaced PNGs one output row at a time. The temporary band
//! and the final thumbnail are the only rasters needed for ordinary cards.
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, GrayAlphaImage, RgbaImage};
use png::{ColorType, Reader};
use std::io::Cursor;

fn raster(color: ColorType, w: u32, h: u32, data: Vec<u8>) -> Result<DynamicImage> {
    match color {
        ColorType::Rgba => RgbaImage::from_raw(w, h, data).map(DynamicImage::ImageRgba8),
        ColorType::GrayscaleAlpha => {
            GrayAlphaImage::from_raw(w, h, data).map(DynamicImage::ImageLumaA8)
        }
        _ => None,
    }
    .context("PNG 颜色格式无效")
}

fn dimensions(w: u32, h: u32, edge: u32) -> (u32, u32) {
    let longest = u64::from(w.max(h));
    let scale = |n: u32| ((u64::from(n) * u64::from(edge) + longest / 2) / longest).max(1) as u32;
    (scale(w), scale(h))
}

pub(super) fn decode(
    reader: &mut Reader<Cursor<&[u8]>>,
    edge: Option<u32>,
    keep: &impl Fn() -> bool,
) -> Result<RgbaImage> {
    let (width, height) = reader.info().size();
    let color = reader.output_color_type().0;
    let edge = edge.filter(|&n| n < width.max(height));
    ensure!(edge != Some(0), "缩略图尺寸无效");
    if reader.info().interlaced {
        // Adam7 needs pixels from multiple passes to assemble an output row.
        let mut data = vec![0; reader.output_buffer_size().context("图片尺寸超限")?];
        reader.next_frame(&mut data).context("PNG 像素数据损坏")?;
        ensure!(keep(), "图片请求已取消");
        let image = raster(color, width, height, data)?;
        return Ok(match edge {
            Some(n) => image.thumbnail(n, n).into_rgba8(),
            None => image.into_rgba8(),
        });
    }

    let stride = reader.output_line_size(width).context("图片尺寸超限")?;
    let mut read_band = |rows: u32, mut data: Vec<u8>| -> Result<DynamicImage> {
        data.resize(stride * rows as usize, 0);
        for row in data.chunks_exact_mut(stride) {
            ensure!(keep(), "图片请求已取消");
            reader
                .read_row(row)
                .context("PNG 像素数据损坏")?
                .context("PNG 缺少像素行")?;
        }
        raster(color, width, rows, data)
    };
    let pixels = if let Some(edge) = edge {
        let (w, h) = dimensions(width, height, edge);
        let mut result = RgbaImage::new(w, h);
        let mut data = Vec::with_capacity(stride * height.div_ceil(h) as usize);
        let mut start = 0;
        for (y, row) in result.chunks_exact_mut(w as usize * 4).enumerate() {
            // Integer boundaries consume each source row exactly once, even
            // when the height isn't divisible by the target height.
            let end = ((y as u64 + 1) * u64::from(height)).div_ceil(u64::from(h)) as u32;
            let band = read_band(end - start, data)?;
            row.copy_from_slice(band.thumbnail_exact(w, 1).into_rgba8().as_raw());
            data = band.into_bytes();
            start = end;
        }
        result
    } else {
        read_band(height, Vec::new())?.into_rgba8()
    };
    // Flush the last IDAT. The caller also checks IEND before publishing.
    ensure!(
        reader.next_row().context("PNG 像素数据损坏")?.is_none(),
        "PNG 像素行超限"
    );
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CheckedPng;

    fn encode(image: &DynamicImage) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        image.write_to(&mut file, image::ImageFormat::Png).unwrap();
        file.into_inner()
    }

    #[test]
    fn bands_match_full_raster_for_color_gray_alpha_and_thin_strips() -> Result<()> {
        for (w, h) in [(73, 41), (32, 128), (1, 513), (511, 1), (5, 4)] {
            let rgba = RgbaImage::from_fn(w, h, |x, y| {
                image::Rgba([x as u8, y as u8, (x + y) as u8, (x * 7 + y * 11) as u8])
            });
            let gray = GrayAlphaImage::from_fn(w, h, |x, y| {
                image::LumaA([(x + y) as u8, (y * 9 + x) as u8])
            });
            for source in [
                DynamicImage::ImageRgba8(rgba),
                DynamicImage::ImageLumaA8(gray),
            ] {
                let bytes = encode(&source);
                let (original, pixels) =
                    CheckedPng::decode_sized_while(bytes.clone(), Some(16), || true)?;
                assert_eq!(original.bytes(), bytes);
                let expected = if w.max(h) > 16 {
                    source.thumbnail(16, 16).into_rgba8()
                } else {
                    source.into_rgba8()
                };
                assert_eq!(pixels.dimensions(), expected.dimensions());
                assert!(pixels == expected, "{w} x {h}");
            }
        }
        Ok(())
    }

    #[test]
    fn streaming_never_publishes_cancelled_or_corrupt_images() {
        let mut bytes = encode(&DynamicImage::new_rgba8(97, 301));
        let seen = std::cell::Cell::new(0);
        assert!(
            CheckedPng::decode_sized_while(bytes.clone(), Some(32), || {
                seen.set(seen.get() + 1);
                seen.get() < 101
            })
            .is_err()
        );
        assert_eq!(seen.get(), 101);
        assert!(CheckedPng::decode_sized_while(bytes.clone(), Some(0), || true).is_err());
        *bytes.last_mut().unwrap() ^= 1;
        assert!(CheckedPng::decode_sized_while(bytes, Some(32), || true).is_err());
    }
}
