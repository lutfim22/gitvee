use std::rc::Rc;

use gpui::{
    Context, Entity, EventEmitter, IntoElement, Render, Window, div, prelude::*, px, rgb,
    uniform_list,
};

use crate::editor::conflict::{Choice, Conflict, blocks, choose, contains_markers};

use super::{control, text_field::TextField};

pub(super) enum ResolutionEvent {
    Staged,
    #[cfg(not(target_arch = "wasm32"))]
    Refreshed,
    #[cfg(target_arch = "wasm32")]
    Saved(String),
}
impl EventEmitter<ResolutionEvent> for Resolver {}

pub(super) struct Resolver {
    path: String,
    document: Conflict,
    source_lines: Rc<[Vec<String>; 2]>,
    draft: Entity<TextField>,
    saved: String,
    saved_once: bool,
    busy: bool,
    message: String,
    selected: usize,
    base_visible: bool,
    confirm_markers: bool,
    #[cfg(not(target_arch = "wasm32"))]
    confirm_external: bool,
    #[cfg(not(target_arch = "wasm32"))]
    root: std::path::PathBuf,
    #[cfg(not(target_arch = "wasm32"))]
    snapshot: crate::git::conflict::Snapshot,
}

impl Resolver {
    pub(super) fn new(
        path: Vec<u8>,
        #[cfg(not(target_arch = "wasm32"))] root: std::path::PathBuf,
        #[cfg(not(target_arch = "wasm32"))] snapshot: crate::git::conflict::Snapshot,
        #[cfg(target_arch = "wasm32")] document: Conflict,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let document = snapshot.document.clone();
        let source_lines = Rc::new([1, 2].map(|index| {
            document.sides[index]
                .as_deref()
                .unwrap_or("This version has no file.")
                .lines()
                .map(str::to_owned)
                .collect()
        }));
        let saved = document.original.clone();
        let draft = cx.new(|cx| TextField::new("Merge result", saved.clone(), cx).multiline());
        cx.observe(&draft, |view, _, cx| {
            view.confirm_markers = false;
            cx.notify();
        })
        .detach();
        Self {
            path: String::from_utf8_lossy(&path).into_owned(),
            document,
            source_lines,
            draft,
            saved,
            saved_once: false,
            busy: false,
            message: String::new(),
            selected: 0,
            base_visible: false,
            confirm_markers: false,
            #[cfg(not(target_arch = "wasm32"))]
            confirm_external: false,
            #[cfg(not(target_arch = "wasm32"))]
            root,
            #[cfg(not(target_arch = "wasm32"))]
            snapshot,
        }
    }

