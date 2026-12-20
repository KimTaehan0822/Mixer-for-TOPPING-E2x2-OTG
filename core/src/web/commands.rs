//! Commands from the mixer screen. Everything is checked here: the sender is a web page.
use super::{Dock, Mixer};
use crate::actions::{FLOOR_DB, GAIN_MAX_DB, MAX_DB, Side, effective_side, gain_raw, move_pair, set_link, set_pan};
use crate::log::log;
use crate::settings::{Settings, port_of};
use crate::state::{ChannelId, InputId, ItemId, MixChannel, MixerState, RouteId, SourceId};
use crate::workspace::{SaveError, is_open, list_workspaces, parse_workspace, path_of, save_workspace, valid_name};
use crate::world::{RunEntry, RunKey, RunKind};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Refusal {
	/// The HTTP status.
	pub status: u16,
	/// The page has a text for each.
	pub code: &'static str,
}
type Checked<T> = Result<T, Refusal>;

const BAD: Refusal = Refusal { status: 400, code: "bad-command" };
fn refuse<T>(status: u16, code: &'static str) -> Checked<T> {
	Err(Refusal { status, code })
}
fn failed(e: impl std::fmt::Display) -> Refusal {
	log(&format!("command failed: {e}"));
	Refusal { status: 500, code: "failed" }
}

fn flag(v: &Value) -> Checked<bool> {
	v.as_bool().ok_or(BAD)
}
fn within(v: &Value, min: f64, max: f64) -> Checked<f64> {
	v.as_f64().filter(|x| (min..=max).contains(x)).ok_or(BAD)
}
fn pick<T>(v: &Value, from_name: fn(&str) -> Option<T>) -> Checked<T> {
	v.as_str().and_then(from_name).ok_or(BAD)
}

enum Target {
	Mix(usize, ChannelId),
	Route(RouteId),
}
fn strip_of(b: &Value) -> Checked<(usize, ChannelId)> {
	let mix = within(&b["mix"], 0.0, 3.0).ok().filter(|m| m.fract() == 0.0).ok_or(BAD)?;
	Ok((mix as usize, pick(&b["channel"], ChannelId::from_name)?))
}
fn target(b: &Value) -> Checked<Target> {
	let kind = b["kind"].as_str().ok_or(BAD)?;
	if kind == "mix" {
		return strip_of(b).map(|(mix, id)| Target::Mix(mix, id));
	}
	let id = pick(&b["channel"], RouteId::from_name)?;
	let loopback = matches!(id, RouteId::Lp12 | RouteId::Lp34 | RouteId::Lp56);
	if kind == (if loopback { "loopback" } else { "output" }) { Ok(Target::Route(id)) } else { Err(BAD) }
}
fn side(b: &Value) -> Checked<Side> {
	match &b["side"] {
		Value::Null => Ok(Side::Pair),
		v => match v.as_str() {
			Some("" | "pair") => Ok(Side::Pair),
			Some("L") => Ok(Side::L),
			Some("R") => Ok(Side::R),
			_ => Err(BAD),
		},
	}
}

/// Switches the L and R flags that a side means.
fn switch(link: bool, side: Side, on: bool, l: &mut bool, r: &mut bool) {
	let side = effective_side(link, side);
	if side != Side::R {
		*l = on;
	}
	if side != Side::L {
		*r = on;
	}
}

type Change = Box<dyn FnOnce(&mut MixerState)>;

fn strip_change(b: &Value, f: impl FnOnce(&mut MixChannel) + 'static) -> Checked<Change> {
	let (mix, id) = strip_of(b)?;
	Ok(Box::new(move |s| f(s.channel_mut(mix, id))))
}

