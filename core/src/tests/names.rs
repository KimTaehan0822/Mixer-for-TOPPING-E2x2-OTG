use super::*;
use crate::files::write_copies;
use crate::state::*;
use crate::workspace::*;

fn id(name: &str) -> ItemId {
	ItemId::from_name(name).unwrap()
}
struct T {
	p: Place,
	names: Names,
	rev: u64,
	now: u64,
}
impl T {
	fn new() -> Self {
		let p = Place::new();
		let none = ItemId::ALL.into_iter().map(|i| (i, String::new())).collect();
		let plain = write_names(&fixture("workspace.TPwork"), &none).unwrap();
		p.write("App", &plain);
		p.write("Other", &write_names(&plain, &[(id("sound.pb12"), "다른 이름".to_owned())].into()).unwrap());
		let names = Names::load(&p.folders, 0);
		let mut t = Self { p, names, rev: 0, now: 0 };
		t.to("App", false);
		t
	}
	fn to(&mut self, space: &str, saved: bool) {
		self.rev += 1;
		self.names.sync(Some(space), self.rev, saved, self.now);
	}
	fn restart(&mut self) {
		self.names = Names::load(&self.p.folders, self.now);
	}
	/// Ticks every 100 ms for so many ms; returns how many files were written.
	fn run(&mut self, running: bool, ms: u64) -> usize {
		let mut written = 0;
		for _ in 0..ms / 100 {
			self.now += 100;
			written += self.names.tick(running, self.now).len();
		}
		written
	}
	fn rename(&mut self, item: &str, name: &str) {
		assert!(self.names.rename(id(item), name, self.now));
	}
	fn shown(&self, item: &str) -> Option<&str> {
		self.names.labels().names.get(&id(item)).map(String::as_str)
	}
	fn in_file(&self, space: &str, item: &str) -> Option<String> {
		parse_names(&self.p.read(space)).unwrap().get(&id(item)).cloned()
	}
}

#[test]
fn names_come_from_the_workspace_and_follow_a_load() {
	let mut t = T::new();
	assert_eq!(t.shown("sound.pb12"), None);
	t.to("Other", false);
	assert_eq!(t.shown("sound.pb12"), Some("다른 이름"));
}

#[test]
fn without_a_workspace_nothing_is_kept() {
	let p = Place::new();
	let mut n = Names::load(&p.folders, 0);
	assert!(!n.rename(id("mix.0"), "x", 0) && !n.hide(id("mix.0"), true, 0));
}

#[test]
fn a_name_is_shown_at_once_then_written_without_touching_values_or_the_file_time() {
	let mut t = T::new();
	set_time(&t.p.path("App"), 1_767_323_045_000);
	let values = parse_workspace(&t.p.read("App")).unwrap();
	t.rename("sound.pb34", "  음악 ");
	assert_eq!(t.shown("sound.pb34"), Some("음악"));
	assert_eq!(t.run(false, 900), 0);
	assert_eq!(t.run(false, 3000), 1);
	assert_eq!(t.in_file("App", "sound.pb34").as_deref(), Some("음악"));
	assert_eq!(parse_workspace(&t.p.read("App")).unwrap(), values);
	let time = std::fs::metadata(t.p.path("App")).unwrap().modified().unwrap();
	assert_eq!(time.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(), 1_767_323_045_000);
	t.rename("sound.pb34", "");
	assert_eq!(t.shown("sound.pb34"), None);
	t.run(false, 3000);
	assert_eq!(t.in_file("App", "sound.pb34"), None);
}

#[test]
fn while_the_app_runs_the_file_is_left_alone_until_it_is_gone_for_two_checks() {
	let mut t = T::new();
	t.rename("route.out12", "스피커");
	assert_eq!(t.run(true, 10_000), 0);
	// the app saves its own names on exit: the new one stays on the screen
	t.to("App", false);
	assert_eq!(t.shown("route.out12"), Some("스피커"));
	let mut first = 0;
	while t.run(false, 100) == 0 {
		first += 100;
		assert!(first < 5000);
	}
	assert!(first >= 900, "one check is not enough: {first}");
	assert_eq!(t.in_file("App", "route.out12").as_deref(), Some("스피커"));
}

