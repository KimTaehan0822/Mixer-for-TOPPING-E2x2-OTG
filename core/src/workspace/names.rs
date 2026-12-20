//! The names and hidden items of each workspace. Names live in the workspace file, shared with the TOPPING app; Mix names and
//! hidden items have no place there and stay in a file of this program, with the names that still wait for the app to close
//! (it writes its own over the file on exit).
use super::names_file::{clean_name, in_file, parse_names, write_names_file};
use super::tpwork::path_of;
use crate::files::{Folders, read_copies, write_copies};
use crate::log::log;
use crate::state::{ItemId, ItemNames, Labels};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::ErrorKind;

const FILE: &str = "names.json";
const SAVE_MS: u64 = 1000;
const APP_MS: u64 = 2000;
const RETRY_MS: u64 = 10_000;
/// Checks without the app before its file is written: the one it saves on exit has to be read first.
const GONE_CHECKS: u32 = 2;

#[derive(Default)]
struct Space {
	name: String,
	mix: ItemNames,
	hidden: Vec<ItemId>,
	pending: ItemNames,
}

/// The keys are the names in lower case: Windows file names ignore case.
#[derive(Default)]
struct Store {
	current: Option<String>,
	spaces: BTreeMap<String, Space>,
}

fn parse(text: &str) -> Option<Store> {
	let raw: Map<String, Value> = serde_json::from_str(text).ok()?;
	let names = |v: &Value, file: bool| -> ItemNames {
		let all = v.as_object().into_iter().flatten();
		all.filter_map(|(id, name)| Some((ItemId::from_name(id)?, name.as_str()?))).filter(|(id, _)| in_file(*id) == file).map(|(id, name)| (id, clean_name(id, name))).collect()
	};
	let spaces = raw.get("spaces").and_then(Value::as_object).into_iter().flat_map(Map::values).filter_map(|s| {
		let name = s.get("name")?.as_str()?.to_owned();
		let hidden = s["hidden"].as_array().into_iter().flatten().filter_map(|id| ItemId::from_name(id.as_str()?)).collect();
		Some((name.to_lowercase(), Space { name, mix: names(&s["mix"], false), hidden, pending: names(&s["pending"], true) }))
	});
	Some(Store { spaces: spaces.collect(), current: raw.get("current").and_then(Value::as_str).map(str::to_owned) })
}

pub struct Names {
	folders: Folders,
	store: Store,
	/// Names in the file of the current workspace.
	from_file: ItemNames,
	labels: Labels,
	seen: Option<u64>,
	due: Option<u64>,
	gone: u32,
	failed: bool,
}

impl Names {
	pub fn load(folders: &Folders, now: u64) -> Self {
		let store = read_copies(&folders.own, FILE).iter().find_map(|(text, _)| parse(text)).unwrap_or_default();
		let waits = store.spaces.values().any(|s| !s.pending.is_empty());
		Self {
			folders: folders.clone(),
			store,
			from_file: ItemNames::new(),
			labels: Labels::default(),
			seen: None,
			due: waits.then_some(now + SAVE_MS),
			gone: 0,
			failed: false,
		}
	}

	/// The workspace the names belong to.
	pub fn current(&self) -> Option<&str> {
		self.store.current.as_deref()
	}
	/// True while names could not be written to the workspace file.
	pub fn failed(&self) -> bool {
		self.failed
	}
	pub fn labels(&self) -> &Labels {
		&self.labels
	}

	/// Follows the workspace of the values. `rev` moves each time one was read or saved; `saved`: it was saved, so the
	/// file holds the names already.
	pub fn sync(&mut self, space: Option<&str>, rev: u64, saved: bool, now: u64) {
		if self.seen == Some(rev) {
			return;
		}
		self.seen = Some(rev);
		let labels = std::mem::take(&mut self.labels);
		let moved = self.store.current.as_deref() != space;
		self.store.current = space.map(str::to_owned);
		self.from_file = ItemNames::new();
		if let Some(space) = self.space() {
			if saved {
				space.mix = labels.names.into_iter().filter(|(id, _)| !in_file(*id)).collect();
				space.hidden = labels.hidden;
				space.pending.clear();
			}
			let name = space.name.clone();
			let read = std::fs::read_to_string(path_of(&self.folders.topping, &name)).map_err(|e| e.to_string()).and_then(|t| parse_names(&t));
			self.from_file = read.unwrap_or_else(|e| {
				log(&format!("names not read: {e}"));
				ItemNames::new()
			});
		}
		if moved || saved {
			self.later(now + SAVE_MS);
		}
		self.apply();
	}

