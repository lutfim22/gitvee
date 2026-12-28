use std::rc::Rc;
#[cfg(not(target_arch = "wasm32"))]
use std::{collections::VecDeque, path::PathBuf};

use gpui::{
    Context, Div, Entity, EventEmitter, IntoElement, Render, UniformListScrollHandle, Window, div,
    prelude::*, px, rgb, uniform_list,
};

use crate::{
    domain::{ChangedFile, CommitDetails, FileHistory, FileHistoryEntry},
    graph::Commit,
};

use super::{
    control,
    diff::DiffView,
    splitter::{Axis, resize_handle},
};

#[cfg(target_arch = "wasm32")]
use super::changes::fixture::FixtureChange;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Destination {
    #[default]
    Graph,
    Commit,
    Diff,
    FileHistory,
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct InspectionState {
    destination: Destination,
    diff: Entity<DiffView>,
    detail: Option<Rc<CommitDetails>>,
    untracked: Option<crate::git::UntrackedFiles>,
    stash: bool,
    files: Rc<Vec<ChangedFile>>,
    file_scroll: UniformListScrollHandle,
    file: Option<usize>,
    parent: usize,
    message: &'static str,
    file_history: Option<Result<FileHistory, &'static str>>,
}

#[cfg(not(target_arch = "wasm32"))]
type PendingRead = Box<dyn FnOnce(&mut Inspection, &mut Context<Inspection>)>;

pub(super) struct Inspection {
    pub(super) destination: Destination,
    pub(super) diff: Entity<DiffView>,
    detail: Option<Rc<CommitDetails>>,
    metadata_height: Option<gpui::Pixels>,
    #[cfg(not(target_arch = "wasm32"))]
    untracked: Option<crate::git::UntrackedFiles>,
    pub(super) stash: bool,
    #[cfg(target_arch = "wasm32")]
    fixture: Option<FixtureChange>,
    files: Rc<Vec<ChangedFile>>,
    file_scroll: UniformListScrollHandle,
    file: Option<usize>,
    parent: usize,
    message: &'static str,
    file_history: Option<Result<FileHistory, &'static str>>,
    #[cfg(not(target_arch = "wasm32"))]
    root: Option<PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
    request: usize,
    #[cfg(not(target_arch = "wasm32"))]
    reading: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pending: VecDeque<PendingRead>,
}

pub(super) struct PlanRebase(pub String);
impl EventEmitter<PlanRebase> for Inspection {}

impl Inspection {
    pub(super) fn new(diff: Entity<DiffView>) -> Self {
        Self {
            destination: Destination::Graph,
            diff,
            detail: None,
            metadata_height: None,
            #[cfg(not(target_arch = "wasm32"))]
            untracked: None,
            stash: false,
            #[cfg(target_arch = "wasm32")]
            fixture: None,
            files: Rc::default(),
            file_scroll: UniformListScrollHandle::new(),
            file: None,
            parent: 0,
            message: "Select a commit in the graph.",
            file_history: None,
            #[cfg(not(target_arch = "wasm32"))]
            root: None,
            #[cfg(not(target_arch = "wasm32"))]
            request: 0,
            #[cfg(not(target_arch = "wasm32"))]
            reading: false,
            #[cfg(not(target_arch = "wasm32"))]
            pending: VecDeque::new(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn use_repository(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.root = Some(root);
        self.diff = cx.new(DiffView::new);
        self.reset(cx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn snapshot(&self, cx: &gpui::App) -> InspectionState {
        // An in-flight read belongs to the old repository activation.
        let message = if self.message.starts_with("Reading") {
            "Select the commit again to reload."
        } else {
            self.message
        };
        let destination = match self.destination {
            Destination::Diff if self.diff.read(cx).is_loading() => Destination::Commit,
            Destination::FileHistory if self.file_history.is_none() => Destination::Commit,
            destination => destination,
        };
        InspectionState {
            destination,
            diff: self.diff.clone(),
            detail: self.detail.clone(),
            untracked: self.untracked.clone(),
            stash: self.stash,
            files: self.files.clone(),
            file_scroll: self.file_scroll.clone(),
            file: self.file,
            parent: self.parent,
            message,
            file_history: self.file_history.clone(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn restore(
        &mut self,
        root: PathBuf,
        state: InspectionState,
        cx: &mut Context<Self>,
    ) {
        self.advance_request();
        self.root = Some(root);
        self.destination = state.destination;
        self.diff = state.diff;
        self.detail = state.detail;
        self.untracked = state.untracked;
        self.stash = state.stash;
        self.files = state.files;
        self.file_scroll = state.file_scroll;
        self.file = state.file;
        self.parent = state.parent;
        self.message = state.message;
        self.file_history = state.file_history;
        cx.notify();
    }

    pub(super) fn reset(&mut self, cx: &mut Context<Self>) {
        #[cfg(not(target_arch = "wasm32"))]
        self.advance_request();
        self.detail = None;
        self.stash = false;
        self.clear_files();
        self.destination = Destination::Graph;
        self.message = "Select a commit in the graph.";
        cx.notify();
    }

    pub(super) fn select_commit(
        &mut self,
        commit: &Commit,
        open: bool,
        #[cfg(target_arch = "wasm32")] fixture: Option<FixtureChange>,
        stash: bool,
        cx: &mut Context<Self>,
    ) {
        let id = commit
            .oid
            .clone()
            .unwrap_or_else(|| format!("{:06x}", commit.id));
        if self.detail.as_ref().is_some_and(|detail| detail.id == id)
            && self.message != "Select the commit again to reload."
        {
            if open {
                self.destination = Destination::Commit;
                cx.notify();
            }
            return;
        }
        self.detail = None;
        self.clear_files();
        self.parent = 0;
        self.destination = if open {
            Destination::Commit
        } else {
            Destination::Graph
        };
        self.stash = stash;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.untracked = None;
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.fixture = fixture;
        }
        self.message = "Reading commit…";
        cx.notify();

        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(root), Some(id)) = (self.root.clone(), commit.oid.clone()) {
            self.advance_request();
            self.read(
                move || {
                    if stash {
                        let crate::git::StashDetails {
                            detail,
                            changes,
                            untracked,
                        } = crate::git::read_stash(&root, &id)?;
                        return Ok((detail, Ok(changes), untracked));
                    }
                    let details = crate::git::read_commit(&root, &id)?;
                    let files = crate::git::read_changes(
                        &root,
                        &id,
                        details.parents.first().map(String::as_str),
                    );
                    Ok::<_, crate::git::MetadataError>((details, files, None))
                },
                |view, result, _| match result {
                    Ok((detail, files, untracked)) => {
                        view.untracked = untracked;
                        view.detail = Some(Rc::new(detail));
                        view.apply_files(files);
                    }
                    Err(_) => view.message = "Could not read this commit.",
                },
                cx,
            );
            return;
        }

        self.detail = Some(Rc::new(CommitDetails {
            id,
            author: commit.author.name.to_string(),
            date: "2026-12-23".into(),
            message: {
                #[cfg(target_arch = "wasm32")]
                if let Some(fixture) = &self.fixture {
                    fixture.message.clone()
                } else {
                    commit.subject.to_string()
                }
                #[cfg(not(target_arch = "wasm32"))]
                commit.subject.to_string()
            },
            parents: commit
                .parents
                .iter()
                .map(|id| format!("{id:06x}"))
                .collect(),
        }));
        self.fixture_files();
    }

    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        self.destination = match self.destination {
            Destination::FileHistory => Destination::Diff,
            Destination::Diff => Destination::Commit,
            _ => Destination::Graph,
        };
        cx.notify();
    }

    fn clear_files(&mut self) {
        self.files = Rc::default();
        self.file_scroll = UniformListScrollHandle::new();
        self.file = None;
        self.file_history = None;
    }

    fn fixture_files(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(fixture) = &self.fixture {
            self.files = Rc::new(fixture.files.iter().map(|(file, _)| file.clone()).collect());
            self.message = if self.files.is_empty() {
                "No changed files."
            } else {
                ""
            };
            return;
        }
        let paths = if self.parent == 0 {
            [("src/viewport.toml", 'M'), ("tests/history.rs", 'A')]
        } else {
            [("docs/history.md", 'M'), ("src/graph.rs", 'M')]
        };
        self.files = Rc::new(
            paths
                .into_iter()
                .map(|(path, status)| ChangedFile {
                    path: path.as_bytes().to_vec(),
                    status,
                    previous_path: None,
                })
                .collect(),
        );
        self.message = "";
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn advance_request(&mut self) {
        self.request = self.request.wrapping_add(1);
        self.pending.clear();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read<T: Send + 'static>(
        &mut self,
        background: impl FnOnce() -> T + Send + 'static,
        apply: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let request = self.request;
        let job: PendingRead = Box::new(move |view, cx| {
            view.reading = true;
            let task = cx.background_executor().spawn(async move { background() });
            cx.spawn(async move |view, cx| {
                let result = task.await;
                let _ = view.update(cx, |view, cx| {
                    view.reading = false;
                    if request == view.request {
                        apply(view, result, cx);
                        cx.notify();
                    }
                    if let Some(next) = view.pending.pop_front() {
                        next(view, cx);
                    }
                });
            })
            .detach();
        });
        if self.reading {
            // A selected file can have a pending patch and a pending history read.
            if self.pending.len() == 2 {
                self.pending.pop_back();
            }
            self.pending.push_back(job);
        } else {
            job(self, cx);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_files(&mut self, files: Result<Vec<ChangedFile>, crate::git::MetadataError>) {
        match files {
            Ok(files) if files.is_empty() => self.message = "No changed files.",
            Ok(files) => {
                self.files = Rc::new(files);
                self.message = "";
            }
            Err(crate::git::MetadataError::OutputLimit) => {
                self.message = "This change list exceeds the preview limit."
            }
            Err(_) => self.message = "Could not read the changed files.",
        }
    }

    fn select_parent(&mut self, parent: usize, cx: &mut Context<Self>) {
        if parent == self.parent {
            return;
        }
        self.parent = parent;
        self.clear_files();
        self.destination = Destination::Commit;
        self.message = "Reading changed files…";
        cx.notify();

        #[cfg(not(target_arch = "wasm32"))]
        if let Some((root, id, base)) = self.comparison() {
            self.advance_request();
            self.read(
                move || crate::git::read_changes(&root, &id, base.as_deref()),
                |view, files, _| view.apply_files(files),
                cx,
            );
            return;
        }
        self.fixture_files();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn comparison(&self) -> Option<(PathBuf, String, Option<String>)> {
        let detail = self.detail.as_ref()?;
        Some((
            self.root.clone()?,
            detail.id.clone(),
            detail.parents.get(self.parent).cloned(),
        ))
    }

    fn select_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(file) = self.files.get(index) else {
            return;
        };
        let title = file.label();
        let comparison = self.detail.as_ref().map_or_else(String::new, |detail| {
            let commit = &detail.id[..detail.id.len().min(12)];
            if let Some(parent) = detail.parents.get(self.parent) {
                let parent_id = &parent[..parent.len().min(12)];
                format!("{commit} vs parent {} · {parent_id}", self.parent + 1)
            } else {
                format!("{commit} vs empty tree")
            }
        });
        self.diff
            .update(cx, |diff, _| diff.set_comparison(comparison));
        self.file = Some(index);
        self.file_history = None;
        self.destination = Destination::Diff;
        cx.notify();

        #[cfg(not(target_arch = "wasm32"))]
        if let Some((root, mut id, mut base)) = self.comparison() {
            let file = file.clone();
            if let Some(untracked) = &self.untracked
                && untracked.paths.contains(&file.path)
            {
                id = untracked.revision.clone();
                base = None;
                self.diff.update(cx, |diff, _| {
                    diff.set_comparison("Saved untracked file".into())
                });
            }
            self.advance_request();
            self.diff.update(cx, |diff, cx| {
                diff.show_message(title.clone(), "Reading diff…", cx)
            });
            self.read(
                move || crate::git::read_patch(&root, &id, base.as_deref(), &file),
                move |view, result, cx| {
                    view.diff.update(cx, |diff, cx| match result {
                        Ok(lines) => diff.show_lines(title, lines, cx),
                        Err(crate::git::MetadataError::OutputLimit) => {
                            diff.show_message(title, "This diff exceeds the preview limit.", cx)
                        }
                        Err(_) => diff.show_message(title, "Could not read this file's diff.", cx),
                    })
                },
                cx,
            );
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(fixture) = &self.fixture {
            if let Some((_, lines)) = fixture.files.get(index) {
                let lines = lines.clone();
                self.diff
                    .update(cx, |diff, cx| diff.show_lines(title, lines, cx));
            }
            return;
        }
        self.diff.update(cx, |diff, cx| {
            if title == "src/viewport.toml" {
                diff.show_fixture(title, fixture_diff_count(), cx);
            } else {
                diff.show_lines(title.clone(), sample_patch(&title), cx);
            }
        });
    }

    pub(super) fn open_file_history(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.file.and_then(|index| self.files.get(index)) else {
            return;
        };
        self.destination = Destination::FileHistory;
        self.file_history = None;
        #[cfg(not(target_arch = "wasm32"))]
        let snapshot = self.stash;
        #[cfg(target_arch = "wasm32")]
        let snapshot = self.fixture.is_some();
        if snapshot {
            self.file_history = Some(Err("This view contains a saved snapshot of the file."));
            cx.notify();
            return;
        }
        cx.notify();

        #[cfg(not(target_arch = "wasm32"))]
        if let Some((root, id, _)) = self.comparison() {
            let file = file.clone();
            self.read(
                move || crate::git::read_file_history(&root, &id, &file),
                |view, result, _| {
                    view.file_history = Some(result.map_err(|_| "Could not read file history."));
                },
                cx,
            );
            return;
        }
        let detail = self.detail.as_ref().expect("a file belongs to a commit");
        self.file_history = Some(Ok(FileHistory {
            entries: vec![FileHistoryEntry {
                id: detail.id.clone(),
                subject: format!("Update {}", file.label()),
            }],
            truncated: false,
        }));
    }

    pub(super) fn file_history_panel(&self) -> impl IntoElement {
        let content = match &self.file_history {
            Some(Ok(history)) if !history.entries.is_empty() => div()
                .id("file-history-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(history.entries.iter().map(|entry| {
                    let short = &entry.id[..entry.id.len().min(12)];
                    div()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(0x293443))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x9baec3))
                                .child(short.to_owned()),
                        )
                        .child(div().truncate().child(entry.subject.clone()))
                }))
                .when(history.truncated, |panel| {
                    panel.child("Showing the latest 100 changes.")
                }),
            result => div().id("file-history-message").child(match result {
                Some(Ok(_)) => "No history for this path.",
                Some(Err(message)) => message,
                None => "Reading file history…",
            }),
        };
        div()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(div().text_lg().child("File history"))
            .child(content)
    }
}

impl Render for Inspection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(rgb(0x18202a));
        let Some(detail) = &self.detail else {
            return panel.child(
                div()
                    .p_4()
                    .text_sm()
                    .text_color(rgb(0x9baec3))
                    .child(self.message),
            );
        };
        let files = self.files.clone();
        let file_count = files.len();
        let active_file = self.file;
        let weak = cx.weak_entity();
        let max_metadata = (window.viewport_size().height * 0.45).max(px(72.));
        let metadata_height = self
            .metadata_height
            .unwrap_or(px(178.))
            .clamp(px(72.), max_metadata);
        panel
            .child(
                div()
                    .id("commit-metadata")
                    .h(metadata_height)
                    .overflow_y_scroll()
                    .p_4()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgb(0x293443))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x86baf1))
                            .child(detail.id.clone()),
                    )
                    .child(div().my_2().text_sm().child(detail.message.clone()))
                    .child(div().text_sm().child(detail.author.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x9baec3))
                            .child(detail.date.clone()),
                    )
                    .child(parent_controls(detail, self.parent, cx))
                    .when(!self.stash, |metadata| {
                        let base = detail.id.clone();
                        metadata.child(
                            control("plan-interactive-rebase", "Plan interactive rebase")
                                .mt_2()
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(PlanRebase(base.clone()))
                                })),
                        )
                    }),
            )
            .child(resize_handle(
                "commit-metadata-splitter",
                "Resize commit metadata",
                Axis::Vertical,
                move || metadata_height,
                cx,
                move |view, size, cx| {
                    view.metadata_height = Some(size.clamp(px(72.), max_metadata));
                    cx.notify();
                },
            ))
            .child(
                div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .child(format!("Changed files · {file_count}")),
            )
            .when(!self.message.is_empty(), |panel| {
                panel.child(div().px_4().text_sm().child(self.message))
            })
            .when(file_count > 0, |panel| {
                panel.child(
                    uniform_list("changed-files", file_count, move |range, _, _| {
                        range
                            .map(|index| {
                                let file = &files[index];
                                let target = weak.clone();
                                control(("changed-file", index), file.label())
                                    .w_full()
                                    .h(px(42.))
                                    .justify_start()
                                    .rounded_none()
                                    .aria_selected(active_file == Some(index))
                                    .bg(rgb(if active_file == Some(index) {
                                        0x263e58
                                    } else {
                                        0x18202a
                                    }))
                                    .child(
                                        div()
                                            .ml_auto()
                                            .px_2()
                                            .text_xs()
                                            .text_color(rgb(0x9baec3))
                                            .child(file.status.to_string()),
                                    )
                                    .on_click(move |_, _, cx| {
                                        let _ = target
                                            .update(cx, |view, cx| view.select_file(index, cx));
                                    })
                            })
                            .collect()
                    })
                    .flex_1()
                    .min_h_0()
                    .track_scroll(&self.file_scroll),
                )
            })
    }
}