/// What a mixer command does to the values.
fn change(op: &str, b: &Value) -> Checked<Change> {
	match op {
		"vol" => {
			let db = if b.get("db") == Some(&Value::Null) { None } else { Some(within(&b["db"], FLOOR_DB, MAX_DB)?) };
			let t = target(b)?;
			Ok(Box::new(move |s| match t {
				Target::Mix(mix, id) => {
					let c = s.channel_mut(mix, id);
					move_pair(&mut c.vol_l, &mut c.vol_r, db);
				}
				Target::Route(id) => {
					let r = s.route_mut(id);
					move_pair(&mut r.vol_l, &mut r.vol_r, db);
				}
			}))
		}
		"gain" => {
			let (id, db) = (pick(&b["input"], InputId::from_name)?, within(&b["db"], 0.0, GAIN_MAX_DB)?);
			Ok(Box::new(move |s| s.input_mut(id).gain = gain_raw(db)))
		}
		"mute" => {
			let (t, side, on) = (target(b)?, side(b)?, flag(&b["on"])?);
			Ok(Box::new(move |s| match t {
				Target::Mix(mix, id) => {
					let c = s.channel_mut(mix, id);
					switch(c.link, side, on, &mut c.mute_l, &mut c.mute_r);
				}
				Target::Route(id) => {
					let r = s.route_mut(id);
					switch(r.link, side, on, &mut r.mute_l, &mut r.mute_r);
				}
			}))
		}
		"solo" => {
			let (side, on) = (side(b)?, flag(&b["on"])?);
			if b["kind"] != "mix" {
				return Err(BAD);
			}
			strip_change(b, move |c| switch(c.link, side, on, &mut c.solo_l, &mut c.solo_r))
		}
		"phase" => {
			let (side, on) = (side(b)?, flag(&b["on"])?);
			strip_change(b, move |c| switch(c.link, side, on, &mut c.phase_l, &mut c.phase_r))
		}
		"link" => {
			let on = flag(&b["on"])?;
			strip_change(b, move |c| set_link(c, on))
		}
		"pan" => {
			let (side, value) = (side(b)?, within(&b["value"], -100.0, 100.0)?);
			strip_change(b, move |c| set_pan(c, side, value))
		}
		"input" => {
			let (id, option, on) = (pick(&b["input"], InputId::from_name)?, b["option"].as_str().ok_or(BAD)?, flag(&b["on"])?);
			// OTG has no preamp
			let field: fn(&mut crate::state::Input) -> &mut bool = match option {
				"phase" => |i| &mut i.phase,
				"mute" => |i| &mut i.mute,
				_ if id == InputId::Mobile => return Err(BAD),
				"p48v" => |i| &mut i.p48v,
				"inst" => |i| &mut i.inst,
				"mon" => |i| &mut i.mon,
				_ => return Err(BAD),
			};
			// phantom power can damage what is plugged in: the page has to say that the user confirmed it
			if option == "p48v" && on && b["confirm"] != true {
				return refuse(409, "confirm");
			}
			Ok(Box::new(move |s| *field(s.input_mut(id)) = on))
		}
		"source" => {
			let (id, source) = (pick(&b["target"], RouteId::from_name)?, pick(&b["source"], SourceId::from_name)?);
			Ok(Box::new(move |s| s.route_mut(id).source = source.code()))
		}
		"room" => {
			let on = flag(&b["on"])?;
			match b["button"].as_str().ok_or(BAD)? {
				"gain" => Ok(Box::new(move |s| s.outputs.out12.gain_btn = Some(on))),
				"hp" => Ok(Box::new(move |s| s.phones.hp = on)),
				"trs" => Ok(Box::new(move |s| s.phones.trs = on)),
				"aux" => Ok(Box::new(move |s| s.phones.aux = on)),
				_ => Err(BAD),
			}
		}
		_ => Err(BAD),
	}
}

const MIXER_OPS: [&str; 10] = ["vol", "gain", "mute", "solo", "link", "phase", "pan", "input", "source", "room"];

fn workspace(m: &mut Mixer, b: &Value, now: u64) -> Checked<()> {
	let load = match b["action"].as_str() {
		Some("load") => true,
		Some("save") => false,
		_ => return Err(BAD),
	};
	let Some(name) = b["name"].as_str().filter(|n| valid_name(n)) else { return refuse(400, "bad-name") };
	let topping = m.folders.topping.clone();
	let exists = list_workspaces(&topping).iter().any(|n| n.to_lowercase() == name.to_lowercase());
	if load {
		if !exists {
			return refuse(409, "missing");
		}
		let text = std::fs::read_to_string(path_of(&topping, name)).map_err(failed)?;
		m.conn.load_state(parse_workspace(&text).map_err(failed)?, Some(name.to_owned()));
	} else {
		let open = m.open.path();
		// a running app would save its own values over its open workspace
		let closed = m.world.look().topping == Some(false);
		if !closed && open.as_ref().is_some_and(|o| is_open(o, &topping, name)) {
			return refuse(409, "in-use");
		}
		if exists && b["overwrite"] != true {
			return refuse(409, "exists");
		}
		let text = save_workspace(&m.conn.state, &m.names.labels().names, &topping, open.as_deref(), name, closed).map_err(|e| match e {
			SaveError::InUse => Refusal { status: 409, code: "in-use" },
			SaveError::NoTemplate => failed("no workspace is open in the TOPPING app to use as a template"),
			SaveError::Failed(e) => failed(e),
		})?;
		m.watch.own_write(text, now);
		m.conn.saved_as(name);
		// like the app's "Save the current workspace and download to the device"
		m.conn.store_on_device();
	}
	m.sync_names(now);
	Ok(())
}

