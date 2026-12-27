# Drift

Drift is a portable Windows 11 x64 desktop bar based on [Smooth v0.5.0](https://github.com/fursonek/smooth/tree/42bcc18a8b64c7e0c5b82c5d0191aff53a04daea). It adds a Desktop tile to Alt+Tab, keeps personal data features opt-in and omits automatic updates.

Use the `drift` branch for this fork. The `main` branch contains the original Smooth code from the time of the fork.

Modified December 25–27, 2026. Smooth contributors retain their copyright. See LICENSE for GPL-3.0 and individual crate folders for additional notices.

## First run

Open drift.exe as your normal Windows user. The setup screen leaves the Windows taskbar, shortcuts and startup unchanged unless you opt in. Reopen the executable to access settings. To exit, choose Settings → About → Quit. Turn off Start with Windows before moving or removing the program if you enabled it.

When Drift handles Alt+Tab, Desktop is the last tile. From an app, press Alt+Shift+Tab and release Alt to show the desktop across monitors. Press Win+D immediately afterward to restore the group, or Alt+Tab to return to the first app. During games that take over the keyboard, Windows handles Alt+Tab.

From PowerShell in the portable folder, use these commands if needed.

- `./drift.exe --try` keeps Windows in charge of its taskbar and shortcuts for that session, even if you saved different settings. Quit any running copy first.
- `./drift.exe --quit` closes the running copy.
- `./drift.exe --restore` restores a hidden taskbar after a problem. Quit Drift first.

With **Step aside for games** on, Drift hides the bar during fullscreen games. In a borderless game, tap **Win** to show the bar and Start on the game's monitor, then tap **Win** again to return to the game. This follows **Settings → Shortcuts → Windows key**. Enabled screenshot shortcuts also work in borderless games. Windows handles Alt+Tab and other shortcuts. When Windows reports exclusive Direct3D fullscreen, Drift releases the keyboard entirely.

## Screenshots

Go to **Settings → Shortcuts → Screenshot**. Use **Try it** or turn on **Override Print Screen and Win+Shift+S** to freeze every connected display with either shortcut. This works even when the separate **Windows key** toggle is off. Modified Print Screen shortcuts keep their existing behavior. Turning the override off releases both shortcuts immediately. Drift does not change Windows or OneDrive settings.

- Drag a box to copy, or annotate first. Right-click or press **S** to return to Select, then drag and release. Press **Enter** to copy all screens. **Esc** discards the capture.
- Use **P** for the pen, **A** for arrows, **R** for boxes, **O** for ovals, **T** for text and **N** for numbered steps. Click to start a label and press Enter to finish typing.
- The editor stores marks as separate objects until you copy. Select **Move** (**V**) and drag an object, or **Ctrl+drag** from any tool. **Delete** removes the selected object. Moving a blur or redaction reveals the original pixels and applies the effect at its destination.
- Use **H** for highlight, **B** for blur, **M** for pixelation and **X** for solid redaction. Use solid redaction to conceal sensitive information. Blur and pixelation can leave details visible.
- Press **1–7** for colors, click the width button to change size and use **Ctrl+Z** or **Ctrl+Y** to undo or redo. **Tab** hides or shows the toolbar. Hover over a tool for its shortcut. The editor follows Drift’s theme, accent, size and motion settings.
- **Also save PNG** or **Ctrl+S** opens a Save As dialog after the next capture. By default the selection goes to the clipboard. Clipboard history, if enabled, can retain it.
- A six-second thumbnail confirms a successful copy. Turn off **Screenshot sound** in **Settings → Shortcuts** to mute the shutter. Click the thumbnail to view that capture in memory, even if the clipboard changes. Scroll or use **−** and **+** to zoom, drag to pan, and click the zoom level or right-click to reset. Choose **Save PNG** or press **Ctrl+S** to save, or **Esc** to close.

## Privacy and differences from Smooth

- This build omits the HTTP client, update checks, downloaded executables, Claude status-line commands and installer. Weather, remote calendars, GitHub contributions and remote AI feeds are unavailable. Only the development checkout uses Git to review Smooth updates.
- Searches or links you choose to open can launch your browser or other apps. Windows and those apps use their own network settings. Drift still reads desktop state such as running apps, media and device status for the bar.
- Clipboard history, notification access, login code detection, screenshot prompts, recent files, T3 Code and Codex integrations start off. Screen time is recorded only with its widget on the bar. Clipboard history can save images even with screenshot prompts off.
- Settings and saved items live in %LOCALAPPDATA%\Drift. Optional local history is unencrypted. Disabling a feature does not erase past entries. Keep the folder private. DRIFT_HOME overrides it for portable profiles.
- This is an unsigned personal build. Keep Windows protections enabled. Applying upstream fixes requires reviewing the source changes and rebuilding.

## Reviewing Smooth updates

In the original Drift checkout, run `git smooth-updates` to fetch [Smooth](https://github.com/fursonek/smooth) and list candidate commits. This leaves the working tree and running app unchanged. The local `upstream` remote blocks pushes and is excluded from `git fetch --all`. Release tags appear under `smooth/v*`.

The alias and remote are local Git settings. In a fresh clone, set up the read-only link once.

~~~powershell
git remote add -t main --no-tags upstream https://github.com/fursonek/smooth.git
git remote set-url --push upstream disabled://upstream
git config --local protocol.disabled.allow never
git config --local remote.upstream.skipFetchAll true
git config --local --add remote.upstream.fetch 'refs/tags/v*:refs/tags/smooth/v*'
git config --local alias.smooth-updates '!git fetch upstream && git log --cherry-pick --right-only --no-merges --oneline HEAD...upstream/main'
~~~

Run `git smooth-updates` when you want to check for changes. It runs these commands.

~~~powershell
git fetch upstream
git log --cherry-pick --right-only --no-merges --oneline HEAD...upstream/main
~~~

Inspect a candidate with `git show <commit>`. Check related changes, dependencies and privacy defaults. To try an approved change, start a review branch from a clean Drift checkout and use `git cherry-pick -x <commit>`. Use `git cherry-pick --abort` to cancel a conflict. Run the checks below and test the affected behavior before merging the review branch.

## Local development

The original manuals, design notes and changelog describe upstream Smooth. Use this file for Drift. The executable and profile are named Drift. Internal Rust package names retain their upstream names.

Use Rust stable for x86_64-pc-windows-msvc with Visual Studio C++ tools and the Windows SDK. Run the following from the local checkout. Cargo fetch is needed only on an uncached machine.

~~~powershell
cargo fetch --locked
cargo audit
cargo fmt --all --check
cargo clippy --workspace --all-targets --frozen -- -D warnings
cargo test --workspace --frozen
cargo build --release --frozen -p smooth-shell
~~~

The result is target/release/drift.exe. Keep default features for the offline edition. Enabling the optional smooth-platform/online-feeds feature or building with all features includes an HTTP client. Scan each release with Defender. For offscreen UI checks use one process per view, for example `./target/release/drift.exe --render settings-privacy target/privacy.png`. Repeatedly starting the Windows graphics renderer on different threads within a single test process caused an access violation during development.
