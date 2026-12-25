mod execution;
pub(crate) use execution::{dispatch, start};
pub(super) use execution::{progress, recover};

use std::path::Path;

use crate::domain::rebase::{Candidate, MAX_STEPS, Plan, checkout};

use super::{
    MetadataError,
    operations::{STALE, git, status},
    parse_id, read_metadata,
};

pub(crate) fn read_plan(root: &Path, base: &str) -> Result<Plan, &'static str> {
    let base = parse_id(base.as_bytes()).ok_or("Select a commit from the graph.")?;
    let before = status(root)?;
    let (branch, tip) = checkout(&before)?;
    if base == tip {
        return Err("Choose an ancestor before the branch tip.");
    }
    let range = format!("{base}..{tip}");
    let output = read_metadata(
        git(root)?
            .args([
                "log",
                "--no-show-signature",
                "--no-notes",
                "--no-decorate",
                "--no-patch",
                "--no-color",
                "--topo-order",
                "--reverse",
                "--encoding=UTF-8",
                "--format=%H%x00%P%x00%s%x00%B",
                "-z",
            ])
            .arg(format!("--max-count={}", MAX_STEPS + 1))
            .arg(range)
            .arg("--"),
        2 * 1024 * 1024,
    )
    .map_err(|error| match error {
        MetadataError::OutputLimit => "This commit range exceeds the preview size limit.",
        _ => "Git could not read the selected commit range.",
    })?;
    if status(root)? != before {
        return Err(STALE);
    }
    Plan::new(
        branch,
        base,
        tip,
        parse_commits(&output).ok_or("Git returned invalid commit data.")?,
    )
}

fn parse_commits(output: &[u8]) -> Option<Vec<Candidate>> {
    if output.is_empty() {
        return Some(Vec::new());
    }
    let mut fields = output.strip_suffix(b"\0")?.split(|&byte| byte == 0);
    let mut commits = Vec::new();
    while let Some(id) = fields.next() {
        let id = parse_id(id)?.to_owned();
        let parents = fields
            .next()?
            .split(|&byte| byte == b' ')
            .filter(|parent| !parent.is_empty())
            .map(|parent| {
                parse_id(parent)
                    .filter(|parent| parent.len() == id.len())
                    .map(str::to_owned)
            })
            .collect::<Option<_>>()?;
        let subject = std::str::from_utf8(fields.next()?).ok()?.to_owned();
        let message = std::str::from_utf8(fields.next()?).ok()?.to_owned();
        commits.push(Candidate {
            id,
            parents,
            subject,
            message,
        });
    }
    Some(commits)
}
