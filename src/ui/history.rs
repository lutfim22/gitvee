use std::{borrow::Cow, rc::Rc};

use gpui::{
    AnyElement, Context, Div, IntoElement, PathBuilder, Render, Rgba, SharedString, Window, canvas,
    div, point, prelude::*, px, rgb, uniform_list,
};

use crate::graph::{History, Row, Segment, synthetic_commits};

#[cfg(not(target_arch = "wasm32"))]
use crate::{application::LocalHistory, git::MetadataError};

use super::{
    MONOSPACE_FONT, group_digits,
    viewport_scroll::{RAIL_WIDTH, ViewportScroll},
};

const BACKGROUND: u32 = 0x11161d;
const PANEL: u32 = 0x18202a;
const DIVIDER: u32 = 0x293443;
const TEXT: u32 = 0xeaf0f8;
const SECONDARY: u32 = 0x9baec3;
const LANE_COLORS: [u32; 5] = [0x79b8ff, 0xe6a977, 0x85d5ab, 0xc6a6f8, 0xf79db7];
const ROW_HEIGHT: f32 = 40.0;
const LANE_WIDTH: f32 = 38.0;
const GRAPH_PADDING: f32 = 14.0;
const BRANCH_CORNER_RADIUS: f32 = 8.0;
const ID_WIDTH: f32 = 106.0;
const AUTHOR_WIDTH: f32 = 156.0;

pub(crate) struct HistoryView {
    history: Option<Result<Rc<History>, &'static str>>,
    local: bool,
    truncated: bool,
    scroll: ViewportScroll,
}

impl HistoryView {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let layout = cx
            .background_executor()
            .spawn(async { layout_fixture(crate::graph::COMMIT_COUNT) });
        cx.spawn(async move |view, cx| {
            let result = layout.await;
            // Closing the window drops the view, even if the fixture has not finished.
            let _ = view.update(cx, |view, cx| {
                if !view.local {
                    view.history = Some(result.map(Rc::new));
                    cx.notify();
                }
            });
        })
        .detach();
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);
        Self {
            history: None,
            local: false,
            truncated: false,
            scroll: ViewportScroll::new(focus),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_local(
        &mut self,
        result: Result<LocalHistory, MetadataError>,
        cx: &mut Context<Self>,
    ) {
        self.local = true;
        self.truncated = result.as_ref().is_ok_and(|history| history.truncated);
        self.history = Some(result.map(|history| Rc::new(history.graph)).map_err(
            |error| match error {
                MetadataError::OutputLimit => "Git history exceeds the preview size limit.",
                _ => "Could not read commit history. Reopen the repository to try again.",
            },
        ));
        self.scroll.reset();
        cx.notify();
    }
    #[cfg(target_arch = "wasm32")]
    pub(super) fn fixture(window: &mut Window, cx: &mut Context<Self>, count: usize) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);
        Self {
            history: Some(layout_fixture(count).map(Rc::new)),
            local: false,
            truncated: false,
            scroll: ViewportScroll::new(focus),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn show_fixture(&mut self, count: usize, cx: &mut Context<Self>) {
        self.history = Some(layout_fixture(count).map(Rc::new));
        self.scroll.reset();
        cx.notify();
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn back_to_top(&self, window: &mut Window) {
        self.scroll.back_to_top(window);
    }
}

fn layout_fixture(count: usize) -> Result<History, &'static str> {
    History::layout(synthetic_commits(count)).map_err(|_| "Could not lay out the fixture.")
}

impl gpui::Focusable for HistoryView {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.scroll.focus.clone()
    }
}

impl Render for HistoryView {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let compact = cfg!(target_arch = "wasm32") && window.viewport_size().width < px(560.0);
        let subtitle = match &self.history {
            Some(Ok(history)) if self.local => {
                let scope = if self.truncated {
                    "HEAD · First"
                } else {
                    "HEAD ·"
                };
                format!("{scope} {} commits", group_digits(history.len()))
            }
            Some(Ok(history)) => format!(
                "Synthetic history  ·  {} commits",
                group_digits(history.len())
            ),
            Some(Err(_)) => "History unavailable".into(),
            None => "Building synthetic history…".into(),
        };

