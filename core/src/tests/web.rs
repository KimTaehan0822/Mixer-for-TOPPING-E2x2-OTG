use super::*;
use crate::app_block::*;
use crate::connection::Connection;
use crate::protocol::{STORE, db_to_raw, raw_to_db};
use crate::settings::Language;
use crate::state::*;
use crate::web::*;
use crate::workspace::*;
use crate::world::*;
use serde_json::json;

struct T {
	p: Place,
	w: FakeWorld,
	m: Mixer,
}
impl T {
	fn new(state: Option<MixerState>) -> Self {
		let p = Place::new();
		let mut w = FakeWorld::new();
		let mut m = Mixer::new(p.folders.clone(), Box::new(w.clone()), 0);
		m.plugin_running = false;
		if let Some(s) = state {
			m.conn.take(s, None);
		}
		m.conn.attach(w.open_device().unwrap(), false, 0);
		w.lock().calls.clear();
		Self { p, w, m }
	}
	/// Values loaded, playback 1/2 at 0 dB in every Mix.
	fn ready() -> Self {
		let mut s = MixerState::default();
		for m in 0..4 {
			let c = s.channel_mut(m, ChannelId::Pb12);
			(c.vol_l, c.vol_r) = (db_to_raw(0.0), db_to_raw(0.0));
		}
		Self::new(Some(s))
	}
	fn run(&mut self, body: Value) -> Result<(), (u16, &'static str)> {
		run_command(&mut self.m, &body, 0).map_err(|r| (r.status, r.code))
	}
	fn ok(&mut self, body: Value) {
		assert_eq!(self.run(body.clone()), Ok(()), "{body}");
	}
	/// Refused, with the values and the device untouched.
	fn refused(&mut self, body: Value, status: u16, code: &'static str) {
		let (state, sent) = (self.m.conn.state.clone(), self.sent().len());
		assert_eq!(self.run(body.clone()), Err((status, code)), "{body}");
		assert!(self.m.conn.state == state && self.sent().len() == sent, "{body}");
	}
	fn sent(&self) -> Vec<Report> {
		self.w.lock().sent.clone()
	}
	fn strip(&self) -> &MixChannel {
		&self.m.conn.state.mixes[1].channels.pb12
	}
	fn strip_db(&self) -> [f64; 2] {
		[self.strip().vol_l, self.strip().vol_r].map(|r| (raw_to_db(r) * 10.0).round() / 10.0)
	}
	fn view(&mut self) -> Value {
		state_view(&mut self.m, "ko-KR")
	}
}
/// A command for playback 1/2 in Mix B.
fn pb(op: &str, more: Value) -> Value {
	let mut b = json!({ "op": op, "kind": "mix", "mix": 1, "channel": "pb12" });
	b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
	b
}

#[test]
fn commands_golden() {
	let all = golden("commands.json");
	let all = all.as_array().unwrap();
	let mut t = T::new(Some(serde_json::from_value(all[0]["start"].clone()).unwrap()));
	assert_eq!(all.len(), 2527);
	for (i, c) in all[1..].iter().enumerate() {
		t.w.lock().sent.clear();
		let got = match t.run(c["body"].clone()) {
			Ok(()) => json!({ "ok": true }),
			Err((status, error)) => json!({ "ok": false, "status": status, "error": error }),
		};
		assert_eq!(got, c["result"], "{i}: {}", c["body"]);
		assert_eq!(json!(hexes(&t.sent())), c["reports"], "{i}: {}", c["body"]);
		if let Some(state) = c.get("state") {
			assert_eq!(t.m.conn.state, serde_json::from_value(state.clone()).unwrap(), "{i}");
		}
	}
}

#[test]
fn views_golden() {
	let mut t = T::ready();
	std::fs::remove_file(t.p.folders.topping.join("sound_card_workspace_file.TPconfig")).unwrap();
	for (i, c) in golden("states.json").as_array().unwrap().iter().enumerate() {
		t.m.conn.take(serde_json::from_value(c["state"].clone()).unwrap(), None);
		let mut v = t.view();
		assert_eq!(v["namesFailed"], json!(false));
		for key in ["program", "namesFailed"] {
			v.as_object_mut().unwrap().remove(key);
		}
		assert_eq!(v, c["view"], "{i}");
	}
}

