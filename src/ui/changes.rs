#[cfg(target_arch = "wasm32")]
pub(super) mod fixture;
mod text_field;

use super::{BORDER_COLOR, PANE_COLOR, control, diff::DiffView};
use crate::domain::operations::{Action, Area, FileChange, Request, Status};
use gpui::{Context, Entity, IntoElement, Render, Window, div, prelude::*, px, rgb};
use std::sync::Arc;
use text_field::TextField;

const PAGE: usize = 32;

pub(super) struct Changes {
    #[cfg(not(target_arch = "wasm32"))]
    root: std::path::PathBuf,
    #[cfg(target_arch = "wasm32")]
    practice: fixture::Practice,
    state: Option<Arc<Status>>,
    pub busy: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub changed: bool,
    note: String,
    menu: bool,
    form: Option<Action>,
    input: Option<Entity<TextField>>,
    remote: String,
    selected: Option<FileChange>,
    diff: Entity<DiffView>,
    page: usize,
}

impl Changes {
    pub fn new(
        #[cfg(not(target_arch = "wasm32"))] root: std::path::PathBuf,
        #[cfg(target_arch = "wasm32")] practice: fixture::Practice,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            #[cfg(not(target_arch = "wasm32"))]
            root,
            #[cfg(target_arch = "wasm32")]
            practice,
            state: None,
            busy: false,
            #[cfg(not(target_arch = "wasm32"))]
            changed: false,
            note: String::new(),
            menu: false,
            form: None,
            input: None,
            remote: String::new(),
            selected: None,
            diff: cx.new(DiffView::new),
            page: 0,
        };
        panel.run(None, cx);
        panel
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn snapshot(&self) -> Option<&Status> {
        self.state.as_deref()
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn practice(&self) -> &fixture::Practice {
        &self.practice
    }

    fn overview(&mut self) {
        self.menu = false;
        self.form = None;
        self.input = None;
        self.selected = None;
    }

    fn run(&mut self, request: Option<Request>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.overview();
        #[cfg(target_arch = "wasm32")]
        {
            self.note = match request {
                Some(req) => match self.practice.apply(&req) {
                    Ok(()) => format!(
                        "{} completed in the practice repository.",
                        req.action.label()
                    ),
                    Err(error) => error.into(),
                },
                None => String::new(),
            };
            self.state = Some(Arc::new(self.practice.state.clone()));
            self.page = 0;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let expected = self.state.clone();
            let root = self.root.clone();
            self.busy = true;
            self.note = request.as_ref().map_or_else(
                || "Reading working tree…".into(),
                |req| format!("Running {}…", req.action.label()),
            );
            self.changed |= request.is_some();
            let read = cx.background_executor().spawn(async move {
                use crate::git::operations::{execute, status};
                let outcome = request.map(|req| {
                    expected
                        .as_deref()
                        .ok_or("Refresh before running this operation.")
                        .and_then(|state| execute(&root, state, &req))
                        .map(|()| req.action)
                });
                (outcome, status(&root))
            });
            cx.spawn(async move |view, cx| {
                let (outcome, status) = read.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    view.page = 0;
                    view.note = match outcome {
                        Some(Ok(action)) => format!("{} completed.", action.label()),
                        Some(Err(e)) => e.into(),
                        None => String::new(),
                    };
                    match status {
                        Ok(state) => view.state = Some(Arc::new(state)),
                        Err(e) => {
                            view.state = None;
                            view.note.push_str(&format!(" {e}"));
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn open_file(&mut self, file: FileChange, cx: &mut Context<Self>) {
        self.selected = Some(file.clone());
        let title = String::from_utf8_lossy(&file.path).into_owned();
        self.diff
            .update(cx, |v, _| v.set_comparison(format!("{:?}", file.area)));
        #[cfg(target_arch = "wasm32")]
        self.diff.update(cx, |v, cx| {
            v.show_lines(title, self.practice.patch(&file), cx)
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.busy = true;
            self.diff.update(cx, |v, cx| {
                v.show_message(title.clone(), "Reading diff…", cx)
            });
            let root = self.root.clone();
            let read = cx
                .background_executor()
                .spawn(async move { crate::git::operations::patch(&root, &file) });
            cx.spawn(async move |view, cx| {
                let patch = read.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    view.diff.update(cx, |v, cx| match patch {
                        Ok(lines) => v.show_lines(title, lines, cx),
                        Err(e) => v.show_message(title, e, cx),
                    });
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn choose(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.note.clear();
        self.form = Some(action);
        self.menu = false;
        self.input = action.field().map(|label| {
            #[cfg(target_arch = "wasm32")]
            let value = self.practice.suggestion(action);
            #[cfg(not(target_arch = "wasm32"))]
            let value = String::new();
            cx.new(|cx| TextField::new(label, value, cx))
        });
        self.remote = self
            .state
            .as_ref()
            .and_then(|s| {
                s.upstream
                    .as_ref()
                    .map(|(remote, _)| remote)
                    .filter(|r| s.remotes.contains(r))
                    .or_else(|| s.remotes.first())
            })
            .cloned()
            .unwrap_or_default();
        cx.notify();
    }

    fn form(&self, action: Action, state: &Status, cx: &mut Context<Self>) -> impl IntoElement {
        let field = self.input.clone();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .max_w(px(680.))
            .p_4()
            .child(div().text_lg().child(action.label()))
            .child(action.effect())
            .children(
                action
                    .field()
                    .map(|label| div().text_sm().text_color(rgb(0xa9bdd0)).child(label)),
            )
            .children(field)
            .when(matches!(action, Action::Pull | Action::Push), |form| {
                form.child(format!(
                    "Remote branch: {}/{}",
                    self.remote,
                    state.remote_branch(&self.remote).unwrap_or_default()
                ))
            })
            .when(action.remote(), |form| {
                form.child(div().child("Remote"))
                    .child(div().flex().flex_wrap().gap_1().children(
                        state.remotes.iter().enumerate().map(|(i, name)| {
                            let name = name.clone();
                            control(("remote", i), name.clone())
                                .when(self.remote == name, |v| v.bg(rgb(0x305374)))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.remote = name.clone();
                                    cx.notify();
                                }))
                        }),
                    ))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        control("confirm-operation", format!("Confirm {}", action.label()))
                            .bg(rgb(0x275875))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                let argument = view
                                    .input
                                    .as_ref()
                                    .map(|i| i.read(cx).value.clone())
                                    .unwrap_or_else(|| view.remote.clone());
                                if action.field().is_some() && argument.trim().is_empty() {
                                    view.note = "Enter a value first.".into();
                                    cx.notify();
                                    return;
                                }
                                view.run(
                                    Some(Request {
                                        action,
                                        argument,
                                        file: None,
                                    }),
                                    cx,
                                );
                            })),
                    )
                    .child(control("cancel-operation", "Cancel").on_click(cx.listener(
                        |view, _, _, cx| {
                            view.overview();
                            view.note.clear();
                            cx.notify();
                        },
                    ))),
            )
    }

    fn file_rows(&self, state: &Status, cx: &mut Context<Self>) -> impl IntoElement {
        let start = self.page * PAGE;
        let mut list = div()
            .id("changes-files")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3();
        if state.files.is_empty() {
            return list.child("Working tree clean.");
        }
        let page =
            &state.files[start.min(state.files.len())..(start + PAGE).min(state.files.len())];
        for (area, label) in [
            (Area::Conflict, "Conflicts"),
            (Area::Staged, "Staged"),
            (Area::Unstaged, "Unstaged"),
            (Area::Untracked, "Untracked"),
        ] {
            let files = page.iter().enumerate().filter(|(_, row)| row.area == area);
            if !page.iter().any(|row| row.area == area) {
                continue;
            }
            list = list.child(
                div()
                    .py_2()
                    .text_sm()
                    .text_color(rgb(0x9fb9cf))
                    .child(label),
            );
            for (index, file) in files {
                let file = file.clone();
                let path = String::from_utf8_lossy(&file.path).into_owned();
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(rgb(BORDER_COLOR))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(0x8cc7b2))
                                .child(file.code.to_string()),
                        )
                        .child(
                            control(("view-work-file", index), path.clone())
                                .flex_1()
                                .aria_label(format!("Review {path}"))
                                .on_click(cx.listener({
                                    let file = file.clone();
                                    move |view, _, _, cx| view.open_file(file.clone(), cx)
                                })),
                        )
                        .when(
                            area != Area::Conflict
                                && state.operation.is_none()
                                && !state.files.iter().any(|f| f.area == Area::Conflict),
                            |row| {
                                let action = if area == Area::Staged {
                                    Action::Unstage
                                } else {
                                    Action::Stage
                                };
                                row.child(control(("stage-file", index), action.label()).on_click(
                                    cx.listener(move |view, _, _, cx| {
                                        view.run(
                                            Some(Request {
                                                action,
                                                argument: String::new(),
                                                file: Some(file.clone()),
                                            }),
                                            cx,
                                        )
                                    }),
                                ))
                            },
                        ),
                );
            }
        }
        list
    }
}

impl Render for Changes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .bg(rgb(0x111922))
            .text_color(rgb(0xe3edf7));
        #[cfg(target_arch = "wasm32")]
        let name = "Practice repository".to_string();
        #[cfg(not(target_arch = "wasm32"))]
        let name = self
            .root
            .file_name()
            .unwrap_or(self.root.as_os_str())
            .to_string_lossy()
            .into_owned();
        let state = self.state.clone();
        let checkout = state
            .as_ref()
            .and_then(|s| {
                s.branch.clone().or_else(|| {
                    s.head
                        .as_ref()
                        .map(|head| format!("Detached · {}", &head[..12]))
                })
            })
            .unwrap_or_default();
        panel = panel.child(
            div()
                .flex_shrink_0()
                .p_3()
                .bg(rgb(PANE_COLOR))
                .child(div().text_lg().child("Working tree"))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(0xa9bdd0))
                        .child(format!("{name}  /  {checkout}")),
                ),
        );
        if !self.note.is_empty() {
            panel = panel.child(div().px_3().py_1().text_sm().child(self.note.clone()));
        }
        if self.busy && self.selected.is_none() {
            return panel;
        }
        let Some(state) = state else {
            return panel.child(
                control("retry-changes", "Refresh")
                    .on_click(cx.listener(|v, _, _, cx| v.run(None, cx))),
            );
        };
        if let Some(action) = self.form {
            return panel.child(
                div()
                    .id("operation-form")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.form(action, &state, cx)),
            );
        }
        if self.selected.is_some() {
            return panel
                .child(
                    control("back-files", "Back to changes").on_click(cx.listener(
                        |v, _, _, cx| {
                            if !v.busy {
                                v.selected = None;
                                cx.notify();
                            }
                        },
                    )),
                )
                .child(div().flex_1().min_h_0().child(self.diff.clone()));
        }
        if let Some(operation) = state.operation {
            let message = match operation {
                crate::domain::operations::InProgress::External => {
                    "Finish the existing Git operation in your Git tool, then refresh.".to_owned()
                }
                _ if state.files.iter().any(|f| f.area == Area::Conflict) => format!(
                    "{operation:?} in progress · Resolve and stage conflicts in your Git tool, then refresh."
                ),
                _ => format!("{operation:?} in progress · Open Actions to continue or abort."),
            };
            panel = panel.child(div().px_3().py_2().text_sm().child(message));
        } else if state.files.iter().any(|f| f.area == Area::Conflict) {
            panel =
                panel.child(div().p_2().child(
                    "Resolve conflicts and stage the files in your Git tool, then refresh.",
                ));
        }
        if self.menu {
            return panel
                .child(
                    control("back-operations", "Back to changes").on_click(cx.listener(
                        |v, _, _, cx| {
                            v.menu = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    div()
                        .id("operation-list")
                        .min_h_0()
                        .overflow_y_scroll()
                        .p_3()
                        .child(
                            div().flex().flex_wrap().gap_2().children(
                                Action::REPOSITORY
                                    .into_iter()
                                    .filter(|a| a.available(&state))
                                    .map(|action| {
                                        control(
                                            ("choose-operation", action as usize),
                                            action.label(),
                                        )
                                        .on_click(
                                            cx.listener(move |v, _, _, cx| v.choose(action, cx)),
                                        )
                                    }),
                            ),
                        ),
                );
        }
        let toolbar = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .p_2()
            .child(
                control("open-operations", "Actions").on_click(cx.listener(|v, _, _, cx| {
                    v.menu = true;
                    cx.notify();
                })),
            )
            .child(
                control("refresh-changes", "Refresh")
                    .on_click(cx.listener(|v, _, _, cx| v.run(None, cx))),
            )
            .when(self.page > 0, |bar| {
                bar.child(control("previous-files", "Previous").on_click(cx.listener(
                    |v, _, _, cx| {
                        v.page -= 1;
                        cx.notify();
                    },
                )))
            })
            .when((self.page + 1) * PAGE < state.files.len(), |bar| {
                bar.child(
                    control("next-files", "Next").on_click(cx.listener(|v, _, _, cx| {
                        v.page += 1;
                        cx.notify();
                    })),
                )
            });
        #[cfg(target_arch = "wasm32")]
        let toolbar =
            toolbar.when(
                state.operation.is_some() && state.files.iter().any(|f| f.area == Area::Conflict),
                |bar| {
                    bar.child(control("resolve-practice", "Simulate resolution").on_click(
                        cx.listener(|v, _, _, cx| {
                            v.practice.resolve();
                            v.run(None, cx);
                        }),
                    ))
                },
            );
        panel.child(toolbar).child(self.file_rows(&state, cx))
    }
}
