//! The mixer screen's side of the program: commands from the page and what the page gets.
mod commands;
mod hub;
mod relay;
mod server;
mod view;
pub use commands::*;
pub use hub::*;
pub use relay::*;
pub use server::*;
pub use view::*;

use crate::app_block::AppGuard;
use crate::autosave::Autosave;
use crate::connection::Connection;
use crate::files::Folders;
use crate::settings::Settings;
use crate::workspace::{Names, OpenWorkspace, Watch};
use crate::world::World;

/// The address for OBS docks, with its port.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dock {
	Starting(u16),
	On(u16),
	Busy(u16),
}

/// The one set of values and everything that follows them.
pub struct Mixer {
	pub conn: Connection,
	pub names: Names,
	pub guard: AppGuard,
	pub open: OpenWorkspace,
	pub watch: Watch,
	pub settings: Settings,
	pub folders: Folders,
	pub world: Box<dyn World>,
	pub autosave: Autosave,
	/// The Stream Deck plugin owns the device: nothing but the settings may change.
	pub plugin_running: bool,
	pub dock: Dock,
	/// How the plugin is followed: "on", "old", "port-busy", or not at all.
	pub relay: Option<&'static str>,
}

impl Mixer {
	/// Nothing is sent or written yet, and the plugin counts as running until someone looked.
	pub fn new(folders: Folders, world: Box<dyn World>, now: u64) -> Self {
		let mut open = OpenWorkspace::new(folders.topping.clone());
		let settings = Settings::load(&folders.own);
		Self {
			conn: Connection::new(),
			names: Names::load(&folders, now),
			guard: AppGuard::load(&folders.own),
			watch: Watch::new(&mut open),
			open,
			dock: Dock::Starting(settings.port),
			settings,
			relay: None,
			world,
			autosave: Autosave::new(0),
			plugin_running: true,
			folders,
		}
	}

	/// The names follow the workspace of the values.
	pub fn sync_names(&mut self, now: u64) {
		self.names.sync(self.conn.space.as_deref(), self.conn.space_rev, self.conn.space_saved, now);
	}

	/// The TOPPING app was closed by force: the device gets our values again, and our file becomes the newest.
	pub fn app_closed(&mut self) {
		self.conn.resend();
		self.autosave.flush(self.conn.loaded, &self.conn.state, &self.folders.own, true);
	}
}
