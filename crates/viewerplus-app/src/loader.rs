// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Background decoding thread.
//!
//! Requests the user is waiting for jump ahead of prefetches, and a new
//! request replaces older ones so that paging quickly does not queue up work.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

use viewerplus_core::preview::{Preview, quick_preview};
use viewerplus_core::{DecodeError, DisplayProfile, LoadedImage, load_image};

pub enum Outcome {
    /// Quick low-resolution version of a very large image; the full image
    /// follows in a later result.
    Preview(Preview),
    Full(Result<LoadedImage, DecodeError>),
}

pub struct LoadResult {
    pub path: PathBuf,
    pub outcome: Outcome,
}

#[derive(Default)]
struct Queue {
    now: Option<PathBuf>,
    later: VecDeque<PathBuf>,
}

pub struct Loader {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    /// Monitor profile that decoded images are converted to.
    display: Arc<Mutex<Option<DisplayProfile>>>,
}

impl Loader {
    pub fn spawn(on_done: impl Fn(LoadResult) + Send + 'static) -> Self {
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let worker_queue = queue.clone();
        let display: Arc<Mutex<Option<DisplayProfile>>> = Arc::default();
        let worker_display = display.clone();
        std::thread::Builder::new()
            .name("viewerplus-decoder".into())
            .spawn(move || {
                let (lock, ready) = &*worker_queue;
                loop {
                    let (path, urgent) = {
                        let mut q = lock.lock().expect("decoder queue poisoned");
                        loop {
                            if let Some(p) = q.now.take() {
                                break (p, true);
                            }
                            if let Some(p) = q.later.pop_front() {
                                break (p, false);
                            }
                            q = ready.wait(q).expect("decoder queue poisoned");
                        }
                    };
                    let profile = worker_display.lock().expect("display profile poisoned").clone();
                    // Someone is waiting for this one: show a quick preview first.
                    if urgent && let Some(preview) = quick_preview(&path, profile.as_ref()) {
                        on_done(LoadResult { path: path.clone(), outcome: Outcome::Preview(preview) });
                    }
                    let image = load_image(&path, profile.as_ref());
                    on_done(LoadResult { path, outcome: Outcome::Full(image) });
                }
            })
            .expect("start decoder thread");
        Loader { queue, display }
    }

    pub fn display_profile(&self) -> Option<DisplayProfile> {
        self.display.lock().expect("display profile poisoned").clone()
    }

    /// Sets the monitor profile used for images decoded from now on.
    pub fn set_display_profile(&self, profile: Option<DisplayProfile>) {
        *self.display.lock().expect("display profile poisoned") = profile;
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
