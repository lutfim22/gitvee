use crate::domain::operations::{Action, Area, FileChange, InProgress, Request, Status};
use crate::editor::{Change, DiffLine};
use std::collections::{BTreeMap, BTreeSet};

// A session-local practice checkout. Synthetic refs never enter the read-only history fixtures.
pub(super) struct Practice {
    pub state: Status,
    branches: BTreeMap<String, String>,
    tags: BTreeSet<String>,
    stash: Vec<FileChange>,
    next: u64,
    remote_tip: String,
}

impl Default for Practice {
    fn default() -> Self {
        let head = format!("{:040x}", 128);
        let files = [
            ("src/layout.rs", Area::Unstaged, 'M'),
            ("notes.txt", Area::Untracked, '?'),
            ("README.md", Area::Staged, 'M'),
        ]
        .map(|(path, area, code)| FileChange {
            path: path.as_bytes().into(),
            area,
            code,
        })
        .to_vec();
        Self {
            state: Status {
                files,
                head: Some(head.clone()),
                branch: Some("main".into()),
                remotes: vec!["origin".into()],
                ..Default::default()
            },
            branches: [
                ("main".into(), head.clone()),
                ("feature/history".into(), format!("{:040x}", 127)),
            ]
            .into(),
            tags: BTreeSet::new(),
            stash: Vec::new(),
            next: 129,
            remote_tip: head,
        }
    }
}

impl Practice {
    pub fn suggestion(&self, action: Action) -> String {
        match action {
            Action::Commit | Action::Amend => "Update workspace layout".into(),
            Action::CreateBranch => "topic/layout".into(),
            Action::Switch | Action::Merge => self
                .branches
                .keys()
                .find(|key| Some(*key) != self.state.branch.as_ref())
                .cloned()
                .unwrap_or_default(),
            Action::Tag => "v0.2.1".into(),
            Action::CherryPick | Action::Revert => format!("{:040x}", 127),
            _ => String::new(),
        }
    }
    pub fn patch(&self, file: &FileChange) -> Vec<DiffLine> {
        let (old, new) = match file.path.as_slice() {
            b"src/layout.rs" => ("const GAP: u8 = 4;", "const GAP: u8 = 8;"),
            b"notes.txt" => ("", "Review the workspace on a phone."),
            _ => ("# Workspace", "# GitVee workspace"),
        };
        let mut lines = Vec::new();
        if !old.is_empty() {
            lines.push(DiffLine {
                old: Some(1),
                new: None,
                change: Change::Removed,
                text: old.into(),
            });
        }
        lines.push(DiffLine {
            old: None,
            new: Some(1),
            change: Change::Added,
            text: new.into(),
        });
        lines
    }
    fn record(&mut self) {
        let id = format!("{:040x}", self.next);
        self.next += 1;
        if let Some(branch) = &self.state.branch {
            self.branches.insert(branch.clone(), id.clone());
        }
        self.state.head = Some(id);
    }
    pub fn apply(&mut self, req: &Request) -> Result<(), &'static str> {
        use Action::*;
        let action = req.action;
        let arg = &req.argument;
        if !action.available(&self.state) {
            return Err("Review the current fixture state.");
        }
        if action.field().is_some() && arg.trim().is_empty() {
            return Err("Enter a value first.");
        }
        match action {
            Stage | Unstage => {
                let row = self
                    .state
                    .files
                    .iter_mut()
                    .find(|f| Some(&**f) == req.file.as_ref())
                    .ok_or("File changed.")?;
                row.area = if action == Stage {
                    Area::Staged
                } else if row.path == b"notes.txt" {
                    Area::Untracked
                } else {
                    Area::Unstaged
                };
                row.code = match row.area {
                    Area::Untracked => '?',
                    Area::Staged if row.path == b"notes.txt" => 'A',
                    _ => 'M',
                };
            }
            Commit | Amend => {
                self.state.files.retain(|row| row.area != Area::Staged);
                self.record();
            }
            CreateBranch => {
                if self.branches.contains_key(arg) {
                    return Err("That branch already exists.");
                }
                self.branches
                    .insert(arg.clone(), self.state.head.clone().unwrap_or_default());
                self.state.branch = Some(arg.clone());
            }
            Switch => {
                self.state.head = Some(
                    self.branches
                        .get(arg)
                        .ok_or("Choose an existing fixture branch.")?
                        .clone(),
                );
                self.state.branch = Some(arg.clone());
            }
            Tag => {
                if !self.tags.insert(arg.clone()) {
                    return Err("That tag already exists.");
                }
            }
            Stash => {
                self.stash = std::mem::take(&mut self.state.files);
                self.state.stash = self.state.head.clone();
            }
            ApplyStash => self.state.files = self.stash.clone(),
            Fetch => {}
            Push => self.remote_tip = self.state.head.clone().unwrap_or_default(),
            Pull => {
                if self.state.head.as_ref() != Some(&self.remote_tip) {
                    return Err("The fixture has local commits. Push them to update origin.");
                }
            }
            Merge => {
                if !self.branches.contains_key(arg) {
                    return Err("Choose an existing fixture branch.");
                }
                if self.state.branch.as_ref() != Some(arg) {
                    self.state.operation = Some(InProgress::Merge);
                    self.state.files = vec![FileChange {
                        path: b"src/layout.rs".to_vec(),
                        area: Area::Conflict,
                        code: 'U',
                    }];
                    return Err(
                        "Fixture merge conflict. Abort, or simulate an external resolution to continue.",
                    );
                }
            }
            CherryPick | Revert => {
                if arg == &format!("{:040x}", 126) {
                    self.state.operation = Some(if action == CherryPick {
                        InProgress::CherryPick
                    } else {
                        InProgress::Revert
                    });
                    self.state.files = vec![FileChange {
                        path: b"src/layout.rs".into(),
                        area: Area::Conflict,
                        code: 'U',
                    }];
                    return Err("Fixture conflict. Abort, or simulate a resolution to continue.");
                }
                if arg != &format!("{:040x}", 127) {
                    return Err("Use the suggested fixture commit ID.");
                }
                self.record();
            }
            Abort | Continue => {
                self.state.files.clear();
                self.state.operation = None;
                if action == Continue {
                    self.record();
                }
            }
        }
        Ok(())
    }
    pub fn resolve(&mut self) {
        if self.state.operation.is_some() {
            for file in &mut self.state.files {
                file.area = Area::Staged;
                file.code = 'M';
            }
        }
    }
}
