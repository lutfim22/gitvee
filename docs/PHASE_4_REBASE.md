# Interactive rebase planner

Select an ancestor of the checked-out branch in History, then choose **Plan interactive rebase** in the commit inspector. The selected commit is the exclusive base. The planner shows the branch, base and tip IDs, and up to 100 commits in oldest-first order.

Select a row to move it up or down or choose an action. **Reword** lets you edit its message. **Edit** marks a commit where a future rebase would pause. **Squash** and **Fixup** name the preceding retained commit that would receive the changes. **Drop** omits the commit from the proposed sequence. Invalid combinations and missing messages prevent review. **Reset plan** restores the original order, messages, and Pick actions. **Back to commit** closes the draft.

The planner opens only for a clean checkout on a local branch with complete, linear history between the selected base and tip. The range is read from Git independently of the graph viewport. Planning, previewing, and closing a draft read the repository and make no changes to refs, index, or working files. Git execution and conflict recovery are follow-up work.

## Preview review

1. Open **Rebase demo** and select **Record missing parents in the fixture** in History. Choose **Plan interactive rebase**. The plan should show four commits in oldest-first order.
2. Select the second row and choose **Move up**. Choose **Fixup** on the new first row. Review should become unavailable and explain why Fixup needs an earlier retained commit.
3. Choose **Reword** and enter a new message. Open **Review plan** and verify the resulting order and message. Use **Edit plan**, then **Reset plan**, and confirm all four rows return to their original order and Pick actions.
4. Return to the graph and verify the checked-out branch and original commits. For native verification, repeat with a clean disposable local branch and compare its HEAD, index, and working files before and after.
