# Interactive rebase planner

Select an ancestor of the checked-out branch in History, then choose **Plan interactive rebase** in the commit inspector. The selected commit is the exclusive base. The planner shows the branch, base and tip IDs, and up to 100 commits in oldest-first order.

Select a row to move it up or down or choose an action. **Reword** lets you edit its message. **Edit** marks a commit where a future rebase would pause. **Squash** and **Fixup** name the preceding retained commit that would receive the changes. **Drop** omits the commit from the proposed sequence. Invalid combinations and missing messages prevent review. **Reset plan** restores the original order, messages, and Pick actions. **Back to commit** closes the draft.

The planner opens only for a clean checkout on a local branch with complete, linear history between the selected base and tip. The range is read from Git independently of the graph viewport. Planning, previewing, and closing a draft read the repository and make no changes to refs, index, or working files. Native changes start after the separate execution confirmation.

## Preview review

1. Open **Rebase demo** and select **Record missing parents in the fixture** in History. Choose **Plan interactive rebase**. The plan should show four commits in oldest-first order.
2. Select the second row and choose **Move up**. Choose **Fixup** on the new first row. Review should become unavailable and explain why Fixup needs an earlier retained commit.
3. Choose **Reword** and enter a new message. Open **Review plan** and verify the resulting order and message. Use **Edit plan**, then **Reset plan**, and confirm all four rows return to their original order and Pick actions.
4. Return to the graph and verify the checked-out branch and original commits. For native verification, repeat with a clean disposable local branch and compare its HEAD, index, and working files before and after.

## Execute a reviewed plan

Choose **Start rebase**, then **Confirm rebase** to rewrite the checked-out local branch. GitVee rechecks the checkout and reviewed sequence immediately before starting. The rebase uses Git's interactive sequencer, honours repository hooks and signing settings, retains commits that become empty, and leaves remote refs alone. Squash uses Git's combined message, while Fixup keeps the preceding message.

- At an Edit stop, edit the files, stage changes, and use **Actions → Amend** to record them before **Continue rebase**.
- At a conflict, the resolver labels stage 2 with the rebased result at HEAD and stage 3 with the original commit Git is replaying. Resolve the file, choose **Save result**, then **Stage resolution**. Continue becomes available after the index is resolved and the worktree has no unstaged or untracked changes.
- From **Back to changes → Actions**, confirm **Skip commit** to drop the current unapplied step, or **Abort** to restore the original branch and tip. These actions can discard work done during resolution.
- GitVee can resume its own matching operation after a restart. If the todo or operation identity changes externally, use the Git tool that owns the operation.

## Execution review

1. In **Rebase demo**, open the same four-commit plan and move the second row up. Select **Review plan → Start rebase → Confirm rebase**. The practice checkout stops at a deterministic conflict and opens the resolver.
2. Select a source for each block, using **Next** between blocks. Choose **Save result → Stage resolution → Continue rebase**. Return to History and review the replay order.
3. Reload the preview and repeat the reordered plan. Use **Back to changes → Actions → Skip commit** or **Abort**, then confirm. After Abort, the practice branch shows its original commits.
4. On Windows, use a disposable local branch with two edits to the same line, reorder them, and repeat the recovery flows. Compare the branch tip and working file before starting and after aborting.

Vercel simulates the checkout and conflict. Native disposable-repository tests exercise Git and verify refs, the index, and file contents.
