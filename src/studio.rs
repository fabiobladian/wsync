use anyhow::Result;
use roblox_install::RobloxStudio;
use std::{
	path::PathBuf,
	process::{Command, Stdio},
};

#[cfg(target_os = "windows")]
use winsafe::{co::SW, EnumWindows};

pub fn launch(path: Option<PathBuf>) -> Result<()> {
	let studio_path = RobloxStudio::locate()?.application_path().to_owned();

	Command::new(studio_path)
		.arg(path.unwrap_or_default())
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.spawn()?;

	Ok(())
}

#[allow(unused_variables)]
pub fn is_running(title: Option<String>) -> Result<bool> {
	#[cfg(target_os = "macos")]
	{
		// Any Studio at all: ask for the process. Window titles need macOS
		// Automation permission for System Events, which a terminal or agent
		// often lacks — the query then silently returns nothing, and a second
		// Studio got launched beside the running one
		if title.is_none() {
			let running = Command::new("pgrep")
				.args(["-x", "RobloxStudio"])
				.stdout(Stdio::null())
				.stderr(Stdio::null())
				.status()
				.is_ok_and(|status| status.success());

			return Ok(running);
		}

		let output = Command::new("osascript")
				.args([
					"-e",
					"tell app \"System Events\" to get the title of every window of (processes whose background only is false)",
				])
				.output()?;

		let windows = String::from_utf8(output.stdout)?;

		if let Some(title) = title {
			Ok(windows.contains(&format!("{title} - Roblox Studio")))
		} else {
			Ok(windows.contains("Roblox Studio"))
		}
	}

	#[cfg(target_os = "windows")]
	{
		let is_studio_running = EnumWindows(|hwnd| -> bool {
			if !hwnd.IsWindowVisible() {
				return true;
			}

			if let Ok(text) = hwnd.GetWindowText() {
				if let Some(title) = &title {
					if text == format!("{} - Roblox Studio", title) {
						return false;
					}
				} else if text.contains("Roblox Studio") {
					return false;
				}
			}

			true
		})
		.is_err();

		Ok(is_studio_running)
	}

	#[cfg(target_os = "linux")]
	{
		anyhow::bail!("This feature is not yet supported on Linux!");
	}
}

#[allow(unused_variables)]
pub fn focus(title: Option<String>) -> Result<()> {
	#[cfg(target_os = "macos")]
	{
		let output = if let Some(title) = title {
			let title = title.trim();
			let title = title.replace('\\', "\\\\").replace('"', "\\\"");
			Command::new("osascript")
				.args([
					"-e",
					&format!(
						r#"tell application "System Events"
							set matches to {{}}
							repeat with studioProcess in (every process whose bundle identifier is "com.Roblox.RobloxStudio")
								set processId to unix id of studioProcess
								tell (first process whose unix id is processId)
									repeat with windowIndex from 1 to count of windows
										set windowTitle to name of window windowIndex
										if windowTitle starts with "{title}" and windowTitle ends with " - Roblox Studio" then
											set placeTitle to text 1 thru -17 of windowTitle
											set AppleScript's text item delimiters to " "
											set titleWords to text items of placeTitle
											set AppleScript's text item delimiters to ""
											set compactTitle to titleWords as text
											set AppleScript's text item delimiters to " "
											set requestedWords to text items of "{title}"
											set AppleScript's text item delimiters to ""
											set compactRequested to requestedWords as text
											if compactTitle is compactRequested then set end of matches to {{processId, windowIndex}}
										end if
									end repeat
								end tell
							end repeat
							if (count of matches) is not 1 then error "Expected one Studio window for {title}; found " & (count of matches)
							set {{processId, windowIndex}} to item 1 of matches
							tell (first process whose unix id is processId)
								set frontmost to true
								perform action "AXRaise" of window windowIndex
							end tell
						end tell"#
					),
				])
				.output()?
		} else {
			Command::new("osascript")
				.args([
					"-e",
					r#"tell application "System Events"
						tell process "RobloxStudio"
							set frontmost to true
							perform action "AXRaise" of window 1
						end tell
					end tell"#,
				])
				.output()?
		};
		if !output.status.success() {
			anyhow::bail!(
				"Failed to focus Roblox Studio: {}",
				String::from_utf8_lossy(&output.stderr).trim()
			);
		}

		Ok(())
	}

	#[cfg(target_os = "windows")]
	{
		let result = EnumWindows(|hwnd| -> bool {
			if !hwnd.IsWindowVisible() {
				return true;
			}

			if let Ok(text) = hwnd.GetWindowText() {
				if let Some(title) = &title {
					if text == format!("{} - Roblox Studio", title) {
						hwnd.SetForegroundWindow();
						hwnd.ShowWindow(SW::RESTORE);

						return false;
					}
				} else if text.contains("Roblox Studio") {
					hwnd.SetForegroundWindow();
					hwnd.ShowWindow(SW::RESTORE);

					return false;
				}
			}

			true
		});

		match result {
			Ok(()) => (),
			Err(err) => {
				if err.raw() != 0 {
					anyhow::bail!("Failed to focus Roblox Studio: {}", err)
				}
			}
		}

		Ok(())
	}

	#[cfg(target_os = "linux")]
	{
		anyhow::bail!("This feature is not yet supported on Linux!");
	}
}
