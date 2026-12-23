use std::{io::Read, process::Stdio};

use super::{Repository, command, find_git, parse_id};

const PAGE_SIZE: usize = 500;
const MAX_PARENTS: usize = 1024;
const MAX_OUTPUT_BYTES: u64 = 8 * 1024 * 1024;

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

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HistoryError {
    ReadFailed,
    OutputLimit,
    InvalidMetadata,
}

pub(crate) fn read_history(repository: &Repository) -> Result<HistoryPage, HistoryError> {
    let Some(revision) = &repository.revision else {
        return Ok(HistoryPage {
            commits: Vec::new(),
            truncated: false,
        });
    };
    let git = find_git().ok_or(HistoryError::ReadFailed)?;
    let mut child = command(&git, &repository.root)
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
        .arg(format!("--max-count={}", PAGE_SIZE + 1))
        .arg(revision)
        .arg("--")
        .env("GIT_ALLOW_PROTOCOL", "")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| HistoryError::ReadFailed)?;

    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("history stdout is piped")
        .take(MAX_OUTPUT_BYTES + 1)
        .read_to_end(&mut output);
    let too_large = output.len() as u64 > MAX_OUTPUT_BYTES;
    if too_large || read.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| HistoryError::ReadFailed)?;
    if too_large {
        return Err(HistoryError::OutputLimit);
    }
    if read.is_err() || !status.success() {
        return Err(HistoryError::ReadFailed);
    }

    parse_page(&output, PAGE_SIZE)
}

fn parse_page(output: &[u8], limit: usize) -> Result<HistoryPage, HistoryError> {
    let mut commits = Vec::new();
    if !output.is_empty() {
        let fields = output
            .strip_suffix(b"\0")
            .ok_or(HistoryError::InvalidMetadata)?;
        let mut fields = fields.split(|&byte| byte == 0);
        while let Some(id) = fields.next() {
            let parents = fields.next().ok_or(HistoryError::InvalidMetadata)?;
            let author = fields.next().ok_or(HistoryError::InvalidMetadata)?;
            let subject = fields.next().ok_or(HistoryError::InvalidMetadata)?;
            let id = parse_id(id).ok_or(HistoryError::InvalidMetadata)?;
            let parents = parents
                .split(|&byte| byte == b' ')
                .filter(|parent| !parent.is_empty())
                .take(MAX_PARENTS + 1)
                .map(|parent| {
                    parse_id(parent)
                        .filter(|parent| parent.len() == id.len())
                        .map(str::to_owned)
                        .ok_or(HistoryError::InvalidMetadata)
                })
                .collect::<Result<Vec<_>, _>>()?;
            if parents.len() > MAX_PARENTS {
                return Err(HistoryError::OutputLimit);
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
            Err(HistoryError::InvalidMetadata)
        ));
    }
}
