# Windows performance benchmark proposal

Use this protocol to decide whether native Rust with GPUI meets the Phase 0 objectives in the [project handoff](PROJECT_HANDOFF.md). Agree on the hardware, fixture sizes, scenarios, and numeric acceptance margins with the owner before collecting comparative results.

## First pass on the Phase 0 artifact

This pass establishes a GitVee-only baseline for the built-in **History** and **Diff** views. Use the [Windows x64 artifact from PR #10](https://github.com/lutfim22/gitvee/actions/runs/51296805073#artifacts) (commit `401302b`, source tree identical to merged commit `c1ef979`). Both views use 100,000 synthetic rows. No repository setup is required.

1. Extract the ZIP and launch `gitvee.exe` once to confirm it opens. Count this as a practice launch. Use the same window size and display for the timed runs. Close other Git clients and pause unrelated heavy work.
2. Open Task Manager before starting the recorded runs. In **Details**, locate `gitvee.exe` after launch and enable **CPU** and **Memory (active private working set)** in **Select columns**. Keep Task Manager visible beside GitVee if possible. Record the exact memory column if your Windows version uses a different label.
3. Repeat the next three steps five times. Before each run, confirm the previous `gitvee.exe` process has exited. Use the same stopwatch or recording method throughout.
   1. Time from launching the executable until the **History** rows appear and respond to scroll. Record the time in seconds. These are repeat launches on the same Windows session.
   2. Return to the top of **History** and leave it untouched for 30 seconds. Record private working set and three CPU readings five seconds apart. A displayed `0%` is a rounded Task Manager reading. If there are helper processes, record their readings separately.
   3. Scroll **History** for 10 seconds with the mouse wheel, then switch to **Diff**, press Home and scroll it for 10 seconds the same way. Record any stalls or blank rows for each view. Press End in **Diff** to check that the last source line is `90000` on both sides. Close GitVee and confirm it disappears from **Details**.

Report startup and idle memory as medians of the five runs and keep the raw CPU readings. The scroll notes are an interactive check. Record frame times separately if formal 60 Hz verification is needed. Startup includes synthetic graph preparation. Idle memory covers the whole process, including the loaded history when the diff is open.

### Copyable results

```text
Date:
GitVee commit / CI run:
Windows build / CPU / RAM:
GPU / driver / display refresh rate:
Power mode / window size:
Timer method / Task Manager memory column and unit:

Trial | Launch (s) | Idle memory | Idle CPU % (3 reads) | History scroll | Diff scroll | Process exited?
1     |            |             |                      |                |             |
2     |            |             |                      |                |             |
3     |            |             |                      |                |             |
4     |            |             |                      |                |             |
5     |            |             |                      |                |             |

Median launch / median idle memory:
Notes (stalls, anomalies, helper processes):
```

### Recorded synthetic baseline

The owner reported five repeat launches on Windows using the graph and diff spike. The [PR #10 Windows workflow](https://github.com/lutfim22/gitvee/actions/runs/51296805073) was the supplied test build. The executable version was not independently recorded during the trials.

| Trial | Launch (s) | Idle memory (MB) | Idle CPU (%) |
| --- | ---: | ---: | ---: |
| 1 | 2.03 | 59.4 | 0.2 |
| 2 | 2.08 | 59.2 | 0.8 |
| 3 | 1.44 | 59.2 | 0.6 |
| 4 | 1.64 | 59.3 | 0.0 |
| 5 | 1.63 | 59.4 | 0.4 |
| Median | 1.64 | 59.3 | 0.4 |
| Range | 1.44–2.08 | 59.2–59.4 | 0.0–0.8 |

History and diff scrolling were reported smooth across all five trials. The process exited in all five trials.

CPU values represent one reported reading per trial. Memory units are preserved as reported. The exact memory counter, timing tool, Windows build, hardware, driver, refresh rate, and power mode were not reported. Scroll observations are qualitative. Frame times, peak resource use, and a matching Fork run were not measured.

## Phase 0 framework decision

The owner approved continuing with native Rust and GPUI for the Phase 1 repository explorer after reviewing the Windows prototype and the synthetic baseline. Windows CI produced a runnable artifact, and the owner confirmed responsive graph and diff scrolling and clean process exit. The performance goals remain in effect. Measure frame times and compare equivalent local-repository scenarios against Fork once both clients can run them.

## Environment and fixtures

Use the procedure below for the comparative benchmark once both clients can open the same local fixture. Match repository state, history range, diff, avatar settings, and visible viewport. Record the Fork and Git versions. Keep the synthetic baseline separate from those results.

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
