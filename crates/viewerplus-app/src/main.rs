// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! 뷰어+ / Viewer+ — spike build.
//!
//! Usage: `viewerplus [IMAGE] [--startup-bench]`
//!
//! - `--startup-bench` prints the time from process start to the first frame
//!   that shows the image, then exits (spike criterion 1).
//! - `VIEWERPLUS_FPS=1` prints frame statistics once per second while the
//!   window is redrawing (spike criterion 2).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod display;
mod loader;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use slint::{ComponentHandle, Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use viewerplus_core::view::{self, PixelRect, Viewport};
use viewerplus_core::{LoadedImage, Transform, ViewState, folder};

use loader::{LoadResult, Loader};

slint::include_modules!();

/// How many decoded images to keep around (current one plus neighbours).
const CACHE_SIZE: usize = 3;

#[derive(Default)]
struct State {
    current: Option<Arc<LoadedImage>>,
    view: Option<ViewState>,
    /// Pyramid level and rectangle currently uploaded to the UI.
    uploaded: Option<(usize, PixelRect)>,
    /// Keep fitting the image to the window until the user zooms or pans.
    fit_mode: bool,
    files: Vec<PathBuf>,
    index: usize,
    /// The file the user asked to see; it is shown as soon as it is decoded.
    wanted: Option<PathBuf>,
    cache: Vec<Arc<LoadedImage>>,
    /// When the user asked for `wanted`, for the "next image" timing.
    requested_at: Option<Instant>,
    /// Monitor the profile was last read for (see `check_display`).
    monitor_key: Option<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static LOADER: RefCell<Option<Loader>> = const { RefCell::new(None) };
}

struct Options {
    file: Option<PathBuf>,
    startup_bench: bool,
}

fn parse_args() -> Options {
    let mut options = Options { file: None, startup_bench: false };
    for arg in std::env::args_os().skip(1) {
        if arg == "--startup-bench" {
            options.startup_bench = true;
        } else if options.file.is_none() {
            options.file = Some(PathBuf::from(arg));
        }
    }
    options
}

fn main() -> Result<(), slint::PlatformError> {
    let started = Instant::now();
    let options = parse_args();

    let ui = AppWindow::new()?;
    ui.set_mac_style(cfg!(target_os = "macos"));
    ui.set_checker(checkerboard());

    let weak = ui.as_weak();
    LOADER.with(|l| {
        *l.borrow_mut() = Some(Loader::spawn(move |result| {
            let weak = weak.clone();
            // Hand the decoded image back to the UI thread.
            let _ = weak.upgrade_in_event_loop(move |ui| on_loaded(&ui, result));
        }))
    });

    connect_callbacks(&ui);
    install_window_hooks(&ui);
    install_frame_hooks(&ui, started, options.startup_bench);

    if options.file.is_none() && options.startup_bench {
        eprintln!("--startup-bench needs an image path");
        std::process::exit(2);
    }
    // Open the first image once the event loop runs, so that the monitor
    // profile is known before it is decoded.
    let w = ui.as_weak();
    let file = options.file;
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(ui) = w.upgrade() else { return };
        check_display(&ui);
        if let Some(file) = &file {
            open_path(&ui, file);
        }
    });

    ui.run()
}

