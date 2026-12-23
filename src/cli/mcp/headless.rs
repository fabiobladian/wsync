use super::{relay, save_capture, select, Session};
use crate::cli::client::{Client, Target, Targeting};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::{
	fs,
	path::{Path, PathBuf},
	process::{Command, Stdio},
	thread::sleep,
	time::Duration,
};

/// Run a windowless Studio with the bundled WSync plugin
#[derive(Parser)]
pub struct Headless {
	#[command(flatten)]
	target: Targeting,
	#[command(subcommand)]
	action: Action,
}

#[derive(Subcommand)]
enum Action {
	/// Launch Studio and sync the served project. Team Create edits are live
	Start {
		#[arg(long, conflicts_with = "file")]
		place_id: Option<u64>,
		/// Existing local place for an unpublished project
		#[arg(long)]
		file: Option<PathBuf>,
	},
	/// Connect a specific, already open headless Edit session
	Attach {
		#[arg(long)]
		studio_id: String,
		#[arg(long)]
		file: Option<PathBuf>,
	},
	/// Check the project's recorded session and live plugin connection
	Status,
	/// Start a playtest
	Play,
	/// Save a new client (Play) or editor (Edit) screenshot
	Capture { output: PathBuf },
	/// Stop the playtest and keep the place open
	StopPlay,
	/// Close the recorded Edit session. Local files may be saved by Studio
	Stop,
	#[command(hide = true)]
	Relay { boot: String },
}

fn connected(c: &Client) -> Result<bool> {
	let pending = c.get_endpoint("/sync/pending")?;
	ensure!(c.target.probe()?.boot_id == c.hello.boot_id, "Daemon restarted");
	pending
		.json("/sync/pending")?
		.pointer("/pending/plugin/connected")
		.and_then(Value::as_bool)
		.context("Cannot verify plugin state")
}

fn file_name(file: &Path) -> Result<&str> {
	file.file_name()
		.and_then(|n| n.to_str())
		.context("Invalid local place name")
}

fn matches_place(row: &Value, place: &Value) -> bool {
	if let Some(id) = place.as_u64() {
		return id != 0 && row["placeId"] == id;
	}
	place.is_string()
		&& row["placeId"].as_u64().unwrap_or_default() == 0
		&& row["file"].as_str().and_then(|s| Path::new(s).file_name()) == place.as_str().map(std::ffi::OsStr::new)
}

fn rows(list: &Value) -> Result<&Vec<Value>> {
	list["studios"].as_array().context("Missing Studio list")
}

fn list(m: &mut Session) -> Result<Value> {
	m.call("list_roblox_studios", json!({}))
}

fn verify<'a>(list: &'a Value, id: &str, place: &Value) -> Result<&'a Value> {
	let row = select(list, Some(id), None, None)?;
	ensure!(
		row["responsive"] != false,
		"Studio is unresponsive. Recheck status before continuing"
	);
	ensure!(
		row["headless"] == true && matches_place(row, place),
		"Headless target changed"
	);
	ensure!(
		rows(list)?.iter().filter(|s| matches_place(s, place)).count() == 1,
		"Duplicate Studio for this place"
	);
	Ok(row)
}

fn launch(place: &Value, file: Option<&Path>, before: &Value, m: &mut Session) -> Result<String> {
	ensure!(
		!rows(before)?.iter().any(|s| matches_place(s, place)),
		"Place already open. Use attach for an idle headless session"
	);
	ensure!(
		!rows(before)?
			.iter()
			.any(|s| s["responsive"] == false && s["placeId"].is_null() && s["file"].is_null()),
		"An unresponsive Studio cannot be identified"
	);
	let bin = std::env::var_os("WSYNC_STUDIO_BIN").unwrap_or_else(|| {
		if cfg!(target_os = "macos") {
			"/Applications/RobloxStudio.app/Contents/MacOS/RobloxStudio".into()
		} else {
			roblox_install::RobloxStudio::locate()
				.map(|studio| studio.application_path().as_os_str().to_owned())
				.unwrap_or_else(|_| "RobloxStudioBeta.exe".into())
		}
	});
	let mut cmd = Command::new(bin);
	#[cfg(windows)]
	{
		use std::os::windows::process::CommandExt;
		cmd.creation_flags(0x08000000);
	}
	#[cfg(unix)]
	{
		use std::os::unix::process::CommandExt;
		cmd.process_group(0);
	}
	if let Some(path) = file {
		cmd.arg("-localPlaceFile").arg(path);
	} else {
		cmd.arg("-placeId").arg(place.to_string());
	}
	let mut child = cmd
		.arg("--headless")
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.spawn()
		.context("Cannot launch Studio. Set WSYNC_STUDIO_BIN to its executable")?;
	for _ in 0..90 {
		sleep(Duration::from_secs(1));
		let current = list(m)?;
		if let Some(s) = rows(&current)?.iter().find(|s| matches_place(s, place)) {
			let id = s["id"].as_str().context("Missing Studio ID")?;
			ensure!(
				!rows(before)?.iter().any(|old| old["id"] == id),
				"Existing Studio changed during startup"
			);
			if s["mode"] == "Edit" && s["headless"] == true {
				return Ok(id.to_owned());
			}
		}
		if let Some(status) = child.try_wait()? {
			ensure!(status.success(), "Studio exited with {status}")
		}
	}
	bail!("No matching headless Edit session appeared. Check early access and wsync mcp studios before retrying")
}

