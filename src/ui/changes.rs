#[cfg(target_arch = "wasm32")]
pub(super) mod fixture;
mod resolver;
pub(super) mod text_field;

use super::{
    BORDER_COLOR, PANE_COLOR, control,
    diff::{DiffView, PatchSelected},
};
use crate::domain::{
    operations::{Action, Area, FileChange, InProgress, Request, Status},
    rebase::Plan,
};
use gpui::{Context, Entity, IntoElement, Render, Window, div, prelude::*, px, rgb};
use std::{collections::BTreeMap, sync::Arc};
use text_field::TextField;

const PAGE: usize = 32;

enum Mutation {
    Request(Request),
    Rebase(Plan),
}

impl Mutation {
    fn label(&self) -> &'static str {
        match self {
            Self::Request(request) => request.action.label(),
            Self::Rebase(_) => "Interactive rebase",
        }
    }
}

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
    resolver: Option<Entity<resolver::Resolver>>,
    drafts: BTreeMap<Vec<u8>, Entity<resolver::Resolver>>,
    #[cfg(not(target_arch = "wasm32"))]
    patch: Option<crate::editor::patch::native::Patch>,
    page: usize,
}

impl Changes {
    pub fn new(
        #[cfg(not(target_arch = "wasm32"))] root: std::path::PathBuf,
        #[cfg(target_arch = "wasm32")] practice: fixture::Practice,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_panel(
            #[cfg(not(target_arch = "wasm32"))]
            root,
            #[cfg(target_arch = "wasm32")]
            practice,
            None,
            cx,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn new_for_rebase(
        root: std::path::PathBuf,
        plan: Plan,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_panel(root, Some(Mutation::Rebase(plan)), cx)
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn start_rebase(&mut self, plan: Plan, cx: &mut Context<Self>) {
        self.run_and_review(Some(Mutation::Rebase(plan)), true, cx);
    }

    fn new_panel(
        #[cfg(not(target_arch = "wasm32"))] root: std::path::PathBuf,
        #[cfg(target_arch = "wasm32")] practice: fixture::Practice,
        mutation: Option<Mutation>,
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
            resolver: None,
            drafts: BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            patch: None,
            page: 0,
        };
        cx.subscribe(&panel.diff, |panel, _, event: &PatchSelected, cx| {
            panel.apply_selection(event.0, cx)
        })
        .detach();
        let focus = mutation.is_some();
        panel.run_and_review(mutation, focus, cx);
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
        self.resolver = None;
    }

    fn run(&mut self, request: Option<Request>, cx: &mut Context<Self>) {
        let focus = request.as_ref().is_some_and(|req| {
            matches!(
                req.action,
                Action::Merge
                    | Action::CherryPick
                    | Action::Revert
                    | Action::ApplyStash
                    | Action::Pull
                    | Action::Continue
            )
        });
        self.run_and_review(request.map(Mutation::Request), focus, cx);
    }

    fn run_and_review(&mut self, request: Option<Mutation>, focus: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.overview();
        #[cfg(target_arch = "wasm32")]
        {
            self.note = if let Some(mutation) = request {
                let label = mutation.label();
                let outcome = match mutation {
                    Mutation::Request(req) => self.practice.apply(&req),
                    Mutation::Rebase(plan) => self.practice.start_rebase(plan),
                };
                match outcome {
                    Ok(()) if self.practice.state.rebase.is_some() => {
                        "Interactive rebase paused in the practice repository.".into()
                    }
                    Ok(()) => format!("{label} completed in the practice repository."),
                    Err(error) => error.into(),
                }
            } else {
                String::new()
            };
            self.apply_status(self.practice.state.clone());
            self.page = 0;
            self.review_conflicts(focus, cx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let expected = self.state.clone();
            let root = self.root.clone();
            self.busy = true;
            self.note = request.as_ref().map_or_else(
                || "Reading working tree…".into(),
                |req| format!("Running {}…", req.label()),
            );
            self.changed |= request.is_some();
            let read = cx.background_executor().spawn(async move {
                use crate::git::operations::{execute, status};
                let outcome = request.map(|mutation| {
                    let label = mutation.label();
                    match mutation {
                        Mutation::Request(req) => expected
                            .as_deref()
                            .ok_or("Refresh before running this operation.")
                            .and_then(|state| execute(&root, state, &req)),
                        Mutation::Rebase(plan) => crate::git::rebase::start(&root, &plan),
                    }
                    .map(|()| label)
                });
                (outcome, status(&root))
            });
            cx.spawn(async move |view, cx| {
                let (outcome, status) = read.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    view.page = 0;
                    view.note = match outcome {
                        Some(Ok(_))
                            if status.as_ref().is_ok_and(|status| status.rebase.is_some()) =>
                        {
                            "Interactive rebase paused.".into()
                        }
                        Some(Ok(label)) => format!("{label} completed."),
                        Some(Err(e)) => e.into(),
                        None => String::new(),
                    };
                    match status {
                        Ok(state) => view.apply_status(state),
                        Err(e) => {
                            view.state = None;
                            view.note.push_str(&format!(" {e}"));
                        }
                    }
                    view.review_conflicts(focus, cx);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn apply_status(&mut self, state: Status) {
        if self
            .state
            .as_ref()
            .and_then(|previous| previous.rebase.as_ref())
            != state.rebase.as_ref()
        {
            self.drafts.clear();
        }
        self.state = Some(Arc::new(state));
    }

    fn review_conflicts(&mut self, focus: bool, cx: &mut Context<Self>) {
        let Some(state) = &self.state else {
            return;
        };
        self.drafts.retain(|path, _| {
            state
                .files
                .iter()
                .any(|file| file.area == Area::Conflict && &file.path == path)
        });
        if focus
            && let Some(file) = state
                .files
                .iter()
                .find(|file| file.area == Area::Conflict)
                .cloned()
        {
            self.open_file(file, cx);
        }
    }

    fn open_file(&mut self, file: FileChange, cx: &mut Context<Self>) {
        if self.busy
            || self
                .resolver
                .as_ref()
                .is_some_and(|resolver| resolver.read(cx).busy())
        {
            return;
        }
        self.selected = Some(file.clone());
        if file.area == Area::Conflict {
            self.open_conflict(file, cx);
            return;
        }
        self.resolver = None;
        let title = String::from_utf8_lossy(&file.path).into_owned();
        self.diff
            .update(cx, |v, _| v.set_comparison(format!("{:?}", file.area)));
        #[cfg(target_arch = "wasm32")]
        self.diff.update(cx, |v, cx| {
            v.show_lines(title, self.practice.patch(&file), cx);
            if file.path == b"src/layout.rs" && file.code == 'M' {
                v.enable_staging(
                    if file.area == Area::Staged {
                        "Unstage"
                    } else {
                        "Stage"
                    },
                    cx,
                );
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.busy = true;
            self.patch = None;
            self.diff.update(cx, |v, cx| {
                v.show_message(title.clone(), "Reading diff…", cx)
            });
            let root = self.root.clone();
            let label = if file.area == Area::Staged {
                "Unstage"
            } else {
                "Stage"
            };
            let read = cx
                .background_executor()
                .spawn(async move { crate::git::operations::edit_patch(&root, &file) });
            cx.spawn(async move |view, cx| {
                let patch = read.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    view.diff.update(cx, |v, cx| match patch {
                        Ok((lines, patch)) => {
                            v.show_lines(title, lines, cx);
                            view.patch = patch;
                            if view.patch.is_some()
                                && view.state.as_ref().is_some_and(|status| {
                                    status.operation.is_none()
                                        && !status
                                            .files
                                            .iter()
                                            .any(|file| file.area == Area::Conflict)
                                })
                            {
                                v.enable_staging(label, cx);
                            }
                        }
                        Err(e) => v.show_message(title, e, cx),
                    });
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(super) fn can_leave(&self, cx: &gpui::App) -> bool {
        !self.busy
            && self
                .drafts
                .values()
                .all(|editor| editor.read(cx).can_leave())
    }

    fn back_to_changes(&mut self, cx: &mut Context<Self>) {
        if self.busy
            || self
                .resolver
                .as_ref()
                .is_some_and(|resolver| resolver.read(cx).busy())
        {
            return;
        }
        self.selected = None;
        self.resolver = None;
        cx.notify();
    }

    fn apply_selection(
        &mut self,
        selection: crate::editor::patch::Selection,
        cx: &mut Context<Self>,
    ) {
        let (Some(file), false) = (self.selected.clone(), self.busy) else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        {
            let outcome = self.practice.partial_stage(&file, selection);
            self.run(None, cx);
            self.note =
                outcome.map_or_else(str::to_owned, |()| "Updated the practice index.".into());
            cx.notify();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (Some(patch), Some(expected)) = (self.patch.take(), self.state.clone()) else {
                return;
            };
            self.busy = true;
            self.changed = true;
            self.overview();
            self.note = "Updating the index…".into();
            cx.notify();
            let root = self.root.clone();
            let task = cx.background_executor().spawn(async move {
                let result =
                    crate::git::operations::apply_patch(&root, &expected, &file, &patch, selection);
                (result, crate::git::operations::status(&root))
            });
            cx.spawn(async move |view, cx| {
                let (result, status) = task.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    view.state = status.ok().map(Arc::new);
                    view.note = result.map_or_else(str::to_owned, |()| "Updated the index.".into());
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn open_conflict(&mut self, file: FileChange, cx: &mut Context<Self>) {
        self.note.clear();
        if let Some(draft) = self.drafts.get(&file.path).cloned() {
            self.resolver = Some(draft);
            cx.notify();
            return;
        }
        self.resolver = None;
        let path = file.path;
        #[cfg(target_arch = "wasm32")]
        {
            let doc = self.practice.conflict(&path);
            let resolver = cx.new(|cx| resolver::Resolver::new(path.clone(), doc, cx));
            self.attach_resolver(path, resolver, cx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.busy = true;
            self.note = "Reading conflict stages…".into();
            let root = self.root.clone();
            let git_path = path.clone();
            let task = cx
                .background_executor()
                .spawn(async move { crate::git::conflict::read(&root, &git_path) });
            cx.spawn(async move |view, cx| {
                let snapshot = task.await;
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    view.note.clear();
                    match snapshot {
                        Ok(snapshot) => {
                            let root = view.root.clone();
                            let resolver = cx.new(|cx| {
                                resolver::Resolver::new(path.clone(), root, snapshot, cx)
                            });
                            view.attach_resolver(path, resolver, cx);
                        }
                        Err(error) => {
                            view.selected = None;
                            view.note = error.into();
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn attach_resolver(
        &mut self,
        path: Vec<u8>,
        resolver: Entity<resolver::Resolver>,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe(&resolver, {
            let path = path.clone();
            move |panel, _, event: &resolver::ResolutionEvent, cx| match event {
                #[cfg(not(target_arch = "wasm32"))]
                resolver::ResolutionEvent::Refreshed => {
                    panel.changed = true;
                    panel.drafts.remove(&path);
                    panel.run_and_review(None, true, cx);
                }
                resolver::ResolutionEvent::Staged => {
                    #[cfg(target_arch = "wasm32")]
                    panel.practice.resolve(&path);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        panel.changed = true;
                    }
                    panel.drafts.remove(&path);
                    panel.run_and_review(None, true, cx);
                }
                #[cfg(target_arch = "wasm32")]
                resolver::ResolutionEvent::Saved(text) => {
                    panel
                        .practice
                        .resolutions
                        .insert(path.clone(), text.clone());
                }
            }
        })
        .detach();
        resolver.update(cx, |editor, cx| editor.navigate(0, cx));
        self.drafts.insert(path, resolver.clone());
        self.resolver = Some(resolver);
    }

    fn conflict_files(&self, state: &Status, cx: &mut Context<Self>) -> impl IntoElement {
        let files = state
            .files
            .iter()
            .filter(|file| file.area == Area::Conflict);
        div()
            .id("conflict-files")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .overflow_x_scroll()
            .child(
                control("conflicts-back", "Changes")
                    .flex_shrink_0()
                    .on_click(cx.listener(|view, _, _, cx| view.back_to_changes(cx))),
            )
            .children(files.enumerate().map(|(index, file)| {
                let file = file.clone();
                let selected = self.selected.as_ref() == Some(&file);
                let name = String::from_utf8_lossy(
                    file.path
                        .rsplit(|&byte| byte == b'/')
                        .next()
                        .unwrap_or_default(),
                )
                .into_owned();
                let dirty = self
                    .drafts
                    .get(&file.path)
                    .is_some_and(|editor| !editor.read(cx).can_leave());
                control(
                    ("conflict-file", index),
                    if dirty { format!("{name} •") } else { name },
                )
                .flex_shrink_0()
                .when(selected, |row| row.bg(rgb(0x2b526c)))
                .on_click(cx.listener(move |panel, _, _, cx| panel.open_file(file.clone(), cx)))
            }))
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
                state
                    .rebase
                    .as_ref()
                    .filter(|_| matches!(action, Action::Abort | Action::Skip))
                    .map(|replay| {
                        let detail = if action == Action::Abort {
                            format!(
                                "Restore {} to {}.",
                                replay.branch,
                                &replay.original_tip[..12]
                            )
                        } else {
                            format!("Skip commit {} on {}.", &replay.commit[..12], replay.branch)
                        };
                        div().text_sm().text_color(rgb(0xffc585)).child(detail)
                    }),
            )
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
                            area != Area::Conflict && Action::Stage.available(state),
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
        if let (Some(editor), Some(state)) = (self.resolver.clone(), self.state.clone()) {
            return panel
                .child(self.conflict_files(&state, cx))
                .child(div().flex_1().min_h_0().child(editor));
        }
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
                            v.back_to_changes(cx);
                        },
                    )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .children(self.resolver.clone())
                        .when(self.resolver.is_none() && !self.busy, |body| {
                            body.child(self.diff.clone())
                        }),
                );
        }
        if self.form.is_none() && !self.menu && Action::Continue.available(&state) {
            let label = match state.operation {
                Some(crate::domain::operations::InProgress::Merge) => "Continue merge",
                Some(InProgress::CherryPick) => "Continue cherry-pick",
                Some(InProgress::Rebase) => "Continue rebase",
                _ => "Continue revert",
            };
            panel = panel.child(
                div()
                    .px_3()
                    .py_2()
                    .flex()
                    .gap_2()
                    .when(state.rebase.is_none(), |bar| {
                        bar.child(div().text_sm().child("All conflicts are staged."))
                    })
                    .child(
                        control("continue-resolution", label)
                            .bg(rgb(0x2a5470))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.run(
                                    Some(Request {
                                        action: Action::Continue,
                                        argument: String::new(),
                                        file: None,
                                    }),
                                    cx,
                                );
                            })),
                    ),
            );
        }
        if let Some(operation) = state.operation {
            let message = match operation {
                InProgress::Rebase => {
                    let progress = state.rebase.as_ref().expect("owned rebase has progress");
                    let step = &progress.commit[..12];
                    let guidance = if state.files.iter().any(|file| file.area == Area::Conflict) {
                        "Resolve and stage the conflicted files before continuing."
                    } else if state.files.iter().any(|file| file.area == Area::Untracked) {
                        "Move untracked files to a safe location before continuing."
                    } else if progress.editing {
                        "Edit stop. Stage and amend any changes before continuing."
                    } else if state.files.iter().any(|file| file.area == Area::Unstaged) {
                        "Review unstaged changes before continuing."
                    } else {
                        "The index is ready to continue."
                    };
                    format!(
                        "Rebase {} · Step {}/{} · {step}. {guidance}",
                        progress.branch, progress.step, progress.total
                    )
                }
                crate::domain::operations::InProgress::External
                    if state.files.iter().any(|file| file.area == Area::Conflict) =>
                {
                    "Resolve conflicted files here, then continue the operation in your Git tool."
                        .into()
                }
                crate::domain::operations::InProgress::External => {
                    "Finish the existing Git operation in your Git tool, then refresh.".to_owned()
                }
                _ if state.files.iter().any(|f| f.area == Area::Conflict) => {
                    format!("{operation:?} in progress · Select a conflicted file to resolve it.")
                }
                _ => format!("{operation:?} in progress · Open Actions to continue or abort."),
            };
            panel = panel.child(div().px_3().py_2().text_sm().child(message));
        } else if state.files.iter().any(|f| f.area == Area::Conflict) {
            panel = panel.child(div().p_2().child("Select a conflicted file to resolve it."));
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
        panel.child(toolbar).child(self.file_rows(&state, cx))
    }
}
