//! The user's names of Mixes, sounds, inputs and outputs, and the items hidden on the mixer screen.
use super::SourceId;
use serde::{Serialize, Serializer};
use std::collections::BTreeMap;

/// Something that can be named and hidden: "mix.0", "sound.pb12", "input.in1", "route.out12" ...
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ItemId(&'static str);

const fn item(name: &'static str) -> ItemId {
	ItemId(name)
}

impl ItemId {
	pub const ALL: [ItemId; 19] = [
		item("mix.0"),
		item("mix.1"),
		item("mix.2"),
		item("mix.3"),
		item("sound.in12"),
		item("sound.otg"),
		item("sound.pb12"),
		item("sound.pb34"),
		item("sound.pb56"),
		item("sound.pb78"),
		item("input.in1"),
		item("input.in2"),
		item("input.mobile"),
		item("route.out12"),
		item("route.mobile"),
		item("route.spdif"),
		item("route.lp12"),
		item("route.lp34"),
		item("route.lp56"),
	];
	pub fn from_name(name: &str) -> Option<Self> {
		Self::ALL.into_iter().find(|i| i.0 == name)
	}
	pub fn name(self) -> &'static str {
		self.0
	}
}

impl Serialize for ItemId {
	fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
		s.serialize_str(self.0)
	}
}

pub type ItemNames = BTreeMap<ItemId, String>;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Labels {
	pub names: ItemNames,
	pub hidden: Vec<ItemId>,
}

/// A source is the same thing as these items: the first one's name counts, else the next one's.
fn items_of(id: SourceId) -> &'static [ItemId] {
	const fn one<const N: usize>(names: [&'static str; N]) -> [ItemId; N] {
		let mut out = [ItemId(""); N];
		let mut i = 0;
		while i < N {
			out[i] = ItemId(names[i]);
			i += 1;
		}
		out
	}
	match id {
		SourceId::MixA => const { &one(["mix.0"]) },
		SourceId::MixB => const { &one(["mix.1"]) },
		SourceId::MixC => const { &one(["mix.2"]) },
		SourceId::MixD => const { &one(["mix.3"]) },
		SourceId::In1 => const { &one(["input.in1"]) },
		SourceId::In2 => const { &one(["input.in2"]) },
		SourceId::In12 => const { &one(["sound.in12"]) },
		SourceId::Mobile => const { &one(["input.mobile", "sound.otg"]) },
		SourceId::Pb12 => const { &one(["sound.pb12"]) },
		SourceId::Pb34 => const { &one(["sound.pb34"]) },
		SourceId::Pb56 => const { &one(["sound.pb56"]) },
		SourceId::Pb78 => const { &one(["sound.pb78"]) },
	}
}

impl Labels {
	pub fn source_label(&self, id: SourceId) -> Option<&str> {
		items_of(id).iter().find_map(|i| self.names.get(i)).map(String::as_str)
	}
	/// Sources whose every item is hidden.
	pub fn hidden_sources(&self) -> Vec<SourceId> {
		SourceId::ALL.into_iter().filter(|&id| items_of(id).iter().all(|i| self.hidden.contains(i))).collect()
	}
}
