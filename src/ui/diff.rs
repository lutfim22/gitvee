use gpui::{
    App, Context, Div, FocusHandle, Focusable, IntoElement, Render, Window, div, prelude::*, px,
    rgb, uniform_list,
};

use crate::editor::{Change, DiffLine, synthetic_line};

use super::{
    MONOSPACE_FONT, group_digits,
    viewport_scroll::{RAIL_WIDTH, ViewportScroll},
};

const ROW_HEIGHT: f32 = 24.0;
const NUMBER_WIDTH: f32 = 62.0;
const MARKER_WIDTH: f32 = 26.0;

pub(super) struct DiffView {
    row_count: usize,
    scroll: ViewportScroll,
}

impl DiffView {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self::with_rows(cx, crate::editor::DIFF_LINE_COUNT)
    }

    pub(super) fn with_rows(cx: &mut Context<Self>, row_count: usize) -> Self {
        Self {
            row_count,
            scroll: ViewportScroll::new(cx.focus_handle().tab_stop(true)),
        }
    }
    #[cfg(target_arch = "wasm32")]
    pub(super) fn show_fixture(&mut self, row_count: usize, cx: &mut Context<Self>) {
        self.row_count = row_count;
        self.scroll.reset();
        cx.notify();
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn back_to_top(&self, window: &mut Window) {
        self.scroll.back_to_top(window);
    }
}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.scroll.focus.clone()
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.row_count == 0 {
            return div().size_full().p_6().child("No changes to show.");
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px_6()
                    .py_4()
                    .bg(rgb(0x18202a))
                    .border_b_1()
                    .border_color(rgb(0x293443))
                    .child(div().text_xl().child("viewport.toml"))
                    .child(
                        div()
                            .mt_1()
                            .text_sm()
                            .text_color(rgb(0x9baec3))
                            .child(format!(
                                "Synthetic diff · {} rows",
                                group_digits(self.row_count)
                            )),
                    ),
            )
            .child(
                self.scroll
                    .viewport("diff-viewport", "Unified diff", ROW_HEIGHT)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h_8()
                            .flex_shrink_0()
                            .pr(px(RAIL_WIDTH))
                            .border_b_1()
                            .border_color(rgb(0x293443))
                            .text_xs()
                            .text_color(rgb(0x9baec3))
                            .child(gutter("Old"))
                            .child(gutter("New"))
                            .child(div().pl(px(MARKER_WIDTH)).child("Content")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(
                                uniform_list("diff-lines", self.row_count, |range, _, _| {
                                    range
                                        .map(|index| render_line(synthetic_line(index)))
                                        .collect()
                                })
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .track_scroll(&self.scroll.list),
                            )
                            .child(self.scroll.rail(ROW_HEIGHT)),
                    ),
            )
    }
}

fn gutter(text: impl IntoElement) -> Div {
    div()
        .w(px(NUMBER_WIDTH))
        .flex_shrink_0()
        .pr_3()
        .text_right()
        .text_color(rgb(0x9baec3))
        .child(text)
}

fn render_line(line: DiffLine) -> Div {
    let (marker, foreground, background) = match line.change {
        Change::Context => ("", 0xd4dfed, 0x11161d),
        Change::Removed => ("−", 0xffb6ba, 0x38232b),
        Change::Added => ("+", 0xb2edc9, 0x193128),
    };

    div()
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .bg(rgb(background))
        .text_color(rgb(foreground))
        .font_family(MONOSPACE_FONT)
        .text_sm()
        .child(gutter(
            line.old
                .map(|number| number.to_string())
                .unwrap_or_default(),
        ))
        .child(gutter(
            line.new
                .map(|number| number.to_string())
                .unwrap_or_default(),
        ))
        .child(
            div()
                .w(px(MARKER_WIDTH))
                .flex_shrink_0()
                .border_l_1()
                .border_color(rgb(0x293443))
                .pl_2()
                .child(marker),
        )
        .child(div().flex_1().min_w_0().pr_3().truncate().child(line.text))
}
