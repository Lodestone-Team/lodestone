//! Lodestone Host: the desktop app that runs a Lodestone Core on this computer and
//! manages its servers, rewritten in GPUI after the Tauri app in `dashboard/src-tauri`.
//!
//! - [`core_process`] and [`supervisor`]: the core as a child process;
//! - [`session`]: signing in to it as its owner, through the core's local claim;
//! - [`state`]: what the Host knows about the core, kept live by its event stream;
//! - [`app`]: the window, from starting the core to the shell;
//! - [`shell`], [`routes`] and [`pages`]: the dashboard's layout, navigation and pages;
//! - [`friends`] and [`keychain`]: sharing servers with the friends added in
//!   Lodestone Launcher;
//! - [`tray`] and [`single_instance`]: the menu bar icon and one Host at a time.
//!
//! The components, theme, fonts and the translations' plumbing are shared with
//! Lodestone Launcher (`lodestone-ui`); the core's API is in `launcher_core::cores::admin`.
//! `launcher/docs/host-parity.md` lists what is left to build, by work package.

pub mod app;
pub mod core_process;
pub mod friends;
pub mod i18n;
pub mod instance_icons;
pub mod keychain;
pub mod local_core;
pub mod login_item;
pub mod logs;
pub mod notifications;
pub mod onboarding;
pub mod pages;
pub mod prefs;
pub mod routes;
pub mod session;
pub mod shell;
pub mod single_instance;
pub mod state;
pub mod supervisor;
pub mod tray;
pub mod updater;
pub mod whitelist;

use gpui::{
    Action, App, Bounds, Context, KeyBinding, Menu, MenuItem, Render, SharedString, WindowBounds,
    WindowHandle, WindowOptions, actions, px, size,
};

actions!(
    lodestone_host,
    [
        Quit,
        ShowWindow,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        OpenSettings,
        /// Restarts this computer's core (its servers stop first), with the settings as
        /// they are now.
        RestartCore
    ]
);

/// Dispatches `action` once the current event is handled. `App::dispatch_action` goes
/// through the active window, which GPUI can't update while it handles a click or a key
/// (the call fails, and is only logged), so a view dispatches an app action this way.
pub fn dispatch_later<A: Action>(action: A, cx: &mut App) {
    cx.defer(move |cx| cx.dispatch_action(&action));
}

/// Updates `window`'s root view with `update` once the current event is handled: for an
/// app action's handler, which runs while the window that dispatched it is being updated
/// (a key binding, the menu, a page's button), where updating it again would fail and
/// do nothing.
pub fn update_later<V: Render>(
    window: WindowHandle<V>,
    update: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        window.update(cx, |view, _, cx| update(view, cx)).ok();
    });
}

/// The window's title and the app menu's name.
pub const APP_NAME: &str = "Lodestone Host";

/// Whether this is a development build: the top bar shows a DEV badge, and on macOS the
/// Dock shows the DEV icon, as in the Tauri Host.
pub const IS_DEV: bool = cfg!(debug_assertions);

/// The top bar's height, as the launcher's.
pub const TOP_BAR_HEIGHT: f32 = 42.0;

/// Sets up the fonts, the components, key bindings and the app menu. Call once.
pub fn init(cx: &mut App) {
    // the messages shared with the launcher name this app
    launcher_core::wording::set_app_name(APP_NAME);
    lodestone_ui::init(cx);
    lodestone_ui::components::settings::set_english_lookup(i18n::english_of);
    prefs::Prefs::init(cx);
    // A clean quit: the next start shows no crash notice.
    cx.on_app_quit(|_| {
        launcher_core::logging::end_session();
        async {}
    })
    .detach();
    updater::Updater::init(cx);
    pages::init(cx);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-=", ZoomIn, None),
        KeyBinding::new("cmd-+", ZoomIn, None),
        KeyBinding::new("cmd--", ZoomOut, None),
        KeyBinding::new("cmd-0", ResetZoom, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, None),
        // Alt+F4 quits, stopping the core and its servers, where the close button
        // keeps the Host running in the background. GPUI matches the binding before
        // Windows sees the keystroke, so it never turns into the window's Close.
        KeyBinding::new("alt-f4", Quit, None),
        KeyBinding::new("ctrl-=", ZoomIn, None),
        KeyBinding::new("ctrl-+", ZoomIn, None),
        KeyBinding::new("ctrl--", ZoomOut, None),
        KeyBinding::new("ctrl-0", ResetZoom, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
    ]);
    set_menus(cx);
}

/// The app menu, in the current language.
pub fn set_menus(cx: &mut App) {
    use i18n::{ShellMsg, t};
    cx.set_menus([Menu::new(APP_NAME).items([
        MenuItem::action(t(ShellMsg::SettingsMenu), OpenSettings),
        MenuItem::separator(),
        MenuItem::action(t(ShellMsg::QuitHost), Quit),
    ])]);
    // the Dock icon's menu, for a window closed to the background
    cx.set_dock_menu(vec![MenuItem::action(t(ShellMsg::ShowHost), ShowWindow)]);
}

/// The window: 1100 × 700, at least 900 × 550, as the Tauri Host's. On macOS the title
/// bar is transparent and the top bar sits under the traffic lights. On Windows the
/// system's title bar is hidden and the top bar takes its place, with its own caption
/// buttons (`shell::top_bar::window_controls`), as in the launcher; the title still
/// names the window in the taskbar and Alt-Tab. Elsewhere the system draws the frame.
pub fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1100.), px(700.)), cx);
    lodestone_ui::offscreen::window(WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(900.), px(550.))),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(SharedString::from(APP_NAME)),
            appears_transparent: cfg!(any(target_os = "macos", target_os = "windows")),
            traffic_light_position: cfg!(target_os = "macos")
                .then(|| gpui::point(px(16.), px((TOP_BAR_HEIGHT - 14.0) / 2.0))),
        }),
        app_owns_titlebar_drag: cfg!(target_os = "macos"),
        app_id: Some("dev.lodestone.host".into()),
        ..Default::default()
    })
}
