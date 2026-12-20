use super::*;
use crate::actions::set_link;
use crate::protocol::decode;
use crate::state::*;

const V: f64 = 0x01ffffe0 as f64;

fn audible() -> MixerState {
	let mut s = MixerState::default();
	for id in ChannelId::ALL {
		let c = s.channel_mut(0, id);
		(c.vol_l, c.vol_r) = (V, V);
	}
	s
}
fn value(r: &[Report], group: u8, item: u8) -> Option<i32> {
	r.iter().find(|r| r.group == group && r.item == item).map(|r| r.value)
}

#[test]
fn states_golden() {
	let all = golden("states.json");
	assert_eq!(all.as_array().unwrap().len(), 200);
	for (i, c) in all.as_array().unwrap().iter().enumerate() {
		let s: MixerState = serde_json::from_value(c["state"].clone()).unwrap();
		assert_eq!(serde_json::json!(hexes(&state_reports(&s))), c["reports"], "state {i}");
	}
}

#[test]
fn state_reports_follow_the_order_of_the_app() {
	let got: Vec<_> = state_reports(&MixerState::default()).iter().map(|r| (r.group, r.item)).collect();
	let app: Vec<_> = startup_reports().iter().map(|h| decode(&unhex(h)).unwrap()).map(|r| (r.group, r.item)).collect();
	assert_eq!(got.len(), 138);
	assert_eq!(got, app);
}

#[test]
fn mix_reports_give_the_24_crosspoints_of_one_mix() {
	let r = mix_reports(&MixerState::default(), 2);
	assert_eq!(r.len(), 24);
	assert!(r.iter().all(|x| x.group == 0x65 || x.group == 0x66));
}

#[test]
fn a_fader_change_while_muted_restores_the_new_value() {
	let a = audible();
	let mut muted = a.clone();
	muted.channel_mut(0, ChannelId::Pb12).mute_l = true;
	assert_eq!(value(&diff_reports(&a, &muted), 0x61, 5), Some(0));
	let mut moved = muted.clone();
	moved.channel_mut(0, ChannelId::Pb12).vol_l = 0x01000000 as f64;
	assert!(diff_reports(&muted, &moved).iter().all(|r| r.value == 0));
	let mut unmuted = moved.clone();
	unmuted.channel_mut(0, ChannelId::Pb12).mute_l = false;
	assert_eq!(value(&diff_reports(&moved, &unmuted), 0x61, 5), Some(0x01000000));
	assert!(diff_reports(&unmuted, &unmuted).is_empty());
}

#[test]
fn two_solos_keep_both_audible() {
	let mut s = audible();
	for id in [ChannelId::Pb12, ChannelId::Pb34] {
		let c = s.channel_mut(0, id);
		(c.solo_l, c.solo_r) = (true, true);
	}
	let r = state_reports(&s);
	assert_eq!((value(&r, 0x61, 1), value(&r, 0x61, 5), value(&r, 0x62, 8)), (Some(0), Some(V as i32), Some(V as i32)));
	let c = s.channel_mut(0, ChannelId::Pb12);
	(c.solo_l, c.solo_r) = (false, false);
	let r = state_reports(&s);
	assert_eq!((value(&r, 0x61, 5), value(&r, 0x61, 7)), (Some(0), Some(V as i32)));
}

#[test]
fn phase_survives_mute() {
	let mut s = MixerState::default();
	(s.inputs.in2.phase, s.inputs.in2.mute) = (true, true);
	assert_eq!(value(&state_reports(&s), 0x23, 5), Some(0));
	s.inputs.in2.mute = false;
	assert_eq!(value(&state_reports(&s), 0x23, 5), Some(-0x02000000));
}

#[test]
fn link_off_splits_a_stereo_pair_into_two_centred_monos() {
	let mut s = audible();
	let four = |s: &MixerState| {
		let r = state_reports(s);
		[(0x61, 5), (0x62, 5), (0x61, 6), (0x62, 6)].map(|(g, i)| value(&r, g, i).unwrap())
	};
	set_link(s.channel_mut(0, ChannelId::Pb12), false);
	assert_eq!(four(&s), [0x00fffff0; 4]);
	set_link(s.channel_mut(0, ChannelId::Pb12), true);
	assert_eq!(four(&s), [V as i32, 0, 0, V as i32]);
}

#[test]
fn pan_phase_and_output_mute() {
	let mut s = audible();
	s.channel_mut(0, ChannelId::In12).pan_l = 0.0;
	s.channel_mut(0, ChannelId::Pb12).phase_l = true;
	s.outputs.out12.mute_r = true;
	let r = state_reports(&s);
	assert_eq!((value(&r, 0x61, 1), value(&r, 0x62, 1)), (Some(V as i32), Some(0)));
	assert_eq!((value(&r, 0x61, 5), value(&r, 0x62, 5)), (Some(-(V as i32)), Some(0)));
	assert_eq!(value(&r, 0x32, 3), Some(0));
	assert_eq!(serde_json::from_str::<MixerState>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
}

#[test]
fn input_solo_is_stored_but_sends_nothing() {
	let a = MixerState::default();
	let mut b = a.clone();
	b.inputs.in1.solo = true;
	assert!(diff_reports(&a, &b).is_empty());
}

#[test]
fn source_label_takes_the_first_item_with_a_name() {
	let id = |s| ItemId::from_name(s).unwrap();
	let mut l = Labels::default();
	assert_eq!(l.source_label(SourceId::Mobile), None);
	l.names.insert(id("sound.otg"), "폰".into());
	assert_eq!(l.source_label(SourceId::Mobile), Some("폰"));
	l.names.insert(id("input.mobile"), "휴대폰".into());
	assert_eq!(l.source_label(SourceId::Mobile), Some("휴대폰"));
	// hidden only when every item of the source is
	l.hidden = vec![id("sound.otg"), id("mix.1")];
	assert_eq!(l.hidden_sources(), [SourceId::MixB]);
	l.hidden.push(id("input.mobile"));
	assert_eq!(l.hidden_sources(), [SourceId::MixB, SourceId::Mobile]);
	assert_eq!(ItemId::ALL.len(), 19);
	assert!(ItemId::from_name("__proto__").is_none());
}
