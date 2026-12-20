//! Tests never touch the real device, registry, processes or the TOPPING folder.
mod actions;
mod app_block;
mod connection;
mod device;
mod engine;
mod files;
mod names;
mod protocol;
mod relay;
mod server;
mod state;
mod web;
mod workspace;
mod world;

use crate::files::Folders;
use crate::protocol::{Report, encode};
use serde_json::Value;
use std::path::PathBuf;

pub fn fixture(name: &str) -> String {
	std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
/// Answers made by tools/golden.mjs with the plugin's own code.
pub fn golden(name: &str) -> Value {
	serde_json::from_str(&fixture(&format!("golden/{name}"))).unwrap()
}
pub fn hex(bytes: &[u8]) -> String {
	bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex(text: &str) -> Vec<u8> {
	(0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}
pub fn hexes(reports: &[Report]) -> Vec<String> {
	reports.iter().map(|r| hex(&encode(*r))).collect()
}
/// What the TOPPING app sent at its start, without the 11 01 start command.
pub fn startup_reports() -> Vec<String> {
	fixture("app-startup-reports.tsv").lines().skip(1).map(|l| format!("00{}", l.split('\t').nth(1).unwrap().to_lowercase())).collect()
}

/// Temp folders in place of %APPDATA%, %LOCALAPPDATA% and the TOPPING one, where the app has "App" open and "Other" is another workspace.
pub struct Place {
	pub folders: Folders,
	_temp: tempfile::TempDir,
}
impl Place {
	pub fn new() -> Self {
		let temp = tempfile::tempdir().unwrap();
		let at = |name: &str| temp.path().join(name);
		let folders = Folders { own: [at("own-a"), at("own-b")], plugin: [at("plugin-a"), at("plugin-b")], topping: at("topping") };
		std::fs::create_dir_all(folders.topping.join("E2X2_OTG")).unwrap();
		let place = Self { folders, _temp: temp };
		place.open_in_config("App");
		for name in ["App", "Other"] {
			place.write(name, &fixture("workspace.TPwork"));
		}
		place
	}
	pub fn open_in_config(&self, name: &str) {
		std::fs::write(self.folders.topping.join("sound_card_workspace_file.TPconfig"), serde_json::json!({ "LastWorkspaceOpened_E2x2_OTG": name }).to_string()).unwrap();
	}
	pub fn path(&self, name: &str) -> PathBuf {
		self.folders.topping.join("E2X2_OTG").join(format!("E2X2_OTG_{name}.TPwork"))
	}
	pub fn read(&self, name: &str) -> String {
		std::fs::read_to_string(self.path(name)).unwrap()
	}
	pub fn write(&self, name: &str, text: &str) {
		std::fs::write(self.path(name), text).unwrap();
	}
	pub fn log(&self) -> PathBuf {
		self.folders.topping.join("Run.log")
	}
	pub fn append_log(&self, bytes: &[u8]) {
		use std::io::Write;
		std::fs::OpenOptions::new().create(true).append(true).open(self.log()).unwrap().write_all(bytes).unwrap();
	}
}
/// Sets the file time, in ms since 1970.
pub fn set_time(path: &std::path::Path, ms: u64) {
	let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms);
	std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
}
/// The example workspace with a changed field.
pub fn edited(section: &str, field: &str, value: Value) -> String {
	let mut w: Value = serde_json::from_str(&fixture("workspace.TPwork")).unwrap();
	w[section][field] = value;
	w.to_string()
}
