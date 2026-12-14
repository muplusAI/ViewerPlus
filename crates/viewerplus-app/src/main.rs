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
mod i18n;
mod loader;
#[cfg(target_os = "macos")]
mod mac_open;
mod settings;
mod settings_page;
mod thumbs;
mod updates;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use slint::{ComponentHandle, Image, Model, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, VecModel};
use viewerplus_core::anim::{AnimFrame, Player};
use viewerplus_core::view::{self, PixelRect, Viewport};
use viewerplus_core::{DecodeError, LoadedImage, Pyramid, Transform, ViewState, folder};

use loader::{LoadResult, Loader, Outcome};
use settings::{Settings, SortKeySetting, ThemeSetting, WindowPlacement};
use thumbs::{ThumbResult, Thumbnailer};

slint::include_modules!();

/// Memory budget for decoded images kept for paging (NFR-PERF-05). The
/// current image is always kept, even when it alone is larger.
const CACHE_BUDGET_BYTES: u64 = 512 * 1024 * 1024;
/// Images read ahead in the paging direction, and behind it.
const PREFETCH_AHEAD: usize = 2;
const PREFETCH_BEHIND: usize = 1;
/// Memory for keeping all frames of an animation; larger ones are streamed.
const ANIMATION_BUDGET_BYTES: u64 = 256 * 1024 * 1024;
/// Retry interval while the next animation frame is still decoding.
const FRAME_RETRY: Duration = Duration::from_millis(8);
/// Microsoft Store page of the HEVC Video Extensions, which Windows needs to
/// open HEIC photos (the HEIF Image Extensions are usually preinstalled).
/// Thumbnails kept in memory for the strip (about 64 KB each).
const THUMB_MEMORY_ITEMS: usize = 1500;
/// Thumbnails requested beyond each end of the visible strip.
const THUMB_LOOKAHEAD: usize = 12;
const HEVC_STORE_URL: &str = "ms-windows-store://pdp/?ProductId=9NMZLZ57R3T7";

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
    settings: Settings,
    /// Last paging direction, so prefetching reads ahead the right way.
    direction: isize,
    /// Zoom carried to the next image when "keep zoom" is on.
    carried_zoom: Option<f32>,
    toast_timer: Option<slint::Timer>,
    /// Set while a quick preview stands in for `current`: (path, how many
    /// times larger the full image is, if known).
    preview_of: Option<(PathBuf, Option<f32>)>,
    /// Folder being shown, and a counter so stale listings are ignored.
    folder: Option<PathBuf>,
    folder_generation: u64,
    watcher: Option<notify::RecommendedWatcher>,
    relist_timer: Option<slint::Timer>,
    slow_timer: Option<slint::Timer>,
    /// Animation of the current image, if it has more than one frame.
    player: Option<Player>,
    /// Animation frame on screen; drawn instead of `current`'s pyramid.
    frame: Option<Arc<AnimFrame>>,
    anim_timer: Option<slint::Timer>,
    anim_paused: bool,
    /// Link behind the error screen's extra button (codec download).
    error_url: Option<&'static str>,
    /// Thumbnails made so far (`None`: could not be made).
    thumbs: HashMap<PathBuf, Option<Image>>,
    /// Strip scroll position, in cells from the first file.
    strip_first: f32,
    strip_width: f32,
    strip_model: Option<Rc<VecModel<ThumbItem>>>,
    /// Metadata of the current file, read when the info panel is open.
    metadata: Option<(PathBuf, viewerplus_core::metadata::Metadata)>,
    settings_category: usize,
    settings_query: String,
    /// File change waiting for the confirmation dialog.
    pending_strip: Option<(PathBuf, viewerplus_core::strip::StripMode)>,
    /// File waiting for "Move to trash" to be confirmed.
    pending_delete: Option<PathBuf>,
    /// Release page waiting for "Download" in the update dialog.
    pending_url: Option<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static LOADER: RefCell<Option<Loader>> = const { RefCell::new(None) };
    static THUMBS: RefCell<Option<Thumbnailer>> = const { RefCell::new(None) };
    /// The window, for events that arrive without one (files from Finder).
    static UI: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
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

    let settings = Settings::load();
    let ui = AppWindow::new()?;
    ui.set_mac_style(cfg!(target_os = "macos"));
    ui.set_checker(checkerboard());
    ui.set_background_mode(settings.background.ui_index());
    ui.set_toolbar_visible(settings.toolbar_visible);
    ui.set_panel_open(settings.panel_open);
    viewerplus_core::color::set_settings(settings.color());
    i18n::apply(settings.language);
    if let Some(p) = settings.window {
        ui.window().set_size(slint::PhysicalSize::new(p.width.max(480), p.height.max(320)));
    }
    STATE.with_borrow_mut(|s| {
        s.settings = settings;
        s.direction = 1;
    });

    let weak = ui.as_weak();
    let loader = Loader::spawn(move |result| {
        let weak = weak.clone();
        // Hand the decoded image back to the UI thread.
        let _ = weak.upgrade_in_event_loop(move |ui| on_loaded(&ui, result));
    });
    let gate = loader.gate();
    LOADER.with(|l| *l.borrow_mut() = Some(loader));

    let weak = ui.as_weak();
    let cache = thumbnail_dir().map(|d| {
        viewerplus_core::thumbnail::ThumbCache::new(d, viewerplus_core::thumbnail::DEFAULT_CACHE_BYTES)
    });
    THUMBS.with(|t| {
        *t.borrow_mut() = Some(Thumbnailer::spawn(cache, gate, move |result| {
            let _ = weak.upgrade_in_event_loop(move |ui| on_thumbnail(&ui, result));
        }))
    });
    let model = Rc::new(VecModel::<ThumbItem>::default());
    ui.set_thumbs(model.clone().into());
    ui.set_strip_visible(true);
    STATE.with_borrow_mut(|s| s.strip_model = Some(model));

    connect_callbacks(&ui);
    install_window_hooks(&ui);
    apply_theme(&ui);
    fill_language_texts(&ui);
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    install_frame_hooks(&ui, started, options.startup_bench);

    if options.file.is_none() && options.startup_bench {
        eprintln!("--startup-bench needs an image path");
        std::process::exit(2);
    }
    // Open the first image once the event loop runs, so that the monitor
    // profile is known before it is decoded.
    UI.with_borrow_mut(|u| *u = Some(ui.as_weak()));
    #[cfg(target_os = "macos")]
    mac_open::install();
    let w = ui.as_weak();
    let file = options.file;
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(ui) = w.upgrade() else { return };
        restore_window_position(&ui);
        check_display(&ui);
        #[cfg(target_os = "macos")]
        let file = file.or_else(|| mac_open::take_and_listen(open_from_os));
        if let Some(file) = &file {
            open_path(&ui, file);
        }
        if STATE.with_borrow(|s| s.settings.check_updates_at_start) {
            check_updates(&ui, false);
        }
    });

    ui.run()
}

/// Opens a file handed over by the operating system while running.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn open_from_os(path: PathBuf) {
    let Some(ui) = UI.with_borrow(|u| u.as_ref().and_then(|w| w.upgrade())) else { return };
    open_path(&ui, &path);
    let _ = ui.show();
}

