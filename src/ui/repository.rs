use std::path::PathBuf;

use gpui::{
    Context, Div, Entity, IntoElement, PathPromptOptions, Render, Window, div, prelude::*, px, rgb,
};

use crate::{
    application::{RepositoryContents, RepositorySession, layout_page, load_repository},
    domain::{Reference, ReferenceKind},
    git::{
        Head, MAX_HISTORY_ROWS, OpenError, PAGE_SIZE, Repository, read_checkout_history,
        read_history_at, read_references, read_stash_history,
    },
};

use super::{
    branches::{BranchesView, ReferenceState},
    control,
    history::{CHECKOUT_SCOPE, HistoryState, HistoryView, MoreHistory},
    inspection::{Inspection, InspectionState},
};

const OPEN_TAB_LIMIT: usize = 8;

#[derive(Clone)]
struct HistoryScope {
    label: String,
    tip: Option<String>,
    limit: usize,
    stash: bool,
}

impl HistoryScope {
    fn checkout(repository: &Repository) -> Self {
        Self {
            label: CHECKOUT_SCOPE.into(),
            tip: repository.revision.clone(),
            limit: PAGE_SIZE,
            stash: false,
        }
    }
}

struct WorkspaceTab {
    repository: Repository,
    scope: HistoryScope,
    history: HistoryState,
    references: ReferenceState,
    inspection: InspectionState,
}

pub(super) struct RepositoryBar {
    history: Entity<HistoryView>,
    branches: Entity<BranchesView>,
    session: RepositorySession,
    inspection: Entity<Inspection>,
    picker_open: bool,
    picker_failed: bool,
    inactive: Vec<WorkspaceTab>,
    scope: Option<HistoryScope>,
    reference: Option<Reference>,
    scope_pending: bool,
    scope_failed: bool,
    scope_request: usize,
}

