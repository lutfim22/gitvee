use std::{borrow::Cow, collections::HashMap, sync::Arc};

use gpui::{
    AnyElement, Context, Div, EventEmitter, IntoElement, PathBuilder, Render, Rgba, Role,
    SharedString, WeakEntity, Window, canvas, div, point, prelude::*, px, rgb, uniform_list,
};

use crate::{
    domain::{
        Reference, ReferenceKind, References,
        graph_refs::{self, CommitRefs},
    },
    graph::{Commit, History, Row, Segment},
};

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
            scope: "HEAD".into(),
            #[cfg(not(target_arch = "wasm32"))]
            paging: false,
            truncated: false,
            scroll: ViewportScroll::new(focus),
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
            scope: "HEAD".into(),
            #[cfg(not(target_arch = "wasm32"))]
            paging: false,
            truncated: false,
            scroll: ViewportScroll::new(focus),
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
        usize::from(self.working_tree > 0 && self.scope == "HEAD")
    }

    pub(super) fn is_stash(&self, commit: &Commit) -> bool {
        stash_row(&self.reference_labels, commit)
    }

    fn wip_index(&self) -> usize {
        if self.leading_rows() == 0 {
            return 0;
        }
        self.history
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .map_or(0, |history| {
                history
                    .rows_in(0..history.len())
                    .iter()
                    .take_while(|row| self.is_stash(&row.commit))
                    .count()
            })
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
            let index =
                display - usize::from(self.leading_rows() > 0 && display > self.wip_index());
            if let Some(replacement) = position(index) {
                self.shift_scroll(replacement as f32 - index as f32);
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
        let commit_count = |history: &History| {
            if self
                .reference_labels
                .values()
                .any(|labels| labels.stash.is_some())
            {
                history
                    .rows_in(0..history.len())
                    .iter()
                    .filter(|row| !self.is_stash(&row.commit))
                    .count()
            } else {
                history.len()
            }
        };
        let subtitle = match &self.history {
            Some(Ok(history)) if self.local => {
                let prefix = if self.truncated { "First " } else { "" };
                format!(
                    "{} · {prefix}{} commits",
                    self.scope,
                    group_digits(commit_count(history))
                )
            }
            Some(Ok(history)) => format!(
                "Synthetic history  ·  {} commits",
                group_digits(commit_count(history))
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
                Arc::clone(history),
                &self.scroll,
                (compact, window.viewport_size().width < px(550.)),
                self.reference_labels.clone(),
                self.selected,
                cx.weak_entity(),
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
struct HistoryColumns {
    refs_width: gpui::Pixels,
    graph_width: gpui::Pixels,
    id_width: gpui::Pixels,
    compact: bool,
}

fn stash_row(labels: &ReferenceLabels, commit: &Commit) -> bool {
    if let Some(oid) = &commit.oid {
        labels.get(oid).is_some_and(|entry| entry.stash.is_some())
    } else {
        labels
            .get(&format!("{:06x}", commit.id))
            .is_some_and(|entry| entry.stash.is_some())
    }
}

fn incoming_lane(segment: &Segment) -> Option<usize> {
    match *segment {
        Segment::Through { lane } | Segment::Incoming { lane } => Some(lane),
        Segment::Join { branch, .. } => Some(branch),
        _ => None,
    }
}

fn render_history(
    history: Arc<History>,
    scroll: &ViewportScroll,
    (compact, narrow): (bool, bool),
    reference_labels: ReferenceLabels,
    selected: Option<usize>,
    view: WeakEntity<HistoryView>,
    (working_tree, wip_index): (usize, usize),
) -> AnyElement {
    let graph_width = px(GRAPH_PADDING * 2.0 + LANE_WIDTH * history.lane_count().max(1) as f32);
    let id_width = if narrow { px(0.) } else { px(ID_WIDTH) };
    let refs_width = if narrow { px(108.) } else { px(157.) };
    let columns = HistoryColumns {
        refs_width,
        graph_width,
        id_width,
        compact,
    };
    let author_width = if compact { 0.0 } else { AUTHOR_WIDTH };
    scroll
        .viewport("history-viewport", "Commit history", ROW_HEIGHT)
        .overflow_x_scroll()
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
                    refs_width
                        + graph_width
                        + id_width
                        + px(author_width + RAIL_WIDTH + if narrow { 85. } else { 120. }),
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
                        .child(div().w(refs_width).pl_2().child("Refs"))
                        .child(div().w(graph_width).pl_4().child("Graph"))
                        .when(!narrow, |header| {
                            header.child(div().w(id_width).child("Commit"))
                        })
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
                                                    head_lane.map(|head| head.lane),
                                                    head_lane
                                                        .map(|head| {
                                                            history
                                                                .segments(head)
                                                                .iter()
                                                                .filter_map(incoming_lane)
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
                                                history.segments(row).to_vec(),
                                                columns,
                                                index,
                                                selected == Some(index),
                                                reference_labels.get(oid),
                                                if let Some(stash) = reference_labels
                                                    .get(oid)
                                                    .and_then(|refs| refs.stash.as_ref())
                                                {
                                                    let index = stash
                                                        .name
                                                        .split_once("@{")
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
    head_lane: Option<usize>,
    incoming: Vec<usize>,
    paths: usize,
    view: WeakEntity<HistoryView>,
) -> gpui::Stateful<Div> {
    let lane = head_lane.unwrap_or_default();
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
                            for lane in incoming.iter().copied() {
                                paint_segment(window, bounds, Segment::Through { lane });
                            }
                            if head_lane.is_some() && !incoming.contains(&lane) {
                                paint_segment(
                                    window,
                                    bounds,
                                    Segment::Parent {
                                        from: lane,
                                        to: lane,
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
                        .border_color(lane_color(lane))
                        .bg(rgb(0x1b2b3a)),
                ),
        )
        .child(div().flex_shrink_0().w(columns.id_width))
        .child(div().min_w_0().truncate().text_sm().child("Working Tree"))
        .when(columns.id_width > px(0.), |row| {
            row.child(
                div()
                    .pl_2()
                    .text_xs()
                    .text_color(rgb(SECONDARY))
                    .child(format!(
                        "{paths} changed {}",
                        if paths == 1 { "path" } else { "paths" }
                    )),
            )
        })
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
    segments: Vec<Segment>,
    columns: HistoryColumns,
    index: usize,
    selected: bool,
    refs_at_commit: Option<&CommitRefs>,
    refs: Div,
) -> Div {
    let HistoryColumns {
        graph_width,
        id_width,
        compact,
        ..
    } = columns;
    let commit = &row.commit;
    let stash = refs_at_commit.is_some_and(|refs| refs.stash.is_some());
    let has_refs = refs_at_commit.is_some_and(|refs| !refs.refs.is_empty() || refs.detached_head);
    let is_merge = !stash && commit.parents.len() > 1;
    let at_boundary = segments
        .iter()
        .any(|edge| matches!(edge, Segment::Boundary { .. }));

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
                        move |bounds: gpui::Bounds<gpui::Pixels>, (), window, _| {
                            if has_refs {
                                let y = bounds.origin.y + bounds.size.height * 0.5;
                                let mut line = PathBuilder::stroke(px(1.));
                                line.move_to(point(bounds.origin.x, y));
                                line.line_to(point(bounds.origin.x + px(lane_center(lane)), y));
                                if let Ok(path) = line.build() {
                                    window.paint_path(path, lane_color(lane));
                                }
                            }
                            for segment in &segments {
                                if stash
                                    && let Segment::Parent { from, to } = *segment
                                    && from == to
                                {
                                    let x = bounds.origin.x + px(lane_center(from));
                                    for y in [1., 7., 13.] {
                                        let start =
                                            bounds.origin.y + bounds.size.height / 2. + px(y);
                                        let mut path = PathBuilder::stroke(px(2.));
                                        path.move_to(point(x, start));
                                        path.line_to(point(x, start + px(3.)));
                                        if let Ok(path) = path.build() {
                                            window.paint_path(path, lane_color(to));
                                        }
                                    }
                                } else {
                                    paint_segment(window, bounds, *segment);
                                }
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
                        .border_color(lane_color(row.lane))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .mt(px(2.))
                                .w(px(7.))
                                .h(px(2.))
                                .bg(lane_color(row.lane)),
                        )
                } else {
                    commit_node(
                        row.lane,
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
        .child(
            div()
                .flex()
                .items_center()
                .flex_1()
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
