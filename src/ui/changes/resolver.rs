use std::rc::Rc;

use gpui::{
    Context, Div, Entity, EventEmitter, IntoElement, Pixels, Render, ScrollHandle, Window, div,
    point, prelude::*, px, rgb, uniform_list,
};

use crate::editor::conflict::{Conflict, Draft, Region, blocks, contains_markers, line_at};

use super::{control, text_field::TextField};
use crate::ui::splitter::{Axis, resize_handle};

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
    model: Draft,
    saved_draft: Draft,
    output_scroll: ScrollHandle,
    source_scroll: gpui::UniformListScrollHandle,
    sources_height: Option<Pixels>,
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
        let model = Draft::from_conflict(&document);
        let draft = cx.new(|cx| TextField::new("Merge result", model.text.clone(), cx).multiline());

        cx.observe(&draft, |view, input, cx| {
            let value = &input.read(cx).value;
            if value != &view.model.text {
                view.model.edit(value.clone(), view.selected);
                view.confirm_markers = false;
                view.message.clear();
                view.highlight(cx);
            }

            cx.notify();
        })
        .detach();
        Self {
            path: String::from_utf8_lossy(&path).into_owned(),
            document,
            source_lines,
            draft,
            saved,
            saved_draft: model.clone(),
            model,
            output_scroll: ScrollHandle::new(),
            source_scroll: gpui::UniformListScrollHandle::new(),
            sources_height: None,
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

    pub(super) fn can_leave(&self) -> bool {
        !self.busy && self.model == self.saved_draft
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.document.unsupported.is_some() {
            return;
        }
        if self.model.unresolved() > 0 {
            self.message = "Choose a side or edit the output for each conflict.".into();
            cx.notify();
            return;
        }
        let model = self.model.clone();
        let result = model.text.clone();
        #[cfg(target_arch = "wasm32")]
        {
            self.saved_draft = model;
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
                            view.saved_draft = model;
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
        if !self.can_leave() || !self.saved_once {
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
        if !self.can_leave() {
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

    pub(super) fn busy(&self) -> bool {
        self.busy
    }

    fn highlight(&self, cx: &mut Context<Self>) {
        let lines = self.model.regions.get(self.selected).map(|region| {
            let start = line_at(&self.model.text, region.output.start);
            start
                ..(start
                    + self.model.text[region.output.clone()]
                        .lines()
                        .count()
                        .max(1))
        });
        self.draft
            .update(cx, |draft, cx| draft.highlight_lines(lines, cx));
    }

    pub(super) fn navigate(&mut self, selected: usize, cx: &mut Context<Self>) {
        self.selected = selected;
        self.highlight(cx);
        self.source_scroll
            .scroll_to_item(0, gpui::ScrollStrategy::Top);
        if let Some(region) = self.model.regions.get(selected) {
            let line = line_at(&self.model.text, region.output.start);
            self.output_scroll
                .set_offset(point(px(0.), px(-(line.saturating_sub(2) as f32) * 20.)));
        }
        cx.notify();
    }

    fn toggle(&mut self, side: usize, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.model.toggle(self.selected, side);
        let text = self.model.text.clone();
        self.draft.update(cx, |draft, cx| draft.set_value(text, cx));
        self.navigate(self.selected, cx);
        self.message.clear();
    }

    fn sources(
        &self,
        active: Option<&Region>,
        max_height: Pixels,
        cx: &mut Context<Self>,
    ) -> (Div, Pixels) {
        let sources = self.source_lines.clone();
        let ranges = active.map_or([None, None], |region| region.source_rows.clone());
        let offsets = ranges.each_ref().map(|range| {
            range
                .as_ref()
                .map_or(0, |range| range.start.saturating_sub(2))
        });
        let gaps = ranges.each_ref().map(|range| {
            range
                .as_ref()
                .filter(|range| range.is_empty())
                .map(|range| range.start)
        });
        let rows = (0..2)
            .map(|side| {
                sources[side].len().saturating_sub(offsets[side])
                    + usize::from(gaps[side].is_some())
            })
            .max()
            .unwrap_or(0);
        let syntax = super::super::diff::syntax_path(&self.path);
        let choices = active.map_or([false; 2], |region| region.choices);
        let enabled = !self.busy
            && self.document.unsupported.is_none()
            && active.is_some_and(|r| !r.manual && r.source_rows.iter().all(Option::is_some));
        let labels = self.document.labels.each_ref().map(|label| {
            if let Some((title, id)) = label.rsplit_once(" · ")
                && matches!(id.len(), 6 | 12)
                && id.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                (title, Some(id))
            } else {
                (label.as_str(), None)
            }
        });
        let header_height = if labels.iter().any(|(_, id)| id.is_some()) {
            80.
        } else {
            64.
        };
        let height = self
            .sources_height
            .unwrap_or(px(header_height + rows.clamp(2, 7) as f32 * 25.))
            .clamp(px(105.), max_height);
        let view = cx.weak_entity();
        let sources_panel = div()
            .flex()
            .flex_col()
            .h(height)
            .flex_shrink_0()
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(0x16212c))
            .child(div().flex().children(labels.into_iter().enumerate().map(
                |(side, (label, id))| {
                    let short = if side == 0 {
                        "Left source"
                    } else {
                        "Right source"
                    };
                    let (heading, label) = label
                        .split_once(" · ")
                        .filter(|(stage, _)| {
                            id.is_some() && matches!(*stage, "Stage 2" | "Stage 3")
                        })
                        .map_or_else(
                            || (short.to_owned(), label),
                            |(stage, label)| (format!("{short} · {stage}"), label),
                        );
                    div()
                        .w(gpui::relative(0.5))
                        .flex_shrink_0()
                        .min_w_0()
                        .p_2()
                        .border_r_1()
                        .border_color(rgb(0x354555))
                        .child(
                            div()
                                .text_sm()
                                .when(id.is_some(), |heading| {
                                    heading.text_xs().whitespace_nowrap()
                                })
                                .child(heading),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x9fbcd5))
                                .truncate()
                                .child(label.to_owned()),
                        )
                        .children(id.map(|id| {
                            div()
                                .text_xs()
                                .text_color(rgb(0x9fbcd5))
                                .font_family(super::super::MONOSPACE_FONT)
                                .child(id.to_owned())
                        }))
                },
            )))
            .child(
                uniform_list("conflict-source-lines", rows.max(1), move |range, _, _| {
                    range
                        .map(|row| {
                            div()
                                .w_full()
                                .flex()
                                .h(px(25.))
                                .children((0..2).map(|side| {
                                    let position = offsets[side] + row;
                                    let gap = gaps[side] == Some(position);
                                    let index = position
                                        - usize::from(gaps[side].is_some_and(|gap| position > gap));
                                    let active = gap
                                        || ranges[side]
                                            .as_ref()
                                            .is_some_and(|range| range.contains(&index));
                                    let first = gap
                                        || ranges[side].as_ref().is_some_and(|range| {
                                            !range.is_empty() && index == range.start
                                        });
                                    let tint = if side == 0 { 0x274658 } else { 0x504331 };
                                    let accent = if side == 0 { 0xa4ddeb } else { 0xf3ce9d };
                                    let view = view.clone();
                                    let line = if gap { None } else { sources[side].get(index) };
                                    div()
                                        .id(("conflict-source-row", side * rows.max(1) + row))
                                        .w(gpui::relative(0.5))
                                        .flex_shrink_0()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .bg(rgb(if active { tint } else { 0x16212c }))
                                        .border_r_1()
                                        .border_color(rgb(0x354555))
                                        .when(enabled && first, |cell| {
                                            let view = view.clone();
                                            cell.cursor_pointer().on_click(move |_, _, cx| {
                                                let _ = view
                                                    .update(cx, |view, cx| view.toggle(side, cx));
                                            })
                                        })
                                        .child(div().w(px(24.)).flex_shrink_0().children(
                                            (enabled && first).then(|| {
                                                let checked = choices[side];
                                                let key_view = view.clone();
                                                let label = if side == 0 {
                                                    "Include left block"
                                                } else {
                                                    "Include right block"
                                                };
                                                div()
                                                    .id(("include-side", side))
                                                    .role(gpui::Role::CheckBox)
                                                    .aria_label(format!(
                                                        "{label}, {}",
                                                        if checked {
                                                            "checked"
                                                        } else {
                                                            "unchecked"
                                                        }
                                                    ))
                                                    .tab_stop(true)
                                                    .cursor_pointer()
                                                    .w_full()
                                                    .h(px(25.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .focus_visible(|style| style.bg(rgb(0x324f65)))
                                                    .child(
                                                        div()
                                                            .size(px(13.))
                                                            .rounded_sm()
                                                            .border_1()
                                                            .border_color(rgb(accent))
                                                            .when(checked, |mark| {
                                                                mark.bg(rgb(accent))
                                                                    .text_color(rgb(0x10202c))
                                                                    .text_size(px(11.))
                                                                    .text_center()
                                                                    .child("✓")
                                                            }),
                                                    )
                                                    .on_key_down(move |event, window, cx| {
                                                        if matches!(
                                                            event.keystroke.key.as_str(),
                                                            "space" | "enter"
                                                        ) {
                                                            let _ = key_view
                                                                .update(cx, |view, cx| {
                                                                    view.toggle(side, cx)
                                                                });
                                                            window.prevent_default();
                                                            cx.stop_propagation();
                                                        }
                                                    })
                                            }),
                                        ))
                                        .child(
                                            div()
                                                .w(px(20.))
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(0x93aaba))
                                                .children(line.map(|_| (index + 1).to_string())),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .font_family(super::super::MONOSPACE_FONT)
                                                .text_size(px(11.))
                                                .when(gap, |cell| cell.child("Empty block"))
                                                .children(line.map(|line| {
                                                    if syntax && line.len() < 250 {
                                                        super::super::diff::highlight(line)
                                                            .into_any_element()
                                                    } else {
                                                        div().child(line.clone()).into_any_element()
                                                    }
                                                })),
                                        )
                                }))
                        })
                        .collect()
                })
                .w_full()
                .track_scroll(&self.source_scroll)
                .flex_1()
                .min_h_0(),
            );
        (sources_panel, height)
    }

    fn base(&self) -> impl IntoElement {
        let text = self.document.sides[0]
            .as_deref()
            .unwrap_or("This version has no common base.");
        div()
            .id("conflict-base")
            .h(px(85.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .p_2()
            .font_family(super::super::MONOSPACE_FONT)
            .text_xs()
            .bg(rgb(0x17222d))
            .child(text.to_owned())
    }
}

impl Render for Resolver {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let region = self.model.regions.get(self.selected);
        let count = self.model.regions.len();
        let unresolved = self.model.unresolved();
        let ready = unresolved == 0 && blocks(&self.model.text).is_empty();
        let dirty = self.model != self.saved_draft;
        let message = self
            .document
            .unsupported
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if self.message.is_empty()
                    && region.is_some_and(|region| {
                        !region.manual && region.source_rows.iter().any(Option::is_none)
                    })
                {
                    "Could not locate this block in both sources. Resolve it in Output.".into()
                } else {
                    self.message.clone()
                }
            });
        let max_sources = (window.viewport_size().height * 0.47).max(px(105.));
        let (sources, sources_height) = self.sources(region, max_sources, cx);
        let editor = div()
            .id("conflict-editor")
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .child(
                div()
                    .flex_shrink_0()
                    .truncate()
                    .text_sm()
                    .child(self.path.clone()),
            )
            .child(sources)
            .child(resize_handle(
                "conflict-sources-splitter",
                "Resize conflict sources",
                Axis::Vertical,
                move || sources_height,
                cx,
                move |view, size, cx| {
                    view.sources_height = Some(size.clamp(px(105.), max_sources));
                    cx.notify();
                },
            ))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1()
                    .child(div().text_lg().mr_2().child("Output"))
                    .when(count > 0, |bar| {
                        bar.child(
                            div()
                                .text_sm()
                                .child(format!("Conflict {} of {count}", self.selected + 1)),
                        )
                    })
                    .when(self.selected > 0, |bar| {
                        bar.child(control("previous-conflict", "Prev").on_click(
                            cx.listener(|view, _, _, cx| view.navigate(view.selected - 1, cx)),
                        ))
                    })
                    .when(self.selected + 1 < count, |bar| {
                        bar.child(control("next-conflict", "Next").on_click(
                            cx.listener(|view, _, _, cx| view.navigate(view.selected + 1, cx)),
                        ))
                    })
                    .child(
                        control(
                            "toggle-base",
                            if self.base_visible {
                                "Hide base"
                            } else {
                                "Base"
                            },
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.base_visible = !view.base_visible;
                            cx.notify();
                        })),
                    ),
            )
            .when(self.base_visible, |editor| editor.child(self.base()))
            .when(self.document.unsupported.is_none(), |editor| {
                editor.child(
                    div()
                        .id("editable-resolution")
                        .flex_1()
                        .min_h_0()
                        .overflow_scroll()
                        .track_scroll(&self.output_scroll)
                        .child(self.draft.clone()),
                )
            })
            .children(
                (!message.is_empty()).then(|| div().flex_shrink_0().text_sm().child(message)),
            );
        let mut footer = div()
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2();
        if !self.busy && self.document.unsupported.is_none() {
            if !ready {
                footer = footer.child(div().text_sm().child(if unresolved > 0 {
                    format!("{unresolved} unresolved")
                } else {
                    "Edit remaining markers".into()
                }));
            } else if self.saved_once && !dirty {
                footer = footer.child(
                    control(
                        "stage-resolution",
                        if self.confirm_markers {
                            "Stage with markers"
                        } else {
                            "Stage resolution"
                        },
                    )
                    .bg(rgb(0x2a5470))
                    .on_click(cx.listener(|view, _, _, cx| view.stage(cx))),
                );
            } else {
                footer = footer.child(
                    control("save-resolution", "Save result")
                        .bg(rgb(0x2a5470))
                        .on_click(cx.listener(|view, _, _, cx| view.save(cx))),
                );
            }
            if dirty {
                footer = footer.child(control("discard-resolution", "Discard draft").on_click(
                    cx.listener(|view, _, _, cx| {
                        view.model = view.saved_draft.clone();
                        let text = view.model.text.clone();
                        view.draft.update(cx, |draft, cx| draft.set_value(text, cx));
                        view.navigate(view.selected, cx);
                        view.message = "Restored the last saved output.".into();
                    }),
                ));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !dirty && !self.busy && (self.document.unsupported.is_some() || !ready) {
            footer = footer.child(
                control(
                    "external-merge-tool",
                    if self.confirm_external {
                        "Confirm external tool"
                    } else {
                        "External tool"
                    },
                )
                .on_click(cx.listener(|view, _, _, cx| view.open_external(cx))),
            );
        }
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(editor.child(footer))
    }
}
