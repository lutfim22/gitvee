use std::path::PathBuf;

use gpui::{
    Context, Div, Entity, IntoElement, PathPromptOptions, Render, Role, Window, div, prelude::*,
    rgb,
};

use crate::{
    application::{RepositoryContents, RepositorySession, load_repository},
    git::{Head, OpenError},
};

use super::{branches::BranchesView, history::HistoryView};
pub(super) struct RepositoryBar {
    history: Entity<HistoryView>,
    branches: Entity<BranchesView>,
    session: RepositorySession,
    picker_open: bool,
    picker_failed: bool,
}

impl RepositoryBar {
    pub(super) fn new(history: Entity<HistoryView>, branches: Entity<BranchesView>) -> Self {
        Self {
            history,
            branches,
            session: RepositorySession::default(),
            picker_open: false,
            picker_failed: false,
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
                            bar.read_folder(folder, cx);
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

    fn read_folder(&self, folder: PathBuf, cx: &mut Context<Self>) {
        let read = cx
            .background_executor()
            .spawn(async move { load_repository(&folder) });
        cx.spawn(async move |bar, cx| {
            let (metadata, contents) = match read.await {
                Ok((metadata, contents)) => (Ok(metadata), Some(contents)),
                Err(error) => (Err(error), None),
            };
            let _ = bar.update(cx, |bar, cx| {
                if let Some(folder) = bar.session.complete_open(metadata) {
                    bar.read_folder(folder, cx);
                } else if let Some(RepositoryContents { history, branches }) = contents {
                    bar.history
                        .update(cx, |view, cx| view.show_local(history, cx));
                    bar.branches.update(cx, |view, cx| match branches {
                        Ok(branches) => view.show(branches, cx),
                        Err(error) => view.show_error(error, cx),
                    });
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
                        div()
                            .id("open-repository")
                            .role(Role::Button)
                            .tab_stop(true)
                            .cursor_pointer()
                            .flex_shrink_0()
                            .rounded_sm()
                            .px_3()
                            .py_1()
                            .bg(rgb(0x263750))
                            .hover(|style| style.bg(rgb(0x31435a)))
                            .focus_visible(|style| style.bg(rgb(0x31435a)))
                            .on_click(cx.listener(|bar, _, _, cx| bar.pick_folder(cx)))
                            .child("Open Repository"),
                    )
                    .children(self.repository_label()),
            )
            .children(
                self.feedback()
                    .map(|message| div().text_color(rgb(0xc6d5e6)).child(message)),
            )
    }
}

impl RepositoryBar {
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
