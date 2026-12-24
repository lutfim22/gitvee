use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use super::*;
use crate::domain::LocalBranch;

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
    assert_eq!(
        read_local_branches(&opened).unwrap(),
        [
            LocalBranch {
                name: "docs/windows".into(),
                is_current: false
            },
            LocalBranch {
                name: "main".into(),
                is_current: true
            },
            LocalBranch {
                name: "topic/éclair".into(),
                is_current: false
            },
        ],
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
    assert!(read_local_branches(&opened).unwrap().is_empty());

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
    let branches = read_local_branches(&opened).unwrap();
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
    let branches = read_local_branches(&opened).unwrap();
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
    assert_eq!(rows[1].commit.short_id.as_deref(), Some(&merge.id[..12]));
}