fn parent_controls(detail: &CommitDetails, selected: usize, cx: &mut Context<Inspection>) -> Div {
    let header = div()
        .mt_2()
        .flex()
        .flex_wrap()
        .gap_1()
        .text_xs()
        .text_color(rgb(0x9baec3));
    if detail.parents.is_empty() {
        header.child("Root commit")
    } else if let [parent] = detail.parents.as_slice() {
        header.child(format!("Parent {}", &parent[..parent.len().min(12)]))
    } else {
        header.children(detail.parents.iter().enumerate().map(|(index, parent)| {
            control(
                ("compare-parent", index),
                format!("Parent {} · {}", index + 1, &parent[..parent.len().min(8)]),
            )
            .aria_selected(index == selected)
            .bg(rgb(if index == selected {
                0x263e58
            } else {
                0x11161d
            }))
            .on_click(cx.listener(move |view, _, _, cx| view.select_parent(index, cx)))
        }))
    }
}

fn fixture_diff_count() -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        200
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::editor::DIFF_LINE_COUNT
    }
}

fn sample_patch(path: &str) -> Vec<crate::editor::DiffLine> {
    use crate::editor::{Change, DiffLine};
    let (old, new) = match path {
        "tests/history.rs" => (
            None,
            "#[test]\nfn preserves_selected_commit() {\n    assert_eq!(restored_commit(), selected_commit());\n}",
        ),
        "docs/history.md" => (
            Some("History follows the selected checkout."),
            "Select a reference to view history from its tip.",
        ),
        _ => (Some("let limit = 100;"), "let limit = 500;"),
    };
    old.into_iter()
        .map(|text| DiffLine {
            old: Some(1),
            new: None,
            change: Change::Removed,
            text: text.into(),
        })
        .chain(new.lines().enumerate().map(|(index, text)| DiffLine {
            old: None,
            new: Some(index + 1),
            change: Change::Added,
            text: text.into(),
        }))
        .collect()
}
