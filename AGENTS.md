# GitVee contributor instructions

## Scope and language

- Read [the project handoff](docs/PROJECT_HANDOFF.md) first. It is the primary source of product requirements and approved decisions. See the [Phase 0 plan](docs/PHASE_0.md) for proposed work and exit criteria.
- Use the [architecture guide](docs/ARCHITECTURE.md) to place new code and choose tests. For an approved read-only review, see the [GitVee review skill](.agents/skills/gitvee-review/SKILL.md).
- Use Indonesian for all owner-facing communication. Use English for code, identifiers, comments, tests, documentation, issues, commits, PRs, release notes, and technical reports.
- Before each new actionable step or material scope change, present its scope, expected result, acceptance criteria, recommended available model and reasoning effort, and a brief rationale in Indonesian. Ask the owner to confirm the step and select or apply the configuration. Wait for confirmation. Ask which options are available if unknown. Report model or effort changes only when verified.
- Inspect repository state, relevant docs, and existing issues before acting on an approved step. Keep changes small and use a dedicated branch. Ask before changing an approved product decision. Phase 0 starts with planning. Obtain owner approval before implementing the technical spike or production features.

## GitHub workflow

- Integrate through a PR using GitHub's rebase-and-merge method. Keep `main` linear. Never push implementation directly to `main` or force-push `main`. Use force-with-lease on a topic branch only with owner authorization.
- `@lutfim22` owns review for all paths. All PRs require explicit owner approval except genuinely owner-authored PRs created without delegation. An agent PR opened as `@lutfim22` still requires explicit human review. GitHub prevents authors from formally approving their own PRs, so the owner must review and personally authorize or perform the merge.
- Only the owner may invoke any owner bypass. If configured, use pull-request-only mode for legitimate self-authored PRs and explicitly reviewed same-identity agent PRs. GitHub applies bypass to actors. Keep required CI checks independent of any review bypass where possible and verify enforcement separately from policy.
- Use an English PR title and body. Include scope, the linked issue when applicable, checks and evidence, risks or limitations, and clear review instructions. Include screenshots or build artifacts for UI changes when available. Let GitHub delete merged head branches and preserve protected and unmerged branches.
- Use one closing PR per issue. When a PR meets the issue's acceptance criteria, put `Closes #N` in the PR body and verify GitHub lists the issue as a closing reference. Use a plain reference such as `Refs #N` for partial contributions.
- Get owner approval before modifying repository permissions or settings. Leave merging to the owner unless they explicitly instruct otherwise. Never invoke an owner-only bypass on the owner's behalf.

## AI commit attribution

End every materially AI-assisted commit with the applicable Git co-author trailers, preceded by a blank line. This includes code, tests, documentation, and configuration.

- OpenAI GPT/Codex models use `Co-authored-by: Codex <codex@openai.com>`.
- Anthropic models use the actual model name, for example `Co-authored-by: Claude Sonnet 5.5 <noreply@anthropic.com>`.
- Include all applicable trailers for mixed-model work and preserve legitimate existing trailers. Ask the owner if the model is unknown or has no approved convention. Verify trailers before opening or updating a PR. Preserve them through rebase. Obtain explicit approval before rewriting pushed history solely to fix attribution.

## Engineering and validation

- Target Windows 11 x64 first. Keep Rust domain logic independent of GPUI. Validate GPUI in the performance spike before committing to it for production. Review dependency necessity, compatibility, maintenance, license, and security. Pin the supported Rust toolchain and dependencies after verification and keep the Cargo lockfile checked in.
- Use typed Git CLI operations and argument arrays. Treat repository content and paths as untrusted. Preserve Git security settings, hooks, and credential handling. Keep slow operations off the UI thread. Guard destructive actions and preserve user data.
- Keep local Git functionality offline. Use network access only for explicitly requested remote operations and optional user-enabled integrations. Keep repository data and author identities private by default. The delivered application excludes AI features, default telemetry, required accounts, and embedded browser runtimes.
- Run applicable formatting, lint, test, build, and task-specific checks. Report passed, failed, and unrun checks separately. Verify Windows runtime behavior on Windows. Use synthetic or authorized fixtures and record benchmark conditions and limitations.
