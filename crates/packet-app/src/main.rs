// Debug builds keep the console for logs and panics.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod demo;
mod payload;
mod shell;
mod theme;
mod workspace;

use gpui::{App, AppContext, TaskExt, WindowBounds, WindowOptions, px, size};
use gpui_component::Root;
use shell::Shell;

fn main() {
    gpui_platform::application()
        .with_assets(gpui_kit_assets::Assets)
        .run(|cx| {
            gpui_component::init(cx);
            theme::init(cx);
            workspace::bind_keys(cx);
            shell::bind_keys(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            open_workspace(cx);
        });
}

fn open_workspace(cx: &mut App) {
    let demo = std::env::args_os().any(|arg| arg == "--demo");
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1440.), px(900.)), cx)),
        window_min_size: Some(size(px(640.), px(580.))),
        app_id: Some("Packet".into()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        window.set_window_title("Packet");
        let workspace = cx.new(|cx| Shell::new(demo, window, cx));
        let shell = workspace.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            shell
                .update(cx, |shell, cx| shell.close_window(window, cx))
                .is_err()
        });
        cx.new(|cx| Root::new(workspace, window, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}