    pub(super) fn can_leave(&self, cx: &gpui::App) -> bool {
        !self.busy && self.draft.read(cx).value == self.saved
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.document.unsupported.is_some() {
            return;
        }
        let result = self.draft.read(cx).value.clone();
        #[cfg(target_arch = "wasm32")]
        {
            self.saved = result.clone();
            self.saved_once = true;
            self.message = "Saved to the practice working file.".into();
            cx.emit(ResolutionEvent::Saved(result));
            cx.notify();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = self.root.clone();
            let snapshot = self.snapshot.clone();
            let original = self.saved.clone();
            self.busy = true;
            self.message = "Saving resolution…".into();
            cx.notify();
            let save = cx.background_executor().spawn(async move {
                let outcome = crate::git::conflict::save(&root, &snapshot, &original, &result);
                (outcome, result)
            });
            cx.spawn(async move |view, cx| {
                let (outcome, result) = save.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    view.message = match outcome {
                        Ok(()) => {
                            view.saved = result;
                            view.saved_once = true;
                            "Saved to the working file.".into()
                        }
                        Err(error) => error.into(),
                    };
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn stage(&mut self, cx: &mut Context<Self>) {
        if !self.can_leave(cx) || !self.saved_once {
            return;
        }
        if !blocks(&self.saved).is_empty() {
            self.message = "Resolve every conflict block before staging.".into();
            cx.notify();
            return;
        }
        if contains_markers(&self.saved) && !self.confirm_markers {
            self.confirm_markers = true;
            self.message="Conflict markers remain. Edit the result, or confirm that the markers are intentional.".into();
            cx.notify();
            return;
        }
        #[cfg(target_arch = "wasm32")]
        cx.emit(ResolutionEvent::Staged);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = self.root.clone();
            let snapshot = self.snapshot.clone();
            let saved = self.saved.clone();
            let allow = self.confirm_markers;
            self.busy = true;
            self.message = "Staging resolution…".into();
            cx.notify();
            let stage = cx
                .background_executor()
                .spawn(async move { crate::git::conflict::stage(&root, &snapshot, &saved, allow) });
            cx.spawn(async move |view, cx| {
                let result = stage.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    match result {
                        Ok(()) => cx.emit(ResolutionEvent::Staged),
                        Err(error) => view.message = error.into(),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_external(&mut self, cx: &mut Context<Self>) {
        if !self.can_leave(cx) {
            return;
        }
        if !self.confirm_external {
            self.confirm_external = true;
            self.message =
                "The configured merge tool can edit and stage this file. Confirm to open it."
                    .into();
            cx.notify();
            return;
        }
        self.confirm_external = false;
        self.busy = true;
        self.message = "Waiting for the merge tool…".into();
        cx.notify();
        let root = self.root.clone();
        let snapshot = self.snapshot.clone();
        let run = cx
            .background_executor()
            .spawn(async move { crate::git::conflict::external_tool(&root, &snapshot) });
        cx.spawn(async move |view, cx| {
            let result = run.await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(()) => cx.emit(ResolutionEvent::Refreshed),
                    Err(error) => view.message = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let text = &self.draft.read(cx).value;
        let conflicts = blocks(text);
        let Some(block) = conflicts.get(self.selected.min(conflicts.len().saturating_sub(1)))
        else {
            return;
        };
        if !self.document.sides[1].as_ref().is_some_and(|side| {
            side.contains(&text[block.left.clone()])
                || side
                    .replace("\r\n", "\n")
                    .contains(&text[block.left.clone()].replace("\r\n", "\n"))
        }) || !self.document.sides[2].as_ref().is_some_and(|side| {
            side.contains(&text[block.right.clone()])
                || side
                    .replace("\r\n", "\n")
                    .contains(&text[block.right.clone()].replace("\r\n", "\n"))
        }) {
            self.message =
                "The marked text differs from the saved source versions. Edit the result directly."
                    .into();
            cx.notify();
            return;
        }
        let result = choose(text, block, choice);
        self.draft
            .update(cx, |draft, cx| draft.set_value(result, cx));
        self.message.clear();
        cx.notify();
    }

    fn sources(&self) -> impl IntoElement {
        let sources = self.source_lines.clone();
        let syntax = super::super::diff::syntax_path(&self.path);
        let rows = sources[0].len().max(sources[1].len());
        div()
            .flex()
            .flex_col()
            .h(px(56. + rows.clamp(2, 6) as f32 * 22.))
            .flex_shrink_0()
            .bg(rgb(0x17222d))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(self.document.labels.iter().map(|label| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .p_2()
                            .text_xs()
                            .text_color(rgb(0x9fbcd5))
                            .child(label.clone())
                    })),
            )
            .child(
                uniform_list("conflict-source-lines", rows, move |range, _, _| {
                    range
                        .map(|index| {
                            div()
                                .flex()
                                .h(px(22.))
                                .children(sources.iter().map(|lines| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .px_2()
                                        .border_r_1()
                                        .border_color(rgb(0x354555))
                                        .font_family(super::super::MONOSPACE_FONT)
                                        .text_xs()
                                        .child(
                                            div()
                                                .flex()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .w(px(30.))
                                                        .flex_shrink_0()
                                                        .text_color(rgb(0x93aaba))
                                                        .child((index + 1).to_string()),
                                                )
                                                .child(div().min_w_0().truncate().children(
                                                    lines.get(index).map(|line| {
                                                        if syntax && line.len() < 250 {
                                                            super::super::diff::highlight(line)
                                                                .into_any_element()
                                                        } else {
                                                            div()
                                                                .child(line.clone())
                                                                .into_any_element()
                                                        }
                                                    }),
                                                )),
                                        )
                                }))
                        })
                        .collect()
                })
                .flex_1()
                .min_h_0(),
            )
    }

    fn source(&self, index: usize, label: String) -> impl IntoElement {
        let text = self.document.sides[index]
            .as_deref()
            .unwrap_or("This version has no file.");
        let mut excerpt = String::new();
        for (line, content) in text.lines().take(160).enumerate() {
            use std::fmt::Write;
            let _ = writeln!(
                excerpt,
                "{:>3}  {}",
                line + 1,
                content.chars().take(600).collect::<String>()
            );
        }
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(rgb(0x17222d))
            .border_1()
            .border_color(rgb(0x354555))
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(0x9fbcd5))
                    .child(label),
            )
            .child(
                div()
                    .id(("conflict-source", index))
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .p_2()
                    .font_family(super::super::MONOSPACE_FONT)
                    .text_xs()
                    .child(excerpt),
            )
    }
}

impl Render for Resolver {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = &self.draft.read(cx).value;
        let blocks = blocks(text);
        let count = blocks.len();
        let selected = self.selected.min(count.saturating_sub(1));
        let dirty = text != &self.saved;
        let enabled = !self.busy && self.document.unsupported.is_none();
        let summary = if count > 0 {
            format!("Conflict {} of {count}", selected + 1)
        } else {
            "No marked blocks".into()
        };
        let mut body = div()
            .id("conflict-editor")
            .size_full()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .child(div().flex_shrink_0().text_lg().child("Resolve conflict"))
            .child(
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .truncate()
                    .child(self.path.clone()),
            )
            .children(
                self.document
                    .unsupported
                    .map(|message| div().text_sm().child(message)),
            )
            .when(!self.message.is_empty(), |view| {
                view.child(div().text_sm().child(self.message.clone()))
            })
            .child(self.sources())
            .when(self.base_visible, |view| {
                view.child(
                    div()
                        .flex()
                        .h(px(90.))
                        .flex_shrink_0()
                        .child(self.source(0, "Index stage 1 · Base".into())),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        control(
                            "toggle-base",
                            if self.base_visible {
                                "Hide base"
                            } else {
                                "Show base"
                            },
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.base_visible = !view.base_visible;
                            cx.notify();
                        })),
                    )
                    .child(div().text_sm().child(summary)),
            );
        #[cfg(not(target_arch = "wasm32"))]
        if !dirty && !self.busy {
            body = body.child(
                control(
                    "external-merge-tool",
                    if self.confirm_external {
                        "Confirm external tool"
                    } else {
                        "Open external merge tool"
                    },
                )
                .on_click(cx.listener(|view, _, _, cx| view.open_external(cx))),
            );
        }
        if !enabled {
            return body;
        }
        if let Some(block) = blocks.get(selected) {
            let excerpt = text[block.range.clone()]
                .lines()
                .take(10)
                .collect::<Vec<_>>()
                .join("\n");
            body = body
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .when(count > 1, |row| {
                            row.child(control("previous-conflict", "Previous").on_click(
                                cx.listener(move |view, _, _, cx| {
                                    view.selected = selected.saturating_sub(1);
                                    cx.notify();
                                }),
                            ))
                            .child(
                                control("next-conflict", "Next").on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.selected = (selected + 1).min(count - 1);
                                        cx.notify();
                                    },
                                )),
                            )
                        })
                        .children(
                            [
                                (Choice::Left, "Accept left"),
                                (Choice::Right, "Accept right"),
                                (Choice::Both, "Accept both"),
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(index, (choice, label))| {
                                control(("accept-conflict", index), label).on_click(
                                    cx.listener(move |view, _, _, cx| view.pick(choice, cx)),
                                )
                            }),
                        ),
                )
                .when(count > 1, |view| {
                    view.child(div().text_xs().text_color(rgb(0x9fbcd5)).child(excerpt))
                });
        }
        body.child(div().flex_shrink_0().text_sm().child("Merge result"))
            .child(
                div()
                    .id("editable-resolution")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .child(self.draft.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        control("save-resolution", "Save result")
                            .on_click(cx.listener(|view, _, _, cx| view.save(cx))),
                    )
                    .when(self.saved_once && !dirty, |row| {
                        row.child(
                            control(
                                "stage-resolution",
                                if self.confirm_markers {
                                    "Stage with markers"
                                } else {
                                    "Stage resolution"
                                },
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.stage(cx))),
                        )
                    })
                    .when(dirty, |row| {
                        row.child(control("discard-resolution", "Discard draft").on_click(
                            cx.listener(|view, _, _, cx| {
                                view.draft.update(cx, |draft, cx| {
                                    draft.set_value(view.saved.clone(), cx)
                                });
                                view.message = "Restored the last saved result.".into();
                                cx.notify();
                            }),
                        ))
                    }),
            )
    }
}
