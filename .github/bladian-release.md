Bladian's WSync fork includes Studio MCP controls, multi-place discovery and headless Studio support. This is a community build separate from Pugbread's releases.

### Install

- **Windows x64** — Extract the entire `WSync-Windows-x64.zip` folder and run `wsync-desktop.exe`. Requires Edge WebView2. The Windows binaries are unsigned.
- **Mac with Apple silicon** — Extract `WSync-macOS-arm64.zip` and copy `WSync.app` to Applications. The app is ad hoc signed and has no Apple notarization.
- **Developers** — Use `WSync-source.zip` to modify or build from source. SHA-256 checksums for all three ZIPs are in `SHA256SUMS.txt`.

Save your work and quit the previous WSync before replacing it. Open WSync, choose **Install Plugin**, then reopen Studio. Put the CLI folder on PATH to use `wsync` in a terminal.

Headless sessions require Roblox headless access. In **Settings → Served projects**, choose **Start headless**. Team Create changes sync live and have no undo. Stop the playtest and close the headless session before quitting WSync.
