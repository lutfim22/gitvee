use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use super::*;
use crate::domain::{Reference, ReferenceKind};

struct Fixture {
    root: PathBuf,
    git: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let root = env::temp_dir().join(format!(
            "gitvee-{}-{}-{}",
            std::process::id(),
            now.as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("hooks")).unwrap();
        Self {
            root,
            git: find_git().expect("Git is required for repository tests"),
        }
    }

    fn git(&self, folder: &Path, args: &[&str]) {
        let output = Command::new(&self.git)
            .current_dir(folder)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.root.join("no-global-config"))
            .args(["-c", "user.name=GitVee Tests"])
            .args(["-c", "user.email=gitvee@example.test"])
            .args(["-c", "commit.gpgsign=false"])
            .arg("-c")
            .arg(format!(
                "core.hooksPath={}",
                self.root.join("hooks").display()
            ))
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn init(&self) -> PathBuf {
        let repo = self.root.join("répo with spaces");
        fs::create_dir(&repo).unwrap();
        self.git(&repo, &["init", "--initial-branch=main"]);
        repo
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn discovers_root_and_branch_from_a_nested_folder_without_changing_the_index_or_files() {
    let fixture = Fixture::new();
    let repo = fixture.init();
    let nested = repo.join("nested folder");
    fs::create_dir(&nested).unwrap();
    let file = nested.join("sample.txt");
    fs::write(&file, "staged content\n").unwrap();
    fixture.git(&repo, &["add", "--all"]);
    fixture.git(&repo, &["commit", "-m", "initial"]);
    fixture.git(&repo, &["branch", "topic/éclair"]);
    fixture.git(&repo, &["branch", "docs/windows"]);
    fixture.git(&repo, &["tag", "docs/windows"]);
    fixture.git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    fs::write(&file, "modified working copy\n").unwrap();
    let index = fs::read(repo.join(".git/index")).unwrap();
    let work_file = fs::read(&file).unwrap();
    let head = fs::read(repo.join(".git/HEAD")).unwrap();

    let opened = open_repository(&nested).unwrap();

    assert_eq!(
        opened.root.canonicalize().unwrap(),
        repo.canonicalize().unwrap()
    );
    assert_eq!(opened.head, Head::Branch("main".into()));
    let refs = read_references(&opened).unwrap();
    let actual = refs
        .entries
        .iter()
        .filter(|entry| entry.kind == ReferenceKind::Branch)
        .map(|branch| (branch.name.as_str(), branch.is_current))
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            ("docs/windows", false),
            ("main", true),
            ("topic/éclair", false)
        ]
    );
    assert!(
        refs.entries
            .iter()
            .any(|entry| entry.kind == ReferenceKind::Tag && entry.name == "docs/windows")
    );
    assert!(
        refs.entries
            .iter()
            .any(|entry| entry.kind == ReferenceKind::Remote && entry.name == "origin/main")
    );
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(file).unwrap(), work_file);
    assert_eq!(fs::read(repo.join(".git/HEAD")).unwrap(), head);
}

