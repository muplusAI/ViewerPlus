// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Background thumbnail makers for the strip.
//!
//! The strip asks for the thumbnails it is about to show, nearest first; a
//! new request replaces the old list, so scrolling quickly through 10,000
//! files only makes the thumbnails that end up on screen.

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use viewerplus_core::image::RgbaImage;
use viewerplus_core::thumbnail::{ThumbCache, make_thumbnail};

use crate::loader::ForegroundGate;

/// Worker threads. Thumbnails share the CPU with the main decoder, so keep
/// this small.
const WORKERS: usize = 2;

pub struct ThumbResult {
    pub path: PathBuf,
    pub image: Option<RgbaImage>,
}

#[derive(Default)]
struct Queue {
    todo: Vec<PathBuf>,
    /// Being made right now (not to be queued again).
    busy: Vec<PathBuf>,
}

pub struct Thumbnailer {
    queue: Arc<(Mutex<Queue>, Condvar)>,
}

impl Thumbnailer {
    /// Thumbnails that have to be read from the image file wait while `gate`
    /// reports that the user is waiting for an image (slow disks).
    pub fn spawn(
        cache: Option<ThumbCache>,
        gate: ForegroundGate,
        on_done: impl Fn(ThumbResult) + Send + Sync + 'static,
    ) -> Self {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let cache = Arc::new(cache);
        let on_done = Arc::new(on_done);
        if let Some(c) = cache.as_ref() {
            let dir = c.dir().to_path_buf();
            let cache = cache.clone();
            // Keep the disk cache under its cap; not urgent.
            let _ = std::thread::Builder::new().name("viewerplus-thumb-prune".into()).spawn(move || {
                if let Some(c) = cache.as_ref() {
                    let removed = c.prune();
                    if removed > 0 {
                        eprintln!("thumbnail cache {}: removed {removed} old files", dir.display());
                    }
                }
            });
        }
        for n in 0..WORKERS {
            let queue = queue.clone();
            let cache = cache.clone();
            let on_done = on_done.clone();
            let gate = gate.clone();
            std::thread::Builder::new()
                .name(format!("viewerplus-thumb-{n}"))
                .spawn(move || {
                    let (lock, ready) = &*queue;
                    loop {
                        let path = {
                            let mut q = lock.lock().expect("thumbnail queue poisoned");
                            while q.todo.is_empty() {
                                q = ready.wait(q).expect("thumbnail queue poisoned");
                            }
                            let p = q.todo.remove(0);
                            q.busy.push(p.clone());
                            p
                        };
                        let image = cache.as_ref().as_ref().and_then(|c| c.get(&path)).or_else(|| {
                            gate.wait_idle(Duration::from_secs(5));
                            let made = make_thumbnail(&path).ok()?;
                            if let Some(c) = cache.as_ref() {
                                c.put(&path, &made);
                            }
                            Some(made)
                        });
                        lock.lock().expect("thumbnail queue poisoned").busy.retain(|p| p != &path);
                        on_done(ThumbResult { path, image });
                    }
                })
                .expect("start thumbnail thread");
        }
        Thumbnailer { queue }
    }

    /// Replaces the waiting list with `paths` (most wanted first).
    pub fn request(&self, paths: Vec<PathBuf>) {
        let (lock, ready) = &*self.queue;
        let mut q = lock.lock().expect("thumbnail queue poisoned");
        q.todo = paths.into_iter().filter(|p| !q.busy.contains(p)).collect();
        ready.notify_all();
    }
}
