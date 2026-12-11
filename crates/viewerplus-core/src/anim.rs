// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Playing animated GIF, APNG and WebP (FR-ANIM-01..03).
//!
//! Frames are decoded on a background thread a few frames ahead of what is
//! shown. When all frames fit in the memory budget they are kept, so looping
//! is free and stepping backwards works. Larger animations are streamed: the
//! file is read again from the start on every loop and only a handful of
//! frames are in memory at any time.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::Duration;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, Frames, ImageDecoder, ImageFormat};

use crate::color::{self, DisplayProfile};
use crate::pyramid::{Pyramid, Transform};

/// Frames decoded ahead of the one on screen.
const READ_AHEAD: usize = 3;
/// Browsers treat delays this short as "as fast as possible" and use 100 ms.
const MIN_DELAY: Duration = Duration::from_millis(11);
const DEFAULT_DELAY: Duration = Duration::from_millis(100);

/// Formats that can hold more than one frame.
pub fn might_animate(format: ImageFormat) -> bool {
    matches!(format, ImageFormat::Gif | ImageFormat::Png | ImageFormat::WebP)
}

/// Whether the file has more than one frame. Cheap for PNG and WebP; GIF
/// needs its first two frames decoded.
pub fn is_animated(path: &Path) -> bool {
    let Ok(format) = ImageFormat::from_path(path).or_else(|_| {
        image::ImageReader::open(path)
            .and_then(|r| r.with_guessed_format())
            .ok()
            .and_then(|r| r.format())
            .ok_or(image::ImageError::Unsupported(image::error::UnsupportedError::from(
                image::error::ImageFormatHint::Unknown,
            )))
    }) else {
        return false;
    };
    let Ok(file) = File::open(path) else { return false };
    let reader = BufReader::new(file);
    match format {
        ImageFormat::Png => PngDecoder::new(reader).and_then(|d| d.is_apng()).unwrap_or(false),
        ImageFormat::WebP => WebPDecoder::new(reader).is_ok_and(|d| d.has_animation()),
        ImageFormat::Gif => {
            GifDecoder::new(reader).map(|d| d.into_frames().take(2).count() == 2).unwrap_or(false)
        }
        _ => false,
    }
}

/// One decoded frame, ready to display.
pub struct AnimFrame {
    pub pyramid: Pyramid,
    /// How long to show it.
    pub delay: Duration,
    /// Position in the animation, from 0.
    pub index: usize,
}

enum Message {
    Frame(Arc<AnimFrame>),
    /// The last frame of a pass was sent. `count` is the number of frames.
    EndOfPass {
        count: usize,
    },
    Error(String),
}

/// Plays one animation. Dropping it stops the decoding thread.
pub struct Player {
    rx: Receiver<Message>,
    /// Frames kept so far (all of them once `complete`).
    frames: Vec<Arc<AnimFrame>>,
    kept_bytes: u64,
    budget: u64,
    /// Too large to keep: frames are shown once and dropped.
    streaming: bool,
    complete: bool,
    count: Option<usize>,
    /// Index into `frames` of the frame on screen (when not streaming).
    pos: usize,
    current: Option<Arc<AnimFrame>>,
    error: Option<String>,
}

impl Player {
    /// Starts decoding `path`. `transforms` (rotation, flips) are applied to
    /// every frame; `budget` caps the memory used for kept frames.
    pub fn start(
        path: &Path,
        display: Option<DisplayProfile>,
        transforms: Vec<Transform>,
        budget: u64,
    ) -> Self {
        let (tx, rx) = sync_channel(READ_AHEAD);
        let path = path.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("viewerplus-animation".into())
            .spawn(move || decode_loop(&path, display.as_ref(), &transforms, budget, &tx));
        let error = spawned.err().map(|e| e.to_string());
        Player {
            rx,
            frames: Vec::new(),
            kept_bytes: 0,
            budget,
            streaming: false,
            complete: false,
            count: None,
            pos: 0,
            current: None,
            error,
        }
    }

    /// Moves to the next frame, looping at the end. `None` while the next
    /// frame is still being decoded (try again shortly) or after an error.
    pub fn advance(&mut self) -> Option<Arc<AnimFrame>> {
        if self.complete && !self.frames.is_empty() {
            self.pos = (self.pos + 1) % self.frames.len();
            self.current = Some(self.frames[self.pos].clone());
            return self.current.clone();
        }
        loop {
            match self.rx.try_recv() {
                Ok(Message::Frame(frame)) => {
                    if !self.streaming {
                        self.kept_bytes += frame.pyramid.memory_bytes();
                        if self.kept_bytes > self.budget {
                            self.streaming = true;
                            self.frames.clear();
                        } else {
                            self.frames.push(frame.clone());
                            self.pos = self.frames.len() - 1;
                        }
                    }
                    self.current = Some(frame.clone());
                    return Some(frame);
                }
                Ok(Message::EndOfPass { count }) => {
                    self.count = Some(count);
                    if !self.streaming && self.frames.len() == count && count > 0 {
                        self.complete = true;
                        self.pos = (self.pos + 1) % count;
                        self.current = Some(self.frames[self.pos].clone());
                        return self.current.clone();
                    }
                }
                Ok(Message::Error(e)) => {
                    self.error = Some(e);
                    return None;
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    if self.error.is_none() && !self.complete {
                        self.error = Some("animation decoder stopped".into());
                    }
                    return None;
                }
            }
        }
    }

