//! Download in the background. Apply on the next launch, before any daemon starts.
use crate::{
    bladian,
    error::{HostError, HostResult},
    plugin_install,
};
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, OnceLock},
};

static UPDATE: Mutex<()> = Mutex::new(());
pub static NOTICE: OnceLock<String> = OnceLock::new();
const PENDING: &str = "pending.bin";

fn home() -> Result<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    Ok(PathBuf::from(std::env::var_os(var).context("No home directory")?).join(".wsync"))
}
fn cache() -> Result<PathBuf> {
    Ok(home()?.join("updates").join(bladian::platform()?))
}
pub fn enabled() -> bool {
    cache().is_ok_and(|dir| matches!(dir.join("disabled").try_exists(), Ok(false)))
}
fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
        _ => Ok(()),
    }
}
#[tauri::command]
pub fn set_auto_updates(enabled: bool) -> HostResult<()> {
    let save = || -> Result<()> {
        let _guard = UPDATE.lock().unwrap();
        let dir = cache()?;
        fs::create_dir_all(&dir)?;
        let marker = dir.join("disabled");
        if enabled {
            remove(&marker)?
        } else {
            fs::write(marker, b"")?;
            remove(&dir.join(PENDING))?;
        }
        Ok(())
    };
    save().map_err(|e| HostError::io(e.to_string()))
}

#[tauri::command]
pub async fn check_updates(manual: bool) -> HostResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || stage(manual))
        .await
        .map_err(|e| HostError::io(e.to_string()))?
        .map_err(|e| HostError::io(format!("{e:#}")))
}

fn stage(manual: bool) -> Result<Option<String>> {
    if !manual && !enabled() {
        return Ok(None);
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let Some((doc, bytes)) = bladian::download(false)? else {
        return Ok(None);
    };
    let release = bladian::verify(&doc)?;
    let dir = cache()?;
    fs::create_dir_all(&dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    temp.write_all(&(doc.len() as u32).to_le_bytes())?;
    temp.write_all(&doc)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    let _guard = UPDATE.lock().unwrap();
    if !manual && !enabled() {
        return Ok(None);
    }
    temp.persist(dir.join(PENDING))?;
    Ok(Some(release.rev))
}

fn studio_closed() -> bool {
    #[cfg(windows)]
    {
        Command::new("tasklist")
            .args(["/NH", "/FO", "CSV"])
            .output()
            .is_ok_and(|o| {
                o.status.success()
                    && !String::from_utf8_lossy(&o.stdout)
                        .to_ascii_lowercase()
                        .contains("robloxstudio")
            })
    }
    #[cfg(not(windows))]
    {
        Command::new("/usr/bin/pgrep")
            .args(["-i", "RobloxStudio"])
            .output()
            .is_ok_and(|o| o.status.code() == Some(1))
    }
}

fn matches_stock(path: &Path, reference: &Path) -> bool {
    !path.is_symlink() && path.is_file() && fs::read(path).is_ok_and(|b| fs::read(reference).is_ok_and(|r| r == b))
}

fn pending(data: &[u8]) -> Result<(bladian::Release, &[u8])> {
    let len = u32::from_le_bytes(data.get(..4).context("Missing update header")?.try_into()?) as usize;
    ensure!(len <= 16384 && data.len() >= 4 + len, "Invalid update header");
    let (doc, zip) = data[4..].split_at(len);
    let release = bladian::verify(doc)?;
    release.check(zip)?;
    Ok((release, zip))
}

fn apply() -> Result<bool> {
    let installed = bladian::BUILD.context("Development build")?.parse::<u64>()?;
    let path = cache()?.join(PENDING);
    if !path.try_exists()? {
        return Ok(false);
    }
    let data = fs::read(&path)?;
    let (release, bytes) = pending(&data)?;
    if release.build <= installed {
        remove(&path)?;
        return Ok(false);
    }
    if !studio_closed() {
        NOTICE
            .set("Update queued. Open WSync after closing Studio to finish installing.".into())
            .ok();
        return Ok(false);
    }
    let exe = std::env::current_exe()?;
    let bin = exe.parent().context("Missing application path")?;
    let app = if cfg!(windows) {
        bin
    } else {
        bin.ancestors().nth(2).context("Missing app bundle")?
    };
    let parent = if cfg!(windows) {
        bin
    } else {
        app.parent().context("Missing Applications directory")?
    };
    let scratch = tempfile::Builder::new().prefix(".wsync-stage-").tempdir_in(parent)?;
    let root = release.extract(bytes, scratch.path())?;
    let old_model = if cfg!(windows) {
        bin.join("WSync.rbxm")
    } else {
        app.join("Contents/Resources/WSync.rbxm")
    };
    let standalone = home()?.join("bin").join(bladian::cli_name());
    let plugin = plugin_install::plugins_dir()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .join("WSync.rbxm");
    let mut files = Vec::new();
    if matches_stock(&standalone, &bin.join(bladian::cli_name())) {
        files.push((root.join(bladian::cli_name()), standalone));
    }
    if matches_stock(&plugin, &old_model) {
        files.push((root.join("WSync.rbxm"), plugin));
    }
    if cfg!(windows) {
        for name in ["wsync.exe", "WSync.rbxm", "WSync.build.json", "wsync-desktop.exe"] {
            files.push((root.join(name), bin.join(name)));
        }
    } else {
        ensure!(
            app.extension().is_some_and(|s| s == "app"),
            "Not running in a Mac app bundle"
        );
        let next = root.join("WSync.app");
        ensure!(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(&next)
                .status()?
                .success(),
            "Mac app signature check failed"
        );
        files.push((next, app.to_path_buf()));
    }
    let refs: Vec<_> = files.iter().map(|(a, b)| (a.as_path(), b.as_path())).collect();
    bladian::replace(&refs)?;
    let _ = remove(&path);
    Command::new(exe)
        .spawn()
        .context("Update installed. Please reopen WSync")?;
    Ok(true)
}

pub fn launch_updated() -> bool {
    if bladian::BUILD.is_none() || bladian::platform().is_err() {
        return false;
    }
    apply().unwrap_or_else(|e| {
        NOTICE.set(format!("WSync update: {e:#}")).ok();
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_cache() {
        for bytes in [&[][..], &[255; 4], &[0; 6]] {
            assert!(pending(bytes).is_err());
        }
    }
    #[test]
    fn preserves_custom_and_absent_files() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("installed");
        let reference = t.path().join("stock");
        fs::write(&reference, b"stock").unwrap();
        assert!(!matches_stock(&file, &reference));
        fs::write(&file, b"custom").unwrap();
        assert!(!matches_stock(&file, &reference));
        fs::write(&file, b"stock").unwrap();
        assert!(matches_stock(&file, &reference));
    }
}
