#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Area {
    Staged,
    Unstaged,
    Untracked,
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileChange {
    pub path: Vec<u8>,
    pub area: Area,
    pub code: char,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InProgress {
    Merge,
    CherryPick,
    Revert,
    Rebase,
    External,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RebaseProgress {
    pub branch: String,
    pub base: String,
    pub original_tip: String,
    pub commit: String,
    pub step: usize,
    pub total: usize,
    pub editing: bool,
    pub sequence: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Status {
    pub files: Vec<FileChange>,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub operation: Option<InProgress>,
    pub rebase: Option<RebaseProgress>,
    pub remotes: Vec<String>,
    pub upstream: Option<(String, String)>,
    pub stash: Option<String>,
    pub index_changes: Vec<u8>,
}

pub(crate) fn changed_paths(files: &[FileChange]) -> usize {
    files
        .iter()
        .map(|file| &file.path)
        .collect::<std::collections::HashSet<_>>()
        .len()
}

impl Status {
    pub fn remote_branch(&self, remote: &str) -> Option<&str> {
        self.upstream
            .as_ref()
            .filter(|(name, _)| name == remote)
            .map(|(_, branch)| branch.as_str())
            .or(self.branch.as_deref())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    Stage,
    Unstage,
    Commit,
    Amend,
    CreateBranch,
    Switch,
    Tag,
    Stash,
    ApplyStash,
    Fetch,
    Pull,
    Push,
    Merge,
    CherryPick,
    Revert,
    Continue,
    Skip,
    Abort,
}

impl Action {
    pub const REPOSITORY: [Self; 16] = [
        Self::Commit,
        Self::Amend,
        Self::CreateBranch,
        Self::Switch,
        Self::Tag,
        Self::Stash,
        Self::ApplyStash,
        Self::Fetch,
        Self::Pull,
        Self::Push,
        Self::Merge,
        Self::CherryPick,
        Self::Revert,
        Self::Continue,
        Self::Skip,
        Self::Abort,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stage => "Stage",
            Self::Unstage => "Unstage",
            Self::Commit => "Commit",
            Self::Amend => "Amend",
            Self::CreateBranch => "New branch",
            Self::Switch => "Switch branch",
            Self::Tag => "New tag",
            Self::Stash => "Stash changes",
            Self::ApplyStash => "Apply latest stash",
            Self::Fetch => "Fetch",
            Self::Pull => "Pull",
            Self::Push => "Push",
            Self::Merge => "Merge",
            Self::CherryPick => "Cherry-pick",
            Self::Revert => "Revert",
            Self::Continue => "Continue",
            Self::Skip => "Skip commit",
            Self::Abort => "Abort",
        }
    }

    pub fn field(self) -> Option<&'static str> {
        match self {
            Self::Commit | Self::Amend => Some("Commit message"),
            Self::CreateBranch | Self::Switch | Self::Merge => Some("Local branch name"),
            Self::Tag => Some("Tag name"),
            Self::CherryPick | Self::Revert => Some("Full commit ID"),
            _ => None,
        }
    }

    pub fn remote(self) -> bool {
        matches!(self, Self::Fetch | Self::Pull | Self::Push)
    }

    pub fn effect(self) -> &'static str {
        match self {
            Self::Stage => "Add this file's current changes to the index.",
            Self::Unstage => "Remove this file's changes from the index and keep the working file.",
            Self::Commit => "Record the staged changes with this message.",
            Self::Amend => {
                "Replace the current commit with a new commit ID and message. This rewrites history."
            }
            Self::CreateBranch => "Create a local branch at HEAD and switch to it.",
            Self::Switch => "Check out this existing local branch.",
            Self::Tag => "Create a lightweight local tag at HEAD.",
            Self::Stash => {
                "Save staged, unstaged and untracked changes in a stash and clean the working tree."
            }
            Self::ApplyStash => {
                "Apply the latest stash to this clean checkout and retain the stash for recovery."
            }
            Self::Fetch => "Download refs from the selected remote.",
            Self::Pull => {
                "Fast-forward from the displayed remote branch. Divergence stops the pull."
            }
            Self::Push => {
                "Publish HEAD to the displayed remote branch. A non-fast-forward update is rejected."
            }
            Self::Merge => "Merge the named local branch into this checkout.",
            Self::CherryPick => "Apply this commit's change to the current branch.",
            Self::Revert => "Create a new commit that reverses this commit's change.",
            Self::Continue => "Complete the current operation with the resolved index.",
            Self::Skip => {
                "Drop this commit from the replay. Its staged and conflict edits can be lost."
            }
            Self::Abort => {
                "Return to the pre-operation state. Edits made while resolving conflicts can be lost."
            }
        }
    }

    pub fn available(self, state: &Status) -> bool {
        let conflicts = state.files.iter().any(|f| f.area == Area::Conflict);
        if let Some(rebase) = &state.rebase {
            let unstaged = state
                .files
                .iter()
                .any(|f| matches!(f.area, Area::Untracked | Area::Unstaged));
            let staged = state.files.iter().any(|f| f.area == Area::Staged);
            return match self {
                Self::Abort => true,
                Self::Skip => !rebase.editing,
                Self::Continue => !conflicts && !unstaged && (!rebase.editing || !staged),
                Self::Stage | Self::Unstage => rebase.editing && !conflicts,
                Self::Amend => rebase.editing && !conflicts && !unstaged,
                _ => false,
            };
        }
        if state.operation.is_some() {
            return state.operation != Some(InProgress::External)
                && match self {
                    Self::Abort => true,
                    Self::Continue => !conflicts,
                    _ => false,
                };
        }
        if conflicts {
            return false;
        }
        let clean = state.files.is_empty();
        match self {
            Self::Commit => state.files.iter().any(|f| f.area == Area::Staged),
            Self::Amend | Self::Tag => state.head.is_some(),
            Self::CreateBranch => state.head.is_some(),
            Self::Switch => clean,
            Self::Stash => !clean && state.head.is_some(),
            Self::ApplyStash => clean && state.stash.is_some(),
            Self::Fetch => !state.remotes.is_empty(),
            Self::Pull | Self::Push => {
                !state.remotes.is_empty()
                    && state.branch.is_some()
                    && state.head.is_some()
                    && (self == Self::Push || clean)
            }
            Self::Merge | Self::CherryPick | Self::Revert => {
                clean && state.head.is_some() && state.branch.is_some()
            }
            Self::Continue | Self::Skip | Self::Abort => false,
            Self::Stage | Self::Unstage => true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub action: Action,
    pub argument: String,
    pub file: Option<FileChange>,
}