#[test]
fn vol_sets_both_sides_and_silence_for_every_kind() {
	let mut t = T::ready();
	for (db, want) in [(json!(-10), -10.0), (json!(null), f64::NEG_INFINITY), (json!(-20), -20.0)] {
		t.ok(pb("vol", json!({ "db": db })));
		assert_eq!(t.strip_db(), [want, want]);
	}
	t.ok(json!({ "op": "vol", "kind": "output", "channel": "out12", "db": 3 }));
	t.ok(json!({ "op": "vol", "kind": "loopback", "channel": "lp34", "db": -3 }));
	assert_eq!((t.m.conn.state.outputs.out12.vol_r, t.m.conn.state.loopbacks.lp34.vol_l), (db_to_raw(3.0), db_to_raw(-3.0)));
}

#[test]
fn vol_keeps_the_difference_and_a_silent_side() {
	let mut t = T::ready();
	t.m.conn.update(|s| s.mixes[1].channels.pb12.vol_r = db_to_raw(-6.0));
	for (db, want) in [(-10, [-10.0, -16.0]), (-58, [-58.0, -60.0])] {
		t.ok(pb("vol", json!({ "db": db })));
		assert_eq!(t.strip_db(), want);
	}
	t.m.conn.update(|s| s.mixes[1].channels.pb12.vol_r = 0.0);
	t.ok(pb("vol", json!({ "db": -10 })));
	assert_eq!(t.strip_db(), [-10.0, f64::NEG_INFINITY]);
}

#[test]
fn values_out_of_range_or_of_the_wrong_type_are_refused() {
	let mut t = T::ready();
	let mut bad = Vec::new();
	bad.extend([json!(12.1), json!(-60.1), json!(1e300), json!("0"), json!(true), json!([0])].map(|db| pb("vol", json!({ "db": db }))));
	bad.push(pb("vol", json!({})));
	bad.extend([json!(-1), json!(21), json!(null)].map(|db| json!({ "op": "gain", "input": "in1", "db": db })));
	bad.extend([json!(-101), json!(101), json!("5"), json!(null)].map(|v| pb("pan", json!({ "value": v }))));
	bad.extend([json!("toggle"), json!(1), json!("true"), json!(null)].map(|on| pb("mute", json!({ "on": on }))));
	bad.extend([json!(4), json!(-1), json!("1"), json!(1.5)].map(|mix| pb("vol", json!({ "mix": mix, "db": 0 }))));
	bad.extend([json!("X"), json!(0)].map(|side| pb("mute", json!({ "side": side, "on": true }))));
	bad.extend([json!(null), json!([]), json!("x"), json!(3), json!({}), json!({ "op": "nope" }), json!({ "op": "__proto__" }), json!({ "op": 1 })]);
	bad.extend([json!("__proto__"), json!("in4"), json!(null)].map(|c| pb("vol", json!({ "channel": c, "db": 0 }))));
	bad.push(json!({ "op": "source", "target": "out12", "source": "toString" }));
	bad.push(json!({ "op": "source", "target": "pb12", "source": "mixA" }));
	bad.push(json!({ "op": "room", "button": "hasOwnProperty", "on": true }));
	bad.push(json!({ "op": "app", "action": "constructor" }));
	bad.push(json!({ "op": "solo", "kind": "output", "channel": "out12", "on": true }));
	bad.push(json!({ "op": "mute", "kind": "output", "channel": "lp12", "on": true }));
	for body in bad {
		t.refused(body, 400, "bad-command");
	}
}

#[test]
fn strip_buttons() {
	let mut t = T::ready();
	t.ok(pb("link", json!({ "on": false })));
	assert_eq!((t.strip().link, t.strip().pan_l, t.strip().pan_r), (false, 0.5, 0.5));
	t.ok(pb("mute", json!({ "side": "R", "on": true })));
	t.ok(pb("solo", json!({ "side": "L", "on": true })));
	t.ok(pb("phase", json!({ "side": "R", "on": true })));
	t.ok(pb("pan", json!({ "side": "L", "value": -100 })));
	let c = t.strip();
	assert_eq!([c.mute_l, c.mute_r, c.solo_l, c.solo_r, c.phase_l, c.phase_r], [false, true, true, false, false, true]);
	assert_eq!((c.pan_l, c.pan_r), (0.0, 0.5));
	t.ok(pb("link", json!({ "on": true })));
	t.ok(pb("phase", json!({ "side": "L", "on": true }))); // linked: both
	assert!(t.strip().phase_l && t.strip().phase_r);
}

