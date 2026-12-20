use super::*;
use crate::app_block::Block;
use crate::autosave::{Saved, load_saved};
use crate::device::DeviceEvent;
use crate::engine::*;
use crate::files::write_copies;
use crate::protocol::db_to_raw;
use crate::state::*;
use crate::web::{Dock, Refusal, Relayed};
use crate::workspace::{parse_workspace, write_workspace};
use crate::world::*;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, watch};

fn with_out(vol_l: f64) -> MixerState {
	let mut s = MixerState::default();
	s.outputs.out12.vol_l = vol_l;
	s
}
fn volume(s: &MixerState) -> f64 {
	s.outputs.out12.vol_l
}

// --- which values count at the start ---

fn saved(vol: f64, saved_at: f64) -> Option<Saved> {
	Some(Saved { state: with_out(vol), saved_at, space: None })
}
fn file(vol: f64, saved_at: f64) -> OpenFile {
	OpenFile { state: Some((with_out(vol), Some("App".into()))), saved_at: Some(saved_at) }
}
const NO_FILE: OpenFile = OpenFile { state: None, saved_at: None };
/// The volume that is sent; negative: taken without sending; None: nothing.
fn chosen(start: Start) -> Option<f64> {
	match start {
		Start::Send(s) => Some(volume(&s.state)),
		Start::Take(s, _) => Some(-volume(&s)),
		Start::Nothing => None,
	}
}

#[test]
fn newest_of_ours_the_plugins_and_the_workspace_is_sent() {
	for (own, plugin, workspace, want) in
		[(3.0, 2.0, 1.0, 1.0), (3.0, 1.0, 2.0, 1.0), (2.0, 3.0, 1.0, 2.0), (1.0, 3.0, 2.0, 2.0), (2.0, 1.0, 3.0, 3.0), (1.0, 2.0, 3.0, 3.0)]
	{
		assert_eq!(chosen(choose_start(false, saved(1.0, own), saved(2.0, plugin), false, file(3.0, workspace))), Some(want), "{own} {plugin} {workspace}");
	}
}

#[test]
fn after_the_plugin_its_values_win_even_when_ours_are_newer() {
	assert_eq!(chosen(choose_start(false, saved(1.0, 9.0), saved(2.0, 5.0), true, file(3.0, 4.0))), Some(2.0));
	assert_eq!(chosen(choose_start(false, saved(1.0, 9.0), saved(2.0, 5.0), true, file(3.0, 6.0))), Some(3.0));
	assert_eq!(chosen(choose_start(false, saved(1.0, 9.0), None, true, file(3.0, 4.0))), Some(1.0));
}

#[test]
fn a_newer_workspace_that_cannot_be_read_falls_back_to_the_autosave() {
	assert_eq!(chosen(choose_start(false, saved(1.0, 1.0), None, false, OpenFile { state: None, saved_at: Some(2.0) })), Some(1.0));
	assert_eq!(chosen(choose_start(false, None, None, false, file(3.0, 1.0))), Some(3.0));
	assert_eq!(chosen(choose_start(false, None, None, false, NO_FILE)), None);
}

#[test]
fn while_the_topping_app_runs_its_file_is_taken_and_nothing_sent() {
	assert_eq!(chosen(choose_start(true, saved(1.0, 9.0), saved(2.0, 9.0), false, file(3.0, 1.0))), Some(-3.0));
	assert_eq!(chosen(choose_start(true, saved(1.0, 9.0), None, true, NO_FILE)), None);
}

// --- the engine with a made-up world ---

