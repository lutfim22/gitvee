# Phase 1 workspace design

This proposal defines the read-only explorer layout and interactions. It follows the [project handoff](PROJECT_HANDOFF.md#4-ui-and-interaction-requirements) and starts from the merged local branch panel in [PR #21](https://github.com/lutfim22/gitvee/pull/21). The existing native app can open a worktree, show local branches and mark the current branch, and display up to 500 commits reachable from the selected HEAD. The diff view still uses sample data. The WASM build uses a separate fixture source for the shared GPUI views.

## Desktop wireframe

```text
┌───────────────────────────────────────────────────────────────────────┐
│ GitVee   [Open Repository]   [sample-app]   main · Primary worktree   │
├───────────────┬──────────────────────────────┬────────────────────────┤
│ References    │ History                      │ Commit                 │
│ Filter refs   │ Graph   Subject              │ Add parser tests       │
│               │                              │ 36b782c · Riley Chen   │
│ Local         │ (RC)    Add parser tests     │ Date · Parents         │
│   main ✓      │  │                           │                        │
│   topic/tests │  ●──╮   Merge schema work    │ Changed files          │
│               │  │ (AL) Update schema        │ M  src/parser.rs       │
│ Remotes       │ (RC)╯   Add validation       │ A  tests/parser.rs     │
│ Tags          │                              │                        │
│ Stashes       │                              │                        │
│ Worktrees     │                              │                        │
└───────────────┴──────────────────────────────┴────────────────────────┘
```

The top bar identifies the repository, checkout, and worktree. The selected repository tab becomes a workspace switcher when multiple repositories are supported. Hide integrations and actions until their functionality is available. The diagram shows the eventual reference groups and the initial file list.

The graph is the central surface. Side panels can collapse and resize through splitters with accessible labels and keyboard controls. Save desktop panel sizes and visibility when Phase 1 settings are available. Start with graphite surfaces, a cool selection tint, and the existing lane palette. Use circular initials for authors, solid junction marks for merges, and rounded branch corners. Keep lane color distinct from row selection and include a text or shape cue for current refs.

Selecting a file replaces the reference and graph panes with a diff. The right pane keeps the commit metadata and files available for quick comparison. Opening Working Tree uses the same placement for the current file and the staged, unstaged, untracked, or conflicted file list. Closing the review restores the graph's selection and scroll position.

```text
┌──────────────────────────────────────────────┬───────────────────┐
│ Back to history      File history            │ Commit metadata   │
│ src/parser.rs        Comparison with parent  ├───────────────────┤
│ Old line   New line   Patch                  │ Changed files     │
│                                              │   src/parser.rs   │
│                                              │   src/history.rs  │
└──────────────────────────────────────────────┴───────────────────┘
```

Drag the dividers between side panes or the edges of individual history columns to resize them. Drag the horizontal divider to give commit metadata or the conflict source panes more vertical space. Focus a divider with Tab and use the corresponding arrow keys to adjust it. The Graph column fits its active lanes at minimum width, and wider tables scroll horizontally. Side pane widths and visibility are saved on Windows. Column and vertical sizes apply to the active session.

## Android layout

The preview uses the same view state as desktop. Choose the layout from available width and height so narrow desktop windows can use the same compact behavior.

```text
Portrait
┌────────────────────────┐
│ [Repository]   main    │
│ [References]  History  │
├────────────────────────┤
│ Graph    Subject       │
│ (RC)     Parser tests  │
│  ●──╮    Merge schema  │
│ (RC)╯    Validation    │
└────────────────────────┘

Tap References → Reference sheet → Close → History
Tap commit     → Commit details and files
Tap file       → Diff → Back to files → Back to History
```

In portrait, references open as a dismissible sheet, and commit details and diff each get the full main area. Keep an explicit Back control in detail and diff. Preserve the previous selection and scroll position when navigating back. Reserve at least 44 CSS pixels for primary touch controls and keep decorative gestures optional. Use the graph and references side by side in landscape when both have room. On wider screens, show all three panes when their minimum widths fit. From 740 logical pixels wide, file review keeps the file list beside the diff. On narrower screens, use **Back to files** for a commit diff and **Files** for a Working Tree diff. Rotation changes placement while keeping the active repository, commit, file, and logical destination.

## Selection and navigation

| Action | Result |
| --- | --- |
| Open or switch repository | Show that repository's context, graph and references. Start a first visit with no commit selected. Restore a previous tab's selection and viewports for the current session when its data is still available. |
| Select a branch or tag | Reveal and select its tip if the commit is in the loaded graph. If the tip is outside the current history, show that state and offer an explicit history-scope change when available. The current checkout indicator continues to follow Git HEAD. |
| Select a commit | Highlight its graph row and load the author, date, hash, parents, message and changed files. Clear the previous file and diff when the commit changes. |
| Select a changed file | Open its diff for the current commit and comparison base. Use the only parent for ordinary commits, show the chosen parent for merges, and compare root commits with the empty tree. Mark files that cannot display a text diff. |
| Close a panel or go Back | Restore focus to the control or row that opened it. Keep graph, references, and changed-file scroll state independent. |

Arrow keys move within a focused list. Enter activates a commit, reference, or file. Tab moves between controls and panes. Escape closes the foreground sheet or diff and restores focus. Expose selected, expanded, current, and loading states with accessible labels. A full-width diff should provide a visible close or restore control as well as its keyboard shortcut.

Validate selection against the active repository session and stable commit ID. Diff requests also need the selected file and comparison base. Ignore an outdated response after switching repository, commit, parent, or file. A canceled or failed open keeps the current repository visible. Empty, loading, error, and unsupported states belong next to the relevant content.

## Implementation order

Keep implementation in small reviewable PRs under the existing one-closing-PR-per-issue workflow. These slices describe the remaining Phase 1 work in dependency order.

1. **Workspace shell.** Move the existing branch list to the reference pane and keep the graph central. Implement adaptable panel placement, collapse, resize, and focus. Reuse the shared views and keep the fixture diff available while the real selection flow is being built.
2. **Commit inspection.** Add stable row selection, real commit metadata and a changed-file list. Feed the same views with linked synthetic commit and file fixtures in WASM.
3. **File diff and history.** Open the selected file's commit diff on demand, then add file history with clear navigation back to the commit graph. Reuse the diff viewport and distinguish merge comparison bases, root commits, binary changes and size limits.
4. **Reference and repository navigation.** Add the remaining reference groups, tip navigation, bounded history paging and repository tabs. Persist local layout preferences. Cover unborn and detached HEAD, linked worktrees, shallow history and graphs that continue across page boundaries.

Keep the graph layout, branch and diff virtualization, and native repository reads on their existing architectural paths. Keep Git I/O in typed, bounded operations off the UI thread. Load detail and file diffs on selection. The single-threaded browser preview reads synthetic records only. Retain the separate Windows build and test workflow.

## Phase review checklist

- **Windows layout.** Open a real repository, resize the reference and detail panes, and collapse and restore them. Check that the selected commit and graph context survive resizing and opening or closing a diff. Verify keyboard navigation and selection at typical and narrow window widths.
- **Android preview.** Match the preview build label to the PR head. In Chrome portrait, open references and dismiss them, then select a commit and changed file and navigate back twice. The selected commit and scroll position should remain. Repeat while rotating to landscape. Test at 320 CSS pixels as well as a typical phone width, and verify the empty fixture.
- **Read-only behavior.** Use disposable fixtures for branch tips inside and outside the loaded history page, root and merge commits, renamed and binary files, and a linked worktree. Verify Git reads preserve the index, HEAD, and working files. Exercise stale responses while changing selection or repository.
- **Performance.** Compare equivalent Windows release builds on the same machine and fixture. Record startup, idle memory and CPU, graph responsiveness, and diff-open latency using the [Windows benchmark protocol](WINDOWS_BENCHMARK.md). Check 100,000-row virtualization while panels open and close. Keep the synthetic and real-repository measurements separate.

The design review resolves the placement of references and commit details, the full-height diff with a persistent file list on wide screens, and the Back behavior on Android. Phase 1 exits when GitVee can open and explore real local repositories safely, and its topology and large-history tests pass.

## Graph coverage review

1. Open **Graph demo** in the Vercel preview. The graph shows **Remote-only review**, **Unmerged local work**, and **Latest main change**. Check the three colored paths and the red line and node border on `main`.
2. Check both stash markers. **WIP on topic/layout** belongs beside **Unmerged local work**. **WIP on deleted branch** belongs beside **Former branch base**, even though that branch no longer has a ref. The **Working Tree** row belongs to the checkout on `main`.
3. On a disposable Windows repository, open a branch with divergent local and remote-tracking tips and a stash from another branch. Confirm the same topology in **All branches**. For an older tip or stash outside the loaded rows, select it in **References** and use its focused history.