#[test]
fn inputs_sources_and_the_phone_buttons() {
	let mut t = T::ready();
	t.ok(json!({ "op": "gain", "input": "in2", "db": 6 }));
	t.ok(json!({ "op": "input", "input": "in1", "option": "mon", "on": true }));
	t.ok(json!({ "op": "input", "input": "mobile", "option": "mute", "on": true }));
	t.ok(json!({ "op": "source", "target": "lp12", "source": "mixC" }));
	t.ok(json!({ "op": "room", "button": "gain", "on": true }));
	t.ok(json!({ "op": "room", "button": "trs", "on": false }));
	let s = &t.m.conn.state;
	assert_eq!((s.inputs.in2.gain, s.loopbacks.lp12.source), (db_to_raw(6.0), 0x0d));
	assert!(s.inputs.in1.mon && s.inputs.mobile.mute && s.outputs.out12.gain_btn == Some(true) && !s.phones.trs);
}

#[test]
fn phantom_power_on_needs_confirm_and_otg_has_none() {
	let mut t = T::ready();
	let p48v = |on: bool, confirm: Value| json!({ "op": "input", "input": "in1", "option": "p48v", "on": on, "confirm": confirm });
	for confirm in [json!(null), json!("yes"), json!(1), json!(false)] {
		t.refused(p48v(true, confirm), 409, "confirm");
	}
	t.ok(p48v(true, json!(true)));
	assert!(t.m.conn.state.inputs.in1.p48v);
	t.ok(p48v(false, json!(null)));
	assert!(!t.m.conn.state.inputs.in1.p48v);
	for option in ["p48v", "inst", "mon"] {
		t.refused(json!({ "op": "input", "input": "mobile", "option": option, "on": true, "confirm": true }), 400, "bad-command");
	}
	t.refused(json!({ "op": "input", "input": "in4", "option": "mute", "on": true }), 400, "bad-command");
}

fn all_mixer_commands() -> Vec<Value> {
	vec![
		pb("vol", json!({ "db": 0 })),
		json!({ "op": "gain", "input": "in1", "db": 1 }),
		pb("mute", json!({ "on": true })),
		pb("solo", json!({ "on": true })),
		pb("phase", json!({ "on": true })),
		pb("link", json!({ "on": false })),
		pb("pan", json!({ "value": 1 })),
		json!({ "op": "input", "input": "in1", "option": "p48v", "on": true, "confirm": true }),
		json!({ "op": "source", "target": "out12", "source": "mixB" }),
		json!({ "op": "room", "button": "hp", "on": false }),
		json!({ "op": "workspace", "action": "save", "name": "X" }),
	]
}
fn load(name: &str) -> Value {
	json!({ "op": "workspace", "action": "load", "name": name })
}
fn save(name: &str) -> Value {
	json!({ "op": "workspace", "action": "save", "name": name })
}

#[test]
fn disconnected_every_mixer_command_is_refused_but_app_and_names_work() {
	let mut t = T::ready();
	t.ok(load("App"));
	t.m.conn.detach();
	for body in all_mixer_commands().into_iter().chain([load("App")]) {
		t.refused(body, 409, "offline");
	}
	t.ok(json!({ "op": "app", "action": "close" }));
	t.ok(json!({ "op": "hide", "id": "mix.2", "on": true }));
}

#[test]
fn not_loaded_only_workspace_load_works() {
	let mut t = T::new(None);
	for body in all_mixer_commands() {
		t.refused(body, 409, "not-loaded");
	}
	t.refused(json!({ "op": "name", "id": "mix.0", "name": "x" }), 409, "not-loaded");
	t.ok(load("App"));
	assert!(t.m.conn.loaded);
	assert_eq!(hexes(&t.sent()), startup_reports());
	assert_eq!(t.view()["workspace"], "App");
}

#[test]
fn save_order() {
	let mut t = T::ready();
	t.ok(pb("vol", json!({ "db": -10 })));
	let before = t.sent().len();
	t.ok(save("새 이름"));
	assert_eq!(parse_workspace(&t.p.read("새 이름")).unwrap().outputs, t.m.conn.state.outputs);
	assert_eq!(t.sent()[before..], [STORE]);
	assert_eq!((t.m.conn.space.as_deref(), t.m.conn.space_saved), (Some("새 이름"), true));
	// a file that cannot be written: the device must not store either
	std::fs::create_dir(t.p.folders.topping.join("E2X2_OTG").join(".E2X2_OTG_No.tmp")).unwrap();
	t.refused(save("No"), 500, "failed");
}

