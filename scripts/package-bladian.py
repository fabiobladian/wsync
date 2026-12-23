"""Build the portable Bladian desktop ZIP on a native Mac or Windows runner."""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import zipfile


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def make_app(root, cli, gui, tauri):
    app = root / "WSync.app"
    contents = app / "Contents"
    resources = contents / "Resources"
    binaries = contents / "MacOS"
    resources.mkdir(parents=True)
    binaries.mkdir()
    config = json.loads((tauri / "tauri.conf.json").read_text())
    plist = dict(CFBundleName="WSync", CFBundleDisplayName="WSync", CFBundlePackageType="APPL",
                 CFBundleExecutable=gui.name, CFBundleIdentifier=config["identifier"],
                 CFBundleVersion=config["version"], CFBundleShortVersionString=config["version"],
                 CFBundleIconFile="WSync.icns", NSHighResolutionCapable=True,
                 LSMinimumSystemVersion=config["bundle"]["macOS"]["minimumSystemVersion"])
    (contents / "Info.plist").write_bytes(plistlib.dumps(plist))
    with tempfile.TemporaryDirectory() as tmp:
        icons = Path(tmp) / "WSync.iconset"
        icons.mkdir()
        for size in (16, 32, 128, 256, 512):
            for scale, suffix in [(1, ""), (2, "@2x")]:
                dim = str(size * scale)
                run("sips", "-z", dim, dim, tauri / "icons/icon.png", "--out",
                    icons / f"icon_{size}x{size}{suffix}.png", stdout=subprocess.DEVNULL)
        run("iconutil", "-c", "icns", icons, "-o", resources / "WSync.icns")
    for item in (cli, gui):
        shutil.copy2(item, binaries)
    for name in ("WSync.rbxm", "WSync.build.json"):
        shutil.copy2(root / name, resources)
    run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--deep", "--strict", app)


def main():
    os.chdir(Path(__file__).resolve().parents[1])
    target = next(s[6:] for s in output("rustc", "-vV").splitlines() if s.startswith("host: "))
    platform = {"aarch64-apple-darwin": "macOS-arm64", "x86_64-pc-windows-msvc": "Windows-x64"}[target]
    suffix = ".exe" if sys.platform == "win32" else ""
    rev = output("git", "rev-parse", "--short=12", "HEAD")
    os.environ["BLADIAN_BUILD"] = output("git", "show", "-s", "--format=%ct", "HEAD")
    dest = Path("target/bladian").resolve()
    dest.mkdir(parents=True, exist_ok=True)
    tauri = Path("desktop/src-tauri")
    cli = Path("target/release/wsync" + suffix).resolve()
    gui = tauri / "target/release" / ("wsync-desktop" + suffix)
    plugin = Path("plugin/WSync.rbxm").read_bytes()
    manifest = json.loads(Path("plugin/WSync.build.json").read_text())
    require(hashlib.sha256(plugin).hexdigest() == manifest["sha256"], "Plugin hash mismatch")
    run("cargo", "build", "--locked", "--release", "--features", "plugin", "--bin", "wsync")
    (tauri / "binaries").mkdir(exist_ok=True)
    shutil.copy2(cli, tauri / "binaries" / f"wsync-{target}{suffix}")
    run("cargo", "build", "--locked", "--release", "--manifest-path", tauri / "Cargo.toml",
        "--features", "tauri/custom-protocol", "--bin", "wsync-desktop")
    with tempfile.TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        # No adjacent plugin or project. Test the actual embedded bytes.
        standalone = scratch / cli.name
        shutil.copy2(cli, standalone)
        run(standalone, "plugin", "install", "embedded.rbxm", cwd=scratch)
        require((scratch / "embedded.rbxm").read_bytes() == plugin, "Embedded plugin mismatch")
        run(standalone, "mcp", "--help", cwd=scratch)
        run(standalone, "headless", "--help", cwd=scratch)
        root = scratch / f"WSync-{platform}-{rev}"
        root.mkdir()
        for item in (cli, "plugin/WSync.rbxm", "plugin/WSync.build.json", "LICENSE.md", "NOTICE"):
            shutil.copy2(item, root)
        if suffix:
            shutil.copy2(gui, root)
            launch = "Extract everything together. Run wsync-desktop.exe with Edge WebView2 Runtime installed."
        else:
            make_app(root, cli, gui, tauri)
            launch = "Copy WSync.app to Applications. This Apple Silicon app is ad hoc signed, not notarized."
        (root / "README.txt").write_text(
            f"Bladian WSync {rev}\n{launch}\nBack up prior installs. Use Install Plugin in the app, "
            "then reopen Studio. Add the CLI folder to PATH for wsync mcp studios. "
            "Set WSYNC_STUDIO_MCP to the Roblox StudioMCP executable if required.\n")
        archive = shutil.make_archive(str(dest / root.name), "zip", scratch, root.name)
        with zipfile.ZipFile(archive) as z:
            require(z.testzip() is None, "Damaged ZIP")
            require(z.read(f"{root.name}/WSync.rbxm") == plugin, "Wrong packaged plugin")
        print(archive)


if __name__ == "__main__":
    main()
