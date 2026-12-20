use super::*;
use crate::protocol::db_to_raw;
use crate::state::*;
use crate::workspace::*;
use serde_json::json;

fn parsed(text: &str) -> Value {
	serde_json::from_str(text).unwrap()
}
fn names(list: &[(&str, &str)]) -> ItemNames {
	list.iter().map(|(id, n)| (ItemId::from_name(id).unwrap(), n.to_string())).collect()
}

#[test]
fn tpwork_golden() {
	let all = golden("tpwork.json");
	assert_eq!(all.as_array().unwrap().len(), 20);
	for (i, c) in all.as_array().unwrap().iter().enumerate() {
		let s: MixerState = serde_json::from_value(c["state"].clone()).unwrap();
		let n = c["names"].as_object().unwrap().iter().map(|(id, n)| (ItemId::from_name(id).unwrap(), n.as_str().unwrap().to_owned())).collect();
		let got = write_names(&write_workspace(&s, &fixture("workspace.TPwork")).unwrap(), &n).unwrap();
		assert!(got == c["text"], "text {i}");
	}
}

#[test]
fn the_example_workspace_gives_the_reports_the_app_sent() {
	let s = parse_workspace(&fixture("workspace.TPwork")).unwrap();
	assert_eq!(hexes(&state_reports(&s)), startup_reports());
	assert_eq!(json!(hexes(&state_reports(&s))), golden("startup.json")["reports"]);
}

#[test]
fn round_trip() {
	let file = fixture("workspace.TPwork");
	let mut s = parse_workspace(&file).unwrap();
	assert_eq!(parsed(&write_workspace(&s, &file).unwrap()), parsed(&file));
	s.mixes[1].channels.pb34.vol_l = 12300.0;
	s.mixes[0].channels.in12.pan_l = 0.25;
	s.inputs.in2.phase = true;
	s.outputs.mobile.mute_r = true;
	assert_eq!(parse_workspace(&write_workspace(&s, &file).unwrap()).unwrap(), s);
}

#[test]
fn unknown_fields_survive() {
	let mut t = parsed(&fixture("workspace.TPwork"));
	t["SomethingNew"] = json!({ "a": [1, 2] });
	t["IN1"]["FutureField"] = json!(7);
	let out = parsed(&write_workspace(&MixerState::default(), &t.to_string()).unwrap());
	assert_eq!((&out["SomethingNew"], &out["IN1"]["FutureField"], &out["TIME"]), (&t["SomethingNew"], &json!(7), &t["TIME"]));
}

#[test]
fn display_numbers_follow_90_plus_db() {
	let file = fixture("workspace.TPwork");
	let mut s = parse_workspace(&file).unwrap();
	(s.mixes[0].channels.pb12.vol_l, s.mixes[0].channels.pb12.vol_r) = (db_to_raw(-6.0), 0.0);
	let w = parsed(&write_workspace(&s, &file).unwrap());
	assert_eq!(w["MixSaveA"]["MixParmeter_3.Mix_volume_L"], 84);
	assert_eq!(w["MixSaveA"]["MixParmeter_3.Mix_volume_R"], 0);
}

#[test]
fn the_mixer_section_follows_the_selected_mix() {
	for (main, key) in [(0, "MixSaveA"), (2, "MixSaveC")] {
		let mut t = parsed(&fixture("workspace.TPwork"));
		t["Mixer_main"] = json!(main);
		let mut s = parse_workspace(&t.to_string()).unwrap();
		s.mixes[main].channels.pb12.vol_l = 9457.0 * 3.5;
		s.mixes[main].channels.pb12.mute_r = true;
		let w = parsed(&write_workspace(&s, &t.to_string()).unwrap());
		for (k, v) in w["Mixer"].as_object().unwrap() {
			if let Some(active) = w[key].get(k) {
				assert_eq!(v, active, "{main} {k}");
			}
		}
	}
}

#[test]
fn a_linked_strip_keeps_its_pan() {
	let mut t = parsed(&fixture("workspace.TPwork"));
	for (k, v) in [("LinkEnable", json!(true)), ("Mix_channel_L", json!(44)), ("Mix_channel_R", json!(100))] {
		t["MixSaveA"][format!("MixParmeter_5.{k}")] = v;
	}
	let s = parse_workspace(&t.to_string()).unwrap();
	let c = &s.mixes[0].channels.pb56;
	assert!((c.pan_l - 0.56).abs() < 1e-9 && c.pan_r == 1.0);
	let w = parsed(&write_workspace(&s, &t.to_string()).unwrap());
	assert_eq!((&w["MixSaveA"]["MixParmeter_5.Mix_channel_L"], &w["MixSaveA"]["MixParmeter_5.Mix_channel_R"]), (&json!(44), &json!(100)));
}