    /// Steps one frame back. Only possible when frames are kept.
    pub fn step_back(&mut self) -> Option<Arc<AnimFrame>> {
        if self.streaming || self.frames.is_empty() {
            return None;
        }
        if self.pos == 0 {
            if !self.complete {
                return None;
            }
            self.pos = self.frames.len() - 1;
        } else {
            self.pos -= 1;
        }
        self.current = Some(self.frames[self.pos].clone());
        self.current.clone()
    }

    pub fn current(&self) -> Option<&Arc<AnimFrame>> {
        self.current.as_ref()
    }

    /// Total number of frames, once known.
    pub fn frame_count(&self) -> Option<usize> {
        self.count
    }

    pub fn can_step_back(&self) -> bool {
        !self.streaming && !self.frames.is_empty() && (self.complete || self.pos > 0)
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

fn decode_loop(
    path: &Path,
    display: Option<&DisplayProfile>,
    transforms: &[Transform],
    budget: u64,
    tx: &SyncSender<Message>,
) {
    loop {
        let (frames, icc) = match open_frames(path) {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send(Message::Error(e));
                return;
            }
        };
        let mut count = 0;
        let mut bytes = 0u64;
        for frame in frames {
            let frame = match frame {
                Ok(f) => f,
                // A damaged frame ends the pass; what came before still plays.
                Err(e) if count > 0 => {
                    let _ = e;
                    break;
                }
                Err(e) => {
                    let _ = tx.send(Message::Error(e.to_string()));
                    return;
                }
            };
            let delay = frame_delay(&frame);
            let mut rgba = frame.into_buffer();
            color::convert(&mut rgba, icc.as_deref(), display);
            let mut pyramid = Pyramid::build(rgba);
            for &op in transforms {
                pyramid = pyramid.transformed(op);
            }
            bytes += pyramid.memory_bytes();
            let msg = Message::Frame(Arc::new(AnimFrame { pyramid, delay, index: count }));
            if tx.send(msg).is_err() {
                return; // The player was dropped.
            }
            count += 1;
        }
        if tx.send(Message::EndOfPass { count }).is_err() {
            return;
        }
        // Everything fits: the player keeps the frames and loops by itself.
        if bytes <= budget || count <= 1 {
            return;
        }
    }
}

fn frame_delay(frame: &image::Frame) -> Duration {
    let (num, den) = frame.delay().numer_denom_ms();
    let ms = if den == 0 { 0 } else { num as u64 / den as u64 };
    let delay = Duration::from_millis(ms);
    if delay < MIN_DELAY { DEFAULT_DELAY } else { delay }
}

type FrameIter = Frames<'static>;

fn open_frames(path: &Path) -> Result<(FrameIter, Option<Vec<u8>>), String> {
    let format = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .format()
        .ok_or("unknown format")?;
    let reader = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let err = |e: image::ImageError| e.to_string();
    Ok(match format {
        ImageFormat::Gif => {
            let d = GifDecoder::new(reader).map_err(err)?;
            (d.into_frames(), None)
        }
        ImageFormat::Png => {
            let mut d = PngDecoder::new(reader).map_err(err)?;
            let icc = d.icc_profile().ok().flatten();
            (d.apng().map_err(err)?.into_frames(), icc)
        }
        ImageFormat::WebP => {
            let mut d = WebPDecoder::new(reader).map_err(err)?;
            let icc = d.icc_profile().ok().flatten();
            (d.into_frames(), icc)
        }
        other => return Err(format!("{other:?} is not an animation format")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};
    use std::time::Instant;

    fn write_gif(path: &Path, frames: usize) {
        let file = File::create(path).unwrap();
        let mut enc = GifEncoder::new(file);
        enc.set_repeat(Repeat::Infinite).unwrap();
        for i in 0..frames {
            let img = RgbaImage::from_pixel(8, 6, Rgba([(i * 40) as u8, 0, 0, 255]));
            enc.encode_frame(Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(50, 1))).unwrap();
        }
    }

    fn wait_frame(p: &mut Player) -> Arc<AnimFrame> {
        let start = Instant::now();
        loop {
            if let Some(f) = p.advance() {
                return f;
            }
            assert!(p.error().is_none(), "{:?}", p.error());
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn plays_loops_and_steps_back() {
        let dir = std::env::temp_dir().join(format!("vp-anim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.gif");
        write_gif(&path, 3);
        assert!(is_animated(&path));
        let mut p = Player::start(&path, None, vec![], 1 << 30);
        let seen: Vec<usize> = (0..7).map(|_| wait_frame(&mut p).index).collect();
        assert_eq!(seen, [0, 1, 2, 0, 1, 2, 0]);
        assert_eq!(p.frame_count(), Some(3));
        assert_eq!(p.current().unwrap().delay, Duration::from_millis(50));
        assert_eq!(p.step_back().unwrap().index, 2);
        assert!(!p.is_streaming());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn streams_when_over_budget() {
        let dir = std::env::temp_dir().join(format!("vp-anim-s-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.gif");
        write_gif(&path, 3);
        let mut p = Player::start(&path, None, vec![Transform::RotateRight], 1);
        let seen: Vec<usize> = (0..5).map(|_| wait_frame(&mut p).index).collect();
        assert_eq!(seen, [0, 1, 2, 0, 1]);
        assert!(p.is_streaming());
        assert!(p.step_back().is_none());
        assert_eq!(p.current().unwrap().pyramid.width(), 6, "rotation applied");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn still_png_is_not_animated() {
        let dir = std::env::temp_dir().join(format!("vp-anim-p-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("c.png");
        RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255])).save(&path).unwrap();
        assert!(!is_animated(&path));
        std::fs::remove_dir_all(&dir).ok();
    }
}
