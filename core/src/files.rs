//! The program's own small files. Each is kept in two folders, so one broken or unreadable copy loses nothing.
use crate::log::log;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const OWN_ID: &str = "com.haeunga0822.e2x2-mixer";
const PLUGIN_ID: &str = "com.haeunga0822.topping-e2x2";

#[derive(Clone, Debug)]
pub struct Folders {
	pub own: [PathBuf; 2],
	/// The Stream Deck plugin's folders: read only.
	pub plugin: [PathBuf; 2],
	/// Where the TOPPING app keeps its workspaces.
	pub topping: PathBuf,
}

impl Folders {
	/// The folders of this user. Never used in tests.
	pub fn real() -> Self {
		let base = |var: &str, name: &str| {
			std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("AppData").join(name))
		};
		let (roaming, local) = (base("APPDATA", "Roaming"), base("LOCALAPPDATA", "Local"));
		Self {
			own: [roaming.join(OWN_ID), local.join(OWN_ID)],
			plugin: [roaming.join(PLUGIN_ID), local.join(PLUGIN_ID)],
			topping: r"C:\Program Files\TOPPING Pro\TOPPING Professional Control Center".into(),
		}
	}
}

/// File time in ms since 1970.
pub fn saved_at(path: &Path) -> io::Result<f64> {
	let time = std::fs::metadata(path)?.modified()?;
	Ok(time.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0))
}

/// Writes through `tmp` and swaps it in, so a crash never leaves half a file.
pub fn replace(path: &Path, tmp: &Path, text: &str) -> io::Result<()> {
	write_through(tmp, text)?;
	std::fs::rename(tmp, path)
}

/// The text is on the disk when this returns: otherwise a power failure after the rename can leave an empty file.
pub(crate) fn write_through(path: &Path, text: &str) -> io::Result<()> {
	let mut f = std::fs::File::create(path)?;
	f.write_all(text.as_bytes())?;
	f.sync_all()
}

/// The readable copies with their file times, newest first.
pub fn read_copies(folders: &[PathBuf; 2], name: &str) -> Vec<(String, f64)> {
	let mut copies = Vec::new();
	for folder in folders {
		let path = folder.join(name);
		match std::fs::read_to_string(&path).and_then(|text| Ok((text, saved_at(&path)?))) {
			Ok(copy) => copies.push(copy),
			Err(e) if e.kind() == ErrorKind::NotFound => {}
			Err(e) => log(&format!("not read ({e}): {}", path.display())),
		}
	}
	copies.sort_by(|a, b| b.1.total_cmp(&a.1));
	copies
}

/// An unchanged copy is left alone unless `force`. True when at least one copy holds the text.
pub fn write_copies(folders: &[PathBuf; 2], name: &str, text: &str, force: bool) -> bool {
	let mut kept = false;
	for folder in folders {
		let path = folder.join(name);
		let write = || {
			if force || std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
				std::fs::create_dir_all(folder)?;
				replace(&path, &folder.join(format!("{name}.tmp")), text)?;
			}
			Ok::<_, io::Error>(())
		};
		match write() {
			Ok(()) => kept = true,
			Err(e) => log(&format!("not written ({e}): {}", path.display())),
		}
	}
	kept
}