#[test]
fn saving_over_a_workspace_needs_overwrite_in_any_letter_case() {
	let mut t = T::ready();
	t.refused(save("other"), 409, "exists");
	let mut over = save("Other");
	over["overwrite"] = json!(true);
	t.ok(over);
}

#[test]
fn the_open_workspace_can_be_saved_only_while_the_app_is_closed() {
	let mut t = T::ready();
	let mut over = save("app");
	over["overwrite"] = json!(true);
	for running in [Some(true), None] {
		t.w.lock().topping = running;
		t.refused(over.clone(), 409, "in-use");
		t.refused(save("App"), 409, "in-use");
	}
	t.w.lock().topping = Some(false);
	t.ok(over);
	// our own file must not come back as a change of the app
	for now in (0..3000).step_by(50) {
		assert!(t.m.watch.poll(&mut t.m.open, now).is_none());
	}
}

#[test]
fn bad_workspace_names_missing_and_broken_files() {
	let mut t = T::ready();
	for name in [json!("..\\x"), json!("../x"), json!(""), json!(" a"), json!(3), json!(null), json!("a".repeat(61))] {
		for action in ["load", "save"] {
			t.refused(json!({ "op": "workspace", "action": action, "name": name }), 400, "bad-name");
		}
	}
	t.refused(load("Gone"), 409, "missing");
	t.p.write("Bad", "{");
	t.refused(load("Bad"), 500, "failed");
	t.refused(json!({ "op": "workspace", "action": "delete", "name": "App" }), 400, "bad-command");
}

#[test]
fn app_commands_reach_the_guard_and_closing_sends_everything_again() {
	let mut t = T::ready();
	let app = |action: &str| json!({ "op": "app", "action": action });
	t.w.lock().topping = Some(true);
	t.ok(app("close"));
	assert_eq!(t.sent(), state_reports(&t.m.conn.state));
	assert!(t.p.folders.own[0].join("mixer-state.json").exists());
	for (action, block) in [("block", Block::Blocking), ("allow", Block::Allowed), ("resume", Block::Blocking), ("unblock", Block::Off)] {
		t.ok(app(action));
		assert_eq!(t.m.guard.status().block, block);
	}
	t.w.lock().kill_works = false;
	t.refused(app("close"), 500, "kill-failed");
	t.w.lock().topping_run = Some(RunEntry { kind: RunKind::String, value: "x".into() });
	t.w.lock().fail_remove = true;
	t.refused(app("block"), 500, "failed");
}

#[test]
fn names_and_hiding_are_checked_and_shown() {
	let mut t = T::ready();
	t.ok(load("App"));
	t.ok(json!({ "op": "name", "id": "mix.2", "name": "녹음" }));
	t.ok(json!({ "op": "hide", "id": "mix.2", "on": true }));
	let v = t.view();
	assert_eq!((&v["names"]["mix.2"], &v["hidden"]), (&json!("녹음"), &json!(["mix.2"])));
	assert_eq!((&v["sources"]["names"]["mixC"], &v["sources"]["hidden"]), (&json!("녹음"), &json!(["mixC"])));
	for body in [
		json!({ "op": "name", "id": "mix.4", "name": "x" }),
		json!({ "op": "name", "id": "__proto__", "name": "x" }),
		json!({ "op": "name", "id": "mix.1", "name": 5 }),
		json!({ "op": "name", "id": "mix.1", "name": "x".repeat(201) }),
		json!({ "op": "hide", "id": "mix.1", "on": 1 }),
		json!({ "op": "hide", "on": true }),
	] {
		t.refused(body, 400, "bad-command");
	}
}

#[test]
fn while_the_plugin_runs_only_settings_work() {
	let mut t = T::ready();
	t.m.plugin_running = true;
	t.w.lock().topping = Some(true);
	let more = [load("App"), json!({ "op": "app", "action": "close" }), json!({ "op": "app", "action": "block" }), json!({ "op": "name", "id": "mix.0", "name": "x" })];
	for body in all_mixer_commands().into_iter().chain(more) {
		t.refused(body, 409, "plugin-running");
	}
	assert!(t.w.lock().calls.is_empty());
	t.ok(json!({ "op": "settings", "language": "ja" }));
	assert_eq!(t.view()["program"]["plugin"], true);
}

