use crate::actions::*;
use crate::protocol::{MeterChannel, db_to_raw, js_round, raw_to_db};
use crate::state::*;

fn moved(l: f64, r: f64, db: Option<f64>) -> (Option<f64>, Option<f64>) {
	let raw = |db: f64| if db.is_finite() { db_to_raw(db) } else { 0.0 };
	let (mut a, mut b) = (raw(l), raw(r));
	move_pair(&mut a, &mut b, db);
	let back = |x: f64| (x > 0.0).then(|| js_round(raw_to_db(x) * 10.0) / 10.0);
	(back(a), back(b))
}
const OFF: f64 = f64::NEG_INFINITY;

#[test]
fn vol_sets_both_sides_when_equal_and_silence() {
	assert_eq!(moved(0.0, 0.0, Some(-12.3)), (Some(-12.3), Some(-12.3)));
	assert_eq!(moved(0.0, -6.0, None), (None, None));
	assert_eq!(moved(OFF, OFF, Some(-20.0)), (Some(-20.0), Some(-20.0)));
}

#[test]
fn vol_keeps_the_difference_between_l_and_r() {
	assert_eq!(moved(-6.0, -10.0, Some(0.0)), (Some(0.0), Some(-4.0)));
	// the quieter side stops at the floor
	assert_eq!(moved(-6.0, -10.0, Some(-58.0)), (Some(-58.0), Some(-60.0)));
}

#[test]
fn vol_keeps_a_silent_side_silent() {
	assert_eq!(moved(-6.0, OFF, Some(0.0)), (Some(0.0), None));
}

#[test]
fn gain_stays_within_0_and_20_db() {
	assert_eq!(gain_raw(-5.0), db_to_raw(0.0));
	assert_eq!(gain_raw(25.0), db_to_raw(20.0));
}

#[test]
fn linked_pan_moves_only_one_side() {
	let mut c = MixerState::default().mixes[0].channels.pb12.clone();
	for (percent, want) in [(50.0, (0.5, 1.0)), (-50.0, (0.0, 0.5)), (0.0, (0.0, 1.0)), (100.0, (1.0, 1.0))] {
		set_pan(&mut c, Side::Pair, percent);
		assert_eq!((c.pan_l, c.pan_r), want, "{percent}");
	}
	// a single side of a linked strip means the pair
	set_pan(&mut c, Side::L, 0.0);
	assert_eq!((c.pan_l, c.pan_r), (0.0, 1.0));
}

#[test]
fn unlinked_pan_moves_the_side_or_both_with_their_width() {
	let mut c = MixerState::default().mixes[0].channels.in12.clone();
	set_pan(&mut c, Side::L, -100.0);
	assert_eq!((c.pan_l, c.pan_r), (0.0, 0.5));
	set_pan(&mut c, Side::Pair, 100.0);
	assert_eq!((c.pan_l, c.pan_r), (0.5, 1.0));
	assert_eq!((pan_percent(c.pan_l), pan_percent(c.pan_r)), (0.0, 100.0));
}

#[test]
fn meters_come_as_sounds_then_outputs_then_loopbacks() {
	let want = "in1L_A in2R_A otgL_A otgR_A pb12L_A pb12R_A pb34L_A pb34R_A pb56L_A pb56R_A pb78L_A pb78R_A out1L_A out2R_A mobileL_A mobileR_A spdifL_B spdifR_B lp12L_A lp12R_A lp34L_A lp34R_A lp56L_A lp56R_A";
	assert_eq!(METERS.to_vec(), want.split(' ').map(|n| MeterChannel::from_name(n).unwrap()).collect::<Vec<_>>());
}
