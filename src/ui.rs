mod branches;
mod changes;
mod diff;
#[cfg(target_arch = "wasm32")]
mod fixture_repository;
mod history;
mod inspection;
mod rebase;
#[cfg(not(target_arch = "wasm32"))]
mod repository;
mod splitter;
mod viewport_scroll;

use gpui::{
    Context, Div, ElementId, Entity, Focusable, IntoElement, MouseButton, Pixels, Render, Role,
    Stateful, Subscription, Window, div, prelude::*, px, rgb,
};

use branches::BranchesView;
use diff::DiffView;
#[cfg(target_arch = "wasm32")]
use fixture_repository::{FixtureBar as RepositoryBar, FixtureRepository};
use history::HistoryView;
use inspection::{Destination, Inspection, PlanRebase};
use rebase::{RebasePlanner, StartRebase};
#[cfg(not(target_arch = "wasm32"))]
use repository::RepositoryBar;
use splitter::Axis;

#[cfg(target_arch = "wasm32")]
const MONOSPACE_FONT: &str = "Lilex";
#[cfg(not(target_arch = "wasm32"))]
const MONOSPACE_FONT: &str = "Consolas";

const PANE_COLOR: u32 = 0x18202a;
const BORDER_COLOR: u32 = 0x293443;

#[derive(Clone, Copy)]
enum ResizePane {
    References,
    Inspector,
}

#[derive(Clone, Copy)]
struct PaneResize {
    pane: ResizePane,
    start: Pixels,
    width: Pixels,
    limit: Pixels,
}

pub(crate) struct WorkspaceView {
    repository: Entity<RepositoryBar>,
    changes: Option<(Entity<changes::Changes>, Subscription)>,
    history: Entity<HistoryView>,
    inspection: Entity<Inspection>,
    rebase: Option<Entity<RebasePlanner>>,
    branches: Entity<BranchesView>,
    show_references: bool,
    show_details: bool,
    compact_references: bool,
    reference_width: f32,
    inspector_width: f32,
    resizing: Option<PaneResize>,
    #[cfg(not(target_arch = "wasm32"))]
    settings_changed: bool,
    #[cfg(not(target_arch = "wasm32"))]
    settings_saving: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pending_settings: Option<crate::settings::LayoutSettings>,
}

