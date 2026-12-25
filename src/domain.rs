#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReferenceKind {
    Branch,
    Remote,
    Tag,
    Stash,
    Worktree,
}

impl ReferenceKind {
    pub(crate) const ALL: [Self; 5] = [
        Self::Branch,
        Self::Remote,
        Self::Tag,
        Self::Stash,
        Self::Worktree,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Branch => "Local branches",
            Self::Remote => "Remote branches",
            Self::Tag => "Tags",
            Self::Stash => "Stashes",
            Self::Worktree => "Worktrees",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reference {
    pub(crate) kind: ReferenceKind,
    pub(crate) name: String,
    pub(crate) tip: Option<String>,
    pub(crate) is_current: bool,
}

#[derive(Clone, Default)]
pub(crate) struct References {
    pub(crate) entries: Vec<Reference>,
    pub(crate) unavailable: Vec<ReferenceKind>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChangedFile {
    pub(crate) status: char,
    pub(crate) path: Vec<u8>,
    pub(crate) previous_path: Option<Vec<u8>>,
}

impl ChangedFile {
    pub(crate) fn label(&self) -> String {
        String::from_utf8_lossy(&self.path).into_owned()
    }
}

pub(crate) struct CommitDetails {
    pub(crate) id: String,
    pub(crate) author: String,
    pub(crate) date: String,
    pub(crate) message: String,
    pub(crate) parents: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct FileHistoryEntry {
    pub(crate) id: String,
    pub(crate) subject: String,
}

#[derive(Clone)]
pub(crate) struct FileHistory {
    pub(crate) entries: Vec<FileHistoryEntry>,
    pub(crate) truncated: bool,
}

pub(crate) mod graph_refs;
pub(crate) mod operations;
pub(crate) mod rebase;