	/// Shown at once, written soon; "" goes back to the original name. False without a workspace.
	pub fn rename(&mut self, id: ItemId, text: &str, now: u64) -> bool {
		let name = clean_name(id, text);
		let same = self.labels.names.get(&id).map_or("", String::as_str) == name;
		let Some(space) = self.space() else { return false };
		if same {
			return true;
		}
		if in_file(id) {
			space.pending.insert(id, name);
		} else if name.is_empty() {
			space.mix.remove(&id);
		} else {
			space.mix.insert(id, name);
		}
		self.gone = 0;
		self.later(now + SAVE_MS);
		self.apply();
		true
	}

	pub fn hide(&mut self, id: ItemId, on: bool, now: u64) -> bool {
		let Some(space) = self.space() else { return false };
		space.hidden.retain(|x| *x != id);
		if on {
			space.hidden.push(id);
		}
		self.later(now + SAVE_MS);
		self.apply();
		true
	}

	/// Returns the texts written to workspace files: they hold no new values (see Watch::own_write).
	pub fn tick(&mut self, app_running: bool, now: u64) -> Vec<String> {
		if self.due.is_none_or(|due| now < due) {
			return Vec::new();
		}
		self.due = None;
		self.flush();
		if self.store.spaces.values().all(|s| s.pending.is_empty()) {
			return Vec::new();
		}
		self.gone = if app_running { 0 } else { self.gone + 1 };
		if self.gone < GONE_CHECKS {
			self.later(now + if app_running { APP_MS } else { SAVE_MS });
			return Vec::new();
		}
		let written = self.write_files();
		if self.failed {
			self.later(now + RETRY_MS);
		} else {
			self.gone = 0;
		}
		written
	}

	/// Keeps this program's own file (also called at the end).
	pub fn flush(&self) {
		let spaces: Map<String, Value> = (self.store.spaces.iter())
			.filter(|(_, s)| !(s.hidden.is_empty() && s.mix.is_empty() && s.pending.is_empty()))
			.map(|(key, s)| {
				let names = |n: &ItemNames| -> Map<String, Value> { n.iter().map(|(id, name)| (id.name().to_owned(), name.as_str().into())).collect() };
				(key.clone(), json!({ "name": s.name, "mix": names(&s.mix), "hidden": s.hidden, "pending": names(&s.pending) }))
			})
			.collect();
		if self.store.current.is_some() || !spaces.is_empty() {
			write_copies(&self.folders.own, FILE, &json!({ "current": self.store.current, "spaces": spaces }).to_string(), false);
		}
	}

	fn space(&mut self) -> Option<&mut Space> {
		let name = self.store.current.clone()?;
		Some(self.store.spaces.entry(name.to_lowercase()).or_insert_with(|| Space { name, ..Space::default() }))
	}

	fn apply(&mut self) {
		let mut names = self.from_file.clone();
		let mut hidden = Vec::new();
		if let Some(space) = self.space() {
			names.extend(space.pending.clone());
			names.extend(space.mix.clone());
			hidden = space.hidden.clone();
		}
		names.retain(|_, name| !name.is_empty());
		self.labels = Labels { names, hidden };
	}

	fn later(&mut self, at: u64) {
		self.due.get_or_insert(at);
	}

	fn write_files(&mut self) -> Vec<String> {
		let mut written = Vec::new();
		self.failed = false;
		let current = self.store.current.as_ref().map(|c| c.to_lowercase());
		for (key, space) in self.store.spaces.iter_mut().filter(|(_, s)| !s.pending.is_empty()) {
			match write_names_file(&path_of(&self.folders.topping, &space.name), &space.pending) {
				Ok(text) => {
					written.extend(text);
					let pending = std::mem::take(&mut space.pending);
					if Some(key) == current.as_ref() {
						self.from_file.extend(pending);
					}
				}
				// a deleted workspace needs no names
				Err(e) if e.kind() == ErrorKind::NotFound => space.pending.clear(),
				Err(e) => {
					self.failed = true;
					log(&format!("names not written: {e}"));
				}
			}
		}
		self.flush();
		written
	}
}
