use super::{ChannelId, MixerState, RouteId};
use crate::protocol::*;

/// The input items of each strip, L and R.
fn items(id: ChannelId) -> (u8, u8) {
	match id {
		ChannelId::In12 => (1, 2),
		ChannelId::Otg => (3, 4),
		ChannelId::Pb12 => (5, 6),
		ChannelId::Pb34 => (7, 8),
		ChannelId::Pb56 => (9, 10),
		ChannelId::Pb78 => (11, 12),
	}
}

/// The volume groups (L, R) and the source group.
fn groups(id: RouteId) -> ([u8; 2], u8) {
	match id {
		RouteId::Out12 => ([0x31, 0x32], 0x35),
		RouteId::Mobile => ([0x33, 0x34], 0x36),
		RouteId::Spdif => ([0x5a, 0x5b], 0x5c),
		RouteId::Lp12 => ([0x51, 0x52], 0x57),
		RouteId::Lp34 => ([0x53, 0x54], 0x58),
		RouteId::Lp56 => ([0x55, 0x56], 0x59),
	}
}

fn share(vol: f64, part: f64, phase: bool) -> i32 {
	let v = js_round(vol * part) as i32;
	if phase { -v } else { v }
}

/// The 24 crosspoints of one mix, in the app's order: per input item, L bus then R bus.
pub fn mix_reports(s: &MixerState, mix: usize) -> Vec<Report> {
	let [left, right] = MIX_GROUPS[mix];
	let solo = ChannelId::ALL.iter().any(|&id| s.channel(mix, id).solo_l || s.channel(mix, id).solo_r);
	let mut out = Vec::with_capacity(24);
	for id in ChannelId::ALL {
		let c = s.channel(mix, id);
		let (l, r) = items(id);
		for (item, vol, pan, mute, soloed, phase) in [(l, c.vol_l, c.pan_l, c.mute_l, c.solo_l, c.phase_l), (r, c.vol_r, c.pan_r, c.mute_r, c.solo_r, c.phase_r)] {
			let v = if mute || (solo && !soloed) { 0.0 } else { vol };
			out.push(Report { group: left, item, value: share(v, 1.0 - pan, phase) });
			out.push(Report { group: right, item, value: share(v, pan, phase) });
		}
	}
	out
}

/// Every value the app sends at its start, in the same order (without the 11 01 start command).
pub fn state_reports(s: &MixerState) -> Vec<Report> {
	let mut out = Vec::with_capacity(138);
	let mut put = |group: u8, item: u8, value: i32| out.push(Report { group, item, value });
	for (item, on) in [(1, s.phones.hp), (3, s.phones.trs), (5, s.phones.aux)] {
		put(PHONES, item, on as i32);
	}
	// shortcut: 37 02/04/06 are always 1 in the app's start and never sent on changes; meaning unknown, model them once seen changing
	for item in [2, 4, 6] {
		put(PHONES, item, 1);
	}
	for ((group, item), on) in [(GAIN_OUT12, s.outputs.out12.gain_btn), (GAIN_MOBILE, s.outputs.mobile.gain_btn)] {
		put(group, item, on.unwrap_or(false) as i32);
	}
	const ORDER: [RouteId; 6] = [RouteId::Out12, RouteId::Mobile, RouteId::Lp12, RouteId::Lp34, RouteId::Lp56, RouteId::Spdif];
	for id in ORDER {
		put(groups(id).1, 1, s.route(id).source as i32);
	}
	for id in ORDER {
		let (vol, r) = (groups(id).0, s.route(id));
		put(vol[0], 3, if r.mute_l { 0 } else { r.vol_l as i32 });
		put(vol[1], 3, if r.mute_r { 0 } else { r.vol_r as i32 });
	}
	out.extend((0..4).flat_map(|m| mix_reports(s, m)));
	let inputs = [(IN1, &s.inputs.in1), (MOBILE_IN, &s.inputs.mobile), (IN2, &s.inputs.in2), (IN4, &s.inputs.in4)];
	for (group, i) in inputs {
		for (item, on) in [(ITEM_MON, i.mon), (ITEM_48V, i.p48v), (ITEM_INST, i.inst)] {
			out.push(Report { group, item, value: on as i32 });
		}
	}
	for (group, i) in inputs {
		// shortcut: input solo has no observed USB effect yet, model it once captured
		let gain = if i.phase { -i.gain } else { i.gain } as i32;
		out.push(Report { group, item: ITEM_GAIN, value: if i.mute { 0 } else { gain } });
	}
	out
}

/// Only the reports whose value differs between the two states.
pub fn diff_reports(prev: &MixerState, next: &MixerState) -> Vec<Report> {
	state_reports(prev).into_iter().zip(state_reports(next)).filter(|(a, b)| a.value != b.value).map(|(_, b)| b).collect()
}