fn connect_callbacks(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.on_open_file(move || {
        let Some(ui) = w.upgrade() else { return };
        let picked = rfd::FileDialog::new()
            .set_title("이미지 열기 / Open image")
            .add_filter("이미지 / Images", &all_extensions())
            .add_filter("카메라 RAW / Camera RAW", viewerplus_core::raw::RAW_EXTENSIONS)
            .add_filter("모든 파일 / All files", &["*"])
            .pick_file();
        if let Some(path) = picked {
            open_path(&ui, &path);
        }
    });

    let w = ui.as_weak();
    ui.on_zoom_fit(move || {
        let Some(ui) = w.upgrade() else { return };
        STATE.with_borrow_mut(|s| s.fit_mode = true);
        refresh(&ui);
    });

    let w = ui.as_weak();
    ui.on_zoom_actual(move || {
        let Some(ui) = w.upgrade() else { return };
        change_view(&ui, |v, img, vp| *v = v.actual_size(img, vp));
    });

    let w = ui.as_weak();
    ui.on_zoom_by(move |factor, x, y| {
        let Some(ui) = w.upgrade() else { return };
        change_view(&ui, |v, img, vp| v.zoom_at(factor, x, y, img, vp));
    });

    let w = ui.as_weak();
    ui.on_pan_by(move |dx, dy| {
        let Some(ui) = w.upgrade() else { return };
        change_view(&ui, |v, img, vp| v.pan_by(dx, dy, img, vp));
    });

    let w = ui.as_weak();
    ui.on_canvas_resized(move || {
        if let Some(ui) = w.upgrade() {
            refresh(&ui);
        }
    });

    let w = ui.as_weak();
    ui.on_next_image(move || {
        if let Some(ui) = w.upgrade() {
            step(&ui, 1);
        }
    });

    let w = ui.as_weak();
    ui.on_previous_image(move || {
        if let Some(ui) = w.upgrade() {
            step(&ui, -1);
        }
    });

    let w = ui.as_weak();
    ui.on_toggle_fullscreen(move || {
        if let Some(ui) = w.upgrade() {
            let window = ui.window();
            window.set_fullscreen(!window.is_fullscreen());
        }
    });

    let w = ui.as_weak();
    ui.on_minimize_window(move || {
        if let Some(ui) = w.upgrade() {
            ui.window().set_minimized(true);
        }
    });

    let w = ui.as_weak();
    ui.on_toggle_maximize(move || {
        if let Some(ui) = w.upgrade() {
            let maximized = !ui.window().is_maximized();
            ui.window().set_maximized(maximized);
            ui.set_is_maximized(maximized);
        }
    });

    ui.on_close_window(|| {
        let _ = slint::quit_event_loop();
    });

    let w = ui.as_weak();
    ui.on_transform_image(move |op| {
        let Some(ui) = w.upgrade() else { return };
        let op = match op {
            0 => Transform::RotateLeft,
            1 => Transform::RotateRight,
            2 => Transform::FlipHorizontal,
            _ => Transform::FlipVertical,
        };
        transform_current(&ui, op);
    });

    let w = ui.as_weak();
    ui.on_rename_requested(move || {
        let Some(ui) = w.upgrade() else { return };
        let Some(path) = STATE.with_borrow(|s| s.current.as_ref().map(|c| c.path.clone())) else { return };
        ui.set_rename_text(display_name(&path).into());
        ui.set_rename_error("".into());
        ui.set_rename_open(true);
    });

    let w = ui.as_weak();
    ui.on_rename_confirmed(move |name| {
        let Some(ui) = w.upgrade() else { return };
        match rename_current(name.as_str()) {
            Ok(()) => {
                ui.set_rename_open(false);
                let name = STATE.with_borrow(|s| s.current.as_ref().map(|c| display_name(&c.path)));
                ui.set_file_name(name.unwrap_or_default().into());
                update_info(&ui, None);
                ui.invoke_focus_viewer();
            }
            Err(message) => ui.set_rename_error(message.into()),
        }
    });

    let w = ui.as_weak();
    ui.on_start_resize(move |direction| {
        use winit::window::ResizeDirection as D;
        let Some(ui) = w.upgrade() else { return };
        let direction = match direction {
            0 => D::North,
            1 => D::South,
            2 => D::West,
            3 => D::East,
            4 => D::NorthWest,
            5 => D::NorthEast,
            6 => D::SouthWest,
            _ => D::SouthEast,
        };
        ui.window().with_winit_window(|window| {
            let _ = window.drag_resize_window(direction);
        });
    });
}

/// File drops and maximise state changes made by the OS (e.g. Win+Up, double
/// click on a tiling window manager) come from winit directly.
fn install_window_hooks(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.window().on_winit_window_event(move |window, event| {
        let Some(ui) = w.upgrade() else { return EventResult::Propagate };
        match event {
            winit::event::WindowEvent::DroppedFile(path) => open_path(&ui, path),
            winit::event::WindowEvent::Resized(_) => {
                let maximized = window.is_maximized();
                if ui.get_is_maximized() != maximized {
                    ui.set_is_maximized(maximized);
                }
                check_display(&ui);
            }
            winit::event::WindowEvent::Moved(_)
            | winit::event::WindowEvent::ScaleFactorChanged { .. }
            | winit::event::WindowEvent::Focused(true) => check_display(&ui),
            _ => {}
        }
        EventResult::Propagate
    });
}

