use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::domain::{
    operations::{Action, Area, RebaseProgress, Status},
    rebase::{Plan, checkout},
};

use super::read_plan;
use crate::git::{
    operations::{STALE, WRITER, git, git_directory, protect_ignored_paths, run_mutation, status},
    parse_id, read_metadata,
};

const OWNER: &str = "gitvee-plan";
const EDITOR_ROOT: &str = "GITVEE_REBASE_DIRECTORY";
const EDITOR_PLAN: &str = "GITVEE_REBASE_PREPARATION";
const STATE_LIMIT: u64 = 2 * 1024 * 1024;
const EDITOR_FLAG: &str = "--gitvee-rebase-editor";

type Result<T> = std::result::Result<T, &'static str>;

struct Preparation(PathBuf);

impl Preparation {
    fn new(root: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..32 {
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!("gitvee-rebase-{}-{sequence}", std::process::id()));
            #[cfg(unix)]
            let created = {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(&path)
            };
            #[cfg(not(unix))]
            let created = fs::create_dir(&path);
            match created {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => break,
            }
        }
        Err("Could not prepare a private rebase plan.")
    }
}

impl Drop for Preparation {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn start(root: &Path, plan: &Plan) -> Result<()> {
    let _guard = WRITER.lock().map_err(|_| STALE)?;
    plan.validate()?;
    let state = status(root)?;
    let (branch, tip) = checkout(&state)?;
    if branch != plan.branch || tip != plan.tip {
        return Err(STALE);
    }
    let original = read_plan(root, &plan.base)?;
    if original.steps().len() != plan.steps().len()
        || !original.steps().iter().all(|entry| {
            plan.steps()
                .iter()
                .any(|step| entry.commit.id == step.commit.id)
        })
    {
        return Err(STALE);
    }

    let paths = read_metadata(
        git(root)?
            .args([
                "log",
                "--no-notes",
                "--no-show-signature",
                "--format=",
                "--name-only",
                "--no-renames",
                "--no-ext-diff",
                "-z",
            ])
            .arg(format!("{}..{}", plan.base, plan.tip))
            .arg("--"),
        STATE_LIMIT,
    )
    .map_err(|_| "Could not verify paths touched by this plan.")?;
    protect_ignored_paths(root, &paths)?;

    let directory = git_directory(root)?.canonicalize().map_err(|_| STALE)?;
    let preparation = Preparation::new(&directory)?;
    let owner = format!("refs/heads/{}\n{}\n{}\n", plan.branch, plan.tip, plan.base);
    let original_todo = original
        .steps()
        .iter()
        .map(|step| format!("pick {}\n", step.commit.id))
        .collect::<String>();
    let todo = plan
        .steps()
        .iter()
        .map(|step| {
            format!(
                "{} {}\n",
                step.action.label().to_ascii_lowercase(),
                step.commit.id
            )
        })
        .collect::<String>();

    let save = || -> io::Result<()> {
        write_new(&preparation.0.join("identity"), owner.as_bytes())?;
        write_new(&preparation.0.join("original"), original_todo.as_bytes())?;
        write_new(&preparation.0.join("approved"), todo.as_bytes())?;
        write_new(&preparation.0.join("paths"), &paths)?;
        for step in plan.steps() {
            if step.action == crate::domain::rebase::Action::Reword {
                write_new(
                    &preparation.0.join(&step.commit.id),
                    step.message().as_bytes(),
                )?;
            }
        }
        Ok(())
    };
    save().map_err(|_| "Could not write the reviewed rebase plan.")?;
    if status(root)? != state {
        return Err(STALE);
    }

