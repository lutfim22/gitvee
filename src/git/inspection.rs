use std::{path::Path, process::Command};

use crate::{
    domain::{ChangedFile, CommitDetails, FileHistory, FileHistoryEntry},
    editor::{Change, DiffLine},
};

use super::{MetadataError, command, find_git, parse_id, parse_path, read_metadata};

const METADATA_LIMIT: u64 = 2 * 1024 * 1024;
const PATCH_LIMIT: u64 = 4 * 1024 * 1024;
const FILE_HISTORY_LIMIT: usize = 100;

fn local_command(root: &Path) -> Result<Command, MetadataError> {
    let git = find_git().ok_or(MetadataError::ReadFailed)?;
    let mut cmd = command(&git, root);
    cmd.arg("--literal-pathspecs");
    Ok(cmd)
}

pub(crate) fn read_commit(root: &Path, id: &str) -> Result<CommitDetails, MetadataError> {
    let id = object_id(id.as_bytes())?;
    let output = read_metadata(
        local_command(root)?.args([
            "log",
            "-1",
            "--no-show-signature",
            "--no-notes",
            "--no-patch",
            "--encoding=UTF-8",
            "-z",
            "--format=%H%x00%P%x00%an%x00%aI%x00%B",
            &id,
            "--",
        ]),
        METADATA_LIMIT,
    )?;
    let fields = nul_fields(&output)?;
    let [found, parents, author, date, message] = fields.as_slice() else {
        return Err(MetadataError::InvalidMetadata);
    };
    if *found != id.as_bytes() {
        return Err(MetadataError::InvalidMetadata);
    }
    let parents = parents
        .split(|byte| *byte == b' ')
        .filter(|parent| !parent.is_empty())
        .map(object_id)
        .collect::<Result<_, _>>()?;
    Ok(CommitDetails {
        id,
        author: display(author),
        date: display(date),
        message: display(message).trim_end().to_owned(),
        parents,
    })
}

pub(crate) struct StashDetails {
    pub(crate) detail: CommitDetails,
    pub(crate) changes: Vec<ChangedFile>,
    pub(crate) untracked: Option<UntrackedFiles>,
}

#[derive(Clone)]
pub(crate) struct UntrackedFiles {
    pub(crate) revision: String,
    pub(crate) paths: Vec<Vec<u8>>,
}

pub(crate) fn read_stash(root: &Path, id: &str) -> Result<StashDetails, MetadataError> {
    let mut detail = read_commit(root, id)?;
    let mut changes = read_changes(root, id, detail.parents.first().map(String::as_str))?;
    let untracked = if let Some(revision) = detail.parents.get(2) {
        let files = read_changes(root, revision, None)?;
        let paths = files.iter().map(|file| file.path.clone()).collect();
        changes.extend(files);
        Some(UntrackedFiles {
            revision: revision.clone(),
            paths,
        })
    } else {
        None
    };
    detail.parents.truncate(1);
    Ok(StashDetails {
        detail,
        changes,
        untracked,
    })
}

pub(crate) fn read_changes(
    root: &Path,
    id: &str,
    parent: Option<&str>,
) -> Result<Vec<ChangedFile>, MetadataError> {
    let mut cmd = diff_command(root)?;
    cmd.args(["--name-status", "-z"]);
    append_comparison(&mut cmd, id, parent)?;
    let output = read_metadata(&mut cmd, METADATA_LIMIT)?;
    if output.is_empty() {
        return Ok(Vec::new());
    }
    let fields = nul_fields(&output)?;
    let mut fields = fields.into_iter();
    let mut files = Vec::new();
    while let Some(status) = fields.next() {
        let status = match status {
            [b'R' | b'C', score @ ..]
                if !score.is_empty() && score.iter().all(u8::is_ascii_digit) =>
            {
                status[0]
            }
            [code @ (b'A' | b'D' | b'M' | b'T')] => *code,
            _ => return Err(MetadataError::InvalidMetadata),
        };
        let first = next_path(&mut fields)?;
        let (previous_path, path) = if matches!(status, b'R' | b'C') {
            (Some(first), next_path(&mut fields)?)
        } else {
            (None, first)
        };
        files.push(ChangedFile {
            status: char::from(status),
            path,
            previous_path,
        });
    }
    Ok(files)
}

pub(crate) fn read_patch(
    root: &Path,
    id: &str,
    parent: Option<&str>,
    file: &ChangedFile,
) -> Result<Vec<DiffLine>, MetadataError> {
    let mut cmd = diff_command(root)?;
    cmd.args([
        "--patch",
        "--unified=3",
        "--no-indent-heuristic",
        "--diff-algorithm=myers",
    ]);
    append_comparison(&mut cmd, id, parent)?;
    cmd.arg(git_path(&file.path)?);
    if let Some(previous) = &file.previous_path {
        cmd.arg(git_path(previous)?);
    }
    let output = read_metadata(&mut cmd, PATCH_LIMIT)?;
    parse_patch(&output)
}

