//! Everything outside of this program that its logic looks at or changes, so tests can use a made-up one.
use crate::connection::Port;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Seen {
	/// The TOPPING app runs; None = could not be found out.
	pub topping: Option<bool>,
	pub plugin: Plugin,
	/// The port the plugin's mixer screen listens on, found by its process, never by the number.
	pub plugin_port: Option<u16>,
}

/// Whether the Stream Deck plugin runs. Unsure also keeps this program away from the device: both must never write to it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Plugin {
	No,
	Unsure,
	Running,
}

/// The autostart values in the registry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunKey {
	Topping,
	Own,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum RunKind {
	String,
	ExpandString,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RunEntry {
	pub kind: RunKind,
	pub value: String,
}

pub trait World: Send {
	fn look(&mut self) -> Seen;
	/// Force-closes the TOPPING app: a normal exit would save its old values over the workspace. True once it is gone.
	fn kill_app(&mut self) -> bool;
	fn read_run(&mut self, key: RunKey) -> Result<Option<RunEntry>, String>;
	fn write_run(&mut self, key: RunKey, entry: &RunEntry) -> Result<(), String>;
	fn remove_run(&mut self, key: RunKey) -> Result<(), String>;
	fn open_device(&mut self) -> Option<Box<dyn Port>>;
}

/// The port a process listens on at 127.0.0.1, from (process, address, port) rows; the lowest when there are more.
pub fn listener_of(rows: &[(u32, [u8; 4], u16)], pid: u32) -> Option<u16> {
	rows.iter().filter(|r| r.0 == pid && r.1 == [127, 0, 0, 1]).map(|r| r.2).min()
}

/// Whether a node.exe is the Stream Deck plugin; None = could not be read.
pub fn is_plugin(image_path: Option<&str>, command_line: Option<&str>) -> Plugin {
	let when = |yes, answer| if yes { answer } else { Plugin::No };
	match (command_line.map(str::to_lowercase), image_path.map(str::to_lowercase)) {
		(Some(cmd), _) => when(cmd.contains("com.haeunga0822.topping-e2x2.sdplugin") && cmd.contains("-pluginuuid"), Plugin::Running),
		(None, Some(path)) => when(path.contains(r"\elgato\streamdeck\"), Plugin::Unsure),
		(None, None) => Plugin::Unsure,
	}
}

#[cfg(any(test, feature = "fake"))]
pub use fake::*;

#[cfg(any(test, feature = "fake"))]
mod fake {
	use super::*;
	use crate::protocol::Report;
	use std::sync::{Arc, Mutex, MutexGuard};

	/// Nothing here touches the real computer or device. Clones share the same state.
	#[derive(Clone)]
	pub struct FakeWorld(Arc<Mutex<Fake>>);

	pub struct Fake {
		pub topping: Option<bool>,
		pub plugin: Plugin,
		pub plugin_port: Option<u16>,
		pub kill_works: bool,
		pub topping_run: Option<RunEntry>,
		pub own_run: Option<RunEntry>,
		pub fail_write: bool,
		pub fail_remove: bool,
		/// The device is plugged in.
		pub device: bool,
		/// This program has the device open.
		pub open: bool,
		/// How often it was opened; the last one's port number.
		pub opened: u32,
		pub sent: Vec<Report>,
		/// What was done, in order: kill, write, remove, open, finish, close.
		pub calls: Vec<&'static str>,
	}

	impl FakeWorld {
		pub fn new() -> Self {
			Self(Arc::new(Mutex::new(Fake {
				topping: Some(false),
				plugin: Plugin::No,
				plugin_port: None,
				kill_works: true,
				topping_run: None,
				own_run: None,
				fail_write: false,
				fail_remove: false,
				device: true,
				open: false,
				opened: 0,
				sent: Vec::new(),
				calls: Vec::new(),
			})))
		}
		pub fn lock(&self) -> MutexGuard<'_, Fake> {
			self.0.lock().unwrap()
		}
	}
	impl Default for FakeWorld {
		fn default() -> Self {
			Self::new()
		}
	}

	impl Fake {
		fn run(&mut self, key: RunKey) -> &mut Option<RunEntry> {
			match key {
				RunKey::Topping => &mut self.topping_run,
				RunKey::Own => &mut self.own_run,
			}
		}
	}

	impl World for FakeWorld {
		fn look(&mut self) -> Seen {
			let w = self.lock();
			Seen { topping: w.topping, plugin: w.plugin, plugin_port: w.plugin_port }
		}
		fn kill_app(&mut self) -> bool {
			let mut w = self.lock();
			w.calls.push("kill");
			if w.kill_works {
				w.topping = Some(false);
			}
			w.kill_works
		}
		fn read_run(&mut self, key: RunKey) -> Result<Option<RunEntry>, String> {
			Ok(self.lock().run(key).clone())
		}
		fn write_run(&mut self, key: RunKey, entry: &RunEntry) -> Result<(), String> {
			let mut w = self.lock();
			if w.fail_write {
				return Err("denied".into());
			}
			w.calls.push("write");
			*w.run(key) = Some(entry.clone());
			Ok(())
		}
		fn remove_run(&mut self, key: RunKey) -> Result<(), String> {
			let mut w = self.lock();
			if w.fail_remove {
				return Err("denied".into());
			}
			w.calls.push("remove");
			*w.run(key) = None;
			Ok(())
		}
		fn open_device(&mut self) -> Option<Box<dyn Port>> {
			let mut w = self.lock();
			if !w.device {
				return None;
			}
			w.opened += 1;
			w.open = true;
			w.calls.push("open");
			Some(Box::new(FakePort(self.clone(), w.opened)))
		}
	}

	struct FakePort(FakeWorld, u32);
	impl Port for FakePort {
		fn send(&mut self, reports: &[Report]) {
			self.0.lock().sent.extend(reports);
		}
		fn finish(&mut self) {
			self.0.lock().calls.push("finish");
		}
		fn id(&self) -> u32 {
			self.1
		}
	}
	impl Drop for FakePort {
		fn drop(&mut self) {
			let mut w = self.0.lock();
			w.calls.push("close");
			w.open = w.opened != self.1 && w.open;
		}
	}
}
