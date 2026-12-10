// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! View geometry: zoom, pan, and which part of which pyramid level to show.
//!
//! Units:
//! - *logical* pixels are the UI toolkit's device-independent pixels;
//! - `Viewport::scale` is physical pixels per logical pixel (DPI scale);
//! - `ViewState::zoom` is physical screen pixels per image pixel, so 1.0 is a
//!   true 100 % view on any monitor.

/// Smallest and largest zoom the viewer allows.
pub const MIN_ZOOM: f32 = 0.01;
pub const MAX_ZOOM: f32 = 64.0;

/// A level is uploaded whole when both sides fit in this many pixels; above
/// that only the visible part (plus a margin) is copied, which also keeps us
/// under GPU texture size limits.
pub const WHOLE_LEVEL_MAX: u32 = 4096;

/// Extra area copied around the visible part, as a fraction of the visible
/// size on each side, so that small pans do not need a new copy.
const MARGIN: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl PixelRect {
    pub fn contains(&self, other: &PixelRect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.w <= self.x + self.w
            && other.y + other.h <= self.y + self.h
    }
}

/// A rectangle in logical viewport coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewState {
    pub zoom: f32,
    /// Image pixel shown at the centre of the viewport.
    pub cx: f32,
    pub cy: f32,
}

impl ViewState {
    /// Whole image visible and centred. Small images stay at 100 %.
    pub fn fit(img: (u32, u32), vp: Viewport) -> Self {
        ViewState { zoom: fit_zoom(img, vp).min(1.0), cx: img.0 as f32 / 2.0, cy: img.1 as f32 / 2.0 }
    }

    /// 100 %: one image pixel per physical screen pixel, centre kept.
    pub fn actual_size(&self, img: (u32, u32), vp: Viewport) -> Self {
        let mut v = ViewState { zoom: 1.0, ..*self };
        v.clamp(img, vp);
        v
    }

    /// Multiplies the zoom by `factor`, keeping the image point under the
    /// logical position (`ax`, `ay`) in place.
    pub fn zoom_at(&mut self, factor: f32, ax: f32, ay: f32, img: (u32, u32), vp: Viewport) {
        let (ix, iy) = self.to_image(ax, ay, vp);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let k = vp.scale / self.zoom;
        self.cx = ix - (ax - vp.width / 2.0) * k;
        self.cy = iy - (ay - vp.height / 2.0) * k;
        self.clamp(img, vp);
    }

    /// Moves the image by a logical-pixel drag delta.
    pub fn pan_by(&mut self, dx: f32, dy: f32, img: (u32, u32), vp: Viewport) {
        let k = vp.scale / self.zoom;
        self.cx -= dx * k;
        self.cy -= dy * k;
        self.clamp(img, vp);
    }

    /// Keeps the image centred on an axis where it is smaller than the
    /// viewport, and stops panning past the edges otherwise.
    pub fn clamp(&mut self, img: (u32, u32), vp: Viewport) {
        let k = vp.scale / self.zoom;
        self.cx = clamp_axis(self.cx, img.0 as f32, vp.width * k);
        self.cy = clamp_axis(self.cy, img.1 as f32, vp.height * k);
    }

    /// Converts a logical viewport position to image pixel coordinates.
    pub fn to_image(&self, x: f32, y: f32, vp: Viewport) -> (f32, f32) {
        let k = vp.scale / self.zoom;
        (self.cx + (x - vp.width / 2.0) * k, self.cy + (y - vp.height / 2.0) * k)
    }

    /// Where the whole image lies, in logical viewport coordinates.
    pub fn image_rect(&self, img: (u32, u32), vp: Viewport) -> LogicalRect {
        let s = self.zoom / vp.scale;
        LogicalRect {
            x: vp.width / 2.0 - self.cx * s,
            y: vp.height / 2.0 - self.cy * s,
            w: img.0 as f32 * s,
            h: img.1 as f32 * s,
        }
    }
}

fn clamp_axis(c: f32, size: f32, visible: f32) -> f32 {
    if size <= visible { size / 2.0 } else { c.clamp(visible / 2.0, size - visible / 2.0) }
}

/// Zoom at which the whole image fits in the viewport.
pub fn fit_zoom(img: (u32, u32), vp: Viewport) -> f32 {
    let zx = vp.width * vp.scale / img.0.max(1) as f32;
    let zy = vp.height * vp.scale / img.1.max(1) as f32;
    zx.min(zy).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Pyramid level to read for a zoom: the smallest level that still has at
/// least one pixel per screen pixel.
pub fn choose_level(zoom: f32, level_count: usize) -> usize {
    if zoom >= 1.0 || level_count == 0 {
        return 0;
    }
    let level = (1.0 / zoom).log2().floor() as usize;
    level.min(level_count - 1)
}

/// What to upload and where to draw it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderPlan {
    pub level: usize,
    /// Rectangle of the level, in that level's pixels.
    pub crop: PixelRect,
    /// Where the crop is drawn, in logical viewport coordinates.
    pub dest: LogicalRect,
    /// True when `previous` already covers what is visible, so nothing needs
    /// to be copied or uploaded.
    pub reuse: bool,
}

/// Plans the next frame. `previous` is the level and crop currently uploaded.
pub fn plan(
    level_sizes: &[(u32, u32)],
    view: &ViewState,
    vp: Viewport,
    previous: Option<(usize, PixelRect)>,
) -> RenderPlan {
    let img = level_sizes[0];
    let level = choose_level(view.zoom, level_sizes.len());
    let lsize = level_sizes[level];
    let whole = PixelRect { x: 0, y: 0, w: lsize.0, h: lsize.1 };

    let crop = if lsize.0 <= WHOLE_LEVEL_MAX && lsize.1 <= WHOLE_LEVEL_MAX {
        whole
    } else {
        let visible = visible_rect(img, lsize, view, vp, 0.0);
        match previous {
            Some((l, c)) if l == level && c.contains(&visible) => c,
            _ => visible_rect(img, lsize, view, vp, MARGIN),
        }
    };
    let reuse = previous == Some((level, crop));
    RenderPlan { level, crop, dest: dest_rect(img, lsize, crop, view, vp), reuse }
}