fn install_frame_hooks(ui: &AppWindow, started: Instant, startup_bench: bool) {
    let w = ui.as_weak();
    let log_fps = std::env::var_os("VIEWERPLUS_FPS").is_some();
    let mut frames = 0u32;
    let mut window_start = Instant::now();
    let mut last_frame = Instant::now();
    let mut worst = Duration::ZERO;
    let mut reported_startup = false;

    let result = ui.window().set_rendering_notifier(move |rendering_state, _| {
        if !matches!(rendering_state, slint::RenderingState::AfterRendering) {
            return;
        }
        let now = Instant::now();
        if startup_bench && !reported_startup {
            let Some(ui) = w.upgrade() else { return };
            if ui.get_has_image() || ui.get_error_text() != "" {
                reported_startup = true;
                let details = STATE.with_borrow(|s| {
                    s.current.as_ref().map(|img| {
                        format!(
                            "{}x{} {}, decode {} ms, pyramid {} ms",
                            img.width(),
                            img.height(),
                            img.format,
                            img.decode_time.as_millis(),
                            img.pyramid_time.as_millis()
                        )
                    })
                });
                println!(
                    "startup-to-first-image: {} ms ({})",
                    started.elapsed().as_millis(),
                    details.unwrap_or_else(|| ui.get_error_text().to_string())
                );
                let _ = slint::quit_event_loop();
            }
        }
        if log_fps {
            frames += 1;
            worst = worst.max(now - last_frame);
            if now - window_start >= Duration::from_secs(1) {
                let secs = (now - window_start).as_secs_f64();
                eprintln!(
                    "fps: {:.1}, worst frame gap: {:.1} ms",
                    frames as f64 / secs,
                    worst.as_secs_f64() * 1000.0
                );
                frames = 0;
                worst = Duration::ZERO;
                window_start = now;
            }
            last_frame = now;
        }
    });
    if let Err(e) = result {
        eprintln!("rendering notifier unavailable: {e:?}");
    }
}

/// Re-reads the monitor profile when the window is on a different monitor
/// than before, and re-decodes the current image if the profile changed.
fn check_display(ui: &AppWindow) {
    let monitor = ui.window().with_winit_window(|w| w.current_monitor()).flatten();
    let key = monitor.as_ref().map_or_else(|| "unknown".to_string(), display::monitor_key);
    let changed = STATE.with_borrow_mut(|s| {
        if s.monitor_key.as_deref() == Some(key.as_str()) {
            return false;
        }
        let first = s.monitor_key.is_none();
        s.monitor_key = Some(key);
        !first || s.current.is_some()
    });
    let profile = display::profile_for(monitor.as_ref());
    let previous = LOADER.with_borrow(|l| {
        l.as_ref().map(|l| {
            let old = l.display_profile();
            l.set_display_profile(profile.clone());
            old
        })
    });
    if changed && previous.flatten() != profile {
        // Colours depend on the monitor: drop decoded images and reload.
        let current = STATE.with_borrow_mut(|s| {
            s.cache.clear();
            s.current.as_ref().map(|c| c.path.clone())
        });
        if let Some(path) = current {
            request(ui, path);
        }
    }
}

/// Opens a file the user picked or dropped, and lists its folder for paging.
fn open_path(ui: &AppWindow, path: &Path) {
    let (files, index) = folder::sibling_images(path);
    STATE.with_borrow_mut(|s| {
        s.files = files;
        s.index = index;
    });
    request(ui, path.to_path_buf());
}

/// Moves to the next (`1`) or previous (`-1`) image in the folder.
fn step(ui: &AppWindow, delta: isize) {
    let target = STATE.with_borrow_mut(|s| {
        if s.files.len() < 2 {
            return None;
        }
        let len = s.files.len() as isize;
        s.index = (s.index as isize + delta).rem_euclid(len) as usize;
        Some(s.files[s.index].clone())
    });
    if let Some(path) = target {
        request(ui, path);
    }
}

/// Shows `path` now if it is cached, otherwise asks the loader for it.
fn request(ui: &AppWindow, path: PathBuf) {
    let cached = STATE.with_borrow_mut(|s| {
        s.wanted = Some(path.clone());
        s.requested_at = Some(Instant::now());
        s.cache.iter().find(|img| img.path == path).cloned()
    });
    match cached {
        Some(img) => show(ui, img),
        None => {
            ui.set_loading(!ui.get_has_image());
            LOADER.with_borrow(|l| l.as_ref().map(|l| l.load_now(path)));
        }
    }
}

