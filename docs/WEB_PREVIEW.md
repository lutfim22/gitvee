# GitVee web preview

The browser preview runs the shared GPUI workspace, history graph, diff view and local branch panel with synthetic fixtures. **Merge demo** shows 128 commits, 200 diff rows and seven local branches. **Empty demo** shows the empty history, diff and branch states. Selecting a different fixture resets the scroll positions. Switching between the History and Diff tabs retains their individual positions.

The web entry point uses GPUI's single-threaded browser backend. The browser target uses a read-only fixture selector and excludes native Git processes and file dialogs. The Windows application continues to use its native GPUI backend and the Windows workflow supplies the release executable.

## Build and serve

Install the pinned Rust toolchain with the `wasm32-unknown-unknown` target, wasm-bindgen CLI 0.2.130, and cargo-about 0.9.3. Run the following from the repository root on a host with a POSIX shell.

```sh
rustup target add wasm32-unknown-unknown --toolchain 1.100.1
./preview/build.sh
python -m http.server 3000 --bind 127.0.0.1 --directory target/web-preview
```

The script accepts a different output directory as its first argument. It writes static HTML, the generated JS and WASM, and license notices. Serve the WASM asset as `application/wasm`. Use an authorized HTTPS preview for Android. GPUI uses WebGPU when it can initialize it and falls back to WebGL2. The preview requires no shared-memory headers.

The embedded IBM Plex Sans and Lilex fonts come from the [pinned GPUI source revision](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9). The build copies their SIL Open Font License notices to the output.

## Vercel pilot

Use a dedicated Vercel project backed by the GitHub repository. Give its GitHub integration access to `lutfim22/gitvee` and expose [system environment variables](https://vercel.com/docs/environment-variables/system-environment-variables) to Preview builds. The repo root is the Vercel root. [Repository configuration](../vercel.json) sets the build command and output directory. The hosted build installs the pinned Rust toolchain and verifies the downloaded tool archives against their published checksums.

Create a Preview deployment for the pilot branch. Its build requires `VERCEL_GIT_COMMIT_SHA`. The top-right label displays the first 12 characters, and the full SHA is in the page's `gitvee-preview-revision` meta tag. Compare it with the PR head. After a new commit lands on the pilot branch, check that a new deployment reports the new SHA and that the prior deployment still reports its original SHA. Use the individual deployment URLs for this comparison.

Use the preview URL in Android Chrome and follow the browser checklist below. Verify access with the intended Vercel account and keep the Windows check required independently. The configuration disables automatic Git deployments from `main` once it is merged. If the initial import uses the default branch, confirm the repository under **Settings → Git**. Push a commit to the pilot branch, then look for its Preview deployment in the PR checks or the Vercel project deployment list.

## Review in a browser

1. Open **Merge demo** in **History** and check that the branches, merge dots and commit text are visible.
2. Swipe the history to scroll. After any fling stops, tap **Back to top** and verify the first commit reappears.
3. Tap **Diff** and check that additions and removals are visible. Scroll and switch tabs to check that they retain independent positions.
4. Tap **Branches**. Check that `main` is marked **Current**. Swipe within the panel to reveal `test/large-repository`. Tap **Branches** again to close the panel.
5. Reopen **Branches**, then select **Empty demo**. Check for **No local branches**. History should show no commits and Diff should show no changes. Select **Merge demo** again and confirm the populated views start at the top.
6. Repeat in portrait and landscape on Android. Record the device, browser version, and any GPU, layout or input problems.

The browser check covers the shared views and fixture behavior. Use the [Windows checklist](WINDOWS_SPIKE.md) separately for platform behavior and the [Windows benchmark protocol](WINDOWS_BENCHMARK.md) for native performance.
