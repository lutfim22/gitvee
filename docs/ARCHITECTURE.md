# GitVee architecture

This guide describes how GitVee grows from the [Phase 0 spike](PHASE_0.md) into a Windows-first Rust application. The [project handoff](PROJECT_HANDOFF.md) defines the product requirements. Phase 1 uses GPUI under the [Phase 0 decision](WINDOWS_BENCHMARK.md#phase-0-framework-decision).

## Start with one package

The [window spike in PR #4](https://github.com/lutfim22/gitvee/blob/a3e83ce6bc2215a4ee470304dcdc60dc7e842072/src/main.rs) has one binary, one view, and a function that constructs window options. Keep them together while a reader can follow the whole window lifecycle in one file. The first useful split comes when graph layout needs tests independent of the window.

A **module** groups related Rust code and controls visibility. A **crate** is a compilation unit, such as the binary or a library. A **Cargo workspace** coordinates packages. Start with modules. Introduce a library when an integration test or a second executable needs the same public API. Extract a separate package when a real consumer needs an independent build or dependency boundary, such as a graph benchmark that must compile without GPUI.

## Where code belongs

This is a proposed layout. Add each path with its first working use case. A module such as `graph.rs` can declare `mod layout;` and keep its private implementation in `graph/layout.rs`.

```text
src/
  main.rs               Create the application, connect services, start and stop windows
  ui.rs                 Root GPUI view, commands and focus
  ui/
    history.rs          Visible rows, lane drawing, keyboard and pointer input
    diff.rs             Viewport, selection and synchronized scrolling
  graph.rs              Commit topology and deterministic layout API
  graph/layout.rs       Lane assignment and page continuation
  editor.rs             Diff hunks, merge blocks, edit history and validation
  domain.rs             Shared Git values, such as commit IDs, refs and worktree IDs
  application.rs        Repository sessions, cancellation and operation ordering
  git.rs                Typed operations backed by the installed Git executable
  git/status.rs         Machine-readable status parsing
  settings.rs           Versioned local preferences and atomic writes
  platform.rs           Select the implementation for the build target
  platform/windows.rs   Windows-specific integration when GPUI needs help
```

Use feature names for files and group related operations around the data they own. A graph-only type can live in `graph` until another feature needs it. Keep platform conditionals at the platform boundary. The current Windows subsystem attribute belongs at the binary entry point.

### Dependency direction

Arrows mean “uses”. The diagram shows the intended explorer. The entry point wires these modules together.

```mermaid
flowchart LR
    UI["GPUI views"] --> App["Application services"]
    App --> Git["Git CLI adapter"]
    Git --> Domain["Shared Git values"]
    App --> Domain
    UI --> Graph["Graph layout"]
    UI --> Editor["Editor model"]
    Graph --> Domain
    Editor --> Domain
    App --> Settings["Local settings"]
```

The UI owns selection, focus and viewport state. Keep GPUI handles and pixel types inside the UI and startup code. Graph and editor functions work with ordinary Rust data and expose results the UI can paint. The Git adapter owns argument construction, process lifetime and output decoding. Application services decide when an operation is allowed and whether its result is still current.

### Patterns to use when the problem appears

- **Adapter.** Expose a typed operation such as `read_status`. Inside `git`, run Git and parse its output. Views can then handle a structured status even if the process implementation changes.
- **State machine.** Model a multi-step operation such as rebase with explicit states and transitions. Offer Continue only after a fresh Git read confirms the expected operation and resolved index. Exercise invalid transitions in unit tests.
- **Composition.** Construct a repository session with its Git adapter and state at startup. Pass only the values a child view needs. Keep parsing and layout as pure functions so tests can call them directly.

### Read-only explorer

The workspace places the history, reference list, and commit inspection views according to available space. It keeps its selection and scroll state in GPUI entities. Native repository tabs retain their worktree snapshots in memory. Windows stores only pane sizes and visibility in its local layout settings.

Graph reference ordering is defined and tested in `domain::graph_refs`. The graph view consumes the ordered references at each commit and places the checked-out branch, local branches, remote branches, and tags in that order. Equal-priority names sort alphabetically. Detached HEAD is a separate marker. Keep policy changes in the owning model and keep layout choices in the view.

The Git adapter reads reference groups, a bounded history prefix, commit metadata, and file-level patches using full object IDs and literal Git paths. The default graph walks local branches, remote-tracking branches, the checkout, and the saved stash bases in Git's child-before-parent order. The graph colors a named tip and its first-parent trace consistently across pages. The local main branch uses the red accent, and distinct visible tips use different accents until the palette is exhausted. References at the same commit share a lane. The inspection view requests commit details and changed files on selection. It serializes these reads and discards responses from superseded selections or repository activations. The single-threaded WASM entry point supplies synthetic records to the same views.

## Example — switch repositories during a slow read

1. The user opens repository A. The application creates a session, assigns a request ID, and asks a background task to load the first history page. The UI can already display a loading state.
2. The user switches to B. Cancel A's work where possible, invalidate its request ID, and start B's read. Stop and reap obsolete child processes owned by the operation.
3. A completes late. Compare the session and request ID before applying either a result or an error. Discard A's response. A test can deliver these responses in reverse order without timing assumptions.
4. B's response supplies commit IDs and parent IDs. Compute the layout off the UI thread, preserving the unfinished lanes at the page boundary. The view draws the visible rows and crossing edges with circular author avatars. Bound the avatar cache and use deterministic offline initials by default.

Coalesce bursts of file events into one refresh. Invalidate the affected data and request a repaint on change. Keep idle sessions free of polling loops. Put explicit limits on concurrent reads, decoded image memory and diff size before processing large repositories.

For writes, coordinate mutations that share a Git directory while tracking each worktree's own index and working files. Recheck state before acting. After a cancellation or partial failure, refresh from Git before offering recovery or retry. Require explicit confirmation for destructive operations.

## Rust conventions and design choices

| Decision | GitVee example |
| --- | --- |
| Make ownership clear | A repository session owns ongoing work. A view holds the selection. Pass borrowed slices to parsers and move owned results across task boundaries. |
| Express valid states in types | Use an enum for loading, ready and failed states. Use a commit ID type when mixing it up with a branch name could target the wrong commit. |
| Keep APIs small | Default to private items. Use `pub(super)` or `pub(crate)` for the narrowest useful scope. Introduce a trait when a second implementation or a test double needs a contract. |
| Use Rust naming conventions | Use `snake_case` for files and functions, `UpperCamelCase` for types and `SCREAMING_SNAKE_CASE` for constants. Prefer names such as `parse_status` and `load_history`. |
| Handle failures at the right boundary | Return `Result` for fallible operations. Attach context where it becomes known and propagate failures with `?`. Distinguish missing Git, invalid paths, canceled operations, authentication failures and conflicts. Show a useful recovery action in the UI. |
| Keep shutdown predictable | Let the application own exit and cleanup. A Windows release launched from Explorer needs a visible startup error even before a window exists. Keep diagnostics free of credentials and private repository data. |
| Explain the reason for a rule | Document why a lane survives pagination or why a rebase label uses a commit ID. Let Rustfmt and Clippy handle mechanical style. |

### Git and editor safety

- Build commands with `std::process::Command` and separate arguments. Keep OS paths as `Path` or `PathBuf`. Validate refs and revisions, separate paths with `--` where supported, and handle pathspec semantics explicitly. Prefer stable, NUL-delimited formats for path data. Preserve Git's hooks, security settings and credential helpers.
- Keep repository operations local by default. Treat repository text, file names, hooks, filters and external tools as trust boundaries. Only contact a remote on an explicit action or permitted opt-in. Avatar lookup must respect identity privacy.
- Derive conflict versions from index stages and operation context. Label source panes with the actual revisions, especially during rebase. Keep the editable result separate from both sources. Detect external edits before saving. Staging a resolution requires a separate user action. Represent missing stages, binary files and delete/modify conflicts explicitly.

## Tests and review

| Change | Smallest useful evidence |
| --- | --- |
| Window options | A unit test beside the constructor. Confirm paint, resize and process exit separately on Windows. |
| Graph and editor logic | Deterministic unit tests for a merge across a page boundary, an edge crossing the viewport, or an edit preserved across a refresh. |
| Git process behavior | Disposable repositories with real Git commands and controlled identities. Assert both the result and the final index and working-tree state. |
| Packaging | Check each required artifact path and its contents. Tie the Windows run, user observations and any warnings to a specific commit. |
| Performance | Record release builds, hardware, fixtures, repeats and raw samples using the benchmark protocol. A single Task Manager reading is an observation. |

For the next spike, separate the synthetic data, pure lane layout and GPUI drawing as each appears. Keep the synthetic input contract small enough to exercise a merge, missing parent and long history without opening a real repository. The [AI development guide](AI_DEVELOPMENT.md) shows how to use these expectations in a repeatable review.

## Daily Git operations

The working tree opens on demand. The shared operation model owns action availability and the confirmation text. The native adapter reads NUL-delimited status and compares HEAD, checkout, staged object IDs, paths, and operation state against the snapshot before executing a typed request. A process-wide mutex serializes GitVee writes across linked worktrees. External Git clients still use Git's own locks. The view reads status again after both success and failure and refreshes explorer data when returning to history after a write attempt.

File staging uses literal paths and excludes directory-wide changes. Staged and unstaged versions of the same path have independent rows and comparisons. Reads are bounded to 1 MiB. The UI pages status entries and reuses the virtualized diff view. A busy operation has one owner until Git exits. Local writes inherit Git identity, hooks, filters and signing configuration. Use write actions only in trusted repositories. Remote operations run only on confirmation, use configured remotes and preserve credential helpers. Pull requires a fast-forward. Pull and push use the configured upstream branch on its remote, or the checkout name on another remote. The confirmation shows the destination.

Single-commit cherry-pick, revert and merge use Git's own recovery state. Resolve conflicts and stage the result in an external tool, then refresh before continuing. Abort requires explicit confirmation. Rebase, bisect and sequencer operations started elsewhere stay under that tool's control.

The graph shows a Working Tree row just above the checkout commit when that commit is loaded and has working-tree changes. It links to the checkout lane and opens Changes. The row has no commit ID and does not change commit counts or topology. Refreshes preserve the scroll anchor and selected commit by identity when they still exist. The browser keeps one in-memory checkout per fixture, so simulated commits, branch tips and working-tree changes appear in its graph. Reload the page to reset the fixtures.

The graph places up to 64 stash snapshots immediately before their displayed base commits and connects them with dashed lines. If a base lies beyond the current page, its stash remains in References, which can open a focused history. Only the stash base participates in the graph walk. Git's internal index and untracked snapshots remain in the stash inspector. The stash inspector compares tracked changes with the base and reads saved untracked files from their own Git snapshot. The practice checkout captures file paths and patches when it records a commit or stash so later working-tree changes leave those details intact.
