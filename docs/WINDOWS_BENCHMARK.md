# Windows performance benchmark proposal

Use this protocol to decide whether native Rust with GPUI meets the Phase 0 objectives in the [project handoff](PROJECT_HANDOFF.md). Agree on the hardware, fixture sizes, scenarios, and numeric acceptance margins with the owner before collecting comparative results.

## Environment and fixtures

- Use one interactive Windows 11 x64 machine for both clients. Record the OS build, CPU, RAM, GPU and driver, display resolution and refresh rate, power mode, application and Git versions, and build configuration. Use release builds and record the GitVee commit and lockfile.
- Use deterministic synthetic small, medium, and large repositories, with a large fixture of at least 100,000 commits. Include stable author identities, merges and multiple refs, branches that diverge and rejoin, plus separate shallow-clone, worktree, and large-diff cases. Record fixture generation inputs and version. Use a representative non-sensitive repository only with authorization.
- Drive the synthetic graph and diff view from equivalent fixture data and use local avatar images and fallback identities. Keep viewport size, network conditions, avatar options, and cache state comparable. Record feature and data-loading differences and compare only equivalent operations.

## Scenarios and measurements

| Scenario | Record |
| --- | --- |
| Cold launch and repository open | Time to first interactive frame and time to usable history. Record cache preparation and separate cold and warm runs. |
| Settled idle | Working set, private bytes, CPU, and GPU memory where available. Include child and helper processes and record the settling and sampling intervals. |
| Sustained graph scroll | Frame-time median and tail latency, peak memory, and responsiveness. Check that rendered rows and edges intersect the viewport and that layout and thumbnail caches have limits. At 60 Hz the frame budget is approximately 16.7 ms. |
| File and commit diff | Time to first usable viewport and peak memory across normal and large diffs. Check that loading and scrolling keep the UI responsive. |
| Conflict editor open and exit | Record conflict-editor opening when both clients expose an equivalent workflow. For Phase 0, measure the diff-like viewport as its own scenario. Check for unexpected residual processes after exit. |

Run a practice pass and at least five recorded trials per comparable scenario. Record tools, scripts or gestures, scenario time boundaries, run order, fixture IDs, samples, medians, and measurement limitations. Use a Windows CI artifact for build verification and the interactive Windows machine for runtime measurements.

## Smoke checklist

1. Download the Windows x64 workflow artifact for the selected commit, extract it, and start GitVee on Windows 11 x64.
2. Confirm the window paints, responds to input and resize, and closes cleanly. Confirm the process exits.
3. When the synthetic view is present, open the planned fixture, scroll the graph, inspect avatar images and offline fallbacks, and scroll a large diff. Record rendering defects, stalls, and GPU or driver errors.
4. Attach the build identity, machine details, outcomes, and any relevant logs or screenshots to the spike PR or benchmark report.

## Decision criteria

- Require a runnable Windows artifact and verified native launch and exit.
- Compare idle memory, idle CPU, cold launch, and repository-open latency against Fork where scenarios are equivalent. Aim for comparable or lower memory, near-zero settled CPU, and comparable or faster launch and open times.
- Verify correct sample ancestry and bounded rendering work on the large fixture. Aim for smooth 60 Hz interaction and record frame-time tails and CPU/GPU peaks.
- Present evidence and obtain the owner's go/no-go decision. If the spike misses an agreed criterion, record the blocker, profile the measured bottleneck, and agree on the follow-up before proceeding. An assessment of a different native framework requires owner approval.
