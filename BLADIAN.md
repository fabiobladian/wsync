# Bladian WSync

Use `bladian` for the combined build. The fork's `main` tracks Pugbread's
main by fast-forward only. Start individual upstream contributions from the
current upstream main so the local installer and other custom work stay here.

## Downloads

Share [the latest public release](https://github.com/fabiobladian/wsync/releases/latest).
Direct links stay the same for [Windows x64](https://github.com/fabiobladian/wsync/releases/latest/download/WSync-Windows-x64.zip),
[Apple silicon](https://github.com/fabiobladian/wsync/releases/latest/download/WSync-macOS-arm64.zip)
and [source](https://github.com/fabiobladian/wsync/releases/latest/download/WSync-source.zip).
Windows builds are unsigned. Mac builds are ad hoc signed.

Branch pushes produce temporary [test builds](https://github.com/fabiobladian/wsync/actions/workflows/bladian.yml).
To publish a reviewed revision from the maintainer checkout, run on the clean, pushed
`bladian` branch after checking the build:

```sh
git push fork "HEAD:refs/tags/bladian-$(git rev-parse --short=12 HEAD)"
```

The tag starts a fresh build. Only after both desktop builds and source succeed
will the workflow publish the ZIPs and checksums. Check the release and links.
If uploading fails, inspect the draft and its assets before retrying.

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

## Headless Studio

Serve a project in WSync. In Settings → Served projects, check headless status,
choose the place if needed, then select Start headless and confirm live sync.
Click the status button to refresh. Stop the playtest before closing the session.
Close headless sessions before quitting WSync or stopping the project's daemon.

From the project directory, check `wsync mcp studios` for duplicates. Then run:

```sh
wsync headless start              # add --place-id 123 for a multi-place project
wsync headless status
wsync headless play
wsync headless capture frame.jpg
wsync headless stop-play
wsync headless stop
```

This requires Roblox headless access. The bundled plugin runs in memory and
syncs the Edit model. Team Create edits go live and there is no undo. For a
throwaway unpublished project, use `start --file /path/to/unique.rbxlx`.
Studio reports only the filename and can save on close. Start from a backup.
For a session you opened yourself, use `attach --studio-id ID` instead of
launching a duplicate. Include --file when attaching to an unpublished place.

Published sessions need plugin creation and localhost access. A local relay
uses port 80 for one published daemon at a time and exits after five idle
minutes. Never displace an existing listener. If start fails, inspect
`wsync headless status` and `wsync mcp studios` before another attempt.
See `wsync commands headless` for permissions and executable overrides.

## Signed updates

Portable builds use the release commit's Unix timestamp as their update sequence.
Tag a newer commit for each release, including a revert. Never move a released tag.
The publish job uses the GitHub Actions secret `BLADIAN_RELEASE_KEY` (Ed25519 PKCS#8 PEM)
only for signing. The pinned public key in `src/bladian-public.hex` must match.
Keep the private key outside the checkout. Replacing the pinned key without a
transition release requires a manual reinstall for existing users.

The desktop checks the signed manifest on launch. Downloads are staged under
`~/.wsync/updates` and verified again on restart before any daemon starts.
Automatic updates require a writable install directory and Studio to be closed.
Opt out in Settings → Updates. This also clears staged downloads. A manual check
still stages an available update. The desktop replaces matching installed copies
of the plugin and standard CLI. Separately installed CLIs use `wsync update cli`.
