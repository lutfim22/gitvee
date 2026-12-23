# Phase 0 foundation plan

The [project handoff](PROJECT_HANDOFF.md) defines GitVee's approved requirements. This plan proposes the sequence and acceptance criteria for the foundation work.

GitVee is an original, local-first Rust desktop Git client for Windows 11 x64. Its two signature workflows are a virtualized, author-centric commit graph with circular avatars and offline fallbacks, and a three-panel conflict resolver with an editable merge result. The first spike tests the rendering and resource assumptions behind both surfaces. The production resolver must use Git index stages and operation context, and keep saving the result separate from staging it.

## Current evidence

| Area | Evidence |
| --- | --- |
| Repository | Public `lutfim22/gitvee`, Apache-2.0, default branch `main`. At `a110937`, the source tree has no Cargo manifest, application source, or CI workflow. |
| Cloud | Linux x86_64 has Git and Rust 1.100.1. An isolated Cargo smoke project passed formatting, Clippy, build, one test that invoked Git, and execution. The project toolchain version and Windows runtime remain to be validated. |
| Merge policy | GitHub allows rebase merges only and automatically deletes merged head branches. `.github/CODEOWNERS` assigns all paths to `@lutfim22`. |
| Ruleset | Active `main-integrity` requires a PR, one approval, code-owner review, resolved review threads, and rebase integration. It blocks branch deletion and non-fast-forward updates, and dismisses stale approvals. Its rule list includes code quality and CodeQL. The audit found no workflow or required build/test status check. |
| Bypass | GitHub reported an `always` bypass for `RepositoryRole` ID `5`. Review its membership and scope with the owner. If an owner bypass is retained, use the handoff's pull-request-only policy and verify CI enforcement separately. The classic branch protection detail endpoint returned HTTP 403. The active ruleset was inspected directly. |
| Review identity | The current GitHub integration authenticates as `lutfim22`. An agent PR opened through that identity requires explicit human review and owner-controlled merge. GitHub cannot distinguish agent and human actions under the same account. |

## Work in order

| Step | Scope and acceptance |
| --- | --- |
| 1. Foundation documentation | Review the root contributor instructions, phased backlog, first technical issue draft, and benchmark method in one documentation PR. Keep approved decisions traceable to the handoff. |
| 2. Governance and tracking | Agree on the effective bypass scope and CI policy with the owner. With approval, apply settings changes and verify effective rules from GitHub. Create a Phase 0 milestone and only the issues and labels needed to track approved work. |
| 3. Windows GPUI scaffold | Resolve and pin a compatible Rust toolchain and GPUI version. Verify dependencies and licenses. Build a minimal native window in Windows x64 CI and provide a runnable artifact. Complete an interactive Windows smoke test. |
| 4. Synthetic renderer | Add the virtualized commit graph with circular author avatars and a representative diff viewport using deterministic fixtures. Check topology and bounded rendering work as fixture size increases. |
| 5. Benchmark and decision | Run equivalent Windows release scenarios under the [benchmark protocol](WINDOWS_BENCHMARK.md). Record repeatable results and limitations. Decide with the owner whether to continue with GPUI or address a measured blocker. |

## First technical issue draft

**Title:** Validate a minimal GPUI window on Windows x64

**Scope:** Build and open a minimal native window. Keep the graph and diff prototype in a follow-up issue so framework compatibility and artifact startup can be reviewed separately.

**Acceptance criteria**

- Record the pinned Rust and GPUI versions, target triple, dependency review, and checked-in Cargo lockfile. Explain any required Windows build or runtime dependencies.
- Document reproducible build commands. Run Rustfmt, Clippy, tests, and a locked release build in CI. Publish a Windows x64 workflow artifact with concise run instructions.
- On Windows 11 x64, open the window, verify it paints, resizes, and closes, and confirm that the process exits. Record the Windows version, GPU and driver, and any warnings. Report CI build and interactive results separately.
- Report any compatibility blocker with reproduction details and evidence. Keep the issue scoped to Phase 0.

## Phased backlog

| Phase | Outcome |
| --- | --- |
| 0. Foundation and performance spike | Working governance and quality gates, a runnable Windows artifact, documented benchmark results, and an owner-approved GPUI decision or documented blocker. |
| 1. Read-only repository explorer | Native workspace and typed read-only Git operations. Open repositories, browse refs and worktrees, inspect commits and diffs, and validate the avatar DAG against real Git fixtures and large histories. |
| 2. Daily Git operations | Working-tree status, staging, commits, branch and remote operations, stashes, and safe recovery flows tested on disposable repositories. |
| 3. Advanced diff and conflict editor | Virtualized unified and split diffs, hunk and line staging, and a three-panel resolver with editable output, accurate rebase context, and separate save and stage actions. Validate edge cases and preservation of user edits. |
| 4. Advanced Git workflows | Controlled interactive rebase and worktree management, plus reflog and recovery workflows with explicit destructive-operation safeguards. |
| 5. Stable Windows release | Profile equivalent scenarios against Fork, package reproducible Windows artifacts, and validate accessibility and release readiness before starting follow-on platforms. |

## Decisions for owner review

- Agree on a Windows benchmark machine, Fork version, safe fixtures, and acceptance margins before comparative measurement.
- Agree on required Windows CI checks and how their enforcement interacts with same-identity PR review. Validate the active code-quality and CodeQL requirements against the workflows that will satisfy them.
- Approve the Windows scaffold issue before implementation. Choose the toolchain and GPUI versions after compatibility evidence. Defer branding, installer format, and optional integrations until their respective phases.
