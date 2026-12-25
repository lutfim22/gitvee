use gpui::{
    Context, Div, Entity, EventEmitter, IntoElement, Render, ScrollStrategy,
    UniformListScrollHandle, Window, div, prelude::*, px, rgb, uniform_list,
};

use crate::domain::rebase::{Action, Plan};

use super::{MONOSPACE_FONT, changes::text_field::TextField, control};

enum State {
    #[cfg(not(target_arch = "wasm32"))]
    Loading,
    Loaded(Plan),
    Unavailable(&'static str),
}

pub(super) struct RebasePlanner {
    state: State,
    selected: usize,
    reviewing: bool,
    confirming: bool,
    message: Entity<TextField>,
    scroll: UniformListScrollHandle,
}

pub(super) struct StartRebase(pub Plan);
impl EventEmitter<StartRebase> for RebasePlanner {}

impl RebasePlanner {
    fn new(state: State, cx: &mut Context<Self>) -> Self {
        let message = cx.new(|cx| TextField::new("Commit message", String::new(), cx).multiline());
        cx.observe(&message, |view, field, cx| {
            if let State::Loaded(plan) = &mut view.state
                && plan.steps()[view.selected].action == Action::Reword
            {
                let value = &field.read(cx).value;
                if plan.steps()[view.selected].message() != value {
                    plan.set_message(view.selected, value.clone());
                    cx.notify();
                }
            }
        })
        .detach();
        Self {
            state,
            selected: 0,
            reviewing: false,
            confirming: false,
            message,
            scroll: UniformListScrollHandle::new(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn load(root: std::path::PathBuf, base: String, cx: &mut Context<Self>) -> Self {
        let pending = cx
            .background_executor()
            .spawn(async move { crate::git::rebase::read_plan(&root, &base) });
        cx.spawn(async move |view, cx| {
            let state = pending.await.map_or_else(State::Unavailable, State::Loaded);
            let _ = view.update(cx, |view, cx| {
                view.state = state;
                cx.notify();
            });
        })
        .detach();
        Self::new(State::Loading, cx)
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn fixture(plan: Result<Plan, &'static str>, cx: &mut Context<Self>) -> Self {
        Self::new(plan.map_or_else(State::Unavailable, State::Loaded), cx)
    }

    fn sync_message(&self, cx: &mut Context<Self>) {
        if let State::Loaded(plan) = &self.state
            && plan.steps()[self.selected].action == Action::Reword
        {
            let text = plan.steps()[self.selected].message().to_owned();
            self.message
                .update(cx, |field, cx| field.set_value(text, cx));
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected != index {
            self.selected = index;
            self.sync_message(cx);
            cx.notify();
        }
    }

    fn move_step(&mut self, offset: isize, cx: &mut Context<Self>) {
        if let State::Loaded(plan) = &mut self.state
            && let Some(target) = plan.move_step(self.selected, offset)
        {
            self.selected = target;
            self.scroll.scroll_to_item(target, ScrollStrategy::Top);
            cx.notify();
        }
    }

    fn set_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if let State::Loaded(plan) = &mut self.state {
            plan.set_action(self.selected, action);
            self.sync_message(cx);
            cx.notify();
        }
    }

    fn plan_panel(&self, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let selected = self.selected;
        let reviewing = self.reviewing;
        let action = plan.steps()[selected].action;
        let validation = plan.validate();
        let target = if action.combines() {
            plan.combine_target(selected)
        } else {
            None
        };
        let count = plan.steps().len();
        let view = cx.weak_entity();
        let list = uniform_list("rebase-steps", count, move |range, _, cx| {
            let Some(entity) = view.upgrade() else {
                return Vec::new();
            };
            let State::Loaded(plan) = &entity.read(cx).state else {
                return Vec::new();
            };
            range
                .map(|index| {
                    let step = &plan.steps()[index];
                    let commit = &step.commit;
                    let id = &commit.id;
                    let id = format!("{}…{}", &id[..8], &id[id.len() - 6..]);
                    let view = view.clone();
                    div()
                        .id(("rebase-step", index))
                        .role(gpui::Role::Button)
                        .aria_selected(index == selected)
                        .tab_stop(true)
                        .cursor_pointer()
                        .w_full()
                        .h(px(52.))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(rgb(if index == selected {
                            0x2a435d
                        } else {
                            0x18202a
                        }))
                        .border_b_1()
                        .border_color(rgb(0x293443))
                        .focus_visible(|style| style.bg(rgb(0x365476)))
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.select(index, cx));
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_sm().truncate().child(step.subject().to_owned()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(0x9fb6cc))
                                        .font_family(MONOSPACE_FONT)
                                        .child(id),
                                ),
                        )
                        .child(div().text_sm().flex_shrink_0().child(step.action.label()))
                })
                .collect()
        });

        let details = div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2()
            .bg(rgb(0x18202a))
            .child(
                div()
                    .text_sm()
                    .truncate()
                    .child(format!("Branch · {}", plan.branch)),
            )
            .child(
                div()
                    .text_xs()
                    .child(format!("{count} commits · Replay top to bottom")),
            )
            .children(
                [("Base", &plan.base), ("Tip", &plan.tip)].map(|(label, id)| {
                    div()
                        .flex()
                        .gap_2()
                        .text_xs()
                        .child(div().w(px(34.)).flex_shrink_0().child(label))
                        .child(
                            div()
                                .id(label)
                                .min_w_0()
                                .overflow_x_scroll()
                                .font_family(MONOSPACE_FONT)
                                .whitespace_nowrap()
                                .child(id.clone()),
                        )
                }),
            );

        let move_controls = div()
            .flex()
            .gap_1()
            .when(selected > 0, |bar| {
                bar.child(
                    control("move-up", "Move up")
                        .on_click(cx.listener(|view, _, _, cx| view.move_step(-1, cx))),
                )
            })
            .when(selected + 1 < count, |bar| {
                bar.child(
                    control("move-down", "Move down")
                        .on_click(cx.listener(|view, _, _, cx| view.move_step(1, cx))),
                )
            });

        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(details)
            .child(list.track_scroll(&self.scroll).w_full().min_h_0().flex_1())
            .child(
                div()
                    .id("rebase-actions")
                    .flex_shrink_0()
                    .max_h(gpui::relative(0.54))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .border_t_1()
                    .border_color(rgb(0x293443))
                    .when(!reviewing, |panel| {
                        panel
                            .child(move_controls)
                            .child(div().flex().flex_wrap().gap_1().children(Action::ALL.map(
                                |option| {
                                    control(option.label(), option.label())
                                        .aria_selected(action == option)
                                        .when(action == option, |button| button.bg(rgb(0x305374)))
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.set_action(option, cx)
                                        }))
                                },
                            )))
                            .when(action == Action::Reword, |panel| {
                                panel.child(
                                    div()
                                        .id("reword-message")
                                        .max_h(px(112.))
                                        .overflow_y_scroll()
                                        .child(self.message.clone()),
                                )
                            })
                    })
                    .children(target.map(|step| {
                        div()
                            .text_sm()
                            .child(format!("Combine into: {}", step.subject()))
                    }))
                    .when(reviewing && action == Action::Reword, |panel| {
                        panel.child(
                            div()
                                .id("review-message")
                                .max_h(px(112.))
                                .overflow_y_scroll()
                                .p_2()
                                .bg(rgb(0x18202a))
                                .text_sm()
                                .child(plan.steps()[selected].message().to_owned()),
                        )
                    })
                    .children(
                        validation
                            .err()
                            .map(|error| div().text_sm().text_color(rgb(0xffc585)).child(error)),
                    )
                    .when(self.confirming, |panel| {
                        panel.child(div().text_sm().text_color(rgb(0xffc585)).child(format!(
                            "Rewrite the local history of {} from the selected base?",
                            plan.branch
                        )))
                    })
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .when(reviewing, |bar| {
                                bar.child(control("edit-plan", "Edit plan").on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.reviewing = false;
                                        view.confirming = false;
                                        view.sync_message(cx);
                                        cx.notify();
                                    },
                                )))
                                .when(self.confirming, |bar| {
                                    bar.child(
                                        control("confirm-rebase", "Confirm rebase")
                                            .bg(rgb(0x655033))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                if view.confirming
                                                    && let State::Loaded(plan) = &view.state
                                                    && plan.validate().is_ok()
                                                {
                                                    cx.emit(StartRebase(plan.clone()));
                                                }
                                            })),
                                    )
                                })
                                .when(!self.confirming, |bar| {
                                    bar.child(
                                        control("start-rebase", "Start rebase")
                                            .bg(rgb(0x305374))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.confirming = true;
                                                cx.notify();
                                            })),
                                    )
                                })
                            })
                            .when(!reviewing, |bar| {
                                bar.child(control("reset-plan", "Reset plan").on_click(
                                    cx.listener(|view, _, _, cx| {
                                        if let State::Loaded(plan) = &mut view.state {
                                            plan.reset();
                                            view.selected = 0;
                                            view.scroll.scroll_to_item(0, ScrollStrategy::Top);
                                            cx.notify();
                                        }
                                    }),
                                ))
                                .when(validation.is_ok(), |bar| {
                                    bar.child(
                                        control("review-plan", "Review plan")
                                            .bg(rgb(0x305374))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.reviewing = true;
                                                cx.notify();
                                            })),
                                    )
                                })
                            }),
                    ),
            )
    }
}

impl Render for RebasePlanner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if self.reviewing {
            "Review rebase plan"
        } else {
            "Plan interactive rebase"
        };
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(div().px_3().py_2().text_lg().child(title))
            .child(match &self.state {
                #[cfg(not(target_arch = "wasm32"))]
                State::Loading => div().p_3().child("Reading commit range…"),
                State::Unavailable(message) => div().p_3().child(*message),
                State::Loaded(plan) => div().flex_1().min_h_0().child(self.plan_panel(plan, cx)),
            })
    }
}
