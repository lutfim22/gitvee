use std::rc::Rc;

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

enum DiffContent {
    Message(&'static str),
    Fixture(usize),
    Lines(Rc<Vec<DiffLine>>),
}

impl DiffContent {
    fn len(&self) -> usize {
        match self {
            Self::Message(_) => 0,
            Self::Fixture(count) => *count,
            Self::Lines(lines) => lines.len(),
        }
    }
}

pub(super) struct DiffView {
    title: String,
    comparison: String,
    content: Rc<DiffContent>,
    scroll: ViewportScroll,
}

impl DiffView {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            title: String::new(),
            comparison: String::new(),
            content: Rc::new(DiffContent::Message("Select a changed file.")),
            scroll: ViewportScroll::new(cx.focus_handle().tab_stop(true)),
        }
    }

    pub(super) fn set_comparison(&mut self, comparison: String) {
        self.comparison = comparison;
    }

    pub(super) fn show_fixture(&mut self, title: String, rows: usize, cx: &mut Context<Self>) {
        self.show(title, DiffContent::Fixture(rows), cx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn is_loading(&self) -> bool {
        matches!(*self.content, DiffContent::Message("Reading diff…"))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_message(
        &mut self,
        title: String,
        message: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.show(title, DiffContent::Message(message), cx);
    }

    pub(super) fn show_lines(
        &mut self,
        title: String,
        lines: Vec<DiffLine>,
        cx: &mut Context<Self>,
    ) {
        let content = if lines.is_empty() {
            DiffContent::Message(
                "No text changes to display. This can be a binary file or a metadata-only change.",
            )
        } else {
            DiffContent::Lines(Rc::new(lines))
        };
        self.show(title, content, cx);
    }

    fn show(&mut self, title: String, content: DiffContent, cx: &mut Context<Self>) {
        self.title = title;
        self.content = Rc::new(content);
        self.scroll.reset();
        cx.notify();
    }
}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.scroll.focus.clone()
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = self.content.clone();
        let count = content.len();
        let message = if let DiffContent::Message(message) = *content {
            Some(message)
        } else {
            None
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px_4()
                    .py_2()
                    .bg(rgb(0x18202a))
                    .border_b_1()
                    .border_color(rgb(0x293443))
                    .child(div().truncate().text_sm().child(self.title.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(0x9baec3))
                            .child(self.comparison.clone()),
                    )
                    .child(div().mt_1().text_sm().text_color(rgb(0x9baec3)).children(
                        (count > 0).then(|| format!("Unified diff · {} rows", group_digits(count))),
                    )),
            )
            .children(message.map(|text| div().p_4().text_sm().child(text)))
            .when(count > 0, |panel| {
                panel.child(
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
                                    uniform_list("diff-lines", count, move |range, _, _| {
                                        range
                                            .map(|index| {
                                                let line = match &*content {
                                                    DiffContent::Fixture(_) => {
                                                        synthetic_line(index)
                                                    }
                                                    DiffContent::Lines(lines) => {
                                                        lines[index].clone()
                                                    }
                                                    DiffContent::Message(_) => {
                                                        unreachable!("message has no rows")
                                                    }
                                                };
                                                render_line(line)
                                            })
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
            })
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
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pr_3()
                .truncate()
                .child(gpui::SharedString::from(line.text.into_owned())),
        )
}
