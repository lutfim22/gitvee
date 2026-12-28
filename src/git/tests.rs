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

    let (_, contents) = crate::application::load_repository(&repo, PAGE_SIZE).unwrap();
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

mod operations {
    use super::*;
    use crate::domain::operations::{Action, Area, InProgress, Request, Status};
    use crate::git::operations::{execute, patch, status};

    fn run_action(root: &Path, action: Action, argument: &str) -> Result<(), &'static str> {
        execute(
            root,
            &status(root)?,
            &Request {
                action,
                argument: argument.into(),
                file: None,
            },
        )
    }

    fn configure(fixture: &Fixture, root: &Path) {
        fixture.git(root, &["config", "core.autocrlf", "false"]);
        fixture.git(root, &["config", "user.name", "GitVee Tests"]);
        fixture.git(root, &["config", "user.email", "gitvee@example.test"]);
        fixture.git(root, &["config", "commit.gpgSign", "false"]);
    }

    fn stage(root: &Path, snapshot: &Status, area: Area) -> Result<(), &'static str> {
        let file = snapshot
            .files
            .iter()
            .find(|file| file.area == area)
            .unwrap()
            .clone();
        execute(
            root,
            snapshot,
            &Request {
                action: if area == Area::Staged {
                    Action::Unstage
                } else {
                    Action::Stage
                },
                argument: String::new(),
                file: Some(file),
            },
        )
    }

    #[test]
    fn stages_and_unstages_selected_lines_without_touching_worktree_or_other_hunks() {
        use crate::editor::patch::Selection;
        use crate::git::operations::{apply_patch, edit_patch};
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        let path = root.join("partial [sample].txt");
        let original = (1..=24)
            .map(|i| format!("original {i}\n"))
            .collect::<String>();
        fs::write(&path, &original).unwrap();
        fixture.git(&root, &["add", "--", "partial [sample].txt"]);
        run_action(&root, Action::Commit, "Base").unwrap();
        let modified = original
            .replace("original 2\n", "updated 2\n")
            .replace("original 22\n", "updated 22\n");
        fs::write(&path, &modified).unwrap();
        let before = status(&root).unwrap();
        let unstaged = &before.files[0];
        let (lines, patch) = edit_patch(&root, unstaged).unwrap();
        let patch = patch.unwrap();
        let row = lines
            .iter()
            .position(|line| line.text == "updated 2")
            .unwrap();
        apply_patch(&root, &before, unstaged, &patch, Selection::Line(row)).unwrap();
        let state = status(&root).unwrap();
        assert_eq!(state.files.len(), 2);
        let staged = state
            .files
            .iter()
            .find(|file| file.area == Area::Staged)
            .unwrap();
        let (lines, staged_patch) = edit_patch(&root, staged).unwrap();
        assert!(lines.iter().any(|line| line.text == "updated 2"));
        assert!(!lines.iter().any(|line| line.text == "updated 22"));
        assert_eq!(fs::read_to_string(&path).unwrap(), modified);
        apply_patch(
            &root,
            &state,
            staged,
            &staged_patch.unwrap(),
            Selection::Hunk(0),
        )
        .unwrap();
        assert_eq!(status(&root).unwrap(), before);
        fs::write(&path, modified.replace("updated 2", "changed outside")).unwrap();
        assert!(apply_patch(&root, &before, unstaged, &patch, Selection::Line(row)).is_err());
    }

    #[test]
    fn saves_conflict_result_separately_from_staging_and_rejects_external_edits() {
        use crate::editor::conflict::{Choice, blocks, choose};
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        for (index, text) in ["base\n", "topic\n", "main\n"].into_iter().enumerate() {
            if index == 1 {
                run_action(&root, Action::CreateBranch, "topic").unwrap();
            }
            if index == 2 {
                run_action(&root, Action::Switch, "main").unwrap();
            }
            fs::write(root.join("file"), text).unwrap();
            fs::write(root.join("other"), text).unwrap();
            fixture.git(&root, &["add", "file", "other"]);
            run_action(&root, Action::Commit, text).unwrap();
        }
        assert!(run_action(&root, Action::Merge, "topic").is_err());
        let snapshot = crate::git::conflict::read(&root, b"file").unwrap();
        let second = crate::git::conflict::read(&root, b"other").unwrap();
        let doc = &snapshot.document;
        assert_eq!(
            doc.sides,
            [
                Some("base\n".into()),
                Some("main\n".into()),
                Some("topic\n".into())
            ]
        );
        let result = choose(&doc.original, &blocks(&doc.original)[0], Choice::Right);
        assert!(crate::git::conflict::stage(&root, &snapshot, &doc.original, false).is_err());
        // A saved draft stays valid while a sibling conflict is resolved.
        crate::git::conflict::save(&root, &second, &second.document.original, "topic\n").unwrap();
        crate::git::conflict::stage(&root, &second, "topic\n", false).unwrap();
        crate::git::conflict::save(&root, &snapshot, &doc.original, &result).unwrap();
        assert_eq!(status(&root).unwrap().files[0].area, Area::Conflict);
        fs::write(root.join("file"), "external edit\n").unwrap();
        assert!(crate::git::conflict::save(&root, &snapshot, &result, "another draft").is_err());
        assert!(crate::git::conflict::stage(&root, &snapshot, &result, false).is_err());
        assert_eq!(
            fs::read_to_string(root.join("file")).unwrap(),
            "external edit\n"
        );
        fs::write(root.join("file"), &result).unwrap();
        crate::git::conflict::stage(&root, &snapshot, &result, false).unwrap();
        assert_eq!(status(&root).unwrap().files[0].area, Area::Staged);
        run_action(&root, Action::Continue, "").unwrap();
        assert_eq!(fs::read_to_string(root.join("file")).unwrap(), "topic\n");
    }

    #[test]
    fn checkout_history_keeps_multiple_stashes_and_their_saved_files_across_branches() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        fs::write(root.join("tracked.txt"), "original\n").unwrap();
        fixture.git(&root, &["add", "tracked.txt"]);
        run_action(&root, Action::Commit, "Base").unwrap();
        let main = status(&root).unwrap().head.unwrap();
        fs::write(root.join("tracked.txt"), "modified\n").unwrap();
        fs::write(root.join("note.txt"), "saved note\n").unwrap();
        run_action(&root, Action::Stash, "").unwrap();
        let first = status(&root).unwrap().stash.unwrap();
        run_action(&root, Action::CreateBranch, "topic").unwrap();
        fixture.git(&root, &["commit", "--allow-empty", "-m", "Topic base"]);
        let topic = status(&root).unwrap().head.unwrap();
        fs::write(root.join("other.txt"), "second stash\n").unwrap();
        run_action(&root, Action::Stash, "").unwrap();
        let second = status(&root).unwrap().stash.unwrap();
        run_action(&root, Action::Switch, "main").unwrap();

        let refs = read_references(&open_repository(&root).unwrap()).unwrap();
        let load = |limit| {
            let page = read_checkout_history(&root, Some(&main), limit).unwrap();
            crate::application::layout_page(page, Some(&main), Some(&refs)).unwrap()
        };
        let prefix = load(1);
        assert!(prefix.truncated);
        assert_eq!(prefix.graph.checkout_row(), None);
        let history = load(PAGE_SIZE);
        let rows = history.graph.rows_in(0..history.graph.len());
        assert_eq!(
            rows.iter()
                .map(|row| row.commit.oid.as_ref().unwrap())
                .collect::<Vec<_>>(),
            [&second, &topic, &first, &main]
        );
        assert_eq!(rows[0].commit.parents, [rows[1].commit.id]);
        assert_eq!(rows[2].commit.parents, [rows[3].commit.id]);
        assert_eq!(history.graph.checkout_row(), Some(3));
        assert_eq!(history.graph.commit_count(), 2);
        assert_eq!(rows[3].accent, 0);
        assert_ne!(rows[1].accent, rows[3].accent);
        let stash = read_stash(&root, &first).unwrap();
        assert_eq!(stash.detail.parents, [main]);
        assert_eq!(
            stash
                .changes
                .iter()
                .map(|file| file.path.as_slice())
                .collect::<Vec<_>>(),
            [b"tracked.txt".as_slice(), b"note.txt"]
        );
        let saved = stash.untracked.unwrap();
        assert_eq!(saved.paths, [b"note.txt".to_vec()]);
        let lines = read_patch(&root, &saved.revision, None, &stash.changes[1]).unwrap();
        assert_eq!(lines[0].text, "saved note");
        assert!(status(&root).unwrap().files.is_empty());
    }

    #[test]
    fn graph_reaches_remote_only_tips_detached_head_and_stashes_from_deleted_branches() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        let record = |message: &str| {
            fixture.git(&root, &["commit", "--allow-empty", "-m", message]);
            status(&root).unwrap().head.unwrap()
        };
        let base = record("Initial base");
        fixture.git(&root, &["switch", "-c", "topic/local"]);
        let local = record("Unmerged local branch");
        fixture.git(&root, &["switch", "-c", "remote-source", &base]);
        let remote = record("Remote-only branch");
        fixture.git(
            &root,
            &["update-ref", "refs/remotes/origin/review", &remote],
        );
        fixture.git(&root, &["switch", "-c", "deleted-branch", &base]);
        let deleted_base = record("Former branch base");
        fs::write(root.join("draft.txt"), "Saved draft\n").unwrap();
        run_action(&root, Action::Stash, "").unwrap();
        let stash = status(&root).unwrap().stash.unwrap();
        fixture.git(&root, &["switch", "--detach", &base]);
        let detached = record("Detached work");
        fixture.git(&root, &["branch", "-D", "deleted-branch", "remote-source"]);

        let page = read_checkout_history(&root, Some(&detached), PAGE_SIZE).unwrap();
        assert!(!page.truncated);
        let refs = read_references(&open_repository(&root).unwrap()).unwrap();
        let graph = crate::application::layout_page(page, Some(&detached), Some(&refs))
            .unwrap()
            .graph;
        let rows = graph.rows_in(0..graph.len());
        let find = |oid: &str| {
            rows.iter()
                .position(|row| row.commit.oid.as_deref() == Some(oid))
                .unwrap()
        };
        assert_eq!(graph.commit_count(), 5);
        assert_ne!(rows[find(&local)].accent, rows[find(&remote)].accent);
        assert_eq!(graph.checkout_row(), Some(find(&detached)));
        assert_eq!(find(&stash) + 1, find(&deleted_base));
        assert_eq!(
            rows[find(&stash)].commit.parents,
            [rows[find(&deleted_base)].commit.id]
        );
        assert_eq!(
            status(&root).unwrap().head.as_deref(),
            Some(detached.as_str())
        );
        let focused = read_stash_history(&root, &stash, PAGE_SIZE).unwrap();
        let focused = crate::application::layout_page(focused, None, Some(&refs))
            .unwrap()
            .graph;
        assert_eq!(focused.len(), 3);
        assert_eq!(
            focused.rows_in(0..1)[0].commit.oid.as_deref(),
            Some(stash.as_str())
        );
    }

    #[test]
    fn status_requires_the_selected_worktree_root() {
        let fixture = Fixture::new();
        let root = fixture.init();
        let nested = root.join("folder");
        fs::create_dir(&nested).unwrap();
        assert_eq!(status(&nested.join("..")).unwrap(), status(&root).unwrap());
        assert!(status(&nested).is_err());
    }

    #[test]
    fn stages_literal_files_and_preserves_content_across_unstage_amend_and_stash() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        let name = "-[draft].txt";
        fs::write(root.join(name), "first\n").unwrap();
        let untracked = status(&root).unwrap();
        assert_eq!(patch(&root, &untracked.files[0]).unwrap()[0].text, "first");
        stage(&root, &status(&root).unwrap(), Area::Untracked).unwrap();
        let staged = status(&root).unwrap();
        assert!(
            patch(&root, &staged.files[0])
                .unwrap()
                .iter()
                .any(|line| line.text == "first")
        );
        stage(&root, &staged, Area::Staged).unwrap();
        assert!(stage(&root, &staged, Area::Staged).is_err());
        assert_eq!(fs::read(root.join(name)).unwrap(), b"first\n");
        stage(&root, &status(&root).unwrap(), Area::Untracked).unwrap();
        run_action(&root, Action::Commit, "Root").unwrap();
        let original = status(&root).unwrap().head;
        run_action(&root, Action::Amend, "Amended").unwrap();
        assert_ne!(status(&root).unwrap().head, original);
        run_action(&root, Action::CreateBranch, "topic").unwrap();
        run_action(&root, Action::Tag, "v1").unwrap();
        fs::write(root.join(name), "second\n").unwrap();
        assert!(
            patch(&root, &status(&root).unwrap().files[0])
                .unwrap()
                .iter()
                .any(|line| line.text == "second")
        );
        stage(&root, &status(&root).unwrap(), Area::Unstaged).unwrap();
        fs::write(root.join(name), "third\n").unwrap();
        assert_eq!(status(&root).unwrap().files.len(), 2);
        assert_eq!(crate::git::operations::working_tree_count(&root), Ok(1));
        stage(&root, &status(&root).unwrap(), Area::Staged).unwrap();
        run_action(&root, Action::Stash, "").unwrap();
        run_action(&root, Action::Switch, "main").unwrap();
        run_action(&root, Action::ApplyStash, "").unwrap();
        assert!(status(&root).unwrap().stash.is_some());
        assert_eq!(fs::read(root.join(name)).unwrap(), b"third\n");
    }

    #[test]
    fn staging_a_replaced_file_cannot_add_a_directory_tree() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        let path = root.join("entry");
        fs::write(&path, "tracked").unwrap();
        fixture.git(&root, &["add", "entry"]);
        run_action(&root, Action::Commit, "Initial").unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("nested"), "private note").unwrap();
        let before = status(&root).unwrap();
        assert!(stage(&root, &before, Area::Unstaged).is_err());
        assert_eq!(status(&root).unwrap(), before);
    }

    #[test]
    fn checkout_merge_and_cherry_pick_preserve_an_ignored_file_at_a_tracked_destination() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        fs::write(root.join(".gitignore"), "local.txt\n").unwrap();
        fixture.git(&root, &["add", ".gitignore"]);
        run_action(&root, Action::Commit, "Ignore personal notes").unwrap();
        run_action(&root, Action::CreateBranch, "topic").unwrap();
        fs::write(root.join("local.txt"), "published").unwrap();
        fixture.git(&root, &["add", "--force", "local.txt"]);
        run_action(&root, Action::Commit, "Track sample").unwrap();
        let topic = status(&root).unwrap().head.unwrap();
        run_action(&root, Action::Switch, "main").unwrap();
        fs::write(root.join("local.txt"), "personal").unwrap();
        assert!(run_action(&root, Action::CherryPick, &topic).is_err());
        assert!(run_action(&root, Action::Switch, "topic").is_err());
        assert!(run_action(&root, Action::Merge, "topic").is_err());
        assert_eq!(status(&root).unwrap().branch.as_deref(), Some("main"));
        assert_eq!(fs::read(root.join("local.txt")).unwrap(), b"personal");
    }

    #[test]
    fn merge_conflict_can_abort_or_continue_after_external_resolution() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        for (i, content) in ["base", "topic", "main"].iter().enumerate() {
            if i == 1 {
                run_action(&root, Action::CreateBranch, "topic").unwrap();
            }
            if i == 2 {
                run_action(&root, Action::Switch, "main").unwrap();
            }
            fs::write(root.join("file"), content).unwrap();
            fixture.git(&root, &["add", "file"]);
            run_action(&root, Action::Commit, content).unwrap();
        }
        let before = status(&root).unwrap();
        assert!(run_action(&root, Action::Merge, "topic").is_err());
        let conflict = status(&root).unwrap();
        assert_eq!(conflict.operation, Some(InProgress::Merge));
        assert_eq!(conflict.files[0].area, Area::Conflict);
        assert!(run_action(&root, Action::Continue, "").is_err());
        run_action(&root, Action::Abort, "").unwrap();
        assert_eq!(before, status(&root).unwrap());
        assert!(run_action(&root, Action::Merge, "topic").is_err());
        fs::write(root.join("file"), "resolved").unwrap();
        fixture.git(&root, &["add", "file"]);
        run_action(&root, Action::Continue, "").unwrap();
        assert_eq!(status(&root).unwrap().operation, None);
        assert_eq!(fs::read(root.join("file")).unwrap(), b"resolved");
    }

    #[test]
    fn publishes_only_the_named_branch_and_pulls_fast_forward_from_a_disposable_remote() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        fixture.git(&root, &["commit", "--allow-empty", "-m", "Initial"]);
        fixture.git(&fixture.root, &["init", "--bare", "origin.git"]);
        fixture.git(&root, &["remote", "add", "origin", "../origin.git"]);
        run_action(&root, Action::Fetch, "origin").unwrap();
        run_action(&root, Action::Push, "origin").unwrap();
        let peer = fixture.root.join("peer");
        fixture.git(
            &fixture.root,
            &["clone", "--branch", "main", "origin.git", "peer"],
        );
        fixture.git(&peer, &["commit", "--allow-empty", "-m", "Peer"]);
        fixture.git(&peer, &["push", "origin", "main"]);
        assert!(run_action(&root, Action::Push, "origin").is_err());
        run_action(&root, Action::Pull, "origin").unwrap();
        assert_eq!(status(&root).unwrap().head, status(&peer).unwrap().head);
        fixture.git(
            &root,
            &["switch", "-c", "local-name", "--track", "origin/main"],
        );
        fixture.git(&root, &["commit", "--allow-empty", "-m", "Tracking update"]);
        assert_eq!(status(&root).unwrap().remote_branch("origin"), Some("main"));
        run_action(&root, Action::Push, "origin").unwrap();
        fixture.git(&peer, &["pull", "--ff-only"]);
        assert_eq!(status(&root).unwrap().head, status(&peer).unwrap().head);
        assert!(run_action(&root, Action::Fetch, "../other").is_err());
    }

    #[test]
    fn cherry_picks_and_reverts_a_single_commit() {
        let fixture = Fixture::new();
        let root = fixture.init();
        configure(&fixture, &root);
        fixture.git(&root, &["commit", "--allow-empty", "-m", "Root"]);
        run_action(&root, Action::CreateBranch, "topic").unwrap();
        fs::write(root.join("file"), "feature").unwrap();
        fixture.git(&root, &["add", "file"]);
        run_action(&root, Action::Commit, "Topic").unwrap();
        let topic = status(&root).unwrap().head.unwrap();
        run_action(&root, Action::Switch, "main").unwrap();
        run_action(&root, Action::CherryPick, &topic).unwrap();
        let picked = status(&root).unwrap().head.unwrap();
        run_action(&root, Action::Revert, &picked).unwrap();
        assert!(!root.join("file").exists());
        assert!(run_action(&root, Action::Revert, "--all").is_err());
    }
}

