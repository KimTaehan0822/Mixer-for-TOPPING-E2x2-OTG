use super::*;
use crate::autosave::*;
use crate::files::*;
use crate::protocol::db_to_raw;
use crate::settings::*;
use crate::state::MixerState;
use serde_json::json;

fn with_vol(v: f64) -> MixerState {
	let mut s = MixerState::default();
	s.outputs.out12.vol_l = v;
	s
}
fn vols(p: &Place) -> Vec<Option<f64>> {
	p.folders.own.iter().map(|d| parse_saved(&std::fs::read_to_string(d.join("mixer-state.json")).ok()?).map(|s| s.outputs.out12.vol_l)).collect()
}

#[test]
fn saves_one_second_after_a_change_with_the_latest_value_into_both_folders() {
	let p = Place::new();
	let mut a = Autosave::new(0);
	a.tick(1, true, &with_vol(1.0), &p.folders.own, 5000);
	a.tick(2, true, &with_vol(2.0), &p.folders.own, 5999);
	assert_eq!(vols(&p), [None, None]);
	a.tick(2, true, &with_vol(2.0), &p.folders.own, 6000);
	assert_eq!(vols(&p), [Some(2.0), Some(2.0)]);
}

#[test]
fn without_a_new_rev_nothing_is_saved() {
	let p = Place::new();
	let mut a = Autosave::new(3);
	for now in [0, 2000, 4000] {
		a.tick(3, true, &with_vol(1.0), &p.folders.own, now);
	}
	assert_eq!(vols(&p), [None, None]);
}

#[test]
fn nothing_is_saved_before_a_workspace_is_loaded() {
	let p = Place::new();
	let mut a = Autosave::new(0);
	a.tick(1, false, &with_vol(1.0), &p.folders.own, 0);
	a.tick(1, false, &with_vol(1.0), &p.folders.own, 2000);
	a.flush(false, &with_vol(1.0), &p.folders.own, true);
	assert_eq!(vols(&p), [None, None]);
}

#[test]
fn stopping_saves_what_is_pending_and_discard_drops_it() {
	let p = Place::new();
	let mut a = Autosave::new(0);
	a.tick(1, true, &with_vol(1.0), &p.folders.own, 0);
	a.discard();
	a.stop(1, true, &with_vol(1.0), &p.folders.own);
	a.tick(1, true, &with_vol(1.0), &p.folders.own, 5000);
	assert_eq!(vols(&p), [None, None]);
	a.tick(2, true, &with_vol(7.0), &p.folders.own, 6000);
	a.stop(2, true, &with_vol(7.0), &p.folders.own);
	assert_eq!(vols(&p), [Some(7.0), Some(7.0)]);
}

#[test]
fn a_forced_flush_renews_the_time_of_an_unchanged_file() {
	let p = Place::new();
	let mut a = Autosave::new(0);
	a.flush(true, &with_vol(1.0), &p.folders.own, true);
	for d in &p.folders.own {
		set_time(&d.join("mixer-state.json"), 1000);
	}
	a.flush(true, &with_vol(1.0), &p.folders.own, false);
	assert_eq!(load_saved(&p.folders.own).unwrap().saved_at, 1000.0);
	a.flush(true, &with_vol(1.0), &p.folders.own, true);
	assert!(load_saved(&p.folders.own).unwrap().saved_at > 1000.0);
}

#[test]
fn load_a_broken_copy_falls_back_to_the_other_else_the_newest_wins() {
	let p = Place::new();
	let [a, b] = &p.folders.own;
	assert!(load_saved(&p.folders.own).is_none());
	write_copies(&p.folders.own, "mixer-state.json", &serde_json::to_string(&with_vol(9.0)).unwrap(), false);
	std::fs::write(a.join("mixer-state.json"), "{\"mixes\":[").unwrap();
	assert_eq!(load_saved(&p.folders.own).unwrap().state, with_vol(9.0));
	std::fs::write(a.join("mixer-state.json"), serde_json::to_string(&with_vol(10.0)).unwrap()).unwrap();
	set_time(&b.join("mixer-state.json"), 1000);
	assert_eq!(load_saved(&p.folders.own).unwrap().state, with_vol(10.0));
}