struct T {
	p: Place,
	w: FakeWorld,
	e: Engine,
	shared: watch::Receiver<Shared>,
	now: u64,
}
impl T {
	/// `prepare` sets up the files and the world before the program starts.
	fn new(prepare: impl FnOnce(&Place, &FakeWorld)) -> Self {
		let (p, w) = (Place::new(), FakeWorld::new());
		for name in ["App", "Other"] {
			set_time(&p.path(name), 1_000_000);
		}
		prepare(&p, &w);
		let (e, shared) = Engine::new(p.folders.clone(), Box::new(w.clone()), "ko-KR".into());
		let mut t = Self { p, w, e, shared, now: 0 };
		t.e.tick(0);
		t
	}
	/// Ticks every 20 ms for so many ms.
	fn run(&mut self, ms: u64) {
		for _ in 0..ms / 20 {
			self.now += 20;
			self.e.tick(self.now);
		}
	}
	fn command(&mut self, body: Value) -> Result<(), Refusal> {
		let (tx, mut rx) = oneshot::channel();
		self.e.handle(Msg::Command(body, tx), self.now);
		rx.try_recv().unwrap()
	}
	fn vol(&mut self, db: i32) {
		self.command(json!({ "op": "vol", "kind": "output", "channel": "out12", "db": db })).unwrap();
	}
	fn data(&mut self, port: u32, text: &str) {
		self.e.handle(Msg::Device(DeviceEvent::Data(port, unhex(text).try_into().unwrap())), self.now);
	}
	fn state(&self) -> &MixerState {
		&self.e.mixer.conn.state
	}
	fn sent(&self) -> Vec<Report> {
		self.w.lock().sent.clone()
	}
	fn forget(&self) {
		let mut w = self.w.lock();
		w.sent.clear();
		w.calls.clear();
	}
	fn plugin(&self, on: bool) {
		let mut w = self.w.lock();
		w.topping = w.topping.or(Some(false));
		w.plugin = if on { Plugin::Running } else { Plugin::No };
	}
	fn unsure(&self) {
		unsure(&self.w);
	}
	fn screen(&mut self) -> Screen {
		let (tx, rx) = mpsc::channel(64);
		self.e.handle(Msg::Join(tx), self.now);
		Screen(rx)
	}
}
/// The process list cannot be read.
fn unsure(w: &FakeWorld) {
	let mut w = w.lock();
	(w.topping, w.plugin) = (None, Plugin::Unsure);
}
/// The autosave of this program or of the plugin, with its file time.
fn autosaved(folders: &[PathBuf; 2], s: &MixerState, time: u64) {
	write_copies(folders, "mixer-state.json", &serde_json::to_string(s).unwrap(), false);
	for f in folders {
		set_time(&f.join("mixer-state.json"), time);
	}
}
/// The files of a folder with their texts and times.
fn contents(folders: &[PathBuf; 2]) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
	let files = folders.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().map(|f| f.unwrap().path());
	files.map(|f| (f.clone(), std::fs::read(&f).unwrap(), std::fs::metadata(&f).unwrap().modified().unwrap())).collect()
}

struct Screen(mpsc::Receiver<Arc<str>>);
impl Screen {
	/// What came since the last call: event name and value.
	fn read(&mut self) -> Vec<(String, Value)> {
		let mut out = Vec::new();
		while let Ok(m) = self.0.try_recv() {
			let (event, data) = m.strip_prefix("event: ").unwrap().strip_suffix("\n\n").unwrap().split_once("\ndata: ").unwrap();
			out.push((event.to_owned(), serde_json::from_str(data).unwrap()));
		}
		out
	}
	fn states(&mut self) -> Vec<Value> {
		self.read().into_iter().filter(|e| e.0 == "state").map(|e| e.1).collect()
	}
}

#[test]
fn the_start_sends_the_autosave_in_full() {
	let t = T::new(|p, _| autosaved(&p.folders.own, &with_out(1000.0), 2_000_000));
	assert_eq!(t.sent(), state_reports(&with_out(1000.0)));
	assert_eq!(t.e.mixer.conn.space.as_deref(), Some("App"));
}

#[test]
fn a_newer_workspace_file_is_sent_instead() {
	let t = T::new(|p, _| autosaved(&p.folders.own, &with_out(1000.0), 500_000));
	assert_eq!(hexes(&t.sent()), startup_reports());
}

#[test]
fn topping_running_or_unknown_sends_nothing() {
	for topping in [Some(true), None] {
		let mut t = T::new(|p, w| {
			autosaved(&p.folders.own, &with_out(1000.0), 2_000_000);
			w.lock().topping = topping;
		});
		t.run(7000);
		assert_eq!(*t.state(), parse_workspace(&fixture("workspace.TPwork")).unwrap());
		assert!(t.sent().is_empty() && t.e.mixer.conn.online());
	}
}

