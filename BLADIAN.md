# Bladian WSync

Use `bladian` for the combined build. The fork's `main` tracks Pugbread's
main by fast-forward only. Start individual upstream contributions from the
current upstream main so the local installer and other custom work stay here.

## Downloads

Open [Bladian builds](https://github.com/fabiobladian/wsync/actions/workflows/bladian.yml)
and choose a successful push on this branch. Download the source ZIP for edits,
or the Apple Silicon or Windows x64 ZIP to run it. These are unsigned Windows
and ad hoc signed Mac builds. GitHub Actions artifacts expire according to
repository retention settings. They are separate from Pugbread's releases.

## Integrating upstream

In the maintainer checkout, `origin` is Pugbread/wsync and `fork` is
fabiobladian/wsync. Check remote names first in other checkouts.

1. Fetch both remotes. Fast-forward the fork mirror with
   `git push fork refs/remotes/origin/main:refs/heads/main`. Never force it.
2. On a clean `bladian`, merge `origin/main`. Keep place identity checks,
   source recovery, MCP controls and automatic serving for listed places.
3. Build the bootstrap CLI with `cargo build --locked --bin wsync`. Use Node 22
   and Wally 0.3.2 to run `node plugin/scripts/build.mjs`. When plugin inputs
   change, commit the generated BuildId module and regenerate the plugin
   manifest from a clean source commit. Verify with
   `node plugin/scripts/build.mjs --check`.
4. Run engine and desktop tests, `node scripts/check-plugin-syncback.mjs --require-luau`
   and `node scripts/check-studio-mcp.mjs` (Unix with Luau). Push the reviewed
   branch with `git push fork bladian`. Check the build run before distributing.

## Building locally

Use stable Rust and Tauri platform prerequisites. On Windows use the native
x64 MSVC toolchain and WebView2. Build the bootstrap CLI and plugin as above.
Run `python scripts/package-bladian.py` with Python 3 on the native platform
to create the ZIP under `target/bladian`. It does not install or restart WSync.
