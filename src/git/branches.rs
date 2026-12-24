use super::{MetadataError, Repository, command, find_git, line, read_metadata};
use crate::domain::LocalBranch;

const MAX_OUTPUT_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn read_local_branches(
    repository: &Repository,
) -> Result<Vec<LocalBranch>, MetadataError> {
    let git = find_git().ok_or(MetadataError::ReadFailed)?;
    let output = read_metadata(
        command(&git, &repository.root).args([
            "for-each-ref",
            "--sort=refname",
            "--format=%(HEAD)%00%(refname)",
            "refs/heads/",
        ]),
        MAX_OUTPUT_BYTES,
    )?;

    output
        .split_inclusive(|&byte| byte == b'\n')
        .map(parse_branch)
        .collect()
}

fn parse_branch(record: &[u8]) -> Result<LocalBranch, MetadataError> {
    if !record.ends_with(b"\n") {
        return Err(MetadataError::InvalidMetadata);
    }
    let [marker @ (b'*' | b' '), 0, name @ ..] = line(record) else {
        return Err(MetadataError::InvalidMetadata);
    };
    let name = name
        .strip_prefix(b"refs/heads/")
        .filter(|name| !name.is_empty() && !name.iter().any(u8::is_ascii_control))
        .ok_or(MetadataError::InvalidMetadata)?;

    Ok(LocalBranch {
        name: String::from_utf8_lossy(name).into_owned(),
        is_current: *marker == b'*',
    })
}
