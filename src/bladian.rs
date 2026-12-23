//! Signed release format shared by the standalone CLI and portable desktop.
//! Only the release job holds the signing key. Never accept a URL from a feed.
use anyhow::{ensure, Context, Result};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
	collections::HashMap,
	fs,
	io::{Cursor, Read},
	path::Path,
	time::Duration,
};

const RELEASES: &str = "https://github.com/fabiobladian/wsync/releases";
const PUBLIC: &str = include_str!("bladian-public.hex");
const MAX_ARCHIVE: u64 = 160 * 1024 * 1024;
pub const BUILD: Option<&str> = option_env!("BLADIAN_BUILD");

pub fn platform() -> Result<&'static str> {
	match (std::env::consts::OS, std::env::consts::ARCH) {
		("macos", "aarch64") => Ok("macOS-arm64"),
		("windows", "x86_64") => Ok("Windows-x64"),
		_ => anyhow::bail!("Bladian releases support Apple silicon and Windows x64"),
	}
}

#[derive(Deserialize)]
struct Envelope {
	payload: String,
	signature: String,
}
#[derive(Deserialize)]
pub struct Release {
	pub rev: String,
	pub build: u64,
	hashes: HashMap<String, String>,
}

fn decode(s: &str) -> Result<Vec<u8>> {
	ensure!(s.is_ascii() && s.len() % 2 == 0, "Invalid signature encoding");
	(0..s.len())
		.step_by(2)
		.map(|i| Ok(u8::from_str_radix(&s[i..i + 2], 16)?))
		.collect()
}

fn authenticate(bytes: &[u8], key: &[u8]) -> Result<Release> {
	let doc: Envelope = serde_json::from_slice(bytes)?;
	UnparsedPublicKey::new(&ED25519, key)
		.verify(doc.payload.as_bytes(), &decode(&doc.signature)?)
		.map_err(|_| anyhow::anyhow!("Untrusted WSync release signature"))?;
	let release: Release = serde_json::from_str(&doc.payload)?;
	ensure!(
		release.rev.len() == 12 && release.rev.bytes().all(|c| c.is_ascii_hexdigit()),
		"Invalid release revision"
	);
	Ok(release)
}

pub fn verify(bytes: &[u8]) -> Result<Release> {
	authenticate(bytes, &decode(PUBLIC.trim())?)
}

impl Release {
	pub fn check(&self, bytes: &[u8]) -> Result<()> {
		self.check_for(platform()?, bytes)
	}
	fn check_for(&self, platform: &str, bytes: &[u8]) -> Result<()> {
		ensure!(
			bytes.len() as u64 <= MAX_ARCHIVE
				&& self.hashes.get(platform) == Some(&format!("{:x}", Sha256::digest(bytes))),
			"WSync package checksum mismatch"
		);
		Ok(())
	}
	pub fn extract(&self, bytes: &[u8], dest: &Path) -> Result<std::path::PathBuf> {
		self.check(bytes)?;
		let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
		archive.extract(dest)?;
		let root = dest.join(format!("WSync-{}-{}", platform()?, self.rev));
		ensure!(
			root.join("WSync.rbxm").is_file() && root.join(cli_name()).is_file(),
			"Incomplete WSync package"
		);
		Ok(root)
	}
}

pub fn cli_name() -> &'static str {
	if cfg!(windows) {
		"wsync.exe"
	} else {
		"wsync"
	}
}

fn fetch(path: &str, limit: u64) -> Result<Vec<u8>> {
	let client = reqwest::blocking::Client::builder()
		.https_only(true)
		.user_agent("Bladian-WSync")
		.connect_timeout(Duration::from_secs(10))
		.timeout(Duration::from_secs(120))
		.build()?;
	let response = client.get(format!("{RELEASES}/{path}")).send()?.error_for_status()?;
	let mut bytes = Vec::new();
	response.take(limit + 1).read_to_end(&mut bytes)?;
	ensure!(bytes.len() as u64 <= limit, "Oversized WSync download");
	Ok(bytes)
}

pub fn download(force: bool) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
	let platform = platform()?;
	let installed = BUILD
		.context("This development build has no release identity")?
		.parse::<u64>()?;
	let doc = fetch("latest/download/bladian-update.json", 16384)?;
	let release = verify(&doc)?;
	ensure!(release.build >= installed, "Ignoring an older release");
	if release.build == installed && !force {
		return Ok(None);
	}
	let bytes = fetch(
		&format!("download/bladian-{}/WSync-{platform}.zip", release.rev),
		MAX_ARCHIVE,
	)?;
	release.check(&bytes)?;
	Ok(Some((doc, bytes)))
}

// Keep backups on the destination volume until every replacement succeeds.
pub fn replace(files: &[(&Path, &Path)]) -> Result<()> {
	let mut backups = Vec::new();
	for &(source, target) in files {
		let result = (|| -> Result<()> {
			let parent = target.parent().context("Missing installation folder")?;
			ensure!(!target.is_symlink(), "Refusing to overwrite a symlink");
			let temp = tempfile::Builder::new().prefix(".wsync-update-").tempdir_in(parent)?;
			let backup = temp.path().join("previous");
			let next = temp.path().join("next");
			let staged = if source.is_dir() {
				source
			} else {
				fs::copy(source, &next)?;
				&next
			};
			if target.try_exists()? {
				fs::rename(target, &backup)?;
			}
			backups.push((temp, target));
			fs::rename(staged, target)?;
			Ok(())
		})();
		if let Err(err) = result {
			for (temp, path) in backups.into_iter().rev() {
				let old = temp.path().join("previous");
				if (path.exists() && fs::rename(path, temp.path().join("failed")).is_err())
					|| (old.exists() && fs::rename(old, path).is_err())
				{
					eprintln!("WSync recovery files retained at {}", temp.keep().display());
				}
			}
			return Err(err).with_context(|| format!("Could not update {}", target.display()));
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use ring::signature::{Ed25519KeyPair, KeyPair};
	#[test]
	fn verifies_signature_platform_and_content() {
		let key = Ed25519KeyPair::from_seed_unchecked(&[3; 32]).unwrap();
		let data=serde_json::json!({"build":3,"rev":"0123456789ab","hashes":{"Windows-x64":format!("{:x}",Sha256::digest(b"zip"))}}).to_string();
		let sig = key
			.sign(data.as_bytes())
			.as_ref()
			.iter()
			.map(|b| format!("{b:02x}"))
			.collect::<String>();
		let envelope = serde_json::json!({"payload":data,"signature":sig}).to_string();
		let r = authenticate(envelope.as_bytes(), key.public_key().as_ref()).unwrap();
		assert!(verify(envelope.as_bytes()).is_err());
		assert!(authenticate(
			envelope.replace("012345", "112345").as_bytes(),
			key.public_key().as_ref()
		)
		.is_err());
		assert!(r.check_for("Windows-x64", b"zip").is_ok());
		assert!(r.check_for("macOS-arm64", b"zip").is_err());
		assert!(r.check_for("Windows-x64", b"bad").is_err());
	}
	#[test]
	fn failed_batch_restores_old_files() {
		let t = tempfile::tempdir().unwrap();
		let old = t.path().join("old");
		let new = t.path().join("new");
		fs::write(&old, b"old").unwrap();
		fs::write(&new, b"new").unwrap();
		assert!(replace(&[(&new, &old), (&t.path().join("missing"), &new)]).is_err());
		assert_eq!(fs::read(&old).unwrap(), b"old");
		replace(&[(&new, &old)]).unwrap();
		assert_eq!(fs::read(&old).unwrap(), b"new");
	}
}
