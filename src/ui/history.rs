use std::{borrow::Cow, cell::Cell, collections::HashMap, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, IntoElement, PathBuilder, Pixels, Render, Rgba, Role,
    ScrollHandle, SharedString, WeakEntity, Window, canvas, div, point, prelude::*, px, rgb,
    uniform_list,
};

use crate::{
    domain::{
        Reference, ReferenceKind, References,
        graph_refs::{self, CommitRefs, STASH_COLOR},
    },
    graph::{Commit, History, Row, Segment, Trace},
};

#[cfg(not(target_arch = "wasm32"))]
use crate::{application::LocalHistory, git::MetadataError};

use super::{
    MONOSPACE_FONT, group_digits,
    splitter::{Axis, resize_handle},
    viewport_scroll::{RAIL_WIDTH, ViewportScroll},
};

const BACKGROUND: u32 = 0x11161d;
const PANEL: u32 = 0x18202a;
const DIVIDER: u32 = 0x293443;
const TEXT: u32 = 0xeaf0f8;
const SECONDARY: u32 = 0x9baec3;
pub(super) const CHECKOUT_SCOPE: &str = "All branches";
const LANE_COLORS: [u32; STASH_COLOR as usize + 1] = [
    0xf17979, 0x79b8ff, 0xe8ad72, 0x7fd69d, 0xc6a6f8, 0xf79db7, 0x65d6d2, 0xe8d76e, 0x9cbbc8,
    0xb6cf80, 0xa8bad5,
];
const ROW_HEIGHT: f32 = 40.0;
const LANE_WIDTH: f32 = 38.0;
const GRAPH_PADDING: f32 = 14.0;
const BRANCH_CORNER_RADIUS: f32 = 8.0;
const ID_WIDTH: f32 = 106.0;
const AUTHOR_WIDTH: f32 = 156.0;

type ReferenceLabels = Arc<HashMap<String, CommitRefs>>;

pub(super) struct WorkingTreeSelected;
impl EventEmitter<WorkingTreeSelected> for HistoryView {}

pub(super) struct CommitSelected(pub(super) Commit, pub(super) bool);
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct MoreHistory;
#[cfg(not(target_arch = "wasm32"))]
impl EventEmitter<MoreHistory> for HistoryView {}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct HistoryState {
    history: Option<Result<Arc<History>, &'static str>>,
    reference_labels: ReferenceLabels,
    truncated: bool,
    selected: Option<usize>,
    working_tree: usize,
    scroll: ViewportScroll,
    horizontal_scroll: ScrollHandle,
    scope: String,
}

impl EventEmitter<CommitSelected> for HistoryView {}

