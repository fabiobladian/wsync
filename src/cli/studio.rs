use anyhow::Result;
use clap::Parser;
use std::path::PathBuf;

use crate::{config::Config, ext::PathExt, studio, wsync_info};

/// Launch Roblox Studio or focus an existing place window
#[derive(Parser)]
pub struct Studio {
	/// Path to place or model to open
	#[arg()]
	path: Option<PathBuf>,

	/// Check if Roblox Studio is already running
	#[arg(short, long)]
	check: bool,

	/// Focus the open window for this place name without connecting a plugin (macOS)
	#[arg(long, value_name = "PLACE_NAME", conflicts_with_all = ["path", "check"], value_parser = clap::builder::NonEmptyStringValueParser::new())]
	focus: Option<String>,
}

impl Studio {
	pub fn main(mut self) -> Result<()> {
		if let Some(title) = self.focus.take() {
			anyhow::ensure!(
				cfg!(target_os = "macos"),
				"Studio window focus is currently supported on macOS"
			);
			studio::focus(Some(title))?;
			wsync_info!("Focused the matching Roblox Studio window");
			return Ok(());
		}

		if self.check && studio::is_running(None)? {
			wsync_info!("Roblox Studio is already running!");
			return Ok(());
		}

		wsync_info!("Launching Roblox Studio..");

		if let Some(path) = self.path.as_ref() {
			if Config::new().smart_paths && !path.exists() {
				let rbxl = path.with_file_name(path.get_name().to_owned() + ".rbxl");
				let rbxlx = path.with_file_name(path.get_name().to_owned() + ".rbxlx");

				if rbxl.exists() {
					self.path = Some(rbxl);
				} else if rbxlx.exists() {
					self.path = Some(rbxlx)
				}
			}
		}

		studio::launch(self.path)?;

		Ok(())
	}
}
