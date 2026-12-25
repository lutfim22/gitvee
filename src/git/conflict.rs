use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::operations::{STALE, WRITER, git, status};
use super::{line, parse_id, parse_path, read_metadata};
use crate::editor::conflict::{Conflict, contains_markers};

const MAX: u64 = 256 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, PartialEq, Eq)]
struct Stage {
    mode: Vec<u8>,
    id: String,
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub document: Conflict,
    path: Vec<u8>,
    stages: [Option<Stage>; 3],
    checkout: crate::domain::operations::Status,
}

pub(crate) fn read(root: &Path, path: &[u8]) -> Result<Snapshot> {
    let checkout = status(root)?;
    if !checkout
        .files
        .iter()
        .any(|file| file.area == crate::domain::operations::Area::Conflict && file.path == path)
    {
        return Err(STALE);
    }
    let stages = stages(root, path)?;
    let valid = stages
        .iter()
        .flatten()
        .all(|stage| matches!(stage.mode.as_slice(), b"100644" | b"100755"));
    let present = stages[1].is_some() && stages[2].is_some();
    let mut sides = [None, None, None];
    let mut unsupported = if !valid || !present {
        Some(
            "This conflict has a missing side or a special file type. Resolve it in an external Git tool.",
        )
    } else {
        None
    };
    if valid {
        for (index, stage) in stages.iter().enumerate() {
            if let Some(stage) = stage {
                match read_metadata(git(root)?.args(["cat-file", "blob", &stage.id]), MAX)
                    .ok()
                    .and_then(|bytes| utf8(bytes).ok())
                {
                    Some(text) => sides[index] = Some(text),
                    None => {
                        unsupported = Some(
                            "This snapshot contains binary, unsupported encoding, or oversized content.",
                        )
                    }
                }
            }
        }
    }
    let original = match worktree_text(root, path) {
        Ok((_, text)) => text,
        Err(error) => {
            unsupported = Some(error);
            String::new()
        }
    };
    let current = checkout.branch.as_deref().unwrap_or("detached HEAD");
    let head = checkout.head.as_deref().map(short).unwrap_or("unborn");
    let mut incoming = None;
    for revision in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "REBASE_HEAD",
    ] {
        if let Ok(bytes) = read_metadata(
            git(root)?.args(["rev-parse", "--verify", "--quiet", revision]),
            1024,
        ) && let Some(id) = parse_id(line(&bytes))
        {
            incoming = Some((revision, short(id).to_owned()));
            break;
        }
    }
    let labels = match incoming {
        Some(("REBASE_HEAD", id)) => [
            format!("Stage 2 · Rebased result · {head}"),
            format!("Stage 3 · Replay commit · {id}"),
        ],
        other => [
            format!("Index stage 2 · {current} · {head}"),
            other.map_or_else(
                || "Index stage 3".into(),
                |(revision, id)| format!("Index stage 3 · {revision} · {id}"),
            ),
        ],
    };
    Ok(Snapshot {
        path: path.to_vec(),
        stages,
        checkout,
        document: Conflict {
            sides,
            labels,
            original,
            unsupported,
        },
    })
}

fn short(id: &str) -> &str {
    &id[..id.len().min(12)]
}

fn stages(root: &Path, path: &[u8]) -> Result<[Option<Stage>; 3]> {
    let output = read_metadata(
        git(root)?
            .args(["--literal-pathspecs", "ls-files", "--unmerged", "-z", "--"])
            .arg(parse_path(path).map_err(|_| STALE)?),
        MAX,
    )
    .map_err(|_| STALE)?;
    let mut stages = [None, None, None];
    for row in output.split(|&b| b == 0).filter(|row| !row.is_empty()) {
        let delimiter = row.iter().position(|&b| b == b'\t').ok_or(STALE)?;
        let (header, file) = (&row[..delimiter], &row[delimiter + 1..]);
        if file != path {
            return Err(STALE);
        }
        let mut fields = header.split(|&b| b == b' ');
        let mode = fields.next().ok_or(STALE)?.to_vec();
        let id = parse_id(fields.next().ok_or(STALE)?)
            .ok_or(STALE)?
            .to_owned();
        let index = match fields.next() {
            Some(b"1") => 0,
            Some(b"2") => 1,
            Some(b"3") => 2,
            _ => return Err(STALE),
        };
        stages[index] = Some(Stage { mode, id });
    }
    if stages.iter().all(Option::is_none) {
        return Err(STALE);
    }
    Ok(stages)
}

fn utf8(bytes: Vec<u8>) -> Result<String> {
    if bytes.contains(&0) {
        return Err("Binary files require an external merge tool.");
    }
    String::from_utf8(bytes).map_err(|_| "Only UTF-8 files can be resolved here.")
}

