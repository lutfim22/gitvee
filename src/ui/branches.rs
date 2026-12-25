use std::rc::Rc;

use gpui::{
    Context, EventEmitter, FocusHandle, IntoElement, Render, Window, div, prelude::*, px, rgb,
    uniform_list,
};

use crate::domain::{Reference, ReferenceKind, References};

use super::{control, viewport_scroll::ViewportScroll};

const ROW_HEIGHT: f32 = 36.0;

pub(super) struct ReferenceSelected(pub(super) Reference);
impl EventEmitter<ReferenceSelected> for BranchesView {}

pub(super) struct BranchesView {
    references: Option<Rc<References>>,
    error: Option<&'static str>,
    expanded: [bool; 5],
    scroll: ViewportScroll,
    filter: String,
    filter_focus: FocusHandle,
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct ReferenceState {
    filter: String,
    references: Option<Rc<References>>,
    error: Option<&'static str>,
    expanded: [bool; 5],
    scroll: ViewportScroll,
}

enum Row {
    Group {
        index: usize,
        count: usize,
        expanded: bool,
    },
    Empty(&'static str),
    Reference(usize),
}

impl BranchesView {
    pub(super) fn new(initial: Option<References>, cx: &mut Context<Self>) -> Self {
        Self {
            references: initial.map(Rc::new),
            error: None,
            expanded: [true, false, false, false, false],
            filter: String::new(),
            filter_focus: cx.focus_handle().tab_stop(true),
            scroll: ViewportScroll::new(cx.focus_handle().tab_stop(true)),
        }
    }

    pub(super) fn update_references(&mut self, references: References, cx: &mut Context<Self>) {
        self.references = Some(references.into());
        self.error = None;
        cx.notify();
    }

