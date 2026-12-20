//! The one thread that owns the values and the files. It decides which values count at the start, and steps back while the
//! Stream Deck plugin runs: only one program may remember the values and send them.
use crate::app_block::{AppGuard, AppStatus};
use crate::autosave::{Autosave, Saved, load_saved};
use crate::connection::Connection;
use crate::device::DeviceEvent;
use crate::files::{Folders, saved_at};
use crate::log::log;
use crate::settings::{Settings, WindowPlace};
use crate::state::MixerState;
use crate::web::{Dock, Hub, Mixer, Refusal, Relayed, run_command, state_view};
use crate::workspace::{Names, OpenWorkspace, Watch, list_workspaces, name_of, parse_workspace};
use crate::world::{Plugin, World};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};

const LOOK_MS: u64 = 1000;
/// The plugin must be gone this long: its short restarts are no reason to step in.
const PLUGIN_GONE_MS: u64 = 5000;
const RECONNECT_MS: u64 = 5000;
const STATE_MS: u64 = 30;
const METER_MS: u64 = 68;
const LIST_MS: u64 = 5000;
/// Between two ticks, with a screen open and without.
const TICK_MS: u64 = 20;
const IDLE_TICK_MS: u64 = 100;

pub enum Start {
	Send(Saved),
	/// The TOPPING app owns the values: the device already has them.
	Take(MixerState, Option<String>),
	Nothing,
}

/// The workspace file the TOPPING app has open.
pub struct OpenFile {
	/// None when it cannot be read.
	pub state: Option<(MixerState, Option<String>)>,
	pub saved_at: Option<f64>,
}

impl OpenFile {
	fn read(open: &mut OpenWorkspace) -> Self {
		let Some(path) = open.path() else { return Self { state: None, saved_at: None } };
		let state = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse_workspace(&t));
		let state = state.map_err(|e| log(&format!("workspace not read: {e}"))).ok();
		Self { state: state.map(|s| (s, name_of(&path))), saved_at: saved_at(&path).ok() }
	}
}

/// `after_plugin`: the plugin ran until now, so its values are the ones on the device, whatever the file times say
/// (it sends its values at its start without writing them again).
pub fn choose_start(app_running: bool, own: Option<Saved>, plugin: Option<Saved>, after_plugin: bool, file: OpenFile) -> Start {
	if app_running {
		return file.state.map_or(Start::Nothing, |(s, name)| Start::Take(s, name));
	}
	let saved = match (own, plugin) {
		(Some(own), Some(plugin)) => Some(if after_plugin || plugin.saved_at > own.saved_at { plugin } else { own }),
		(own, plugin) => own.or(plugin),
	};
	let time = file.saved_at.unwrap_or(0.0);
	match (saved, file.state) {
		// a newer workspace file means the app was used while this program was not running
		(Some(saved), Some(_)) if saved.saved_at >= time => Start::Send(saved),
		(_, Some((state, space))) => Start::Send(Saved { state, saved_at: time, space }),
		(Some(saved), None) => Start::Send(saved),
		(None, None) => Start::Nothing,
	}
}

fn saved_time(folders: &[PathBuf; 2]) -> Option<f64> {
	load_saved(folders).map(|s| s.saved_at)
}

pub enum Msg {
	Command(Value, oneshot::Sender<Result<(), Refusal>>),
	/// A screen opened; it gets the messages as Server-Sent Events.
	Join(mpsc::Sender<Arc<str>>),
	Device(DeviceEvent),
	Dock(Dock),
	/// Where the window was left.
	Window(WindowPlace),
	TrayTold,
	Relay(Relayed),
	Quit(std::sync::mpsc::Sender<()>),
}

/// What the window and the dock's address follow.
#[derive(Clone, PartialEq, Debug)]
pub struct Shared {
	pub port: u16,
	pub language: &'static str,
	pub window: Option<WindowPlace>,
	pub tray_told: bool,
	/// The port of the plugin's mixer screen while the plugin runs and has one.
	pub relay: Option<u16>,
	/// That port while it is followed: commands other than settings go there.
	pub relaying: Option<u16>,
}

