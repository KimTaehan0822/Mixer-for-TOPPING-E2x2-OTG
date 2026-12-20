//! The TOPPING app's workspace files (.TPwork, JSON).
use crate::protocol::{js_round, raw_to_db};
use crate::state::{ChannelId, Input, MixerState, Route, RouteId};
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

type Object = Map<String, Value>;

pub(super) const MIX_KEYS: [&str; 4] = ["MixSaveA", "MixSaveB", "MixSaveC", "MixSaveD"];
/// The app stores mix faders as raw / 100, everything else as raw.
const MIX_SCALE: f64 = 100.0;

fn route_key(id: RouteId) -> &'static str {
	match id {
		RouteId::Out12 => "OUT12",
		RouteId::Mobile => "OUT34",
		RouteId::Spdif => "OUT56",
		RouteId::Lp12 => "Loopback12",
		RouteId::Lp34 => "Loopback34",
		RouteId::Lp56 => "Loopback56",
	}
}
fn inputs(s: &mut MixerState) -> [(&'static str, &mut Input); 4] {
	let i = &mut s.inputs;
	[("IN1", &mut i.in1), ("IN2", &mut i.mobile), ("IN3", &mut i.in2), ("IN4", &mut i.in4)]
}

fn section<'a>(w: &'a Object, key: &str) -> Result<&'a Object, String> {
	w.get(key).and_then(Value::as_object).ok_or_else(|| format!("workspace has no {key}"))
}
fn section_mut<'a>(w: &'a mut Object, key: &str) -> Result<&'a mut Object, String> {
	w.get_mut(key).and_then(Value::as_object_mut).ok_or_else(|| format!("workspace has no {key}"))
}
fn num(o: &Object, key: &str) -> Result<f64, String> {
	o.get(key).and_then(Value::as_f64).ok_or_else(|| format!("workspace number missing: {key}"))
}
/// JavaScript's truth of a value: a missing flag is off.
fn flag(o: &Object, key: &str) -> bool {
	match o.get(key) {
		None | Some(Value::Null) => false,
		Some(Value::Bool(b)) => *b,
		Some(Value::Number(n)) => n.as_f64() != Some(0.0),
		Some(Value::String(s)) => !s.is_empty(),
		Some(_) => true,
	}
}
/// Whole numbers without ".0", as JavaScript writes them.
pub(crate) fn number(v: f64) -> Value {
	if v.fract() == 0.0 && v.abs() < 9e15 { Value::from(v as i64) } else { Value::from(v) }
}
/// The app's dB display number next to each raw volume: 90 + dB, never below 0, 0 for silence.
fn display(raw: f64) -> Value {
	number(if raw <= 0.0 { 0.0 } else { (90.0 + js_round(raw_to_db(raw))).max(0.0) })
}

fn object(json: &str) -> Result<Object, String> {
	serde_json::from_str(json).map_err(|e| e.to_string())
}
/// JSON with the app's 4-space layout.
pub(super) fn text(w: &Object) -> String {
	let mut out = Vec::new();
	w.serialize(&mut serde_json::Serializer::with_formatter(&mut out, serde_json::ser::PrettyFormatter::with_indent(b"    "))).expect("JSON values");
	String::from_utf8(out).expect("JSON is UTF-8")
}

/// An error on broken JSON or a missing section, so callers can keep their previous state.
pub fn parse_workspace(json: &str) -> Result<MixerState, String> {
	let w = object(json)?;
	let mut s = MixerState::default();
	for (m, key) in MIX_KEYS.iter().enumerate() {
		let mix = section(&w, key)?;
		for (i, id) in ChannelId::ALL.into_iter().enumerate() {
			let k = |name: &str| format!("MixParmeter_{}.{name}", i + 1);
			let c = s.channel_mut(m, id);
			c.vol_l = num(mix, &k("Mix_volume_Lnum"))? * MIX_SCALE;
			c.vol_r = num(mix, &k("Mix_volume_Rnum"))? * MIX_SCALE;
			c.link = flag(mix, &k("LinkEnable"));
			// linked: the numbers say how far each channel stays on its own side (100/100 = hard L / hard R)
			let left = num(mix, &k("Mix_channel_L"))? / 100.0;
			c.pan_l = if c.link { 1.0 - left } else { left };
			c.pan_r = num(mix, &k("Mix_channel_R"))? / 100.0;
			(c.mute_l, c.mute_r) = (flag(mix, &k("MUTEEnable_L")), flag(mix, &k("MUTEEnable_R")));
			(c.solo_l, c.solo_r) = (flag(mix, &k("SOLOEnable_L")), flag(mix, &k("SOLOEnable_R")));
			(c.phase_l, c.phase_r) = (flag(mix, &k("ANTIEnable_L")), flag(mix, &k("ANTIEnable_R")));
		}
	}
	for (key, input) in inputs(&mut s) {
		let i = section(&w, key)?;
		*input = Input {
			gain: num(i, "IN_volumenum")?,
			mute: flag(i, "MUTEEnable"),
			solo: flag(i, "SOLOEnable"),
			phase: flag(i, "ANTIEnable"),
			p48v: flag(i, "P48VEnable"),
			inst: flag(i, "INSTEnable"),
			mon: flag(i, "MONIEnable"),
		};
	}
	for id in RouteId::ALL {
		let o = section(&w, route_key(id))?;
		let source = num(o, "ChannelOUT_mode")?;
		if source.fract() != 0.0 || !(0.0..=255.0).contains(&source) {
			return Err(format!("workspace has an unknown source: {source}"));
		}
		let r = s.route_mut(id);
		(r.vol_l, r.vol_r) = (num(o, "OUT_volume_Lnum")?, num(o, "OUT_volume_Rnum")?);
		(r.mute_l, r.mute_r) = (flag(o, "MUTEEnable_L"), flag(o, "MUTEEnable_R"));
		(r.link, r.source) = (flag(o, "LinkEnable"), source as u8);
	}
	s.outputs.out12.gain_btn = Some(flag(&w, "Gain1_Enable"));
	s.outputs.mobile.gain_btn = Some(flag(&w, "Gain2_Enable"));
	let o = section(&w, "OUT12")?;
	(s.phones.hp, s.phones.trs, s.phones.aux) = (flag(o, "HPEnable"), flag(o, "LINEOUTEnable"), flag(o, "AUXEnable"));
	Ok(s)
}

