use std::path::Path;

use super::{
    MetadataError, Repository, command, find_git, line, parse_id, parse_path, read_metadata,
};
use crate::domain::{Reference, ReferenceKind, References};

const MAX_OUTPUT_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn read_references(repository: &Repository) -> Result<References, MetadataError> {
    let git = find_git().ok_or(MetadataError::ReadFailed)?;
    let root = &repository.root;
    let output = read_metadata(
        command(&git, root).args([
            "for-each-ref",
            "--sort=refname",
            "--format=%(HEAD)%00%(refname)%00%(objectname)%00%(*objectname)%00%(symref)",
            "refs/heads/",
            "refs/remotes/",
            "refs/tags/",
        ]),
        MAX_OUTPUT_BYTES,
    )?;
    let entries = output
        .split_inclusive(|&byte| byte == b'\n')
        .map(parse_ref)
        .filter_map(Result::transpose)
        .collect::<Result<_, _>>()?;
    let mut references = References {
        entries,
        unavailable: Vec::new(),
    };
    for (kind, result) in [
        (ReferenceKind::Stash, read_stashes(&git, root)),
        (ReferenceKind::Worktree, read_worktrees(&git, root)),
    ] {
        match result {
            Ok(entries) => references.entries.extend(entries),
            Err(_) => references.unavailable.push(kind),
        }
    }
    Ok(references)
}

fn parse_ref(record: &[u8]) -> Result<Option<Reference>, MetadataError> {
    let fields: Vec<_> = line(record).split(|&byte| byte == 0).collect();
    let [marker, reference, object, peeled, symbolic] = fields.as_slice() else {
        return Err(MetadataError::InvalidMetadata);
    };
    if !symbolic.is_empty() {
        return Ok(None);
    }
    let scopes = [
        (b"refs/heads/".as_slice(), ReferenceKind::Branch),
        (b"refs/remotes/".as_slice(), ReferenceKind::Remote),
        (b"refs/tags/".as_slice(), ReferenceKind::Tag),
    ];
    let (name, kind) = scopes
        .into_iter()
        .find_map(|(prefix, kind)| reference.strip_prefix(prefix).map(|name| (name, kind)))
        .ok_or(MetadataError::InvalidMetadata)?;
    let tip = if peeled.is_empty() { object } else { peeled };
    Ok(Some(Reference {
        kind,
        name: display(name),
        tip: Some(
            parse_id(tip)
                .ok_or(MetadataError::InvalidMetadata)?
                .to_owned(),
        ),
        is_current: *marker == b"*",
    }))
}

fn read_stashes(git: &Path, root: &Path) -> Result<Vec<Reference>, MetadataError> {
    let output = read_metadata(
        command(git, root).args([
            "stash",
            "list",
            "--no-show-signature",
            "--no-notes",
            "-z",
            "--format=%gd%x00%H%x00%s",
        ]),
        MAX_OUTPUT_BYTES,
    )?;
    if output.is_empty() {
        return Ok(Vec::new());
    }
    let fields: Vec<_> = output
        .strip_suffix(b"\0")
        .ok_or(MetadataError::InvalidMetadata)?
        .split(|&byte| byte == 0)
        .collect();
    let (rows, remainder) = fields.as_chunks::<3>();
    if !remainder.is_empty() {
        return Err(MetadataError::InvalidMetadata);
    }
    rows.iter()
        .map(|[name, id, subject]| {
            Ok(Reference {
                kind: ReferenceKind::Stash,
                name: format!("{} · {}", display(name), display(subject)),
                tip: Some(
                    parse_id(id)
                        .ok_or(MetadataError::InvalidMetadata)?
                        .to_owned(),
                ),
                is_current: false,
            })
        })
        .collect()
}

fn read_worktrees(git: &Path, root: &Path) -> Result<Vec<Reference>, MetadataError> {
    let output = read_metadata(
        command(git, root).args(["worktree", "list", "--porcelain", "-z"]),
        MAX_OUTPUT_BYTES,
    )?;
    let mut entries = Vec::new();
    for record in output.split(|&byte| byte == 0) {
        if let Some(path) = record.strip_prefix(b"worktree ") {
            let path = parse_path(path).map_err(|_| MetadataError::InvalidMetadata)?;
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
            entries.push(Reference {
                kind: ReferenceKind::Worktree,
                name,
                tip: None,
                is_current: path == root,
            });
        } else if let Some(head) = record.strip_prefix(b"HEAD ").and_then(parse_id)
            && let Some(entry) = entries.last_mut()
            && head.bytes().any(|byte| byte != b'0')
        {
            entry.tip = Some(head.to_owned());
        }
    }
    Ok(entries)
}

fn display(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
