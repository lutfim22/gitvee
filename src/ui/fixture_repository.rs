use gpui::{Context, Entity, IntoElement, Render, Role, Window, div, prelude::*, px, rgb};

use crate::domain::{Reference, ReferenceKind, References};

use super::{
    branches::BranchesView,
    changes::{Changes, fixture::Practice},
    history::HistoryView,
    inspection::Inspection,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum FixtureRepository {
    #[default]
    Merge,
    Empty,
    Rebase,
    Graph,
}

impl FixtureRepository {
    fn label(self) -> &'static str {
        match self {
            Self::Merge => "Merge demo",
            Self::Empty => "Empty demo",
            Self::Rebase => "Rebase demo",
            Self::Graph => "Graph demo",
        }
    }

    pub(super) fn references(self) -> References {
        if self != Self::Merge {
            return References::default();
        }
        let entries = [
            (ReferenceKind::Tag, "v0.2.0", 128),
            (ReferenceKind::Tag, "v0.1.0", 112),
            (ReferenceKind::Worktree, "sample-app", 128),
        ]
        .into_iter()
        .map(|(kind, name, id)| Reference {
            kind,
            name: name.into(),
            tip: Some(format!("{id:06x}")),
            is_current: name == "sample-app",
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
    practice: Option<Entity<Changes>>,
    empty: Option<Entity<Changes>>,
    rebase: Option<Entity<Changes>>,
    graph: Option<Entity<Changes>>,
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
            practice: None,
            empty: None,
            rebase: None,
            graph: None,
            active,
            history,
            inspection,
            branches,
        }
    }

    pub(super) fn changes(&mut self, cx: &mut Context<Self>) -> Entity<Changes> {
        match self.active {
            FixtureRepository::Merge => self
                .practice
                .get_or_insert_with(|| cx.new(|cx| Changes::new(Practice::default(), cx)))
                .clone(),
            FixtureRepository::Empty => self
                .empty
                .get_or_insert_with(|| cx.new(|cx| Changes::new(Practice::empty(), cx)))
                .clone(),
            FixtureRepository::Rebase => self
                .rebase
                .get_or_insert_with(|| cx.new(|cx| Changes::new(Practice::linear(), cx)))
                .clone(),
            FixtureRepository::Graph => self
                .graph
                .get_or_insert_with(|| cx.new(|cx| Changes::new(Practice::diverged(), cx)))
                .clone(),
        }
    }

    pub(super) fn snapshot(
        &self,
        id: usize,
        cx: &gpui::App,
    ) -> Option<super::changes::fixture::FixtureChange> {
        let panel = match self.active {
            FixtureRepository::Merge => &self.practice,
            FixtureRepository::Empty => &self.empty,
            FixtureRepository::Rebase => &self.rebase,
            FixtureRepository::Graph => &self.graph,
        };
        panel.as_ref()?.read(cx).practice().snapshot(id)
    }

    pub(super) fn sync_graph(&mut self, keep_position: bool, cx: &mut Context<Self>) {
        let panel = self.changes(cx);
        let practice = panel.read(cx).practice();
        let count = crate::domain::operations::changed_paths(&practice.state.files);
        let refs = practice.references(self.active.references());
        let graph = practice.graph(&refs);
        let lost = self.history.update(cx, |history, cx| {
            let selected = history.has_selection();
            history.show_fixture(graph, keep_position, cx);
            history.set_working_tree(count, cx);
            history.show_reference_labels(Some(&refs), None, cx);
            selected && !history.has_selection()
        });
        if lost || !keep_position {
            self.inspection.update(cx, |view, cx| view.reset(cx));
        }
        self.branches.update(cx, |branches, cx| {
            if keep_position {
                branches.update_references(refs, cx);
            } else {
                branches.show(refs, cx);
            }
        });
    }

    fn select(&mut self, fixture: FixtureRepository, cx: &mut Context<Self>) {
        if self.active == fixture {
            return;
        }

        self.active = fixture;
        self.sync_graph(false, cx);
        cx.notify();
    }
}

impl Render for FixtureBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(360.);
        div()
            .id("preview-repositories")
            .role(Role::Group)
            .aria_label("Preview repositories")
            .flex()
            .flex_wrap()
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
            .when(compact, |bar| bar.px_2().gap_1())
            .py_2()
            .bg(rgb(0x18202a))
            .border_b_1()
            .border_color(rgb(0x293443))
            .children(
                [
                    FixtureRepository::Merge,
                    FixtureRepository::Empty,
                    FixtureRepository::Rebase,
                    FixtureRepository::Graph,
                ]
                .map(|fixture| {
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
                        .when(compact, |tab| tab.px_2())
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
