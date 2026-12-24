mod branches;
mod diff;
#[cfg(target_arch = "wasm32")]
mod fixture_repository;
mod history;
#[cfg(not(target_arch = "wasm32"))]
mod repository;
mod viewport_scroll;

use gpui::{
    Context, Entity, Focusable, IntoElement, Render, Role, Window, div, prelude::*, px, rgb,
};

use branches::BranchesView;
use diff::DiffView;
#[cfg(target_arch = "wasm32")]
use fixture_repository::{FixtureBar as RepositoryBar, FixtureRepository};
use history::HistoryView;
#[cfg(not(target_arch = "wasm32"))]
use repository::RepositoryBar;

#[cfg(target_arch = "wasm32")]
const MONOSPACE_FONT: &str = "Lilex";
#[cfg(not(target_arch = "wasm32"))]
const MONOSPACE_FONT: &str = "Consolas";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    History,
    Diff,
}

pub(crate) struct WorkspaceView {
    repository: Entity<RepositoryBar>,
    history: Entity<HistoryView>,
    diff: Entity<DiffView>,
    branches: Entity<BranchesView>,
    branches_open: bool,
    surface: Surface,
}

impl WorkspaceView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(target_arch = "wasm32")]
        let (repository, history, diff, branches) = {
            let fixture = FixtureRepository::default();
            let history = cx.new(|cx| HistoryView::fixture(window, cx, fixture.commit_count()));
            let diff = cx.new(|cx| DiffView::with_rows(cx, fixture.diff_rows()));
            let branches = cx.new(|cx| BranchesView::new(Some(fixture.local_branches()), cx));
            let bar = cx.new(|_| {
                RepositoryBar::new(fixture, history.clone(), diff.clone(), branches.clone())
            });
            (bar, history, diff, branches)
        };
        #[cfg(not(target_arch = "wasm32"))]
        let (repository, history, diff, branches) = {
            let history = cx.new(|cx| HistoryView::new(window, cx));
            let branches = cx.new(|cx| BranchesView::new(None, cx));
            let bar = cx.new(|_| RepositoryBar::new(history.clone(), branches.clone()));
            (bar, history, cx.new(DiffView::new), branches)
        };
        Self {
            repository,
            history,
            diff,
            branches,
            branches_open: false,
            surface: Surface::History,
        }
    }

    fn show(&mut self, surface: Surface, window: &mut Window, cx: &mut Context<Self>) {
        self.surface = surface;
        let focus = match surface {
            Surface::History => self.history.focus_handle(cx),
            Surface::Diff => self.diff.focus_handle(cx),
        };
        focus.focus(window, cx);
        cx.notify();
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = cfg!(target_arch = "wasm32") && window.viewport_size().width < px(370.0);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x11161d))
            .text_color(rgb(0xeaf0f8))
            .child(self.repository.clone())
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap_2()
                    .px_4()
                    .when(narrow, |bar| bar.gap_1().px_2())
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(0x293443))
                    .children(
                        [(Surface::History, "History"), (Surface::Diff, "Diff")].map(
                            |(surface, label)| {
                                div()
                                    .id(label)
                                    .role(Role::Button)
                                    .tab_stop(true)
                                    .cursor_pointer()
                                    .rounded_sm()
                                    .px_3()
                                    .py_1()
                                    .when(narrow, |tab| tab.px_2())
                                    .when(cfg!(target_arch = "wasm32"), |tab| {
                                        tab.flex().items_center().h(px(44.0))
                                    })
                                    .text_sm()
                                    .bg(rgb(if surface == self.surface {
                                        0x263750
                                    } else {
                                        0x11161d
                                    }))
                                    .hover(|style| style.bg(rgb(0x31435a)))
                                    .focus_visible(|style| style.bg(rgb(0x31435a)))
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.show(surface, window, cx)
                                    }))
                                    .child(label)
                            },
                        ),
                    )
                    .child(
                        div()
                            .id("local-branches-toggle")
                            .role(Role::Button)
                            .aria_expanded(self.branches_open)
                            .tab_stop(true)
                            .cursor_pointer()
                            .rounded_sm()
                            .px_3()
                            .py_1()
                            .when(narrow, |button| button.px_2())
                            .when(cfg!(target_arch = "wasm32"), |button| {
                                button.flex().items_center().h(px(44.0))
                            })
                            .text_sm()
                            .bg(rgb(if self.branches_open {
                                0x263750
                            } else {
                                0x11161d
                            }))
                            .hover(|style| style.bg(rgb(0x31435a)))
                            .focus_visible(|style| style.bg(rgb(0x31435a)))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.branches_open = !view.branches_open;
                                cx.notify();
                            }))
                            .child("Branches"),
                    )
                    .children({
                        #[cfg(target_arch = "wasm32")]
                        let control = Some(
                            div()
                                .id("back-to-top")
                                .role(Role::Button)
                                .tab_stop(true)
                                .cursor_pointer()
                                .ml_auto()
                                .flex()
                                .items_center()
                                .h(px(44.0))
                                .px_3()
                                .when(narrow, |button| button.px_2())
                                .rounded_sm()
                                .bg(rgb(0x263750))
                                .text_sm()
                                .on_click(cx.listener(|view, _, window, cx| match view.surface {
                                    Surface::History => view.history.read(cx).back_to_top(window),
                                    Surface::Diff => view.diff.read(cx).back_to_top(window),
                                }))
                                .child("Back to top"),
                        );
                        #[cfg(not(target_arch = "wasm32"))]
                        let control: Option<gpui::Stateful<gpui::Div>> = None;
                        control
                    }),
            )
            .when(self.branches_open, |workspace| {
                workspace.child(self.branches.clone())
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(match self.surface {
                        Surface::History => self.history.clone().into_any_element(),
                        Surface::Diff => self.diff.clone().into_any_element(),
                    }),
            )
    }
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