fn connect_callbacks(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.on_open_file(move || {
        let Some(ui) = w.upgrade() else { return };
        let picked = rfd::FileDialog::new()
            .set_title(i18n::t("Open image"))
            .add_filter(i18n::t("Images"), &all_extensions())
            .add_filter(i18n::t("Camera RAW"), viewerplus_core::raw::RAW_EXTENSIONS)
            .add_filter(i18n::t("All files"), &["*"])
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

    let w = ui.as_weak();
    ui.on_close_window(move || {
        if let Some(ui) = w.upgrade() {
            save_settings(&ui);
        }
        let _ = slint::quit_event_loop();
    });

    let w = ui.as_weak();
    ui.on_arrow_key(move |dx, dy| {
        if let Some(ui) = w.upgrade() {
            arrow_key(&ui, dx, dy);
        }
    });

    let w = ui.as_weak();
    ui.on_first_image(move || {
        if let Some(ui) = w.upgrade() {
            jump(&ui, Jump::First);
        }
    });

    let w = ui.as_weak();
    ui.on_last_image(move || {
        if let Some(ui) = w.upgrade() {
            jump(&ui, Jump::Last);
        }
    });

    let w = ui.as_weak();
    ui.on_cycle_background(move || {
        let Some(ui) = w.upgrade() else { return };
        let background = STATE.with_borrow_mut(|s| {
            s.settings.background = s.settings.background.next();
            s.settings.save();
            s.settings.background
        });
        ui.set_background_mode(background.ui_index());
        toast(&ui, i18n::t(background.label()));
    });

    let w = ui.as_weak();
    ui.on_toggle_keep_zoom(move || {
        let Some(ui) = w.upgrade() else { return };
        let on = STATE.with_borrow_mut(|s| {
            s.settings.keep_zoom = !s.settings.keep_zoom;
            s.settings.save();
            s.settings.keep_zoom
        });
        toast(
            &ui,
            i18n::t(if on { "Keep zoom for the next image" } else { "Fit the next image to the window" }),
        );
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
    ui.on_toggle_animation(move || {
        let Some(ui) = w.upgrade() else { return };
        toggle_animation(&ui);
    });

    let w = ui.as_weak();
    ui.on_step_frame(move |delta| {
        let Some(ui) = w.upgrade() else { return };
        step_frame(&ui, delta);
    });

    let w = ui.as_weak();
    ui.on_thumb_clicked(move |index| {
        let Some(ui) = w.upgrade() else { return };
        go_to(&ui, index.max(0) as usize);
    });

    let w = ui.as_weak();
    ui.on_strip_scrolled(move |cells| {
        let Some(ui) = w.upgrade() else { return };
        STATE.with_borrow_mut(|s| s.strip_first += cells);
        update_strip(&ui);
    });

    let w = ui.as_weak();
    ui.on_strip_resized(move |width| {
        let Some(ui) = w.upgrade() else { return };
        STATE.with_borrow_mut(|s| s.strip_width = width);
        center_strip(&ui);
    });

    let w = ui.as_weak();
    ui.on_open_settings(move || {
        let Some(ui) = w.upgrade() else { return };
        ui.set_settings_open(true);
        fill_settings(&ui);
    });

    let w = ui.as_weak();
    ui.on_close_settings(move || {
        let Some(ui) = w.upgrade() else { return };
        ui.set_settings_open(false);
        STATE.with_borrow_mut(|s| s.settings_query.clear());
        ui.invoke_focus_viewer();
    });

    let w = ui.as_weak();
    ui.on_settings_category_chosen(move |i| {
        let Some(ui) = w.upgrade() else { return };
        STATE.with_borrow_mut(|s| s.settings_category = i.max(0) as usize);
        fill_settings(&ui);
    });

    let w = ui.as_weak();
    ui.on_settings_search(move |text| {
        let Some(ui) = w.upgrade() else { return };
        STATE.with_borrow_mut(|s| s.settings_query = text.to_string());
        fill_settings(&ui);
    });

    let w = ui.as_weak();
    ui.on_setting_chosen(move |id, index| {
        let Some(ui) = w.upgrade() else { return };
        change_setting(&ui, id.as_str(), index.max(0) as usize);
    });

    let w = ui.as_weak();
    ui.on_setting_action(move |id| {
        let Some(ui) = w.upgrade() else { return };
        match id.as_str() {
            "clear_thumbs" => {
                if let Some(dir) = thumbnail_dir() {
                    let _ = std::fs::remove_dir_all(dir);
                }
                toast(&ui, i18n::t("Thumbnail cache cleared"));
            }
            "source" => open_url("https://github.com/muplusAI/ViewerPlus"),
            "licenses" => match licence_notice() {
                Some(path) => open_url(&path.display().to_string()),
                None => toast(&ui, i18n::t("The licence notice comes with the installed app")),
            },
            _ => {}
        }
        fill_settings(&ui);
    });

    let w = ui.as_weak();
    ui.on_toggle_strip(move || {
        let Some(ui) = w.upgrade() else { return };
        let visible = STATE.with_borrow_mut(|s| {
            s.settings.strip_visible = !s.settings.strip_visible;
            s.settings.strip_visible
        });
        update_strip(&ui);
        if visible {
            center_strip(&ui);
        }
        save_settings(&ui);
    });

    let w = ui.as_weak();
    ui.on_toggle_panel(move || {
        let Some(ui) = w.upgrade() else { return };
        ui.set_panel_open(!ui.get_panel_open());
        update_panel(&ui);
        save_settings(&ui);
    });

    ui.on_open_map(move || {
        let url = STATE.with_borrow(|s| s.metadata.as_ref().and_then(|(_, m)| m.gps.map(|g| g.map_url())));
        if let Some(url) = url {
            open_url(&url);
        }
    });

    let w = ui.as_weak();
    ui.on_strip_requested(move |mode| {
        let Some(ui) = w.upgrade() else { return };
        request_strip(&ui, mode);
    });

    let w = ui.as_weak();
    ui.on_confirm_accepted(move || {
        let Some(ui) = w.upgrade() else { return };
        ui.set_confirm_open(false);
        if let Some(url) = STATE.with_borrow_mut(|s| s.pending_url.take()) {
            open_url(&url);
        } else if let Some(path) = STATE.with_borrow_mut(|s| s.pending_delete.take()) {
            trash_current(&ui, &path);
        } else {
            run_strip(&ui);
        }
        ui.invoke_focus_viewer();
    });

    let w = ui.as_weak();
    ui.on_check_updates(move || {
        let Some(ui) = w.upgrade() else { return };
        check_updates(&ui, true);
    });

    let w = ui.as_weak();
    ui.on_about_action(move |action| {
        let Some(ui) = w.upgrade() else { return };
        match action.as_str() {
            "source" => open_url("https://github.com/muplusAI/ViewerPlus"),
            "licenses" => match licence_notice() {
                Some(path) => open_url(&path.display().to_string()),
                None => toast(&ui, i18n::t("The licence notice comes with the installed app")),
            },
            "updates" => {
                ui.set_about_open(false);
                check_updates(&ui, true);
            }
            _ => {}
        }
    });

    let w = ui.as_weak();
    ui.on_file_action(move |action| {
        let Some(ui) = w.upgrade() else { return };
        file_action(&ui, action);
    });

    let w = ui.as_weak();
    ui.on_sort_chosen(move |index, descending| {
        let Some(ui) = w.upgrade() else { return };
        change_sort(&ui, SortKeySetting::from_index(index.max(0) as usize), descending);
    });

    ui.on_error_action_clicked(move || {
        if let Some(url) = STATE.with_borrow(|s| s.error_url) {
            open_url(url);
        }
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
            winit::event::WindowEvent::CloseRequested => save_settings(&ui),
            winit::event::WindowEvent::ThemeChanged(_) => apply_theme(&ui),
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
    let use_monitor = STATE.with_borrow(|s| s.settings.use_monitor_profile && s.settings.color_managed);
    let profile = if use_monitor { display::profile_for(monitor.as_ref()) } else { None };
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

/// Opens a file the user picked or dropped. The image is requested at once;
/// the folder is listed in the background (FR-OPEN-02) and watched for
/// changes made by other programs (FR-NAV-04).
fn open_path(ui: &AppWindow, path: &Path) {
    let dir = folder::folder_of(path);
    let generation = STATE.with_borrow_mut(|s| {
        s.files = vec![path.to_path_buf()];
        s.index = 0;
        s.folder_generation += 1;
        if s.folder.as_deref() != Some(dir.as_path()) {
            s.watcher = watch_folder(ui, &dir);
            s.folder = Some(dir.clone());
        }
        s.folder_generation
    });
    request(ui, path.to_path_buf());
    list_in_background(ui, dir, generation);
}

fn list_in_background(ui: &AppWindow, dir: PathBuf, generation: u64) {
    let w = ui.as_weak();
    let (key, descending) = STATE.with_borrow(|s| (s.settings.sort.to_core(), s.settings.sort_descending));
    std::thread::spawn(move || {
        let mut files = folder::list_folder(&dir);
        if key != folder::SortKey::Name || descending {
            folder::sort_files(&mut files, key, descending);
        }
        let _ = w.upgrade_in_event_loop(move |ui| apply_listing(&ui, generation, files));
    });
}

/// Installs a folder listing, keeping the current image selected.
fn apply_listing(ui: &AppWindow, generation: u64, files: Vec<PathBuf>) {
    let changed = STATE.with_borrow_mut(|s| {
        if generation != s.folder_generation {
            return false;
        }
        let current = s.wanted.clone().or_else(|| s.current.as_ref().map(|c| c.path.clone()));
        if let Some(current) = current {
            s.index = match folder::position_in(&files, &current) {
                Some(i) => i,
                // The current file was deleted: stay on it, and let the next
                // step land on its neighbour.
                None => folder::insertion_point(&files, &current).min(files.len().saturating_sub(1)),
            };
        }
        if files.is_empty() {
            return false;
        }
        s.files = files;
        true
    });
    if changed {
        update_info(ui, None);
        prefetch_neighbours();
        center_strip(ui);
    }
}

/// Watches `dir`; changes are batched for 300 ms, then the folder is listed again.
fn watch_folder(ui: &AppWindow, dir: &Path) -> Option<notify::RecommendedWatcher> {
    use notify::Watcher;
    let w = ui.as_weak();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if event.kind.is_access() || !event.paths.iter().any(|p| folder::is_supported(p)) {
            return;
        }
        let _ = w.upgrade_in_event_loop(schedule_relist);
    })
    .ok()?;
    watcher.watch(dir, notify::RecursiveMode::NonRecursive).ok()?;
    Some(watcher)
}

fn schedule_relist(ui: AppWindow) {
    let timer = slint::Timer::default();
    let w = ui.as_weak();
    timer.start(slint::TimerMode::SingleShot, Duration::from_millis(300), move || {
        let Some(ui) = w.upgrade() else { return };
        let job = STATE.with_borrow_mut(|s| {
            s.folder_generation += 1;
            s.folder.clone().map(|d| (d, s.folder_generation))
        });
        if let Some((dir, generation)) = job {
            list_in_background(&ui, dir, generation);
        }
    });
    STATE.with_borrow_mut(|s| s.relist_timer = Some(timer));
}

/// Moves to the next (`1`) or previous (`-1`) image in the folder.
fn step(ui: &AppWindow, delta: isize) {
    let target = STATE.with_borrow_mut(|s| {
        if s.files.len() < 2 {
            return Err(None);
        }
        let len = s.files.len() as isize;
        let next = s.index as isize + delta;
        if !s.settings.wrap_around && !(0..len).contains(&next) {
            return Err(Some(if delta > 0 { "This is the last image" } else { "This is the first image" }));
        }
        s.index = next.rem_euclid(len) as usize;
        s.direction = delta.signum();
        Ok(s.files[s.index].clone())
    });
    match target {
        Ok(path) => {
            carry_zoom();
            request(ui, path);
        }
        Err(Some(message)) => toast(ui, i18n::t(message)),
        Err(None) => {}
    }
}

/// Shows the `index`-th file of the folder (thumbnail click).
fn go_to(ui: &AppWindow, index: usize) {
    let target = STATE.with_borrow_mut(|s| {
        if index >= s.files.len() || (index == s.index && s.current.is_some()) {
            return None;
        }
        s.direction = if index < s.index { -1 } else { 1 };
        s.index = index;
        Some(s.files[index].clone())
    });
    if let Some(path) = target {
        carry_zoom();
        request(ui, path);
    }
}

/// Scrolls the strip so that the current file is in the middle.
fn center_strip(ui: &AppWindow) {
    let cell = ui.get_strip_cell();
    STATE.with_borrow_mut(|s| {
        let visible = s.strip_width / cell;
        s.strip_first = s.index as f32 + 0.5 - visible / 2.0;
    });
    update_strip(ui);
}

/// Rebuilds the visible strip cells and asks for missing thumbnails.
fn update_strip(ui: &AppWindow) {
    let cell = ui.get_strip_cell();
    let wanted = STATE.with_borrow_mut(|s| {
        let model = s.strip_model.clone()?;
        let len = s.files.len();
        if len < 2 || !s.settings.strip_visible {
            model.set_vec(Vec::new());
            ui.set_strip_visible(false);
            return None;
        }
        ui.set_strip_visible(true);
        if s.strip_width <= 0.0 {
            return None;
        }
        ui.set_strip_visible(true);
        let visible = s.strip_width / cell;
        // Keep the strip filled: no scrolling past either end.
        let max_first = (len as f32 - visible).max(0.0);
        let first = if len as f32 <= visible {
            // Few files: centre them.
            -(visible - len as f32) / 2.0
        } else {
            s.strip_first.clamp(0.0, max_first)
        };
        s.strip_first = first;
        let start = first.floor().max(0.0) as usize;
        let end = ((first + visible).ceil().max(0.0) as usize + 1).min(len);
        let items: Vec<ThumbItem> = (start..end)
            .map(|i| {
                let path = &s.files[i];
                let thumb = s.thumbs.get(path);
                ThumbItem {
                    index: i as i32,
                    x: (i as f32 - first) * cell,
                    image: thumb.and_then(|t| t.clone()).unwrap_or_default(),
                    ready: matches!(thumb, Some(Some(_))),
                    failed: matches!(thumb, Some(None)),
                    current: i == s.index,
                    name: display_name(path).into(),
                }
            })
            .collect();
        // Reuse rows when the count is unchanged, to avoid re-creating items.
        if model.row_count() == items.len() {
            for (row, item) in items.into_iter().enumerate() {
                model.set_row_data(row, item);
            }
        } else {
            model.set_vec(items);
        }
        // Missing thumbnails, nearest to the middle of the strip first.
        let middle = (first + visible / 2.0).max(0.0) as usize;
        let from = start.saturating_sub(THUMB_LOOKAHEAD);
        let to = (end + THUMB_LOOKAHEAD).min(len);
        let mut todo: Vec<usize> = (from..to).filter(|i| !s.thumbs.contains_key(&s.files[*i])).collect();
        todo.sort_by_key(|i| i.abs_diff(middle));
        Some(todo.into_iter().map(|i| s.files[i].clone()).collect::<Vec<_>>())
    });
    if let Some(paths) = wanted {
        THUMBS.with_borrow(|t| t.as_ref().map(|t| t.request(paths)));
    }
}

fn on_thumbnail(ui: &AppWindow, result: ThumbResult) {
    let image = result.image.map(|rgba| {
        let (w, h) = rgba.dimensions();
        Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h))
    });
    let shown = STATE.with_borrow_mut(|s| {
        if s.thumbs.len() >= THUMB_MEMORY_ITEMS {
            // Simple bound: forget everything not near the current file.
            let keep: std::collections::HashSet<&PathBuf> =
                s.files.iter().skip(s.index.saturating_sub(100)).take(200).collect();
            s.thumbs.retain(|p, _| keep.contains(p));
        }
        s.thumbs.insert(result.path.clone(), image);
        s.strip_model
            .as_ref()
            .is_some_and(|m| m.iter().any(|item| s.files.get(item.index as usize) == Some(&result.path)))
    });
    if shown {
        update_strip(ui);
    }
}

enum Jump {
    First,
    Last,
}

/// Home / End (FR-NAV-01).
fn jump(ui: &AppWindow, to: Jump) {
    let target = STATE.with_borrow_mut(|s| {
        if s.files.is_empty() {
            return None;
        }
        let (index, direction) = match to {
            Jump::First => (0, 1),
            Jump::Last => (s.files.len() - 1, -1),
        };
        if index == s.index && s.current.is_some() {
            return None;
        }
        s.index = index;
        s.direction = direction;
        Some(s.files[index].clone())
    });
    if let Some(path) = target {
        carry_zoom();
        request(ui, path);
    }
}

/// Remembers the current zoom for the next image when "keep zoom" is on.
fn carry_zoom() {
    STATE.with_borrow_mut(|s| {
        s.carried_zoom = if s.settings.keep_zoom && !s.fit_mode { s.view.map(|v| v.zoom) } else { None };
    });
}

/// Arrow keys pan by a tenth of the window when the image does not fit in
/// that direction; left/right page through the folder otherwise.
fn arrow_key(ui: &AppWindow, dx: i32, dy: i32) {
    let vp = viewport(ui);
    let overflow = STATE.with_borrow(|s| {
        let (Some(img), Some(v)) = (&s.current, s.view) else { return (false, false) };
        let r = v.image_rect((img.width(), img.height()), vp);
        (r.w > vp.width + 0.5, r.h > vp.height + 0.5)
    });
    if dx != 0 && !overflow.0 {
        step(ui, dx as isize);
        return;
    }
    if (dx != 0 && overflow.0) || (dy != 0 && overflow.1) {
        let (px, py) = (-(dx as f32) * vp.width * 0.1, -(dy as f32) * vp.height * 0.1);
        change_view(ui, |v, img, vp| v.pan_by(px, py, img, vp));
    }
}

/// Shows `path` now if it is cached, otherwise asks the loader for it.
fn request(ui: &AppWindow, path: PathBuf) {
    center_strip(ui);
    let cached = STATE.with_borrow_mut(|s| {
        s.wanted = Some(path.clone());
        s.requested_at = Some(Instant::now());
        s.cache.iter().find(|img| img.path == path).cloned()
    });
    match cached {
        Some(img) => show(ui, img),
        None => {
            ui.set_loading(!ui.get_has_image());
            // Answer the click right away: the old picture stays, dimmed,
            // under a "opening <name>" badge until something new arrives.
            ui.set_opening_name(display_name(&path).into());
            ui.set_opening_dim(ui.get_has_image());
            LOADER.with_borrow(|l| l.as_ref().map(|l| l.load_now(path.clone())));
            start_slow_timer(ui, path);
        }
    }
}

/// After 10 seconds without the requested image, offer to skip it. The
/// decode keeps running in the background; skipping just moves on.
fn start_slow_timer(ui: &AppWindow, path: PathBuf) {
    ui.set_loading_slow(false);
    let timer = slint::Timer::default();
    let w = ui.as_weak();
    timer.start(slint::TimerMode::SingleShot, Duration::from_secs(10), move || {
        let Some(ui) = w.upgrade() else { return };
        let still_waiting = STATE.with_borrow(|s| {
            s.wanted.as_deref() == Some(path.as_path())
                && s.current.as_ref().is_none_or(|c| c.path != path || s.preview_of.is_some())
        });
        ui.set_loading_slow(still_waiting);
    });
    STATE.with_borrow_mut(|s| s.slow_timer = Some(timer));
}

fn on_loaded(ui: &AppWindow, result: LoadResult) {
    let wanted = STATE.with_borrow(|s| s.wanted.clone());
    let image = match result.outcome {
        Outcome::Preview(preview) => {
            if wanted.as_deref() == Some(result.path.as_path()) {
                show_preview(ui, &result.path, preview);
            }
            return;
        }
        Outcome::Full(image) => image,
    };
    match image {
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
                ui.set_loading_slow(false);
                ui.set_opening_name("".into());
                ui.set_opening_dim(false);
                ui.set_has_image(false);
                ui.set_file_name(display_name(&result.path).into());
                ui.set_error_file(result.path.display().to_string().into());
                ui.set_info_text("".into());
                ui.set_zoom_text("".into());
                let (text, action, url) = error_screen(&error);
                ui.set_error_text(text.into());
                ui.set_error_action(action.into());
                stop_animation(ui);
                STATE.with_borrow_mut(|s| s.error_url = url);
                STATE.with_borrow(|s| {
                    ui.set_position_text(format_position(s.index, s.files.len()).into());
                    ui.set_can_page(s.files.len() > 1);
                });
                STATE.with_borrow_mut(|s| s.current = None);
            }
        }
    }
}

/// Shows a quick low-resolution preview until the full image arrives.
fn show_preview(ui: &AppWindow, path: &Path, preview: viewerplus_core::preview::Preview) {
    let scale = preview.full_size.map(|(w, _)| w as f32 / preview.pyramid.width().max(1) as f32);
    let img = Arc::new(LoadedImage {
        path: path.to_path_buf(),
        format: i18n::t("Preview · opening the original…").into(),
        file_size: std::fs::metadata(path).map_or(0, |m| m.len()),
        pyramid: preview.pyramid,
        color: viewerplus_core::color::ColorInfo::assumed_srgb(),
        decode_time: Duration::ZERO,
        pyramid_time: Duration::ZERO,
        animated: false,
        transforms: Vec::new(),
    });
    let (requested_at, carried_zoom) = STATE.with_borrow_mut(|s| {
        // Without the full size the zoom cannot be carried over from the
        // preview, so keep it for the full image instead.
        (s.requested_at, if scale.is_none() { s.carried_zoom.take() } else { None })
    });
    show(ui, img);
    STATE.with_borrow_mut(|s| {
        s.preview_of = Some((path.to_path_buf(), scale));
        // Keep timing the switch until the real image is on screen.
        s.requested_at = requested_at;
        if carried_zoom.is_some() {
            s.carried_zoom = carried_zoom;
        }
    });
    // The badge stays up, undimmed, until the full image replaces the preview.
    ui.set_opening_name(display_name(path).into());
    let info = match preview.full_size {
        Some((w, h)) => format!("{w} × {h} · {}", i18n::t("Preview · opening the original…")),
        None => i18n::t("Preview · opening the original…").to_string(),
    };
    ui.set_info_text(info.into());
}

fn show(ui: &AppWindow, img: Arc<LoadedImage>) {
    let switch_time = STATE.with_borrow_mut(|s| {
        // Replacing a preview of the same file: keep what the user did with
        // it, scaled to full-image coordinates.
        let from_preview = match s.preview_of.take() {
            Some((path, Some(k))) if path == img.path && !s.fit_mode => {
                s.view.map(|v| ViewState { zoom: v.zoom / k, cx: v.cx * k, cy: v.cy * k })
            }
            _ => None,
        };
        s.current = Some(img.clone());
        s.uploaded = None;
        if let Some(v) = from_preview {
            s.view = Some(v);
            s.fit_mode = false;
            return s.requested_at.take().map(|t| t.elapsed());
        }
        match s.carried_zoom.take() {
            Some(zoom) => {
                s.view =
                    Some(ViewState { zoom, cx: img.width() as f32 / 2.0, cy: img.height() as f32 / 2.0 });
                s.fit_mode = false;
            }
            None if s.settings.open_actual_size => {
                s.view = Some(ViewState {
                    zoom: 1.0,
                    cx: img.width() as f32 / 2.0,
                    cy: img.height() as f32 / 2.0,
                });
                s.fit_mode = false;
            }
            None => {
                s.view = None;
                s.fit_mode = true;
            }
        }
        s.requested_at.take().map(|t| t.elapsed())
    });
    ui.set_loading(false);
    ui.set_opening_dim(false);
    if STATE.with_borrow(|s| s.preview_of.is_none()) {
        ui.set_loading_slow(false);
        ui.set_opening_name("".into());
    }
    ui.set_error_text("".into());
    ui.set_error_action("".into());
    ui.set_file_name(display_name(&img.path).into());
    ui.set_has_image(true);
    ui.set_has_rotation(!viewerplus_core::fileops::is_identity(&img.transforms));
    start_animation(ui, &img);
    refresh(ui);
    // Read again: the file may have changed since it was last shown.
    STATE.with_borrow_mut(|s| s.metadata = None);
    update_panel(ui);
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

        // An animation frame replaces the still image (same size).
        let frame = s.frame.clone();
        let pyramid: &Pyramid = frame.as_ref().map_or(&img.pyramid, |f| &f.pyramid);
        let plan = view::plan(&pyramid.level_sizes(), &v, vp, s.uploaded);
        if !plan.reuse {
            let c = plan.crop;
            let bytes = pyramid.copy_rect(plan.level, c.x, c.y, c.w, c.h);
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
            "{} · {} × {} · {} · {} · {} {} ms",
            i18n::localize(&img.format),
            img.width(),
            img.height(),
            format_bytes(img.file_size),
            i18n::localize(&img.color.label()),
            i18n::t("decode"),
            img.decode_time.as_millis()
        );
        if let Some(t) = switch_time {
            info.push_str(&format!(" · {} {} ms", i18n::t("switch"), t.as_millis()));
        }
        ui.set_info_text(info.into());
        ui.set_position_text(format_position(s.index, s.files.len()).into());
        ui.set_can_page(s.files.len() > 1);
    });
}

