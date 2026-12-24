#![cfg_attr(target_arch = "wasm32", no_main)]

#[cfg(target_arch = "wasm32")]
mod domain;
#[cfg(target_arch = "wasm32")]
mod editor;
#[cfg(target_arch = "wasm32")]
mod graph;
#[cfg(target_arch = "wasm32")]
mod ui;

#[cfg(target_arch = "wasm32")]
use gpui::{AppContext, WindowOptions};
#[cfg(target_arch = "wasm32")]
use std::borrow::Cow;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = gitveePreviewReady)]
    fn preview_ready();

    #[wasm_bindgen(js_namespace = window, js_name = gitveePreviewFailed)]
    fn preview_failed(message: &str);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(|cx| {
        if cx
            .text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../preview/fonts/IBMPlexSans-Regular.ttf")),
                Cow::Borrowed(include_bytes!("../preview/fonts/Lilex-Regular.ttf")),
            ])
            .is_err()
        {
            preview_failed("Could not load the preview fonts.");
            return;
        }

        let opening = cx.open_window(WindowOptions::default(), |window, cx| {
            window.on_next_frame(|_, _| preview_ready());
            cx.new(|cx| ui::WorkspaceView::new(window, cx))
        });
        cx.spawn(async move |_| {
            if opening.await.is_err() {
                preview_failed("Could not open the GPUI preview.");
            }
        })
        .detach();
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("Build the web preview for wasm32-unknown-unknown. See docs/WEB_PREVIEW.md.");
    std::process::exit(1);
}
