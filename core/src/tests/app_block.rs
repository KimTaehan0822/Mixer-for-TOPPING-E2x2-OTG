use super::*;
use crate::app_block::*;
use crate::files::{read_copies, write_copies};
use crate::world::*;

fn entry() -> RunEntry {
	RunEntry { kind: RunKind::String, value: r#""C:\프로그램\ToppingPro.lnk" --autostart"#.into() }
}
struct T {
	p: Place,
	w: FakeWorld,
	guard: AppGuard,
	/// How often tick or close_app said that the app was closed just now.
	closed: u32,
}
impl T {
	fn new(running: bool, entry: Option<RunEntry>) -> Self {
		Self::at(Place::new(), running, entry)
	}
	fn at(p: Place, running: bool, entry: Option<RunEntry>) -> Self {
		let w = FakeWorld::new();
		(w.lock().topping, w.lock().topping_run) = (Some(running), entry);
		Self { guard: AppGuard::load(&p.folders.own), p, w, closed: 0 }
	}
	fn start(mut self) -> Self {
		let running = self.running();
		self.guard.start(running, &mut self.w);
		self
	}
	fn running(&self) -> bool {
		self.w.lock().topping.unwrap()
	}
	fn run(&self, on: bool) {
		self.w.lock().topping = Some(on);
	}
	fn enable(&mut self) {
		self.guard.enable(&mut self.w).unwrap();
	}
	fn tick(&mut self, n: usize) {
		for _ in 0..n {
			let running = self.running();
			self.closed += self.guard.tick(running, &mut self.w) as u32;
		}
	}
	fn block(&self) -> Block {
		self.guard.status().block
	}
	fn kills(&self) -> usize {
		self.w.lock().calls.iter().filter(|c| **c == "kill").count()
	}
	fn entry(&self) -> Option<RunEntry> {
		self.w.lock().topping_run.clone()
	}
	fn stored(&self) -> Value {
		serde_json::from_str(&read_copies(&self.p.folders.own, "app-block.json")[0].0).unwrap()
	}
}

#[test]
fn off_by_default_nothing_is_killed_or_changed() {
	let mut t = T::new(true, Some(entry())).start();
	t.tick(3);
	assert_eq!(t.block(), Block::Off);
	assert!(!t.guard.blocking() && t.guard.status().running);
	assert!(t.w.lock().calls.is_empty());
}

#[test]
fn blocking_kills_the_app_and_says_so_once() {
	let mut t = T::new(false, None);
	t.enable();
	assert!(t.guard.blocking());
	t.run(true);
	t.tick(1);
	assert_eq!((t.closed, t.kills()), (1, 1));
	t.tick(3);
	assert_eq!((t.closed, t.kills()), (1, 1));
	let s = t.guard.status();
	assert!(!s.running && s.closed_at.is_some() && s.error.is_none());
}

#[test]
fn turning_it_on_while_the_app_runs_asks_first() {
	let mut t = T::new(true, Some(entry()));
	t.enable();
	t.tick(3);
	assert_eq!(t.block(), Block::Ask);
	assert!(!t.guard.blocking()); // the app still owns the values
	assert_eq!(t.kills(), 0);
	assert!(t.guard.close_app(&mut t.w));
	assert_eq!((t.block(), t.kills()), (Block::Blocking, 1));
}

#[test]
fn starting_while_the_app_runs_asks_first_and_a_closed_app_blocks() {
	let mut a = T::new(false, None);
	a.enable();
	let mut b = T::at(a.p, true, None).start();
	b.tick(3);
	assert_eq!((b.block(), b.kills()), (Block::Ask, 0));
	b.run(false); // the app closed by itself
	b.tick(5);
	assert_eq!(b.block(), Block::Blocking);
	assert_eq!(T::at(b.p, false, None).start().block(), Block::Blocking);
}

#[test]
fn an_app_closed_while_the_question_waits_blocks_only_after_5_checks() {
	let mut t = T::new(true, None);
	t.enable();
	t.run(false);
	t.tick(4);
	assert_eq!(t.block(), Block::Ask);
	t.run(true);
	t.tick(1);
	t.run(false);
	t.tick(4);
	assert_eq!(t.block(), Block::Ask);
	t.tick(1);
	assert_eq!((t.block(), t.kills()), (Block::Blocking, 0));
}

#[test]
fn an_allowed_app_is_never_killed() {
	let mut t = T::new(true, None);
	t.enable();
	t.guard.allow();
	t.tick(3600);
	assert_eq!((t.block(), t.kills()), (Block::Allowed, 0));
}

#[test]
fn allowed_before_the_app_starts_waits_for_it_and_a_short_restart_stays_allowed() {
	let mut t = T::new(false, None);
	t.enable();
	t.guard.allow();
	t.tick(60);
	assert_eq!(t.block(), Block::Allowed);
	for (running, n) in [(true, 1), (false, 4), (true, 1)] {
		t.run(running);
		t.tick(n);
	}
	assert_eq!((t.block(), t.kills()), (Block::Allowed, 0));
}

#[test]
fn blocking_returns_after_the_allowed_app_is_gone_or_on_request() {
	let mut t = T::new(true, None);
	t.enable();
	t.guard.allow();
	t.tick(1);
	t.run(false);
	t.tick(4);
	assert_eq!(t.block(), Block::Allowed);
	t.tick(1);
	assert_eq!(t.block(), Block::Blocking);
	t.guard.allow();
	t.run(true);
	t.tick(1);
	t.guard.resume();
	t.tick(1);
	assert_eq!(t.kills(), 1);
}

#[test]
fn allowing_or_resuming_while_off_does_nothing() {
	let mut t = T::new(true, None);
	t.guard.allow();
	t.guard.resume();
	assert_eq!(t.block(), Block::Off);
}

#[test]
fn the_autostart_value_is_stored_then_removed_and_put_back_unchanged() {
	let mut t = T::new(false, Some(entry()));
	t.enable();
	assert_eq!(t.entry(), None);
	assert_eq!(t.stored(), serde_json::json!({ "enabled": true, "entry": { "kind": "String", "value": entry().value } }));
	t.guard.disable(&mut t.w);
	assert_eq!((t.entry(), t.block()), (Some(entry()), Block::Off));
	assert_eq!(t.stored(), serde_json::json!({ "enabled": false }));
}

#[test]
fn when_the_value_cannot_be_stored_it_is_not_removed_and_blocking_stays_off() {
	let mut t = T::new(false, Some(entry()));
	for folder in &t.p.folders.own {
		std::fs::write(folder, "files where the folders should be").unwrap();
	}
	assert!(t.guard.enable(&mut t.w).is_err());
	assert!(t.w.lock().calls.is_empty());
	assert_eq!((t.entry(), t.block(), t.guard.status().error), (Some(entry()), Block::Off, Some(BlockError::RunEntry)));
}

#[test]
fn when_the_value_cannot_be_removed_blocking_stays_off() {
	let mut t = T::new(false, Some(entry()));
	t.w.lock().fail_remove = true;
	assert!(t.guard.enable(&mut t.w).is_err());
	assert_eq!((t.entry(), t.block(), &t.stored()["enabled"]), (Some(entry()), Block::Off, &Value::Bool(false)));
}

#[test]
fn turning_it_off_keeps_a_value_the_app_made_again() {
	let mut t = T::new(false, Some(entry()));
	t.enable();
	let newer = RunEntry { kind: RunKind::String, value: "newer".into() };
	t.w.lock().topping_run = Some(newer.clone());
	t.guard.disable(&mut t.w);
	assert_eq!(t.entry(), Some(newer));
	assert!(!t.w.lock().calls.contains(&"write"));
}

#[test]
fn a_value_the_app_made_again_while_blocking_is_stored_and_removed_again() {
	let mut t = T::new(false, Some(entry()));
	t.enable();
	t.run(true);
	t.w.lock().topping_run = Some(RunEntry { kind: RunKind::ExpandString, value: "%X%".into() });
	t.tick(1);
	assert_eq!(t.entry(), None);
	assert_eq!(t.stored()["entry"], serde_json::json!({ "kind": "ExpandString", "value": "%X%" }));
}

#[test]
fn without_an_autostart_value_turning_it_off_creates_none() {
	let mut t = T::new(false, None);
	t.enable();
	t.guard.disable(&mut t.w);
	assert_eq!(t.entry(), None);
	assert!(t.w.lock().calls.is_empty());
}

#[test]
fn a_value_that_could_not_be_put_back_is_tried_again_at_the_next_start() {
	let mut a = T::new(false, Some(entry()));
	a.enable();
	a.w.lock().fail_write = true;
	a.guard.disable(&mut a.w);
	assert_eq!((a.block(), a.guard.status().error), (Block::Off, Some(BlockError::RunEntry)));
	let b = T::at(a.p, false, None).start();
	assert_eq!(b.entry(), Some(entry()));
	assert_eq!(b.stored(), serde_json::json!({ "enabled": false }));
}

#[test]
fn closing_the_app_without_the_option_kills_it_once_and_stays_off() {
	let mut t = T::new(true, None);
	assert!(t.guard.close_app(&mut t.w));
	t.run(true);
	t.tick(3);
	assert_eq!((t.block(), t.kills()), (Block::Off, 1));
}

#[test]
fn a_failed_kill_is_reported_until_one_works() {
	let mut t = T::new(false, None);
	t.enable();
	t.w.lock().kill_works = false;
	t.run(true);
	t.tick(3);
	assert_eq!((t.guard.status().error, t.closed), (Some(BlockError::KillFailed), 0));
	t.w.lock().kill_works = true;
	t.tick(1);
	assert_eq!((t.guard.status().error, t.closed), (None, 1));
}

#[test]
fn a_broken_file_means_off_and_an_unknown_entry_is_dropped() {
	for (text, block) in [("{", Block::Off), (r#"{"enabled":1}"#, Block::Off), (r#"{"enabled":true,"entry":{"kind":"DWord","value":3}}"#, Block::Blocking)] {
		let p = Place::new();
		write_copies(&p.folders.own, "app-block.json", text, false);
		let mut t = T::at(p, false, None).start();
		assert_eq!(t.block(), block, "{text}");
		t.guard.disable(&mut t.w);
		assert_eq!(t.entry(), None);
	}
}

#[test]
fn the_status_has_the_names_the_page_knows() {
	let mut t = T::new(true, None);
	t.enable();
	assert_eq!(serde_json::to_value(t.guard.status()).unwrap(), serde_json::json!({ "running": true, "block": "ask", "closedAt": null, "error": null }));
	assert_eq!(serde_json::to_value([BlockError::KillFailed, BlockError::RunEntry]).unwrap(), serde_json::json!(["kill-failed", "run-entry"]));
}