/// Puts the state into a copy of the template; fields we do not model stay as they are.
pub fn write_workspace(s: &MixerState, template: &str) -> Result<String, String> {
	let mut w = object(template)?;
	let mut s = s.clone();
	for (m, key) in MIX_KEYS.iter().enumerate() {
		let mix = section_mut(&mut w, key)?;
		for (i, id) in ChannelId::ALL.into_iter().enumerate() {
			let c = s.channel(m, id);
			let mut put = |name: &str, v: Value| drop(mix.insert(format!("MixParmeter_{}.{name}", i + 1), v));
			put("Mix_volume_L", display(c.vol_l));
			put("Mix_volume_R", display(c.vol_r));
			put("Mix_volume_Lnum", number(js_round(c.vol_l / MIX_SCALE)));
			put("Mix_volume_Rnum", number(js_round(c.vol_r / MIX_SCALE)));
			put("LinkEnable", c.link.into());
			put("MUTEEnable_L", c.mute_l.into());
			put("MUTEEnable_R", c.mute_r.into());
			put("SOLOEnable_L", c.solo_l.into());
			put("SOLOEnable_R", c.solo_r.into());
			put("ANTIEnable_L", c.phase_l.into());
			put("ANTIEnable_R", c.phase_r.into());
			// a linked strip's L number counts from the left (100 = hard left), as parse_workspace reads it
			put("Mix_channel_L", number(js_round((if c.link { 1.0 - c.pan_l } else { c.pan_l }) * 100.0)));
			put("Mix_channel_R", number(js_round(c.pan_r * 100.0)));
		}
	}
	// "Mixer" is the app's copy of the selected mix and wins on load; a stale copy undoes the saved values
	let selected = w.get("Mixer_main").and_then(Value::as_u64).and_then(|i| MIX_KEYS.get(i as usize)).and_then(|key| w.get(*key)).and_then(Value::as_object).cloned();
	if let (Some(selected), Some(mixer)) = (selected, w.get_mut("Mixer").and_then(Value::as_object_mut)) {
		for (k, v) in mixer.iter_mut() {
			if let Some(now) = selected.get(k) {
				*v = now.clone();
			}
		}
	}
	for (key, i) in inputs(&mut s) {
		let o = section_mut(&mut w, key)?;
		o.insert("IN_volumenum".into(), number(i.gain));
		for (name, on) in [("MUTEEnable", i.mute), ("SOLOEnable", i.solo), ("ANTIEnable", i.phase), ("P48VEnable", i.p48v), ("INSTEnable", i.inst), ("MONIEnable", i.mon)] {
			o.insert(name.into(), on.into());
		}
	}
	for id in RouteId::ALL {
		let Route { vol_l, vol_r, mute_l, mute_r, link, source, .. } = *s.route(id);
		let o = section_mut(&mut w, route_key(id))?;
		for (name, v) in [
			("OUT_volume_L", display(vol_l)),
			("OUT_volume_R", display(vol_r)),
			("OUT_volume_Lnum", number(vol_l)),
			("OUT_volume_Rnum", number(vol_r)),
			("MUTEEnable_L", mute_l.into()),
			("MUTEEnable_R", mute_r.into()),
			("LinkEnable", link.into()),
			("ChannelOUT_mode", source.into()),
		] {
			o.insert(name.into(), v);
		}
	}
	w.insert("Gain1_Enable".into(), s.outputs.out12.gain_btn.unwrap_or(false).into());
	w.insert("Gain2_Enable".into(), s.outputs.mobile.gain_btn.unwrap_or(false).into());
	let o = section_mut(&mut w, "OUT12")?;
	for (name, on) in [("HPEnable", s.phones.hp), ("LINEOUTEnable", s.phones.trs), ("AUXEnable", s.phones.aux)] {
		o.insert(name.into(), on.into());
	}
	Ok(text(&w))
}

pub(super) fn folder(topping: &Path) -> PathBuf {
	topping.join("E2X2_OTG")
}
pub fn path_of(topping: &Path, name: &str) -> PathBuf {
	folder(topping).join(format!("E2X2_OTG_{name}.TPwork"))
}
/// The workspace name in a file path.
pub fn name_of(path: &Path) -> Option<String> {
	let name = path.file_name()?.to_str()?.strip_prefix("E2X2_OTG_")?.strip_suffix(".TPwork")?;
	(!name.is_empty()).then(|| name.to_owned())
}
pub fn list_workspaces(topping: &Path) -> Vec<String> {
	let Ok(files) = std::fs::read_dir(folder(topping)) else { return Vec::new() };
	files.filter_map(|f| name_of(&f.ok()?.path())).collect()
}
