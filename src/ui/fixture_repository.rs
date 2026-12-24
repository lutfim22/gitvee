use gpui::{Context, Entity, IntoElement, Render, Role, Window, div, prelude::*, px, rgb};

use crate::domain::LocalBranch;

use super::{branches::BranchesView, diff::DiffView, history::HistoryView};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum FixtureRepository {
    #[default]
    Merge,
    Empty,
}

impl FixtureRepository {
    fn label(self) -> &'static str {
        match self {
            Self::Merge => "Merge demo",
            Self::Empty => "Empty demo",
        }
    }

    pub(super) fn commit_count(self) -> usize {
        match self {
            Self::Merge => 128,
            Self::Empty => 0,
        }
    }

    pub(super) fn diff_rows(self) -> usize {
        match self {
            Self::Merge => 200,
            Self::Empty => 0,
        }
    }

    pub(super) fn local_branches(self) -> Vec<LocalBranch> {
        match self {
            Self::Merge => [
                "docs/windows",
                "feature/history",
                "feature/keyboard",
                "main",
                "release/alpha",
                "spike/graph-layout",
                "test/large-repository",
            ]
            .into_iter()
            .map(|name| LocalBranch {
                name: name.into(),
                is_current: name == "main",
            })
            .collect(),
            Self::Empty => Vec::new(),
        }
    }
}

pub(super) struct FixtureBar {
    active: FixtureRepository,
    history: Entity<HistoryView>,
    diff: Entity<DiffView>,
    branches: Entity<BranchesView>,
}

impl FixtureBar {
    pub(super) fn new(
        active: FixtureRepository,
        history: Entity<HistoryView>,
        diff: Entity<DiffView>,
        branches: Entity<BranchesView>,
    ) -> Self {
        Self {
            active,
            history,
            diff,
            branches,
        }
    }

    fn select(&mut self, fixture: FixtureRepository, cx: &mut Context<Self>) {
        if self.active == fixture {
            return;
        }

        self.active = fixture;
        self.history.update(cx, |history, cx| {
            history.show_fixture(fixture.commit_count(), cx);
        });
        self.diff
            .update(cx, |diff, cx| diff.show_fixture(fixture.diff_rows(), cx));
        self.branches.update(cx, |branches, cx| {
            branches.show(fixture.local_branches(), cx)
        });
        cx.notify();
    }
}

impl Render for FixtureBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("preview-repositories")
            .role(Role::Group)
            .aria_label("Preview repositories")
            .flex()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py_2()
            .bg(rgb(0x18202a))
            .border_b_1()
            .border_color(rgb(0x293443))
            .children(
                [FixtureRepository::Merge, FixtureRepository::Empty].map(|fixture| {
                    div()
                        .id(fixture.label())
                        .role(Role::Button)
                        .aria_selected(self.active == fixture)
                        .tab_stop(true)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .h(px(44.0))
                        .rounded_sm()
                        .px_3()
                        .text_sm()
                        .bg(rgb(if self.active == fixture {
                            0x263750
                        } else {
                            0x18202a
                        }))
                        .hover(|style| style.bg(rgb(0x31435a)))
                        .focus_visible(|style| style.bg(rgb(0x31435a)))
                        .on_click(cx.listener(move |bar, _, _, cx| bar.select(fixture, cx)))
                        .child(fixture.label())
                }),
            )
    }
}
