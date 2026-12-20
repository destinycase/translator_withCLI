//! 이미지 번역의 그림: 파일·클립보드에서 읽기, 고른 영역 잘라 PNG로 만들기

use anyhow::{anyhow, Context, Result};
use std::path::Path;

/// 받는 그림 파일 확장자
pub const EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "webp"];

pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// RGBA 그림
#[derive(Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn load(path: &Path) -> Result<Picture> {
        let img = image::ImageReader::open(path)
            .with_context(|| format!("그림을 열지 못했습니다: {}", path.display()))?
            .with_guessed_format()?
            .decode()
            .map_err(|e| anyhow!("그림을 읽지 못했습니다(지원 형식: png, jpg, bmp, gif, webp): {e}"))?;
        let rgba = img.to_rgba8();
        Ok(Picture { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() })
    }

    /// 클립보드의 그림 (없으면 None)
    pub fn from_clipboard() -> Option<Picture> {
        let mut cb = arboard::Clipboard::new().ok()?;
        let img = cb.get_image().ok()?;
        let p = Picture { width: img.width as u32, height: img.height as u32, rgba: img.bytes.into_owned() };
        (p.width > 0 && p.height > 0 && p.rgba.len() == p.width as usize * p.height as usize * 4).then_some(p)
    }

    /// 화면에 보일 그림: 긴 변이 `max_side`보다 크면 줄인다. (너비, 높이, RGBA)
    pub fn preview(&self, max_side: u32) -> (u32, u32, Vec<u8>) {
        if self.width.max(self.height) <= max_side {
            return (self.width, self.height, self.rgba.clone());
        }
        match image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone()) {
            Some(img) => {
                let small = image::DynamicImage::ImageRgba8(img).resize(max_side, max_side, image::imageops::FilterType::Triangle).to_rgba8();
                (small.width(), small.height(), small.into_raw())
            }
            None => (self.width, self.height, self.rgba.clone()),
        }
    }

    /// (x, y, w, h) 영역을 잘라 PNG로. 영역이 없으면 그림 전체. 긴 변이 `max_side`보다 크면 줄인다.
    pub fn crop_png(&self, rect: Option<(u32, u32, u32, u32)>, max_side: u32) -> Result<Vec<u8>> {
        let full = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone()).ok_or_else(|| anyhow!("그림 크기가 맞지 않습니다"))?;
        let (x, y, w, h) = rect.unwrap_or((0, 0, self.width, self.height));
        let x = x.min(self.width.saturating_sub(1));
        let y = y.min(self.height.saturating_sub(1));
        if self.width == 0 || self.height == 0 {
            return Err(anyhow!("빈 그림입니다"));
        }
        let w = w.clamp(1, self.width - x);
        let h = h.clamp(1, self.height - y);
        let mut img = image::DynamicImage::ImageRgba8(image::imageops::crop_imm(&full, x, y, w, h).to_image());
        if w.max(h) > max_side {
            img = img.resize(max_side, max_side, image::imageops::FilterType::Triangle);
        }
        let mut out = std::io::Cursor::new(vec![]);
        img.write_to(&mut out, image::ImageFormat::Png).context("PNG로 만들지 못했습니다")?;
        Ok(out.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_shrink() {
        let p = Picture { width: 4, height: 2, rgba: vec![255; 4 * 2 * 4] };
        let png = p.crop_png(Some((1, 0, 10, 10)), 100).unwrap();
        let back = image::load_from_memory(&png).unwrap();
        assert_eq!((back.width(), back.height()), (3, 2));
        let big = Picture { width: 400, height: 100, rgba: vec![0; 400 * 100 * 4] };
        let back = image::load_from_memory(&big.crop_png(None, 200).unwrap()).unwrap();
        assert_eq!((back.width(), back.height()), (200, 50));
        let (w, h, px) = big.preview(100);
        assert_eq!((w, h, px.len()), (100, 25, 100 * 25 * 4));
        let empty = Picture { width: 0, height: 0, rgba: vec![] };
        assert!(empty.crop_png(None, 100).is_err());
        assert!(is_image(Path::new("a.JPG")) && !is_image(Path::new("a.pdf")));
    }
}