#[test]
fn plans_a_linear_range_without_changing_refs_index_or_worktree() {
    use crate::domain::rebase::Action;

    let fixture = Fixture::new();
    let repo = fixture.init();
    let git_dir = repo.join(".git");
    let path = repo.join("layout.txt");
    let commit = |text: &str, subject: &str| {
        fs::write(&path, text).unwrap();
        fixture.git(&repo, &["add", "layout.txt"]);
        fixture.git(&repo, &["commit", "-m", subject, "-m", "Original body."]);
        open_repository(&repo).unwrap().revision.unwrap()
    };

    let base = commit("base\n", "base");
    fixture.git(&repo, &["switch", "-c", "topic/éclair"]);
    let first = commit("first\n", "first");
    let second = commit("second\n", "second");
    let before = super::operations::status(&repo).unwrap();
    let index = fs::read(git_dir.join("index")).unwrap();
    let branch = fs::read(git_dir.join("refs/heads/topic/éclair")).unwrap();
    let main = fs::read(git_dir.join("refs/heads/main")).unwrap();
    let head = fs::read(git_dir.join("HEAD")).unwrap();

    let mut plan = rebase::read_plan(&repo, &base).unwrap();
    assert_eq!(plan.branch, before.branch.as_deref().unwrap());
    assert_eq!(plan.tip, second);
    assert_eq!(plan.base, base);
    assert_eq!(
        plan.steps()
            .iter()
            .map(|step| step.commit.id.as_str())
            .collect::<Vec<_>>(),
        [&first, &second]
    );
    assert_eq!(plan.steps()[0].message(), "first\n\nOriginal body.\n");
    assert_eq!(plan.move_step(1, -1), Some(0));
    plan.set_action(0, Action::Reword);
    plan.set_message(0, "Updated commit\n\nNew body.".into());
    assert!(plan.validate().is_ok());
    plan.reset();
    drop(plan);

    assert_eq!(super::operations::status(&repo).unwrap(), before);
    assert_eq!(fs::read(git_dir.join("index")).unwrap(), index);
    assert_eq!(
        fs::read(git_dir.join("refs/heads/topic/éclair")).unwrap(),
        branch
    );
    assert_eq!(fs::read(git_dir.join("refs/heads/main")).unwrap(), main);
    assert_eq!(fs::read(git_dir.join("HEAD")).unwrap(), head);
    assert_eq!(fs::read_to_string(&path).unwrap(), "second\n");
}

