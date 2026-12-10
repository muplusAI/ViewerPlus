// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Background decoding thread.
//!
//! Requests the user is waiting for jump ahead of prefetches, and a new
//! request replaces older ones so that paging quickly does not queue up work.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

use viewerplus_core::{DecodeError, LoadedImage, load_image};

pub struct LoadResult {
    pub path: PathBuf,
    pub image: Result<LoadedImage, DecodeError>,
}

#[derive(Default)]
struct Queue {
    now: Option<PathBuf>,
    later: VecDeque<PathBuf>,
}

pub struct Loader {
    queue: Arc<(Mutex<Queue>, Condvar)>,
}

impl Loader {
    pub fn spawn(on_done: impl Fn(LoadResult) + Send + 'static) -> Self {
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let worker_queue = queue.clone();
        std::thread::Builder::new()
            .name("viewerplus-decoder".into())
            .spawn(move || {
                let (lock, ready) = &*worker_queue;
                loop {
                    let path = {
                        let mut q = lock.lock().expect("decoder queue poisoned");
                        loop {
                            if let Some(p) = q.now.take().or_else(|| q.later.pop_front()) {
                                break p;
                            }
                            q = ready.wait(q).expect("decoder queue poisoned");
                        }
                    };
                    let image = load_image(&path);
                    on_done(LoadResult { path, image });
                }
            })
            .expect("start decoder thread");
        Loader { queue }
    }

    /// Decodes `path` next, dropping any queued prefetches.
    pub fn load_now(&self, path: PathBuf) {
        let (lock, ready) = &*self.queue;
        let mut q = lock.lock().expect("decoder queue poisoned");
        q.later.clear();
        q.now = Some(path);
        ready.notify_one();
    }

    /// Decodes `path` when nothing more urgent is waiting.
    pub fn prefetch(&self, path: PathBuf) {
        let (lock, ready) = &*self.queue;
        let mut q = lock.lock().expect("decoder queue poisoned");
        if q.now.as_ref() != Some(&path) && !q.later.contains(&path) {
            q.later.push_back(path);
            ready.notify_one();
        }
    }
}