/// Reads ahead two images in the paging direction and one behind, and drops
/// cached images that are no longer near or that exceed the memory budget.
fn prefetch_neighbours() {
    let todo = STATE.with_borrow_mut(|s| {
        if s.files.is_empty() {
            return Vec::new();
        }
        let near = neighbour_indices(s.index, s.files.len(), s.direction, s.settings.wrap_around);
        let near: Vec<PathBuf> = near.into_iter().map(|i| s.files[i].clone()).collect();
        let current = s.current.as_ref().map(|c| c.path.clone());
        // Keep in order of importance: current, then nearest neighbours.
        s.cache.retain(|img| near.contains(&img.path) || Some(&img.path) == current.as_ref());
        s.cache.sort_by_key(|img| near.iter().position(|p| p == &img.path).unwrap_or(0));
        let mut used = 0u64;
        s.cache.retain(|img| {
            used += img.pyramid.memory_bytes();
            used <= CACHE_BUDGET_BYTES || Some(&img.path) == current.as_ref()
        });
        let mut budget_left = CACHE_BUDGET_BYTES.saturating_sub(used);
        near.into_iter()
            .skip(1)
            .filter(|p| !s.cache.iter().any(|img| &img.path == p))
            .take_while(|p| {
                // Rough guess from file size so a folder of huge images does
                // not prefetch more than the budget allows.
                let guess = std::fs::metadata(p).map_or(0, |m| m.len().saturating_mul(4));
                let fits = guess <= budget_left;
                budget_left = budget_left.saturating_sub(guess);
                fits
            })
            .collect()
    });
    LOADER.with_borrow(|l| {
        if let Some(l) = l {
            for path in todo {
                l.prefetch(path);
            }
        }
    });
}

