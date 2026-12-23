#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{
    App, Bounds, Context, IntoElement, Pixels, QuitMode, Render, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};

const APP_TITLE: &str = "GitVee";

struct SpikeView;

impl Render for SpikeView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x171b22))
            .text_color(rgb(0xe8edf4))
            .text_xl()
            .child(APP_TITLE)
    }
}

fn window_options(bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(APP_TITLE.into()),
            ..Default::default()
        }),
        is_resizable: true,
        ..Default::default()
    }
}

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(640.0), px(400.0)), cx);
            let opening = cx.open_window(window_options(bounds), |_, cx| cx.new(|_| SpikeView));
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
    fn spike_opens_as_a_resizable_window() {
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
