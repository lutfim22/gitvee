# GitVee — Project Handoff

**Status:** Foundation / pre-implementation  
**Handoff date:** 2026-12-23  
**Repository:** https://github.com/lutfim22/gitvee  
**License:** Apache-2.0  
**Primary development workflow:** Codex Cloud, operated from a phone, with GitHub as the source of truth.

## 1. Background and product intent

GitVee is an original, open-source desktop Git client. Its motivation is to combine the visual, graph-centric workflows that make GitKraken comfortable to use with the low resource consumption associated with Fork. The primary user is a developer who routinely manages multiple branches, repositories, changes, and advanced Git workflows.

The central problem is not a lack of basic Git commands. Existing lightweight Git clients already cover many commands, but their commit-history UX and visual workflow do not satisfy this project's needs. Conversely, a visually sophisticated application is not sufficient if it consumes excessive RAM or CPU.

GitVee must balance:
- Fast startup, low idle CPU and memory, and responsive interaction.
- A rich, author-centric commit graph with circular avatars and clear branch relationships.
- Excellent diff, staging, and conflict-resolution editors.
- Advanced operations such as interactive rebase and worktree management.
- Safe, local-first operation without unnecessary background services.

GitKraken is a *functional workflow and UX reference*, not a visual-copy target. Fork is a *performance comparison baseline*. Build an original identity, layout details, iconography, colors, and interaction design; do not reproduce a proprietary interface pixel-for-pixel, reuse its assets, or imply affiliation.

## 2. Locked decisions and open decisions

| Item | Decision |
| --- | --- |
| Product | **GitVee** |
| Repository | `lutfim22/gitvee`, public |
| License | Apache-2.0 |
| Primary platform | Windows 11, initially x64; macOS/Linux follow after the Windows foundation |
| Application | Native Rust desktop client |
| UI direction | Graph-centric, compact, professional, original visual identity |
| Core UI framework | GPUI is the selected candidate; validate it in a performance prototype before locking implementation |
| Runtime | No bundled browser engine, Electron, WebView, Node.js, or React in the desktop application |
| Default Git integration | Existing Git CLI, mediated by typed Rust services |
| AI | No AI features in the delivered product. Codex is a development tool only. |
| Telemetry | No telemetry by default; no account or subscription required |
| Networking | Local Git functions work offline; networking only for explicitly requested remote operations or optional user-enabled integrations |
| Development language | All owner-facing conversation in Indonesian; all technical work products in English (code, comments, tests, documentation, issues, commits, PRs, release notes and reports) |
| Delivery | GitHub Actions, Windows release builds, GitHub Releases |
| Repo workflow | Small scoped branch/PRs; rebase-and-merge only; owner review/approval required except for genuinely owner-authored PRs; delete merged head branches automatically; never push implementation directly to main |

The earlier proposal of Tauri + React was superseded because the owner placed higher priority on Fork-level RAM and CPU efficiency. Native Rust with GPUI is the preferred direction, not a proven guarantee of performance. Do not switch stacks without presenting evidence and getting a decision from the owner.

The following are **not yet finalized**: specific typography, logo, palette, precise screen layouts, exact dependency versions, Git engine optimizations, installer format, optional provider integrations, accessibility implementation details, and benchmark hardware/fixtures. Treat library choices beyond GPUI and Git CLI as candidates subject to compatibility, license, maintenance, and performance checks.

Branding: use the product name GitVee (repository slug gitvee). No need to put Rust in the name. Suggested tagline: “A native Git client, built for speed.” Rust can be mentioned in the README and product description. No final logo has been approved.

## 3. Proposed technology stack