#[test]
fn refuses_dirty_detached_busy_unrelated_and_merge_ranges() {
    let fixture = Fixture::new();
    let repo = fixture.init();
    let head = || open_repository(&repo).unwrap().revision.unwrap();
    fixture.git(&repo, &["commit", "--allow-empty", "-m", "root"]);
    let root = head();
    fixture.git(&repo, &["switch", "-c", "topic"]);
    fixture.git(&repo, &["commit", "--allow-empty", "-m", "topic change"]);
    let topic = head();
    fixture.git(&repo, &["switch", "main"]);
    fixture.git(&repo, &["commit", "--allow-empty", "-m", "main change"]);
    let main = head();
    assert!(
        rebase::read_plan(&repo, &topic)
            .unwrap_err()
            .contains("ancestor")
    );
    fs::write(repo.join("notes.txt"), "untracked").unwrap();
    assert!(
        rebase::read_plan(&repo, &root)
            .unwrap_err()
            .contains("stash")
    );
    fs::remove_file(repo.join("notes.txt")).unwrap();
    fixture.git(&repo, &["switch", "--detach", &main]);
    assert!(
        rebase::read_plan(&repo, &root)
            .unwrap_err()
            .contains("local branch")
    );
    fixture.git(&repo, &["switch", "main"]);
    fixture.git(&repo, &["bisect", "start"]);
    assert!(
        rebase::read_plan(&repo, &root)
            .unwrap_err()
            .contains("current Git operation")
    );
    fixture.git(&repo, &["bisect", "reset"]);
    fixture.git(&repo, &["merge", "--no-ff", "-m", "merge topic", "topic"]);
    assert!(
        rebase::read_plan(&repo, &root)
            .unwrap_err()
            .contains("merge commit")
    );
    assert_eq!(
        rebase::read_plan(&repo, &head()).unwrap_err(),
        "Choose an ancestor before the branch tip."
    );
}

