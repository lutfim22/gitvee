use gpui::{Context, Entity, IntoElement, Render, Role, Window, div, prelude::*, px, rgb};

use crate::domain::{Reference, ReferenceKind, References};

use super::{branches::BranchesView, history::HistoryView, inspection::Inspection};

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

    pub(super) fn references(self) -> References {
        if self == Self::Empty {
            return References::default();
        }
        let entries = [
            (ReferenceKind::Branch, "docs/windows", 124),
            (ReferenceKind::Branch, "feature/history", 127),
            (ReferenceKind::Branch, "feature/keyboard", 121),
            (ReferenceKind::Branch, "main", 128),
            (ReferenceKind::Branch, "release/alpha", 104),
            (ReferenceKind::Branch, "spike/graph-layout", 112),
            (ReferenceKind::Branch, "test/large-repository", 100),
            (ReferenceKind::Remote, "origin/main", 128),
            (ReferenceKind::Remote, "origin/feature/history", 126),
            (ReferenceKind::Tag, "v0.2.0", 128),
            (ReferenceKind::Tag, "v0.1.0", 112),
            (
                ReferenceKind::Stash,
                "stash@{0} · Update workspace notes",
                111,
            ),
            (ReferenceKind::Worktree, "sample-app", 128),
        ]
        .into_iter()
        .map(|(kind, name, id)| Reference {
            kind,
            name: name.into(),
            tip: Some(format!("{id:06x}")),
            is_current: name == "main" || name == "sample-app",
        })
        .collect();
        References {
            entries,
            unavailable: Vec::new(),
        }
    }
}

pub(super) struct FixtureBar {
    active: FixtureRepository,
    history: Entity<HistoryView>,
    inspection: Entity<Inspection>,
    branches: Entity<BranchesView>,
}

impl FixtureBar {
    pub(super) fn new(
        active: FixtureRepository,
        history: Entity<HistoryView>,
        inspection: Entity<Inspection>,
        branches: Entity<BranchesView>,
    ) -> Self {
        Self {
            active,
            history,
            inspection,
            branches,
        }
    }

    fn select(&mut self, fixture: FixtureRepository, cx: &mut Context<Self>) {
        if self.active == fixture {
            return;
        }

        self.active = fixture;
        let references = fixture.references();
        self.history.update(cx, |history, cx| {
            history.show_fixture(fixture.commit_count(), cx);
            history.show_reference_labels(Some(&references), None, cx);
        });
        self.inspection
            .update(cx, |inspection, cx| inspection.reset(cx));
        self.branches
            .update(cx, |branches, cx| branches.show(references, cx));
        cx.notify();
    }
}

impl Render for FixtureBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("preview-repositories")
            .role(Role::Group)
            .aria_label("Preview repositories")
            .flex()
            .flex_shrink_0()
            .gap_2()
            .when(window.viewport_size().width >= px(550.), |bar| {
                bar.child(
                    div()
                        .flex()
                        .items_center()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .mr_4()
                        .child("GitVee"),
                )
            })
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
