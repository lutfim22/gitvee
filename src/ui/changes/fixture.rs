use crate::domain::operations::{
    Action, Area, FileChange, InProgress, RebaseProgress, Request, Status,
};
use crate::domain::rebase::{Action as Replay, Plan};
use crate::editor::{Change, DiffLine};
use crate::{
    domain::{Reference, ReferenceKind, References},
    graph::{Author, Commit, History, synthetic_commits},
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

#[derive(Clone)]
pub(in crate::ui) struct FixtureChange {
    pub message: String,
    pub files: Vec<(crate::domain::ChangedFile, Vec<DiffLine>)>,
}

// The practice checkout owns both the working tree and the history it changes.
struct FixtureRebase {
    plan: Plan,
    before: Status,
    next_before: u64,
    position: usize,
    conflict: Option<usize>,
}

pub(in crate::ui) struct Practice {
    pub state: Status,
    branches: BTreeMap<String, String>,
    tags: BTreeMap<String, String>,
    commits: Vec<Commit>,
    merge_parent: Option<usize>,
    rebase: Option<FixtureRebase>,
    stashes: Vec<(Commit, Vec<FileChange>)>,
    snapshots: BTreeMap<usize, FixtureChange>,
    next: u64,
    remote_branches: BTreeMap<String, String>,
    layout_index: Option<u8>,
    layout_head: u8,
    pub resolutions: BTreeMap<Vec<u8>, String>,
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
                ("docs/windows", 124),
                ("feature/history", 127),
                ("feature/keyboard", 121),
                ("main", 128),
                ("release/alpha", 104),
                ("spike/graph-layout", 112),
                ("test/large-repository", 100),
            ]
            .into_iter()
            .map(|(name, id)| (name.into(), format!("{id:040x}")))
            .collect(),
            tags: BTreeMap::new(),
            commits: synthetic_commits(128),
            merge_parent: None,
            rebase: None,
            layout_index: None,
            layout_head: 0,
            resolutions: BTreeMap::new(),
            stashes: Vec::new(),
            snapshots: BTreeMap::new(),
            next: 129,
            remote_branches: [
                ("main".into(), head),
                ("feature/history".into(), format!("{:040x}", 126)),
            ]
            .into(),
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
                .filter(|key| Some(*key) != self.state.branch.as_ref())
                .min_by_key(|key| key.as_str() != "feature/history")
                .cloned()
                .unwrap_or_default(),
            Action::Tag => "v0.2.1".into(),
            Action::CherryPick | Action::Revert => format!("{:040x}", 127),
            _ => String::new(),
        }
    }
    pub fn partial_stage(
        &mut self,
        file: &FileChange,
        selection: crate::editor::patch::Selection,
    ) -> Result<(), &'static str> {
        use crate::editor::patch::Selection::*;
        if file.path != b"src/layout.rs" || file.code != 'M' {
            return Err("This practice file supports whole-file staging.");
        }
        let mut bits = self.layout_index.unwrap_or(0);
        match selection {
            Hunk(_) => bits = if file.area == Area::Staged { 0 } else { 3 },
            Line(index) => {
                let visible = if file.area == Area::Staged {
                    self.layout_head ^ bits
                } else {
                    3 ^ bits
                };
                let bit = (0..2)
                    .filter(|&bit| visible & (1 << bit) != 0)
                    .nth(index)
                    .ok_or("Choose a changed line.")?;
                bits ^= 1 << bit;
            }
        }
        self.layout_index = Some(bits);
        self.state.files.retain(|row| row.path != file.path);
        for (present, area) in [
            (bits != self.layout_head, Area::Staged),
            (bits != 3, Area::Unstaged),
        ] {
            if present {
                self.state.files.push(FileChange {
                    path: file.path.clone(),
                    area,
                    code: 'M',
                });
            }
        }
        Ok(())
    }

    pub fn patch(&self, file: &FileChange) -> Vec<DiffLine> {
        if file.area == Area::Staged
            && let Some(text) = self.resolutions.get(&file.path)
        {
            let document = self.conflict_document(&file.path);
            let old = document.sides[1].as_deref().unwrap_or_default();
            if text == old {
                return Vec::new();
            }
            let mut lines = old
                .lines()
                .enumerate()
                .map(|(row, line)| DiffLine {
                    old: Some(row + 1),
                    new: None,
                    change: Change::Removed,
                    text: line.to_owned().into(),
                })
                .collect::<Vec<_>>();
            lines.extend(text.lines().enumerate().map(|(index, line)| DiffLine {
                old: None,
                new: Some(index + 1),
                change: Change::Added,
                text: line.to_owned().into(),
            }));
            return lines;
        }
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
        if let Some(bits) = self.layout_index
            && file.path == b"src/layout.rs"
            && file.area != Area::Conflict
        {
            let include = if file.area == Area::Staged {
                self.layout_head ^ bits
            } else {
                3 ^ bits
            };
            return lines
                .into_iter()
                .enumerate()
                .filter_map(|(index, line)| (include & (1 << index) != 0).then_some(line))
                .collect();
        }
        lines
    }
    pub fn empty() -> Self {
        Self {
            state: Status {
                branch: Some("main".into()),
                ..Status::default()
            },
            branches: BTreeMap::new(),
            tags: BTreeMap::new(),
            commits: Vec::new(),
            stashes: Vec::new(),
            snapshots: BTreeMap::new(),
            next: 1,
            remote_branches: BTreeMap::new(),
            merge_parent: None,
            rebase: None,
            layout_index: None,
            layout_head: 0,
            resolutions: BTreeMap::new(),
        }
    }

    pub fn linear() -> Self {
        let tip = format!("{:040x}", 6);
        Self {
            state: Status {
                branch: Some("topic/layout".into()),
                head: Some(tip.clone()),
                ..Status::default()
            },
            branches: BTreeMap::from([("topic/layout".into(), tip)]),
            commits: synthetic_commits(6),
            next: 7,
            ..Self::empty()
        }
    }

    pub fn diverged() -> Self {
        let id = |number| format!("{number:040x}");
        let mut commits = synthetic_commits(8);
        for (commit, (parents, subject)) in commits.iter_mut().zip([
            (vec![3], "Remote-only review"),
            (vec![4], "Unmerged local work"),
            (vec![4], "Latest main change"),
            (vec![3], "Former branch base"),
            (vec![3], "Shared working base"),
            (vec![2], "Common ancestor"),
            (vec![1], "Add workspace"),
            (vec![], "Initial commit"),
        ]) {
            commit.parents = parents;
            commit.subject = subject.into();
        }
        let change = FileChange {
            path: b"src/layout.rs".to_vec(),
            area: Area::Unstaged,
            code: 'M',
        };
        let mut practice = Self {
            state: Status {
                branch: Some("main".into()),
                head: Some(id(6)),
                files: vec![change.clone()],
                stash: Some(id(10)),
                ..Status::default()
            },
            branches: BTreeMap::from([("main".into(), id(6)), ("topic/layout".into(), id(7))]),
            remote_branches: BTreeMap::from([("review".into(), id(8))]),
            commits,
            next: 11,
            ..Self::empty()
        };
        for (id, base, subject) in [
            (9, 7, "WIP on topic/layout"),
            (10, 5, "WIP on deleted branch"),
        ] {
            practice.snapshots.insert(
                id,
                practice.capture(subject, std::iter::once(change.clone())),
            );
            practice.stashes.push((
                Commit {
                    id,
                    parents: vec![base],
                    author: practice.commits[0].author.clone(),
                    subject: subject.into(),
                    oid: None,
                    is_stash: true,
                },
                vec![change.clone()],
            ));
        }
        practice
    }

    pub fn rebase_plan(&self, base: &str) -> Result<crate::domain::rebase::Plan, &'static str> {
        use crate::domain::rebase::{Candidate, MAX_STEPS, Plan, checkout};

        let (branch, tip) = checkout(&self.state)?;
        let base = commit_number(base).ok_or("Select a commit from the graph.")?;
        let mut next = commit_number(tip).ok_or("Could not read the fixture tip.")?;
        let mut commits = Vec::new();
        while next != base && commits.len() <= MAX_STEPS {
            let commit = self
                .commits
                .iter()
                .find(|commit| commit.id == next)
                .ok_or("Choose an ancestor of the checked-out branch.")?;
            let [parent] = commit.parents.as_slice() else {
                return Err("This range contains a merge commit. Choose a later linear base.");
            };
            commits.push(Candidate {
                id: format!("{:040x}", commit.id),
                parents: vec![format!("{parent:040x}")],
                subject: commit.subject.to_string(),
                message: commit.subject.to_string(),
            });
            next = *parent;
        }
        commits.reverse();
        Plan::new(branch, &format!("{base:040x}"), tip, commits)
    }

    pub fn graph(&self, refs: &References) -> Arc<History> {
        let checkout = self.state.head.as_deref().and_then(commit_number);
        let mut reachable: HashSet<_> = self
            .branches
            .values()
            .chain(self.remote_branches.values())
            .filter_map(|id| commit_number(id))
            .chain(checkout)
            .chain(
                self.stashes
                    .iter()
                    .filter_map(|(stash, _)| stash.parents.first().copied()),
            )
            .collect();
        let commits = self
            .stashes
            .iter()
            .rev()
            .map(|(stash, _)| stash.clone())
            .chain(self.commits.iter().filter_map(|commit| {
                if !reachable.remove(&commit.id) {
                    return None;
                }
                reachable.extend(commit.parents.iter().copied());
                Some(commit.clone())
            }))
            .collect();
        let colors = crate::domain::graph_refs::branch_colors(Some(refs))
            .into_iter()
            .filter_map(|(id, color)| Some((commit_number(id)?, color)))
            .collect();
        Arc::new(
            History::layout_with_refs(commits, checkout, &colors)
                .expect("practice commits use ordered parent IDs"),
        )
    }

    pub fn references(&self, mut refs: References) -> References {
        refs.entries.retain(|reference| {
            reference.kind != ReferenceKind::Branch && reference.kind != ReferenceKind::Remote
        });
        for (kind, name, target) in self
            .branches
            .iter()
            .map(|(name, target)| (ReferenceKind::Branch, name, target))
            .chain(
                self.tags
                    .iter()
                    .map(|(name, target)| (ReferenceKind::Tag, name, target)),
            )
        {
            refs.entries
                .retain(|reference| reference.kind != kind || reference.name != *name);
            refs.entries.push(Reference {
                kind,
                name: name.clone(),
                tip: short_id(target),
                is_current: kind == ReferenceKind::Branch
                    && Some(name) == self.state.branch.as_ref(),
            });
        }
        refs.entries.extend(
            self.remote_branches
                .iter()
                .map(|(branch, target)| Reference {
                    kind: ReferenceKind::Remote,
                    name: format!("origin/{branch}"),
                    tip: short_id(target),
                    is_current: false,
                }),
        );
        refs.entries.extend(
            self.stashes
                .iter()
                .rev()
                .enumerate()
                .map(|(index, (entry, _))| Reference {
                    kind: ReferenceKind::Stash,
                    name: format!("stash@{{{index}}} · {}", entry.subject),
                    tip: Some(format!("{:06x}", entry.id)),
                    is_current: false,
                }),
        );
        for worktree in refs
            .entries
            .iter_mut()
            .filter(|reference| reference.kind == ReferenceKind::Worktree && reference.is_current)
        {
            worktree.tip = self.state.head.as_deref().and_then(short_id);
        }
        refs
    }

    pub fn snapshot(&self, id: usize) -> Option<FixtureChange> {
        self.snapshots.get(&id).cloned()
    }

    fn capture(&self, message: &str, files: impl Iterator<Item = FileChange>) -> FixtureChange {
        let mut seen = HashSet::new();
        FixtureChange {
            message: message.into(),
            files: files
                .filter(|file| seen.insert(file.path.clone()))
                .map(|file| {
                    let patch = self.patch(&file);
                    let status = if file.area == Area::Untracked {
                        'A'
                    } else {
                        file.code
                    };
                    (
                        crate::domain::ChangedFile {
                            path: file.path,
                            status,
                            previous_path: None,
                        },
                        patch,
                    )
                })
                .collect(),
        }
    }

    fn stash_changes(&mut self) -> Result<(), &'static str> {
        if self.stashes.len() >= 64 {
            return Err("Reload the preview to reset its stash list.");
        }
        let parent = self
            .state
            .head
            .as_deref()
            .and_then(commit_number)
            .ok_or("Commit before stashing.")?;
        let id = self.next as usize;
        self.next += 1;
        let message = format!(
            "WIP on {}",
            self.state.branch.as_deref().unwrap_or("detached HEAD")
        );
        let snapshot = self.capture(&message, self.state.files.iter().cloned());
        let entry = Commit {
            id,
            parents: vec![parent],
            subject: message.into(),
            author: Author {
                name: "Preview User".into(),
                initials: "PU".into(),
            },
            oid: None,
            is_stash: true,
        };
        self.snapshots.insert(id, snapshot);
        self.stashes
            .push((entry, std::mem::take(&mut self.state.files)));
        self.state.stash = Some(format!("{id:040x}"));
        Ok(())
    }

    fn record(
        &mut self,
        subject: &str,
        amend: bool,
        second_parent: Option<usize>,
    ) -> Result<(), &'static str> {
        if self.commits.len() >= 512 {
            return Err("Reload the preview to reset its practice history.");
        }
        let current = self.state.head.as_deref().and_then(commit_number);
        let mut parents = if amend {
            self.commits
                .iter()
                .find(|commit| Some(commit.id) == current)
                .map(|commit| commit.parents.clone())
                .unwrap_or_default()
        } else {
            current.into_iter().collect()
        };
        if let Some(parent) = second_parent
            && !parents.contains(&parent)
        {
            parents.push(parent);
        }
        let commit = Commit {
            id: self.next as usize,
            parents,
            subject: subject
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned()
                .into(),
            author: Author {
                name: "Preview User".into(),
                initials: "PU".into(),
            },
            oid: None,
            is_stash: false,
        };
        let mut snapshot = self.capture(
            subject,
            self.state
                .files
                .iter()
                .filter(|file| file.area == Area::Staged)
                .cloned(),
        );
        if amend && let Some(previous) = current.and_then(|current| self.snapshots.get(&current)) {
            for (file, patch) in &previous.files {
                if !snapshot
                    .files
                    .iter()
                    .any(|(entry, _)| entry.path == file.path)
                {
                    snapshot.files.push((file.clone(), patch.clone()));
                }
            }
        }
        self.snapshots.insert(commit.id, snapshot);
        self.commits.insert(0, commit);
        let id = format!("{:040x}", self.next);
        self.next += 1;
        if let Some(branch) = &self.state.branch {
            self.branches.insert(branch.clone(), id.clone());
        }
        self.state.head = Some(id);
        Ok(())
    }
    pub fn start_rebase(&mut self, plan: Plan) -> Result<(), &'static str> {
        plan.validate()?;
        let current = self.rebase_plan(&plan.base)?;
        if plan.branch != current.branch
            || plan.tip != current.tip
            || plan.steps().len() != current.steps().len()
        {
            return Err("The practice checkout changed. Review the plan again.");
        }
        if self.commits.len() + plan.steps().len() >= 512 {
            return Err("Reload the preview to reset its practice history.");
        }
        let conflict = plan
            .steps()
            .windows(2)
            .position(|pair| pair[0].commit.id > pair[1].commit.id)
            .filter(|&index| plan.steps()[index].action != Replay::Drop);
        let before = self.state.clone();
        self.state.head = Some(plan.base.clone());
        self.state.branch = None;
        self.advance_rebase(FixtureRebase {
            plan,
            before,
            next_before: self.next,
            position: 0,
            conflict,
        })
    }

    fn pause_rebase(&mut self, run: FixtureRebase, editing: bool) {
        let index = run.position;
        self.state.operation = Some(InProgress::Rebase);
        self.state.rebase = Some(RebaseProgress {
            branch: run.plan.branch.clone(),
            base: run.plan.base.clone(),
            original_tip: run.plan.tip.clone(),
            commit: run.plan.steps()[index].commit.id.clone(),
            step: index + 1,
            total: run.plan.steps().len(),
            editing,
            sequence: Vec::new(),
        });
        self.rebase = Some(run);
    }

    fn replay_step(&mut self, run: &FixtureRebase) -> Result<(), &'static str> {
        let step = &run.plan.steps()[run.position];
        let combine = step.action.combines() && self.state.head.as_deref() != Some(&run.plan.base);
        if step.action != Replay::Drop {
            let previous = self.state.head.as_deref().and_then(commit_number);
            let previous = previous
                .and_then(|id| self.snapshots.get(&id))
                .map(|commit| &commit.message);
            let message = match (step.action, previous, combine) {
                (Replay::Fixup, Some(prior), true) => prior.clone(),
                (Replay::Squash, Some(prior), true) => format!("{prior}\n\n{}", step.message()),
                _ => step.message().to_owned(),
            };
            self.record(&message, combine, None)?;
        }
        self.state.files.clear();
        self.resolutions.clear();
        Ok(())
    }

    fn advance_rebase(&mut self, mut run: FixtureRebase) -> Result<(), &'static str> {
        while let Some(step) = run.plan.steps().get(run.position) {
            let editing = step.action == Replay::Edit;
            if run.conflict == Some(run.position) {
                self.state.files = vec![FileChange {
                    path: b"src/layout.rs".to_vec(),
                    area: Area::Conflict,
                    code: 'U',
                }];
                run.conflict = None;
                self.pause_rebase(run, false);
                return Ok(());
            }
            self.replay_step(&run)?;
            if editing {
                self.pause_rebase(run, true);
                return Ok(());
            }
            run.position += 1;
        }
        self.state.branch = Some(run.plan.branch.clone());
        if let Some(head) = &self.state.head {
            self.branches.insert(run.plan.branch, head.clone());
        }
        self.state.rebase = None;
        self.state.operation = None;
        Ok(())
    }

    fn recover_rebase(&mut self, action: Action) -> Result<(), &'static str> {
        let mut run = self
            .rebase
            .take()
            .ok_or("Refresh the practice repository.")?;
        let editing = self
            .state
            .rebase
            .as_ref()
            .is_some_and(|state| state.editing);
        if action == Action::Abort {
            self.state = run.before;
            self.next = run.next_before;
            self.commits.retain(|commit| commit.id < self.next as usize);
            self.snapshots.retain(|&id, _| id < self.next as usize);
            self.resolutions.clear();
            return Ok(());
        }
        if action == Action::Continue && !editing {
            self.replay_step(&run)?;
        }
        self.state.files.clear();
        self.resolutions.clear();
        run.position += 1;
        self.advance_rebase(run)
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
                if self.layout_index.is_some()
                    && let Some(file) = req
                        .file
                        .as_ref()
                        .filter(|file| file.path == b"src/layout.rs")
                {
                    return self.partial_stage(file, crate::editor::patch::Selection::Hunk(0));
                }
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
                self.record(arg.trim(), action == Amend, None)?;
                if let Some(index) = self.layout_index {
                    self.layout_head = index;
                }
                self.state.files.retain(|row| row.area != Area::Staged);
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
                if self.tags.contains_key(arg) {
                    return Err("That tag already exists.");
                }
                self.tags
                    .insert(arg.clone(), self.state.head.clone().unwrap_or_default());
            }
            Stash => {
                self.stash_changes()?;
                self.layout_index = None;
            }
            ApplyStash => {
                self.state.files = self
                    .stashes
                    .last()
                    .ok_or("There are no stashes.")?
                    .1
                    .clone();
            }
            Fetch => {}
            Push => {
                let branch = self
                    .state
                    .remote_branch(arg)
                    .ok_or("Choose the fixture remote and branch.")?;
                self.remote_branches
                    .insert(branch.into(), self.state.head.clone().unwrap_or_default());
            }
            Pull => {
                let branch = self
                    .state
                    .remote_branch(arg)
                    .ok_or("Choose the fixture remote and branch.")?;
                if self.remote_branches.get(branch) != self.state.head.as_ref() {
                    return Err(
                        "The fixture branch differs from origin. Review its history before pushing.",
                    );
                }
            }
            Merge => {
                if !self.branches.contains_key(arg) {
                    return Err("Choose an existing fixture branch.");
                }
                if self.state.branch.as_ref() != Some(arg) {
                    self.merge_parent = self
                        .branches
                        .get(arg)
                        .and_then(|target| commit_number(target));
                    self.resolutions.clear();
                    self.state.operation = Some(InProgress::Merge);
                    self.state.files = [b"src/layout.rs".as_slice(), b"src/theme.rs"]
                        .into_iter()
                        .map(|path| FileChange {
                            path: path.to_vec(),
                            area: Area::Conflict,
                            code: 'U',
                        })
                        .collect();
                    return Err(
                        "Fixture merge conflict. Open the conflicted file or abort the merge.",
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
                    return Err(
                        "Fixture conflict. Open the conflicted file or abort the operation.",
                    );
                }
                if arg != &format!("{:040x}", 127) {
                    return Err("Use the suggested fixture commit ID.");
                }
                self.record(
                    if action == CherryPick {
                        "Cherry-pick fixture change"
                    } else {
                        "Revert fixture change"
                    },
                    false,
                    None,
                )?;
            }
            Abort | Continue | Skip => {
                if self.state.rebase.is_some() {
                    return self.recover_rebase(action);
                }
                if action == Continue {
                    let subject = match self.state.operation {
                        Some(InProgress::Merge) => "Merge fixture branch",
                        Some(InProgress::CherryPick) => "Cherry-pick fixture change",
                        _ => "Revert fixture change",
                    };
                    self.record(subject, false, self.merge_parent)?;
                }
                self.merge_parent = None;
                self.resolutions.clear();
                self.state.files.clear();
                self.state.operation = None;
            }
        }
        Ok(())
    }
    pub fn conflict(&self, path: &[u8]) -> crate::editor::conflict::Conflict {
        let mut doc = self.conflict_document(path);
        if let Some(saved) = self.resolutions.get(path) {
            doc.original = saved.clone();
        }
        if let Some(replay) = &self.state.rebase {
            let head = self.state.head.as_deref().unwrap_or_default();
            doc.labels = [
                format!(
                    "Stage 2 · Rebased result · {:0>6}",
                    head.trim_start_matches('0')
                ),
                format!(
                    "Stage 3 · Replay commit · {:0>6}",
                    replay.commit.trim_start_matches('0')
                ),
            ];
        }
        doc
    }

    fn conflict_document(&self, path: &[u8]) -> crate::editor::conflict::Conflict {
        let mut sides = [String::new(), String::new(), String::new()];
        let mut original = String::new();
        let mut add = |context: &str, base: &str, left: &str, right: &str| {
            for (side, text) in sides.iter_mut().zip([base, left, right]) {
                side.push_str(context);
                side.push_str(text);
            }
            original.push_str(context);
            original.push_str(&format!(
                "<<<<<<< HEAD\n{left}||||||| base\n{base}=======\n{right}>>>>>>> feature/history\n"
            ));
        };
        if path == b"src/theme.rs" {
            add(
                "// Theme defaults\n",
                "const BORDER: u8 = 1;\n",
                "const BORDER: u8 = 2;\n",
                "const BORDER: u8 = 3;\n",
            );
        } else {
            add(
                "// Workspace spacing\n",
                "const GAP: u8 = 4;\n",
                "const GAP: u8 = 8;\n",
                "const GAP: u8 = 12;\n",
            );
            add(
                "\n// Compact mode\n",
                "const PAD: u8 = 4;\n",
                "const PAD: u8 = 6;\n",
                "const PAD: u8 = 10;\n",
            );
        }
        crate::editor::conflict::Conflict {
            sides: sides.map(Some),
            labels: ["Stage 2 · main".into(), "Stage 3 · feature/history".into()],
            original,
            unsupported: None,
        }
    }

    pub fn resolve(&mut self, path: &[u8]) {
        if let Some(file) = self
            .state
            .files
            .iter_mut()
            .find(|file| file.area == Area::Conflict && file.path == path)
        {
            file.area = Area::Staged;
            file.code = 'M';
        }
    }
}

fn commit_number(id: &str) -> Option<usize> {
    usize::from_str_radix(id, 16).ok()
}

fn short_id(id: &str) -> Option<String> {
    Some(format!("{:06x}", commit_number(id)?))
}