impl RepositoryBar {
    pub(super) fn new(
        history: Entity<HistoryView>,
        branches: Entity<BranchesView>,
        inspection: Entity<Inspection>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&history, |bar, _, _: &MoreHistory, cx| bar.more(cx))
            .detach();
        Self {
            history,
            branches,
            inspection,
            session: RepositorySession::default(),
            picker_open: false,
            picker_failed: false,
            inactive: Vec::new(),
            scope: None,
            reference: None,
            scope_pending: false,
            scope_failed: false,
            scope_request: 0,
        }
    }

    pub(super) fn active_root(&self) -> Option<PathBuf> {
        self.session
            .active
            .as_ref()
            .filter(|_| !self.picker_open && !self.session.is_opening())
            .map(|repo| repo.root.clone())
    }

    pub(super) fn checkout_changed(&self, status: &crate::domain::operations::Status) -> bool {
        self.session.active.as_ref().is_some_and(|repo| {
            let branch = match &repo.head {
                Head::Branch(name) | Head::Unborn(name) => Some(name),
                Head::Detached(_) => None,
            };
            repo.revision != status.head || branch != status.branch.as_ref()
        })
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(root) = self
            .active_root()
            .and_then(|root| self.session.request_open(root))
        {
            self.read_folder(root, true, cx);
            cx.notify();
        }
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        if self.picker_open {
            return;
        }

        self.picker_open = true;
        self.picker_failed = false;
        cx.notify();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Repository".into()),
        });
        cx.spawn(async move |bar, cx| {
            let picked = picker.await;
            let _ = bar.update(cx, |bar, cx| {
                bar.picker_open = false;
                match picked {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next()
                            && let Some(folder) = bar.session.request_open(path)
                        {
                            bar.read_folder(folder, false, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => bar.picker_failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn read_folder(&self, folder: PathBuf, refresh: bool, cx: &mut Context<Self>) {
        let limit = if refresh {
            self.scope.as_ref().map_or(PAGE_SIZE, |scope| scope.limit)
        } else {
            PAGE_SIZE
        };
        let read = cx.background_executor().spawn(async move {
            let (repo, contents) = load_repository(&folder, limit)?;
            let count = crate::git::operations::working_tree_count(&repo.root).ok();
            Ok((repo, contents, count))
        });
        cx.spawn(async move |bar, cx| {
            let (metadata, contents, count) = match read.await {
                Ok((metadata, contents, count)) => (Ok(metadata), Some(contents), count),
                Err(error) => (Err(error), None, None),
            };
            let _ = bar.update(cx, |bar, cx| {
                let previous = bar.session.active.clone();
                if let Some(folder) = bar.session.complete_open(metadata) {
                    bar.read_folder(folder, false, cx);
                } else if let Some(RepositoryContents {
                    history,
                    references,
                }) = contents
                {
                    let active = bar
                        .session
                        .active
                        .clone()
                        .expect("completed open has a repository");
                    bar.inactive
                        .retain(|tab| tab.repository.root != active.root);
                    if let Some(previous) = previous.as_ref()
                        && previous.root != active.root
                    {
                        bar.remember(previous.clone(), cx);
                    }
                    let keep_position =
                        refresh && previous.as_ref().is_some_and(|old| old.root == active.root);
                    let keep_scope = keep_position
                        && bar
                            .scope
                            .as_ref()
                            .is_some_and(|scope| scope.label != CHECKOUT_SCOPE);
                    let mut selection_lost = false;
                    if !keep_scope {
                        bar.reset_scope();
                        bar.scope = Some(HistoryScope {
                            limit,
                            ..HistoryScope::checkout(&active)
                        });
                        if !keep_position {
                            bar.inspection.update(cx, |inspection, cx| {
                                inspection.use_repository(active.root.clone(), cx)
                            });
                        }
                    }
                    bar.history.update(cx, |view, cx| {
                        let selected = view.has_selection();
                        if !keep_scope {
                            if !keep_position {
                                view.set_working_tree(0, cx);
                            }
                            view.show_local(history, CHECKOUT_SCOPE.into(), keep_position, cx);
                            selection_lost = keep_position && selected && !view.has_selection();
                        }
                        if let Some(count) = count {
                            view.set_working_tree(count, cx);
                        }
                        let detached_head = matches!(&active.head, Head::Detached(_))
                            .then_some(active.revision.as_deref())
                            .flatten();
                        view.show_reference_labels(references.as_ref().ok(), detached_head, cx);
                    });
                    if selection_lost {
                        bar.inspection
                            .update(cx, |inspection, cx| inspection.reset(cx));
                    }
                    bar.branches.update(cx, |view, cx| match references {
                        Ok(branches) if keep_position => view.update_references(branches, cx),
                        Ok(branches) => view.show(branches, cx),
                        Err(error) => view.show_error(error, cx),
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remember(&mut self, repository: Repository, cx: &Context<Self>) {
        self.inactive.push(WorkspaceTab {
            scope: self
                .scope
                .clone()
                .unwrap_or_else(|| HistoryScope::checkout(&repository)),
            history: self.history.read(cx).snapshot(),
            references: self.branches.read(cx).snapshot(),
            inspection: self.inspection.read(cx).snapshot(cx),
            repository,
        });
    }

    fn activate_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.session.is_opening() || index >= self.inactive.len() {
            return;
        }
        let tab = self.inactive.remove(index);
        if let Some(active) = self.session.active.take() {
            self.remember(active, cx);
        }
        self.reset_scope();
        self.session.error = None;
        self.scope = Some(tab.scope);
        self.inspection.update(cx, |view, cx| {
            view.restore(tab.repository.root.clone(), tab.inspection, cx)
        });
        self.history
            .update(cx, |view, cx| view.restore(tab.history, cx));
        self.branches
            .update(cx, |view, cx| view.restore(tab.references, cx));
        let root = tab.repository.root.clone();
        self.session.active = Some(tab.repository);
        let read = cx.background_executor().spawn({
            let root = root.clone();
            async move { crate::git::operations::working_tree_count(&root) }
        });
        let generation = self.scope_request;
        cx.spawn(async move |bar, cx| {
            if let Ok(count) = read.await {
                let _ = bar.update(cx, |bar, cx| {
                    if bar.scope_request == generation && bar.active_root().as_ref() == Some(&root)
                    {
                        bar.history
                            .update(cx, |history, cx| history.set_working_tree(count, cx));
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn reset_scope(&mut self) {
        self.scope_request = self.scope_request.wrapping_add(1);
        self.scope_pending = false;
        self.scope_failed = false;
        self.reference = None;
    }

    pub(super) fn reference(
        &mut self,
        reference: &Reference,
        visible: bool,
        cx: &mut Context<Self>,
    ) {
        self.reference = (!visible).then(|| reference.clone());
        self.scope_failed = false;
        cx.notify();
    }

    fn more(&mut self, cx: &mut Context<Self>) {
        let Some(mut scope) = self.scope.clone() else {
            return;
        };
        if scope.limit >= MAX_HISTORY_ROWS {
            return;
        }
        scope.limit = (scope.limit + PAGE_SIZE).min(MAX_HISTORY_ROWS);
        self.load_scope(scope, true, cx);
    }

    fn load_scope(&mut self, scope: HistoryScope, keep_position: bool, cx: &mut Context<Self>) {
        let Some(active) = self.session.active.as_ref() else {
            return;
        };
        if self.scope_pending {
            return;
        }
        let repository = active.clone();
        self.scope_request = self.scope_request.wrapping_add(1);
        let request = self.scope_request;
        self.scope_pending = true;
        self.scope_failed = false;
        self.history
            .update(cx, |history, cx| history.set_paging(true, cx));
        cx.notify();
        let tip = scope.tip.clone();
        let limit = scope.limit;
        let checkout = scope.label == CHECKOUT_SCOPE;
        let stash = scope.stash;
        let read = cx.background_executor().spawn(async move {
            let root = &repository.root;
            let references = read_references(&repository);
            let page = if checkout {
                read_checkout_history(root, tip.as_deref(), limit)
            } else if let (true, Some(tip)) = (stash, tip.as_deref()) {
                read_stash_history(root, tip, limit)
            } else {
                read_history_at(root, tip.as_deref(), limit)
            };
            let head = checkout.then_some(tip.as_deref()).flatten();
            let detached = matches!(repository.head, Head::Detached(_))
                .then_some(repository.revision)
                .flatten();
            (
                page.and_then(|page| layout_page(page, head, references.as_ref().ok())),
                references,
                detached,
            )
        });
        cx.spawn(async move |bar, cx| {
            let (result, references, detached) = read.await;
            let _ = bar.update(cx, |bar, cx| {
                if request != bar.scope_request {
                    return;
                }
                bar.scope_pending = false;
                match result {
                    Ok(history) => {
                        if !keep_position {
                            bar.inspection
                                .update(cx, |inspection, cx| inspection.reset(cx));
                        }
                        bar.history.update(cx, |view, cx| {
                            view.show_local(Ok(history), scope.label.clone(), keep_position, cx);
                            view.show_reference_labels(
                                references.as_ref().ok(),
                                detached.as_deref(),
                                cx,
                            );
                            if !keep_position
                                && scope.label != CHECKOUT_SCOPE
                                && let Some(tip) = &scope.tip
                            {
                                view.reveal(tip, cx);
                            }
                        });
                        if let Ok(references) = references {
                            bar.branches
                                .update(cx, |view, cx| view.update_references(references, cx));
                        }
                        bar.reference = None;
                        bar.scope = Some(scope);
                    }
                    Err(_) => {
                        bar.scope_failed = true;
                        bar.history
                            .update(cx, |history, cx| history.set_paging(false, cx));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn feedback(&self) -> Option<&'static str> {
        if self.picker_failed {
            return Some("Could not open the folder picker. Try again.");
        }
        if self.session.is_opening() {
            return Some("Reading repository…");
        }
        self.session.error.as_ref().map(|error| match error {
            OpenError::GitMissing => "Git was not found. Install Git, add it to PATH, and restart GitVee.",
            OpenError::FolderUnavailable => "The folder is unavailable. Choose an accessible folder.",
            OpenError::NotWorkingTree => "Choose a folder inside a Git working tree. Bare repositories have no working tree.",
            OpenError::UntrustedOwnership => "Git rejected the repository's ownership. Check its owner and your Git trust settings.",
            OpenError::ReadFailed => "Git could not read the repository. Check that it opens with Git in a terminal.",
        })
    }
}

impl Render for RepositoryBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .px_4()
            .py_2()
            .bg(rgb(0x18202a))
            .border_b_1()
            .border_color(rgb(0x293443))
            .text_sm()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        control("open-repository", "Open Repository")
                            .flex_shrink_0()
                            .on_click(cx.listener(|bar, _, _, cx| {
                                if bar.inactive.len() + 1 >= OPEN_TAB_LIMIT {
                                    cx.notify();
                                } else {
                                    bar.pick_folder(cx);
                                }
                            })),
                    )
                    .children(self.repository_label()),
            )
            .when(self.session.active.is_some(), |bar| {
                bar.child(self.tabs(cx))
            })
            .when(
                self.scope_pending
                    || self.scope_failed
                    || self.reference.is_some()
                    || self
                        .scope
                        .as_ref()
                        .is_some_and(|scope| scope.label != CHECKOUT_SCOPE),
                |bar| bar.child(self.scope_controls(cx)),
            )
            .children(
                self.feedback()
                    .map(|message| div().text_color(rgb(0xc6d5e6)).child(message)),
            )
    }
}

impl RepositoryBar {
    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut repositories: Vec<_> = self
            .inactive
            .iter()
            .enumerate()
            .map(|(index, tab)| (Some(index), &tab.repository))
            .collect();
        if let Some(repository) = &self.session.active {
            repositories.push((None, repository));
        }
        repositories.sort_by(|(_, left), (_, right)| left.root.cmp(&right.root));
        div()
            .id("repository-tabs")
            .flex()
            .items_center()
            .overflow_x_scroll()
            .gap_2()
            .children(repositories.into_iter().map(|(index, repository)| {
                let label = repository
                    .root
                    .file_name()
                    .unwrap_or(repository.root.as_os_str())
                    .to_string_lossy();
                let id = index.unwrap_or(OPEN_TAB_LIMIT);
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_1()
                    .child(
                        control(("repository-tab", id), label.into_owned())
                            .max_w(px(185.))
                            .aria_label(repository.root.display().to_string())
                            .aria_selected(index.is_none())
                            .when(index.is_none(), |tab| tab.bg(rgb(0x263e58)))
                            .on_click(cx.listener(move |bar, _, _, cx| {
                                if let Some(index) = index {
                                    bar.activate_tab(index, cx);
                                }
                            })),
                    )
                    .children(index.map(|index| {
                        control(("close-repository-tab", index), "×")
                            .aria_label("Close repository tab")
                            .on_click(cx.listener(move |bar, _, _, cx| {
                                if !bar.session.is_opening() && index < bar.inactive.len() {
                                    bar.inactive.remove(index);
                                    cx.notify();
                                }
                            }))
                    }))
            }))
            .when(self.inactive.len() + 1 >= OPEN_TAB_LIMIT, |tabs| {
                tabs.child("Close a tab to open another repository.")
            })
    }

    fn scope_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_2()
            .when(self.scope_pending, |bar| bar.child("Reading history…"))
            .when(self.scope_failed, |bar| {
                bar.child("Could not load more history for this revision.")
            })
            .children(self.reference.as_ref().map(|reference| {
                let scope = HistoryScope {
                    label: reference.name.clone(),
                    tip: reference.tip.clone(),
                    limit: PAGE_SIZE,
                    stash: reference.kind == ReferenceKind::Stash,
                };
                control(
                    "view-reference-history",
                    format!("View {} history", reference.name),
                )
                .on_click(
                    cx.listener(move |bar, _, _, cx| bar.load_scope(scope.clone(), false, cx)),
                )
            }))
            .when(
                self.scope
                    .as_ref()
                    .is_some_and(|scope| scope.label != CHECKOUT_SCOPE),
                |bar| {
                    bar.child(
                        control("view-head-history", "All branches").on_click(cx.listener(
                            |bar, _, _, cx| {
                                if let Some(scope) =
                                    bar.session.active.as_ref().map(HistoryScope::checkout)
                                {
                                    bar.load_scope(scope, false, cx);
                                }
                            },
                        )),
                    )
                },
            )
    }

    fn repository_label(&self) -> Option<Div> {
        let repository = self.session.active.as_ref()?;
        let head = match &repository.head {
            Head::Branch(name) => format!("Branch: {name}"),
            Head::Unborn(name) => format!("Branch: {name} · No commits yet"),
            Head::Detached(id) => format!("Detached HEAD · {id}"),
        };

        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .flex_1()
                .child(div().truncate().child(head))
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(0x9baec3))
                        .child(repository.root.display().to_string()),
                ),
        )
    }
}
