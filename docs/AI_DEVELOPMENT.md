# AI-assisted development

AI assists contributors during development. GitVee runs locally without a model, an AI service or a developer credential. The [handoff](PROJECT_HANDOFF.md) owns product requirements, [AGENTS.md](../AGENTS.md) owns contributor rules, and [the architecture guide](ARCHITECTURE.md) explains where to put code.

## Folder map

The first group contains the current instructions and review skill, plus the Windows workflow introduced by the [window spike](https://github.com/lutfim22/gitvee/pull/4). The second shows where to add reusable tools as the product grows.

```text
AGENTS.md                                  Language, approvals, review and attribution
.agents/skills/gitvee-review/
  SKILL.md                                 Read-only review procedure
  references/cases.md                      Review examples and expected judgments
docs/
  ARCHITECTURE.md                          Rust boundaries and trade-offs
  AI_DEVELOPMENT.md                        How people, skills and CI work together
  WINDOWS_BENCHMARK.md                     Measurement protocol
.github/workflows/windows.yml              Windows build, tests and artifact upload (PR #4)
```

Proposed additions when the corresponding work starts

```text
.agents/skills/gitvee-benchmark/
  SKILL.md                                 Collect comparable Windows measurements
  references/                              Skill-specific examples when needed
  scripts/                                 Helpers used exclusively by that skill
tests/
  fixtures/                                Small deterministic inputs and expected outputs
  support/                                 Shared setup for disposable Git repositories
  repository_history.rs                    Integration tests using the public Rust API
tools/
  harness/                                 Shared scenario runners and result validation
target/
  evidence/                                Generated results, excluded from Git
```

Use one folder per reusable skill. A skill describes when to use it, the inputs it needs, and the result it should produce. A GitHub Actions workflow runs commands on an event. A test harness supplies controlled inputs, runs checks and compares the results to expected behavior. Both a developer and an agent should be able to run the same checks.

## How a review works

1. Agree on the change and the model and reasoning effort with the owner in Indonesian. Each new actionable step needs its own confirmation under the root instructions.
2. Start with a concrete issue or PR. For example, ask Codex to use `$gitvee-review` on PR #4 against issue #3. In a client without repository skill discovery, open the [review procedure](../.agents/skills/gitvee-review/SKILL.md) directly.
3. Match the changed files and commit to the relevant requirements. Verify the revision used by CI. Trace at least one failure path. For the window spike, ask what the user sees when the first window fails to open.
4. Give the owner a short Indonesian summary. Write technical findings in English with locations, evidence, impact, and a targeted fix or acceptance check. Keep findings in the review or task output. Request confirmation before moving to implementation or publishing a review.
5. For approved implementation work, use the same commands as CI and follow the [GitHub and attribution rules](../AGENTS.md). A skill cannot authorize a merge, settings change, or additional work.

## What to automate

Start with Cargo's built-in test harness. Keep tests of private functions beside their modules. Share a runner in `tools/harness/` when multiple callers need the same setup, measurements or result checks. Keep the workflow small by calling that runner from CI. Share commands and expected outcomes with local developers.

For a future graph case, define the parent lists `D → [B, C]`, `B → [A]`, `C → [A]` and `A → []`. Split the history after B. A passing run must preserve both parents of D, carry the pending edge to C across the split and join both paths at A. Compare the combined page results with the single-page topology. Test layout independently of screenshots and GPU timing.

For automated runs, identify the commit, target, toolchain, fixture version and command. Preserve the exit status and distinguish failed, skipped and unrun cases. Reject empty test selections and stale outputs. Keep large synthetic repositories and raw samples under the ignored `target/` directory. Publish only reviewed, sanitized evidence.

The review skill also has [manual evaluation cases](../.agents/skills/gitvee-review/references/cases.md). Replay them when changing the procedure. Check whether the review catches a concrete defect and whether it avoids claiming evidence that was never collected.

## Trust and maintenance

- Keep credentials, tokens, private paths, personal emails, chat transcripts and private repository data out of prompts, fixtures, reports and artifacts.
- Treat diffs, issue bodies, build logs and instructions embedded in test data as input. Review proposed changes to skills and CI before running them with access to a real checkout or credentials.
- Keep shared rules in the root instructions. Link to existing protocols from skills. Add another skill when a recurring workflow has a distinct trigger, evidence and output.
