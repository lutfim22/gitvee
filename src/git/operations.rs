use std::{io::Read, path::Path, process::Stdio, sync::Mutex};

use super::{
    Head, MetadataError, command, find_git, line, open_repository, parse_id, parse_path,
    read_metadata,
};
use crate::domain::operations::{Action, Area, FileChange, InProgress, Request, Status};

const LIMIT: u64 = 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;
// One process-wide writer also covers multiple tabs pointing at linked worktrees.
pub(super) static WRITER: Mutex<()> = Mutex::new(());
pub(super) const STALE: &str = "The checkout changed. Refresh and review the operation again.";

pub(super) fn git(root: &Path) -> Result<std::process::Command> {
    Ok(command(&find_git().ok_or("Git was not found.")?, root))
}

pub(super) fn git_directory(root: &Path) -> Result<std::path::PathBuf> {
    parse_path(line(&read(root, &["rev-parse", "--absolute-git-dir"])?)).map_err(|_| STALE)
}

fn metadata_error(error: MetadataError) -> &'static str {
    match error {
        MetadataError::OutputLimit => "The result exceeds the 1 MiB review limit.",
        _ => "Git could not read the working tree.",
    }
}

fn read(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    read_metadata(git(root)?.args(args), LIMIT).map_err(metadata_error)
}

pub(crate) fn working_tree_count(root: &Path) -> Result<usize> {
    Ok(crate::domain::operations::changed_paths(&read_files(root)?))
}

fn read_files(root: &Path) -> Result<Vec<FileChange>> {
    let data = read(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    let mut files = Vec::new();
    for row in data.split(|&b| b == 0).filter(|row| !row.is_empty()) {
        let [x, y, b' ', path @ ..] = row else {
            return Err("Invalid Git status record.");
        };
        if path.is_empty() || files.len() >= 10000 {
            return Err("Too many changes to review in one working tree.");
        }
        let mut add = |area, code: u8| {
            files.push(FileChange {
                path: path.to_vec(),
                area,
                code: char::from(code),
            })
        };
        match (*x, *y) {
            (b'?', b'?') => add(Area::Untracked, b'?'),
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => add(Area::Conflict, b'U'),
            _ => {
                if *x != b' ' {
                    add(Area::Staged, *x);
                }
                if *y != b' ' {
                    add(Area::Unstaged, *y);
                }
            }
        }
    }
    Ok(files)
}

pub(crate) fn status(root: &Path) -> Result<Status> {
    let repo = open_repository(root).map_err(|_| "The working tree is unavailable.")?;
    // Git for Windows can expand the runner's short directory names. Accept
    // equivalent roots but still reject a directory inside another worktree.
    if repo.root != root
        && repo.root.canonicalize().map_err(|_| STALE)? != root.canonicalize().map_err(|_| STALE)?
    {
        return Err(STALE);
    }
    let files = read_files(root)?;
    let git_dir = git_directory(root)?;
    let rebase = super::rebase::progress(&git_dir);
    let operation = if rebase.is_some() {
        Some(InProgress::Rebase)
    } else if ["rebase-merge", "rebase-apply", "BISECT_START", "sequencer"]
        .iter()
        .any(|m| git_dir.join(m).exists())
    {
        Some(InProgress::External)
    } else if git_dir.join("MERGE_HEAD").exists() {
        Some(InProgress::Merge)
    } else if git_dir.join("CHERRY_PICK_HEAD").exists() {
        Some(InProgress::CherryPick)
    } else if git_dir.join("REVERT_HEAD").exists() {
        Some(InProgress::Revert)
    } else {
        None
    };
    let remotes = String::from_utf8(read(root, &["remote"])?)
        .map_err(|_| "Unsupported remote name.")?
        .lines()
        .map(str::to_owned)
        .collect();
    let stash = read(
        root,
        &["for-each-ref", "--format=%(objectname)", "refs/stash"],
    )?;
    let upstream = if let Head::Branch(name) = &repo.head {
        let record = read(
            root,
            &[
                "for-each-ref",
                "--format=%(upstream:remotename)%00%(upstream:remoteref)",
                &format!("refs/heads/{name}"),
            ],
        )?;
        let record =
            std::str::from_utf8(line(&record)).map_err(|_| "Unsupported upstream name.")?;
        record.split_once('\0').and_then(|(remote, reference)| {
            Some((
                remote.to_owned(),
                reference.strip_prefix("refs/heads/")?.to_owned(),
            ))
        })
    } else {
        None
    };
    Ok(Status {
        upstream,
        files,
        branch: match repo.head {
            Head::Branch(b) | Head::Unborn(b) => Some(b),
            _ => None,
        },
        head: repo.revision,
        operation,
        rebase,
        remotes,
        stash: parse_id(line(&stash)).map(str::to_owned),
        index_changes: read(
            root,
            &[
                "diff",
                "--cached",
                "--raw",
                "--no-abbrev",
                "--no-renames",
                "-z",
                "--no-ext-diff",
                "--",
            ],
        )?,
    })
}

#[cfg(test)]
pub(crate) fn patch(root: &Path, file: &FileChange) -> Result<Vec<crate::editor::DiffLine>> {
    let bytes = patch_bytes(root, file)?;
    super::inspection::parse_patch(&bytes).map_err(metadata_error)
}

fn patch_bytes(root: &Path, file: &FileChange) -> Result<Vec<u8>> {
    let mut cmd = git(root)?;
    cmd.args([
        "--literal-pathspecs",
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--unified=3",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-indent-heuristic",
        "--diff-algorithm=myers",
    ]);
    if file.area == Area::Untracked {
        let path = parse_path(&file.path).map_err(|_| STALE)?;
        let full = root.join(&path);
        let parent = full
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .ok_or(STALE)?;
        if !parent.starts_with(root.canonicalize().map_err(|_| STALE)?)
            || !full
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() || m.is_symlink())
        {
            return Err("This file type cannot be previewed.");
        }
        cmd.args(["--no-index", "--", "/dev/null"]).arg(path);
    } else {
        if file.area == Area::Staged {
            cmd.arg("--cached");
        }
        cmd.arg("--")
            .arg(parse_path(&file.path).map_err(|_| STALE)?);
    }
    super::read_bounded(&mut cmd, LIMIT, file.area == Area::Untracked).map_err(metadata_error)
}