#[test]
fn a_waiting_name_survives_a_restart_and_goes_to_its_own_workspace() {
	let mut t = T::new();
	t.rename("sound.pb12", "방송");
	t.to("Other", false);
	t.names.flush();
	t.restart();
	t.to("App", false);
	assert_eq!(t.shown("sound.pb12"), Some("방송"));
	t.run(false, 5000);
	assert_eq!(t.in_file("App", "sound.pb12").as_deref(), Some("방송"));
	assert_eq!(t.in_file("Other", "sound.pb12").as_deref(), Some("다른 이름"));
}

#[test]
fn mix_names_and_hidden_items_are_kept_per_workspace_and_over_a_restart() {
	let mut t = T::new();
	t.rename("mix.1", "방송");
	assert!(t.names.hide(id("sound.pb78"), true, t.now));
	t.to("Other", false);
	assert_eq!(*t.names.labels(), Labels { names: [(id("sound.pb12"), "다른 이름".to_owned())].into(), hidden: vec![] });
	t.names.hide(id("mix.3"), true, t.now);
	t.names.flush();
	t.restart();
	assert_eq!(t.names.current(), Some("Other"));
	t.to("Other", false);
	assert_eq!(t.names.labels().hidden, [id("mix.3")]);
	t.to("App", false);
	assert_eq!((t.shown("mix.1"), t.names.labels().hidden.as_slice()), (Some("방송"), [id("sound.pb78")].as_slice()));
	t.names.hide(id("sound.pb78"), false, t.now);
	assert!(t.names.labels().hidden.is_empty());
}

#[test]
fn saving_as_another_workspace_takes_names_and_hidden_items_along() {
	let mut t = T::new();
	t.rename("sound.pb12", "게임");
	t.rename("mix.0", "헤드폰");
	t.names.hide(id("route.lp56"), true, t.now);
	let s = parse_workspace(&t.p.read("App")).unwrap();
	save_workspace(&s, &t.names.labels().names, &t.p.folders.topping, Some(&t.p.path("App")), "Fresh", false).unwrap();
	t.to("Fresh", true);
	assert_eq!(t.in_file("Fresh", "sound.pb12").as_deref(), Some("게임"));
	assert_eq!((t.shown("mix.0"), t.names.labels().hidden.as_slice()), (Some("헤드폰"), [id("route.lp56")].as_slice()));
	t.rename("sound.pb12", "새 이름");
	t.run(false, 5000);
	assert_eq!(t.in_file("Fresh", "sound.pb12").as_deref(), Some("새 이름"));
	assert_eq!(t.in_file("App", "sound.pb12").as_deref(), Some("게임"));
}

#[test]
fn a_workspace_that_cannot_be_written_is_reported_and_tried_again() {
	let mut t = T::new();
	let blocked = t.p.folders.topping.join("E2X2_OTG").join(".E2X2_OTG_App.tmp");
	std::fs::create_dir(&blocked).unwrap();
	t.rename("sound.pb12", "방송");
	t.run(false, 5000);
	assert!(t.names.failed());
	assert_eq!(t.shown("sound.pb12"), Some("방송"));
	std::fs::remove_dir(&blocked).unwrap();
	t.run(false, 15_000);
	assert!(!t.names.failed());
	assert_eq!(t.in_file("App", "sound.pb12").as_deref(), Some("방송"));
}

#[test]
fn names_of_a_deleted_workspace_are_dropped() {
	let mut t = T::new();
	t.rename("sound.pb12", "방송");
	std::fs::remove_file(t.p.path("App")).unwrap();
	t.run(false, 5000);
	assert!(!t.names.failed());
}

#[test]
fn broken_or_foreign_data_in_the_names_file_is_dropped() {
	let mut t = T::new();
	for text in ["{", "[]", r#"{"current":5,"spaces":{"app":{"name":"App","mix":{"mix.9":"x","mix.1":7},"hidden":["nope",3,"mix.1"],"pending":[]}}}"#] {
		write_copies(&t.p.folders.own, "names.json", text, false);
		t.restart();
		t.to("App", false);
		assert_eq!(t.shown("mix.1"), None);
	}
	assert_eq!(t.names.labels().hidden, [id("mix.1")]);
}
