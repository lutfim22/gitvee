#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod application;
mod domain;
mod editor;
mod git;
mod graph;
mod settings;
mod ui;

use gpui::{
    App, AppContext, Bounds, Pixels, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};
use ui::WorkspaceView;

const APP_TITLE: &str = "GitVee";

fn window_options(bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(APP_TITLE.into()),
            ..Default::default()
        }),
        is_resizable: true,
        window_min_size: Some(size(px(560.0), px(300.0))),
        ..Default::default()
    }
}

fn main() {
    if let Some(code) = git::rebase::dispatch() {
        std::process::exit(code);
    }
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(900.0), px(620.0)), cx);
            let opening = cx.open_window(window_options(bounds), |window, cx| {
                cx.new(|cx| WorkspaceView::new(window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(error) = opening.await {
                    eprintln!("Failed to open the GitVee window: {error:#}");
                    std::process::exit(1);
                }
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    #[test]
    fn window_options_request_a_visible_resizable_window() {
        let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(640.0), px(400.0)));
        let options = window_options(bounds);

        assert!(options.show);
        assert!(options.is_resizable);
        assert!(matches!(
            options.window_bounds,
            Some(WindowBounds::Windowed(actual)) if actual == bounds
        ));
        assert_eq!(
            options
                .titlebar
                .and_then(|titlebar| titlebar.title)
                .as_deref(),
            Some(APP_TITLE)
        );
    }
}
