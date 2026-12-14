// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Background decoding threads.
//!
//! The image the user asked for always starts decoding right away, even
//! while an older request or a prefetch is still being decoded (a slow RAW
//! file on an external disk can take seconds, and decoders cannot be
//! interrupted). The newest request wins: an older request that has been
//! overtaken skips its full decode once its quick preview is done.
//! Prefetches only run while nothing the user is waiting for is in flight.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use viewerplus_core::preview::{Preview, quick_preview};
use viewerplus_core::{DecodeError, DisplayProfile, LoadedImage, load_image};

/// Decoder threads. Enough that a new request never waits behind an older
/// one or a prefetch in normal use, few enough to bound memory.
const WORKERS: usize = 3;

pub enum Outcome {
    /// Quick low-resolution version of a large image or RAW file; the full
    /// image follows in a later result.
    Preview(Preview),
    Full(Result<LoadedImage, DecodeError>),
}

pub struct LoadResult {
    pub path: PathBuf,
    pub outcome: Outcome,
}

type DecodeFn = dyn Fn(&Path, Option<&DisplayProfile>) -> Result<LoadedImage, DecodeError> + Send + Sync;
type PreviewFn = dyn Fn(&Path, Option<&DisplayProfile>) -> Option<Preview> + Send + Sync;

#[derive(Default)]
struct Queue {
    /// Newest request the user is waiting for, not yet started.
    now: Option<PathBuf>,
    /// Counts `load_now` calls, so a worker can tell its request was overtaken.
    generation: u64,
    later: VecDeque<PathBuf>,
    /// Requests being decoded right now (not to be prefetched again).
    urgent_running: Vec<PathBuf>,
    /// The prefetch being decoded right now; at most one at a time.
    prefetch_running: Option<PathBuf>,
}

/// Lets other disk readers (thumbnails) step aside while the user waits for
/// an image, so that a slow disk serves that file first.
#[derive(Clone, Default)]
pub struct ForegroundGate {
    inner: Arc<(Mutex<usize>, Condvar)>,
}

impl ForegroundGate {
    fn enter(&self) {
        *self.inner.0.lock().expect("gate poisoned") += 1;
    }

    fn leave(&self) {
        let (lock, idle) = &*self.inner;
        let mut n = lock.lock().expect("gate poisoned");
        *n = n.saturating_sub(1);
        if *n == 0 {
            idle.notify_all();
        }
    }

    /// Waits until no requested image is being decoded, or `max` has passed
    /// (so background work is delayed, never starved).
    pub fn wait_idle(&self, max: Duration) {
        let (lock, idle) = &*self.inner;
        let n = lock.lock().expect("gate poisoned");
        let _ = idle.wait_timeout_while(n, max, |n| *n > 0).expect("gate poisoned");
    }
}

pub struct Loader {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    /// Monitor profile that decoded images are converted to.
    display: Arc<Mutex<Option<DisplayProfile>>>,
    gate: ForegroundGate,
}

impl Loader {
    pub fn spawn(on_done: impl Fn(LoadResult) + Send + Sync + 'static) -> Self {
        Self::spawn_with(Arc::new(load_image), Arc::new(quick_preview), on_done)
    }

    fn spawn_with(
        decode: Arc<DecodeFn>,
        preview: Arc<PreviewFn>,
        on_done: impl Fn(LoadResult) + Send + Sync + 'static,
    ) -> Self {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let display: Arc<Mutex<Option<DisplayProfile>>> = Arc::default();
        let gate = ForegroundGate::default();
        let on_done = Arc::new(on_done);
        for n in 0..WORKERS {
            let queue = queue.clone();
            let display = display.clone();
            let gate = gate.clone();
            let decode = decode.clone();
            let preview = preview.clone();
            let on_done = on_done.clone();
            std::thread::Builder::new()
                .name(format!("viewerplus-decoder-{n}"))
                .spawn(move || worker(&queue, &display, &gate, &*decode, &*preview, &*on_done))
                .expect("start decoder thread");
        }
        Loader { queue, display, gate }
    }

    pub fn gate(&self) -> ForegroundGate {
        self.gate.clone()
    }

    pub fn display_profile(&self) -> Option<DisplayProfile> {
        self.display.lock().expect("display profile poisoned").clone()
    }

    /// Sets the monitor profile used for images decoded from now on.
    pub fn set_display_profile(&self, profile: Option<DisplayProfile>) {
        *self.display.lock().expect("display profile poisoned") = profile;
    }

    /// Decodes `path` next, dropping any queued prefetches and any older
    /// request that has not started yet.
    pub fn load_now(&self, path: PathBuf) {
        let (lock, ready) = &*self.queue;
        let mut q = lock.lock().expect("decoder queue poisoned");
        q.later.clear();
        q.generation += 1;
        // Already being prefetched: that result is on its way, so do not read
        // the same file twice.
        q.now = if q.prefetch_running.as_ref() == Some(&path) { None } else { Some(path) };
        ready.notify_all();
    }

    /// Decodes `path` when nothing more urgent is waiting.
    pub fn prefetch(&self, path: PathBuf) {
        let (lock, ready) = &*self.queue;
        let mut q = lock.lock().expect("decoder queue poisoned");
        if q.now.as_ref() != Some(&path)
            && !q.later.contains(&path)
            && !q.urgent_running.contains(&path)
            && q.prefetch_running.as_ref() != Some(&path)
        {
            q.later.push_back(path);
            ready.notify_all();
        }
    }
}

enum Job {
    Urgent(PathBuf, u64),
    Prefetch(PathBuf),
}

