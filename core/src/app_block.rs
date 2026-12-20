//! Optional: keeps the TOPPING app closed, so its remembered values cannot replace ours. The driver is not touched.
use crate::files::{read_copies, write_copies};
use crate::log::log;
use crate::world::{RunEntry, RunKey, World};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "app-block.json";
/// Checks without the app before an allowed one counts as closed: time to follow the file it saves on exit.
const GONE_CHECKS: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Block {
	Off,
	/// The app was already running when blocking began: the user decides.
	Ask,
	Blocking,
	/// Left alone until the user says so or it exits.
	Allowed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlockError {
	KillFailed,
	RunEntry,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
	pub running: bool,
	pub block: Block,
	/// ms since 1970
	pub closed_at: Option<u64>,
	pub error: Option<BlockError>,
}

#[derive(Clone, Default, Serialize)]
struct Stored {
	enabled: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	entry: Option<RunEntry>,
}

pub struct AppGuard {
	folders: [PathBuf; 2],
	stored: Stored,
	status: AppStatus,
	seen: bool,
	gone: u32,
	logged: String,
}

impl AppGuard {
	pub fn load(folders: &[PathBuf; 2]) -> Self {
		let parse = |text: &str| {
			let v: Value = serde_json::from_str(text).ok()?;
			Some(Stored { enabled: v.get("enabled")?.as_bool()?, entry: serde_json::from_value(v["entry"].clone()).ok() })
		};
		Self {
			folders: folders.clone(),
			stored: read_copies(folders, FILE).iter().find_map(|(text, _)| parse(text)).unwrap_or_default(),
			status: AppStatus { running: false, block: Block::Off, closed_at: None, error: None },
			seen: false,
			gone: 0,
			logged: String::new(),
		}
	}

	pub fn status(&self) -> AppStatus {
		self.status.clone()
	}
	pub fn blocking(&self) -> bool {
		self.status.block == Block::Blocking
	}

	pub fn start(&mut self, running: bool, w: &mut dyn World) {
		self.status.running = running;
		if self.stored.enabled {
			self.ask_or_block();
			self.purge(w);
		} else {
			self.restore(w);
		}
	}

	/// Once a second. True: the app was closed just now, so the device needs our values again.
	pub fn tick(&mut self, running: bool, w: &mut dyn World) -> bool {
		self.status.running = running;
		match self.status.block {
			Block::Ask | Block::Allowed if running => {
				self.seen = true;
				self.gone = 0;
			}
			Block::Ask | Block::Allowed if self.seen => {
				self.gone += 1;
				if self.gone >= GONE_CHECKS {
					self.status.block = Block::Blocking;
					self.purge(w);
				}
			}
			Block::Blocking if running => return self.close(w),
			_ => {}
		}
		false
	}

	/// Turns blocking on. The app's autostart value is stored first; when that fails nothing is changed.
	pub fn enable(&mut self, w: &mut dyn World) -> Result<(), String> {
		if self.status.block != Block::Off {
			return Ok(());
		}
		let mut take = || {
			let entry = w.read_run(RunKey::Topping)?;
			self.save(Stored { enabled: true, entry: entry.clone().or(self.stored.entry.clone()) })?;
			if entry.is_some() { w.remove_run(RunKey::Topping) } else { Ok(()) }
		};
		if let Err(e) = take() {
			if self.stored.enabled {
				// the value stays stored; start() puts it back if it is gone
				let _ = self.save(Stored { enabled: false, ..self.stored.clone() });
			}
			self.status.error = Some(BlockError::RunEntry);
			return Err(e);
		}
		self.status.error = None;
		self.status.running = w.look().topping.unwrap_or(true);
		self.ask_or_block();
		Ok(())
	}

	pub fn disable(&mut self, w: &mut dyn World) {
		self.status.block = Block::Off;
		if let Err(e) = self.save(Stored { enabled: false, ..self.stored.clone() }) {
			self.log(e);
		}
		self.restore(w);
	}

	/// Leaves the app alone from now on, also one that is started later.
	pub fn allow(&mut self) {
		if self.status.block != Block::Off {
			self.status.block = Block::Allowed;
			self.seen = false;
			self.gone = 0;
		}
	}

	pub fn resume(&mut self) {
		if self.status.block == Block::Allowed {
			self.status.block = Block::Blocking;
		}
	}

	/// Closes the app now; with the option on, blocking (again) begins. True as in `tick`.
	pub fn close_app(&mut self, w: &mut dyn World) -> bool {
		if self.status.block != Block::Off {
			self.status.block = Block::Blocking;
		}
		self.close(w)
	}

	/// A running app is asked about first.
	fn ask_or_block(&mut self) {
		self.status.block = if self.status.running { Block::Ask } else { Block::Blocking };
		self.seen = true;
		self.gone = 0;
	}

	fn close(&mut self, w: &mut dyn World) -> bool {
		self.status.running = !w.kill_app();
		if self.status.running {
			self.status.error = Some(BlockError::KillFailed);
			self.log("the TOPPING app did not close".into());
			return false;
		}
		if self.status.error == Some(BlockError::KillFailed) {
			self.status.error = None;
		}
		self.logged.clear();
		self.status.closed_at = Some(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64));
		self.purge(w);
		true
	}

	/// Removes the app's autostart value while the option is on (the app may make it again when it runs).
	fn purge(&mut self, w: &mut dyn World) {
		if !self.stored.enabled {
			return;
		}
		let mut take = || {
			if let Some(entry) = w.read_run(RunKey::Topping)? {
				self.save(Stored { enabled: true, entry: Some(entry) })?;
				w.remove_run(RunKey::Topping)?;
				if self.status.error == Some(BlockError::RunEntry) {
					self.status.error = None;
				}
			}
			Ok(())
		};
		if let Err(e) = take() {
			self.status.error = Some(BlockError::RunEntry);
			self.log(e);
		}
	}

	/// Puts the stored autostart value back, unless there is one already; kept for the next start when that fails.
	fn restore(&mut self, w: &mut dyn World) {
		let Some(entry) = self.stored.entry.clone() else { return };
		let mut put = || {
			if w.read_run(RunKey::Topping)?.is_none() {
				w.write_run(RunKey::Topping, &entry)?;
			}
			self.save(Stored::default())
		};
		if let Err(e) = put() {
			self.status.error = Some(BlockError::RunEntry);
			self.log(e);
		} else {
			self.status.error = None;
		}
	}

	fn save(&mut self, stored: Stored) -> Result<(), String> {
		if !write_copies(&self.folders, FILE, &serde_json::to_string(&stored).expect("plain fields"), false) {
			return Err("the app block setting could not be saved".into());
		}
		self.stored = stored;
		Ok(())
	}

	/// The check runs every second, so the same message is logged once.
	fn log(&mut self, message: String) {
		if message != self.logged {
			log(&message);
			self.logged = message;
		}
	}
}
