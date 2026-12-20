use super::names_file::{in_file, write_names};
use super::tpwork::{folder, path_of, write_workspace};
use crate::files::replace;
use crate::state::{ItemId, ItemNames, MixerState};
use std::path::Path;

/// The name becomes a file name: no separators, no "..", no characters Windows forbids, trimmed, sane length.
pub fn valid_name(name: &str) -> bool {
	!name.is_empty()
		&& name.encode_utf16().count() <= 60
		&& name == name.trim()
		&& !name.contains("..")
		&& !name.ends_with('.')
		&& !name.chars().any(|c| c < ' ' || "\\/:*?\"<>|".contains(c))
}

#[derive(Debug)]
pub enum SaveError {
	/// The TOPPING app runs and has this workspace open: it would save its own values over ours.
	InUse,
	/// No workspace is open to take the fields from that we do not model.
	NoTemplate,
	Failed(String),
}

/// Whether the workspace `name` is the file the app has open; Windows file names ignore case.
pub fn is_open(open: &Path, topping: &Path, name: &str) -> bool {
	open.to_string_lossy().to_lowercase() == path_of(topping, name).to_string_lossy().to_lowercase()
}

/// Writes the values and names as workspace `name` and returns the text. `open` is the workspace the app has open.
pub fn save_workspace(s: &MixerState, names: &ItemNames, topping: &Path, open: Option<&Path>, name: &str, app_closed: bool) -> Result<String, SaveError> {
	let failed = |e: std::io::Error| SaveError::Failed(e.to_string());
	let path = path_of(topping, name);
	let open = open.ok_or(SaveError::NoTemplate)?;
	if !app_closed && is_open(open, topping, name) {
		return Err(SaveError::InUse);
	}
	let template = std::fs::read_to_string(open).map_err(failed)?;
	let all = ItemId::ALL.into_iter().filter(|&id| in_file(id)).map(|id| (id, names.get(&id).cloned().unwrap_or_default())).collect();
	let text = write_workspace(s, &template).and_then(|t| write_names(&t, &all)).map_err(SaveError::Failed)?;
	// the version being replaced becomes the backup; the dot keeps it and the temp file out of the app's list
	if path.exists() {
		std::fs::copy(&path, folder(topping).join(format!(".E2X2_OTG_{name}.TPwork.bak"))).map_err(failed)?;
	}
	replace(&path, &folder(topping).join(format!(".E2X2_OTG_{name}.tmp")), &text).map_err(failed)?;
	Ok(text)
}