#[test]
fn without_any_values_nothing_is_sent_and_the_workspace_is_tried_every_5_s() {
	let mut t = T::new(|p, _| p.write("App", "{"));
	t.run(6000);
	assert!(!t.e.mixer.conn.loaded && t.sent().is_empty());
	assert_eq!(t.command(json!({ "op": "vol", "kind": "output", "channel": "out12", "db": 0 })).unwrap_err().code, "not-loaded");
	t.p.write("App", &fixture("workspace.TPwork"));
	t.run(5100);
	assert!(t.e.mixer.conn.loaded && t.sent().is_empty());
}

#[test]
fn a_device_that_comes_back_gets_everything_once() {
	let mut t = T::new(|_, w| w.lock().device = false);
	assert!(!t.e.mixer.conn.online());
	t.w.lock().device = true;
	t.run(5100);
	assert_eq!(t.sent().len(), 138);
	t.vol(-10);
	t.forget();
	t.e.handle(Msg::Device(DeviceEvent::Gone(1)), t.now);
	assert!(!t.e.mixer.conn.online());
	t.run(5100);
	assert_eq!(t.sent(), state_reports(t.state()));
	// a late word of the port before
	t.e.handle(Msg::Device(DeviceEvent::Gone(1)), t.now);
	assert!(t.e.mixer.conn.online());
	let rev = t.e.mixer.conn.rev;
	t.data(1, "22332001012103000000014cc1667700");
	assert_eq!(t.e.mixer.conn.rev, rev);
	t.data(2, "22332001012103000000014cc1667700");
	assert_eq!(t.e.mixer.conn.rev, rev + 1);
}

#[test]
fn a_change_is_autosaved_after_a_second() {
	let mut t = T::new(|_, _| {});
	t.vol(-10);
	t.run(900);
	assert!(load_saved(&t.p.folders.own).is_none());
	t.run(200);
	assert_eq!(load_saved(&t.p.folders.own).unwrap().state, *t.state());
}

#[test]
fn a_save_of_the_topping_app_is_followed_but_not_while_blocking() {
	let other = write_workspace(&with_out(db_to_raw(-20.0)), &fixture("workspace.TPwork")).unwrap();
	let mut t = T::new(|_, _| {});
	let before = t.state().clone();
	t.forget();
	t.p.write("App", &other);
	t.run(1500);
	assert_eq!(volume(t.state()), db_to_raw(-20.0));
	assert_eq!(t.sent(), diff_reports(&before, t.state()));
	t.command(json!({ "op": "app", "action": "block" })).unwrap();
	t.forget();
	t.p.write("App", &fixture("workspace.TPwork"));
	t.run(3000);
	assert_eq!(volume(t.state()), db_to_raw(-20.0));
	assert!(t.sent().is_empty());
}

#[test]
fn a_blocked_app_is_closed_and_the_device_gets_our_values_again() {
	let mut t = T::new(|_, _| {});
	t.command(json!({ "op": "app", "action": "block" })).unwrap();
	t.forget();
	t.w.lock().topping = Some(true);
	t.run(1100);
	assert_eq!(t.w.lock().calls, ["kill"]);
	assert_eq!(t.sent(), state_reports(t.state()));
	assert!(load_saved(&t.p.folders.own).is_some());
}

#[test]
fn an_unknown_process_list_kills_nothing() {
	let mut t = T::new(|_, _| {});
	t.command(json!({ "op": "app", "action": "block" })).unwrap();
	t.w.lock().topping = None;
	t.run(3000);
	assert!(!t.w.lock().calls.contains(&"kill"));
	assert_eq!(t.e.mixer.guard.status().error, None);
}

#[test]
fn a_renamed_sound_is_written_and_not_read_back() {
	let mut t = T::new(|_, _| {});
	t.vol(-33);
	t.command(json!({ "op": "name", "id": "sound.pb12", "name": "게임" })).unwrap();
	t.run(5000);
	assert!(t.p.read("App").contains("게임"));
	assert_eq!(volume(t.state()), db_to_raw(-33.0));
}

// --- the Stream Deck plugin ---

