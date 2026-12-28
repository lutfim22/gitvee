# GitVee web preview

The browser preview runs the shared GPUI repository explorer. **Merge demo** includes 128 synthetic commits, selectable reference tips, changed files and a sample unified diff. **Empty demo** exercises empty history and reference groups. The layout adapts to the available browser size and keeps commit selection and scroll context across view changes.

The web entry point uses GPUI's single-threaded browser backend. The browser target uses a fixture selector and excludes native Git processes and file dialogs. The Windows application continues to use its native GPUI backend and the Windows workflow supplies the release executable.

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

1. Compare the build label with the pull request head. Open **Merge demo** in Android Chrome. In portrait, swipe the history and check the curves, merge junctions, and circular author initials.
2. Open **Refs**. Check that `main` is marked **Current**. Expand **Tags** and tap `v0.1.0` to reveal its commit. Try **Back** from the reference view and scroll the graph again. In the graph’s **Refs** column, tap the current branch or **+2** on the first commit to show all three references at its tip.
3. Tap a commit and select `src/viewport.toml` from its changed files. Scroll the diff and open **File history**. Use **Back to diff**, **Back to files**, and **Back**. The selected commit should still be highlighted and the graph should return to its previous scroll position.
4. Rotate to landscape while a commit or diff is open. Selection and the destination should carry over. At 740 logical pixels or wider, confirm that the file list stays at the right of the full-height diff. Switch files directly from that list. With a mouse or keyboard, resize the side panes and history columns. Drag the horizontal divider inside commit details to adjust the metadata height.
5. Switch to **Empty demo** and confirm there are no commits or local branches. Switch back to **Merge demo** to return to the sample graph.

The reference name filter accepts hardware keyboard input. The group list and its references can be explored by touch.

The browser check covers the shared views and fixture behavior. Use the [Windows checklist](WINDOWS_SPIKE.md) separately for platform behavior and the [Windows benchmark protocol](WINDOWS_BENCHMARK.md) for native performance.

## Review the working tree on Android

1. Tap the **WIP** row above HEAD, or open **Changes** from History. The practice checkout starts with one staged file, one unstaged file, and one untracked file.
2. Tap **notes.txt** to inspect its added line. Tap **Files** if the file list is hidden, then **Stage** beside that file. It appears under **Staged**. **Unstage** returns it to **Untracked**.
3. Open **Actions**, choose **Commit**, edit the suggested message, and tap **Confirm Commit**. Only the staged entries disappear. Tap **Back to history** and verify that your commit subject appears above the previous HEAD.
4. Choose **Stash changes** and confirm to reach a clean checkout. Go back to History and check that a **Stash** row now shows the saved changes. Select it to inspect its saved files, then reopen **Changes**. Choose **Merge**, use the suggested fixture branch, and confirm. Test **Abort**, or tap **Simulate resolution** and then **Continue**. The preview retains all changes in memory until reload.

The practice checkout models the interaction flow. Validate hooks, authentication, real refs, the Git index and filesystem effects separately using the Windows executable and a disposable repository.