impl WorkspaceView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(DiffView::new);
        let inspection = cx.new(|_| Inspection::new(diff));
        #[cfg(target_arch = "wasm32")]
        let (repository, history, branches) = {
            let fixture = FixtureRepository::default();
            let history = cx.new(|cx| HistoryView::fixture(window, cx));
            let branches = cx.new(|cx| BranchesView::new(None, cx));
            let repository = cx.new(|cx| {
                let mut bar = RepositoryBar::new(
                    fixture,
                    history.clone(),
                    inspection.clone(),
                    branches.clone(),
                );
                bar.sync_graph(false, cx);
                bar
            });
            (repository, history, branches)
        };
        #[cfg(not(target_arch = "wasm32"))]
        let (repository, history, branches) = {
            let history = cx.new(|cx| HistoryView::new(window, cx));
            let branches = cx.new(|cx| BranchesView::new(None, cx));
            let repository = cx.new(|cx| {
                RepositoryBar::new(history.clone(), branches.clone(), inspection.clone(), cx)
            });
            (repository, history, branches)
        };
        cx.subscribe(&history, |view, _, _: &history::WorkingTreeSelected, cx| {
            view.open_changes(cx);
        })
        .detach();
        cx.subscribe(&history, |view, _, event: &history::CommitSelected, cx| {
            #[cfg(target_arch = "wasm32")]
            let fixture = view.repository.read(cx).snapshot(event.0.id, cx);
            let stash = event.0.is_stash;
            view.inspection.update(cx, |inspection, cx| {
                inspection.select_commit(
                    &event.0,
                    event.1,
                    #[cfg(target_arch = "wasm32")]
                    fixture,
                    stash,
                    cx,
                )
            });
            view.show_details = true;
            view.compact_references = false;
            cx.notify();
        })
        .detach();
        cx.subscribe(
            &branches,
            |view, _, event: &branches::ReferenceSelected, cx| {
                let Some(tip) = &event.0.tip else { return };
                let found = view
                    .history
                    .update(cx, |history, cx| history.reveal(tip, cx));
                view.compact_references = false;
                #[cfg(not(target_arch = "wasm32"))]
                view.repository
                    .update(cx, |bar, cx| bar.reference(&event.0, found, cx));
                #[cfg(target_arch = "wasm32")]
                let _ = found;
                cx.notify();
            },
        )
        .detach();
        cx.subscribe(&inspection, |view, _, request: &PlanRebase, cx| {
            #[cfg(not(target_arch = "wasm32"))]
            let planner = {
                let Some(root) = view.repository.read(cx).active_root() else {
                    return;
                };
                cx.new(|cx| RebasePlanner::load(root, request.0.clone(), cx))
            };
            #[cfg(target_arch = "wasm32")]
            let planner = {
                let changes = view.repository.update(cx, |bar, cx| bar.changes(cx));
                let plan = changes.read(cx).practice().rebase_plan(&request.0);
                cx.new(|cx| RebasePlanner::fixture(plan, cx))
            };
            cx.subscribe(&planner, |view, source, request: &StartRebase, cx| {
                if view.rebase.as_ref() != Some(&source) {
                    return;
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let Some(root) = view.repository.read(cx).active_root() else {
                        return;
                    };
                    let plan = request.0.clone();
                    let panel = cx.new(|cx| changes::Changes::new_for_rebase(root, plan, cx));
                    view.show_changes(panel, cx);
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let panel = view.repository.update(cx, |bar, cx| bar.changes(cx));
                    panel.update(cx, |panel, cx| panel.start_rebase(request.0.clone(), cx));
                    view.show_changes(panel, cx);
                }
                view.rebase = None;
                cx.notify();
            })
            .detach();
            view.rebase = Some(planner);
            cx.notify();
        })
        .detach();
        cx.observe(&repository, |_, _, cx| cx.notify()).detach();
        cx.observe(&inspection, |_, _, cx| cx.notify()).detach();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let read = cx
                .background_executor()
                .spawn(async { crate::settings::LayoutSettings::load() });
            cx.spawn(async move |view, cx| {
                if let Some(settings) = read.await {
                    let _ = view.update(cx, |view, cx| {
                        if !view.settings_changed && view.resizing.is_none() {
                            view.reference_width = settings.reference_width;
                            view.inspector_width = settings.inspector_width;
                            view.show_references = settings.show_references;
                            view.show_details = settings.show_details;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
        Self {
            changes: None,
            repository,
            history,
            inspection,
            rebase: None,
            branches,
            show_references: true,
            show_details: true,
            compact_references: false,
            reference_width: 215.,
            inspector_width: 310.,
            resizing: None,
            #[cfg(not(target_arch = "wasm32"))]
            settings_changed: false,
            #[cfg(not(target_arch = "wasm32"))]
            settings_saving: false,
            #[cfg(not(target_arch = "wasm32"))]
            pending_settings: None,
        }
    }

    fn open_changes(&mut self, cx: &mut Context<Self>) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(root) = self.repository.read(cx).active_root() else {
                return;
            };
            let panel = cx.new(|cx| changes::Changes::new(root, cx));
            self.show_changes(panel, cx);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let panel = self.repository.update(cx, |bar, cx| bar.changes(cx));
            self.show_changes(panel, cx);
        }
    }

    fn show_changes(&mut self, panel: Entity<changes::Changes>, cx: &mut Context<Self>) {
        let subscription = cx.observe(&panel, |_, _, cx| cx.notify());
        self.changes = Some((panel, subscription));
        cx.notify();
    }

    fn close_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .changes
            .as_ref()
            .is_some_and(|(view, _)| !view.read(cx).can_leave(cx))
        {
            return;
        }
        let panel = self.changes.take();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((panel, _)) = panel {
            let panel = panel.read(cx);
            let status = panel.snapshot();
            let refresh = panel.changed
                || status.is_some_and(|status| self.repository.read(cx).checkout_changed(status));
            if let Some(status) = status {
                let count = crate::domain::operations::changed_paths(&status.files);
                self.history
                    .update(cx, |history, cx| history.set_working_tree(count, cx));
            }
            if refresh {
                self.repository.update(cx, |bar, cx| bar.refresh(cx));
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            drop(panel);
            self.repository
                .update(cx, |bar, cx| bar.sync_graph(true, cx));
        }
        self.history.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((panel, _)) = &self.changes {
            if panel.read(cx).reviewing_file() {
                panel.update(cx, |panel, cx| panel.back_to_changes(cx));
            } else {
                self.close_changes(window, cx);
            }
            return;
        }
        if !std::mem::take(&mut self.compact_references) {
            self.inspection
                .update(cx, |inspection, cx| inspection.back(cx));
        }
        self.history.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn splitter(
        &self,
        pane: ResizePane,
        width: Pixels,
        limit: Pixels,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (id, label, direction) = match pane {
            ResizePane::References => ("reference-splitter", "Resize references", 1.),
            ResizePane::Inspector => ("inspector-splitter", "Resize file panel", -1.),
        };
        splitter::handle(id, label, Axis::Horizontal)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &gpui::MouseDownEvent, _, _| {
                    view.resizing = Some(PaneResize {
                        pane,
                        width,
                        limit,
                        start: event.position.x,
                    });
                }),
            )
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    if let Some(step) = Axis::Horizontal.step(&event.keystroke.key) {
                        view.set_width(pane, (width + step * direction).min(limit), cx);
                        #[cfg(not(target_arch = "wasm32"))]
                        view.save_layout(cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            )
    }

    fn inspector_pane(
        &self,
        width: Pixels,
        limit: Pixels,
        content: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .h_full()
            .flex_shrink_0()
            .child(self.splitter(ResizePane::Inspector, width, limit, cx))
            .child(
                div()
                    .h_full()
                    .w(width)
                    .flex_shrink_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(content),
            )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_layout(&mut self, cx: &mut Context<Self>) {
        self.settings_changed = true;
        self.pending_settings = Some(crate::settings::LayoutSettings {
            reference_width: self.reference_width,
            inspector_width: self.inspector_width,
            show_references: self.show_references,
            show_details: self.show_details,
        });
        self.flush_layout(cx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn flush_layout(&mut self, cx: &mut Context<Self>) {
        if self.settings_saving {
            return;
        }
        let Some(settings) = self.pending_settings.take() else {
            return;
        };
        self.settings_saving = true;
        let save = cx
            .background_executor()
            .spawn(async move { settings.save() });
        cx.spawn(async move |view, cx| {
            let _ = save.await;
            let _ = view.update(cx, |view, cx| {
                view.settings_saving = false;
                view.flush_layout(cx);
            });
        })
        .detach();
    }

    fn set_width(&mut self, pane: ResizePane, width: Pixels, cx: &mut Context<Self>) {
        let width = f32::from(width);
        match pane {
            ResizePane::References => self.reference_width = width.clamp(172., 310.),
            ResizePane::Inspector => self.inspector_width = width.clamp(250., 480.),
        }
        cx.notify();
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(planner) = self.rebase.clone() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(0x11161d))
                .text_color(rgb(0xeaf0f8))
                .child(div().p_1().flex_shrink_0().child(
                    control("close-rebase-planner", "Back to commit").on_click(cx.listener(
                        |view, _, _, cx| {
                            view.rebase = None;
                            cx.notify();
                        },
                    )),
                ))
                .child(div().min_h_0().flex_1().child(planner))
                .into_any_element();
        }
        #[cfg(not(target_arch = "wasm32"))]
        let can_open_changes = self.repository.read(cx).active_root().is_some();
        #[cfg(target_arch = "wasm32")]
        let can_open_changes = true;
        let size = window.viewport_size();
        let desktop = size.width >= px(950.);
        let side = size.width >= px(665.);
        let split_review = size.width >= px(740.);
        let reference_limit = size.width * 0.33;
        let inspector_limit = size.width * 0.44;
        let reference_width = px(self.reference_width).min(reference_limit);
        let inspector_width = px(self.inspector_width).min(inspector_limit);
        let changes = self.changes.as_ref().map(|(view, _)| view.clone());
        let worktree = changes.is_some();
        let reviewing_work = changes
            .as_ref()
            .is_some_and(|panel| panel.read(cx).reviewing_file());
        let inspection = self.inspection.read(cx);
        let route = inspection.destination;
        let commit_diff =
            matches!(route, Destination::Diff | Destination::FileHistory) && !worktree;
        let compact_commit = !desktop && route == Destination::Commit && !worktree;
        let compact_refs = !side && self.compact_references && !worktree;
        let show_graph = !compact_refs && !compact_commit && !commit_diff && !worktree;
        let sidebar = side && self.show_references && show_graph;
        let show_right = (split_review && (commit_diff || worktree))
            || (desktop && self.show_details && show_graph);
        let title = if worktree {
            "Working tree"
        } else if compact_refs {
            "References"
        } else {
            match route {
                Destination::Commit if compact_commit && inspection.stash => "Stash details",
                Destination::Commit if compact_commit => "Commit details",
                Destination::Diff => "File diff",
                Destination::FileHistory => "File history",
                _ => "History",
            }
        };
        let primary = if let Some(changes) = &changes {
            if split_review || reviewing_work {
                changes.read(cx).review()
            } else {
                changes.clone().into_any_element()
            }
        } else if commit_diff {
            if route == Destination::FileHistory {
                inspection.file_history_panel().into_any_element()
            } else {
                inspection.diff.clone().into_any_element()
            }
        } else if compact_refs {
            references_panel(self.branches.clone(), false).into_any_element()
        } else if compact_commit {
            self.inspection.clone().into_any_element()
        } else {
            self.history.clone().into_any_element()
        };
        let right = changes.map_or_else(
            || self.inspection.clone().into_any_element(),
            |panel| panel.into_any_element(),
        );

        let reference_action = if sidebar || compact_refs {
            "Hide refs"
        } else {
            "Refs"
        };
        let show_back = compact_refs || compact_commit;
        let toolbar = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap_2()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(rgb(BORDER_COLOR))
            .when(show_back, |bar| {
                bar.child(
                    control("back-to-graph", "Back")
                        .on_click(cx.listener(|view, _, window, cx| view.back(window, cx))),
                )
            })
            .when(worktree, |bar| {
                bar.child(
                    control("close-working-tree", "Back to history").on_click(
                        cx.listener(|view, _, window, cx| view.close_changes(window, cx)),
                    ),
                )
                .when(!split_review && reviewing_work, |bar| {
                    bar.child(
                        control("working-files", "Files")
                            .on_click(cx.listener(|view, _, window, cx| view.back(window, cx))),
                    )
                })
            })
            .when(commit_diff, |bar| {
                let label = match route {
                    Destination::FileHistory => "Back to diff",
                    _ if desktop => "Back to history",
                    _ => "Back to files",
                };
                bar.child(
                    control("close-diff", label)
                        .on_click(cx.listener(|view, _, window, cx| view.back(window, cx))),
                )
                .when(route == Destination::Diff, |bar| {
                    bar.child(
                        control("file-history", "File history").on_click(cx.listener(
                            |view, _, _, cx| {
                                view.inspection
                                    .update(cx, |panel, cx| panel.open_file_history(cx));
                            },
                        )),
                    )
                })
            })
            .when(show_graph, |bar| {
                bar.child(
                    control("toggle-refs", reference_action)
                        .aria_expanded(sidebar || compact_refs)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if side {
                                view.show_references = !view.show_references;
                                #[cfg(not(target_arch = "wasm32"))]
                                view.save_layout(cx);
                            } else {
                                view.compact_references = true;
                            }
                            cx.notify();
                        })),
                )
            })
            .when(show_graph && can_open_changes, |bar| {
                bar.child(
                    control("open-changes", "Changes")
                        .on_click(cx.listener(|view, _, _, cx| view.open_changes(cx))),
                )
            })
            .when(!show_graph, |bar| {
                bar.child(div().min_w_0().truncate().text_sm().child(title))
            })
            .when(show_graph, |bar| {
                bar.child(control("history-top", "Top").ml_auto().on_click(
                    cx.listener(|view, _, window, cx| view.history.read(cx).back_to_top(window)),
                ))
            })
            .when(show_graph && desktop, |bar| {
                bar.child(
                    control(
                        "toggle-details",
                        if show_right {
                            "Hide details"
                        } else {
                            "Details"
                        },
                    )
                    .aria_expanded(show_right)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.show_details = !view.show_details;
                        #[cfg(not(target_arch = "wasm32"))]
                        view.save_layout(cx);
                        cx.notify();
                    })),
                )
            });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x11161d))
            .text_color(rgb(0xeaf0f8))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => view.back(window, cx),
                    "tab"
                        if !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt =>
                    {
                        if event.keystroke.modifiers.shift {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                        window.prevent_default();
                    }
                    _ => {}
                }
            }))
            .on_mouse_move(
                cx.listener(move |view, event: &gpui::MouseMoveEvent, _, cx| {
                    if event.pressed_button != Some(MouseButton::Left) {
                        view.resizing = None;
                        return;
                    }
                    if let Some(drag) = view.resizing {
                        let delta = event.position.x - drag.start;
                        let width = match drag.pane {
                            ResizePane::References => drag.width + delta,
                            ResizePane::Inspector => drag.width - delta,
                        };
                        view.set_width(drag.pane, width.min(drag.limit), cx);
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.resizing.take().is_some() {
                        #[cfg(not(target_arch = "wasm32"))]
                        view.save_layout(cx);
                        #[cfg(target_arch = "wasm32")]
                        let _ = cx;
                    }
                }),
            )
            .when(!worktree, |layout| layout.child(self.repository.clone()))
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .when(sidebar, |body| {
                        body.child(
                            div()
                                .h_full()
                                .w(reference_width)
                                .flex_shrink_0()
                                .child(references_panel(self.branches.clone(), true)),
                        )
                        .child(self.splitter(
                            ResizePane::References,
                            reference_width,
                            reference_limit,
                            cx,
                        ))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(primary),
                    )
                    .when(show_right, |body| {
                        body.child(self.inspector_pane(inspector_width, inspector_limit, right, cx))
                    }),
            )
            .into_any_element()
    }
}

fn references_panel(branches: Entity<BranchesView>, show_heading: bool) -> Div {
    div()
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(PANE_COLOR))
        .when(show_heading, |panel| {
            panel.child(
                div()
                    .px_4()
                    .py_3()
                    .text_sm()
                    .text_color(rgb(0x9baec3))
                    .child("References"),
            )
        })
        .child(branches)
}

fn control(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .tab_stop(true)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_2()
        .h(px(if cfg!(target_arch = "wasm32") {
            44.
        } else {
            32.
        }))
        .min_w_0()
        .rounded_sm()
        .px_3()
        .text_sm()
        .bg(rgb(0x202d3c))
        .hover(|style| style.bg(rgb(0x31435a)))
        .focus_visible(|style| style.bg(rgb(0x365476)))
        .child(div().min_w_0().truncate().child(label.into()))
}

fn group_digits(count: usize) -> String {
    let digits = count.to_string();
    let mut label = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            label.push(',');
        }
        label.push(digit);
    }
    label
}