fn inject(m: &mut Session, c: &Client, id: &str, place: &Value) -> Result<()> {
	let boot = uuid::Uuid::parse_str(&c.hello.boot_id)?;
	let port = if place.is_number() { 80 } else { c.port() };
	let latest = list(m)?;
	let row = verify(&latest, id, place)?;
	ensure!(
		row["mode"] == "Edit" && c.hello.game_id.is_none_or(|u| row["universeId"] == u),
		"Wrong universe or not in Edit"
	);
	ensure!(!connected(c)?, "Another Studio is syncing this project");
	let code = include_str!("inject.luau")
		.replace("BOOT_ID", &boot.to_string())
		.replace("PORT_NUMBER", &port.to_string())
		.replace("PLACE_ID", &place.as_u64().unwrap_or(0).to_string())
		.replace("BUNDLE", &STANDARD.encode(crate::installer::WSYNC_PLUGIN));
	let eval = |m: &mut Session, code: &str| {
		m.call(
			"execute_luau",
			json!({"studio_id":id,"datamodel_type":"Edit","code":code}),
		)
	};
	let result = eval(m, &code)?;
	ensure!(result == "injected", "Plugin startup returned {result}");
	for _ in 0..30 {
		sleep(Duration::from_secs(1));
		let state = eval(m, "return _G.WSyncHeadlessStatus")?;
		if state == "ready" && connected(c)? {
			return Ok(());
		}
		ensure!(
			state == "connecting" || state == "ready",
			"Headless sync failed: {state}. Check plugin creation and localhost permissions"
		);
	}
	bail!("Plugin did not become ready. Check Output and permissions before retrying")
}

fn lock_operation(path: &Path) -> Result<fs::File> {
	let lock = fs::File::options()
		.create(true)
		.truncate(false)
		.write(true)
		.open(path)?;
	lock.try_lock().context("Headless operation already in progress")?;
	Ok(lock)
}