| Layer | Preferred approach |
| --- | --- |
| Language | Rust; use a pinned current supported Rust toolchain after verifying compatibility |
| Desktop UI | GPUI (https://gpui.rs/; official repository: https://github.com/zed-industries/gpui) |
| Reusable UI | Evaluate GPUI Kit (https://github.com/longbridge/gpui-kit); use only necessary components; create GitVee-specific components |
| Rendering | GPUI native GPU renderer; custom virtualized commit graph and diff surfaces |
| Git service | Rust process adapter around Git CLI; typed, tested operations and structured errors; no arbitrary shell strings |
| Optimized reads | Evaluate Gitoxide/gix only after baseline profiling identifies a measurable bottleneck and feature parity is demonstrated |
| Syntax highlighting | Candidate: Tree-sitter; lazy and language-feature-gated |
| Diff / merge | Tested diff and three-way merge model; native virtualized editors; evaluate suitable Rust crates before selection |
| File updates | Candidate: notify; event-driven, bounded watches and debounced refresh |
| Async | GPUI tasks/background executor; add Tokio only if a concrete need warrants it |
| Configuration | Local, versioned preferences; keep secrets out of application config and rely on standard credential helpers |
| Testing | Cargo unit/integration tests on temporary repositories, UI tests where GPUI supports them, Windows packaging and manual smoke tests |
| Quality | Rustfmt, Clippy, reproducible Cargo.lock, dependency/license audit |
| CI/CD | GitHub Actions; Windows x64 first, portable or installer release artifacts |

GPUI is actively evolving and pre-1.0; pin compatible versions, document the version selection, track breaking changes, and keep domain logic UI-independent. GPU acceleration can reduce CPU rendering work but can also consume GPU memory; measure total resource usage rather than assuming native means faster. Native testing and packaging must run on a real Windows environment or Windows CI runner; a cloud Linux workspace cannot establish Windows runtime correctness. GPUI web/WASM preview can be evaluated later with synthetic fixtures only; do not make it a prerequisite or ship a separate WebView app merely to enable phone-based review.

Existing open-source Rust/GPUI Git clients, e.g. GitComet and rgitui, can be assessed as prior art and performance/implementation research. Do not blindly copy code or assets; preserve compatibility and attribution for any explicitly adopted third-party implementation.

## 4. UI and interaction requirements

### 4.1 Workspace

- Resizable, collapsible multi-pane desktop workspace, with a prominent repository history surface.
- Repository selector/tabs, recent repositories, current branch, worktree context.
- Sidebar: local branches, remotes and remote branches, tags, stashes and worktrees; searchable, expandable groups.
- Contextual toolbar for core operations (fetch, pull, push, branch, stash, undo/recovery when supported); avoid advertising unavailable operations.
- Commit detail panel with author, timestamp, commit hash, message, parents, changed files, and reachable diff view.
- Context menus for refs, commits, files and working-tree changes.
- Keyboard shortcuts, focus management, tooltips, accessible labels, appropriate DPI scaling, light/dark/system themes, compact density.
- Use original visual styling; avoid AI/agent tabs or decorative information that does not help daily Git work. Persist layout and theme locally.

### 4.2 Signature feature: author-centric commit graph

This is a non-negotiable product requirement, not an optional enhancement. The owner explicitly dislikes an ordinary graph with generic tiny dots and wants readable avatar nodes integrated into the graph:
- Circular author profile image on commit nodes with a border/accent matching its graph lane.
- Deterministic initials/identicon fallback for offline, unrecognized or privacy-sensitive identities.
- Optional authenticated avatar-provider lookup with explicit user consent if needed; respect rate limits, cache by identity, deduplicate requests, do not leak commit emails to third parties by default, and allow disabling network avatar lookup.
- A branch/merge-aware graph with curved colored edges, predictable lane assignment, and ref labels (branches/tags) clearly tied to commits.
- Commit messages, short hashes, metadata, HEAD/current branch indicators, working-tree/WIP representation, selection/hover, author details, filtering and search.
- Visually distinguish merge commits, detached HEAD, local/remote refs, and worktree checkouts where appropriate.
- Context menus on nodes and refs; later support guarded drag-and-drop branch operations. Never silently rewrite history on a drag gesture.
- Render only visible rows and graph edges that intersect the viewport; cache layout and thumbnails with memory limits. Do not allocate UI widgets for the entire history.
- Correct graph topology for multiple parents, octopus merges, branches that diverge/rejoin, long history, shallow clones, missing parents, tags and detached states. Preserve branch topology when paginating; do not replace ancestry with timestamp sorting.

### 4.3 Daily Git operations

- Open, clone, initialize, switch repository; detect Git executable/version; report missing or incompatible Git clearly.
- Working tree status (staged, unstaged, untracked, ignored when requested); stage/unstage entire file, hunk, and eventually line.
- Commit, amend, checkout/switch, branch create/rename/delete, tags, fetch/pull/push, tracking branches, remotes, stashes.
- History, commit inspection, cherry-pick, revert, merge, reset, reflog and recoverability.
- Respect existing Git identity, config, credential helpers, SSH, GPG/signing, hooks, proxy and remote configuration where supported; do not store credentials or silently bypass hooks/security settings.
- Explicitly distinguish network failures, authentication failures, repository errors and user cancellation. Show useful operation progress.

### 4.4 Diff editor

- Unified and side-by-side views with syntax highlighting, line numbers, change markers, linked scrolling and hunk navigation.
- Compare working tree vs index, index vs HEAD, commit vs parent, and explicit revisions.
- Stage/unstage at file, hunk and eventually line granularity, including edge cases and undo/reload where safe.
- File history and blame planned; handle rename/delete/add, large files, binary content, encodings, line endings and no-newline cases explicitly.
- Lazy loading and size limits; no automatic whole-repo diff or syntax highlighting.

### 4.5 Built-in conflict resolver

This is another explicit must-have requirement. Build a three-panel merge workflow with original GitVee styling:
- Two side-by-side source panes showing exact version/branch/commit context and line numbers; below or in a dedicated area, an **editable merge-result pane** spanning available width.
- Per-conflict-block checkboxes/actions to accept side A, side B, both where meaningful, or edit manually; result updates immediately.
- Clear per-side change coloring, syntax highlighting, synchronized scrolling, next/previous conflict navigation, conflict count and file navigation.
- Optional common ancestor/base view, reset individual resolution, undo/redo, file encoding/line-ending handling, and open external merge tool.
- Save the result to the working tree separately from marking/staging the file resolved. Validate that unresolved logical blocks are handled; warning/confirmation for intentional literal conflict-marker text.
- Support merge, rebase, cherry-pick and stash apply conflicts with operation-specific state/labels. Enable continue, skip and abort only when appropriate.
- Model three-way merge from Git index stages (1 = base, 2/3 = side versions, where available); do not rely on splitting textual conflict markers alone. During rebase, the meaning of “ours/theirs” differs from intuitive branch ownership; display actual commit/ref context to avoid misleading selection.
- Treat delete/modify, rename, add/add, symlinks, submodules, binary files and missing stages distinctly; do not silently treat them as normal text conflicts.
- Preserve edits and detect concurrent external file changes before overwriting/staging. Never silently resolve a conflict or overwrite user work.

### 4.6 Advanced workflows

- Interactive rebase editor with sortable commit sequence, pick, reword, edit, squash, fixup, drop, validation, clear upstream/base, preview, confirmation, and continue/skip/abort flows.
- Start with linear interactive rebase; evaluate merge-preserving rebase and other advanced options separately. Leverage Git's actual rebase machinery, with a controlled sequence/message editor, rather than inventing a rebase implementation.
- Worktree dashboard: list, open/switch, create, move, lock/unlock and remove with safeguards; display branch assignment and linked worktree status. Consider common Git directory vs per-worktree state.
- Multi-repository management, stashes, submodules, reflog and operation history/recovery.
- Safety settings: explicit confirmation for destructive operations (hard reset, discard, force push, branch deletion, history rewrite); explain scope/risk. Prefer force-with-lease when force pushing is requested, and never default to force push.

## 5. Suggested architecture and safety

Start small with a Rust workspace or modular crate structure; do not prematurely create dozens of crates.

- **git-core/domain:** typed repository, refs, commits, graph edges, status, diff/hunk, conflict model, worktree, operation and error types.
- **git-adapter:** isolated Git CLI integration. Use argument arrays, no interpolated shell commands; prefer stable machine-readable and NUL-delimited Git output (status porcelain v2, worktree porcelain, etc.), accurate OS-native paths, and validated operation parameters. Treat repository content/paths/messages as untrusted data.
- **application services:** repository lifecycle, typed read/write requests, operation queue, safe refresh/invalidation, cancellation, bounded cache and event-based file watcher. Serialize mutation operations and coordinate related linked worktrees; handle external Git operations and stale state.
- **graph/layout:** pure, deterministic, independently tested DAG/row/lane logic; separate data from rendering.
- **editor:** diff/conflict models and editors; keep business logic testable without starting a desktop window.
- **ui:** GPUI views, commands/actions, themes, components, virtualized rendering, focus/keyboard state; no synchronous Git process, FS scan, network, syntax parse or large diff on UI thread.
- **persistence:** settings and permitted caches; atomic writes, bounded cache eviction, no unnecessary persistent commit data, no plaintext secrets.

Read-only operations should work safely with local repos. Clearly document trust boundaries for Git hooks, filters, external merge tools, config and executables; never disable Git safety checks globally or run commands derived from repository text. Do not send repository contents or commit identities to external services except for explicit user actions/opt-ins.

## 6. Performance strategy and acceptance benchmark

The product goal is to be **as lightweight as Fork or lighter**, without sacrificing the specified workflows. Benchmarks are gates, not marketing claims. No measured baseline exists yet.

| Metric | Initial objective |
| --- | --- |
| Idle working set / private memory | Comparable to or below Fork on the same repo and machine |
| Idle CPU | Near zero after settling; no perpetual polling/render loop |
| Cold startup and repo opening | Comparable to or faster than Fork |
| Graph scroll / input latency | Smooth, aim 60 FPS baseline, 120 FPS where appropriate/available |
| CPU/GPU memory under load | Bounded and predictable; measure CPU, GPU and all helper processes |
| Large histories | Test up to 100k+ commits, with virtualization, correct ancestry and no UI freeze |
| Large diffs | No blocking UI; bounded memory; lazy load/cancel |
| Exit | No unnecessary residual background process |

Benchmark method:
1. Choose a Windows machine and record hardware, OS, GPU driver, Git/Fork/GitVee versions, build mode, display refresh rate, and test settings.
2. Use deterministic synthetic/small/medium/large test repositories and at least one representative non-sensitive repo. Include merges, multiple refs, shallow clone/worktrees, and large files; never upload workplace/private data.
3. Compare equivalent scenarios in release builds: cold launch, warmed idle, repo open, sustained graph scroll, file/commit diff, and conflict-editor opening. Keep avatar/network inputs and caches comparable.
4. Count all related processes; report idle and peak working set/private bytes, CPU, GPU memory where available, startup latency, graph frame time, and operation latency. Record methodology, raw measurements, repeats/median and limitations.
5. Start with a minimal GPUI window, then prototype virtualized graph + representative author avatars and a diff-like viewport with synthetic data. Measure before feature implementation. If results miss goals substantially, profile and optimize; compare a narrowly scoped alternative native renderer/framework only with owner approval.
6. Create/update a performance baseline document and repeat benchmarks after major changes. A cloud runner is useful for build verification and regression tests, not a substitute for an interactive Windows baseline.

## 7. Roadmap and phase gates

### Phase 0 — Foundations and performance spike
- Verify existing repo, Apache-2.0 license, Codex environment, branch/PR workflow and GitHub permissions.
- Convert this handoff into project docs and concise root AGENTS.md. Preserve approved decisions; mark hypotheses/open points.
- Define acceptance criteria and backlog; create small GitHub issues/labels/milestones, no unnecessary artifacts. Verify repository-level rebase-only integration, automatic head-branch deletion, protected main, and owner-review settings; document any same-identity approval limitations.
- Establish Rust toolchain, GPUI compatibility, minimal desktop scaffold, pinned dependencies, CI checks and Windows build artifact.
- Implement and benchmark the synthetic graph/diff performance prototype. Agree on a baseline; make a go/no-go decision before designing the full application.
- Exit: planning/quality gates established, Windows build runs, benchmark method documented and native approach validated (or a documented blocker/decision).

### Phase 1 — Repository explorer (read-only)
- Original main workspace, settings, repository open/tabs; read-only Git adapter.
- Branch/remotes/tags/stashes/worktree lists, commit DAG, signature avatar graph, commit detail and file history/diff preview.
- Real Git fixture tests and responsive rendering.
- Exit: safely opens and explores local repositories; topology and large history tests pass.

### Phase 2 — Daily Git operations
- Working directory and staging workflows; commit/amend, branch/checkout, fetch/pull/push, remotes, stash, tags, merge/cherry-pick/revert where safe.
- Progress, operation-state/error UI and recovery where appropriate.
- Exit: handles ordinary daily Git tasks on disposable repos; mutations and recovery have integration tests, destructive actions are guarded.

### Phase 3 — Advanced diff and conflict editor
- Unified/side-by-side syntax-aware diffs, hunk/line staging, efficient large diff behavior.
- Three-panel conflict resolver with editable result, actual stage/branch context, conflict navigation, save/stage workflow and external merge tool.
- Exit: tested normal and edge-case conflicts, including rebase-related labeling, no silent data loss.

### Phase 4 — Advanced Git workflows
- Interactive rebase UI and controlled Git sequencing, preview/confirm/recover flows.
- Full worktree management, reflog, stashes, submodules and advanced operations.
- Exit: representative advanced workflows complete from UI with safe cancellation, tests and documented limitations.

### Phase 5 — Stable release and follow-on platforms
- Profile and optimize across full application; compare against Fork.
- Windows installer/portable packaging, release workflow, dependency notices, user-facing docs, accessibility, resilience and update strategy.
- macOS/Linux support only after Windows behavior and resource baseline are stable.
- Exit: release candidate with reproducible artifacts, performance results and documented supported features.

MVP means an incrementally usable read-only explorer and core daily operations. Full GitKraken replacement is a longer-term goal; don't claim feature parity or rush conflict/rebase safety into the first PR.

## 8. Codex operating rules

The owner works from a phone; keep updates concise, reviewable and step-by-step. Do not ask the owner to manually type long code or perform unnecessary PC setup. If manual Windows testing is needed, supply a specific artifact and small test checklist.

- **Language rule:** Use Indonesian for all conversation with the owner, including explanations, questions, recommendations, progress updates and handoffs. Use English for all work products, including source code, identifiers, comments, tests, project documentation, GitHub issues, PRs, commit messages, changelogs, release notes, and technical reports. Apply this consistently across future tasks and include it in root AGENTS.md.
- **Model and reasoning-effort checkpoint (mandatory):** Before beginning each new actionable step that requires Codex to perform work (including investigation, implementation, documentation, testing, or GitHub changes), recommend the most suitable available model and reasoning effort, with a short Indonesian explanation of why it fits the task and its complexity. Present the next action, intended scope, recommended model, recommended effort, and expected output/acceptance criteria. Ask the owner to confirm the step and select or apply the recommended configuration before executing. If the model or effort options are not known, ask the owner which options are visible rather than inventing them; offer a supported alternative when necessary. Do not claim to have switched models or reasoning effort unless verified. Repeat this checkpoint before moving to the next distinct work step or a materially changed scope, but not before every individual command within an already approved step.
- Before executing an approved task: inspect current repository and relevant existing docs/issues; confirm scope and assumptions. Do not invent repo state, test results, benchmark values or capabilities.
- During work: use a dedicated branch. Keep changes scoped and avoid unrelated cleanup. Follow any existing repository instructions.
- After work: run applicable cargo fmt --check, clippy, tests, build and any task-specific checks. Distinguish passed, failed and not run; do not claim a GUI test was performed if only a build succeeded. Keep Windows runtime/manual verification explicit.
- Create a PR with English title/body, linked issue (e.g. Closes #N when appropriate), summary, screenshots/artifacts for UI changes when legitimately available, test evidence, risks/limitations, and instructions for user review.
- **Rebase-only integration:** Integrate topic branches through GitHub's Rebase and merge method only. Disable merge commits and squash merging at repository level; keep main linear and require PRs. Rebase topic branches when needed, resolve conflicts explicitly, and use force-with-lease only for a topic branch when authorized. Do not force-push main. Rebase-and-merge preserves individual commit messages/trailers but changes commit SHAs.
- **Owner approval:** All PRs require the explicit approval of @lutfim22, except PRs genuinely created by the owner without delegation. Use .github/CODEOWNERS with the owner assigned to all paths and require code owner review. GitHub does not allow a PR author to formally approve their own PR. If an agent creates a PR via the owner's GitHub identity, it can appear as owner-authored; this does not waive the human review requirement for AI-assisted changes. For such PRs, the owner must review and manually authorize/perform the merge. If an owner-only bypass is configured, use its pull-request-only mode solely for legitimate self-authored PRs and explicitly reviewed same-identity agent PRs; native bypass permissions are actor-based, not conditional on the PR author. Do not grant bypass to agents, collaborators or generic write roles. A separate bot identity plus an independent required policy check may be evaluated for stricter enforcement; do not claim GitHub can distinguish human/agent activity performed with the same account.
- **Branch cleanup:** Enable automatic deletion of head branches after PR integration. Do not remove protected or unmerged branches. Fork branches can be deleted automatically only under GitHub's applicable fork settings and permissions.
- **AI commit attribution:** Every commit materially assisted by AI (including documentation, tests, configuration and code) must end with the appropriate valid Git Co-authored-by trailer, preceded by a blank line. Follow the owner-approved model-based conventions used in OpsReplay: OpenAI GPT/Codex models use \`Co-authored-by: Codex <codex@openai.com>\`; Anthropic Claude models use the actual model name, e.g. \`Co-authored-by: Claude Sonnet 5.5 <noreply@anthropic.com>\`. These are owner-selected attribution conventions, not verified official provider identities. For mixed-model contributions, include applicable trailers for each materially contributing model; preserve any legitimate agent-added trailers. If the actual model is unknown or has no approved convention, ask the owner rather than inventing an identity. Verify trailers in commit messages before opening/updating a PR, and preserve them through rebase. Do not rewrite previously pushed history solely to add attribution without explicit owner approval. Carry these rules into AGENTS.md.
- Never merge PRs or push directly to main without the owner's instruction; only the owner should perform any owner-only bypass. Do not create external accounts, publish releases, spend paid credits, expose secrets, or change repository permissions/settings without approval.
- Configure protected main and require CI checks when workflows are established; keep CI enforcement independent of any review-only owner bypass where possible. Track actual enforcement separately from documented policy.
- Review dependency additions for necessity, maintenance, compatibility, license and security; keep lockfiles checked in for reproducibility. Apache-2.0 project licensing does not waive third-party license/notice obligations.
- Do not copy proprietary UI, assets, or third-party code without appropriate rights/attribution. Use synthetic or authorized fixtures.
- No production AI, telemetry, mandatory cloud account, unnecessary WebView runtime, or undisclosed network requests.
- Maintain living docs and update decisions/benchmarks as evidence changes. Ask before changing a locked decision.

## 9. Current state and the immediate next Codex task

Verified via GitHub as of the handoff: public repository lutfim22/gitvee, default branch main, README, Rust .gitignore, Apache-2.0 LICENSE. No AGENTS.md or prior handoff doc was found on main at the time of inspection. The owner reports a Codex environment has been created; environment runtime/toolchain setup has not yet been independently validated. This handoff is documentation only, not a bootstrapped implementation.

**Next task: Phase 0 / Foundation planning (no production source code yet).**

1. Read this handoff and inspect the repo status/default branch and the current Codex environment. Verify the environment has checkout/build/test capabilities or identify what is missing.
2. Produce a concise project foundation plan; create or propose root AGENTS.md, focused project docs and a backlog organized by phases without losing the two signature UI requirements.
3. Identify the smallest first technical spike: GPUI native Windows build + synthetic virtualized graph with avatar nodes and a diff-like viewport. Define benchmark fixture/methodology against Fork and Windows smoke-test checklist; do not start implementing the full application.
4. Present proposed work in order, with a small first implementation issue and clear acceptance criteria. Ask the owner to approve any unresolved decisions. Keep this phase planning-only until the owner approves the next implementation task.
5. Use one docs-only PR for this step if further files are required. Do not merge automatically.

Owner-facing language: Indonesian, concise, step-by-step. All technical work products: English. Before each new actionable work step, use the mandatory model/effort recommendation checkpoint above and wait for owner confirmation. Carry these rules into root AGENTS.md.

The canonical record of product requirements is repository documentation, not an assumption that a new Codex chat automatically inherits prior conversations.
