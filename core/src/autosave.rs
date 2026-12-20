//! The device never reports its mixer values, so the last ones are kept in a file and sent again at the next start.
use crate::files::{read_copies, write_copies};
use crate::protocol::db_to_raw;
use crate::state::{ChannelId, MixerState, RouteId, SourceId};
use std::path::PathBuf;

const FILE: &str = "mixer-state.json";
const SAVE_MS: u64 = 1000;

#[derive(Clone, PartialEq, Debug)]
pub struct Saved {
	pub state: MixerState,
	/// File time, ms since 1970.
	pub saved_at: f64,
	/// The workspace the values belong to.
	pub space: Option<String>,
}

/// None when anything is missing or wrong: half a state must never reach the device.
pub fn parse_saved(json: &str) -> Option<MixerState> {
	let mut s: MixerState = serde_json::from_str(json).ok()?;
	if s.outputs.out12.gain_btn.is_none() || s.outputs.mobile.gain_btn.is_none() {
		return None;
	}
	let (volume, gain) = (db_to_raw(12.0), db_to_raw(20.0));
	for id in RouteId::ALL {
		let r = s.route_mut(id);
		SourceId::from_code(r.source)?;
		(r.vol_l, r.vol_r) = (r.vol_l.clamp(0.0, volume), r.vol_r.clamp(0.0, volume));
	}
	for mix in 0..4 {
		for id in ChannelId::ALL {
			let c = s.channel_mut(mix, id);
			(c.vol_l, c.vol_r) = (c.vol_l.clamp(0.0, volume), c.vol_r.clamp(0.0, volume));
			(c.pan_l, c.pan_r) = (c.pan_l.clamp(0.0, 1.0), c.pan_r.clamp(0.0, 1.0));
		}
	}
	let i = &mut s.inputs;
	for input in [&mut i.in1, &mut i.in2, &mut i.mobile, &mut i.in4] {
		input.gain = input.gain.clamp(0.0, gain);
	}
	Some(s)
}

/// The newest usable copy, of this program or of the plugin: both use the same files.
pub fn load_saved(folders: &[PathBuf; 2]) -> Option<Saved> {
	let (state, saved_at) = read_copies(folders, FILE).iter().find_map(|(text, at)| Some((parse_saved(text)?, *at)))?;
	let space = read_copies(folders, "names.json").iter().find_map(|(text, _)| serde_json::from_str::<serde_json::Value>(text).ok());
	Some(Saved { state, saved_at, space: space.and_then(|v| Some(v.get("current")?.as_str()?.to_owned())) })
}

/// Saves one second after the first change.
pub struct Autosave {
	seen: u64,
	due: Option<u64>,
}

impl Autosave {
	pub fn new(rev: u64) -> Self {
		Self { seen: rev, due: None }
	}

	pub fn tick(&mut self, rev: u64, loaded: bool, s: &MixerState, folders: &[PathBuf; 2], now: u64) {
		if rev != self.seen {
			self.seen = rev;
			self.due.get_or_insert(now + SAVE_MS);
		}
		if self.due.is_some_and(|due| now >= due) {
			self.flush(loaded, s, folders, false);
		}
	}

	/// `force` renews the file time even when nothing changed.
	pub fn flush(&mut self, loaded: bool, s: &MixerState, folders: &[PathBuf; 2], force: bool) {
		self.due = None;
		// without a loaded workspace the state is made-up defaults
		if loaded {
			write_copies(folders, FILE, &serde_json::to_string(s).expect("numbers and flags"), force);
		}
	}

	/// Saves what still waits, also a change that no tick has seen.
	pub fn stop(&mut self, rev: u64, loaded: bool, s: &MixerState, folders: &[PathBuf; 2]) {
		if self.due.is_some() || rev != self.seen {
			self.flush(loaded, s, folders, false);
		}
	}

	/// Drops what still waits: written late, old values would look like the newest.
	pub fn discard(&mut self) {
		self.due = None;
	}
}
