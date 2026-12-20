use super::HEAD;

/// The group byte of a meter, and whether it is the item 02 one ("B"). Outputs show A, except S/PDIF, which sends only B.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MeterChannel {
	pub group: u8,
	pub b: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Meter {
	pub channel: MeterChannel,
	pub db: f64,
}

pub const fn meter_channel(group: u8, b: bool) -> MeterChannel {
	MeterChannel { group, b }
}

/// Sound seen on each channel in USB captures. Inputs and OTG (21-24) send item 04, the others 01 and 02.
const GROUPS: [(u8, &str); 24] = [
	(0x31, "out1L"),
	(0x32, "out2R"),
	(0x33, "mobileL"),
	(0x34, "mobileR"),
	(0x5a, "spdifL"),
	(0x5b, "spdifR"),
	(0x41, "pb12L"),
	(0x42, "pb12R"),
	(0x43, "pb34L"),
	(0x44, "pb34R"),
	(0x45, "pb56L"),
	(0x46, "pb56R"),
	(0x47, "pb78L"),
	(0x48, "pb78R"),
	(0x21, "in1L"),
	(0x23, "in2R"),
	(0x22, "otgL"),
	(0x24, "otgR"),
	(0x51, "lp12L"),
	(0x52, "lp12R"),
	(0x53, "lp34L"),
	(0x54, "lp34R"),
	(0x55, "lp56L"),
	(0x56, "lp56R"),
];

impl MeterChannel {
	/// "out1L_A", as the plugin calls them.
	pub fn from_name(name: &str) -> Option<Self> {
		let (base, side) = name.split_once('_')?;
		GROUPS.iter().find(|g| g.1 == base).map(|g| meter_channel(g.0, side == "B"))
	}
}

/// The firmware sends Mobile R (34 01) mislabelled as a second 33 01 in a row; the parser remembers the first.
#[derive(Default)]
pub struct MeterParser {
	seen_33: bool,
}

impl MeterParser {
	/// `b` = the 16-byte input report without the report ID.
	pub fn parse(&mut self, b: &[u8]) -> Option<Meter> {
		if b.len() < 16 {
			return None;
		}
		let is_33 = b[5] == 0x33 && b[6] == 1;
		let second = is_33 && self.seen_33;
		self.seen_33 = is_33 && !self.seen_33;
		if b[..5] != HEAD || b[7] != 0xff || b[13] != 0x66 || b[14] != 0x77 {
			return None;
		}
		let group = if second { 0x34 } else { b[5] };
		let item_fits = if b[6] == 4 { (0x21..=0x24).contains(&group) } else { b[6] == 1 || b[6] == 2 };
		if !item_fits || !GROUPS.iter().any(|g| g.0 == group) {
			return None;
		}
		let db = i32::from_be_bytes([b[8], b[9], b[10], b[11]]) as f64 / 2560.0;
		Some(Meter { channel: meter_channel(group, b[6] == 2), db })
	}
}