fn worker(
    queue: &(Mutex<Queue>, Condvar),
    display: &Mutex<Option<DisplayProfile>>,
    gate: &ForegroundGate,
    decode: &DecodeFn,
    preview: &PreviewFn,
    on_done: &(dyn Fn(LoadResult) + Send + Sync),
) {
    let (lock, ready) = queue;
    loop {
        let job = {
            let mut q = lock.lock().expect("decoder queue poisoned");
            loop {
                if let Some(p) = q.now.take() {
                    q.urgent_running.push(p.clone());
                    break Job::Urgent(p, q.generation);
                }
                // One prefetch at a time, and only when the user is not
                // waiting: on a slow disk it would compete for reads.
                if q.urgent_running.is_empty()
                    && q.prefetch_running.is_none()
                    && let Some(p) = q.later.pop_front()
                {
                    q.prefetch_running = Some(p.clone());
                    break Job::Prefetch(p);
                }
                q = ready.wait(q).expect("decoder queue poisoned");
            }
        };
        let profile = display.lock().expect("display profile poisoned").clone();
        match job {
            Job::Urgent(path, generation) => {
                gate.enter();
                // Someone is waiting for this one: show a quick preview first.
                let mut overtaken = false;
                if let Some(p) = preview(&path, profile.as_ref()) {
                    on_done(LoadResult { path: path.clone(), outcome: Outcome::Preview(p) });
                    overtaken = lock.lock().expect("decoder queue poisoned").generation != generation;
                }
                // The user has moved on while the preview was made: leave the
                // full decode to prefetching, if the file is still nearby.
                if !overtaken {
                    let image = decode(&path, profile.as_ref());
                    on_done(LoadResult { path: path.clone(), outcome: Outcome::Full(image) });
                }
                gate.leave();
                let mut q = lock.lock().expect("decoder queue poisoned");
                if let Some(i) = q.urgent_running.iter().position(|p| p == &path) {
                    q.urgent_running.swap_remove(i);
                }
                ready.notify_all();
            }
            Job::Prefetch(path) => {
                let image = decode(&path, profile.as_ref());
                on_done(LoadResult { path: path.clone(), outcome: Outcome::Full(image) });
                let mut q = lock.lock().expect("decoder queue poisoned");
                q.prefetch_running = None;
                ready.notify_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    /// Files named "slow…" take `SLOW` to decode; everything else is instant.
    const SLOW: Duration = Duration::from_millis(1500);

    fn fake_decode(path: &Path, _: Option<&DisplayProfile>) -> Result<LoadedImage, DecodeError> {
        if path.to_string_lossy().starts_with("slow") {
            std::thread::sleep(SLOW);
        }
        Err(DecodeError::UnknownFormat)
    }

    fn no_preview(_: &Path, _: Option<&DisplayProfile>) -> Option<Preview> {
        None
    }

    fn loader() -> (Loader, mpsc::Receiver<(PathBuf, Instant)>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let l = Loader::spawn_with(Arc::new(fake_decode), Arc::new(no_preview), move |r| {
            if matches!(r.outcome, Outcome::Full(_)) {
                let _ = tx.lock().unwrap().send((r.path, Instant::now()));
            }
        });
        (l, rx)
    }

    fn wait_for(rx: &mpsc::Receiver<(PathBuf, Instant)>, name: &str) -> Instant {
        loop {
            let (p, t) = rx.recv_timeout(Duration::from_secs(10)).expect("decoder result");
            if p == Path::new(name) {
                return t;
            }
        }
    }

    #[test]
    fn request_does_not_wait_for_running_prefetch() {
        let (l, rx) = loader();
        l.prefetch("slow-neighbour.dng".into());
        std::thread::sleep(Duration::from_millis(100));
        let asked = Instant::now();
        l.load_now("clicked.jpg".into());
        let done = wait_for(&rx, "clicked.jpg");
        assert!(done - asked < SLOW / 2, "waited {:?} behind a prefetch", done - asked);
    }

    #[test]
    fn newest_request_does_not_wait_for_older_one() {
        let (l, rx) = loader();
        l.load_now("slow-first.dng".into());
        std::thread::sleep(Duration::from_millis(100));
        let asked = Instant::now();
        l.load_now("second.jpg".into());
        let done = wait_for(&rx, "second.jpg");
        assert!(done - asked < SLOW / 2, "waited {:?} behind an older request", done - asked);
        // The older one still finishes (and lands in the cache).
        wait_for(&rx, "slow-first.dng");
    }

    #[test]
    fn prefetch_waits_while_user_is_waiting() {
        let (l, rx) = loader();
        l.load_now("slow-wanted.dng".into());
        std::thread::sleep(Duration::from_millis(100));
        l.prefetch("neighbour.jpg".into());
        let wanted = wait_for(&rx, "slow-wanted.dng");
        let neighbour = wait_for(&rx, "neighbour.jpg");
        assert!(neighbour >= wanted);
    }

    #[test]
    fn clicking_the_file_being_prefetched_does_not_read_it_twice() {
        let (l, rx) = loader();
        l.prefetch("slow-neighbour.dng".into());
        std::thread::sleep(Duration::from_millis(100));
        l.load_now("slow-neighbour.dng".into());
        wait_for(&rx, "slow-neighbour.dng");
        assert!(rx.recv_timeout(SLOW * 2).is_err(), "decoded twice");
    }

    #[test]
    fn gate_reports_foreground_work() {
        let (l, rx) = loader();
        let gate = l.gate();
        gate.wait_idle(Duration::from_secs(1));
        l.load_now("slow-wanted.dng".into());
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        gate.wait_idle(Duration::from_secs(10));
        assert!(t.elapsed() > Duration::from_millis(500));
        wait_for(&rx, "slow-wanted.dng");
        let t = Instant::now();
        gate.wait_idle(Duration::from_secs(10));
        assert!(t.elapsed() < Duration::from_millis(200));
    }
}
