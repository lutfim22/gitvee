# Windows x64 GPUI spike

The Phase 0 spike builds a resizable native GPUI window (issue #3) and renders a synthetic commit graph (issue #6) and a unified diff viewport. Both use local fixtures. The Phase 1 explorer uses the same views for local repositories. The Windows artifact retains the built-in fixtures for performance comparisons.

## Build from source

Use Windows 11 x64 with a graphics driver that supports Direct3D 11. Install Rustup and Visual Studio Build Tools with the Desktop development with C++ workload, including the x64 MSVC compiler and Windows SDK. GPUI uses the SDK resource compiler and the `fxc.exe` shader compiler.

Run the following commands from the repository root in PowerShell. Rustup reads the compiler and component pins from `rust-toolchain.toml`.

```powershell
rustup target add x86_64-pc-windows-msvc
cargo fmt --all --check
cargo clippy --locked --target x86_64-pc-windows-msvc --all-targets -- -D warnings
cargo test --locked --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\gitvee.exe
```

## Test the CI artifact

1. Download `gitvee-windows-x64-spike` from a successful **Windows x64** workflow run and record its commit.
2. Extract the ZIP. Open `target/x86_64-pc-windows-msvc/release/gitvee.exe` on Windows 11 x64.
3. Confirm that the GitVee window opens and **Commit history** shows **100,000 commits**. Look at **Merge history layout improvements** near the top. It should use a junction dot. Trace the side path from that dot horizontally and then up through a rounded corner to the author circles above. Scroll until the longer side path rejoins the main lane and confirm it stays visible between rows. Resize the window and confirm text stays inside its column and graph edges stay aligned with the author circles.
4. Drag the scrollbar thumb to the bottom and check that the last row is visible. Press Home and End with the graph focused, then Page Up and Page Down. Check that the thumb follows wheel and keyboard input and that the clipped branch remains connected during scrolling.
5. Select a commit in the synthetic graph and click **src/viewport.toml** in **Changed files**. Check that the red removal has an **Old** number only, the green addition has a **New** number only, and the next context row has both. Scroll, press End, and confirm that the last source line is 90,000 on both sides. Confirm the patch takes the place of the graph and reference pane while Changed files stays visible. Switch files from that pane. Use **Back to history** to check that the graph keeps its selected row and position. Resize the file pane and graph columns, and confirm the headers, gutters, and row contents stay aligned.
6. Close the window. Check Task Manager or run `Get-Process gitvee -ErrorAction SilentlyContinue` in PowerShell. A successful exit leaves no GitVee process.
7. Record the Windows build, GPU, driver, and any startup or rendering errors in the issue linked by the artifact's pull request.

The automated checks cover window options, diff line numbering, and pure graph layout, including a viewport with an edge whose endpoints are outside the visible rows. An interactive launch, scroll and resize are separate checks. If a release executable fails before showing a window, run a debug build from a terminal with `cargo run --locked --target x86_64-pc-windows-msvc` to collect startup diagnostics.

## Graph data and viewport

The fixture repeats a pair of branches in blocks of 48 commits. A short path rejoins at a merge commit near the top of each block. A longer path spans more than 30 rows, so it crosses a typical viewport. The oldest row ends at a synthetic history boundary. The fixture generator and layout run once on the background executor. The layout stores row-local segments, including vertical lines through rows whose commit belongs to another lane. GPUI's uniform list builds only the rows it requests for measurement and display, and clips their rendering to the viewport.

The scrollbar and keyboard navigation share the list's scroll offset. Dragging keeps the original grab point on the thumb. Clicking the track pages in that direction. Use Up or Down to move one row and Page Up or Page Down to move approximately one viewport. Home and End jump to the start and end. A compact junction dot identifies commits with multiple parents. Paths that share a first parent keep their separate lanes until the shared parent's row. From that row, the side path runs horizontally and rounds upward toward newer commits. Ordinary commits retain circular author initials.

This spike stores the fixture and computed segments in memory. It accepts child-before-parent data and models missing parents as local boundaries. The local graph starts with a bounded view from HEAD. **Load more** lays out an expanded prefix of the same revision so parent edges are recomputed consistently. A successful smoke test provides functional evidence. Use the [benchmark protocol](WINDOWS_BENCHMARK.md) for resource and responsiveness measurements.

## Test opening a local repository

1. Install Git for Windows and confirm that `git --version` works in PowerShell. If you just changed PATH, start GitVee again from a session with the updated PATH.
2. In GitVee, click **Open Repository**. Select a disposable repository or a folder inside it. The toolbar should show the repository root and current branch. An empty repository shows **No commits yet**. A detached checkout shows **Detached HEAD** and a short commit ID.
3. Compare the newest hash and a merge with `git log --topo-order --oneline -20` in the same worktree. Check the **Local branches** group and **Current** label. Select a ref to reveal its tip. If the tip is outside the loaded graph, use **View … history** to explore from that tip, then **Back to HEAD**.
4. Select a commit and open a changed file. Verify the author, timestamp, hash, parents, unified diff, and **File history**. For a merge, switch the parent and confirm the changed files reflect that comparison. Try a root commit and a binary or renamed file.
5. Open a second repository, then switch back to the first repository's tab. Check that selection and scroll context return. Try canceling the picker and opening a folder outside a repository. The active workspace should stay visible.
6. Test an empty repository, detached HEAD, and a linked worktree. Confirm that the checkout label and reference groups describe the selected worktree. **Load more** is available when the history extends past the first 500 commits, up to the 8,000-row preview limit.
7. Resize and collapse both side panes, then restart GitVee to check that the desktop layout persists. On exit, check that the GitVee process ends. Reopen a worktree after external changes to refresh its snapshot.

## Diff data and viewport

Select a commit in the built-in graph and open the example configuration file for a synthetic unified diff with 100,000 display rows. Each block contains eight context lines and a removal/addition pair. A pure line model calculates both source line numbers from the requested index. GPUI measures a row and builds elements for the visible range, so the fixture needs no preallocated row collection. The diff and graph use separate scroll handles with the same wheel, scrollbar, and keyboard behavior. The diff viewport uses fixed-height, unwrapped rows.

Use this fixture to measure rendering and input behavior. It excludes Git reads, diff computation, syntax highlighting, and interactive editing. The history model remains loaded when **Diff** is selected, so process memory includes both surfaces.

## Dependency selection

- Rust 1.100.1 is the patch release in the compiler series used by GPUI 0.3.0 upstream. Pin the compiler in `rust-toolchain.toml` and use the same version for the spike and its artifact.
- GPUI 0.3.0 supplies the view and window API. GPUI Platform 0.3.0 selects its native Windows backend and Direct3D 11 renderer. Both are published by the upstream GPUI project under Apache-2.0. The spike disables their top-level default feature sets and uses the Windows backend and manifest enabled by the target-specific dependency.
- GPUI is pre-1.0 and has a broad transitive dependency graph. Keep the exact direct versions and checked-in lockfile, and recheck Windows build and runtime behavior after upgrades. The workflow includes Windows-target dependency notices generated by cargo-about. Review transitive license and advisory results again before distributing a release.
- The RustSec snapshot at `9e00ea5` reported no known vulnerabilities for the Windows x64 audit. It flagged two unmaintained transitive crates, `paste` 1.0.15 and `ttf-parser` 0.25.1. Reassess these before selecting GPUI for production.
- The workflow pins the GitHub-maintained checkout and artifact actions to release commit SHAs. The job receives read-only repository access and omits persisted checkout credentials.
