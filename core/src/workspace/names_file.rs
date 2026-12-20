//! The names the TOPPING app keeps in a workspace file. Mix names have no place there (see names.rs).
use super::tpwork::{MIX_KEYS, text};
use crate::state::{ItemId, ItemNames};
use serde_json::{Map, Value};
use std::io::{self, ErrorKind};
use crate::files::write_through;
use std::path::Path;

/// Where a name is, with the name the app gives it at first.
struct Place {
	sections: &'static [&'static str],
	field: &'static str,
	standard: &'static str,
}

fn place(id: ItemId) -> Option<Place> {
	/// "Mixer" is the app's copy of the selected Mix.
	const MIXES: &[&str] = &[MIX_KEYS[0], MIX_KEYS[1], MIX_KEYS[2], MIX_KEYS[3], "Mixer"];
	let sound = |field, standard| Some(Place { sections: MIXES, field, standard });
	let input = |sections, standard| Some(Place { sections, field: "INParmeter_text", standard });
	let route = |sections, standard| Some(Place { sections, field: "OUTParmeter_text", standard });
	match id.name() {
		"sound.in12" => sound("MixParmeter_1.MIXParmeter_text", "IN1+2"),
		"sound.otg" => sound("MixParmeter_2.MIXParmeter_text", "Mobile IN"),
		"sound.pb12" => sound("MixParmeter_3.MIXParmeter_text", "Playback 1/2"),
		"sound.pb34" => sound("MixParmeter_4.MIXParmeter_text", "Playback 3/4"),
		"sound.pb56" => sound("MixParmeter_5.MIXParmeter_text", "Playback 5/6"),
		"sound.pb78" => sound("MixParmeter_6.MIXParmeter_text", "Playback 7/8"),
		"input.in1" => input(&["IN1"], "IN 1"),
		"input.mobile" => input(&["IN2"], "Mobile IN"),
		"input.in2" => input(&["IN3"], "IN 2"),
		"route.out12" => route(&["OUT12"], "Output 1+2"),
		"route.mobile" => route(&["OUT34"], "Mobile OUT"),
		"route.spdif" => route(&["OUT56"], "S/PDIF OUT"),
		"route.lp12" => route(&["Loopback12"], "Loopback 1+2"),
		"route.lp34" => route(&["Loopback34"], "Loopback 3+4"),
		"route.lp56" => route(&["Loopback56"], "Loopback 5+6"),
		_ => None,
	}
}

pub fn in_file(id: ItemId) -> bool {
	place(id).is_some()
}

const MAX: usize = 40;
/// The name as it is kept; "" = no name (nothing typed, "-" or the app's own first name).
pub fn clean_name(id: ItemId, text: &str) -> String {
	let plain: String = text.chars().filter(|&c| c >= ' ' && c != '\u{7f}').collect();
	let name: String = plain.trim().chars().take(MAX).collect();
	let name = name.trim();
	let standard = place(id).is_some_and(|p| p.standard.to_lowercase() == name.to_lowercase());
	if name == "-" || standard { String::new() } else { name.to_owned() }
}

fn read(w: &Map<String, Value>, id: ItemId, p: &Place) -> String {
	w.get(p.sections[0]).and_then(|s| s.get(p.field)).and_then(Value::as_str).map_or_else(String::new, |t| clean_name(id, t))
}

pub fn parse_names(json: &str) -> Result<ItemNames, String> {
	let w: Map<String, Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
	Ok(ItemId::ALL.into_iter().filter_map(|id| Some((id, read(&w, id, &place(id)?)))).filter(|(_, name)| !name.is_empty()).collect())
}

/// Puts names into a workspace ("" = the app's first name back); everything else stays as it is.
pub fn write_names(json: &str, names: &ItemNames) -> Result<String, String> {
	let mut w: Map<String, Value> = serde_json::from_str(json).map_err(|e| e.to_string())?;
	let mut changed = false;
	for (&id, name) in names {
		let Some(p) = place(id) else { continue };
		if read(&w, id, &p) == *name {
			continue;
		}
		for key in p.sections {
			if let Some(section) = w.get_mut(*key).and_then(Value::as_object_mut) {
				section.insert(p.field.into(), if name.is_empty() { p.standard } else { name }.into());
				changed = true;
			}
		}
	}
	Ok(if changed { text(&w) + if json.ends_with('\n') { "\n" } else { "" } } else { json.to_owned() })
}

/// Writes names into the file in one step and keeps its time: a newer file would win over the autosave at the next start.
/// Returns the new text, or None when the names were there already.
pub fn write_names_file(path: &Path, names: &ItemNames) -> io::Result<Option<String>> {
	let old = std::fs::read_to_string(path)?;
	let next = write_names(&old, names).map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?;
	if next == old {
		return Ok(None);
	}
	let time = std::fs::metadata(path)?.modified()?;
	let stem = path.file_stem().unwrap_or_default().to_string_lossy();
	let tmp = path.with_file_name(format!(".{stem}.tmp"));
	let write = || {
		write_through(&tmp, &next)?;
		std::fs::File::options().write(true).open(&tmp)?.set_modified(time)?;
		std::fs::rename(&tmp, path)
	};
	if let Err(e) = write() {
		let _ = std::fs::remove_file(&tmp);
		// "not found" means the workspace is gone, which is not what happened here
		return Err(if e.kind() == ErrorKind::NotFound { io::Error::other(e) } else { e });
	}
	Ok(Some(next))
}