#[test]
fn broken_workspaces_are_refused() {
	let file = fixture("workspace.TPwork");
	for text in ["", "{nope", "[]", "{\"IN1\":{}}", &file[..file.len() / 2], &edited("OUT12", "OUT_volume_Lnum", json!("x"))] {
		assert!(parse_workspace(text).is_err());
	}
}

// --- names in the file ---

fn plain() -> String {
	let none = ItemId::ALL.into_iter().filter(|&i| in_file(i)).map(|i| (i, String::new())).collect();
	write_names(&fixture("workspace.TPwork"), &none).unwrap()
}

#[test]
fn the_names_of_the_app_blanks_and_a_dash_are_no_name() {
	assert!(parse_names(&plain()).unwrap().is_empty());
	let some = names(&[("sound.pb34", "저작권"), ("input.mobile", "게임컴"), ("route.out12", "헤드폰/스피커")]);
	assert_eq!(parse_names(&write_names(&plain(), &some).unwrap()).unwrap(), some);
	let mut w = parsed(&plain());
	w["Loopback12"]["OUTParmeter_text"] = json!("-");
	w["OUT34"]["OUTParmeter_text"] = json!("  ");
	w["OUT56"]["OUTParmeter_text"] = json!(5);
	assert!(parse_names(&w.to_string()).unwrap().is_empty());
	// "no name" that is already there stays as it is
	assert_eq!(parsed(&write_names(&w.to_string(), &names(&[("route.lp12", "")])).unwrap())["Loopback12"]["OUTParmeter_text"], "-");
}

#[test]
fn a_sound_name_goes_into_every_mix_and_nothing_else_changes() {
	let before = plain();
	for end in ["", "\n"] {
		let text = format!("{}{end}", before.trim_end());
		assert!(write_names(&text, &names(&[("sound.pb34", "음악")])).unwrap().ends_with(&format!("}}{end}")));
	}
	let mut after = parsed(&write_names(&before, &names(&[("sound.pb34", "음악")])).unwrap());
	let b = parsed(&before);
	for key in ["MixSaveA", "MixSaveB", "MixSaveC", "MixSaveD", "Mixer"] {
		let field = "MixParmeter_4.MIXParmeter_text";
		assert_eq!(after[key][field], "음악", "{key}");
		after[key][field] = b[key][field].clone();
	}
	assert_eq!(after, b);
}

#[test]
fn names_are_cleaned() {
	let id = ItemId::from_name("sound.pb12").unwrap();
	assert_eq!(clean_name(id, &format!("a\0b\n{}", "가".repeat(60))), format!("ab{}", "가".repeat(38)));
	for text in ["-", " ", "playback 1/2"] {
		assert_eq!(clean_name(id, text), "");
	}
}

// --- saving ---

