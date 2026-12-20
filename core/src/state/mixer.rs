use super::named;
use crate::protocol::UNITY;
use serde::{Deserialize, Serialize};

named!(
	/// The strips of a Mix. IN 1 and IN 2 share one, like in the TOPPING app.
	ChannelId { In12 = "in12", Otg = "otg", Pb12 = "pb12", Pb34 = "pb34", Pb56 = "pb56", Pb78 = "pb78" }
);
named!(InputId { In1 = "in1", In2 = "in2", Mobile = "mobile" });
named!(RouteId { Out12 = "out12", Mobile = "mobile", Spdif = "spdif", Lp12 = "lp12", Lp34 = "lp34", Lp56 = "lp56" });
named!(SourceId {
	MixA = "mixA", MixB = "mixB", MixC = "mixC", MixD = "mixD", In1 = "in1", In2 = "in2", In12 = "in12", Mobile = "mobile",
	Pb12 = "pb12", Pb34 = "pb34", Pb56 = "pb56", Pb78 = "pb78",
});

impl SourceId {
	pub fn code(self) -> u8 {
		match self {
			Self::MixA => 0x0b,
			Self::MixB => 0x0c,
			Self::MixC => 0x0d,
			Self::MixD => 0x0e,
			Self::In1 => 0x01,
			Self::In2 => 0x03,
			Self::In12 => 0x05,
			Self::Mobile => 0x02,
			Self::Pb12 => 0x07,
			Self::Pb34 => 0x08,
			Self::Pb56 => 0x09,
			Self::Pb78 => 0x0a,
		}
	}
	pub fn from_code(code: u8) -> Option<Self> {
		Self::ALL.into_iter().find(|s| s.code() == code)
	}
}

/// One mix strip: an L and an R channel, each a mono with its own pan. vol = raw linear gain, pan 0..1.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixChannel {
	pub vol_l: f64,
	pub vol_r: f64,
	pub pan_l: f64,
	pub pan_r: f64,
	pub mute_l: bool,
	pub mute_r: bool,
	pub solo_l: bool,
	pub solo_r: bool,
	pub phase_l: bool,
	pub phase_r: bool,
	pub link: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Channels {
	pub in12: MixChannel,
	pub otg: MixChannel,
	pub pb12: MixChannel,
	pub pb34: MixChannel,
	pub pb56: MixChannel,
	pub pb78: MixChannel,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Mix {
	pub channels: Channels,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Input {
	pub gain: f64,
	pub mute: bool,
	pub solo: bool,
	pub phase: bool,
	pub p48v: bool,
	pub inst: bool,
	pub mon: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Inputs {
	pub in1: Input,
	pub mobile: Input,
	pub in2: Input,
	pub in4: Input,
}

/// An output or a loopback. Only Out 1/2 and Mobile Out have a gain button.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
	pub vol_l: f64,
	pub vol_r: f64,
	pub mute_l: bool,
	pub mute_r: bool,
	pub link: bool,
	pub source: u8,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub gain_btn: Option<bool>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Outputs {
	pub out12: Route,
	pub mobile: Route,
	pub spdif: Route,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Phones {
	pub hp: bool,
	pub trs: bool,
	pub aux: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Loopbacks {
	pub lp12: Route,
	pub lp34: Route,
	pub lp56: Route,
}

/// The field names are those of the plugin's mixer-state.json, which is read too.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MixerState {
	pub mixes: [Mix; 4],
	pub inputs: Inputs,
	pub outputs: Outputs,
	pub phones: Phones,
	pub loopbacks: Loopbacks,
}

impl Default for MixerState {
	/// Mixes silent, everything else at 0 dB with the app's default routing. Never sent: the values are made up.
	fn default() -> Self {
		let strip = |link: bool| MixChannel {
			vol_l: 0.0,
			vol_r: 0.0,
			pan_l: if link { 0.0 } else { 0.5 },
			pan_r: if link { 1.0 } else { 0.5 },
			mute_l: false,
			mute_r: false,
			solo_l: false,
			solo_r: false,
			phase_l: false,
			phase_r: false,
			link,
		};
		let mix = Mix { channels: Channels { in12: strip(false), otg: strip(true), pb12: strip(true), pb34: strip(true), pb56: strip(true), pb78: strip(true) } };
		let input = Input { gain: UNITY, mute: false, solo: false, phase: false, p48v: false, inst: false, mon: false };
		let route = |source: SourceId, gain_btn| Route { vol_l: UNITY, vol_r: UNITY, mute_l: false, mute_r: false, link: true, source: source.code(), gain_btn };
		Self {
			mixes: [mix.clone(), mix.clone(), mix.clone(), mix],
			inputs: Inputs { in1: input.clone(), mobile: input.clone(), in2: input.clone(), in4: input },
			outputs: Outputs { out12: route(SourceId::MixA, Some(false)), mobile: route(SourceId::Pb12, Some(false)), spdif: route(SourceId::Pb12, None) },
			phones: Phones { hp: true, trs: true, aux: true },
			loopbacks: Loopbacks { lp12: route(SourceId::Pb34, None), lp34: route(SourceId::Pb56, None), lp56: route(SourceId::Pb78, None) },
		}
	}
}

/// `fn name(&self, id)` and `fn name_mut(&mut self, id)` for the same fields.
macro_rules! lookup {
	($get:ident, $get_mut:ident, ($($arg:ident: $A:ty),*), $Id:ident => $Out:ty { $($V:ident => [$($path:tt)+]),* $(,)? }) => {
		pub fn $get(&self, $($arg: $A,)* id: $Id) -> &$Out {
			match id { $($Id::$V => &self.$($path)+),* }
		}
		pub fn $get_mut(&mut self, $($arg: $A,)* id: $Id) -> &mut $Out {
			match id { $($Id::$V => &mut self.$($path)+),* }
		}
	};
}

impl MixerState {
	lookup!(channel, channel_mut, (mix: usize), ChannelId => MixChannel {
		In12 => [mixes[mix].channels.in12], Otg => [mixes[mix].channels.otg], Pb12 => [mixes[mix].channels.pb12],
		Pb34 => [mixes[mix].channels.pb34], Pb56 => [mixes[mix].channels.pb56], Pb78 => [mixes[mix].channels.pb78],
	});
	lookup!(input, input_mut, (), InputId => Input { In1 => [inputs.in1], In2 => [inputs.in2], Mobile => [inputs.mobile] });
	lookup!(route, route_mut, (), RouteId => Route {
		Out12 => [outputs.out12], Mobile => [outputs.mobile], Spdif => [outputs.spdif],
		Lp12 => [loopbacks.lp12], Lp34 => [loopbacks.lp34], Lp56 => [loopbacks.lp56],
	});
}
