use super::*;
use crate::connection::*;
use crate::state::*;
use crate::world::*;

fn with_out(vol_l: f64) -> MixerState {
	let mut s = MixerState::default();
	s.outputs.out12.vol_l = vol_l;
	s
}
/// A connected mixer with this state loaded and nothing sent yet.
fn setup(s: Option<MixerState>) -> (Connection, FakeWorld) {
	let mut w = FakeWorld::new();
	let mut c = Connection::new();
	if let Some(s) = s {
		c.take(s, Some("App".into()));
	}
	c.attach(w.open_device().unwrap(), false, 0);
	(c, w)
}
fn sent(w: &FakeWorld) -> Vec<Report> {
	w.lock().sent.clone()
}

#[test]
fn sends_only_what_changed() {
	let (mut c, w) = setup(Some(MixerState::default()));
	let before = c.state.clone();
	c.update(|s| s.mixes[0].channels.pb12.vol_l = 123456.0);
	assert_eq!(sent(&w), diff_reports(&before, &c.state));
	assert!((1..5).contains(&sent(&w).len()));
	let n = sent(&w).len();
	c.update(|_| {});
	assert_eq!(sent(&w).len(), n);
}

#[test]
fn a_second_attach_sends_everything_once() {
	let (mut c, mut w) = setup(Some(with_out(5.0)));
	c.detach();
	assert!(!c.online());
	c.attach(w.open_device().unwrap(), true, 0);
	assert!(c.online());
	assert_eq!(sent(&w), state_reports(&with_out(5.0)));
	assert_eq!(sent(&w).len(), 138);
}

#[test]
fn taking_a_state_sends_nothing_and_loading_sends_all() {
	let (mut c, w) = setup(Some(with_out(1.0)));
	assert_eq!(sent(&w).len(), 0);
	c.take(with_out(2.0), None);
	assert_eq!(sent(&w).len(), 0);
	c.load_state(with_out(3.0), None);
	assert_eq!(sent(&w), state_reports(&with_out(3.0)));
}

#[test]
fn without_a_workspace_nothing_is_ever_sent() {
	let (mut c, mut w) = setup(None);
	c.update(|s| s.outputs.out12.vol_l = 9.0);
	c.resend();
	c.detach();
	c.attach(w.open_device().unwrap(), true, 0);
	assert!(!c.loaded);
	assert_eq!((&c.state, c.rev), (&MixerState::default(), 0));
	assert_eq!(sent(&w).len(), 0);
}

#[test]
fn following_sends_only_the_differences_but_the_first_one_nothing() {
	let (mut c, w) = setup(None);
	c.follow(with_out(1.0), Some("A".into()));
	assert!(c.loaded && sent(&w).is_empty());
	c.follow(with_out(2.0), Some("B".into()));
	assert_eq!(sent(&w), diff_reports(&with_out(1.0), &with_out(2.0)));
	assert_eq!((c.space.as_deref(), c.space_rev), (Some("B"), 2));
}

#[test]
fn changes_made_while_disconnected_are_not_replayed() {
	let (mut c, mut w) = setup(Some(with_out(1.0)));
	c.detach();
	c.update(|s| s.outputs.out12.vol_l = 2000.0);
	c.attach(w.open_device().unwrap(), true, 0);
	assert_eq!(c.state, with_out(1.0));
	assert_eq!(sent(&w), state_reports(&with_out(1.0)));
}

#[test]
fn saving_marks_the_workspace_and_store_needs_the_device() {
	let (mut c, w) = setup(Some(with_out(1.0)));
	c.saved_as("Mine");
	assert_eq!((c.space.as_deref(), c.space_saved), (Some("Mine"), true));
	assert!(c.store_on_device());
	assert_eq!(sent(&w), [crate::protocol::STORE]);
	c.take(with_out(1.0), None);
	assert!(!c.space_saved);
	c.detach();
	assert!(!c.store_on_device());
}

fn data(c: &mut Connection, text: &str, now: u64) {
	c.on_data(&unhex(text), now);
}

#[test]
fn meters_go_quiet_after_500_ms_of_silence() {
	let (mut c, _w) = setup(None);
	let out1l = 12;
	assert!(c.levels().iter().all(Option::is_none) && c.levels().len() == 24);
	data(&mut c, "22332001013101ffffff391afa667700", 100);
	let level = c.levels()[out1l].unwrap();
	assert_eq!(level, (level * 10.0).round() / 10.0);
	c.check_meters(600);
	assert!(c.levels()[out1l].is_some());
	c.check_meters(601);
	assert!(c.levels()[out1l].is_none());
}

#[test]
fn device_buttons_update_the_state_without_sending() {
	let (mut c, w) = setup(Some(MixerState::default()));
	for t in [
		"22332001012103000000014cc1667700", // INST 1 on
		"2233200101230300000001aec0667700", // INST 2 on
		"22332001012101000000014cc1667700", // MON 1 on
		"22332001012302000000014cc1667700", // 48V 2 on
		"2233200101350200000000583e667700", // Gain off
	] {
		let rev = c.rev;
		data(&mut c, t, 0);
		assert_eq!(c.rev, rev + 1);
	}
	let i = &c.state.inputs;
	assert!(i.in1.inst && i.in2.inst && i.in1.mon && i.in2.p48v && !i.in1.p48v);
	assert_eq!(c.state.outputs.out12.gain_btn, Some(false));
	data(&mut c, "223320010135020000000198ff667700", 0); // Gain on
	data(&mut c, "22332001012103000000008c00667700", 0); // INST 1 off
	assert_eq!(c.state.outputs.out12.gain_btn, Some(true));
	assert!(!c.state.inputs.in1.inst);
	// the knob (35 03) is not modelled, and a meter is no change of the values
	let rev = c.rev;
	data(&mut c, "22332001013503000000039943667700", 0);
	data(&mut c, "22332001013101ffffff391afa667700", 0);
	assert_eq!(c.rev, rev);
	assert!(sent(&w).is_empty());
}

#[test]
fn rev_moves_on_update_load_and_follow() {
	let (mut c, _w) = setup(Some(with_out(1.0)));
	let mut last = c.rev;
	let mut moved = |c: &Connection| std::mem::replace(&mut last, c.rev) != c.rev;
	c.update(|s| s.outputs.out12.vol_l = 5.0);
	assert!(moved(&c));
	c.load_state(with_out(6.0), None);
	assert!(moved(&c));
	c.follow(with_out(7.0), None);
	assert!(moved(&c));
}