#[test]
fn settings_are_checked_and_kept() {
	let mut t = T::ready();
	for b in [
		json!({ "op": "settings" }),
		json!({ "op": "settings", "port": 80 }),
		json!({ "op": "settings", "port": 8757.5 }),
		json!({ "op": "settings", "port": "9000" }),
		json!({ "op": "settings", "language": "de" }),
		json!({ "op": "settings", "autostart": 1 }),
		json!({ "op": "settings", "port": 9000, "language": "ko" }),
	] {
		t.refused(b, 400, "bad-command");
	}
	t.ok(json!({ "op": "settings", "language": "ja" }));
	t.ok(json!({ "op": "settings", "port": 9000 }));
	assert_eq!((t.m.settings.language, t.m.settings.port), (Language::Ja, 9000));
	assert_eq!(crate::settings::Settings::load(&t.p.folders.own), t.m.settings);
	let v = t.view();
	assert_eq!(v["language"], "ja");
	assert_eq!(v["program"], json!({ "plugin": false, "version": "0.1.0", "language": "ja", "autostart": false, "dock": { "port": 9000, "state": "starting" }, "relay": null }));
	t.m.dock = Dock::Busy(9000);
	assert_eq!(t.view()["program"]["dock"], json!({ "port": 9000, "state": "port-busy" }));
}

#[test]
fn autostart_writes_only_our_own_entry() {
	let mut t = T::ready();
	let app = Some(RunEntry { kind: RunKind::String, value: "app".into() });
	t.w.lock().topping_run = app.clone();
	t.ok(json!({ "op": "settings", "autostart": true }));
	let own = t.w.lock().own_run.clone().unwrap();
	assert_eq!(own, RunEntry { kind: RunKind::String, value: format!("\"{}\" --tray", std::env::current_exe().unwrap().display()) });
	assert_eq!(t.view()["program"]["autostart"], true);
	t.ok(json!({ "op": "settings", "autostart": false }));
	t.ok(json!({ "op": "settings", "autostart": false }));
	assert_eq!(t.w.lock().own_run, None);
	assert_eq!(t.w.lock().topping_run, app);
	assert_eq!(t.w.lock().calls, ["write", "remove"]);
	t.w.lock().fail_write = true;
	t.refused(json!({ "op": "settings", "autostart": true }), 500, "failed");
}

#[test]
fn the_view_says_null_for_silence_and_names_the_open_workspace() {
	let mut t = T::ready();
	let v = t.view();
	assert_eq!((&v["online"], &v["loaded"], &v["language"], &v["workspace"]), (&json!(true), &json!(true), &json!("ko"), &json!("App")));
	assert_eq!(
		v["mixes"][1]["pb12"],
		json!({ "vol": [0, 0], "mute": [false, false], "solo": [false, false], "phase": [false, false], "pan": { "pair": 0, "L": -100, "R": 100 }, "link": true })
	);
	assert_eq!(v["mixes"][0]["otg"]["vol"], json!([null, null]));
	assert_eq!((&v["routes"]["out12"]["source"], &v["routes"]["lp56"]["source"]), (&json!("mixA"), &json!("pb78")));
	assert_eq!(v["room"], json!({ "gain": false, "hp": true, "trs": true, "aux": true }));
	t.m.conn = Connection::new();
	assert_eq!(t.view()["online"], false);
}

#[test]
fn autostart_follows_the_program_when_its_old_file_is_gone() {
	let mut t = T::ready();
	let entry = |v: &str| Some(RunEntry { kind: RunKind::String, value: v.into() });
	let here = std::path::Path::new(r"C:\Users\김탄\AppData\Local\새 폴더\e2x2-mixer.exe");
	fix_autostart(&mut t.m, here, |_| false);
	assert_eq!(t.w.lock().own_run, None, "off stays off");
	t.w.lock().own_run = entry(r#""C:\Users\Old\AppData\Local\Mixer for TOPPING E2x2 OTG\e2x2-mixer.exe" --tray"#);
	fix_autostart(&mut t.m, here, |_| true);
	assert_eq!(t.w.lock().calls, Vec::<String>::new(), "another copy that still exists keeps the entry");
	fix_autostart(&mut t.m, here, |_| false);
	assert_eq!(t.w.lock().own_run, entry(r#""C:\Users\김탄\AppData\Local\새 폴더\e2x2-mixer.exe" --tray"#));
	t.w.lock().calls.clear();
	t.w.lock().own_run = entry(r#""c:\users\김탄\appdata\local\새 폴더\E2X2-MIXER.EXE" --tray"#);
	fix_autostart(&mut t.m, here, |_| false);
	assert_eq!(t.w.lock().calls, Vec::<String>::new(), "the same file in other letter case is left alone");
}