#[test]
fn handles_empty_repositories_linked_worktrees_and_detached_head() {
    let fixture = Fixture::new();
    let repo = fixture.init();
    let opened = open_repository(&repo).unwrap();
    assert_eq!(opened.head, Head::Unborn("main".into()));
    assert!(local_branches(&opened).is_empty());

    fixture.git(&repo, &["commit", "--allow-empty", "-m", "initial"]);
    fixture.git(
        &repo,
        &["worktree", "add", "-b", "topic/sub", "../linked tree"],
    );
    let linked = fixture.root.join("linked tree");
    let opened = open_repository(&linked).unwrap();
    assert_eq!(
        opened.root.canonicalize().unwrap(),
        linked.canonicalize().unwrap()
    );
    assert_eq!(opened.head, Head::Branch("topic/sub".into()));
    let branches = local_branches(&opened);
    let active = branches
        .iter()
        .filter(|branch| branch.is_current)
        .map(|branch| branch.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(active, ["topic/sub"]);

    fixture.git(&linked, &["checkout", "--detach", "HEAD"]);
    let id = run(&fixture.git, &repo, &["rev-parse", "HEAD"]).unwrap();
    let expected = String::from_utf8(id.stdout[..12].to_owned()).unwrap();
    let opened = open_repository(&linked).unwrap();
    assert_eq!(opened.head, Head::Detached(expected));
    let branches = local_branches(&opened);
    assert_eq!(branches.len(), 2);
    assert!(branches.iter().all(|branch| !branch.is_current));
}

#[test]
fn rejects_missing_folders_missing_git_and_folders_without_working_trees() {
    let fixture = Fixture::new();
    assert_eq!(
        open_repository(&fixture.root),
        Err(OpenError::NotWorkingTree)
    );
    assert_eq!(
        open_repository(&fixture.root.join("missing folder")),
        Err(OpenError::FolderUnavailable)
    );

    fixture.git(&fixture.root, &["init", "--bare", "bare.git"]);
    assert_eq!(
        open_repository(&fixture.root.join("bare.git")),
        Err(OpenError::NotWorkingTree)
    );
    assert_eq!(
        read_repository(&fixture.root.join(GIT_EXECUTABLE), &fixture.root),
        Err(OpenError::GitMissing)
    );
}

#[test]
fn classifies_git_ownership_rejections() {
    assert_eq!(
        discovery_error(b"fatal: detected dubious ownership in repository at '/fixture'\n"),
        OpenError::UntrustedOwnership
    );
}

#[cfg(unix)]
#[test]
fn preserves_non_utf8_bytes_and_trailing_whitespace_in_the_root() {
    use std::os::unix::ffi::OsStrExt;

    let fixture = Fixture::new();
    let repo = fixture
        .root
        .join(std::ffi::OsStr::from_bytes(b"repo-\xff \r\n"));
    fs::create_dir(&repo).unwrap();
    fixture.git(&repo, &["init", "--initial-branch=main"]);
    assert_eq!(open_repository(&repo).unwrap().root, repo);
}

#[test]
fn reads_real_merge_topology_in_child_before_parent_order() {
    let fixture = Fixture::new();
    let repo = fixture.init();
    assert!(
        read_history(&open_repository(&repo).unwrap())
            .unwrap()
            .commits
            .is_empty()
    );

    fixture.git(&repo, &["commit", "--allow-empty", "-m", "Common root"]);
    fixture.git(&repo, &["switch", "-c", "topic"]);
    fixture.git(&repo, &["commit", "--allow-empty", "-m", "Topic change"]);
    fixture.git(&repo, &["switch", "main"]);
    fixture.git(&repo, &["commit", "--allow-empty", "-m", "Main change"]);
    fixture.git(&repo, &["merge", "--no-ff", "topic", "-m", "Merge topic"]);

    let snapshot = open_repository(&repo).unwrap();
    fixture.git(&repo, &["commit", "--allow-empty", "-m", "Newer commit"]);

    let page = read_history(&snapshot).unwrap();
    assert!(!page.truncated);
    assert_eq!(page.commits.len(), 4);
    let merge = &page.commits[0];
    assert_eq!(merge.subject, "Merge topic");
    assert_eq!(merge.author, "GitVee Tests");
    assert_eq!(merge.parents.len(), 2);
    let parent_subjects: Vec<_> = merge
        .parents
        .iter()
        .map(|id| {
            page.commits[1..]
                .iter()
                .find(|commit| &commit.id == id)
                .unwrap()
                .subject
                .as_str()
        })
        .collect();
    assert_eq!(parent_subjects, ["Main change", "Topic change"]);

    let (_, contents) = crate::application::load_repository(&repo).unwrap();
    let history = contents.history.unwrap();
    assert_eq!(history.graph.len(), 5);
    let rows = history.graph.rows_in(0..2);
    assert_eq!(rows[0].commit.subject, "Newer commit");
    assert_eq!(rows[1].commit.parents.len(), 2);
    assert_eq!(rows[1].commit.oid.as_deref(), Some(merge.id.as_str()));
}

fn local_branches(repository: &Repository) -> Vec<Reference> {
    read_references(repository)
        .unwrap()
        .entries
        .into_iter()
        .filter(|entry| entry.kind == ReferenceKind::Branch)
        .collect()
}

#[test]
fn inspects_root_and_renamed_files_without_changing_checkout() {
    let fixture = Fixture::new();
    let repo = fixture.init();
    let path = ":[view].txt";
    // A path beginning with ':' exercises literal pathspec handling on Unix.
    let path = if cfg!(windows) { "[view].txt" } else { path };
    fs::write(repo.join(path), "first\nsecond\n").unwrap();
    fs::write(repo.join("snapshot.bin"), [0, 1, 2, 3]).unwrap();
    fixture.git(&repo, &["add", "--all"]);
    fixture.git(&repo, &["commit", "-m", "Root change"]);

    let snapshot = open_repository(&repo).unwrap();
    let root_id = snapshot.revision.as_deref().unwrap();
    let detail = read_commit(&repo, root_id).unwrap();
    assert_eq!(detail.message, "Root change");
    assert!(detail.parents.is_empty());
    let files = read_changes(&repo, root_id, None).unwrap();
    let text = files
        .iter()
        .find(|file| file.path == path.as_bytes())
        .unwrap();
    let patch = read_patch(&repo, root_id, None, text).unwrap();
    assert_eq!(patch[0].new, Some(1));
    assert_eq!(patch[0].old, None);
    assert_eq!(patch[0].text, "first");
    let binary = files
        .iter()
        .find(|file| file.path == b"snapshot.bin")
        .unwrap();
    assert!(read_patch(&repo, root_id, None, binary).unwrap().is_empty());

    fs::rename(repo.join(path), repo.join("renamed file.txt")).unwrap();
    fixture.git(&repo, &["add", "--all"]);
    fixture.git(&repo, &["commit", "-m", "Rename file"]);
    let next = open_repository(&repo).unwrap();
    let next_id = next.revision.as_deref().unwrap();
    let files = read_changes(&repo, next_id, Some(root_id)).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].status, 'R');
    assert_eq!(files[0].previous_path.as_deref(), Some(path.as_bytes()));
    let index = fs::read(repo.join(".git/index")).unwrap();
    let head = fs::read(repo.join(".git/HEAD")).unwrap();
    let history = read_file_history(&repo, next_id, &files[0]).unwrap();
    assert_eq!(history.entries.len(), 2);
    assert_eq!(history.entries[1].id, root_id);
    assert_eq!(history.entries[1].subject, "Root change");
    assert!(
        read_patch(&repo, next_id, Some(root_id), &files[0])
            .unwrap()
            .is_empty()
    );
    assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(repo.join(".git/HEAD")).unwrap(), head);
    assert_eq!(
        fs::read_to_string(repo.join("renamed file.txt")).unwrap(),
        "first\nsecond\n"
    );
}

