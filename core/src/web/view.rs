//! What the mixer screen gets: dB and names instead of the raw values. null = silence.
use super::{Dock, Mixer};
use crate::actions::pan_percent;
use crate::protocol::{js_round, raw_to_db};
use crate::state::{ChannelId, InputId, MixChannel, Route, RouteId, SourceId};
use crate::workspace::number;
use crate::world::RunKey;
use serde_json::{Map, Value, json};

fn db(raw: f64) -> Value {
	if raw <= 0.0 { Value::Null } else { number(js_round(raw_to_db(raw) * 10.0) / 10.0) }
}
fn strip(c: &MixChannel) -> Value {
	json!({
		"vol": [db(c.vol_l), db(c.vol_r)],
		"mute": [c.mute_l, c.mute_r],
		"solo": [c.solo_l, c.solo_r],
		"phase": [c.phase_l, c.phase_r],
		"pan": { "pair": number(pan_percent((c.pan_l + c.pan_r) / 2.0)), "L": number(pan_percent(c.pan_l)), "R": number(pan_percent(c.pan_r)) },
		"link": c.link,
	})
}
fn route(r: &Route) -> Value {
	json!({ "vol": [db(r.vol_l), db(r.vol_r)], "mute": [r.mute_l, r.mute_r], "source": SourceId::from_code(r.source).map(SourceId::name) })
}
fn each<T: Copy, const N: usize>(all: [T; N], name: fn(T) -> &'static str, f: impl Fn(T) -> Value) -> Map<String, Value> {
	all.into_iter().map(|id| (name(id).to_owned(), f(id))).collect()
}

/// `windows_locale` is like "ko-KR".
pub fn state_view(m: &mut Mixer, windows_locale: &str) -> Value {
	let workspace = m.conn.space.clone().or_else(|| m.open.name());
	let autostart = m.world.read_run(RunKey::Own).is_ok_and(|entry| entry.is_some());
	let (s, labels) = (&m.conn.state, m.names.labels());
	let (port, dock) = match m.dock {
		Dock::Starting(port) => (port, "starting"),
		Dock::On(port) => (port, "on"),
		Dock::Busy(port) => (port, "port-busy"),
	};
	let source_names: Map<String, Value> = SourceId::ALL.into_iter().filter_map(|id| Some((id.name().to_owned(), labels.source_label(id)?.into()))).collect();
	json!({
		"online": m.conn.online(),
		"loaded": m.conn.loaded,
		"language": m.settings.shown(windows_locale),
		"workspace": workspace,
		"names": labels.names.iter().map(|(id, name)| (id.name().to_owned(), name.as_str().into())).collect::<Map<String, Value>>(),
		"hidden": labels.hidden,
		"sources": { "names": source_names, "hidden": labels.hidden_sources().into_iter().map(SourceId::name).collect::<Vec<_>>() },
		"app": m.guard.status(),
		"mixes": (0..4).map(|mix| each(ChannelId::ALL, ChannelId::name, |id| strip(s.channel(mix, id))).into()).collect::<Vec<Value>>(),
		"inputs": each(InputId::ALL, InputId::name, |id| {
			let i = s.input(id);
			json!({ "gain": db(i.gain), "mute": i.mute, "phase": i.phase, "p48v": i.p48v, "inst": i.inst, "mon": i.mon })
		}),
		"routes": each(RouteId::ALL, RouteId::name, |id| route(s.route(id))),
		"room": { "gain": s.outputs.out12.gain_btn.unwrap_or(false), "hp": s.phones.hp, "trs": s.phones.trs, "aux": s.phones.aux },
		"namesFailed": m.names.failed(),
		"program": {
			"plugin": m.plugin_running,
			"version": env!("CARGO_PKG_VERSION"),
			"language": m.settings.language,
			"autostart": autostart,
			"dock": { "port": port, "state": dock },
			"relay": m.relay,
		},
	})
}
