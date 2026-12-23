---
name: gitvee-review
description: Review a GitVee change against its issue, architecture, and verification evidence. Use for read-only PR or branch reviews, including Windows spike readiness.
---

# GitVee change review

Follow the [root instructions](../../../AGENTS.md) and [project handoff](../../../docs/PROJECT_HANDOFF.md). Confirm the step is approved before starting. Keep the review read-only. Return findings in the task output and leave edits, posting, approval and merge for separately authorized work.

## Establish the scope

1. Identify the issue, PR or branch, base revision, and exact head. Check the working tree and inspect the diff from the merge base. If the local checkout differs, identify the revision actually reviewed.
2. Read the relevant acceptance criteria and [architecture guide](../../../docs/ARCHITECTURE.md). Distinguish the current phase from proposed future work.
3. Check the applicable language and commit attribution rules. Verify the final trailer block on each materially AI-assisted commit using the actual contributing model when known.
4. When a PR is meant to close an issue, compare its changes with the acceptance criteria. Check for `Closes #N` and verify that GitHub recognizes the closing reference. A partial contribution should use a plain issue reference.

## Trace behavior

- Follow one user action from input to outcome and one failure path. Look for blocking work on the UI thread, stale results, destructive actions, unsafe argument handling and missing recovery.
- Check new dependencies and workflow changes for necessity, permissions, pinning, license obligations and private data. Inspect what an artifact step actually guarantees.
- Match CI results to the reviewed commit. Check what each test asserts. Attribute manual observations to the tester. A successful build alone leaves interactive behavior unverified.
- Use the [review cases](references/cases.md) to calibrate findings. Prefer a reproducible defect or a specific missing check over speculative refactoring.

## Report

Lead with any merge blocker, its file and line, the triggering condition, user impact and the smallest useful correction. If none is found, state the scope reviewed. Then list follow-ups with an explicit trigger, verification evidence and outstanding checks. Write the technical review in English and summarize it for the owner in Indonesian. Preserve the owner's decision on readiness and merge.
