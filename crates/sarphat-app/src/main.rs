//! Sarphat desktop app: Burmese EPUB read-aloud and MP3 export (GPUI).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod controls;
mod i18n;
mod input;
#[cfg(target_os = "macos")]
mod macos;
mod media;
mod now_playing;
mod sheets;
mod theme;
mod views;
mod widgets;

use app::*;
use gpui::{
    px, size, App, AppContext, Application, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions,
};

fn bind_keys(cx: &mut App) {
    let ctx = Some("Sarphat && !TextInput");
    let any = Some("Sarphat");
    cx.bind_keys([
        KeyBinding::new("space", PlayPause, ctx),
        KeyBinding::new("right", NextSentence, ctx),
        KeyBinding::new("left", PrevSentence, ctx),
        KeyBinding::new("shift-right", NextParagraph, ctx),
        KeyBinding::new("shift-left", PrevParagraph, ctx),
        KeyBinding::new("secondary-right", NextChapter, ctx),
        KeyBinding::new("secondary-left", PrevChapter, ctx),
        KeyBinding::new("]", SpeedUp, ctx),
        KeyBinding::new("[", SpeedDown, ctx),
        KeyBinding::new("j", SkipBack, ctx),
        KeyBinding::new("l", SkipForward, ctx),
        KeyBinding::new("?", ShowShortcuts, ctx),
        KeyBinding::new("shift-/", ShowShortcuts, ctx),
        KeyBinding::new("escape", CloseSheet, ctx),
        KeyBinding::new("secondary-o", ImportBooks, any),
        KeyBinding::new("secondary-,", OpenSettings, any),
        KeyBinding::new("secondary-t", ToggleContents, any),
        KeyBinding::new("secondary-b", AddBookmark, any),
        KeyBinding::new("secondary-q", Quit, None),
    ]);
    input::bind_keys(cx);
}

fn main() {
    #[cfg(target_os = "macos")]
    macos::set_app_name();
    Application::new().with_assets(assets::Assets).run(|cx: &mut App| {
        if let Err(e) = cx.text_system().add_fonts(assets::fonts()) {
            eprintln!("fonts: {e}");
        }
        #[cfg(target_os = "macos")]
        macos::set_dock_icon();
        bind_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.set_menus(vec![Menu {
            name: "Sarphat".into(),
            items: vec![
                MenuItem::action("Import EPUB…", ImportBooks),
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::action("Keyboard Shortcuts", ShowShortcuts),
                MenuItem::separator(),
                MenuItem::action("Quit Sarphat", Quit),
            ],
        }]);
        let bounds = Bounds::centered(None, size(px(1100.), px(820.)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    // Our own top bars act as the title bar; the traffic lights sit
                    // centred in them (see `widgets::titlebar`).
                    titlebar: Some(TitlebarOptions {
                        title: Some("Sarphat".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(gpui::point(px(20.), px(23.))),
                    }),
                    window_min_size: Some(size(px(640.), px(480.))),
                    app_id: Some("app.myanmars.sarphat".into()),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| SarphatApp::new(window, cx)),
            )
            .expect("open window");
        window.update(cx, |app, window, _| window.focus(&app.focus)).ok();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