        let content = match &self.history {
            Some(Ok(history)) if history.len() == 0 => div()
                .p_6()
                .child(if self.local {
                    "This checkout has no commits yet."
                } else {
                    "No commits yet."
                })
                .into_any_element(),
            Some(Ok(history)) => render_history(Rc::clone(history), &self.scroll, compact),
            Some(Err(message)) => div().p_6().child(*message).into_any_element(),
            None => div().into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .child(
                div()
                    .px_6()
                    .py_4()
                    .bg(rgb(PANEL))
                    .border_b_1()
                    .border_color(rgb(DIVIDER))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Commit history"),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_sm()
                            .text_color(rgb(SECONDARY))
                            .child(subtitle),
                    ),
            )
            .child(content)
    }
}

fn render_history(history: Rc<History>, scroll: &ViewportScroll, compact: bool) -> AnyElement {
    let graph_width = px(GRAPH_PADDING * 2.0 + LANE_WIDTH * history.lane_count() as f32);
    let author_width = if compact { 0.0 } else { AUTHOR_WIDTH };
    scroll
        .viewport("history-viewport", "Commit history", ROW_HEIGHT)
        .overflow_x_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .size_full()
                .min_w(graph_width + px(ID_WIDTH + author_width + RAIL_WIDTH + 120.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h_8()
                        .flex_shrink_0()
                        .border_b_1()
                        .border_color(rgb(DIVIDER))
                        .text_xs()
                        .text_color(rgb(SECONDARY))
                        .child(div().w(graph_width).pl_4().child("Graph"))
                        .child(div().w(px(ID_WIDTH)).child("Commit"))
                        .child(div().flex_1().child("Subject"))
                        .when(!compact, |header| {
                            header.child(div().w(px(AUTHOR_WIDTH + RAIL_WIDTH)).child("Author"))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            uniform_list("commit-history", history.len(), move |range, _, _| {
                                // GPUI requests its measured row or the visible range and clips the paint bounds.
                                let start = range.start;
                                history
                                    .rows_in(range)
                                    .iter()
                                    .enumerate()
                                    .map(|(offset, row)| {
                                        render_row(
                                            row,
                                            history.segments(row).to_vec(),
                                            graph_width,
                                            start + offset,
                                            compact,
                                        )
                                    })
                                    .collect()
                            })
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .track_scroll(&scroll.list),
                        )
                        .child(scroll.rail(ROW_HEIGHT)),
                ),
        )
        .into_any_element()
}

fn render_row(
    row: &Row,
    segments: Vec<Segment>,
    graph_width: gpui::Pixels,
    index: usize,
    compact: bool,
) -> Div {
    let commit = &row.commit;
    let is_merge = commit.parents.len() > 1;
    let at_boundary = segments
        .iter()
        .any(|edge| matches!(edge, Segment::Boundary { .. }));

    div()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex()
        .items_center()
        .bg(rgb(if index.is_multiple_of(2) {
            0x151c24
        } else {
            BACKGROUND
        }))
        .text_sm()
        .child(
            div()
                .relative()
                .w(graph_width)
                .h_full()
                .flex_shrink_0()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            for segment in &segments {
                                paint_segment(window, bounds, *segment);
                            }
                        },
                    )
                    .size_full(),
                )
                .child(commit_node(
                    row.lane,
                    is_merge,
                    display_text(commit.author.initials.clone()),
                )),
        )
        .child(
            div()
                .w(px(ID_WIDTH))
                .flex_shrink_0()
                .font_family(MONOSPACE_FONT)
                .text_xs()
                .text_color(rgb(SECONDARY))
                .child(
                    commit
                        .short_id
                        .clone()
                        .unwrap_or_else(|| format!("{:06x}", commit.id)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w_0()
                .gap_2()
                .pr_3()
                .when(is_merge, |subject| subject.child(history_badge("Merge")))
                .when(at_boundary, |subject| {
                    subject.child(history_badge("Boundary"))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(display_text(commit.subject.clone())),
                ),
        )
        .when(!compact, |row| {
            row.child(
                div()
                    .w(px(AUTHOR_WIDTH))
                    .flex_shrink_0()
                    .truncate()
                    .text_color(rgb(SECONDARY))
                    .child(display_text(commit.author.name.clone())),
            )
        })
}

fn display_text(text: Cow<'static, str>) -> SharedString {
    match text {
        Cow::Borrowed(text) => text.into(),
        Cow::Owned(text) => text.into(),
    }
}

fn history_badge(label: &'static str) -> Div {
    div()
        .flex_shrink_0()
        .rounded_sm()
        .bg(rgb(0x263448))
        .text_color(rgb(0xc8ddf6))
        .text_xs()
        .px_2()
        .child(label)
}

fn commit_node(lane: usize, is_merge: bool, initials: SharedString) -> Div {
    let accent = lane_color(lane);
    let diameter = if is_merge { 14.0 } else { 26.0 };
    div()
        .absolute()
        .left(px(lane_center(lane) - diameter / 2.0))
        .top(px((ROW_HEIGHT - diameter) / 2.0))
        .size(px(diameter))
        .rounded_full()
        .border_1()
        .border_color(accent)
        .bg(rgb(PANEL))
        .text_color(accent)
        .text_xs()
        .flex()
        .items_center()
        .justify_center()
        .when(is_merge, |node| {
            node.child(div().size(px(8.0)).rounded_full().bg(accent))
        })
        .when(!is_merge, |node| node.child(initials))
}

fn paint_segment(window: &mut Window, bounds: gpui::Bounds<gpui::Pixels>, segment: Segment) {
    let (from, to, start, end, dashed) = match segment {
        Segment::Through { lane } => (lane, lane, 0.0, 1.0, false),
        Segment::Incoming { lane } => (lane, lane, 0.0, 0.5, false),
        Segment::Parent { from, to } => (from, to, 0.5, 1.0, false),
        Segment::Join { junction, branch } => (junction, branch, 0.5, 0.0, false),
        Segment::Boundary { from, to } => (from, to, 0.5, 0.9, true),
    };
    let origin = bounds.origin + point(px(lane_center(from)), bounds.size.height * start);
    let target = bounds.origin + point(px(lane_center(to)), bounds.size.height * end);
    let mut path = PathBuilder::stroke(px(1.5));
    if dashed {
        path = path.dash_array(&[px(3.0), px(3.0)]);
    }
    path.move_to(origin);
    if from != to {
        // The bend is anchored at the junction. A pending incoming branch turns up.
        let vertical = target.y - origin.y;
        let radius = px(BRANCH_CORNER_RADIUS)
            .min(px(LANE_WIDTH * from.abs_diff(to) as f32))
            .min(if end < start { -vertical } else { vertical });
        let horizontal = if to > from { radius } else { -radius };
        let vertical = if end < start { -radius } else { radius };
        path.line_to(point(target.x - horizontal, origin.y));
        path.curve_to(
            point(target.x, origin.y + vertical),
            point(target.x, origin.y),
        );
    }
    path.line_to(target);
    if let Ok(path) = path.build() {
        window.paint_path(path, lane_color(to));
    }
}

fn lane_center(lane: usize) -> f32 {
    GRAPH_PADDING + LANE_WIDTH * (lane as f32 + 0.5)
}

fn lane_color(lane: usize) -> Rgba {
    rgb(LANE_COLORS[lane % LANE_COLORS.len()])
}