#[test]
fn plugin_at_launch_opens_no_device_and_writes_nothing() {
	let mut t = T::new(|p, w| {
		w.lock().plugin = Plugin::Running;
		w.lock().topping = Some(true);
		write_copies(&p.folders.own, "app-block.json", r#"{"enabled":true,"entry":{"kind":"String","value":"x"}}"#, false);
	});
	let before = contents(&t.p.folders.own);
	t.run(10_000);
	assert_eq!(t.w.lock().opened, 0);
	assert!(t.w.lock().calls.is_empty());
	assert_eq!(contents(&t.p.folders.own), before);
	assert_eq!(t.command(json!({ "op": "app", "action": "close" })).unwrap_err().code, "plugin-running");
}

#[test]
fn plugin_appearing_stops_everything_at_once() {
	let mut t = T::new(|p, _| autosaved(&p.folders.own, &with_out(1000.0), 2_000_000));
	t.command(json!({ "op": "app", "action": "block" })).unwrap();
	t.run(980);
	t.vol(-10);
	t.command(json!({ "op": "name", "id": "sound.pb12", "name": "게임" })).unwrap();
	t.forget();
	t.plugin(true);
	t.w.lock().topping = Some(true);
	t.run(20);
	assert_eq!(t.w.lock().calls, ["close"]);
	assert!(!t.w.lock().open);
	t.run(10_000);
	assert_eq!(t.w.lock().calls, ["close"]);
	assert!(t.sent().is_empty());
	assert_eq!(load_saved(&t.p.folders.own).unwrap().saved_at, 2_000_000.0);
	assert!(!t.p.read("App").contains("게임"));
}

#[test]
fn a_short_gap_does_not_take_over() {
	let mut t = T::new(|_, w| w.lock().plugin = Plugin::Running);
	t.run(3000);
	t.plugin(false);
	t.run(4000);
	t.plugin(true);
	t.run(2000);
	t.plugin(false);
	t.run(4000);
	assert_eq!(t.w.lock().opened, 0);
	t.run(2100);
	assert_eq!(t.w.lock().opened, 1);
}

#[test]
fn plugin_gone_for_5_s_takes_over_with_its_values() {
	let mut t = T::new(|p, _| autosaved(&p.folders.own, &with_out(1000.0), 3_000_000));
	t.plugin(true);
	t.run(1100);
	autosaved(&t.p.folders.plugin, &with_out(2000.0), 2_000_000);
	write_copies(&t.p.folders.plugin, "names.json", r#"{"current":"Other","spaces":{}}"#, false);
	let before = contents(&t.p.folders.plugin);
	t.forget();
	t.plugin(false);
	t.run(6100);
	assert_eq!(t.sent(), state_reports(&with_out(2000.0)));
	assert_eq!(t.e.mixer.conn.space.as_deref(), Some("Other"));
	assert!(!t.e.mixer.plugin_running);
	// now they are our values: the next start must not take the older ones of ours
	assert_eq!(load_saved(&t.p.folders.own).unwrap().state, with_out(2000.0));
	t.vol(-5);
	t.run(5000);
	assert_eq!(contents(&t.p.folders.plugin), before);
}

#[test]
fn a_broken_plugin_file_is_skipped() {
	let t = T::new(|p, _| {
		autosaved(&p.folders.own, &with_out(1000.0), 2_000_000);
		write_copies(&p.folders.plugin, "mixer-state.json", "{\"mixes\":[", false);
	});
	assert_eq!(volume(t.state()), 1000.0);
}

#[test]
fn blocking_goes_on_after_the_plugin() {
	let mut t = T::new(|_, _| {});
	t.command(json!({ "op": "app", "action": "block" })).unwrap();
	t.plugin(true);
	t.run(2000);
	t.plugin(false);
	t.run(6100);
	assert_eq!(t.e.mixer.guard.status().block, Block::Blocking);
}

#[test]
fn quit_saves_unless_the_plugin_runs() {
	for plugin in [false, true] {
		let mut t = T::new(|_, _| {});
		t.vol(-10);
		if plugin {
			t.plugin(true);
			t.run(1100);
		}
		// quitting while a change still waits
		let (tx, rx) = std::sync::mpsc::channel();
		if !plugin {
			t.vol(-11);
		}
		t.e.handle(Msg::Quit(tx), t.now);
		rx.try_recv().unwrap();
		assert_eq!(load_saved(&t.p.folders.own).map(|s| volume(&s.state)), (!plugin).then_some(db_to_raw(-11.0)));
		assert!(!t.w.lock().open);
	}
}

// --- the screens ---

#[test]
fn a_new_screen_gets_state_meters_and_workspaces_at_once() {
	let mut t = T::new(|_, _| {});
	let got = t.screen().read();
	let names: Vec<&str> = got.iter().map(|e| e.0.as_str()).collect();
	assert_eq!(names, ["state", "meters", "workspaces"]);
	assert_eq!(got[0].1["language"], "ko");
	assert_eq!(got[1].1.as_array().unwrap().len(), 24);
	assert_eq!(got[2].1, json!(["App", "Other"]));
}

#[test]
fn five_quick_changes_reach_the_screen_once_with_the_last_value() {
	let mut t = T::new(|_, _| {});
	let (mut a, mut b) = (t.screen(), t.screen());
	a.read();
	b.read();
	for db in 1..=5 {
		t.vol(-db);
	}
	t.run(200);
	for s in [&mut a, &mut b] {
		let states = s.states();
		assert_eq!(states.len(), 1);
		assert_eq!(states[0]["routes"]["out12"]["vol"][0], -5);
	}
}

#[test]
fn meters_alone_send_no_state_and_an_unchanged_meter_is_not_sent_again() {
	let mut t = T::new(|_, _| {});
	let mut s = t.screen();
	s.read();
	for _ in 0..20 {
		t.data(1, "22332001013101ffffff391afa667700");
		t.run(20);
	}
	let got = s.read();
	assert_eq!(got.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["meters"]);
	assert!(got[0].1[12].is_number());
	t.run(600);
	assert!(s.read()[0].1[12].is_null());
}

#[test]
fn the_app_the_device_the_plugin_and_the_dock_reach_the_screen() {
	let mut t = T::new(|_, _| {});
	let mut s = t.screen();
	s.read();
	t.w.lock().topping = Some(true);
	t.run(1100);
	assert_eq!(s.states().last().unwrap()["app"]["running"], true);
	t.e.handle(Msg::Device(DeviceEvent::Gone(1)), t.now);
	t.run(60);
	assert_eq!(s.states()[0]["online"], false);
	t.e.handle(Msg::Dock(Dock::Busy(8757)), t.now);
	t.run(40);
	assert_eq!(s.states()[0]["program"]["dock"]["state"], "port-busy");
	t.plugin(true);
	t.run(1100);
	assert_eq!(s.states().last().unwrap()["program"]["plugin"], true);
}

#[test]
fn a_new_workspace_file_shows_up_within_5_s_and_a_save_at_once() {
	let mut t = T::new(|_, _| {});
	let mut s = t.screen();
	s.read();
	t.p.write("Third", &fixture("workspace.TPwork"));
	t.run(5100);
	let list = |s: &mut Screen| s.read().into_iter().filter(|e| e.0 == "workspaces").map(|e| e.1).collect::<Vec<_>>();
	assert_eq!(list(&mut s), [json!(["App", "Other", "Third"])]);
	t.command(json!({ "op": "workspace", "action": "save", "name": "New" })).unwrap();
	assert_eq!(list(&mut s), [json!(["App", "New", "Other", "Third"])]);
}

#[test]
fn a_stuck_screen_gets_no_meters_and_is_dropped_when_full() {
	let mut t = T::new(|_, _| {});
	let (mut stuck, mut good) = (t.screen(), t.screen());
	good.read();
	let meter = |i: u32| if i % 2 == 0 { "22332001013101ffffff391afa667700" } else { "22332001013101ffffff491afa667700" };
	for i in 0..100 {
		t.data(1, meter(i));
		t.run(80);
		good.read();
	}
	assert!((30..=33).contains(&stuck.0.len()), "{}", stuck.0.len());
	assert_eq!(t.e.hub.screens(), 2);
	for i in 0..40 {
		t.vol(-i);
		t.run(40);
		good.read();
	}
	assert_eq!(t.e.hub.screens(), 1);
	while stuck.0.try_recv().is_ok() {}
	assert!(stuck.0.is_closed());
}

#[test]
fn a_closed_screen_is_forgotten() {
	let mut t = T::new(|_, _| {});
	let s = t.screen();
	assert_eq!(t.e.hub.screens(), 1);
	drop(s);
	assert_eq!(t.e.hub.screens(), 0);
}

// --- settings for the window and the dock ---

#[test]
fn settings_reach_the_window_and_the_dock() {
	let mut t = T::new(|_, _| {});
	assert_eq!(*t.shared.borrow_and_update(), Shared { port: 8757, language: "ko", window: None, tray_told: false, relay: None, relaying: None });
	t.command(json!({ "op": "settings", "port": 9000 })).unwrap();
	assert!(t.shared.has_changed().unwrap());
	t.command(json!({ "op": "settings", "language": "en" })).unwrap();
	let place = crate::settings::WindowPlace { x: 1, y: 2, width: 700, height: 800, maximized: false };
	t.e.handle(Msg::Window(place), t.now);
	t.e.handle(Msg::TrayTold, t.now);
	assert_eq!(*t.shared.borrow_and_update(), Shared { port: 9000, language: "en", window: Some(place), tray_told: true, relay: None, relaying: None });
	assert_eq!(crate::settings::Settings::load(&t.p.folders.own), t.e.mixer.settings);
	t.vol(-3);
	t.run(100);
	assert!(!t.shared.has_changed().unwrap());
}

#[test]
fn the_thread_answers_and_ends() {
	let (p, w) = (Place::new(), FakeWorld::new());
	let (e, _shared) = Engine::new(p.folders.clone(), Box::new(w.clone()), "ko-KR".into());
	let (tx, rx) = std::sync::mpsc::channel();
	let thread = spawn(e, rx);
	let (reply, answer) = oneshot::channel();
	tx.send(Msg::Command(json!({ "op": "vol", "kind": "output", "channel": "out12", "db": -9 }), reply)).unwrap();
	assert_eq!(answer.blocking_recv().unwrap(), Ok(()));
	let (done, quit) = std::sync::mpsc::channel();
	tx.send(Msg::Quit(done)).unwrap();
	quit.recv().unwrap();
	thread.join().unwrap();
	assert_eq!(volume(&load_saved(&p.folders.own).unwrap().state), db_to_raw(-9.0));
	assert!(!w.lock().open);
}

// --- found by the final review ---

#[test]
fn an_unsure_look_keeps_our_values_and_the_unsaved_change() {
	let mut t = T::new(|p, _| {
		autosaved(&p.folders.plugin, &with_out(1000.0), 1_500_000);
		autosaved(&p.folders.own, &with_out(2000.0), 2_000_000);
	});
	t.run(980);
	t.vol(-7); // not saved yet
	let changed = t.state().clone();
	t.forget();
	t.unsure();
	t.run(1000);
	assert!(!t.w.lock().open, "it could be the plugin");
	t.plugin(false);
	t.run(7000);
	assert_eq!(*t.state(), changed);
	assert_eq!(t.sent(), state_reports(&changed));
	assert_eq!(load_saved(&t.p.folders.own).unwrap().state, *t.state());
}

#[test]
fn an_unsure_first_look_is_no_plugin_run() {
	let mut t = T::new(|p, w| {
		autosaved(&p.folders.plugin, &with_out(1000.0), 1_500_000);
		autosaved(&p.folders.own, &with_out(2000.0), 2_000_000);
		unsure(w);
	});
	t.run(2000);
	assert_eq!(t.w.lock().opened, 0);
	t.plugin(false);
	t.run(7000);
	assert_eq!(volume(t.state()), 2000.0);
}

#[test]
fn names_for_two_workspaces_do_not_bring_old_values_back() {
	let mut t = T::new(|_, w| w.lock().topping = Some(true));
	t.command(json!({ "op": "name", "id": "sound.pb12", "name": "게임" })).unwrap();
	t.command(json!({ "op": "workspace", "action": "load", "name": "Other" })).unwrap();
	t.command(json!({ "op": "name", "id": "sound.pb12", "name": "음악" })).unwrap();
	t.vol(-20);
	t.run(3000);
	t.w.lock().topping = Some(false);
	t.run(8000);
	assert!(t.p.read("App").contains("게임") && t.p.read("Other").contains("음악"));
	assert_eq!(volume(t.state()), db_to_raw(-20.0));
}

#[test]
fn values_the_plugin_saved_while_we_were_unsure_count() {
	let mut t = T::new(|p, _| autosaved(&p.folders.own, &with_out(2000.0), 3_000_000));
	t.unsure();
	t.run(1100);
	autosaved(&t.p.folders.plugin, &with_out(1000.0), 2_000_000);
	t.plugin(false);
	t.run(7000);
	assert_eq!(volume(t.state()), 1000.0);
}

#[test]
fn quitting_lets_the_device_get_the_rest_but_handing_over_does_not() {
	let mut t = T::new(|_, _| {});
	t.forget();
	t.e.quit(0);
	assert_eq!(t.w.lock().calls, ["finish", "close"]);
}

// --- following the plugin ---

fn relayed(t: &mut T, r: Relayed) {
	let now = t.now;
	t.e.handle(Msg::Relay(r), now);
}

#[test]
fn the_plugins_port_is_followed_only_while_it_surely_runs() {
	let mut t = T::new(|_, w| w.lock().plugin_port = Some(8756));
	assert_eq!(t.shared.borrow_and_update().relay, None, "not running");
	t.plugin(true);
	t.run(1000);
	assert_eq!(t.shared.borrow_and_update().relay, Some(8756));
	t.unsure();
	t.run(1000);
	assert_eq!(t.shared.borrow_and_update().relay, None);
}

#[test]
fn while_following_the_screens_get_the_plugins_values_with_our_program_part() {
	let mut t = T::new(|_, w| {
		w.lock().plugin_port = Some(8756);
		w.lock().plugin = Plugin::Running;
	});
	t.run(1000);
	let mut s = t.screen();
	s.read(); // what a screen gets when it opens
	relayed(&mut t, Relayed::On(8756));
	assert_eq!(t.shared.borrow_and_update().relaying, Some(8756));
	relayed(&mut t, Relayed::Event(8756, "state".into(), json!({ "online": true, "language": "en", "mixes": [] })));
	relayed(&mut t, Relayed::Event(8756, "meters".into(), json!([1])));
	relayed(&mut t, Relayed::Event(1234, "meters".into(), json!([2])));
	t.run(1000);
	let got = s.read();
	let state = got.iter().rev().find(|e| e.0 == "state").unwrap().1.clone();
	assert_eq!((state["online"].clone(), state["language"].clone()), (json!(true), json!("ko")));
	assert_eq!((state["program"]["plugin"].clone(), state["program"]["relay"].clone()), (json!(true), json!("on")));
	let meters: Vec<_> = got.iter().filter(|e| e.0 == "meters").map(|e| e.1.clone()).collect();
	assert_eq!(meters, [json!([1])], "only the plugin's, and not from an old port");
	// a setting of ours changes the state shown at once
	t.command(json!({ "op": "settings", "language": "ja" })).unwrap();
	t.run(500);
	assert_eq!(s.states().last().unwrap()["language"], "ja");
	assert_eq!(s.states().len(), 0);
}

#[test]
fn a_lost_plugin_brings_our_own_state_back_and_an_old_one_is_told() {
	let mut t = T::new(|_, w| {
		w.lock().plugin_port = Some(8756);
		w.lock().plugin = Plugin::Running;
	});
	t.run(1000);
	let mut s = t.screen();
	relayed(&mut t, Relayed::On(8756));
	relayed(&mut t, Relayed::Event(8756, "state".into(), json!({ "online": true })));
	t.run(500);
	assert_eq!(s.states().last().unwrap()["program"]["relay"], "on");
	relayed(&mut t, Relayed::Lost(8756));
	assert_eq!(t.shared.borrow_and_update().relaying, None);
	t.run(500);
	assert_eq!(s.states().last().unwrap()["program"]["relay"], Value::Null);
	relayed(&mut t, Relayed::Old(8756));
	t.run(500);
	assert_eq!(s.states().last().unwrap()["program"]["relay"], "old");
	t.w.lock().plugin_port = None;
	t.run(1000);
	assert_eq!(s.states().last().unwrap()["program"]["relay"], "port-busy");
}
