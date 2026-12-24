#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LocalBranch {
    pub(crate) name: String,
    pub(crate) is_current: bool,
}