#[test]
fn uses_the_selected_merge_parent_and_expands_the_same_history_prefix() {
    let fixture = Fixture::new();
    let repo = fixture.init();
    fixture.git(&repo, &["commit", "--allow-empty", "-m", "Root"]);
    fixture.git(&repo, &["switch", "-c", "topic"]);
    fs::write(repo.join("topic.txt"), "topic\n").unwrap();
    fixture.git(&repo, &["add", "--all"]);
    fixture.git(&repo, &["commit", "-m", "Topic"]);
    fixture.git(&repo, &["switch", "main"]);
    fs::write(repo.join("main.txt"), "main\n").unwrap();
    fixture.git(&repo, &["add", "--all"]);
    fixture.git(&repo, &["commit", "-m", "Main"]);
    fixture.git(&repo, &["merge", "--no-ff", "topic", "-m", "Merge"]);

    let checkout = open_repository(&repo).unwrap();
    let head = checkout.revision.as_deref().unwrap();
    let detail = read_commit(&repo, head).unwrap();
    assert_eq!(detail.parents.len(), 2);
    for (parent, path) in detail
        .parents
        .iter()
        .zip([b"topic.txt".as_slice(), b"main.txt".as_slice()])
    {
        let files = read_changes(&repo, head, Some(parent)).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(&files[0].path, path);
    }

    let prefix = read_history_at(&repo, Some(head), 2).unwrap();
    let expanded = read_history_at(&repo, Some(head), 4).unwrap();
    assert!(prefix.truncated);
    assert!(!expanded.truncated);
    assert_eq!(
        prefix
            .commits
            .iter()
            .map(|entry| &entry.id)
            .collect::<Vec<_>>(),
        expanded.commits[..2]
            .iter()
            .map(|entry| &entry.id)
            .collect::<Vec<_>>()
    );
}

#[test]
fn enumerates_stash_tips_and_linked_worktrees() {
    let fixture = Fixture::new();
    let repo = fixture.init();
    fs::write(repo.join("tracked"), "first\n").unwrap();
    fixture.git(&repo, &["add", "--all"]);
    fixture.git(&repo, &["commit", "-m", "Root"]);
    fs::write(repo.join("tracked"), "second\n").unwrap();
    fixture.git(&repo, &["stash", "push", "-m", "Example note"]);
    fixture.git(
        &repo,
        &["worktree", "add", "-b", "linked", "../linked tree"],
    );
    let references = read_references(&open_repository(&repo).unwrap()).unwrap();
    assert!(references.unavailable.is_empty());
    assert!(
        references
            .entries
            .iter()
            .any(|entry| entry.kind == ReferenceKind::Stash
                && entry.name.contains("Example note")
                && entry.tip.is_some())
    );
    assert!(
        references
            .entries
            .iter()
            .any(|entry| entry.kind == ReferenceKind::Worktree
                && entry.name == "linked tree"
                && !entry.is_current
                && entry.tip.is_some())
    );
}
