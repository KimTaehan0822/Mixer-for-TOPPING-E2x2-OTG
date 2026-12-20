//! What a volume, gain or pan command does to the values. The order of the sums is the plugin's: another one gives another last digit.
use crate::protocol::{MeterChannel, db_to_raw, js_round, meter_channel, raw_to_db};
use crate::state::MixChannel;

/// Volumes go from silence, then -60, up to +12 dB, like in the TOPPING app.
pub const FLOOR_DB: f64 = -60.0;
pub const MAX_DB: f64 = 12.0;
pub const GAIN_MAX_DB: f64 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
	Pair,
	L,
	R,
}

/// Moves a pair so its louder side lands on `db` (None = silence): the difference between L and R stays, and a silent side stays silent.
pub fn move_pair(vol_l: &mut f64, vol_r: &mut f64, db: Option<f64>) {
	let top = vol_l.max(*vol_r);
	let to = |raw: f64| match db {
		None => 0.0,
		Some(db) if raw == top => {
			if db < FLOOR_DB {
				0.0
			} else {
				db_to_raw(db.min(MAX_DB))
			}
		}
		Some(_) if raw <= 0.0 => 0.0,
		Some(db) => db_to_raw((raw_to_db(raw) + db - raw_to_db(top)).max(FLOOR_DB)),
	};
	(*vol_l, *vol_r) = (to(*vol_l), to(*vol_r));
}

pub fn gain_raw(db: f64) -> f64 {
	db_to_raw(db.clamp(0.0, GAIN_MAX_DB))
}

/// A single side of a LINKed channel acts on the pair.
pub fn effective_side(link: bool, side: Side) -> Side {
	if link { Side::Pair } else { side }
}

/// -100 (hard L) .. 100 (hard R).
pub fn set_pan(c: &mut MixChannel, side: Side, percent: f64) {
	let side = effective_side(c.link, side);
	let read = match side {
		Side::Pair => (c.pan_l + c.pan_r) / 2.0,
		Side::L => c.pan_l,
		Side::R => c.pan_r,
	};
	let d = (percent + 100.0) / 200.0 - read;
	if c.link {
		// like the app: right moves only the L channel toward the right, left moves only the R channel
		let b = (c.pan_l + c.pan_r - 1.0 + 2.0 * d).clamp(-1.0, 1.0);
		(c.pan_l, c.pan_r) = (b.max(0.0), (1.0 + b).min(1.0));
		return;
	}
	// two monos as a pair move together and stop at an end, so their width is kept
	let (low, high) = if side == Side::Pair { (c.pan_l.min(c.pan_r), c.pan_l.max(c.pan_r)) } else { (read, read) };
	let moved = (-low).max((1.0 - high).min(d));
	if side != Side::R {
		c.pan_l = (c.pan_l + moved).clamp(0.0, 1.0);
	}
	if side != Side::L {
		c.pan_r = (c.pan_r + moved).clamp(0.0, 1.0);
	}
}

/// Like the app: LINK off centres both channels, LINK on pans them hard L and R again.
pub fn set_link(c: &mut MixChannel, on: bool) {
	c.link = on;
	(c.pan_l, c.pan_r) = if on { (0.0, 1.0) } else { (0.5, 0.5) };
}

pub fn pan_percent(v: f64) -> f64 {
	js_round((v - 0.5) * 200.0)
}

const fn pair(l: u8, r: u8, b: bool) -> [MeterChannel; 2] {
	[meter_channel(l, b), meter_channel(r, b)]
}
/// The meters the page shows, as L, R pairs: the six sounds, then Out 1/2, Mobile Out, S/PDIF, then the loopbacks.
pub const METERS: [MeterChannel; 24] = {
	let pairs = [
		pair(0x21, 0x23, false),
		pair(0x22, 0x24, false),
		pair(0x41, 0x42, false),
		pair(0x43, 0x44, false),
		pair(0x45, 0x46, false),
		pair(0x47, 0x48, false),
		pair(0x31, 0x32, false),
		pair(0x33, 0x34, false),
		pair(0x5a, 0x5b, true),
		pair(0x51, 0x52, false),
		pair(0x53, 0x54, false),
		pair(0x55, 0x56, false),
	];
	let mut out = [meter_channel(0, false); 24];
	let mut i = 0;
	while i < 24 {
		out[i] = pairs[i / 2][i % 2];
		i += 1;
	}
	out
};