    pub(super) fn show(&mut self, references: References, cx: &mut Context<Self>) {
        self.references = Some(Rc::new(references));
        self.error = None;
        self.filter.clear();
        self.scroll.reset();
        cx.notify();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn snapshot(&self) -> ReferenceState {
        ReferenceState {
            filter: self.filter.clone(),
            references: self.references.clone(),
            error: self.error,
            expanded: self.expanded,
            scroll: self.scroll.clone(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn restore(&mut self, state: ReferenceState, cx: &mut Context<Self>) {
        self.filter = state.filter;
        self.references = state.references;
        self.error = state.error;
        self.expanded = state.expanded;
        self.scroll = state.scroll;
        cx.notify();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_error(&mut self, error: crate::git::MetadataError, cx: &mut Context<Self>) {
        self.references = None;
        self.error = Some(match error {
            crate::git::MetadataError::OutputLimit => "The reference list exceeds the read limit.",
            _ => "Could not read references. Try reopening the repository.",
        });
        cx.notify();
    }
}

impl Render for BranchesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div().flex_1().min_h_0().flex().text_sm().bg(rgb(0x18202a));
        let Some(references) = self.references.clone() else {
            return panel.child(
                div().px_4().py_3().text_color(rgb(0x9baec3)).child(
                    self.error
                        .unwrap_or("Open a repository to view references."),
                ),
            );
        };
        let filter = self.filter.to_lowercase();
        let mut rows = Vec::new();
        for (index, kind) in ReferenceKind::ALL.into_iter().enumerate() {
            let expanded = self.expanded[index] || !filter.is_empty();
            let header = rows.len();
            rows.push(Row::Group {
                index,
                count: 0,
                expanded,
            });
            let mut count = 0;
            for (index, _) in references.entries.iter().enumerate().filter(|(_, entry)| {
                entry.kind == kind
                    && (filter.is_empty() || entry.name.to_lowercase().contains(&filter))
            }) {
                count += 1;
                if expanded {
                    rows.push(Row::Reference(index));
                }
            }
            rows[header] = Row::Group {
                index,
                count,
                expanded,
            };
            if expanded && count == 0 {
                let message = if references.unavailable.contains(&kind) {
                    "Could not read this group."
                } else if !filter.is_empty() {
                    "No matches"
                } else if kind == ReferenceKind::Branch {
                    "No local branches"
                } else {
                    "Nothing to show"
                };
                rows.push(Row::Empty(message));
            }
        }

        let entity = cx.weak_entity();
        let list = uniform_list("reference-list", rows.len(), move |range, _, _| {
            range
                .map(|row| {
                    let view = entity.clone();
                    match rows[row] {
                        Row::Group {
                            index,
                            count,
                            expanded,
                        } => {
                            let symbol = if expanded { "−" } else { "+" };
                            let name = ReferenceKind::ALL[index].label();
                            control(("reference-group", index), format!("{symbol}  {name}"))
                                .aria_expanded(expanded)
                                .justify_start()
                                .w_full()
                                .bg(rgb(0x1d2734))
                                .child(
                                    div()
                                        .ml_auto()
                                        .text_xs()
                                        .text_color(rgb(0x9baec3))
                                        .child(count.to_string()),
                                )
                                .on_click(move |_, _, cx| {
                                    let _ = view.update(cx, |view, cx| {
                                        view.expanded[index] = !view.expanded[index];
                                        cx.notify();
                                    });
                                })
                        }
                        Row::Empty(message) => div()
                            .id(("reference-empty", row))
                            .flex()
                            .items_center()
                            .px_4()
                            .text_color(rgb(0x9baec3))
                            .child(message),
                        Row::Reference(index) => {
                            let reference = &references.entries[index];
                            let activate = reference.clone();
                            control(("reference", index), reference.name.clone())
                                .justify_start()
                                .w_full()
                                .pl_5()
                                .bg(rgb(if reference.is_current {
                                    0x223852
                                } else {
                                    0x18202a
                                }))
                                .when(reference.is_current, |entry| {
                                    entry.child(
                                        div()
                                            .ml_auto()
                                            .text_xs()
                                            .flex_shrink_0()
                                            .text_color(rgb(0x9dc8ff))
                                            .child("Current"),
                                    )
                                })
                                .on_click(move |_, _, cx| {
                                    let _ = view.update(cx, |_, cx| {
                                        cx.emit(ReferenceSelected(activate.clone()))
                                    });
                                })
                        }
                    }
                    .h(px(ROW_HEIGHT))
                })
                .collect()
        })
        .size_full()
        .track_scroll(&self.scroll.list);
        panel.flex_col().child(self.filter_bar(cx)).child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(
                    self.scroll
                        .viewport("references", "Repository references", ROW_HEIGHT)
                        .child(list),
                )
                .child(self.scroll.rail(ROW_HEIGHT)),
        )
    }
}

impl BranchesView {
    fn filter_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.filter_focus.clone();
        let label = if self.filter.is_empty() {
            "Filter references".into()
        } else {
            self.filter.clone()
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .child(
                div()
                    .id("reference-filter")
                    .track_focus(&self.filter_focus)
                    .role(gpui::Role::TextInput)
                    .aria_label("Filter references")
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(rgb(0x11161d))
                    .focus_visible(|style| style.bg(rgb(0x27354b)))
                    .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                        focus.focus(window, cx)
                    })
                    .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        match key.key.as_str() {
                            "backspace" => {
                                view.filter.pop();
                            }
                            "escape" if !view.filter.is_empty() => view.filter.clear(),
                            _ if !key.modifiers.control
                                && !key.modifiers.platform
                                && !key.modifiers.alt =>
                            {
                                let Some(character) = key
                                    .key_char
                                    .as_deref()
                                    .filter(|text| !text.chars().any(char::is_control))
                                else {
                                    return;
                                };
                                if view.filter.len() + character.len() > 128 {
                                    return;
                                }
                                view.filter.push_str(character);
                            }
                            _ => return,
                        }
                        view.scroll.reset();
                        window.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(div().truncate().child(label)),
            )
            .when(!self.filter.is_empty(), |bar| {
                bar.child(control("clear-filter", "Clear").on_click(cx.listener(
                    |view, _, _, cx| {
                        view.filter.clear();
                        view.scroll.reset();
                        cx.notify();
                    },
                )))
            })
    }
}
