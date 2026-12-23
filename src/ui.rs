mod diff;
mod history;
mod repository;
mod viewport_scroll;

use gpui::{Context, Entity, Focusable, IntoElement, Render, Role, Window, div, prelude::*, rgb};

use diff::DiffView;
use history::HistoryView;
use repository::RepositoryBar;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    History,
    Diff,
}

pub(crate) struct WorkspaceView {
    repository: Entity<RepositoryBar>,
    history: Entity<HistoryView>,
    diff: Entity<DiffView>,
    surface: Surface,
}

impl WorkspaceView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let history = cx.new(|cx| HistoryView::new(window, cx));
        Self {
            repository: cx.new(|_| RepositoryBar::new(history.clone())),
            history,
            diff: cx.new(DiffView::new),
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                    ),
            )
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
