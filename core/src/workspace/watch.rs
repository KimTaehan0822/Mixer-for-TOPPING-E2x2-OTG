use super::applog::OpenWorkspace;
use super::tpwork::{name_of, parse_workspace};
use crate::log::log;
use crate::state::MixerState;
use std::path::PathBuf;
use std::time::SystemTime;

/// The config and Run.log say which file is open; Windows reports no changes to Run.log while the app holds it open.
const OPEN_MS: u64 = 1000;
const FILE_MS: u64 = 250;
const SETTLE_MS: u64 = 300;
const OWN_MS: u64 = 2000;

type Look = Option<(PathBuf, SystemTime, u64)>;

/// Tells when the app saved its open workspace or switched to another. Only the open file counts: re-reading it for
/// another reason would undo unsaved changes.
pub struct Watch {
	path: Option<PathBuf>,
	seen: Look,
	open_at: u64,
	file_at: u64,
	settle: Option<u64>,
	/// What this program wrote and until when it counts: names can go to several files at once.
	own: Vec<(String, u64)>,
}

fn look(path: &Option<PathBuf>) -> Look {
	let path = path.as_ref()?;
	let m = std::fs::metadata(path).ok()?;
	Some((path.clone(), m.modified().ok()?, m.len()))
}

impl Watch {
	pub fn new(open: &mut OpenWorkspace) -> Self {
		let path = open.path();
		Self { seen: look(&path), path, open_at: 0, file_at: 0, settle: None, own: Vec::new() }
	}

	/// This text in the file is ours: it holds no new values, and reading them would undo unsaved changes.
	pub fn own_write(&mut self, text: String, now: u64) {
		self.own.push((text, now + OWN_MS));
	}

	/// The values and the workspace name, once after each change.
	pub fn poll(&mut self, open: &mut OpenWorkspace, now: u64) -> Option<(MixerState, Option<String>)> {
		if now >= self.open_at {
			self.open_at = now + OPEN_MS;
			self.path = open.path();
		}
		if now >= self.file_at {
			self.file_at = now + FILE_MS;
			let look = look(&self.path);
			if look != self.seen {
				self.settle = look.is_some().then_some(now + SETTLE_MS);
				self.seen = look;
			}
		}
		if self.settle.is_none_or(|at| now < at) {
			return None;
		}
		self.settle = None;
		let path = self.path.as_ref()?;
		let read = std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|text| {
			self.own.retain(|(_, until)| now < *until);
			if let Some(i) = self.own.iter().position(|(own, _)| *own == text) {
				self.own.remove(i);
				return Ok(None);
			}
			parse_workspace(&text).map(Some)
		});
		match read {
			Ok(Some(s)) => {
				log(&format!("workspace read: {}", path.display()));
				Some((s, name_of(path)))
			}
			Ok(None) => None,
			Err(e) => {
				// half-written file: wait for the next change
				log(&format!("workspace not read: {e}"));
				None
			}
		}
	}
}