fn worktree_text(root: &Path, path: &[u8]) -> Result<(PathBuf, String)> {
    let mut target = root.to_path_buf();
    let name = parse_path(path).map_err(|_| STALE)?;
    for component in name.components() {
        let Component::Normal(segment) = component else {
            return Err(STALE);
        };
        target.push(segment);
        let meta = fs::symlink_metadata(&target).map_err(|_| "The working file is unavailable.")?;
        if meta.is_symlink() || (!meta.is_dir() && !meta.is_file()) {
            return Err("Links and special files require an external merge tool.");
        }
    }
    let canonical_root = root.canonicalize().map_err(|_| STALE)?;
    let canonical_target = target
        .canonicalize()
        .map_err(|_| "The working file is unavailable.")?;
    if !canonical_target.starts_with(canonical_root) {
        return Err("The working file resolves outside the repository.");
    }
    if name.as_os_str().is_empty() || !target.is_file() {
        return Err("The working file is unavailable.");
    }
    let mut contents = Vec::new();
    File::open(&target)
        .and_then(|file| file.take(MAX + 1).read_to_end(&mut contents))
        .map_err(|_| "Could not read the working file.")?;
    if contents.len() as u64 > MAX {
        return Err("The working file exceeds the conflict editor limit.");
    }
    Ok((target, utf8(contents)?))
}

// Other files may be resolved while this file's draft is open.
fn same_operation(
    a: &crate::domain::operations::Status,
    b: &crate::domain::operations::Status,
) -> bool {
    a.head == b.head && a.branch == b.branch && a.operation == b.operation && a.rebase == b.rebase
}

fn recheck(root: &Path, snapshot: &Snapshot, expected: &str) -> Result<PathBuf> {
    if snapshot.document.unsupported.is_some()
        || !same_operation(&status(root)?, &snapshot.checkout)
        || stages(root, &snapshot.path)? != snapshot.stages
    {
        return Err(STALE);
    }
    let (path, disk) = worktree_text(root, &snapshot.path)?;
    if disk != expected {
        return Err(
            "The file changed on disk. Keep your draft and reopen the conflict before writing.",
        );
    }
    Ok(path)
}

pub(crate) fn save(root: &Path, snapshot: &Snapshot, expected: &str, result: &str) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let _guard = WRITER.lock().map_err(|_| STALE)?;
    let target = recheck(root, snapshot, expected)?;
    if result.len() as u64 > MAX || result.contains('\0') {
        return Err("The resolution exceeds the text limit.");
    }
    let parent = target.parent().ok_or(STALE)?;
    let pending = parent.join(format!(
        ".gitvee-resolution-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&pending)
        .map_err(|_| "Could not create a temporary resolution file.")?;
    let written = (|| {
        file.set_permissions(fs::metadata(&target)?.permissions())?;
        file.write_all(result.as_bytes())?;
        file.sync_all()
    })();
    drop(file);
    let saved = written
        .map_err(|_| "Could not write the resolution.")
        .and_then(|()| {
            let (_, disk) = worktree_text(root, &snapshot.path)?;
            if disk != expected {
                return Err("The working file changed while saving.");
            }
            fs::rename(&pending, &target).map_err(|_| "Could not replace the working file.")
        });
    if saved.is_err() {
        let _ = fs::remove_file(pending);
    }
    saved
}

pub(crate) fn stage(
    root: &Path,
    snapshot: &Snapshot,
    saved: &str,
    allow_markers: bool,
) -> Result<()> {
    let _guard = WRITER.lock().map_err(|_| STALE)?;
    recheck(root, snapshot, saved)?;
    if !crate::editor::conflict::blocks(saved).is_empty() {
        return Err("Resolve every conflict block before staging.");
    }
    if !allow_markers && contains_markers(saved) {
        return Err("Resolve every block or explicitly allow literal conflict markers.");
    }
    let result = git(root)?
        .env("GIT_ALLOW_PROTOCOL", "")
        .args(["--literal-pathspecs", "add", "--"])
        .arg(parse_path(&snapshot.path).map_err(|_| STALE)?)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|_| "Could not start Git.")?;
    if !result.success() {
        return Err("Git could not stage this resolution.");
    }
    Ok(())
}

pub(crate) fn external_tool(root: &Path, snapshot: &Snapshot) -> Result<()> {
    let _guard = WRITER.lock().map_err(|_| STALE)?;
    if !same_operation(&status(root)?, &snapshot.checkout)
        || stages(root, &snapshot.path)? != snapshot.stages
    {
        return Err(STALE);
    }
    let mut configured = false;
    for key in ["merge.guitool", "merge.tool"] {
        if read_metadata(git(root)?.args(["config", "--get", key]), 1024)
            .is_ok_and(|bytes| !line(&bytes).is_empty())
        {
            configured = true;
            break;
        }
    }
    if !configured {
        return Err("Configure a Git merge tool before opening it here.");
    }
    let result = git(root)?
        .env("GIT_ALLOW_PROTOCOL", "")
        .args([
            "--literal-pathspecs",
            "mergetool",
            "--gui",
            "--no-prompt",
            "--",
        ])
        .arg(parse_path(&snapshot.path).map_err(|_| STALE)?)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|_| "Could not launch the configured merge tool.")?;
    if !result.success() {
        return Err("The configured merge tool exited without a successful result.");
    }
    Ok(())
}