#[test]
fn load_tells_the_workspace_from_the_names_file() {
	let p = Place::new();
	write_copies(&p.folders.plugin, "mixer-state.json", &serde_json::to_string(&with_vol(9.0)).unwrap(), false);
	assert_eq!(load_saved(&p.folders.plugin).unwrap().space, None);
	write_copies(&p.folders.plugin, "names.json", r#"{"current":"방송","spaces":{}}"#, false);
	assert_eq!(load_saved(&p.folders.plugin).unwrap().space.as_deref(), Some("방송"));
}

#[test]
fn a_folder_that_cannot_be_written_leaves_the_other_copy() {
	let p = Place::new();
	std::fs::write(&p.folders.own[0], "a file where the folder should be").unwrap();
	assert!(write_copies(&p.folders.own, "x.json", "1", false));
	assert_eq!(read_copies(&p.folders.own, "x.json").len(), 1);
	assert!(!write_copies(&[p.folders.own[0].clone(), p.folders.own[0].clone()], "x.json", "1", false));
}

#[test]
fn parse_saved_refuses_anything_missing_or_wrong() {
	let good = serde_json::to_value(MixerState::default()).unwrap();
	assert_eq!(parse_saved(&good.to_string()), Some(MixerState::default()));
	let broken: [(&str, fn(&mut Value)); 9] = [
		("no in2", |s| drop(s["inputs"].as_object_mut().unwrap().remove("in2"))),
		("text volume", |s| s["outputs"]["out12"]["volL"] = json!("1")),
		("null volume", |s| s["outputs"]["out12"]["volL"] = json!(null)),
		("number for a flag", |s| s["inputs"]["in1"]["p48v"] = json!(1)),
		("unknown source", |s| s["outputs"]["out12"]["source"] = json!(99)),
		("three mixes", |s| drop(s["mixes"].as_array_mut().unwrap().pop())),
		("mixes as an object", |s| s["mixes"] = json!({})),
		("no gain button of Out 1/2", |s| drop(s["outputs"]["out12"].as_object_mut().unwrap().remove("gainBtn"))),
		("no gain button of Mobile Out", |s| drop(s["outputs"]["mobile"].as_object_mut().unwrap().remove("gainBtn"))),
	];
	for (what, f) in broken {
		let mut s = good.clone();
		f(&mut s);
		assert!(parse_saved(&s.to_string()).is_none(), "{what}");
	}
	for text in ["", "null", "[]", "3"] {
		assert!(parse_saved(text).is_none());
	}
}

#[test]
fn parse_saved_ignores_fields_it_does_not_know() {
	let mut s = serde_json::to_value(MixerState::default()).unwrap();
	s["new"] = json!(1);
	s["mixes"][0]["channels"]["pb12"]["new"] = json!("x");
	assert_eq!(parse_saved(&s.to_string()), Some(MixerState::default()));
}

#[test]
fn parse_saved_limits_volumes_gains_and_pan() {
	let mut s = MixerState::default();
	s.outputs.out12.vol_l = 2f64.powi(31);
	s.inputs.in1.gain = 2f64.powi(33);
	let c = &mut s.mixes[2].channels.otg;
	(c.vol_r, c.pan_l) = (-5.0, 4.0);
	let p = parse_saved(&serde_json::to_string(&s).unwrap()).unwrap();
	assert_eq!((p.outputs.out12.vol_l, p.inputs.in1.gain), (db_to_raw(12.0), db_to_raw(20.0)));
	assert_eq!((p.mixes[2].channels.otg.vol_r, p.mixes[2].channels.otg.pan_l), (0.0, 1.0));
}

fn load(text: &str) -> Settings {
	let p = Place::new();
	write_copies(&p.folders.own, "settings.json", text, false);
	Settings::load(&p.folders.own)
}

#[test]
fn broken_settings_mean_defaults() {
	for t in ["", "{", "[]", r#"{"port":"x"}"#, r#"{"port":80}"#, r#"{"port":8757.5}"#] {
		assert_eq!(load(t), Settings::default(), "{t}");
	}
	assert_eq!(Settings::default().port, 8757);
}

#[test]
fn one_bad_setting_keeps_the_others() {
	assert_eq!(load(r#"{"port":80,"language":"ja","window":5}"#).language, Language::Ja);
}

#[test]
fn settings_round_trip() {
	let p = Place::new();
	let s = Settings { language: Language::Ko, port: 9000, window: Some(WindowPlace { x: -5, y: 6, width: 700, height: 800, maximized: true }), tray_told: true };
	assert!(s.save(&p.folders.own));
	assert_eq!(Settings::load(&p.folders.own), s);
}

#[test]
fn auto_language_follows_windows() {
	let s = Settings::default();
	for (locale, want) in [("ko-KR", "ko"), ("ja-JP", "ja"), ("de-DE", "en"), ("", "en")] {
		assert_eq!(s.shown(locale), want);
	}
	assert_eq!(Settings { language: Language::Ja, ..s }.shown("ko-KR"), "ja");
}

#[test]
fn the_log_starts_anew_at_512_kb_and_keeps_the_old_one() {
	let p = Place::new();
	let path = p.folders.topping.join("test.log");
	crate::log::append(&path, "first");
	assert!(std::fs::read_to_string(&path).unwrap().trim_end().ends_with(" first"));
	std::fs::write(&path, vec![b'x'; 512 * 1024]).unwrap();
	crate::log::append(&path, "second");
	assert!(std::fs::metadata(&path).unwrap().len() < 100);
	assert_eq!(std::fs::metadata(path.with_extension("old")).unwrap().len(), 512 * 1024);
}
