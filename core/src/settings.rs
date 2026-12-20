use crate::files::{read_copies, write_copies};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

const FILE: &str = "settings.json";
/// Next to the plugin's 8756.
pub const DEFAULT_PORT: u16 = 8757;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
	Auto,
	Ko,
	En,
	Ja,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct WindowPlace {
	pub x: i32,
	pub y: i32,
	pub width: u32,
	pub height: u32,
	pub maximized: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Settings {
	pub language: Language,
	/// The port of the OBS dock.
	pub port: u16,
	pub window: Option<WindowPlace>,
	/// The user was told that a closed window leaves the program in the tray.
	pub tray_told: bool,
}

impl Default for Settings {
	fn default() -> Self {
		Self { language: Language::Auto, port: DEFAULT_PORT, window: None, tray_told: false }
	}
}

/// A usable port number, or None.
pub fn port_of(v: &Value) -> Option<u16> {
	v.as_u64().filter(|p| (1024..=65535).contains(p)).map(|p| p as u16)
}

impl Settings {
	/// Each field by itself: one broken value loses only that one.
	pub fn load(folders: &[PathBuf; 2]) -> Self {
		let all = read_copies(folders, FILE).iter().find_map(|(text, _)| serde_json::from_str::<Value>(text).ok().filter(Value::is_object)).unwrap_or_default();
		let default = Self::default();
		Self {
			language: serde_json::from_value(all["language"].clone()).unwrap_or(default.language),
			port: port_of(&all["port"]).unwrap_or(default.port),
			window: serde_json::from_value(all["window"].clone()).unwrap_or(default.window),
			tray_told: all["tray_told"].as_bool().unwrap_or(default.tray_told),
		}
	}

	pub fn save(&self, folders: &[PathBuf; 2]) -> bool {
		write_copies(folders, FILE, &serde_json::to_string(self).expect("plain fields"), false)
	}

	/// "ko", "en" or "ja"; `windows_locale` is like "ko-KR".
	pub fn shown(&self, windows_locale: &str) -> &'static str {
		match self.language {
			Language::Ko => "ko",
			Language::En => "en",
			Language::Ja => "ja",
			Language::Auto if windows_locale.starts_with("ko") => "ko",
			Language::Auto if windows_locale.starts_with("ja") => "ja",
			Language::Auto => "en",
		}
	}
}
