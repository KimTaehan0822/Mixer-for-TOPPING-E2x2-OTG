//! Which workspace the TOPPING app has open. The app writes it to its config only when it exits. Its Run.log, though, records
//! every switch: the save path of the workspace it leaves, then a line ending in "<new>". A plain save logs the path without
//! the name line. The log is in the system code page (CP949 on a Korean Windows).
use super::tpwork::{folder, name_of, path_of};
use crate::log::log;
use encoding_rs::EUC_KR;
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// What is inside the last pair of quotes, when the line ends with them.
fn quoted(line: &[u8]) -> Option<(&[u8], &[u8])> {
	let line = line.trim_ascii_end().strip_suffix(b"\"")?;
	let at = line.iter().rposition(|&b| b == b'"')?;
	Some((&line[..at], &line[at + 1..]))
}
fn is_save_path(line: &[u8]) -> bool {
	const FOLDER: &[u8] = b"E2X2_OTG/E2X2_OTG_";
	let Some((_, path)) = quoted(line) else { return false };
	let Some(stem) = path.strip_suffix(b".TPwork") else { return false };
	stem.windows(FOLDER.len()).rposition(|w| w == FOLDER).is_some_and(|at| !stem[at + FOLDER.len()..].contains(&b'/'))
}
fn name_in(line: &[u8]) -> Option<&[u8]> {
	let (before, name) = quoted(line)?;
	let dated = before.len() >= 20 && before[..20].iter().zip(b"dddd-dd-dd dd:dd:dd ").all(|(b, f)| if *f == b'd' { b.is_ascii_digit() } else { b == f });
	(dated && !name.is_empty() && !name.iter().any(|b| b"/\\".contains(b))).then_some(name)
}

/// The bytes of the last workspace name the log says the app opened.
pub fn last_opened_in_log(log: &[u8]) -> Option<&[u8]> {
	let lines: Vec<&[u8]> = log.split(|&b| b == b'\n').collect();
	lines.windows(2).rev().find_map(|pair| if is_save_path(pair[0]) { name_in(pair[1]) } else { None })
}

/// The decoded name, else the one workspace file of the same shape (the code page may be another one).
fn resolve(topping: &Path, raw: &[u8]) -> String {
	let name = EUC_KR.decode_without_bom_handling(raw).0.into_owned();
	let files: Vec<String> = std::fs::read_dir(folder(topping)).into_iter().flatten().filter_map(|f| name_of(&f.ok()?.path())).collect();
	if files.iter().any(|f| f.to_lowercase() == name.to_lowercase()) {
		return name;
	}
	// each two-byte character is one non-ASCII one; '?' is one the app could not write in the code page
	let mut shape = Vec::new();
	let mut bytes = raw.iter();
	while let Some(&b) = bytes.next() {
		if b >= 0x80 {
			bytes.next();
		}
		shape.push(b);
	}
	let fits = |file: &&String| {
		let units: Vec<u16> = file.encode_utf16().collect();
		units.len() == shape.len()
			&& units.iter().zip(&shape).all(|(&u, &b)| match b {
				0x80.. => u >= 0x80,
				b'?' => true,
				_ => u < 0x80 && (u as u8).eq_ignore_ascii_case(&b),
			})
	};
	let hits: Vec<&String> = files.iter().filter(fits).collect();
	if let [only] = hits[..] { only.clone() } else { name }
}

/// How far back each read looks: the first read finds the switch made at app start, later reads the recent ones.
const FIRST_READ: u64 = 512 * 1024;
/// About five minutes of the app's lines. The tail is read again every time, not only the new bytes: a second app instance's
/// lines can be overwritten in place by the running app, and text can land after the file has grown (zeros until then).
const RECENT_READ: u64 = 16 * 1024;

/// Remembers the last name the log told while newer lines hold none.
pub struct OpenWorkspace {
	topping: PathBuf,
	read_once: bool,
	logged: Option<String>,
}

impl OpenWorkspace {
	pub fn new(topping: PathBuf) -> Self {
		Self { topping, read_once: false, logged: None }
	}

	fn tail(&self) -> std::io::Result<Vec<u8>> {
		let mut f = std::fs::File::open(self.topping.join("Run.log"))?;
		// the size from the open handle: the folder entry lags while the app keeps the log open
		let size = f.metadata()?.len();
		let len = size.min(if self.read_once { RECENT_READ } else { FIRST_READ });
		f.seek(SeekFrom::Start(size - len))?;
		let mut tail = Vec::with_capacity(len as usize);
		f.take(len).read_to_end(&mut tail)?;
		if let Some(zero) = tail.iter().position(|&b| b == 0) {
			tail.truncate(zero);
		}
		Ok(tail)
	}

	/// The file of the workspace the app opened last: the one Run.log last switched to, else the one its config names.
	/// None when that file does not exist.
	pub fn path(&mut self) -> Option<PathBuf> {
		// a log that cannot be read (locked, missing) keeps the last name
		if let Ok(tail) = self.tail() {
			if let Some(raw) = last_opened_in_log(&tail) {
				self.logged = Some(resolve(&self.topping, raw));
			}
			self.read_once = true;
		}
		// once the log names a switch the config is stale (written on exit): no file means unknown, never the config's workspace
		let name = match &self.logged {
			Some(name) => name.clone(),
			None => {
				let config = std::fs::read_to_string(self.topping.join("sound_card_workspace_file.TPconfig")).ok()?;
				let config: Value = serde_json::from_str(&config).map_err(|e| log(&format!("TOPPING config not read: {e}"))).ok()?;
				config.get("LastWorkspaceOpened_E2x2_OTG")?.as_str()?.to_owned()
			}
		};
		Some(path_of(&self.topping, &name)).filter(|p| p.exists())
	}

	pub fn name(&mut self) -> Option<String> {
		name_of(&self.path()?)
	}
}