/// What changes the state on the screens without a command.
type Mark = (u64, bool, u64, bool, AppStatus, bool, Option<&'static str>);

pub struct Engine {
	pub mixer: Mixer,
	pub hub: Hub,
	locale: String,
	shared: watch::Sender<Shared>,
	/// Whether someone looked for the plugin yet, and since when it is gone.
	looked: bool,
	gone_since: Option<u64>,
	/// The device was ours at least once.
	started: bool,
	/// The plugin was really seen since the device was ours last, and the time of its file when we let go.
	plugin_ran: bool,
	plugin_saved: Option<f64>,
	app_running: bool,
	look_at: u64,
	reconnect_at: u64,
	meters_at: u64,
	list_at: u64,
	mark: Option<Mark>,
	/// The plugin's last state while it is followed, a port of it that has no mixer screen, and whether it has no port.
	relay_state: Option<Value>,
	old: Option<u16>,
	port_busy: bool,
	state_at: Option<u64>,
	done: bool,
}

impl Engine {
	pub fn new(folders: Folders, world: Box<dyn World>, windows_locale: String) -> (Self, watch::Receiver<Shared>) {
		let mut mixer = Mixer::new(folders, world, 0);
		if let Ok(exe) = std::env::current_exe() {
			crate::web::fix_autostart(&mut mixer, &exe, |p| p.exists());
		}
		let (shared, rx) = watch::channel(share(&mixer.settings, &windows_locale));
		let engine = Self {
			mixer,
			hub: Hub::default(),
			locale: windows_locale,
			shared,
			looked: false,
			gone_since: None,
			started: false,
			plugin_ran: false,
			plugin_saved: None,
			app_running: true,
			look_at: 0,
			reconnect_at: 0,
			meters_at: 0,
			list_at: 0,
			mark: None,
			relay_state: None,
			old: None,
			port_busy: false,
			state_at: None,
			done: false,
		};
		(engine, rx)
	}

	pub fn handle(&mut self, m: Msg, now: u64) {
		match m {
			Msg::Command(body, reply) => {
				let result = run_command(&mut self.mixer, &body, now);
				let workspace = result.is_ok() && body["op"] == "workspace";
				let _ = reply.send(result);
				self.settings_changed();
				self.show(now);
				if workspace {
					self.push_list();
				}
			}
			Msg::Join(screen) => {
				self.push_state();
				self.push_meters();
				self.push_list();
				self.hub.join(screen);
			}
			Msg::Device(DeviceEvent::Data(id, bytes)) if self.mixer.conn.port_id() == Some(id) => self.mixer.conn.on_data(&bytes, now),
			Msg::Device(DeviceEvent::Gone(id)) if self.mixer.conn.port_id() == Some(id) => self.mixer.conn.detach(),
			Msg::Device(_) => {}
			Msg::Dock(dock) => {
				self.mixer.dock = dock;
				self.show(now);
			}
			Msg::Window(place) => self.keep(|s| s.window = Some(place)),
			Msg::TrayTold => self.keep(|s| s.tray_told = true),
			Msg::Relay(r) => self.relay(r, now),
			Msg::Quit(done) => {
				self.quit(now);
				self.done = true;
				let _ = done.send(());
			}
		}
	}

	pub fn tick(&mut self, now: u64) {
		if now >= self.look_at {
			self.look_at = now + LOOK_MS;
			self.look(now);
		}
		if !self.mixer.plugin_running {
			self.work(now);
		}
		self.screens(now);
	}

	/// Nothing is written while the plugin runs: late, our values would look like the newest.
	pub fn quit(&mut self, now: u64) {
		let m = &mut self.mixer;
		if !m.plugin_running {
			m.sync_names(now);
			m.autosave.stop(m.conn.rev, m.conn.loaded, &m.conn.state, &m.folders.own);
			m.names.flush();
		}
		m.conn.finish();
	}

	fn look(&mut self, now: u64) {
		let m = &mut self.mixer;
		let seen = m.world.look();
		self.app_running = seen.topping.unwrap_or(true);
		let first = !std::mem::replace(&mut self.looked, true);
		let follow = if seen.plugin == Plugin::Running { seen.plugin_port } else { None };
		self.port_busy = seen.plugin == Plugin::Running && follow.is_none();
		self.shared.send_if_modified(|s| {
			let moved = s.relay != follow;
			if moved {
				(s.relay, s.relaying) = (follow, None);
			}
			moved
		});
		self.name_relay();
		let m = &mut self.mixer;
		if seen.plugin != Plugin::No {
			self.gone_since = None;
			if !m.plugin_running {
				log(&format!("the device is left to the Stream Deck plugin: {:?}", seen.plugin));
				m.conn.detach();
				m.plugin_running = true;
				m.names.flush();
				self.plugin_saved = saved_time(&m.folders.plugin);
			}
			if seen.plugin == Plugin::Running && !std::mem::replace(&mut self.plugin_ran, true) {
				m.autosave.discard();
			}
			return;
		}
		if m.plugin_running {
			let since = *self.gone_since.get_or_insert(now);
			if first || now - since >= PLUGIN_GONE_MS {
				let ran = std::mem::take(&mut self.plugin_ran) || (self.started && saved_time(&m.folders.plugin) != self.plugin_saved);
				if self.started && !ran { self.go_on(now) } else { self.start(ran, now) }
			}
		} else if seen.topping.is_some() && m.guard.tick(self.app_running, m.world.as_mut()) {
			self.app_running = false;
			m.app_closed();
		}
	}

	/// It was never the plugin, only a look that failed: our values still count, also one that was not saved yet.
	fn go_on(&mut self, now: u64) {
		let m = &mut self.mixer;
		log("no plugin ran: going on");
		if let Some(port) = m.world.open_device() {
			m.conn.attach(port, true, now);
		}
		m.plugin_running = false;
		self.reconnect_at = now + RECONNECT_MS;
	}

	/// Takes the values that count, then the device. Everything is read anew: files may have changed meanwhile.
	fn start(&mut self, after_plugin: bool, now: u64) {
		self.started = true;
		let m = &mut self.mixer;
		let own = &m.folders.own.clone();
		let chosen = choose_start(self.app_running, load_saved(own), load_saved(&m.folders.plugin), after_plugin, OpenFile::read(&mut m.open));
		m.conn = Connection::new();
		let send = match chosen {
			Start::Send(saved) => {
				let space = saved.space.or_else(|| m.open.name());
				m.conn.take(saved.state, space);
				true
			}
			Start::Take(state, space) => {
				m.conn.take(state, space);
				false
			}
			Start::Nothing => false,
		};
		log(&format!("start: after the plugin {after_plugin}, TOPPING app runs {}, values sent {send}, workspace {:?}", self.app_running, m.conn.space));
		if let Some(port) = m.world.open_device() {
			m.conn.attach(port, send, now);
		}
		m.watch = Watch::new(&mut m.open);
		m.autosave = Autosave::new(m.conn.rev);
		if after_plugin {
			// the plugin's values are ours from now on; our older file would win by its date at the next start
			m.autosave.flush(m.conn.loaded, &m.conn.state, own, true);
		}
		m.names = Names::load(&m.folders, now);
		m.sync_names(now);
		m.guard = AppGuard::load(own);
		m.guard.start(self.app_running, m.world.as_mut());
		m.plugin_running = false;
		self.reconnect_at = now + RECONNECT_MS;
	}

	fn work(&mut self, now: u64) {
		let m = &mut self.mixer;
		// a blocked app rewrites its file within a second of starting
		if let Some((state, name)) = m.watch.poll(&mut m.open, now)
			&& !m.guard.blocking()
		{
			m.conn.follow(state, name);
		}
		if now >= self.reconnect_at {
			self.reconnect_at = now + RECONNECT_MS;
			if !m.conn.loaded
				&& let Some((state, name)) = OpenFile::read(&mut m.open).state
			{
				m.conn.take(state, name);
			}
			if !m.conn.online()
				&& let Some(port) = m.world.open_device()
			{
				m.conn.attach(port, true, now);
			}
		}
		m.sync_names(now);
		for text in m.names.tick(self.app_running, now) {
			m.watch.own_write(text, now);
		}
		m.autosave.tick(m.conn.rev, m.conn.loaded, &m.conn.state, &m.folders.own, now);
		m.conn.check_meters(now);
	}

	fn screens(&mut self, now: u64) {
		if self.hub.screens() == 0 {
			return;
		}
		let m = &self.mixer;
		let mark = (m.conn.rev, m.conn.online(), m.conn.space_rev, m.names.failed(), m.guard.status(), m.plugin_running, m.relay);
		if self.mark.as_ref() != Some(&mark) {
			self.mark = Some(mark);
			self.show(now);
		}
		if now >= self.list_at {
			self.list_at = now + LIST_MS;
			self.push_list();
			self.show(now); // the workspace the app has open may have changed as well
		}
		if self.state_at.is_some_and(|at| now >= at) {
			self.push_state();
		}
		if now >= self.meters_at {
			self.meters_at = now + METER_MS;
			self.push_meters();
		}
	}

	/// The state goes to the screens in a moment, so quick changes arrive as one.
	fn show(&mut self, now: u64) {
		self.state_at.get_or_insert(now + STATE_MS);
	}
	fn push_state(&mut self) {
		self.state_at = None;
		let mut state = state_view(&mut self.mixer, &self.locale);
		if self.relaying().is_some() {
			// the plugin's values, with what is ours
			let Some(mut plugin) = self.relay_state.clone() else { return };
			plugin["program"] = state["program"].take();
			plugin["language"] = state["language"].take();
			state = plugin;
		}
		self.hub.push("state", &state);
	}
	fn push_meters(&mut self) {
		if self.relaying().is_some() {
			return;
		}
		self.hub.push("meters", &json!(self.mixer.conn.levels()));
	}
	fn push_list(&mut self) {
		if self.relaying().is_some() {
			return;
		}
		self.hub.push("workspaces", &json!(list_workspaces(&self.mixer.folders.topping)));
	}

	fn relaying(&self) -> Option<u16> {
		self.shared.borrow().relaying
	}
	fn name_relay(&mut self) {
		let follow = self.shared.borrow().relay;
		self.mixer.relay = if self.relaying().is_some() {
			Some("on")
		} else if follow.is_some() && self.old == follow {
			Some("old")
		} else if self.port_busy {
			Some("port-busy")
		} else {
			None
		};
	}
	fn relay(&mut self, r: Relayed, now: u64) {
		let (follow, relaying) = (self.shared.borrow().relay, self.relaying());
		let set = |on: Option<u16>| self.shared.send_if_modified(|s| std::mem::replace(&mut s.relaying, on) != on);
		match r {
			Relayed::On(port) if follow == Some(port) => {
				set(Some(port));
				self.old = None;
			}
			Relayed::Old(port) if follow == Some(port) => {
				set(None);
				self.old = Some(port);
				self.relay_state = None;
			}
			Relayed::Lost(port) if relaying == Some(port) => {
				set(None);
				self.relay_state = None;
				self.push_meters();
				self.push_list();
			}
			Relayed::Event(port, event, v) if relaying == Some(port) => match event.as_str() {
				"state" => self.relay_state = Some(v),
				"meters" => return self.hub.push("meters", &v),
				"workspaces" => return self.hub.push("workspaces", &v),
				_ => return,
			},
			_ => return,
		}
		self.name_relay();
		self.show(now);
	}

	fn keep(&mut self, f: impl FnOnce(&mut Settings)) {
		f(&mut self.mixer.settings);
		self.mixer.settings.save(&self.mixer.folders.own);
		self.settings_changed();
	}
	fn settings_changed(&self) {
		let mut next = share(&self.mixer.settings, &self.locale);
		self.shared.send_if_modified(|s| {
			(next.relay, next.relaying) = (s.relay, s.relaying);
			std::mem::replace(s, next.clone()) != next
		});
	}
}

fn share(s: &Settings, locale: &str) -> Shared {
	Shared { port: s.port, language: s.shown(locale), window: s.window, tray_told: s.tray_told, relay: None, relaying: None }
}

/// Runs the engine until Quit.
pub fn spawn(mut engine: Engine, rx: Receiver<Msg>) -> JoinHandle<()> {
	std::thread::spawn(move || {
		let start = Instant::now();
		let now = || start.elapsed().as_millis() as u64;
		engine.tick(0); // the screens must not be refused because nobody looked for the plugin yet
		let mut tick_at = now() + TICK_MS;
		while !engine.done {
			match rx.recv_timeout(Duration::from_millis(tick_at.saturating_sub(now()))) {
				Ok(m) => engine.handle(m, now()),
				Err(RecvTimeoutError::Timeout) => {}
				Err(RecvTimeoutError::Disconnected) => return engine.quit(now()),
			}
			if !engine.done && now() >= tick_at {
				engine.tick(now());
				tick_at = now() + if engine.hub.screens() > 0 { TICK_MS } else { IDLE_TICK_MS };
			}
		}
	})
}
