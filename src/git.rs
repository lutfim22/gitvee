pub(crate) mod conflict;
mod history;
mod inspection;
pub(crate) mod rebase;
mod references;

pub(crate) use history::{
    HistoryPage, MAX_HISTORY_ROWS, PAGE_SIZE, read_checkout_history, read_history_at,
    read_stash_history,
};
pub(crate) use inspection::{
    StashDetails, UntrackedFiles, read_changes, read_commit, read_file_history, read_patch,
    read_stash,
};
pub(crate) use references::read_references;

use std::{
    env,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Repository {
    pub(crate) root: PathBuf,
    pub(crate) head: Head,
    pub(crate) revision: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Head {
    Branch(String),
    Unborn(String),
    Detached(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OpenError {
    GitMissing,
    FolderUnavailable,
    NotWorkingTree,
    UntrustedOwnership,
    ReadFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MetadataError {
    ReadFailed,
    OutputLimit,
    InvalidMetadata,
}

#[cfg(windows)]
const GIT_EXECUTABLE: &str = "git.exe";
#[cfg(not(windows))]
const GIT_EXECUTABLE: &str = "git";

fn find_git() -> Option<PathBuf> {
    // Resolve against absolute PATH entries before starting a child in the selected folder.
    env::split_paths(&env::var_os("PATH")?)
        .filter(|path| path.is_absolute())
        .map(|path| path.join(GIT_EXECUTABLE))
        .find(|path| path.is_file())
}

pub(crate) fn open_repository(folder: &Path) -> Result<Repository, OpenError> {
    let git = find_git().ok_or(OpenError::GitMissing)?;
    read_repository(&git, folder)
}

fn read_repository(git: &Path, folder: &Path) -> Result<Repository, OpenError> {
    if !folder.is_dir() {
        return Err(OpenError::FolderUnavailable);
    }

    let root = run(git, folder, &["rev-parse", "--show-toplevel"])?;
    if !root.status.success() {
        return Err(discovery_error(&root.stderr));
    }
    let root = parse_path(line(&root.stdout))?;
    if !root.is_absolute() {
        return Err(OpenError::ReadFailed);
    }

    // Read the symbolic branch independently so an unborn branch still has a name.
    let branch = run(git, &root, &["symbolic-ref", "--quiet", "HEAD"])?;
    let id = run(git, &root, &["rev-parse", "--verify", "--quiet", "HEAD"])?;
    let revision = if id.status.success() {
        Some(
            parse_id(line(&id.stdout))
                .ok_or(OpenError::ReadFailed)?
                .to_owned(),
        )
    } else {
        None
    };
    let head = match (branch.status.code(), id.status.code()) {
        (Some(0), Some(0 | 1)) => {
            let name = line(&branch.stdout)
                .strip_prefix(b"refs/heads/")
                .filter(|name| !name.is_empty())
                .ok_or(OpenError::ReadFailed)?;
            let name = String::from_utf8_lossy(name).into_owned();
            if id.status.success() {
                Head::Branch(name)
            } else {
                Head::Unborn(name)
            }
        }
        (Some(1), Some(0)) => {
            let id = revision.as_ref().ok_or(OpenError::ReadFailed)?;
            Head::Detached(id[..12].to_owned())
        }
        _ => {
            return Err(discovery_error(if branch.status.code() == Some(128) {
                &branch.stderr
            } else {
                &id.stderr
            }));
        }
    };

    Ok(Repository {
        root,
        head,
        revision,
    })
}

fn run(git: &Path, folder: &Path, args: &[&str]) -> Result<Output, OpenError> {
    command(git, folder)
        .args(args)
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound if !git.is_file() => OpenError::GitMissing,
            _ if !folder.is_dir() => OpenError::FolderUnavailable,
            _ => OpenError::ReadFailed,
        })
}

fn command(git: &Path, folder: &Path) -> Command {
    let mut command = Command::new(git);
    command
        .current_dir(folder)
        .stdin(Stdio::null())
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        // A Git shell may target a different repository through its environment.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env_remove("GIT_NAMESPACE");

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    command
}

fn read_metadata(command: &mut Command, limit: u64) -> Result<Vec<u8>, MetadataError> {
    read_bounded(command, limit, false)
}

fn read_bounded(
    command: &mut Command,
    limit: u64,
    allow_diff_exit: bool,
) -> Result<Vec<u8>, MetadataError> {
    let mut child = command
        .env("GIT_ALLOW_PROTOCOL", "")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MetadataError::ReadFailed)?;

    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("metadata stdout is piped")
        .take(limit + 1)
        .read_to_end(&mut output);
    let too_large = output.len() as u64 > limit;
    if too_large || read.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| MetadataError::ReadFailed)?;
    if too_large {
        return Err(MetadataError::OutputLimit);
    }
    if read.is_err() || !(status.success() || allow_diff_exit && status.code() == Some(1)) {
        return Err(MetadataError::ReadFailed);
    }

    Ok(output)
}

fn parse_id(bytes: &[u8]) -> Option<&str> {
    if matches!(bytes.len(), 40 | 64) && bytes.iter().all(u8::is_ascii_hexdigit) {
        std::str::from_utf8(bytes).ok()
    } else {
        None
    }
}

fn discovery_error(stderr: &[u8]) -> OpenError {
    let diagnostic = String::from_utf8_lossy(stderr);
    if diagnostic.contains("detected dubious ownership") {
        OpenError::UntrustedOwnership
    } else if diagnostic.contains("not a git repository")
        || diagnostic.contains("this operation must be run in a work tree")
    {
        OpenError::NotWorkingTree
    } else {
        OpenError::ReadFailed
    }
}

fn line(bytes: &[u8]) -> &[u8] {
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    // Git for Windows can write CRLF. Unix paths can legitimately end in CR.
    #[cfg(windows)]
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    bytes
}

#[cfg(unix)]
fn parse_path(bytes: &[u8]) -> Result<PathBuf, OpenError> {
    use std::os::unix::ffi::OsStrExt;
    Ok(std::ffi::OsStr::from_bytes(bytes).into())
}

#[cfg(not(unix))]
fn parse_path(bytes: &[u8]) -> Result<PathBuf, OpenError> {
    // Git for Windows emits UTF-8 paths. PathBuf converts them to native Windows strings.
    std::str::from_utf8(bytes)
        .map(PathBuf::from)
        .map_err(|_| OpenError::ReadFailed)
}

#[cfg(test)]
use history::read_history;

pub(crate) mod operations;
#[cfg(test)]
mod tests;
