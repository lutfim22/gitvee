# Advanced diff and conflict editor

## Diff and staging

The shared virtualized diff supports unified and side-by-side layouts. Both sides use a single row viewport, so they scroll together. A lightweight lexical highlighter is used for common source extensions. It does not parse full language grammars. Use Previous hunk and Next hunk on multi-hunk changes. Select a changed row before using Stage line or Unstage line. Hunk staging applies the active hunk.

Native partial staging supports modified regular text files. GitVee rereads the exact patch and index snapshot before sending a selected patch to Git's index-only apply command. A changed working file, stale index, or existing conflict invalidates the selection. File creation, deletion, binary changes, mode changes, and hunks with missing final newlines remain reviewable through file-level operations.

## Conflict resolution

Select a conflicted file in Changes. Source panes read Git's index stages. The index base is optional and source labels identify the stage, checkout and available Git operation context. Missing-side, special-file, binary, oversized, and non-UTF-8 conflicts use the configured external tool. When opening it, GitVee asks for confirmation because the tool can edit and stage files.

The merge result starts from the current file on disk. Per-block actions are offered from the marked regions and validated against the saved index sources. Edit directly to resolve a block manually. Save Result writes the working file, preserving the index stages. Stage Resolution checks the saved working file again, rejects remaining conflict blocks and updates the index. Intentional literal markers require a second action. An external edit invalidates both Save and Stage. Keep a draft until it can be saved or explicitly discarded.

## Preview review

1. Open Changes and select **src/layout.rs**. Toggle **Side by side**. Tap an added or removed line and choose **Stage line**. Verify staged and unstaged entries coexist. The diff header also offers whole-hunk staging.
2. Stash any remaining changes, then choose **Actions → Merge** and use the suggested fixture branch.
3. The resolver opens **layout.rs** as soon as the merge reports conflicts. Check a source beside each highlighted block and use **Next** between blocks. Switch files using the tabs if you want to check draft retention. Choose **Save result**, then **Stage resolution**. The next unresolved file opens automatically. After both files are staged, choose **Continue merge**.
4. On Windows, repeat against a disposable repository. Change a conflicted file externally before Save or Stage to verify the stale draft never replaces the newer file.

The conflict workspace opens automatically when a Git action produces a conflict. Use the file tabs to switch between drafts. Select either or both checkboxes beside the highlighted source blocks. Output updates immediately and removing both checks restores the unresolved preview. Prev and Next align the source panes and the output selection to the same block. The primary action moves from Save result to Stage resolution, then opens the next unresolved file or offers Continue in the Changes workspace.