    let mut command = editor_command(root, &directory)?;
    command
        .env(EDITOR_PLAN, &preparation.0)
        .args([
            "rebase",
            "--interactive",
            "--no-autostash",
            "--no-autosquash",
            "--no-update-refs",
            "--no-rebase-merges",
            "--no-fork-point",
            "--reapply-cherry-picks",
            "--keep-empty",
            "--empty=keep",
            "--no-rerere-autoupdate",
        ])
        .arg(&plan.base);
    run_mutation(command)
}

pub(in crate::git) fn recover(root: &Path, expected: &Status, action: Action) -> Result<()> {
    let directory = git_directory(root)?.canonicalize().map_err(|_| STALE)?;
    let state = status(root)?;
    if &state != expected || state.rebase.is_none() {
        return Err(STALE);
    }
    if state.files.iter().any(|file| file.area == Area::Untracked) {
        return Err("Move untracked files outside this worktree before recovering the rebase.");
    }
    let paths =
        read_file(&directory.join("rebase-merge").join(OWNER).join("paths")).map_err(|_| STALE)?;
    protect_ignored_paths(root, &paths)?;
    let verb = match action {
        Action::Continue => "--continue",
        Action::Skip => "--skip",
        Action::Abort => "--abort",
        _ => return Err(STALE),
    };
    let mut command = editor_command(root, &directory)?;
    command.args(["rebase", verb]);
    run_mutation(command)
}

fn editor_command(root: &Path, directory: &Path) -> Result<Command> {
    let executable = env::current_exe().map_err(|_| "Could not locate GitVee's rebase editor.")?;
    #[cfg(windows)]
    let executable = {
        let path = executable
            .to_str()
            .ok_or("GitVee's executable path is not valid Unicode.")?;
        let path = path.strip_prefix(r"\\?\UNC\").map_or_else(
            || path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
            |path| format!("//{path}"),
        );
        path.replace('\\', "/")
    };
    #[cfg(test)]
    let editor = "\"$GITVEE_REBASE_EXECUTABLE\" --exact git::rebase::execution::tests::editor_subprocess --nocapture";
    #[cfg(not(test))]
    let editor = "\"$GITVEE_REBASE_EXECUTABLE\" --gitvee-rebase-editor";
    let mut command = git(root)?;
    command
        .env(EDITOR_ROOT, directory)
        .env_remove(EDITOR_PLAN)
        .env("GITVEE_REBASE_EXECUTABLE", executable)
        .env("GIT_SEQUENCE_EDITOR", editor)
        .env("GIT_EDITOR", editor)
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "core.abbrev=no",
            "-c",
            "rebase.abbreviateCommands=false",
            "-c",
            "rebase.instructionFormat=%s",
            "-c",
            "rebase.rescheduleFailedExec=false",
            "-c",
            "submodule.recurse=false",
            "-c",
            "rebase.missingCommitsCheck=error",
            "-c",
            "core.commentChar=#",
            "-c",
            "core.commentString=#",
        ]);
    Ok(command)
}

fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(STATE_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > STATE_LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn identity(directory: &Path) -> io::Result<String> {
    ["head-name", "orig-head", "onto"]
        .into_iter()
        .try_fold(String::new(), |mut result, name| {
            let text =
                String::from_utf8(read_file(&directory.join(name))?).map_err(|_| invalid())?;
            result.push_str(text.trim_end_matches(['\r', '\n']));
            result.push('\n');
            Ok(result)
        })
}

fn commands(bytes: &[u8]) -> io::Result<Vec<(&str, &str)>> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    text.lines()
        .filter_map(|line| {
            let line = line.trim_start();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut fields = line.split_ascii_whitespace();
            let command = fields.next()?;
            Some((|| {
                let id =
                    parse_id(fields.next().ok_or_else(invalid)?.as_bytes()).ok_or_else(invalid)?;
                if !matches!(
                    command,
                    "pick" | "reword" | "edit" | "squash" | "fixup" | "drop"
                ) {
                    return Err(invalid());
                }
                Ok((command, id))
            })())
        })
        .collect()
}

fn approved_owner(directory: &Path) -> io::Result<PathBuf> {
    let owner = directory.join(OWNER);
    if !fs::symlink_metadata(&owner)?.is_dir()
        || read_file(&owner.join("identity"))? != identity(directory)?.as_bytes()
    {
        return Err(invalid());
    }
    Ok(owner)
}