fn app(m: &mut Mixer, action: &Value) -> Checked<()> {
	let world = m.world.as_mut();
	match action.as_str() {
		Some("close") => {
			if !m.guard.close_app(world) {
				return refuse(500, "kill-failed");
			}
			m.app_closed();
		}
		Some("block") => m.guard.enable(world).map_err(failed)?,
		Some("unblock") => m.guard.disable(world),
		Some("allow") => m.guard.allow(),
		Some("resume") => m.guard.resume(),
		_ => return Err(BAD),
	}
	Ok(())
}

/// One setting at a time.
fn settings(m: &mut Mixer, b: &Value) -> Checked<()> {
	let given: Vec<&str> = ["language", "port", "autostart"].into_iter().filter(|k| b.get(k).is_some()).collect();
	let [key] = given[..] else { return Err(BAD) };
	let next = match key {
		"language" => Settings { language: serde_json::from_value(b[key].clone()).map_err(|_| BAD)?, ..m.settings.clone() },
		"port" => Settings { port: port_of(&b[key]).ok_or(BAD)?, ..m.settings.clone() },
		_ => return autostart(m, flag(&b[key])?),
	};
	if !next.save(&m.folders.own) {
		return Err(failed("the settings could not be saved"));
	}
	if next.port != m.settings.port {
		m.dock = Dock::Starting(next.port);
	}
	m.settings = next;
	Ok(())
}

fn own_entry(exe: &std::path::Path) -> RunEntry {
	RunEntry { kind: RunKind::String, value: format!("\"{}\" --tray", exe.display()) }
}

/// Points an existing autostart entry at this program when the file it names is gone: installed into
/// another folder, or the Windows user folder renamed, Windows would start nothing at logon.
/// A copy that still exists keeps the entry, so a test build never takes it from the installed one.
pub fn fix_autostart(m: &mut Mixer, exe: &std::path::Path, exists: impl Fn(&std::path::Path) -> bool) {
	let Ok(Some(entry)) = m.world.read_run(RunKey::Own) else { return };
	let v = entry.value.trim();
	let named = match v.strip_prefix('"') {
		Some(rest) => rest.split('"').next().unwrap_or(rest),
		None => v.split(" --").next().unwrap_or(v),
	};
	let named = std::path::Path::new(named);
	if named.as_os_str().to_string_lossy().to_lowercase() == exe.as_os_str().to_string_lossy().to_lowercase() || exists(named) {
		return;
	}
	match m.world.write_run(RunKey::Own, &own_entry(exe)) {
		Ok(()) => log(&format!("autostart moved from {} to this program", named.display())),
		Err(e) => log(&format!("autostart could not be moved to this program: {e}")),
	}
}

/// Windows' own autostart entry is the setting.
fn autostart(m: &mut Mixer, on: bool) -> Checked<()> {
	if on {
		let exe = std::env::current_exe().map_err(failed)?;
		m.world.write_run(RunKey::Own, &own_entry(&exe)).map_err(failed)
	} else if m.world.read_run(RunKey::Own).map_err(failed)?.is_some() {
		m.world.remove_run(RunKey::Own).map_err(failed)
	} else {
		Ok(())
	}
}

pub fn run_command(m: &mut Mixer, b: &Value, now: u64) -> Result<(), Refusal> {
	let op = b["op"].as_str().ok_or(BAD)?;
	if op == "settings" {
		return settings(m, b);
	}
	let mixer = MIXER_OPS.contains(&op);
	if !mixer && !["app", "name", "hide", "workspace"].contains(&op) {
		return Err(BAD);
	}
	if m.plugin_running {
		return refuse(409, "plugin-running");
	}
	if op == "app" {
		return app(m, &b["action"]);
	}
	if op == "name" || op == "hide" {
		let id = pick(&b["id"], ItemId::from_name)?;
		let done = if op == "name" {
			// names are cut to 40 characters later; this only refuses nonsense
			let name = b["name"].as_str().filter(|n| n.encode_utf16().count() <= 200).ok_or(BAD)?;
			m.names.rename(id, name, now)
		} else {
			m.names.hide(id, flag(&b["on"])?, now)
		};
		return if done { Ok(()) } else { refuse(409, "not-loaded") };
	}
	if !m.conn.online() {
		return refuse(409, "offline");
	}
	if !m.conn.loaded && !(op == "workspace" && b["action"] == "load") {
		return refuse(409, "not-loaded");
	}
	if !mixer {
		return workspace(m, b, now);
	}
	let change = change(op, b)?;
	m.conn.update(change);
	Ok(())
}