pub(crate) fn read_file_history(
    root: &Path,
    id: &str,
    file: &ChangedFile,
) -> Result<FileHistory, MetadataError> {
    let mut cmd = local_command(root)?;
    cmd.args([
        "log",
        "--follow",
        "--no-show-signature",
        "--no-notes",
        "--no-patch",
        "--encoding=UTF-8",
        "-z",
        "--format=%H%x00%s",
    ])
    .arg(format!("--max-count={}", FILE_HISTORY_LIMIT + 1))
    .arg(object_id(id.as_bytes())?)
    .arg("--")
    .arg(git_path(&file.path)?);
    let output = read_metadata(&mut cmd, METADATA_LIMIT)?;
    let fields = if output.is_empty() {
        Vec::new()
    } else {
        nul_fields(&output)?
    };
    let (pairs, remainder) = fields.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(MetadataError::InvalidMetadata);
    }
    let entries = pairs
        .iter()
        .take(FILE_HISTORY_LIMIT)
        .map(|pair| {
            Ok(FileHistoryEntry {
                id: object_id(pair[0])?,
                subject: display(pair[1]),
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(FileHistory {
        entries,
        truncated: fields.len() / 2 > FILE_HISTORY_LIMIT,
    })
}

fn diff_command(root: &Path) -> Result<Command, MetadataError> {
    let mut cmd = local_command(root)?;
    cmd.args([
        "diff-tree",
        "-r",
        "--root",
        "--no-commit-id",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--find-renames",
        "--ignore-submodules=none",
    ]);
    Ok(cmd)
}

fn append_comparison(
    cmd: &mut Command,
    id: &str,
    parent: Option<&str>,
) -> Result<(), MetadataError> {
    if let Some(parent) = parent {
        cmd.arg(object_id(parent.as_bytes())?);
    }
    cmd.arg(object_id(id.as_bytes())?).arg("--");
    Ok(())
}

fn object_id(bytes: &[u8]) -> Result<String, MetadataError> {
    parse_id(bytes)
        .map(str::to_owned)
        .ok_or(MetadataError::InvalidMetadata)
}

fn nul_fields(output: &[u8]) -> Result<Vec<&[u8]>, MetadataError> {
    Ok(output
        .strip_suffix(b"\0")
        .ok_or(MetadataError::InvalidMetadata)?
        .split(|&byte| byte == 0)
        .collect())
}

fn next_path<'a>(fields: &mut impl Iterator<Item = &'a [u8]>) -> Result<Vec<u8>, MetadataError> {
    fields
        .next()
        .filter(|path| !path.is_empty())
        .map(<[u8]>::to_vec)
        .ok_or(MetadataError::InvalidMetadata)
}

fn git_path(bytes: &[u8]) -> Result<std::path::PathBuf, MetadataError> {
    parse_path(bytes).map_err(|_| MetadataError::InvalidMetadata)
}

fn display(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub(super) fn parse_patch(bytes: &[u8]) -> Result<Vec<DiffLine>, MetadataError> {
    let mut rows = Vec::new();
    let mut hunk = None;
    for bytes in bytes.split_inclusive(|byte| *byte == b'\n') {
        let line = display(bytes.strip_suffix(b"\n").unwrap_or(bytes));
        if line.starts_with("@@ ") {
            let mut fields = line.split_whitespace().skip(1);
            let old = parse_range(fields.next(), '-')?;
            let new = parse_range(fields.next(), '+')?;
            hunk = Some((old, new));
        } else if let Some((old, new)) = &mut hunk {
            let (number_old, number_new, change) = match line.as_bytes().first() {
                Some(b' ') => (Some(consume(old)?), Some(consume(new)?), Change::Context),
                Some(b'-') => (Some(consume(old)?), None, Change::Removed),
                Some(b'+') => (None, Some(consume(new)?), Change::Added),
                Some(b'\\') => continue,
                _ => return Err(MetadataError::InvalidMetadata),
            };
            rows.push(DiffLine {
                old: number_old,
                new: number_new,
                change,
                text: line[1..].to_owned().into(),
            });
            if old.1 == 0 && new.1 == 0 {
                hunk = None;
            }
        }
    }
    if hunk.is_some() {
        return Err(MetadataError::InvalidMetadata);
    }
    Ok(rows)
}

fn parse_range(field: Option<&str>, prefix: char) -> Result<(usize, usize), MetadataError> {
    let range = field
        .and_then(|field| field.strip_prefix(prefix))
        .ok_or(MetadataError::InvalidMetadata)?;
    let (line, count) = range.split_once(',').unwrap_or((range, "1"));
    let line = line.parse().map_err(|_| MetadataError::InvalidMetadata)?;
    let count = count.parse().map_err(|_| MetadataError::InvalidMetadata)?;
    Ok((line, count))
}

fn consume(range: &mut (usize, usize)) -> Result<usize, MetadataError> {
    let line = range.0;
    range.0 = line.checked_add(1).ok_or(MetadataError::InvalidMetadata)?;
    range.1 = range
        .1
        .checked_sub(1)
        .ok_or(MetadataError::InvalidMetadata)?;
    Ok(line)
}
