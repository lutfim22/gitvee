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
    let revision = parse_id(revision.as_bytes()).ok_or(MetadataError::InvalidMetadata)?;
    let limit = limit.min(MAX_HISTORY_ROWS);
    let git = find_git().ok_or(MetadataError::ReadFailed)?;
    let output = read_metadata(
        command(&git, root)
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
            .arg(format!("--max-count={}", limit + 1))
            .arg(revision)
            .arg("--"),
        MAX_OUTPUT_BYTES,
    )?;

    parse_page(&output, limit)
}

// Stash index and untracked parents describe stored data. In the history view,
// connect each stash only to the commit on which it was created.
pub(crate) fn read_checkout_history(
    root: &Path,
    revision: Option<&str>,
    limit: usize,
) -> Result<HistoryPage, MetadataError> {
    let mut page = read_history_at(root, revision, limit)?;
    let Some(git) = find_git() else {
        return Ok(page);
    };
    const STASH_LIMIT: usize = 64;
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
    .and_then(|output| parse_page(&output, STASH_LIMIT));
    if let Ok(stashes) = stashes {
        let mut ids: std::collections::HashSet<_> = page
            .commits
            .iter()
            .map(|commit| commit.id.clone())
            .collect();
        let mut rows = stashes
            .commits
            .into_iter()
            .filter_map(|mut stash| {
                stash.parents.truncate(1);
                ids.insert(stash.id.clone()).then_some(stash)
            })
            .collect::<Vec<_>>();
        rows.append(&mut page.commits);
        page.commits = rows;
    }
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
