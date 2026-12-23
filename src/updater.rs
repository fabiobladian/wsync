use crate::bladian;
use anyhow::{ensure, Result};
use log::{debug, trace, warn};
use serde::{Deserialize, Serialize};
use std::{fs, sync::Once, time::SystemTime};

use crate::{
	constants::TEMPLATES_VERSION,
	installer::{get_plugin_version, install_templates},
	logger,
	util::{self, get_plugin_path},
	wsync_info,
};

static UPDATE_FORCED: Once = Once::new();

#[derive(Serialize, Deserialize)]
pub struct UpdateStatus {
	pub last_checked: SystemTime,
	pub plugin_version: String,
	pub templates_version: u8,
}

pub fn get_status() -> Result<UpdateStatus> {
	let path = util::get_wsync_dir()?.join("update.toml");

	if path.exists() {
		match toml::from_str(&fs::read_to_string(&path)?) {
			Ok(status) => return Ok(status),
			Err(_) => warn!("Update status file is corrupted! Creating new one.."),
		}
	}

	let status = UpdateStatus {
		last_checked: SystemTime::UNIX_EPOCH,
		plugin_version: get_plugin_version(),
		templates_version: TEMPLATES_VERSION,
	};

	fs::write(path, toml::to_string(&status)?)?;

	Ok(status)
}

pub fn set_status(status: &UpdateStatus) -> Result<()> {
	let path = util::get_wsync_dir()?.join("update.toml");

	fs::write(path, toml::to_string(status)?)?;

	Ok(())
}

fn update_release(cli: bool, plugin: bool, force: bool) -> Result<bool> {
	if !cli && !plugin {
		return Ok(false);
	}
	let Some((doc, bytes)) = bladian::download(force)? else {
		return Ok(false);
	};
	let release = bladian::verify(&doc)?;
	let temp = tempfile::tempdir()?;
	let root = release.extract(&bytes, temp.path())?;
	let exe = std::env::current_exe()?;
	let next = root.join(bladian::cli_name());
	let model = root.join("WSync.rbxm");
	let mut files = Vec::new();
	if cli {
		ensure!(
			!exe.ancestors().any(|p| p.extension().is_some_and(|e| e == "app"))
				&& !exe.with_file_name("wsync-desktop.exe").exists(),
			"Update the bundled CLI using WSync Desktop"
		);
		files.push((next.as_path(), exe.as_path()));
	}
	let target;
	if plugin {
		target = get_plugin_path()?;
		if target.exists() && fs::read(&target)? != fs::read(&model)? {
			#[cfg(feature = "plugin")]
			let stock = fs::read(&target)? == include_bytes!(concat!(env!("OUT_DIR"), "/WSync.rbxm")).as_slice();
			#[cfg(not(feature = "plugin"))]
			let stock = false;
			ensure!(
				stock || force,
				"Custom plugin preserved. Use plugin install to explicitly replace it."
			);
		}
		files.push((model.as_path(), target.as_path()));
	}
	bladian::replace(&files)?;
	wsync_info!("Installed signed Bladian release {}", release.rev);
	Ok(true)
}

fn update_templates(status: &mut UpdateStatus, prompt: bool, force: bool) -> Result<bool> {
	if status.templates_version < TEMPLATES_VERSION || force {
		if !prompt || logger::prompt("Default templates have changed! Would you like to update?", true) {
			if !prompt {
				wsync_info!("Default templates have changed! Updating..",);
			}

			install_templates(true)?;

			status.templates_version = TEMPLATES_VERSION;

			return Ok(true);
		} else {
			trace!("Templates are out of date!");
		}
	} else {
		trace!("Project templates are up to date!");
	}

	Ok(false)
}

pub fn check_for_updates(plugin: bool, templates: bool, prompt: bool) -> Result<()> {
	let mut status = get_status()?;

	if UPDATE_FORCED.is_completed() {
		return Ok(());
	}

	if status.last_checked.elapsed()?.as_secs() < 3600 {
		debug!("Update check already performed within the last hour");
		return Ok(());
	}

	if !prompt || logger::prompt("Check and install signed Bladian updates?", true) {
		update_release(true, plugin, false)?;
	}

	if templates {
		update_templates(&mut status, prompt, false)?;
	}

	status.last_checked = SystemTime::now();
	set_status(&status)?;

	Ok(())
}

pub fn manual_update(cli: bool, plugin: bool, templates: bool, force: bool) -> Result<bool> {
	UPDATE_FORCED.call_once(|| {});

	let mut status = get_status()?;
	let mut updated = update_release(cli, plugin, force)?;
	if templates && update_templates(&mut status, false, force)? {
		updated = true;
	}

	status.last_checked = SystemTime::now();
	set_status(&status)?;

	Ok(updated)
}