pub(crate) fn progress(git_dir: &Path) -> Option<RebaseProgress> {
    let directory = git_dir.join("rebase-merge");
    if !fs::symlink_metadata(&directory).ok()?.is_dir() {
        return None;
    }
    let owner = approved_owner(&directory).ok()?;
    let identity = identity(&directory).ok()?;
    let mut identity = identity.lines();
    let branch = identity.next()?.strip_prefix("refs/heads/")?.to_owned();
    let original_tip = parse_id(identity.next()?.as_bytes())?.to_owned();
    let base = parse_id(identity.next()?.as_bytes())?.to_owned();
    let approved = read_file(&owner.join("approved")).ok()?;
    let approved = commands(&approved).ok()?;
    let done = read_file(&directory.join("done")).ok()?;
    let remaining = read_file(&directory.join("git-rebase-todo")).ok()?;
    let done_steps = commands(&done).ok()?;
    let remaining_steps = commands(&remaining).ok()?;
    if !done_steps
        .iter()
        .chain(&remaining_steps)
        .copied()
        .eq(approved.iter().copied())
    {
        return None;
    }
    let (kind, commit) = done_steps.last()?;
    let mut sequence = done.clone();
    sequence.push(0);
    sequence.extend_from_slice(&remaining);
    Some(RebaseProgress {
        branch,
        original_tip,
        base,
        commit: (*commit).into(),
        step: done_steps.len(),
        total: approved.len(),
        editing: *kind == "edit" && directory.join("amend").is_file(),
        sequence,
    })
}

pub(crate) fn dispatch() -> Option<i32> {
    let mut args = env::args_os().skip(1);
    if args.next()?.as_os_str() != EDITOR_FLAG {
        return None;
    }
    let result = args
        .next()
        .filter(|_| args.next().is_none())
        .ok_or_else(invalid)
        .and_then(|path| edit(Path::new(&path)));
    if let Err(error) = result {
        eprintln!("GitVee could not apply the reviewed rebase plan: {error}");
        Some(1)
    } else {
        Some(0)
    }
}

fn edit(path: &Path) -> io::Result<()> {
    let git_dir = PathBuf::from(env::var_os(EDITOR_ROOT).ok_or_else(invalid)?).canonicalize()?;
    let directory = git_dir.join("rebase-merge").canonicalize()?;
    if directory != git_dir.join("rebase-merge") || !fs::symlink_metadata(path)?.is_file() {
        return Err(invalid());
    }
    let path = path.canonicalize()?;
    if path == directory.join("git-rebase-todo") {
        let preparation =
            PathBuf::from(env::var_os(EDITOR_PLAN).ok_or_else(invalid)?).canonicalize()?;
        if preparation.parent() != Some(git_dir.as_path())
            || read_file(&preparation.join("identity"))? != identity(&directory)?.as_bytes()
            || commands(&read_file(&path)?)?
                != commands(&read_file(&preparation.join("original"))?)?
        {
            return Err(invalid());
        }
        let approved = read_file(&preparation.join("approved"))?;
        let owner = directory.join(OWNER);
        fs::create_dir(&owner)?;
        for name in ["identity", "approved", "paths"] {
            write_new(&owner.join(name), &read_file(&preparation.join(name))?)?;
        }
        for (command, id) in commands(&approved)? {
            if command == "reword" {
                write_new(&owner.join(id), &read_file(&preparation.join(id))?)?;
            }
        }
        fs::write(&path, approved)
    } else if path == git_dir.join("COMMIT_EDITMSG") {
        let owner = approved_owner(&directory)?;
        let done = read_file(&directory.join("done"))?;
        if let Some(("reword", id)) = commands(&done)?.last() {
            fs::write(&path, read_file(&owner.join(id))?)?;
        }
        Ok(())
    } else {
        Err(invalid())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn editor_subprocess() {
        if std::env::var_os(super::EDITOR_ROOT).is_some() {
            let path = std::env::args_os().last().unwrap();
            super::edit(std::path::Path::new(&path)).unwrap();
        }
    }
}