pub(crate) struct HistoryView {
    open_refs: Option<String>,
    selected: Option<usize>,
    working_tree: usize,
    history: Option<Result<Arc<History>, &'static str>>,
    reference_labels: ReferenceLabels,
    local: bool,
    scope: String,
    #[cfg(not(target_arch = "wasm32"))]
    paging: bool,
    truncated: bool,
    scroll: ViewportScroll,
    horizontal_scroll: ScrollHandle,
    column_widths: [Option<Pixels>; 5],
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
                    view.history = Some(result.map(Arc::new));
                    cx.notify();
                }
            });
        })
        .detach();
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);
        Self {
            selected: None,
            working_tree: 0,
            open_refs: None,
            reference_labels: Arc::default(),
            history: None,
            local: false,
            scope: CHECKOUT_SCOPE.into(),
            #[cfg(not(target_arch = "wasm32"))]
            paging: false,
            truncated: false,
            scroll: ViewportScroll::new(focus),
            horizontal_scroll: ScrollHandle::new(),
            column_widths: [None; 5],
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_local(
        &mut self,
        result: Result<LocalHistory, MetadataError>,
        scope: String,
        keep_position: bool,
        cx: &mut Context<Self>,
    ) {
        if !keep_position {
            self.selected = None;
            self.scroll.reset();
            self.horizontal_scroll = ScrollHandle::new();
        }
        self.paging = false;
        self.local = true;
        self.scope = scope;
        self.truncated = result.as_ref().is_ok_and(|history| history.truncated);
        self.replace_history(
            result
                .map(|history| history.graph)
                .map_err(|error| match error {
                    MetadataError::OutputLimit => "Git history exceeds the preview size limit.",
                    _ => "Could not read commit history. Reopen the repository to try again.",
                }),
            keep_position,
        );
        cx.notify();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn set_paging(&mut self, paging: bool, cx: &mut Context<Self>) {
        self.paging = paging;
        cx.notify();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn snapshot(&self) -> HistoryState {
        HistoryState {
            history: self.history.clone(),
            reference_labels: self.reference_labels.clone(),
            truncated: self.truncated,
            selected: self.selected,
            working_tree: self.working_tree,
            scroll: self.scroll.clone(),
            horizontal_scroll: self.horizontal_scroll.clone(),
            scope: self.scope.clone(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn restore(&mut self, state: HistoryState, cx: &mut Context<Self>) {
        self.open_refs = None;
        self.history = state.history;
        self.reference_labels = state.reference_labels;
        self.local = true;
        self.truncated = state.truncated;
        self.selected = state.selected;
        self.working_tree = state.working_tree;
        self.scroll = state.scroll;
        self.horizontal_scroll = state.horizontal_scroll;
        self.scope = state.scope;
        self.paging = false;
        cx.notify();
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn fixture(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);
        Self {
            selected: None,
            working_tree: 0,
            open_refs: None,
            reference_labels: Arc::default(),
            history: None,
            local: false,
            scope: CHECKOUT_SCOPE.into(),
            #[cfg(not(target_arch = "wasm32"))]
            paging: false,
            truncated: false,
            scroll: ViewportScroll::new(focus),
            horizontal_scroll: ScrollHandle::new(),
            column_widths: [None; 5],
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn show_fixture(
        &mut self,
        graph: Arc<History>,
        keep_position: bool,
        cx: &mut Context<Self>,
    ) {
        if !keep_position {
            self.selected = None;
            self.working_tree = 0;
            self.scroll.reset();
            self.horizontal_scroll = ScrollHandle::new();
        }
        self.replace_history(Ok(graph), keep_position);
        cx.notify();
    }

    pub(super) fn set_working_tree(&mut self, count: usize, cx: &mut Context<Self>) {
        let before = self.leading_rows();
        let old_index = self.wip_index();
        self.working_tree = count;
        let after = self.leading_rows();
        if before != after {
            let index = if before > 0 {
                old_index
            } else {
                self.wip_index()
            };
            let offset = self.scroll.list.0.borrow().base_handle.offset().y;
            if -offset >= px(index as f32 * ROW_HEIGHT) {
                self.shift_scroll(after as f32 - before as f32);
            }
        }
        cx.notify();
    }

    fn leading_rows(&self) -> usize {
        usize::from(
            self.history
                .as_ref()
                .and_then(|graph| graph.as_ref().ok())
                .is_some_and(|graph| self.wip_position(graph).is_some()),
        )
    }

    fn wip_position(&self, history: &History) -> Option<usize> {
        if self.working_tree == 0 || self.scope != CHECKOUT_SCOPE {
            return None;
        }
        history
            .checkout_row()
            .or_else(|| (history.len() == 0).then_some(0))
    }

    fn wip_index(&self) -> usize {
        self.history
            .as_ref()
            .and_then(|graph| graph.as_ref().ok())
            .and_then(|graph| self.wip_position(graph))
            .unwrap_or(0)
    }

    fn display_index(&self, index: usize) -> usize {
        index + usize::from(self.leading_rows() > 0 && index >= self.wip_index())
    }

    pub(super) fn has_selection(&self) -> bool {
        self.selected.is_some()
    }

    fn replace_history(
        &mut self,
        replacement: Result<Arc<History>, &'static str>,
        keep_position: bool,
    ) {
        if keep_position && let (Some(Ok(old)), Ok(new)) = (&self.history, &replacement) {
            let old_rows = old.rows_in(0..old.len());
            let new_rows = new.rows_in(0..new.len());
            let position = |index| {
                let row: &Row = old_rows.get(index)?;
                new_rows.iter().position(|candidate| match &row.commit.oid {
                    Some(oid) => candidate.commit.oid.as_ref() == Some(oid),
                    None => candidate.commit.id == row.commit.id,
                })
            };
            self.selected = self.selected.and_then(position);
            let offset = self.scroll.list.0.borrow().base_handle.offset().y;
            let display = (-f32::from(offset) / ROW_HEIGHT).max(0.) as usize;
            let old_wip = self.wip_position(old);
            let new_wip = self.wip_position(new);
            let index = display - usize::from(old_wip.is_some_and(|wip| display > wip));
            let replacement = if old_wip == Some(display) && new_wip.is_some() {
                new_wip
            } else {
                position(index)
                    .map(|index| index + usize::from(new_wip.is_some_and(|wip| index >= wip)))
            };
            if let Some(replacement) = replacement {
                self.shift_scroll(replacement as f32 - display as f32);
            }
        } else {
            self.selected = None;
        }
        self.history = Some(replacement);
    }

    fn shift_scroll(&self, rows: f32) {
        let state = self.scroll.list.0.borrow();
        let mut offset = state.base_handle.offset();
        // Keep the latest row visible at the top. Below it, preserve the same commit.
        if offset.y < px(0.) && rows != 0. {
            offset.y = (offset.y - px(rows * ROW_HEIGHT)).min(px(0.));
            state.base_handle.set_offset(offset);
        }
    }

    pub(super) fn back_to_top(&self, window: &mut Window) {
        self.scroll.back_to_top(window);
    }

    pub(super) fn show_reference_labels(
        &mut self,
        references: Option<&References>,
        detached_head: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.reference_labels = Arc::new(graph_refs::group(references, detached_head));
        self.open_refs = None;
        cx.notify();
    }

    pub(super) fn reveal(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(Ok(history)) = &self.history else {
            return false;
        };
        let index =
            history
                .rows_in(0..history.len())
                .iter()
                .position(|row| match &row.commit.oid {
                    Some(oid) => oid == id,
                    None => usize::from_str_radix(id, 16).ok() == Some(row.commit.id),
                });
        if let Some(index) = index {
            self.scroll
                .list
                .scroll_to_item(self.display_index(index), gpui::ScrollStrategy::Center);
            self.select(index, false, cx);
        }
        index.is_some()
    }

    fn keyboard_select(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(Ok(history)) = &self.history else {
            return false;
        };
        if history.len() == 0 {
            return false;
        }
        let current = self.selected.unwrap_or(0);
        let (index, open) = match key {
            "up" => (current.saturating_sub(1), false),
            "down" => (
                (current + usize::from(self.selected.is_some())).min(history.len() - 1),
                false,
            ),
            "enter" => (current, true),
            _ => return false,
        };
        self.scroll
            .list
            .scroll_to_item(self.display_index(index), gpui::ScrollStrategy::Top);
        self.select(index, open, cx);
        true
    }

    fn select(&mut self, index: usize, open: bool, cx: &mut Context<Self>) {
        let Some(Ok(history)) = &self.history else {
            return;
        };
        let Some(row) = history.rows_in(index..index + 1).first() else {
            return;
        };
        self.selected = Some(index);
        cx.emit(CommitSelected(row.commit.clone(), open));
        cx.notify();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn layout_fixture(count: usize) -> Result<History, &'static str> {
    History::layout(crate::graph::synthetic_commits(count))
        .map_err(|_| "Could not lay out the fixture.")
}

impl gpui::Focusable for HistoryView {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.scroll.focus.clone()
    }
}

impl Render for HistoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(1430.0);
        let subtitle = match &self.history {
            Some(Ok(history)) if self.local => {
                let prefix = if self.truncated { "First " } else { "" };
                format!(
                    "{} · {prefix}{} commits",
                    self.scope,
                    group_digits(history.commit_count())
                )
            }
            Some(Ok(history)) => format!(
                "Synthetic history  ·  {} commits",
                group_digits(history.commit_count())
            ),
            Some(Err(_)) => "History unavailable".into(),
            None => "Building synthetic history…".into(),
        };

        let working_tree = if self.leading_rows() > 0 {
            self.working_tree
        } else {
            0
        };
        let content = match &self.history {
            Some(Ok(history)) if history.len() == 0 && working_tree == 0 => div()
                .p_6()
                .child(if self.local {
                    "This checkout has no commits yet."
                } else {
                    "No commits yet."
                })
                .into_any_element(),
            Some(Ok(history)) => render_history(
                self,
                Arc::clone(history),
                (compact, window.viewport_size().width < px(550.)),
                cx,
                (working_tree, self.wip_index()),
            ),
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
            .children({
                #[cfg(not(target_arch = "wasm32"))]
                let control = self.truncated.then(|| {
                    let limit_reached = self
                        .history
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .is_some_and(|history| history.len() >= crate::git::MAX_HISTORY_ROWS);
                    if self.paging || limit_reached {
                        div()
                            .id("history-page-status")
                            .px_4()
                            .py_1()
                            .text_xs()
                            .child(if limit_reached {
                                "History preview limit reached"
                            } else {
                                "Loading more commits…"
                            })
                    } else {
                        super::control("more-history", "Load more")
                            .mx_4()
                            .my_1()
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(MoreHistory)))
                    }
                });
                #[cfg(target_arch = "wasm32")]
                let control: Option<gpui::Stateful<Div>> = None;
                control
            })
            .children(self.open_refs.as_ref().and_then(|oid| {
                self.reference_labels.get(oid)?;
                let index = self.reference_labels.clone();
                let oid = oid.clone();
                let count = index[&oid].refs.len();
                Some(
                    div()
                        .px_4()
                        .py_1()
                        .flex_shrink_0()
                        .bg(rgb(PANEL))
                        .border_b_1()
                        .border_color(rgb(DIVIDER))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_sm().child("References on this commit"))
                                .child(super::control("close-graph-refs", "Close").on_click(
                                    cx.listener(|view, _, window, cx| {
                                        view.open_refs = None;
                                        view.scroll.focus.focus(window, cx);
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            uniform_list("graph-ref-list", count, move |range, _, _| {
                                index[&oid].refs[range]
                                    .iter()
                                    .map(|reference| {
                                        div()
                                            .flex()
                                            .items_center()
                                            .h(px(28.))
                                            .gap_2()
                                            .child(ref_icon(reference))
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_sm()
                                                    .child(reference.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(SECONDARY))
                                                    .child(ref_description(reference)),
                                            )
                                    })
                                    .collect()
                            })
                            .h(px(count.min(5) as f32 * 28.)),
                        ),
                )
            }))
            .child(content)
    }
}

#[derive(Clone, Copy)]
enum Column {
    References,
    Graph,
    Commit,
    Subject,
    Author,
}

#[derive(Clone, Copy)]
struct HistoryColumns {
    refs_width: Pixels,
    graph_width: Pixels,
    id_width: Pixels,
    subject_width: Option<Pixels>,
    author_width: Pixels,
}

fn subject_cell(cell: Div, width: Option<Pixels>) -> Div {
    match width {
        Some(width) => cell.w(width).flex_shrink_0(),
        None => cell.flex_1(),
    }
}

fn column_header(
    column: Column,
    width: Option<Pixels>,
    minimum: Pixels,
    cx: &Context<HistoryView>,
) -> Div {
    let (id, title, label, max) = match column {
        Column::References => ("refs-column", "Refs", "Resize refs column", 360.),
        Column::Graph => ("graph-column", "Graph", "Resize graph column", 640.),
        Column::Commit => ("commit-column", "Commit", "Resize commit column", 240.),
        Column::Subject => ("subject-column", "Subject", "Resize subject column", 1200.),
        Column::Author => ("author-column", "Author", "Resize author column", 360.),
    };
    let measured = Rc::new(Cell::new(width.unwrap_or(minimum)));
    subject_cell(
        div()
            .relative()
            .h_full()
            .flex()
            .items_center()
            .px_2()
            .min_w(minimum)
            .child(title),
        width,
    )
    .child(
        canvas(
            {
                let measured = measured.clone();
                move |bounds, _, _| measured.set(bounds.size.width)
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
    .child(
        resize_handle(
            id,
            label,
            Axis::Horizontal,
            move || measured.get(),
            cx,
            move |view, width, cx| {
                view.column_widths[column as usize] =
                    Some(width.clamp(minimum, minimum.max(px(max))));
                cx.notify();
            },
        )
        .absolute()
        .right_0()
        .top_0(),
    )
}

fn incoming_lane(segment: &Segment) -> Option<usize> {
    match *segment {
        Segment::Through { lane } | Segment::Incoming { lane } => Some(lane),
        Segment::Join { branch, .. } => Some(branch),
        _ => None,
    }
}

fn render_history(
    history_view: &HistoryView,
    history: Arc<History>,
    (compact, narrow): (bool, bool),
    cx: &Context<HistoryView>,
    (working_tree, wip_index): (usize, usize),
) -> AnyElement {
    let graph_floor = px(GRAPH_PADDING * 2.0 + LANE_WIDTH * history.lane_count().max(1) as f32);
    let widths = history_view.column_widths;
    let reference_labels = history_view.reference_labels.clone();
    let selected = history_view.selected;
    let scroll = &history_view.scroll;
    let width = |column: Column, default| widths[column as usize].unwrap_or(px(default));
    let subject_floor = px(if narrow { 85. } else { 120. });
    let columns = HistoryColumns {
        refs_width: width(Column::References, if narrow { 108. } else { 157. }),
        graph_width: width(Column::Graph, 0.).max(graph_floor),
        id_width: if narrow {
            px(0.)
        } else {
            width(Column::Commit, ID_WIDTH)
        },
        subject_width: widths[Column::Subject as usize].map(|width| width.max(subject_floor)),
        author_width: if compact {
            px(0.)
        } else {
            width(Column::Author, AUTHOR_WIDTH)
        },
    };
    let view = cx.weak_entity();
    scroll
        .viewport("history-viewport", "Commit history", ROW_HEIGHT)
        .overflow_x_scroll()
        .track_scroll(&history_view.horizontal_scroll)
        .on_key_down({
            let view = view.clone();
            move |event, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let handled = view.update(cx, |history, cx| {
                    history.keyboard_select(&event.keystroke.key, cx)
                });
                if matches!(handled, Ok(true)) {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
        })
        .child(
            div()
                .flex()
                .flex_col()
                .size_full()
                .min_w(
                    columns.refs_width
                        + columns.graph_width
                        + columns.id_width
                        + columns.subject_width.unwrap_or(subject_floor)
                        + columns.author_width
                        + px(RAIL_WIDTH),
                )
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
                        .child(column_header(
                            Column::References,
                            Some(columns.refs_width),
                            px(72.),
                            cx,
                        ))
                        .child(column_header(
                            Column::Graph,
                            Some(columns.graph_width),
                            graph_floor,
                            cx,
                        ))
                        .when(!narrow, |header| {
                            header.child(column_header(
                                Column::Commit,
                                Some(columns.id_width),
                                px(62.),
                                cx,
                            ))
                        })
                        .child(column_header(
                            Column::Subject,
                            columns.subject_width,
                            subject_floor,
                            cx,
                        ))
                        .when(!compact, |header| {
                            header.child(column_header(
                                Column::Author,
                                Some(columns.author_width),
                                px(72.),
                                cx,
                            ))
                        })
                        .child(div().w(px(RAIL_WIDTH)).flex_shrink_0()),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            uniform_list(
                                "commit-history",
                                history.len() + usize::from(working_tree > 0),
                                move |range, _, _| {
                                    let shift = usize::from(working_tree > 0);
                                    range
                                        .map(|display_index| {
                                            if shift > 0 && display_index == wip_index {
                                                let head_lane = history
                                                    .rows_in(wip_index..wip_index + 1)
                                                    .first();
                                                return render_working_tree(
                                                    columns,
                                                    head_lane.map(|head| (head.lane, head.accent)),
                                                    head_lane
                                                        .map(|head| {
                                                            history
                                                                .styled_segments(head)
                                                                .filter_map(|(segment, trace)| {
                                                                    Some((
                                                                        incoming_lane(&segment)?,
                                                                        trace,
                                                                    ))
                                                                })
                                                                .collect()
                                                        })
                                                        .unwrap_or_default(),
                                                    working_tree,
                                                    view.clone(),
                                                );
                                            }
                                            let index = display_index
                                                - usize::from(
                                                    shift > 0 && display_index > wip_index,
                                                );
                                            let row = &history.rows_in(index..index + 1)[0];
                                            let commit = &row.commit;
                                            let fixture_id;
                                            let oid = if let Some(oid) = &commit.oid {
                                                oid
                                            } else {
                                                fixture_id = format!("{:06x}", commit.id);
                                                &fixture_id
                                            };
                                            render_row(
                                                row,
                                                history.styled_segments(row).collect(),
                                                columns,
                                                index,
                                                selected == Some(index),
                                                reference_labels.get(oid),
                                                if commit.is_stash {
                                                    let index = reference_labels
                                                        .get(oid)
                                                        .and_then(|refs| refs.stash.as_ref())
                                                        .and_then(|stash| {
                                                            stash.name.split_once("@{")
                                                        })
                                                        .and_then(|(_, tail)| tail.split_once('}'))
                                                        .map(|(number, _)| number);
                                                    div()
                                                        .w(columns.refs_width)
                                                        .pl_2()
                                                        .flex_shrink_0()
                                                        .child(history_badge(index.map_or_else(
                                                            || "Stash".to_owned(),
                                                            |number| format!("Stash {number}"),
                                                        )))
                                                } else {
                                                    ref_cell(
                                                        columns.refs_width,
                                                        reference_labels.get(oid),
                                                        oid,
                                                        index,
                                                        view.clone(),
                                                    )
                                                },
                                            )
                                            .id(("commit-row", index))
                                            .role(Role::Button)
                                            .aria_selected(selected == Some(index))
                                            .cursor_pointer()
                                            .hover(|style| style.bg(rgb(0x213044)))
                                            .on_click(
                                                {
                                                    let view = view.clone();
                                                    move |_, _, cx| {
                                                        let _ = view.update(cx, |history, cx| {
                                                            history.select(index, true, cx)
                                                        });
                                                    }
                                                },
                                            )
                                        })
                                        .collect()
                                },
                            )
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

fn render_working_tree(
    columns: HistoryColumns,
    head_lane: Option<(usize, u8)>,
    incoming: Vec<(usize, Trace)>,
    paths: usize,
    view: WeakEntity<HistoryView>,
) -> gpui::Stateful<Div> {
    let (lane, accent) = head_lane.unwrap_or((0, 1));
    let action = move |cx: &mut gpui::App| {
        let _ = view.update(cx, |_, cx| cx.emit(WorkingTreeSelected));
    };
    let click = action.clone();
    div()
        .id("working-tree-row")
        .role(Role::Button)
        .aria_label(format!("Working Tree, {paths} changed paths"))
        .tab_stop(true)
        .cursor_pointer()
        .hover(|row| row.bg(rgb(0x2a4056)))
        .focus_visible(|row| row.bg(rgb(0x2a4056)))
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .bg(rgb(0x1b2b3a))
        .child(
            div()
                .w(columns.refs_width)
                .flex_shrink_0()
                .pl_2()
                .child(history_badge("WIP")),
        )
        .child(
            div()
                .relative()
                .w(columns.graph_width)
                .h_full()
                .flex_shrink_0()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            for (lane, trace) in incoming.iter().copied() {
                                paint_segment(window, bounds, Segment::Through { lane }, trace);
                            }
                            if head_lane.is_some()
                                && !incoming.iter().any(|(incoming, _)| *incoming == lane)
                            {
                                paint_segment(
                                    window,
                                    bounds,
                                    Segment::Parent {
                                        from: lane,
                                        to: lane,
                                    },
                                    Trace {
                                        accent,
                                        dashed: false,
                                    },
                                );
                            }
                        },
                    )
                    .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(lane_center(lane) - 7.))
                        .top(px(ROW_HEIGHT / 2. - 7.))
                        .size(px(14.))
                        .rounded_full()
                        .border_2()
                        .border_color(lane_color(accent))
                        .bg(rgb(0x1b2b3a)),
                ),
        )
        .child(div().flex_shrink_0().w(columns.id_width))
        .child(subject_cell(
            div()
                .flex()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .child(div().truncate().text_sm().child("Working Tree"))
                .when(columns.id_width > px(0.), |subject| {
                    subject.child(
                        div()
                            .min_w_0()
                            .pl_2()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(SECONDARY))
                            .child(format!(
                                "{paths} changed {}",
                                if paths == 1 { "path" } else { "paths" }
                            )),
                    )
                }),
            columns.subject_width,
        ))
        .on_click(move |_, _, cx| click(cx))
        .on_key_down(move |event, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                action(cx);
                window.prevent_default();
                cx.stop_propagation();
            }
        })
}

fn render_row(
    row: &Row,
    segments: Vec<(Segment, Trace)>,
    columns: HistoryColumns,
    index: usize,
    selected: bool,
    refs_at_commit: Option<&CommitRefs>,
    refs: Div,
) -> Div {
    let HistoryColumns {
        graph_width,
        id_width,
        subject_width,
        author_width,
        ..
    } = columns;
    let commit = &row.commit;
    let stash = commit.is_stash;
    let has_refs = refs_at_commit.is_some_and(|refs| !refs.refs.is_empty() || refs.detached_head);
    let is_merge = !stash && commit.parents.len() > 1;
    let at_boundary = segments
        .iter()
        .any(|(edge, _)| matches!(edge, Segment::Boundary { .. }));

    div()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex()
        .items_center()
        .bg(rgb(if selected {
            0x263e58
        } else if index.is_multiple_of(2) {
            0x151c24
        } else {
            BACKGROUND
        }))
        .text_sm()
        .child(refs)
        .child(
            div()
                .relative()
                .w(graph_width)
                .h_full()
                .flex_shrink_0()
                .child(
                    canvas(|_, _, _| (), {
                        let lane = row.lane;
                        let accent = row.accent;
                        move |bounds: gpui::Bounds<gpui::Pixels>, (), window, _| {
                            if has_refs {
                                let y = bounds.origin.y + bounds.size.height * 0.5;
                                let mut line = PathBuilder::stroke(px(1.));
                                line.move_to(point(bounds.origin.x, y));
                                line.line_to(point(bounds.origin.x + px(lane_center(lane)), y));
                                if let Ok(path) = line.build() {
                                    window.paint_path(path, lane_color(accent));
                                }
                            }
                            for &(segment, trace) in &segments {
                                paint_segment(window, bounds, segment, trace);
                            }
                        }
                    })
                    .size_full(),
                )
                .child(if stash {
                    div()
                        .absolute()
                        .left(px(lane_center(row.lane) - 8.))
                        .top(px(ROW_HEIGHT / 2. - 7.))
                        .w(px(16.))
                        .h(px(14.))
                        .rounded_sm()
                        .bg(rgb(PANEL))
                        .border_2()
                        .border_color(lane_color(row.accent))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .mt(px(2.))
                                .w(px(7.))
                                .h(px(2.))
                                .bg(lane_color(row.accent)),
                        )
                } else {
                    commit_node(
                        row.lane,
                        row.accent,
                        is_merge,
                        display_text(commit.author.initials.clone()),
                    )
                }),
        )
        .when(id_width > px(0.), |row| {
            row.child(
                div()
                    .w(id_width)
                    .flex_shrink_0()
                    .truncate()
                    .font_family(MONOSPACE_FONT)
                    .text_xs()
                    .text_color(rgb(SECONDARY))
                    .child(
                        commit
                            .oid
                            .as_ref()
                            .map(|id| id[..id.len().min(12)].to_owned())
                            .unwrap_or_else(|| format!("{:06x}", commit.id)),
                    ),
            )
        })
        .child(subject_cell(
            div()
                .flex()
                .items_center()
                .overflow_hidden()
                .min_w_0()
                .gap_2()
                .pr_3()
                .when(is_merge && id_width >= px(ID_WIDTH), |subject| {
                    subject.child(history_badge("Merge"))
                })
                .when(at_boundary, |subject| {
                    subject.child(history_badge("Boundary"))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(display_text(commit.subject.clone())),
                ),
            subject_width,
        ))
        .when(author_width > px(0.), |row| {
            row.child(
                div()
                    .w(author_width)
                    .flex_shrink_0()
                    .truncate()
                    .text_color(rgb(SECONDARY))
                    .child(display_text(commit.author.name.clone())),
            )
        })
}

fn ref_cell(
    width: gpui::Pixels,
    refs: Option<&CommitRefs>,
    oid: &str,
    index: usize,
    view: WeakEntity<HistoryView>,
) -> Div {
    let cell = div()
        .w(width)
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_1()
        .pl_1();
    let Some(refs) = refs else { return cell };
    let cell = cell.when(refs.detached_head, |cell| cell.child(history_badge("HEAD")));
    let Some(primary) = refs.refs.first() else {
        return cell;
    };
    let extra = refs.refs.len() - 1;
    let oid = oid.to_owned();
    cell.child(
        div()
            .id(("graph-refs", index))
            .role(Role::Button)
            .tab_stop(true)
            .aria_label(format!(
                "{} · {} · {} references",
                primary.name,
                ref_description(primary),
                refs.refs.len()
            ))
            .h(px(38.))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .focus_visible(|style| style.bg(rgb(0x365476)))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |history, cx| {
                    history.open_refs =
                        (history.open_refs.as_ref() != Some(&oid)).then(|| oid.clone());
                    cx.notify();
                });
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .rounded_sm()
                    .bg(rgb(if primary.is_current {
                        0x2b5075
                    } else {
                        0x263448
                    }))
                    .child(ref_icon(primary))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .child(primary.name.clone()),
                    ),
            )
            .when(extra > 0, |badge| {
                badge.child(history_badge(format!("+{extra}")).px_1())
            }),
    )
}

fn ref_icon(reference: &Reference) -> Div {
    let (mark, color) = match reference.kind {
        ReferenceKind::Branch if reference.is_current => ("✓ L", 0x9dc8ff),
        ReferenceKind::Branch => ("L", 0x9dc8ff),
        ReferenceKind::Remote => ("R", 0x85d5ab),
        ReferenceKind::Tag => ("T", 0xe6a977),
        _ => ("", SECONDARY),
    };
    div()
        .text_xs()
        .font_family(MONOSPACE_FONT)
        .flex_shrink_0()
        .text_color(rgb(color))
        .child(mark)
}

fn ref_description(reference: &Reference) -> &'static str {
    match reference.kind {
        ReferenceKind::Branch if reference.is_current => "Checked out · Local branch",
        ReferenceKind::Branch => "Local branch",
        ReferenceKind::Remote => "Remote branch",
        ReferenceKind::Tag => "Tag",
        ReferenceKind::Stash => "Stash",
        ReferenceKind::Worktree => "Worktree",
    }
}

