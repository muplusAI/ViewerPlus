// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Mip pyramid: the full image plus halved copies down to a small size.
//!
//! Zoomed-out views read from a smaller level so that a 100 MP photo never has
//! to be scaled on the fly in one go (spike criterion 2).

use image::RgbaImage;

/// Levels stop being halved once both sides are at or below this size.
const SMALLEST_LEVEL: u32 = 256;

/// View-only rotation and flipping (requirement FR-EDIT-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    RotateLeft,
    RotateRight,
    FlipHorizontal,
    FlipVertical,
}

#[derive(Debug, Clone)]
pub struct Pyramid {
    levels: Vec<RgbaImage>,
}

impl Pyramid {
    pub fn build(full: RgbaImage) -> Self {
        let mut levels = vec![full];
        loop {
            let last = levels.last().expect("pyramid has at least one level");
            if last.width() <= SMALLEST_LEVEL && last.height() <= SMALLEST_LEVEL {
                break;
            }
            let next = halve(last);
            levels.push(next);
        }
        Pyramid { levels }
    }

    pub fn width(&self) -> u32 {
        self.levels[0].width()
    }

    pub fn height(&self) -> u32 {
        self.levels[0].height()
    }

    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    pub fn level(&self, index: usize) -> &RgbaImage {
        &self.levels[index.min(self.levels.len() - 1)]
    }

    /// Memory used by all levels, in bytes.
    pub fn memory_bytes(&self) -> u64 {
        self.levels.iter().map(|l| l.as_raw().len() as u64).sum()
    }

    /// Sizes of all levels, largest first.
    pub fn level_sizes(&self) -> Vec<(u32, u32)> {
        self.levels.iter().map(|l| l.dimensions()).collect()
    }

    /// Returns a new pyramid with the full image rotated or flipped.
    /// Used for view-only rotation; the file on disk is not changed.
    pub fn transformed(&self, op: Transform) -> Self {
        use image::imageops;
        let full = &self.levels[0];
        let out = match op {
            Transform::RotateLeft => imageops::rotate270(full),
            Transform::RotateRight => imageops::rotate90(full),
            Transform::FlipHorizontal => imageops::flip_horizontal(full),
            Transform::FlipVertical => imageops::flip_vertical(full),
        };
        Pyramid::build(out)
    }

    /// Copies a rectangle of a level into a tightly packed RGBA buffer.
    pub fn copy_rect(&self, level: usize, x: u32, y: u32, w: u32, h: u32) -> Vec<u8> {
        let img = self.level(level);
        let (iw, ih) = img.dimensions();
        let (x, y) = (x.min(iw), y.min(ih));
        let (w, h) = (w.min(iw - x), h.min(ih - y));
        let stride = iw as usize * 4;
        let raw = img.as_raw();
        let mut out = Vec::with_capacity(w as usize * h as usize * 4);
        for row in y..y + h {
            let start = row as usize * stride + x as usize * 4;
            out.extend_from_slice(&raw[start..start + w as usize * 4]);
        }
        out
    }
}

/// Halves an image with a 2x2 box filter. Odd edges are clamped.
/// Rows are split across threads; this is the slow part for 100 MP images.
fn halve(src: &RgbaImage) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let (dw, dh) = (sw.div_ceil(2).max(1), sh.div_ceil(2).max(1));
    let mut dst = vec![0u8; dw as usize * dh as usize * 4];
    let raw = src.as_raw();
    let s_stride = sw as usize * 4;
    let d_stride = dw as usize * 4;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(16);
    let rows_per_chunk = (dh as usize).div_ceil(threads).max(1);

    std::thread::scope(|scope| {
        for (chunk_index, chunk) in dst.chunks_mut(rows_per_chunk * d_stride).enumerate() {
            scope.spawn(move || {
                let first_row = chunk_index * rows_per_chunk;
                for (i, out_row) in chunk.chunks_mut(d_stride).enumerate() {
                    let dy = first_row + i;
                    let y0 = (dy * 2).min(sh as usize - 1);
                    let y1 = (dy * 2 + 1).min(sh as usize - 1);
                    let r0 = &raw[y0 * s_stride..(y0 + 1) * s_stride];
                    let r1 = &raw[y1 * s_stride..(y1 + 1) * s_stride];
                    for dx in 0..dw as usize {
                        let x0 = (dx * 2).min(sw as usize - 1) * 4;
                        let x1 = (dx * 2 + 1).min(sw as usize - 1) * 4;
                        for c in 0..4 {
                            let sum =
                                r0[x0 + c] as u32 + r0[x1 + c] as u32 + r1[x0 + c] as u32 + r1[x1 + c] as u32;
                            out_row[dx * 4 + c] = ((sum + 2) / 4) as u8;
                        }
                    }
                }
            });
        }
    });

    RgbaImage::from_raw(dw, dh, dst).expect("buffer size matches dimensions")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_halve_down_to_small_size() {
        let p = Pyramid::build(RgbaImage::new(1001, 300));
        assert_eq!(p.level_sizes(), vec![(1001, 300), (501, 150), (251, 75)]);
    }

    #[test]
    fn small_image_has_one_level() {
        let p = Pyramid::build(RgbaImage::new(16, 16));
        assert_eq!(p.level_count(), 1);
    }

    #[test]
    fn box_filter_averages() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
        img.put_pixel(1, 0, image::Rgba([255, 0, 0, 255]));
        img.put_pixel(0, 1, image::Rgba([0, 255, 0, 255]));
        img.put_pixel(1, 1, image::Rgba([255, 255, 0, 255]));
        let half = halve(&img);
        assert_eq!(half.get_pixel(0, 0).0, [128, 128, 0, 255]);
    }

    #[test]
    fn rotate_and_flip() {
        let mut img = RgbaImage::new(3, 2);
        img.put_pixel(0, 0, image::Rgba([9, 9, 9, 9]));
        let p = Pyramid::build(img);
        let right = p.transformed(Transform::RotateRight);
        assert_eq!(right.level_sizes()[0], (2, 3));
        assert_eq!(right.level(0).get_pixel(1, 0).0, [9, 9, 9, 9]);
        let left = p.transformed(Transform::RotateLeft);
        assert_eq!(left.level(0).get_pixel(0, 2).0, [9, 9, 9, 9]);
        let back = right.transformed(Transform::RotateLeft);
        assert_eq!(back.level(0), p.level(0));
        assert_eq!(p.transformed(Transform::FlipHorizontal).level(0).get_pixel(2, 0).0, [9, 9, 9, 9]);
        assert_eq!(p.transformed(Transform::FlipVertical).level(0).get_pixel(0, 1).0, [9, 9, 9, 9]);
    }

    #[test]
    fn copy_rect_is_clamped() {
        let mut img = RgbaImage::new(4, 4);
        img.put_pixel(3, 3, image::Rgba([1, 2, 3, 4]));
        let p = Pyramid::build(img);
        let out = p.copy_rect(0, 3, 3, 10, 10);
        assert_eq!(out, vec![1, 2, 3, 4]);
    }
}