/// Indices to keep decoded, most important first: the current image, then
/// `PREFETCH_AHEAD` in the paging direction and `PREFETCH_BEHIND` behind.
fn neighbour_indices(index: usize, len: usize, direction: isize, wrap: bool) -> Vec<usize> {
    let mut out = vec![index];
    let dir = if direction < 0 { -1 } else { 1 };
    let mut push = |offset: isize| {
        let i = index as isize + offset;
        let i =
            if wrap { Some(i.rem_euclid(len as isize)) } else { (0..len as isize).contains(&i).then_some(i) };
        if let Some(i) = i.map(|i| i as usize)
            && !out.contains(&i)
        {
            out.push(i);
        }
    };
    for k in 1..=PREFETCH_AHEAD as isize {
        push(k * dir);
        if k as usize <= PREFETCH_BEHIND {
            push(-k * dir);
        }
    }
    out
}

/// "123 / 4,567" (FR-NAV-03).
fn format_position(index: usize, len: usize) -> String {
    if len > 1 { format!("{} / {}", group_digits(index + 1), group_digits(len)) } else { String::new() }
}

fn group_digits(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Shows a short notice at the bottom of the image area for 1.5 seconds.
fn toast(ui: &AppWindow, text: &str) {
    ui.set_toast_text(text.into());
    let timer = slint::Timer::default();
    let w = ui.as_weak();
    timer.start(slint::TimerMode::SingleShot, Duration::from_millis(1500), move || {
        if let Some(ui) = w.upgrade() {
            ui.set_toast_text("".into());
        }
    });
    STATE.with_borrow_mut(|s| s.toast_timer = Some(timer));
}

/// Saves window placement and view preferences.
fn save_settings(ui: &AppWindow) {
    let placement = ui.window().with_winit_window(|w| {
        let maximized = w.is_maximized();
        let pos = w.outer_position().ok()?;
        let size = w.inner_size();
        Some(WindowPlacement { x: pos.x, y: pos.y, width: size.width, height: size.height, maximized })
    });
    STATE.with_borrow_mut(|s| {
        if let Some(Some(p)) = placement {
            // A maximised window keeps its previous normal size and position.
            s.settings.window = match (p.maximized, s.settings.window) {
                (true, Some(old)) => Some(WindowPlacement { maximized: true, ..old }),
                _ => Some(p),
            };
        }
        s.settings.toolbar_visible = ui.get_toolbar_visible();
        s.settings.panel_open = ui.get_panel_open();
        s.settings.save();
    });
}

/// Puts the window back where it was, if that spot is still on a monitor.
fn restore_window_position(ui: &AppWindow) {
    let Some(p) = STATE.with_borrow(|s| s.settings.window) else { return };
    let on_screen = ui
        .window()
        .with_winit_window(|w| {
            w.available_monitors().any(|m| {
                let (mp, ms) = (m.position(), m.size());
                let (cx, cy) = (p.x + 40, p.y + 20);
                cx >= mp.x && cy >= mp.y && cx < mp.x + ms.width as i32 && cy < mp.y + ms.height as i32
            })
        })
        .unwrap_or(false);
    if on_screen {
        ui.window().set_position(slint::PhysicalPosition::new(p.x, p.y));
    }
    if p.maximized {
        ui.window().set_maximized(true);
        ui.set_is_maximized(true);
    }
}

/// Rotates or flips the current image for viewing only (FR-EDIT-01). The
/// cached copy is replaced, so the rotation stays while paging back and forth.
fn transform_current(ui: &AppWindow, op: Transform) {
    let changed = STATE.with_borrow_mut(|s| {
        let current = s.current.take()?;
        let mut img = (*current).clone();
        img.pyramid = current.pyramid.transformed(op);
        img.transforms.push(op);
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
        // Animations restart with the new rotation applied to every frame.
        if let Some(img) = STATE.with_borrow(|s| s.current.clone()) {
            start_animation(ui, &img);
        }
        refresh(ui);
        update_info(ui, None);
        let rotated = STATE.with_borrow(|s| {
            s.current.as_ref().is_some_and(|c| !viewerplus_core::fileops::is_identity(&c.transforms))
        });
        ui.set_has_rotation(rotated);
    }
}

/// Fills the info panel for the current file (when it is open).
fn update_panel(ui: &AppWindow) {
    use viewerplus_core::metadata::read_metadata;
    if !ui.get_panel_open() {
        return;
    }
    let Some(img) = STATE.with_borrow(|s| s.current.clone()) else {
        ui.set_info_sections(Rc::new(VecModel::<InfoSection>::default()).into());
        ui.set_has_gps(false);
        return;
    };
    let meta = STATE.with_borrow(|s| s.metadata.clone()).filter(|(p, _)| *p == img.path).map(|(_, m)| m);
    let meta = meta.unwrap_or_else(|| {
        let m = read_metadata(&img.path);
        STATE.with_borrow_mut(|s| s.metadata = Some((img.path.clone(), m.clone())));
        m
    });
    let row = |label: &str, value: Option<String>| {
        value.filter(|v| !v.is_empty()).map(|v| InfoRow { label: i18n::t(label).into(), value: v.into() })
    };
    let fs_meta = std::fs::metadata(&img.path).ok();
    let modified = fs_meta.as_ref().and_then(|m| m.modified().ok()).map(|t| {
        let local: chrono::DateTime<chrono::Local> = t.into();
        local.format("%Y-%m-%d %H:%M:%S").to_string()
    });
    let folder_text = img.path.parent().map(|p| p.display().to_string());
    let file_rows: Vec<InfoRow> = [
        row("Name", Some(display_name(&img.path))),
        row("Folder", folder_text),
        row("Format", Some(i18n::localize(&img.format))),
        row("Dimensions", Some(format!("{} × {} px", img.width(), img.height()))),
        row("File size", Some(format_bytes(img.file_size))),
        row("Date modified", modified),
        row("Colour", Some(i18n::localize(&img.color.label()))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let shot_rows: Vec<InfoRow> = [
        row("Camera", meta.camera.clone()),
        row("Lens", meta.lens.clone()),
        row("Focal length", meta.focal_length.as_deref().map(i18n::localize)),
        row("Aperture", meta.aperture.clone()),
        row("Shutter", meta.exposure.clone()),
        row("ISO", meta.iso.clone()),
        row("Date taken", meta.taken.clone()),
        row("Software", meta.software.clone()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut sections =
        vec![InfoSection { title: i18n::t("File").into(), rows: Rc::new(VecModel::from(file_rows)).into() }];
    if !shot_rows.is_empty() {
        sections.push(InfoSection {
            title: i18n::t("Shot").into(),
            rows: Rc::new(VecModel::from(shot_rows)).into(),
        });
    }
    ui.set_info_sections(Rc::new(VecModel::from(sections)).into());
    match meta.gps {
        Some(g) => {
            let alt = g.altitude.map(|a| format!("\n{} {a:.0} m", i18n::t("Altitude"))).unwrap_or_default();
            ui.set_gps_text(format!("{}{alt}", g.label()).into());
            ui.set_has_gps(true);
        }
        None => ui.set_has_gps(false),
    }
    ui.set_can_strip(viewerplus_core::strip::can_strip(&img.path) && !meta.fields.is_empty());
}

/// Asks before removing metadata from the current file (FR-META-03).
fn request_strip(ui: &AppWindow, mode: i32) {
    use viewerplus_core::strip::StripMode;
    let Some(path) = STATE.with_borrow(|s| s.current.as_ref().map(|c| c.path.clone())) else { return };
    let mode = if mode == 0 { StripMode::Location } else { StripMode::All };
    let (title, text, button) = match mode {
        StripMode::Location => (
            "Remove the location?",
            "Removes only the GPS location from this file and saves it in place. The photo is not compressed again, so the quality stays the same. This cannot be undone.",
            "Remove location",
        ),
        StripMode::All => (
            "Remove all metadata?",
            "Removes the camera, shot details, location, software and other metadata and saves the file in place. The colour profile and orientation stay. The quality stays the same. This cannot be undone.",
            "Remove all",
        ),
    };
    STATE.with_borrow_mut(|s| {
        s.pending_strip = Some((path, mode));
        s.pending_url = None;
    });
    ui.set_confirm_title(i18n::t(title).into());
    ui.set_confirm_text(i18n::t(text).into());
    ui.set_confirm_button(i18n::t(button).into());
    ui.set_confirm_open(true);
}

fn run_strip(ui: &AppWindow) {
    let Some((path, mode)) = STATE.with_borrow_mut(|s| s.pending_strip.take()) else { return };
    match viewerplus_core::strip::strip_metadata(&path, mode) {
        Ok(()) => {
            toast(ui, i18n::t("Saved"));
            STATE.with_borrow_mut(|s| s.metadata = None);
            update_panel(ui);
        }
        Err(e) => {
            toast(ui, &i18n::tf("Could not save: {error}", &[("error", &i18n::localize(&e.to_string()))]))
        }
    }
}

/// Texts built in Rust that the UI keeps: sort names and settings categories.
/// Called at start-up and when the language changes.
fn fill_language_texts(ui: &AppWindow) {
    let keys: Vec<slint::SharedString> =
        viewerplus_core::folder::SortKey::ALL.iter().map(|k| i18n::t(k.label()).into()).collect();
    ui.set_sort_keys(Rc::new(VecModel::from(keys)).into());
    let categories: Vec<slint::SharedString> =
        settings_page::category_names().into_iter().map(Into::into).collect();
    ui.set_settings_categories(Rc::new(VecModel::from(categories)).into());
    let (sort, descending) = STATE.with_borrow(|s| (s.settings.sort, s.settings.sort_descending));
    show_sort(ui, sort, descending);
}

fn show_sort(ui: &AppWindow, key: SortKeySetting, descending: bool) {
    let label = i18n::t(key.to_core().label());
    ui.set_sort_label(format!("{label} {}", if descending { "↓" } else { "↑" }).into());
    ui.set_sort_index(key.index() as i32);
    ui.set_sort_descending(descending);
}

/// Changes the folder order and lists the folder again.
fn change_sort(ui: &AppWindow, key: SortKeySetting, descending: bool) {
    show_sort(ui, key, descending);
    let relist = STATE.with_borrow_mut(|s| {
        s.settings.sort = key;
        s.settings.sort_descending = descending;
        s.settings.save();
        s.folder_generation += 1;
        s.folder.clone().map(|d| (d, s.folder_generation))
    });
    if let Some((dir, generation)) = relist {
        list_in_background(ui, dir, generation);
    }
}

fn thumbnail_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "ViewerPlus").map(|d| d.cache_dir().join("thumbnails"))
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|it| it.filter_map(Result::ok).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0)
}

/// Dark, light, or what the OS uses (FR-OS-02).
fn apply_theme(ui: &AppWindow) {
    let theme = STATE.with_borrow(|s| s.settings.theme);
    let dark = match theme {
        ThemeSetting::Dark => true,
        ThemeSetting::Light => false,
        ThemeSetting::System => {
            ui.window().with_winit_window(|w| w.theme()).flatten() != Some(winit::window::Theme::Light)
        }
    };
    ui.invoke_apply_theme(dark);
}

/// Rebuilds the cards of the settings page.
fn fill_settings(ui: &AppWindow) {
    let monitor_profile =
        LOADER.with_borrow(|l| l.as_ref().and_then(|l| l.display_profile()).map(|p| p.name));
    let page =
        settings_page::PageInfo { monitor_profile, cache_bytes: thumbnail_dir().map_or(0, |d| dir_size(&d)) };
    let (cards, category) = STATE.with_borrow(|s| {
        let cards = settings_page::all_cards(&s.settings, &page);
        (settings_page::visible_cards(cards, s.settings_category, &s.settings_query), s.settings_category)
    });
    let items: Vec<SettingItem> = cards
        .into_iter()
        .map(|c| {
            let options: Vec<slint::SharedString> = c.options.iter().map(|o| (*o).into()).collect();
            SettingItem {
                id: c.id.into(),
                title: c.title.into(),
                desc: c.desc.into(),
                options: Rc::new(VecModel::from(options)).into(),
                selected: c.selected as i32,
                action: c.action.into(),
            }
        })
        .collect();
    ui.set_settings_category(category as i32);
    ui.set_settings_items(Rc::new(VecModel::from(items)).into());
}

/// Applies one choice from the settings page right away and saves it.
fn change_setting(ui: &AppWindow, id: &str, index: usize) {
    let (before, after) = STATE.with_borrow_mut(|s| {
        let before = s.settings.clone();
        settings_page::apply_choice(&mut s.settings, id, index);
        (before, s.settings.clone())
    });
    if after.theme != before.theme {
        apply_theme(ui);
    }
    if after.language != before.language {
        i18n::apply(after.language);
        fill_language_texts(ui);
        update_panel(ui);
        update_info(ui, None);
    }
    if after.toolbar_visible != before.toolbar_visible {
        ui.set_toolbar_visible(after.toolbar_visible);
    }
    if after.panel_open != before.panel_open {
        ui.set_panel_open(after.panel_open);
        update_panel(ui);
    }
    if after.strip_visible != before.strip_visible {
        update_strip(ui);
    }
    if after.background != before.background {
        ui.set_background_mode(after.background.ui_index());
    }
    let colour_changed =
        after.color() != before.color() || after.use_monitor_profile != before.use_monitor_profile;
    if colour_changed {
        viewerplus_core::color::set_settings(after.color());
        // Re-read the monitor profile and decode again with the new options.
        STATE.with_borrow_mut(|s| s.monitor_key = None);
        check_display(ui);
        let current = STATE.with_borrow_mut(|s| {
            s.cache.clear();
            s.current.as_ref().map(|c| c.path.clone())
        });
        if let Some(path) = current {
            request(ui, path);
        }
    }
    save_settings(ui);
    fill_settings(ui);
}

/// A decode error in the current language.
fn error_text(error: &DecodeError) -> String {
    use i18n::{localize, tf};
    match error {
        DecodeError::CodecMissing(format) => {
            tf("This computer has no {format} codec. The file and Viewer+ are fine.", &[("format", format)])
        }
        DecodeError::PlatformUnsupported(format) => {
            tf("{format} is not supported on this system yet.", &[("format", format)])
        }
        DecodeError::Other(format, e) => {
            tf("Cannot open the {format} file: {error}", &[("format", format), ("error", &localize(e))])
        }
        other => localize(&other.to_string()),
    }
}

/// Error screen text, extra button label and its link for a failed file.
fn error_screen(error: &DecodeError) -> (String, &'static str, Option<&'static str>) {
    let text = error_text(error);
    match error {
        DecodeError::CodecMissing(format) if cfg!(windows) => (
            format!(
                "{text}\n{}",
                i18n::tf(
                    "To view {format} photos on Windows, install 'HEVC Video Extensions' and 'HEIF Image Extensions' from the Microsoft Store, then open the file again.",
                    &[("format", format)]
                )
            ),
            i18n::t("Get it from Microsoft Store"),
            Some(HEVC_STORE_URL),
        ),
        DecodeError::PlatformUnsupported(_) => (
            format!(
                "{text}\n{}",
                i18n::t("HEIC support on Linux (system libheif) comes in the next version.")
            ),
            "",
            None,
        ),
        _ => (text, "", None),
    }
}

/// THIRD-PARTY-LICENSES.html as the installers place it: next to the program
/// (Windows, tarball), in the app bundle's Resources (macOS) or in
/// usr/share/doc (AppImage).
fn licence_notice() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [
        dir.join("THIRD-PARTY-LICENSES.html"),
        dir.join("../Resources/THIRD-PARTY-LICENSES.html"),
        dir.join("../share/doc/viewerplus/THIRD-PARTY-LICENSES.html"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn open_url(url: &str) {
    #[cfg(windows)]
    let result = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = result {
        eprintln!("could not open {url}: {e}");
    }
}

/// Starts playing `img` if it is animated, replacing any animation playing.
fn start_animation(ui: &AppWindow, img: &LoadedImage) {
    stop_animation(ui);
    if !img.animated {
        return;
    }
    let display = LOADER.with_borrow(|l| l.as_ref().and_then(Loader::display_profile));
    let player = Player::start(&img.path, display, img.transforms.clone(), ANIMATION_BUDGET_BYTES);
    STATE.with_borrow_mut(|s| {
        s.player = Some(player);
        s.anim_paused = false;
    });
    ui.set_animated(true);
    ui.set_anim_paused(false);
    ui.set_frame_text("1 / …".into());
    schedule_frame(ui, Duration::ZERO);
}

fn stop_animation(ui: &AppWindow) {
    STATE.with_borrow_mut(|s| {
        s.player = None;
        s.anim_timer = None;
        if s.frame.take().is_some() {
            s.uploaded = None;
        }
    });
    ui.set_animated(false);
}

fn schedule_frame(ui: &AppWindow, after: Duration) {
    let timer = slint::Timer::default();
    let w = ui.as_weak();
    timer.start(slint::TimerMode::SingleShot, after, move || {
        if let Some(ui) = w.upgrade() {
            next_frame(&ui);
        }
    });
    STATE.with_borrow_mut(|s| s.anim_timer = Some(timer));
}

fn next_frame(ui: &AppWindow) {
    let next = STATE.with_borrow_mut(|s| {
        if s.anim_paused {
            return None;
        }
        let player = s.player.as_mut()?;
        Some(player.advance().ok_or(player.error().is_some()))
    });
    match next {
        Some(Ok(frame)) => {
            let delay = frame.delay;
            show_frame(ui, frame);
            schedule_frame(ui, delay);
        }
        // Still decoding: look again shortly.
        Some(Err(false)) => schedule_frame(ui, FRAME_RETRY),
        // The animation broke part-way: keep the frame on screen.
        Some(Err(true)) | None => {}
    }
}

fn show_frame(ui: &AppWindow, frame: Arc<AnimFrame>) {
    let count = STATE.with_borrow_mut(|s| {
        s.frame = Some(frame.clone());
        s.uploaded = None;
        s.player.as_ref().and_then(Player::frame_count)
    });
    let total = count.map_or("…".to_string(), |n| n.to_string());
    ui.set_frame_text(format!("{} / {total}", frame.index + 1).into());
    refresh(ui);
}

/// Space: pause or resume the animation (FR-ANIM-02).
fn toggle_animation(ui: &AppWindow) {
    let paused = STATE.with_borrow_mut(|s| {
        s.anim_paused = !s.anim_paused;
        s.anim_paused
    });
    ui.set_anim_paused(paused);
    if paused {
        STATE.with_borrow_mut(|s| s.anim_timer = None);
    } else {
        schedule_frame(ui, Duration::ZERO);
    }
}

/// `,` and `.`: pause and step one frame back or forward.
fn step_frame(ui: &AppWindow, delta: i32) {
    STATE.with_borrow_mut(|s| {
        s.anim_paused = true;
        s.anim_timer = None;
    });
    ui.set_anim_paused(true);
    let frame = STATE.with_borrow_mut(|s| {
        let player = s.player.as_mut()?;
        if delta < 0 { player.step_back() } else { player.advance() }
    });
    match frame {
        Some(f) => show_frame(ui, f),
        None if delta < 0 => toast(ui, i18n::t("This animation is too large to step back")),
        None => {}
    }
}

/// Renames the current file on disk and updates the folder list and cache.
fn rename_current(new_name: &str) -> Result<(), String> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err(i18n::t("Enter a name").into());
    }
    if new_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err(format!("{} / \\ : * ? \" < > |", i18n::t("Names cannot contain:")));
    }
    STATE.with_borrow_mut(|s| {
        let current = s.current.take().ok_or_else(|| i18n::t("No image is open").to_string())?;
        let old = current.path.clone();
        let new = old.with_file_name(new_name);
        if new == old {
            s.current = Some(current);
            return Ok(());
        }
        if new.exists() {
            s.current = Some(current);
            return Err(i18n::t("A file with that name already exists").into());
        }
        if let Err(e) = std::fs::rename(&old, &new) {
            s.current = Some(current);
            return Err(i18n::tf("Cannot rename: {error}", &[("error", &e)]));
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

/// Asks GitHub Releases for a newer version in the background. `asked`:
/// the user picked it (report every outcome); otherwise it is the start-up
/// check, which stays quiet unless there is an update.
fn check_updates(ui: &AppWindow, asked: bool) {
    if asked {
        toast(ui, i18n::t("Checking for updates…"));
    }
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let result = updates::check();
        let _ = w.upgrade_in_event_loop(move |ui| match result {
            Ok(updates::UpdateResult::Available { version, url }) => {
                STATE.with_borrow_mut(|s| {
                    s.pending_url = Some(url);
                    s.pending_delete = None;
                    s.pending_strip = None;
                });
                ui.set_confirm_title(i18n::tf("Viewer+ {version} is available", &[("version", &version)]).into());
                ui.set_confirm_text(
                    i18n::tf(
                        "You have {current}. The download page opens in your browser; install the new version over this one. Your settings stay.",
                        &[("current", &env!("CARGO_PKG_VERSION"))],
                    )
                    .into(),
                );
                ui.set_confirm_button(i18n::t("Open download page").into());
                ui.set_confirm_open(true);
            }
            Ok(updates::UpdateResult::UpToDate) if asked => {
                toast(&ui, &i18n::tf("Viewer+ is up to date ({version})", &[("version", &env!("CARGO_PKG_VERSION"))]))
            }
            Err(e) if asked => toast(&ui, &i18n::tf("Could not check for updates: {error}", &[("error", &e)])),
            _ => {}
        });
    });
}

/// The File menu and its shortcuts (M5), by the index in `file-actions` (app.slint).
fn file_action(ui: &AppWindow, action: i32) {
    let Some(current) = STATE.with_borrow(|s| s.current.clone()) else { return };
    let path = current.path.clone();
    match action {
        0 => save_rotation(ui, &current),
        1 | 2 => {
            let start = STATE.with_borrow(|s| s.settings.last_target_folder.clone());
            let mut dialog = rfd::FileDialog::new().set_title(i18n::t(if action == 1 {
                "Copy to folder…"
            } else {
                "Move to folder…"
            }));
            if let Some(dir) = start.filter(|d| d.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
            let Some(dir) = dialog.pick_folder() else { return };
            STATE.with_borrow_mut(|s| {
                s.settings.last_target_folder = Some(dir.clone());
                s.settings.save();
            });
            if action == 1 {
                match viewerplus_core::fileops::copy_to(&path, &dir) {
                    Ok(dest) => toast(
                        ui,
                        &i18n::tf(
                            "Copied to {folder}",
                            &[("folder", &dest.parent().unwrap_or(&dir).display())],
                        ),
                    ),
                    Err(e) => toast(ui, &i18n::tf("Could not copy: {error}", &[("error", &e)])),
                }
            } else if folder::folder_of(&path) == dir {
                toast(ui, i18n::t("The file is already in that folder"));
            } else {
                match viewerplus_core::fileops::move_to(&path, &dir) {
                    Ok(_) => {
                        remove_current_from_list(ui, &path);
                        toast(ui, &i18n::tf("Moved to {folder}", &[("folder", &dir.display())]));
                    }
                    Err(e) => toast(ui, &i18n::tf("Could not move: {error}", &[("error", &e)])),
                }
            }
        }
        3 => {
            STATE.with_borrow_mut(|s| {
                s.pending_delete = Some(path.clone());
                s.pending_url = None;
            });
            ui.set_confirm_title(i18n::t("Move to trash?").into());
            ui.set_confirm_text(
                i18n::tf(
                    "{name} goes to the trash (Recycle Bin). You can restore it from there.",
                    &[("name", &display_name(&path))],
                )
                .into(),
            );
            ui.set_confirm_button(i18n::t("Move to trash").into());
            ui.set_confirm_open(true);
        }
        4 => reveal_in_folder(&path),
        5 => {
            let img = current.pyramid.level(0);
            let data = arboard::ImageData {
                width: img.width() as usize,
                height: img.height() as usize,
                bytes: std::borrow::Cow::Borrowed(img.as_raw()),
            };
            match arboard::Clipboard::new().and_then(|mut c| c.set_image(data)) {
                Ok(()) => toast(ui, i18n::t("Image copied")),
                Err(e) => toast(ui, &i18n::tf("Could not copy: {error}", &[("error", &e)])),
            }
        }
        6 => match arboard::Clipboard::new().and_then(|mut c| c.set_text(path.display().to_string())) {
            Ok(()) => toast(ui, i18n::t("File path copied")),
            Err(e) => toast(ui, &i18n::tf("Could not copy: {error}", &[("error", &e)])),
        },
        _ => {}
    }
}

/// Writes the view rotation into the file (FR-EDIT-02).
fn save_rotation(ui: &AppWindow, current: &Arc<LoadedImage>) {
    use viewerplus_core::fileops::{RotateSave, is_identity, save_rotation as save};
    if is_identity(&current.transforms) {
        toast(ui, i18n::t("Rotate with R or L first, then save"));
        return;
    }
    match save(&current.path, &current.transforms) {
        Ok(kind) => {
            // The pixels on screen already show the result; only forget the pending turns.
            STATE.with_borrow_mut(|s| {
                let mut img = (**current).clone();
                img.transforms.clear();
                img.file_size = std::fs::metadata(&img.path).map_or(img.file_size, |m| m.len());
                let img = Arc::new(img);
                s.cache.retain(|c| c.path != img.path);
                s.cache.push(img.clone());
                s.current = Some(img);
                s.metadata = None;
            });
            ui.set_has_rotation(false);
            update_info(ui, None);
            update_panel(ui);
            toast(
                ui,
                i18n::t(match kind {
                    RotateSave::JpegLossless => "Rotation saved (lossless)",
                    RotateSave::Reencoded => "Rotation saved",
                }),
            );
        }
        Err(e) if e == "animated" => toast(ui, i18n::t("Rotating animations cannot be saved yet")),
        Err(e) if e.starts_with("unsupported:") => toast(
            ui,
            &i18n::tf(
                "Saving a rotation is not supported for {format} yet. The view stays rotated.",
                &[("format", &e["unsupported:".len()..].to_string())],
            ),
        ),
        Err(e) => toast(ui, &i18n::tf("Could not save: {error}", &[("error", &i18n::localize(&e))])),
    }
}

fn trash_current(ui: &AppWindow, path: &Path) {
    match trash::delete(path) {
        Ok(()) => {
            remove_current_from_list(ui, path);
            toast(ui, i18n::t("Moved to the trash"));
        }
        Err(e) => toast(ui, &i18n::tf("Could not move to the trash: {error}", &[("error", &e)])),
    }
}

/// Drops a file that left the folder and shows its neighbour, or the start screen.
fn remove_current_from_list(ui: &AppWindow, path: &Path) {
    let next = STATE.with_borrow_mut(|s| {
        s.cache.retain(|c| c.path != path);
        if let Some(i) = s.files.iter().position(|f| f == path) {
            s.files.remove(i);
            if s.index > i || s.index >= s.files.len() {
                s.index = s.index.saturating_sub(1);
            }
        }
        s.current = None;
        s.metadata = None;
        s.files.get(s.index).cloned()
    });
    match next {
        Some(next) => request(ui, next),
        None => {
            stop_animation(ui);
            ui.set_has_image(false);
            ui.set_has_rotation(false);
            ui.set_file_name("".into());
            ui.set_info_text("".into());
            ui.set_zoom_text("".into());
            ui.set_position_text("".into());
            ui.set_can_page(false);
        }
    }
    update_strip(ui);
}

/// Opens the system file manager with the file selected where possible.
fn reveal_in_folder(path: &Path) {
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        // explorer needs "/select," and the path as one raw argument.
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn()
    };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(folder::folder_of(path)).spawn();
    if let Err(e) = result {
        eprintln!("show in folder: {e}");
    }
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
    fn position_text() {
        assert_eq!(format_position(122, 4567), "123 / 4,567");
        assert_eq!(format_position(0, 1), "");
        assert_eq!(group_digits(1_234_567), "1,234,567");
    }

    #[test]
    fn neighbours_follow_direction() {
        assert_eq!(neighbour_indices(5, 10, 1, true), vec![5, 6, 4, 7]);
        assert_eq!(neighbour_indices(5, 10, -1, true), vec![5, 4, 6, 3]);
        assert_eq!(neighbour_indices(0, 10, 1, true), vec![0, 1, 9, 2]);
        assert_eq!(neighbour_indices(9, 10, 1, false), vec![9, 8]);
        assert_eq!(neighbour_indices(0, 2, 1, true), vec![0, 1]);
    }

    #[test]
    fn byte_text() {
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024), "3.0 MB");
    }
}
