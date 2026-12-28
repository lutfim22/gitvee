use std::path::Path;

use super::{MetadataError, command, find_git, parse_id, read_metadata};

pub(crate) const PAGE_SIZE: usize = 500;
pub(crate) const MAX_HISTORY_ROWS: usize = 8_000;
const MAX_PARENTS: usize = 1024;
const MAX_OUTPUT_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct HistoryPage {
    pub(crate) commits: Vec<HistoryCommit>,
    pub(crate) truncated: bool,
}

#[derive(Debug)]
pub(crate) struct HistoryCommit {
    pub(crate) id: String,
    pub(crate) parents: Vec<String>,
    pub(crate) author: String,
    pub(crate) subject: String,
    pub(crate) is_stash: bool,
}

#[cfg(test)]
pub(crate) fn read_history(repository: &super::Repository) -> Result<HistoryPage, MetadataError> {
    read_history_at(&repository.root, repository.revision.as_deref(), PAGE_SIZE)
}

pub(crate) fn read_history_at(
    root: &Path,
    revision: Option<&str>,
    limit: usize,
) -> Result<HistoryPage, MetadataError> {
    let Some(revision) = revision else {
        return Ok(HistoryPage {
            commits: Vec::new(),
            truncated: false,
        });
    };
    read_log(root, [revision], false, limit)
}

fn read_log<'a>(
    root: &Path,
    tips: impl IntoIterator<Item = &'a str>,
    all_branches: bool,
    limit: usize,
) -> Result<HistoryPage, MetadataError> {
    let limit = limit.min(MAX_HISTORY_ROWS);
    let git = find_git().ok_or(MetadataError::ReadFailed)?;
    let mut query = command(&git, root);
    query
        .args([
            "log",
            "--no-show-signature",
            "--no-notes",
            "--no-decorate",
            "--no-patch",
            "--no-color",
            "--topo-order",
            "--encoding=UTF-8",
            "--format=%H%x00%P%x00%an%x00%s",
            "-z",
        ])
        .arg(format!("--max-count={}", limit + 1));
    if all_branches {
        query.args(["--branches", "--remotes"]);
    }
    for tip in tips {
        query.arg(parse_id(tip.as_bytes()).ok_or(MetadataError::InvalidMetadata)?);
    }
    query.arg("--");

    parse_page(&read_metadata(&mut query, MAX_OUTPUT_BYTES)?, limit)
}

/// Stash snapshots have internal index and untracked parents. Only the
/// original base belongs to the history below a stash marker.
fn stash_record(mut record: HistoryCommit) -> HistoryCommit {
    record.parents.truncate(1);
    record.is_stash = true;
    record
}

pub(crate) fn read_checkout_history(
    root: &Path,
    revision: Option<&str>,
    limit: usize,
) -> Result<HistoryPage, MetadataError> {
    const STASH_LIMIT: usize = 64;
    let git = find_git().ok_or(MetadataError::ReadFailed)?;
    let stashes = read_metadata(
        command(&git, root).args([
            "stash",
            "list",
            "--no-show-signature",
            "--no-notes",
            "--format=%H%x00%P%x00%an%x00%s",
            "-z",
            "-n64",
        ]),
        MAX_OUTPUT_BYTES,
    )
    .and_then(|output| parse_page(&output, STASH_LIMIT))
    .map_or_else(|_| Vec::new(), |page| page.commits);

    let page = read_log(
        root,
        revision.into_iter().chain(
            stashes
                .iter()
                .filter_map(|stash| stash.parents.first().map(String::as_str)),
        ),
        true,
        limit,
    );
    let mut page = match page {
        // A missing stash base must not hide the branch graph. Stashes with
        // a loaded base can still be placed in the fallback page.
        Err(MetadataError::ReadFailed) if !stashes.is_empty() => {
            read_log(root, revision, true, limit)?
        }
        other => other?,
    };
    page.commits.extend(stashes.into_iter().map(stash_record));
    Ok(page)
}

pub(crate) fn read_stash_history(
    root: &Path,
    revision: &str,
    limit: usize,
) -> Result<HistoryPage, MetadataError> {
    let stash = read_log(root, [revision], false, 1)?
        .commits
        .into_iter()
        .next()
        .ok_or(MetadataError::InvalidMetadata)?;
    let base = stash
        .parents
        .first()
        .ok_or(MetadataError::InvalidMetadata)?;
    let mut page = read_log(root, [base.as_str()], false, limit)?;
    page.commits.push(stash_record(stash));
    Ok(page)
}

fn parse_page(output: &[u8], limit: usize) -> Result<HistoryPage, MetadataError> {
    let mut commits = Vec::new();
    if !output.is_empty() {
        let fields = output
            .strip_suffix(b"\0")
            .ok_or(MetadataError::InvalidMetadata)?;
        let mut fields = fields.split(|&byte| byte == 0);
        while let Some(id) = fields.next() {
            let parents = fields.next().ok_or(MetadataError::InvalidMetadata)?;
            let author = fields.next().ok_or(MetadataError::InvalidMetadata)?;
            let subject = fields.next().ok_or(MetadataError::InvalidMetadata)?;
            let id = parse_id(id).ok_or(MetadataError::InvalidMetadata)?;
            let parents = parents
                .split(|&byte| byte == b' ')
                .filter(|parent| !parent.is_empty())
                .take(MAX_PARENTS + 1)
                .map(|parent| {
                    parse_id(parent)
                        .filter(|parent| parent.len() == id.len())
                        .map(str::to_owned)
                        .ok_or(MetadataError::InvalidMetadata)
                })
                .collect::<Result<Vec<_>, _>>()?;
            if parents.len() > MAX_PARENTS {
                return Err(MetadataError::OutputLimit);
            }
            commits.push(HistoryCommit {
                id: id.to_owned(),
                parents,
                author: String::from_utf8_lossy(author).into_owned(),
                subject: String::from_utf8_lossy(subject).into_owned(),
                is_stash: false,
            });
        }
    }
    let truncated = commits.len() > limit;
    commits.truncate(limit);
    Ok(HistoryPage { commits, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_parents_outside_the_displayed_page() {
        let child = "a".repeat(40);
        let parent = "b".repeat(40);
        let output = format!(
            "{child}\0{parent}\0João Silva\0A subject | with punctuation\0{parent}\0\0João Silva\0\0"
        );
        let page = parse_page(output.as_bytes(), 1).unwrap();
        assert!(page.truncated);
        assert_eq!(page.commits.len(), 1);
        assert_eq!(page.commits[0].parents, [parent]);
        assert_eq!(page.commits[0].author, "João Silva");
        assert_eq!(page.commits[0].subject, "A subject | with punctuation");
    }

    #[test]
    fn rejects_incomplete_records() {
        assert!(matches!(
            parse_page(b"incomplete\0record\0", 1),
            Err(MetadataError::InvalidMetadata)
        ));
    }
}
