//! Pictures of a window taken in the background, for the apps' `--screenshot`.
//!
//! The window is made but never shown, and the app never comes forward: no window on
//! screen, no Dock icon, no menu bar, and the keyboard stays where it was. GPUI still
//! lays the window out and renders it to an image.

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "screenshot")]
use gpui::{AnyWindowHandle, AppContext as _};
use gpui::{App, Application, WindowOptions};

static ON: AtomicBool = AtomicBool::new(false);

/// Keeps `app` in the background from its start when `on`. Call before it runs.
pub fn start(app: Application, on: bool) -> Application {
    ON.store(on, Ordering::Relaxed);
    // On macOS this only leaves out the Dock icon and the menu bar. On Linux it would
    // leave out the display server too, and with it the picture.
    #[cfg(target_os = "macos")]
    if on {
        return app.with_windowing(gpui::WindowingRequest::Headless);
    }
    app
}

/// Whether the app stays in the background.
pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// `options`, for a window that stays hidden while the app stays in the background.
pub fn window(options: WindowOptions) -> WindowOptions {
    if !is_on() {
        return options;
    }
    WindowOptions {
        show: false,
        focus: false,
        ..options
    }
}

/// Brings the app forward, unless it stays in the background.
pub fn activate(cx: &mut App) {
    if !is_on() {
        cx.activate(true);
    }
}

/// Draws `window` about 30 times a second while it is hidden. The system asks only
/// windows on screen for frames, and without them fades stop at their start and images
/// that finished loading never show.
#[cfg(feature = "screenshot")]
pub fn keep_drawing(window: AnyWindowHandle, cx: &mut App) {
    if !is_on() {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(33))
                .await;
            let drawn = cx.update_window(window, |_, window, cx| {
                window.simulate_next_frame(cx);
                window.refresh();
                window.draw(cx).clear(cx);
            });
            // the window closed
            if drawn.is_err() {
                return;
            }
        }
    })
    .detach();
}