mod rebase_execution {
    use super::*;
    use crate::domain::{
        operations::{Action, InProgress, Request},
        rebase::{Action as Replay, Plan},
    };
    use crate::git::operations::{execute, git, status};

    fn commit(
        fixture: &Fixture,
        repo: &Path,
        path: &str,
        contents: Option<&str>,
        subject: &str,
    ) -> String {
        if let Some(contents) = contents {
            fs::write(repo.join(path), contents).unwrap();
        } else {
            fs::remove_file(repo.join(path)).unwrap();
        }
        fixture.git(repo, &["add", "--", path]);
        fixture.git(repo, &["commit", "-m", subject]);
        open_repository(repo).unwrap().revision.unwrap()
    }

    fn configure(fixture: &Fixture, repo: &Path) {
        for (key, value) in [
            ("user.name", "GitVee Tests"),
            ("user.email", "gitvee@example.test"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
            ("rerere.enabled", "false"),
        ] {
            fixture.git(repo, &["config", key, value]);
        }
    }

    fn request(action: Action) -> Request {
        Request {
            action,
            argument: String::new(),
            file: None,
        }
    }

    fn run(repo: &Path, action: Action) {
        execute(repo, &status(repo).unwrap(), &request(action)).unwrap();
    }

    #[test]
    fn executes_reword_edit_squash_fixup_drop_and_reordering() {
        let fixture = Fixture::new();
        let repo = fixture.init();
        configure(&fixture, &repo);
        let base = commit(&fixture, &repo, "base", Some("base\n"), "base");
        fixture.git(&repo, &["switch", "-c", "topic"]);
        for path in ["pick", "edit", "combine", "fix", "omit", "move"] {
            commit(&fixture, &repo, path, Some(path), path);
        }
        let original_tip = status(&repo).unwrap().head.unwrap();
        let mut plan = rebase::read_plan(&repo, &base).unwrap();
        plan.move_step(5, -5);
        plan.set_action(0, Replay::Reword);
        plan.set_message(0, "Moved to the front\n\nReworded body.".into());
        plan.set_action(2, Replay::Edit);
        plan.set_action(3, Replay::Squash);
        plan.set_action(4, Replay::Fixup);
        plan.set_action(5, Replay::Drop);
        rebase::start(&repo, &plan).unwrap();

        let paused = status(&repo).unwrap();
        assert_eq!(paused.operation, Some(InProgress::Rebase));
        let progress = paused.rebase.as_ref().unwrap();
        assert!(progress.editing);
        assert_eq!(progress.step, 3);
        assert_eq!(progress.original_tip, original_tip);
        assert_eq!(progress.branch, "topic");
        assert!(!Action::Skip.available(&paused));
        fs::write(repo.join("edit"), "amended contents\n").unwrap();
        let state = status(&repo).unwrap();
        let file = state
            .files
            .iter()
            .find(|file| file.path == b"edit")
            .unwrap()
            .clone();
        execute(
            &repo,
            &state,
            &Request {
                file: Some(file),
                ..request(Action::Stage)
            },
        )
        .unwrap();
        assert!(!Action::Continue.available(&status(&repo).unwrap()));
        execute(
            &repo,
            &status(&repo).unwrap(),
            &Request {
                argument: "Amended during Edit".into(),
                ..request(Action::Amend)
            },
        )
        .unwrap();
        run(&repo, Action::Continue);

        let finished = status(&repo).unwrap();
        assert!(finished.files.is_empty() && finished.operation.is_none());
        assert_eq!(finished.branch.as_deref(), Some("topic"));
        assert_ne!(finished.head.as_deref(), Some(original_tip.as_str()));
        let result = rebase::read_plan(&repo, &base).unwrap();
        assert_eq!(result.steps().len(), 3);
        assert_eq!(
            result.steps()[0].message(),
            "Moved to the front\n\nReworded body.\n"
        );
        assert_eq!(result.steps()[1].subject(), "pick");
        let squashed = result.steps()[2].message();
        assert!(squashed.starts_with("Amended during Edit") && squashed.contains("combine"));
        assert!(!squashed.lines().any(|line| line == "fix"));
        assert!(!repo.join("omit").exists());
        assert_eq!(
            fs::read_to_string(repo.join("edit")).unwrap(),
            "amended contents\n"
        );
        assert!(repo.join("fix").is_file() && repo.join("combine").is_file());
    }

    fn conflict_plan(fixture: &Fixture, repo: &Path, drop_first: bool) -> (String, String, Plan) {
        configure(fixture, repo);
        let base = commit(fixture, repo, "layout", Some("base\n"), "base");
        fixture.git(repo, &["switch", "-c", "topic"]);
        commit(fixture, repo, "layout", Some("first\n"), "first change");
        let tip = commit(fixture, repo, "layout", Some("second\n"), "second change");
        let mut plan = rebase::read_plan(repo, &base).unwrap();
        plan.move_step(1, -1);
        if drop_first {
            plan.set_action(1, Replay::Drop);
        }
        (base, tip, plan)
    }

    #[test]
    fn resolves_rebase_conflicts_with_verified_source_labels_and_separate_staging() {
        let fixture = Fixture::new();
        let repo = fixture.init();
        let (base, tip, mut plan) = conflict_plan(&fixture, &repo, true);
        plan.set_action(0, Replay::Reword);
        plan.set_message(0, "Resolved replay\n\nReviewed message.".into());
        assert!(rebase::start(&repo, &plan).is_err());
        let state = status(&repo).unwrap();
        assert_eq!(state.operation, Some(InProgress::Rebase));
        assert_eq!(state.rebase.as_ref().unwrap().commit, tip);
        assert_eq!(state.head.as_deref(), Some(base.as_str()));
        assert!(!Action::Continue.available(&state));
        let conflict = crate::git::conflict::read(&repo, b"layout").unwrap();
        assert_eq!(conflict.document.sides[1].as_deref(), Some("base\n"));
        assert_eq!(conflict.document.sides[2].as_deref(), Some("second\n"));
        assert_eq!(
            conflict.document.labels[0],
            format!("Stage 2 · Rebased result · {}", &base[..12])
        );
        assert_eq!(
            conflict.document.labels[1],
            format!("Stage 3 · Replay commit · {}", &tip[..12])
        );
        crate::git::conflict::save(&repo, &conflict, &conflict.document.original, "resolved\n")
            .unwrap();
        assert!(!Action::Continue.available(&status(&repo).unwrap()));
        crate::git::conflict::stage(&repo, &conflict, "resolved\n", false).unwrap();
        assert!(execute(&repo, &state, &request(Action::Continue)).is_err());
        run(&repo, Action::Continue);
        let result = rebase::read_plan(&repo, &base).unwrap();
        assert_eq!(result.steps().len(), 1);
        assert_eq!(
            result.steps()[0].message(),
            "Resolved replay\n\nReviewed message.\n"
        );
        assert_eq!(
            fs::read_to_string(repo.join("layout")).unwrap(),
            "resolved\n"
        );
    }

    #[test]
    fn abort_restores_the_checkout_and_skip_discards_only_the_stopped_commit() {
        let fixture = Fixture::new();
        let repo = fixture.init();
        let (base, tip, plan) = conflict_plan(&fixture, &repo, false);
        assert!(rebase::start(&repo, &plan).is_err());
        assert_eq!(status(&repo).unwrap().operation, Some(InProgress::Rebase));
        run(&repo, Action::Abort);
        let restored = status(&repo).unwrap();
        assert_eq!(restored.branch.as_deref(), Some("topic"));
        assert_eq!(restored.head.as_deref(), Some(tip.as_str()));
        assert!(restored.files.is_empty() && restored.operation.is_none());
        assert_eq!(fs::read_to_string(repo.join("layout")).unwrap(), "second\n");
        assert!(rebase::start(&repo, &plan).is_err());
        run(&repo, Action::Skip);
        let remaining = rebase::read_plan(&repo, &base).unwrap();
        assert_eq!(remaining.steps().len(), 1);
        assert_eq!(remaining.steps()[0].subject(), "first change");
        assert_eq!(fs::read_to_string(repo.join("layout")).unwrap(), "first\n");
    }

    #[test]
    fn rejects_stale_or_overlapping_plans_and_leaves_external_rebase_external() {
        let fixture = Fixture::new();
        let repo = fixture.init();
        let (base, tip, plan) = conflict_plan(&fixture, &repo, false);
        fixture.git(&repo, &["switch", "main"]);
        let main = commit(&fixture, &repo, "layout", Some("upstream\n"), "diverge");
        assert!(rebase::start(&repo, &plan).is_err());
        assert_eq!(status(&repo).unwrap().head.as_deref(), Some(main.as_str()));
        fixture.git(&repo, &["switch", "topic"]);
        let external = git(&repo)
            .unwrap()
            .env("GIT_SEQUENCE_EDITOR", ":")
            .args(["rebase", "--interactive", &main])
            .output()
            .unwrap();
        assert!(!external.status.success());
        let state = status(&repo).unwrap();
        assert_eq!(state.operation, Some(InProgress::External));
        assert!(!Action::Abort.available(&state));
        let conflict = crate::git::conflict::read(&repo, b"layout").unwrap();
        assert_eq!(conflict.document.sides[1].as_deref(), Some("upstream\n"));
        assert!(conflict.document.labels[0].ends_with(&main[..12]));
        fixture.git(&repo, &["rebase", "--abort"]);
        assert_eq!(status(&repo).unwrap().head.as_deref(), Some(tip.as_str()));
        let deleted = commit(&fixture, &repo, "layout", None, "delete layout");
        let plan = rebase::read_plan(&repo, &base).unwrap();
        fs::write(repo.join(".git/info/exclude"), "/layout\n").unwrap();
        fs::write(repo.join("layout"), "private local scratch\n").unwrap();
        assert!(
            rebase::start(&repo, &plan)
                .unwrap_err()
                .contains("ignored local path")
        );
        assert_eq!(
            status(&repo).unwrap().head.as_deref(),
            Some(deleted.as_str())
        );
        assert_eq!(
            fs::read_to_string(repo.join("layout")).unwrap(),
            "private local scratch\n"
        );
    }

    #[test]
    fn honours_the_pre_rebase_hook_before_rewriting_a_branch() {
        let fixture = Fixture::new();
        let repo = fixture.init();
        configure(&fixture, &repo);
        let base = commit(&fixture, &repo, "a", Some("base"), "base");
        let tip = commit(&fixture, &repo, "b", Some("tip"), "tip");
        let hook = repo.join(".git/hooks/pre-rebase");
        fs::write(&hook, "#!/bin/sh\n: > hook-ran\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fixture.git(&repo, &["config", "core.hooksPath", ".git/hooks"]);
        let mut plan = rebase::read_plan(&repo, &base).unwrap();
        plan.set_action(0, Replay::Reword);
        plan.set_message(0, "The hook should reject this rewrite".into());
        assert!(rebase::start(&repo, &plan).is_err());
        assert!(repo.join("hook-ran").is_file());
        let stopped = status(&repo).unwrap();
        assert_eq!(stopped.head.as_deref(), Some(tip.as_str()));
        assert!(stopped.operation.is_none());
    }
}