/// Visible part of a level, grown by `margin` (fraction of visible size per side).
fn visible_rect(
    img: (u32, u32),
    lsize: (u32, u32),
    view: &ViewState,
    vp: Viewport,
    margin: f32,
) -> PixelRect {
    let (sx, sy) = (lsize.0 as f32 / img.0 as f32, lsize.1 as f32 / img.1 as f32);
    let (x0, y0) = view.to_image(0.0, 0.0, vp);
    let (x1, y1) = view.to_image(vp.width, vp.height, vp);
    let (mx, my) = ((x1 - x0) * margin, (y1 - y0) * margin);
    let left = ((x0 - mx) * sx).floor().clamp(0.0, lsize.0 as f32) as u32;
    let top = ((y0 - my) * sy).floor().clamp(0.0, lsize.1 as f32) as u32;
    let right = ((x1 + mx) * sx).ceil().clamp(0.0, lsize.0 as f32) as u32;
    let bottom = ((y1 + my) * sy).ceil().clamp(0.0, lsize.1 as f32) as u32;
    PixelRect { x: left, y: top, w: right.saturating_sub(left), h: bottom.saturating_sub(top) }
}

fn dest_rect(
    img: (u32, u32),
    lsize: (u32, u32),
    crop: PixelRect,
    view: &ViewState,
    vp: Viewport,
) -> LogicalRect {
    let full = view.image_rect(img, vp);
    let (kx, ky) = (full.w / lsize.0 as f32, full.h / lsize.1 as f32);
    LogicalRect {
        x: full.x + crop.x as f32 * kx,
        y: full.y + crop.y as f32 * ky,
        w: crop.w as f32 * kx,
        h: crop.h as f32 * ky,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VP: Viewport = Viewport { width: 1000.0, height: 500.0, scale: 1.0 };

    fn sizes(w: u32, h: u32) -> Vec<(u32, u32)> {
        let mut v = vec![(w, h)];
        while v.last().unwrap().0 > 256 || v.last().unwrap().1 > 256 {
            let (a, b) = *v.last().unwrap();
            v.push((a.div_ceil(2), b.div_ceil(2)));
        }
        v
    }

    #[test]
    fn fit_never_enlarges_small_images() {
        assert_eq!(ViewState::fit((100, 100), VP).zoom, 1.0);
        let v = ViewState::fit((4000, 1000), VP);
        assert!((v.zoom - 0.25).abs() < 1e-6);
    }

    #[test]
    fn hidpi_actual_size_is_physical() {
        let vp = Viewport { scale: 2.0, ..VP };
        let v = ViewState::fit((8000, 8000), vp).actual_size((8000, 8000), vp);
        // 1000 logical px = 2000 physical px = 2000 image px at 100 %.
        assert_eq!(v.image_rect((8000, 8000), vp).w, 4000.0);
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let img = (10_000, 10_000);
        let mut v = ViewState { zoom: 0.5, cx: 5000.0, cy: 5000.0 };
        let before = v.to_image(200.0, 100.0, VP);
        v.zoom_at(2.0, 200.0, 100.0, img, VP);
        let after = v.to_image(200.0, 100.0, VP);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
    }

    #[test]
    fn pan_stops_at_edges() {
        let img = (10_000, 10_000);
        let mut v = ViewState { zoom: 1.0, cx: 5000.0, cy: 5000.0 };
        v.pan_by(1e6, 1e6, img, VP);
        assert_eq!((v.cx, v.cy), (500.0, 250.0));
    }

    #[test]
    fn level_choice() {
        assert_eq!(choose_level(2.0, 5), 0);
        assert_eq!(choose_level(0.6, 5), 0);
        assert_eq!(choose_level(0.5, 5), 1);
        assert_eq!(choose_level(0.2, 5), 2);
        assert_eq!(choose_level(0.001, 5), 4);
    }

    #[test]
    fn small_level_is_uploaded_whole_and_reused() {
        let s = sizes(3000, 2000);
        let v = ViewState::fit((3000, 2000), VP);
        let p = plan(&s, &v, VP, None);
        assert!(!p.reuse);
        assert_eq!(p.crop, PixelRect { x: 0, y: 0, w: s[p.level].0, h: s[p.level].1 });
        let p2 = plan(&s, &v, VP, Some((p.level, p.crop)));
        assert!(p2.reuse);
    }

    #[test]
    fn big_level_is_cropped_with_margin_and_reused_on_small_pan() {
        let img = (10_000, 10_000);
        let s = sizes(img.0, img.1);
        let mut v = ViewState { zoom: 1.0, cx: 5000.0, cy: 5000.0 };
        let p = plan(&s, &v, VP, None);
        assert_eq!(p.level, 0);
        assert_eq!(p.crop, PixelRect { x: 4000, y: 4500, w: 2000, h: 1000 });
        v.pan_by(100.0, 50.0, img, VP);
        let p2 = plan(&s, &v, VP, Some((p.level, p.crop)));
        assert!(p2.reuse);
        assert_eq!(p2.dest.x, p.dest.x + 100.0);
        v.pan_by(1000.0, 0.0, img, VP);
        assert!(!plan(&s, &v, VP, Some((p.level, p.crop))).reuse);
    }
}