impl Headless {
	pub fn main(self) -> Result<()> {
		if let Action::Relay { boot } = &self.action {
			return relay::serve(&Client::connect(&self.target)?, boot);
		}
		let target = Target::resolve(&self.target)?;
		let key = crate::daemon::project_key(target.canonical.as_deref().context("Project not found")?);
		let dir = target.state_dir.join("headless");
		fs::create_dir_all(&dir)?;
		let record = dir.join(format!("{key}.json"));
		let _project_lock = lock_operation(&dir.join(format!("{key}.lock")))?;
		// Two project files can list the same place. Serialize discovery and
		// startup so simultaneous launches cannot both see it as unopened.
		let _launch_lock = if matches!(self.action, Action::Start { .. } | Action::Attach { .. }) {
			Some(lock_operation(&dir.join("launch.lock"))?)
		} else {
			None
		};
		let mut m = Session::connect()?;
		let before = list(&mut m)?;
		let saved = match fs::read(&record) {
			Ok(bytes) => serde_json::from_slice::<Value>(&bytes)?,
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
			Err(e) => return Err(e.into()),
		};
		let active = rows(&before)?
			.iter()
			.any(|s| s["id"].is_string() && s["id"] == saved["studioId"]);
		let reply = match self.action {
			Action::Start { ref file, .. } | Action::Attach { ref file, .. } => {
				ensure!(
					!crate::installer::WSYNC_PLUGIN.is_empty(),
					"Rebuild WSync with --features plugin"
				);
				let c = Client::connect(&self.target)?;
				ensure!(!connected(&c)?, "A Studio is already syncing this project");
				let attach = match &self.action {
					Action::Attach { studio_id, .. } => Some(studio_id.clone()),
					_ => None,
				};
				ensure!(
					!active || attach.as_ref().is_some_and(|id| saved["studioId"] == *id),
					"Recorded session still open"
				);
				let path = file.as_ref().map(fs::canonicalize).transpose()?;
				let place = if let Some(path) = &path {
					ensure!(
						path.is_file()
							&& matches!(path.extension().and_then(|s| s.to_str()), Some("rbxl" | "rbxlx"))
							&& c.hello.place_ids.is_empty()
							&& c.hello.game_id.is_none(),
						"Use an existing local place with an unpublished project"
					);
					json!(file_name(path)?)
				} else {
					let requested = match &self.action {
						Action::Start { place_id, .. } => *place_id,
						Action::Attach { studio_id, .. } => {
							select(&before, Some(studio_id), None, None)?["placeId"].as_u64()
						}
						_ => unreachable!(),
					};
					let ids = &c.hello.place_ids;
					let id = requested
						.or_else(|| if ids.len() == 1 { Some(ids[0]) } else { None })
						.with_context(|| {
							format!("Choose --place-id from {ids:?}, or --file for an unpublished project")
						})?;
					ensure!(id != 0 && ids.contains(&id), "Place is not served by this project");
					json!(id)
				};
				if let Some(id) = &attach {
					verify(&before, id, &place)?;
				} else {
					ensure!(
						!rows(&before)?.iter().any(|s| matches_place(s, &place)),
						"Place already open"
					)
				}
				if place.is_number() {
					relay::ensure_running(&c)?;
				}
				let id = match attach {
					Some(id) => id,
					None => launch(&place, path.as_deref(), &before, &mut m)?,
				};
				let row = verify(&list(&mut m)?, &id, &place)?.clone();
				ensure!(
					row["mode"] == "Edit" && c.hello.game_id.is_none_or(|u| row["universeId"] == u),
					"Expected Edit and matching universe"
				);
				let mut receipt = json!({"studioId":id,"place":place,"bootId":c.hello.boot_id,"mode":"Edit"});
				crate::daemon::write_private_atomic(&record, &serde_json::to_vec(&receipt)?)?;
				inject(&mut m, &c, &id, &place).with_context(|| {
					format!("Session {id} remains open. Check wsync headless status before retrying")
				})?;
				receipt["connected"] = json!(true);
				crate::daemon::write_private_atomic(&record, &serde_json::to_vec(&receipt)?)?;
				receipt
			}
			Action::Status if !active => json!({"mode":"closed","connected":false}),
			Action::Relay { .. } => unreachable!(),
			action => {
				let id = saved["studioId"].as_str().context("No recorded session")?;
				let row = verify(&before, id, &saved["place"])?;
				let edit = row["mode"] == "Edit";
				let play = row["mode"] == "Play";
				match action {
					Action::Status => {
						let connected = Client::connect(&self.target)
							.and_then(|c| {
								Ok(saved["connected"] == true && c.hello.boot_id == saved["bootId"] && connected(&c)?)
							})
							.ok();
						json!({"studioId":id,"mode":row["mode"],"place":saved["place"],"connected":connected})
					}
					Action::Play | Action::StopPlay => {
						let start = matches!(action, Action::Play);
						ensure!(if start { edit } else { play }, "Check current play mode");
						if start {
							let client = Client::connect(&self.target)?;
							ensure!(
								saved["connected"] == true
									&& client.hello.boot_id == saved["bootId"]
									&& connected(&client)?,
								"Check sync before starting a playtest"
							);
						}
						m.call("start_stop_play", json!({"studio_id":id,"is_start":start}))?
					}
					Action::Capture { output } => {
						ensure!(
							!output.exists() && (edit || play),
							"Select a new output file and an available session"
						);
						let image = m.call(
							"screen_capture",
							json!({
								"studio_id": id,
								"datamodel_type": if edit {"Edit"} else {"Client"},
								"capture_id": format!("wsync_{}", std::process::id())
							}),
						)?;
						save_capture(&image, output)?
					}
					Action::Stop => {
						ensure!(edit, "Use stop-play before closing a playtest you own");
						m.call("close_place", json!({"studio_id":id}))?
					}
					_ => unreachable!(),
				}
			}
		};
		println!("{reply}");
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn exact_headless_identity_is_required() {
		let mut studios = json!({"studios":[{"id":"test","placeId":123,"headless":true,"mode":"Edit"}]});
		assert!(verify(&studios, "test", &json!(123)).is_ok());
		assert!(verify(&studios, "other", &json!(123)).is_err());
		assert!(verify(&studios, "test", &json!(124)).is_err());
		studios["studios"][0]["headless"] = json!(false);
		assert!(verify(&studios, "test", &json!(123)).is_err());
		studios["studios"][0]["headless"] = json!(true);
		studios["studios"]
			.as_array_mut()
			.unwrap()
			.push(json!({"id":"desktop","placeId":123}));
		assert!(verify(&studios, "test", &json!(123)).is_err());
	}

	#[test]
	fn local_file_cannot_match_a_cloud_place_or_unnamed_session() {
		let place = json!("sandbox.rbxlx");
		assert!(matches_place(&json!({"file":"sandbox.rbxlx"}), &place));
		assert!(!matches_place(&json!({"file":"sandbox.rbxlx","placeId":42}), &place));
		assert!(!matches_place(&json!({"file":"other.rbxlx"}), &place));
		assert!(!matches_place(&json!({}), &place));
		assert!(!matches_place(&json!({}), &Value::Null));
	}

	#[test]
	fn start_rejects_mixed_selectors() {
		assert!(Headless::try_parse_from(["headless", "start", "--place-id", "1", "--file", "x.rbxl"]).is_err());
	}
}