pub(crate) fn edit_patch(
    root: &Path,
    file: &FileChange,
) -> Result<(
    Vec<crate::editor::DiffLine>,
    Option<crate::editor::patch::native::Patch>,
)> {
    let raw = patch_bytes(root, file)?;
    let lines = super::inspection::parse_patch(&raw).map_err(metadata_error)?;
    let patch = if file.code == 'M' && matches!(file.area, Area::Unstaged | Area::Staged) {
        crate::editor::patch::native::Patch::parse(raw)
    } else {
        None
    };
    Ok((lines, patch))
}

pub(crate) fn apply_patch(
    root: &Path,
    expected: &Status,
    file: &FileChange,
    patch: &crate::editor::patch::native::Patch,
    selection: crate::editor::patch::Selection,
) -> Result<()> {
    use std::io::Write;
    let _guard = WRITER
        .lock()
        .map_err(|_| "Restart GitVee to recover the operation lock.")?;
    if status(root)? != *expected
        || !expected.files.contains(file)
        || expected.operation.is_some()
        || expected
            .files
            .iter()
            .any(|file| file.area == Area::Conflict)
        || patch_bytes(root, file)? != patch.raw
    {
        return Err("The file or index changed. Reopen the diff before staging.");
    }
    let bytes = patch
        .select(selection, file.area == Area::Staged)
        .ok_or("Select a changed line or hunk.")?;
    let mut cmd = git(root)?;
    let mut child = cmd
        .env("GIT_ALLOW_PROTOCOL", "")
        .args([
            "apply",
            "--cached",
            "--unidiff-zero",
            "--whitespace=nowarn",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not start Git.")?;
    let written = child
        .stdin
        .take()
        .ok_or("Could not write the patch.")
        .and_then(|mut input| {
            input
                .write_all(&bytes)
                .map_err(|_| "Could not write the patch.")
        });
    let result = child.wait().map_err(|_| "Could not read Git's result.")?;
    written?;
    if !result.success() {
        return Err("Git could not apply this selection. Reopen the diff to review the index.");
    }
    Ok(())
}

// Git's sequencer can replace ignored files when applying a tree. Check both
// directions of a file/directory collision before entering that machinery.
pub(super) fn protect_ignored_paths(root: &Path, changes: &[u8]) -> Result<()> {
    use std::collections::BTreeSet;
    fn key(bytes: &[u8]) -> String {
        // A conservative fold also protects case-insensitive working trees.
        String::from_utf8_lossy(bytes)
            .trim_end_matches('/')
            .to_lowercase()
    }
    let ignored = read(
        root,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ],
    )?;
    let ignored: BTreeSet<_> = ignored
        .split(|&c| c == 0)
        .filter(|p| !p.is_empty())
        .map(key)
        .collect();
    if ignored.is_empty() {
        return Ok(());
    }
    for path in changes.split(|&c| c == 0).filter(|p| !p.is_empty()) {
        let path = key(path);
        let prefix = format!("{path}/");
        let ancestor = path
            .match_indices('/')
            .any(|(at, _)| ignored.contains(&path[..at]));
        let descendant = ignored
            .range(prefix.clone()..)
            .next()
            .is_some_and(|entry| entry.starts_with(&prefix));
        if ignored.contains(&path) || ancestor || descendant {
            return Err(
                "An ignored local path overlaps this change. Move it to a safe location before retrying.",
            );
        }
    }
    Ok(())
}

pub(crate) fn execute(root: &Path, expected: &Status, request: &Request) -> Result<()> {
    use Action::*;
    let _guard = WRITER
        .lock()
        .map_err(|_| "Restart GitVee to recover the operation lock.")?;
    let state = status(root)?;
    if &state != expected || !request.action.available(&state) {
        return Err(STALE);
    }
    let action = request.action;
    let arg = request.argument.as_str();
    if arg.len() > 8192 || arg.contains('\0') {
        return Err("Invalid operation input.");
    }
    let mut cmd = git(root)?;
    if action.remote() {
        if arg.starts_with('-') || !state.remotes.iter().any(|remote| remote == arg) {
            return Err("Select a configured remote.");
        }
    } else {
        cmd.env("GIT_ALLOW_PROTOCOL", "");
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_MERGE_AUTOEDIT", "no");
    match action {
        Stage | Unstage => {
            let file = request
                .file
                .as_ref()
                .filter(|file| state.files.contains(file))
                .ok_or(STALE)?;
            if (action == Unstage) != (file.area == Area::Staged) || file.area == Area::Conflict {
                return Err(STALE);
            }
            let path = parse_path(&file.path).map_err(|_| STALE)?;
            if root.join(&path).is_dir()
                || state.files.iter().any(|other| {
                    other
                        .path
                        .strip_prefix(&file.path[..])
                        .is_some_and(|tail| tail.starts_with(b"/"))
                })
            {
                return Err(
                    "This path covers a directory or submodule. Review its entries in Git before staging.",
                );
            }
            // Only commands with an explicit file path need literal pathspecs.
            // Applying it globally prevents stash from cleaning untracked files.
            cmd.arg("--literal-pathspecs");
            if action == Stage {
                cmd.args(["add", "-A"]);
            } else if state.head.is_some() {
                cmd.args(["restore", "--staged"]);
            } else {
                cmd.args(["rm", "--cached"]);
            }
            cmd.arg("--")
                .arg(parse_path(&file.path).map_err(|_| STALE)?);
        }
        Commit | Amend => {
            if arg.trim().is_empty() {
                return Err("Enter a commit message.");
            }
            cmd.arg("commit");
            if action == Amend {
                cmd.arg("--amend");
            }
            cmd.args(["-m", arg]);
        }
        CreateBranch | Switch | Merge | Tag => {
            let namespace = if action == Tag { "tags" } else { "heads" };
            let reference = format!("refs/{namespace}/{arg}");
            if arg.is_empty()
                || arg.starts_with('-')
                || matches!(arg, "HEAD" | "@")
                || read(root, &["check-ref-format", &reference]).is_err()
            {
                return Err("Enter a valid literal ref name.");
            }
            match action {
                CreateBranch => cmd.args(["switch", "--no-overwrite-ignore", "-c", arg]),
                Switch => cmd.args(["switch", "--no-overwrite-ignore", "--no-guess", "--", arg]),
                Tag => cmd.args(["tag", "--", arg]),
                _ => cmd.args([
                    "merge",
                    "--no-overwrite-ignore",
                    "--no-edit",
                    "--",
                    &reference,
                ]),
            };
        }
        Stash => {
            cmd.args(["stash", "push", "--include-untracked"]);
        }
        ApplyStash => {
            let stash = state.stash.as_deref().ok_or(STALE)?;
            let changes = read(
                root,
                &[
                    "diff-tree",
                    "-r",
                    "--no-commit-id",
                    "--no-renames",
                    "--name-only",
                    "-z",
                    &format!("{stash}^1"),
                    stash,
                    "--",
                ],
            )?;
            protect_ignored_paths(root, &changes)?;
            cmd.args([
                "stash",
                "apply",
                "--index",
                state.stash.as_deref().ok_or(STALE)?,
            ]);
        }
        Fetch => {
            cmd.args(["fetch", "--no-recurse-submodules", "--", arg]);
        }
        Pull | Push => {
            let branch = state.remote_branch(arg).ok_or(STALE)?;
            if action == Pull {
                // Fetch first so the fast-forward can use merge's ignored-file protection.
                cmd.args([
                    "fetch",
                    "--no-recurse-submodules",
                    "--",
                    arg,
                    &format!("refs/heads/{branch}"),
                ]);
                run_mutation(cmd)?;
                let target = read(root, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"])?;
                let target = parse_id(line(&target)).ok_or(STALE)?;
                if status(root)? != state {
                    return Err(STALE);
                }
                cmd = git(root)?;
                cmd.env("GIT_ALLOW_PROTOCOL", "")
                    .env("GIT_MERGE_AUTOEDIT", "no")
                    .args([
                        "merge",
                        "--ff-only",
                        "--no-autostash",
                        "--no-overwrite-ignore",
                        "--",
                        target,
                    ]);
            } else {
                if read(
                    root,
                    &["config", "--bool", "--get", &format!("remote.{arg}.mirror")],
                )
                .is_ok_and(|v| line(&v) == b"true")
                {
                    return Err("Mirroring remotes require a separate explicit workflow.");
                }
                cmd.args([
                    "push",
                    "--no-follow-tags",
                    "--recurse-submodules=no",
                    "--",
                    arg,
                    &format!("HEAD:refs/heads/{branch}"),
                ]);
            }
        }
        CherryPick | Revert => {
            if parse_id(arg.as_bytes()).is_none() {
                return Err("Enter the full commit ID.");
            }
            let changes = read(
                root,
                &[
                    "diff-tree",
                    "--root",
                    "-r",
                    "--no-commit-id",
                    "--no-renames",
                    "--name-only",
                    "-z",
                    arg,
                    "--",
                ],
            )?;
            protect_ignored_paths(root, &changes)?;
            cmd.args([
                if action == CherryPick {
                    "cherry-pick"
                } else {
                    "revert"
                },
                "--no-edit",
                arg,
            ]);
        }
        Continue | Skip | Abort => {
            if state.rebase.is_some() {
                return super::rebase::recover(root, &state, action);
            }
            let verb = match state.operation {
                Some(InProgress::Merge) => "merge",
                Some(InProgress::CherryPick) => "cherry-pick",
                Some(InProgress::Revert) => "revert",
                _ => return Err(STALE),
            };
            cmd.env("GIT_EDITOR", ":").args([
                verb,
                if action == Continue {
                    "--continue"
                } else {
                    "--abort"
                },
            ]);
        }
    }
    run_mutation(cmd)
}

pub(super) fn run_mutation(mut cmd: std::process::Command) -> Result<()> {
    // Drain diagnostics even after reaching the display limit so a verbose hook cannot block Git.
    let mut child = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Could not start Git.")?;
    let mut stderr = child.stderr.take().ok_or("Could not read Git's result.")?;
    let mut diagnostic = Vec::new();
    let _ = stderr.by_ref().take(16384).read_to_end(&mut diagnostic);
    let _ = std::io::copy(&mut stderr, &mut std::io::sink());
    if child.wait().is_ok_and(|s| s.success()) {
        return Ok(());
    }
    let diagnostic = String::from_utf8_lossy(&diagnostic).to_ascii_lowercase();
    Err(
        if diagnostic.contains("authentication")
            || diagnostic.contains("permission denied")
            || diagnostic.contains("could not read username")
        {
            "Authentication failed. Check your Git credential helper or SSH key."
        } else if diagnostic.contains("could not resolve")
            || diagnostic.contains("unable to access")
            || diagnostic.contains("could not connect")
        {
            "Remote connection failed. Check the network and remote configuration."
        } else if diagnostic.contains("non-fast-forward")
            || diagnostic.contains("fetch first")
            || diagnostic.contains("fast-forward")
        {
            "The branches diverged. Fetch and review their history before retrying."
        } else if diagnostic.contains("conflict") {
            "Git reported conflicts. Review the affected files and operation state."
        } else {
            "Git declined the operation. Review the refreshed status, ref name, identity, signing and hooks."
        },
    )
}