fn on_loaded(ui: &AppWindow, result: LoadResult) {
    let wanted = STATE.with_borrow(|s| s.wanted.clone());
    match result.image {
        Ok(img) => {
            let img = Arc::new(img);
            STATE.with_borrow_mut(|s| {
                s.cache.retain(|c| c.path != img.path);
                s.cache.push(img.clone());
            });
            if wanted.as_deref() == Some(result.path.as_path()) {
                show(ui, img);
            }
        }
        Err(error) => {
            if wanted.as_deref() == Some(result.path.as_path()) {
                ui.set_loading(false);
                ui.set_has_image(false);
                ui.set_file_name(display_name(&result.path).into());
                ui.set_error_text(error.to_string().into());
                STATE.with_borrow_mut(|s| s.current = None);
            }
        }
    }
}

fn show(ui: &AppWindow, img: Arc<LoadedImage>) {
    let switch_time = STATE.with_borrow_mut(|s| {
        s.current = Some(img.clone());
        s.view = None;
        s.uploaded = None;
        s.fit_mode = true;
        s.requested_at.take().map(|t| t.elapsed())
    });
    ui.set_loading(false);
    ui.set_error_text("".into());
    ui.set_file_name(display_name(&img.path).into());
    ui.set_has_image(true);
    refresh(ui);
    update_info(ui, switch_time);
    prefetch_neighbours();
}

/// Applies a zoom or pan to the current view and redraws.
fn change_view(ui: &AppWindow, f: impl FnOnce(&mut ViewState, (u32, u32), Viewport)) {
    let vp = viewport(ui);
    STATE.with_borrow_mut(|s| {
        let Some(img) = &s.current else { return };
        let size = (img.width(), img.height());
        let mut v = s.view.unwrap_or_else(|| ViewState::fit(size, vp));
        f(&mut v, size, vp);
        s.view = Some(v);
        s.fit_mode = false;
    });
    refresh(ui);
}

fn viewport(ui: &AppWindow) -> Viewport {
    Viewport {
        width: ui.get_canvas_width(),
        height: ui.get_canvas_height(),
        scale: ui.window().scale_factor(),
    }
}

/// Recomputes what to draw and uploads a new crop only when needed.
fn refresh(ui: &AppWindow) {
    let vp = viewport(ui);
    if vp.width <= 0.0 || vp.height <= 0.0 {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let Some(img) = s.current.clone() else { return };
        let size = (img.width(), img.height());
        let mut v = match (s.fit_mode, s.view) {
            (false, Some(v)) => v,
            _ => ViewState::fit(size, vp),
        };
        v.clamp(size, vp);
        s.view = Some(v);

        let plan = view::plan(&img.pyramid.level_sizes(), &v, vp, s.uploaded);
        if !plan.reuse {
            let c = plan.crop;
            let bytes = img.pyramid.copy_rect(plan.level, c.x, c.y, c.w, c.h);
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&bytes, c.w, c.h);
            ui.set_picture(Image::from_rgba8(buffer));
            s.uploaded = Some((plan.level, c));
        }
        ui.set_pic_x(plan.dest.x);
        ui.set_pic_y(plan.dest.y);
        ui.set_pic_width(plan.dest.w);
        ui.set_pic_height(plan.dest.h);
        let full = v.image_rect(size, vp);
        ui.set_img_x(full.x);
        ui.set_img_y(full.y);
        ui.set_img_width(full.w);
        ui.set_img_height(full.h);
        ui.set_use_pixelated(v.zoom >= 2.0);
        ui.set_zoom_text(format_zoom(v.zoom).into());
    });
}

fn update_info(ui: &AppWindow, switch_time: Option<Duration>) {
    STATE.with_borrow(|s| {
        let Some(img) = &s.current else { return };
        let mut info = format!(
            "{} · {} × {} · {} · {} · 디코딩 {} ms",
            img.format,
            img.width(),
            img.height(),
            format_bytes(img.file_size),
            img.color.label(),
            img.decode_time.as_millis()
        );
        if let Some(t) = switch_time {
            info.push_str(&format!(" · 전환 {} ms", t.as_millis()));
        }
        ui.set_info_text(info.into());
        let position =
            if s.files.len() > 1 { format!("{} / {}", s.index + 1, s.files.len()) } else { String::new() };
        ui.set_position_text(position.into());
        ui.set_can_page(s.files.len() > 1);
    });
}

