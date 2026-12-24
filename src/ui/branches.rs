use std::rc::Rc;

use gpui::{Context, IntoElement, Render, Window, div, prelude::*, px, rgb, uniform_list};

use crate::domain::LocalBranch;

use super::viewport_scroll::ViewportScroll;

const ROW_HEIGHT: f32 = 26.0;
const VISIBLE_ROWS: usize = 5;

enum Branches {
    Message(&'static str),
    Ready(Rc<Vec<LocalBranch>>),
}

impl Branches {
    fn from_list(branches: Vec<LocalBranch>) -> Self {
        if branches.is_empty() {
            Self::Message("No local branches")
        } else {
            Self::Ready(Rc::new(branches))
        }
    }
}

pub(super) struct BranchesView {
    branches: Branches,
    scroll: ViewportScroll,
}

impl BranchesView {
    pub(super) fn new(initial: Option<Vec<LocalBranch>>, cx: &mut Context<Self>) -> Self {
        Self {
            branches: initial.map_or(
                Branches::Message("Open a repository to see its local branches."),
                Branches::from_list,
            ),
            scroll: ViewportScroll::new(cx.focus_handle().tab_stop(true)),
        }
    }

    pub(super) fn show(&mut self, branches: Vec<LocalBranch>, cx: &mut Context<Self>) {
        self.set(Branches::from_list(branches), cx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_error(&mut self, error: crate::git::MetadataError, cx: &mut Context<Self>) {
        let message = match error {
            crate::git::MetadataError::OutputLimit => {
                "The local branch list exceeds the read limit."
            }
            _ => "Could not read local branches. Try reopening the repository.",
        };
        self.set(Branches::Message(message), cx);
    }

    fn set(&mut self, branches: Branches, cx: &mut Context<Self>) {
        self.branches = branches;
        self.scroll.reset();
        cx.notify();
    }
}

impl Render for BranchesView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_shrink_0()
            .bg(rgb(0x18202a))
            .border_b_1()
            .border_color(rgb(0x293443))
            .text_sm()
            .child(match &self.branches {
                Branches::Message(message) => div()
                    .px_4()
                    .py_2()
                    .text_color(rgb(0x9baec3))
                    .child(*message)
                    .into_any_element(),
                Branches::Ready(branches) => {
                    let branches = Rc::clone(branches);
                    let count = branches.len();
                    let rows = uniform_list("local-branch-rows", count, move |range, _, _| {
                        branches[range].iter().map(branch_row).collect()
                    });
                    div()
                        .flex()
                        .h(px(ROW_HEIGHT * count.min(VISIBLE_ROWS) as f32 + 2.0))
                        .child(
                            self.scroll
                                .viewport("local-branches", "Local branches", ROW_HEIGHT)
                                .child(rows.size_full().track_scroll(&self.scroll.list)),
                        )
                        .when(count > VISIBLE_ROWS, |panel| {
                            panel.child(self.scroll.rail(ROW_HEIGHT))
                        })
                        .into_any_element()
                }
            })
    }
}

fn branch_row(branch: &LocalBranch) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .h(px(ROW_HEIGHT))
        .when(branch.is_current, |row| row.bg(rgb(0x263750)))
        .child(div().min_w_0().truncate().child(branch.name.clone()))
        .when(branch.is_current, |row| {
            row.child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(0x9dc8ff))
                    .child("Current"),
            )
        })
}
