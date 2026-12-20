#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Report {
	pub group: u8,
	pub item: u8,
	pub value: i32,
}

pub const UNITY: f64 = 0x02000000 as f64;
/// Every report starts with these bytes, after the report ID.
pub const HEAD: [u8; 5] = [0x22, 0x33, 0x20, 0x01, 0x01];

pub fn encode(r: Report) -> [u8; 17] {
	let mut b = [0; 17];
	b[1..6].copy_from_slice(&HEAD);
	b[6] = r.group;
	b[7] = r.item;
	b[8..12].copy_from_slice(&r.value.to_be_bytes());
	b[14] = 0x66;
	b[15] = 0x77;
	b
}

pub fn decode(b: &[u8]) -> Option<Report> {
	if b.len() < 16 || b[1..6] != HEAD || b[14] != 0x66 || b[15] != 0x77 {
		return None;
	}
	Some(Report { group: b[6], item: b[7], value: i32::from_be_bytes([b[8], b[9], b[10], b[11]]) })
}

/// JavaScript's Math.round (halves go up, also below zero): the plugin rounds with it, and the bytes must be the same.
pub fn js_round(x: f64) -> f64 {
	let floor = x.floor();
	if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

pub fn db_to_raw(db: f64) -> f64 {
	js_round(10f64.powf(db / 20.0) * UNITY)
}

pub fn raw_to_db(raw: f64) -> f64 {
	if raw == 0.0 { f64::NEG_INFINITY } else { 20.0 * (raw / UNITY).log10() }
}