/// Decodes the previous and next images in the background and drops cached
/// images that are no longer next to the current one.
fn prefetch_neighbours() {
    let todo = STATE.with_borrow_mut(|s| {
        if s.files.is_empty() {
            return Vec::new();
        }
        let len = s.files.len();
        let near: Vec<PathBuf> = [s.index, (s.index + 1) % len, (s.index + len - 1) % len]
            .into_iter()
            .map(|i| s.files[i].clone())
            .collect();
        s.cache.retain(|img| near.contains(&img.path));
        while s.cache.len() > CACHE_SIZE {
            s.cache.remove(0);
        }
        near.into_iter().skip(1).filter(|p| !s.cache.iter().any(|img| &img.path == p)).collect()
    });
    LOADER.with_borrow(|l| {
        if let Some(l) = l {
            for path in todo {
                l.prefetch(path);
            }
        }
    });
}

/// Rotates or flips the current image for viewing only (FR-EDIT-01). The
/// cached copy is replaced, so the rotation stays while paging back and forth.
fn transform_current(ui: &AppWindow, op: Transform) {
    let changed = STATE.with_borrow_mut(|s| {
        let current = s.current.take()?;
        let mut img = (*current).clone();
        img.pyramid = current.pyramid.transformed(op);
        let img = Arc::new(img);
        s.cache.retain(|c| c.path != img.path);
        s.cache.push(img.clone());
        s.current = Some(img);
        s.uploaded = None;
        // Keep the zoom level choice simple: rotation returns to fit-to-window.
        s.fit_mode = true;
        Some(())
    });
    if changed.is_some() {
        refresh(ui);
        update_info(ui, None);
    }
}

/// Renames the current file on disk and updates the folder list and cache.
fn rename_current(new_name: &str) -> Result<(), String> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err("이름을 입력하세요 / Enter a name".into());
    }
    if new_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("쓸 수 없는 문자가 있습니다: / \\ : * ? \" < > |".into());
    }
    STATE.with_borrow_mut(|s| {
        let current = s.current.take().ok_or_else(|| "열린 이미지가 없습니다".to_string())?;
        let old = current.path.clone();
        let new = old.with_file_name(new_name);
        if new == old {
            s.current = Some(current);
            return Ok(());
        }
        if new.exists() {
            s.current = Some(current);
            return Err("같은 이름의 파일이 이미 있습니다 / A file with that name exists".into());
        }
        if let Err(e) = std::fs::rename(&old, &new) {
            s.current = Some(current);
            return Err(format!("이름을 바꿀 수 없습니다: {e}"));
        }
        s.cache.retain(|c| c.path != old);
        let mut img = Arc::unwrap_or_clone(current);
        img.path = new.clone();
        let img = Arc::new(img);
        s.cache.push(img.clone());
        s.current = Some(img);
        if let Some(entry) = s.files.get_mut(s.index) {
            *entry = new.clone();
        }
        if s.wanted.as_deref() == Some(old.as_path()) {
            s.wanted = Some(new);
        }
        Ok(())
    })
}

fn all_extensions() -> Vec<&'static str> {
    folder::SUPPORTED_EXTENSIONS.iter().chain(viewerplus_core::raw::RAW_EXTENSIONS).copied().collect()
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn format_zoom(zoom: f32) -> String {
    let percent = zoom * 100.0;
    if percent < 10.0 { format!("{percent:.1}%") } else { format!("{percent:.0}%") }
}

fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// Dark checkerboard tile drawn behind transparent images.
fn checkerboard() -> Image {
    const SIZE: u32 = 16;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(SIZE, SIZE);
    for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i as u32 % SIZE, i as u32 / SIZE);
        let light = (x < SIZE / 2) == (y < SIZE / 2);
        *px = if light { Rgb8Pixel::new(0x2a, 0x2b, 0x30) } else { Rgb8Pixel::new(0x1f, 0x20, 0x24) };
    }
    Image::from_rgb8(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_text() {
        assert_eq!(format_zoom(1.0), "100%");
        assert_eq!(format_zoom(0.0512), "5.1%");
    }

    #[test]
    fn byte_text() {
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024), "3.0 MB");
    }
}