fn display_text(text: Cow<'static, str>) -> SharedString {
    match text {
        Cow::Borrowed(text) => text.into(),
        Cow::Owned(text) => text.into(),
    }
}

fn history_badge(label: impl Into<SharedString>) -> Div {
    div()
        .flex_shrink_0()
        .rounded_sm()
        .bg(rgb(0x263448))
        .text_color(rgb(0xc8ddf6))
        .text_xs()
        .px_2()
        .child(label.into())
}

fn commit_node(lane: usize, color: u8, is_merge: bool, initials: SharedString) -> Div {
    let accent = lane_color(color);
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

fn paint_segment(
    window: &mut Window,
    bounds: gpui::Bounds<gpui::Pixels>,
    segment: Segment,
    trace: Trace,
) {
    let (from, to, start, end) = match segment {
        Segment::Through { lane } => (lane, lane, 0.0, 1.0),
        Segment::Incoming { lane } => (lane, lane, 0.0, 0.5),
        Segment::Parent { from, to } => (from, to, 0.5, 1.0),
        Segment::Join { junction, branch } => (junction, branch, 0.5, 0.0),
        Segment::Boundary { from, to } => (from, to, 0.5, 0.9),
    };
    let origin = bounds.origin + point(px(lane_center(from)), bounds.size.height * start);
    let target = bounds.origin + point(px(lane_center(to)), bounds.size.height * end);
    let mut path = PathBuilder::stroke(px(1.5));
    if trace.dashed {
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
        window.paint_path(path, lane_color(trace.accent));
    }
}

fn lane_center(lane: usize) -> f32 {
    GRAPH_PADDING + LANE_WIDTH * (lane as f32 + 0.5)
}

fn lane_color(accent: u8) -> Rgba {
    rgb(LANE_COLORS[usize::from(accent)])
}