fn save(p: &Place, s: &MixerState, name: &str, closed: bool) -> Result<String, SaveError> {
	save_workspace(s, &ItemNames::new(), &p.folders.topping, Some(&p.path("App")), name, closed)
}
fn files(p: &Place) -> Vec<String> {
	let mut f: Vec<_> = std::fs::read_dir(p.folders.topping.join("E2X2_OTG")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
	f.sort();
	f
}

#[test]
fn save_writes_the_state_and_leaves_the_open_file() {
	let p = Place::new();
	let mut s = parse_workspace(&p.read("App")).unwrap();
	s.inputs.in2.gain = 777.0;
	let text = save(&p, &s, "My Mix 2", false).unwrap();
	assert_eq!(p.read("My Mix 2"), text);
	assert_eq!(parse_workspace(&text).unwrap(), s);
	assert_eq!(p.read("App"), fixture("workspace.TPwork"));
	assert_eq!(list_workspaces(&p.folders.topping), ["App", "My Mix 2", "Other"]);
}

#[test]
fn save_refuses_the_open_file_in_any_letter_case_while_the_app_runs() {
	let p = Place::new();
	let s = MixerState::default();
	for name in ["App", "app"] {
		assert!(matches!(save(&p, &s, name, false), Err(SaveError::InUse)));
	}
	assert_eq!(p.read("App"), fixture("workspace.TPwork"));
	assert!(save(&p, &s, "App", true).is_ok());
}

#[test]
fn save_without_an_open_workspace_has_no_template() {
	let p = Place::new();
	assert!(matches!(save_workspace(&MixerState::default(), &ItemNames::new(), &p.folders.topping, None, "New", true), Err(SaveError::NoTemplate)));
	assert_eq!(files(&p).len(), 2);
}

#[test]
fn saving_over_a_workspace_keeps_the_one_before_as_a_backup() {
	let p = Place::new();
	p.write("Other", &edited("IN1", "IN_volumenum", json!(1234)));
	let old = p.read("Other");
	let mut s = parse_workspace(&p.read("App")).unwrap();
	let first = save(&p, &s, "Other", false).unwrap();
	assert_eq!(files(&p), [".E2X2_OTG_Other.TPwork.bak", "E2X2_OTG_App.TPwork", "E2X2_OTG_Other.TPwork"]);
	let bak = p.folders.topping.join("E2X2_OTG").join(".E2X2_OTG_Other.TPwork.bak");
	assert_eq!(std::fs::read_to_string(&bak).unwrap(), old);
	s.inputs.in2.gain = 666.0;
	save(&p, &s, "Other", false).unwrap();
	assert_eq!(std::fs::read_to_string(&bak).unwrap(), first);
	assert_eq!(list_workspaces(&p.folders.topping), ["App", "Other"]);
}

#[test]
fn valid_names() {
	for bad in ["", " ", "a/b", "a\\b", "..", "../x", "a..b", "x.", " x", "a:b", "a*b", "a\nb"] {
		assert!(!valid_name(bad), "{bad:?}");
	}
	assert!(valid_name("Streaming 2") && valid_name("방송용"));
	assert!(valid_name(&"가".repeat(60)) && !valid_name(&"가".repeat(61)) && !valid_name(&"😀".repeat(31)));
}

// --- the workspace the app has open ---

const ROOT: &str = "C:/Program Files/TOPPING Pro/TOPPING Professional Control Center";
/// Real Run.log lines: the path of the workspace the app leaves, then the name it opens.
fn switch(from: &str, to: &str) -> String {
	format!("2026-11-13 05:00:22 ?? ? \"{ROOT}/E2X2_OTG/E2X2_OTG_{from}.TPwork\"\n2026-11-13 05:00:22 ?? \"{to}\"\n2026-11-13 05:00:22  parmeterint->Gain1_Enable  false\n")
}

#[test]
fn the_name_line_after_a_save_path_counts_and_the_last_one_wins() {
	let last = |t: &str| last_opened_in_log(t.as_bytes()).map(|b| String::from_utf8(b.to_vec()).unwrap());
	assert_eq!(last(&switch("Streaming", "test")).as_deref(), Some("test"));
	assert_eq!(last(&(switch("A", "B") + &switch("B", "C"))).as_deref(), Some("C"));
	// a plain save and other models do not count
	assert_eq!(last(&format!("2026-11-13 04:48:39 ? \"{ROOT}/E2X2_OTG/E2X2_OTG_Streaming.TPwork\"\n2026-11-13 04:48:39 Current number of devices   1\n")), None);
	assert_eq!(last(&format!("2026-11-13 03:29:09 ? \"{ROOT}/E1X2_OTG/E1X2_New1.TPwork\"\n2026-11-13 03:29:09 ? \"New1\"\n")), None);
}

#[test]
fn the_open_workspace_comes_from_the_log_else_from_the_config() {
	let p = Place::new();
	let mut o = OpenWorkspace::new(p.folders.topping.clone());
	assert_eq!(o.path(), Some(p.path("App")));
	assert_eq!(o.name().as_deref(), Some("App"));
	assert_eq!(OpenWorkspace::new(p.folders.topping.join("nope")).path(), None);
	p.append_log(switch("App", "Other").as_bytes());
	assert_eq!(o.path(), Some(p.path("Other")));
	// a logged name without a file is unknown: the config is stale by then
	p.append_log(switch("Other", "Gone").as_bytes());
	assert_eq!(o.path(), None);
}

#[test]
fn cp949_names_are_found_by_shape() {
	let p = Place::new();
	let mut o = OpenWorkspace::new(p.folders.topping.clone());
	let log = |name: &[u8]| {
		let t = switch("App", "X");
		let (head, _) = t.split_once("\"X\"").unwrap();
		[head.as_bytes(), b"\"", name, b"\"\n"].concat()
	};
	p.write("가똠1", "{}");
	p.append_log(&log(&[0xb0, 0xa1, 0x8c, 0x63, 0x31]));
	assert_eq!(o.path(), Some(p.path("가똠1")));
	// ? is a character the app could not write
	p.write("aŝ", "{}");
	p.append_log(&log(b"a?"));
	assert_eq!(o.path(), Some(p.path("aŝ")));
	// a name whose bytes do not decode, with two files of that shape: unknown rather than a guess
	p.write("나1", "{}");
	p.write("다1", "{}");
	p.append_log(&log(&[0xff, 0xff, 0x31]));
	assert_eq!(o.path(), None);
}

fn overwrite(p: &Place, at: usize, bytes: &[u8]) {
	use std::io::{Seek, SeekFrom, Write};
	let mut f = std::fs::File::options().write(true).open(p.log()).unwrap();
	f.seek(SeekFrom::Start(at as u64)).unwrap();
	f.write_all(bytes).unwrap();
}

#[test]
fn log_bytes_reserved_but_not_written_yet_are_read_again() {
	let p = Place::new();
	let mut o = OpenWorkspace::new(p.folders.topping.clone());
	let head = b"2026-11-13 05:19:37 Current number of devices   1\n";
	p.append_log(head);
	assert_eq!(o.path(), Some(p.path("App")));
	let block = switch("App", "Other");
	p.append_log(&vec![0; block.len()]);
	p.append_log(b"devices   1\r\n2026-11-13 05:19:39 Current number of devices   1\r\n");
	assert_eq!(o.path(), Some(p.path("App")));
	overwrite(&p, head.len(), block.as_bytes());
	assert_eq!(o.path(), Some(p.path("Other")));
}

// --- following it ---

fn watch(p: &Place) -> (OpenWorkspace, Watch) {
	let mut o = OpenWorkspace::new(p.folders.topping.clone());
	let w = Watch::new(&mut o);
	(o, w)
}
/// Polls every 50 ms and returns what was read, with its time.
fn run(o: &mut OpenWorkspace, w: &mut Watch, from: u64, to: u64) -> Vec<(u64, MixerState, Option<String>)> {
	(from..to).step_by(50).filter_map(|now| w.poll(o, now).map(|(s, n)| (now, s, n))).collect()
}

#[test]
fn the_first_look_is_not_a_change() {
	let p = Place::new();
	let (mut o, mut w) = watch(&p);
	assert!(run(&mut o, &mut w, 0, 10_000).is_empty());
}

#[test]
fn a_save_of_the_app_is_read_once_it_rests() {
	let p = Place::new();
	let (mut o, mut w) = watch(&p);
	assert!(run(&mut o, &mut w, 0, 1000).is_empty());
	for (i, from) in [1000, 1250, 1500].into_iter().enumerate() {
		p.write("App", &edited("IN1", "IN_volumenum", json!(10000 * (i + 1))));
		set_time(&p.path("App"), 5000 + i as u64);
		assert!(run(&mut o, &mut w, from, from + 250).is_empty(), "{i}");
	}
	let got = run(&mut o, &mut w, 1750, 5000);
	assert_eq!(got.len(), 1);
	assert!(got[0].0 >= 1800);
	assert_eq!((got[0].1.inputs.in1.gain, got[0].2.as_deref()), (30000.0, Some("App")));
}

#[test]
fn a_broken_file_is_skipped_and_the_next_save_is_read() {
	let p = Place::new();
	let (mut o, mut w) = watch(&p);
	p.write("App", "{\"IN1\":{}}");
	assert!(run(&mut o, &mut w, 0, 2000).is_empty());
	p.write("App", &edited("IN1", "MUTEEnable", json!(true)));
	assert_eq!(run(&mut o, &mut w, 2000, 4000).len(), 1);
}

#[test]
fn a_save_to_another_workspace_is_not_read() {
	let p = Place::new();
	let (mut o, mut w) = watch(&p);
	p.write("Other", "{}");
	p.write("Backup", "{}");
	assert!(run(&mut o, &mut w, 0, 3000).is_empty());
}

#[test]
fn a_switch_in_the_config_or_the_log_is_read_and_the_log_wins() {
	let p = Place::new();
	p.write("Other", &edited("IN1", "MUTEEnable", json!(true)));
	let (mut o, mut w) = watch(&p);
	p.open_in_config("Other");
	let got = run(&mut o, &mut w, 0, 3000);
	assert_eq!(got.len(), 1);
	assert!(got[0].1.inputs.in1.mute);
	p.append_log(switch("Other", "App").as_bytes());
	let got = run(&mut o, &mut w, 3000, 6000);
	assert_eq!((got.len(), got[0].2.as_deref()), (1, Some("App")));
	// the log names the open workspace now, so the config does not decide it
	p.open_in_config("App");
	assert!(run(&mut o, &mut w, 6000, 9000).is_empty());
	p.open_in_config("Other");
	assert!(run(&mut o, &mut w, 9000, 12_000).is_empty());
}

#[test]
fn our_own_write_is_not_read_back_but_the_next_change_is() {
	let p = Place::new();
	let (mut o, mut w) = watch(&p);
	let text = edited("IN1", "MUTEEnable", json!(true));
	p.write("App", &text);
	w.own_write(text.clone(), 0);
	assert!(run(&mut o, &mut w, 0, 2000).is_empty());
	// the app writes the very same text: that is a save, so it counts
	p.write("App", &text);
	set_time(&p.path("App"), 9000);
	assert_eq!(run(&mut o, &mut w, 2000, 4000).len(), 1);
}
