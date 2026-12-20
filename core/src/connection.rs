//! The mixer values and what to send to the device when they change.
use crate::actions::METERS;
use crate::protocol::{self as p, HEAD, Meter, MeterChannel, MeterParser, Report, STORE, js_round};
use crate::state::{MixerState, diff_reports, state_reports};
use std::collections::HashMap;

/// An open device. Dropping it throws away what was not written yet and closes it.
pub trait Port: Send {
	fn send(&mut self, reports: &[Report]);
	/// Waits, not for long, until everything sent is written; nothing can be sent after it.
	fn finish(&mut self);
	/// Which opening this is, to tell late events of an earlier one.
	fn id(&self) -> u32;
}

const METER_TIMEOUT_MS: u64 = 500;

#[derive(Default)]
pub struct Connection {
	pub state: MixerState,
	/// False until real values are known: sending defaults would overwrite the device's mix.
	pub loaded: bool,
	/// Moves with every change of the values, not with meters.
	pub rev: u64,
	/// The workspace the values came from, or were saved as last.
	pub space: Option<String>,
	/// Moves each time a workspace was read or saved.
	pub space_rev: u64,
	/// The last move was a save: that workspace now holds what was here already.
	pub space_saved: bool,
	port: Option<Box<dyn Port>>,
	meters: HashMap<MeterChannel, f64>,
	last_meter: u64,
	parser: MeterParser,
}

impl Connection {
	pub fn new() -> Self {
		Self::default()
	}
	pub fn online(&self) -> bool {
		self.port.is_some()
	}
	pub fn port_id(&self) -> Option<u32> {
		self.port.as_ref().map(|p| p.id())
	}

	/// `resend`: the device gets all values (it may have lost them).
	pub fn attach(&mut self, port: Box<dyn Port>, resend: bool, now: u64) {
		self.port = Some(port);
		self.last_meter = now;
		if resend {
			self.resend();
		}
	}
	/// Like detach, but what was sent still reaches the device.
	pub fn finish(&mut self) {
		if let Some(port) = &mut self.port {
			port.finish();
		}
		self.detach();
	}
	pub fn detach(&mut self) {
		self.port = None;
	}

	/// New values that the device already has, or that must not be sent.
	pub fn take(&mut self, s: MixerState, space: Option<String>) {
		self.state = s;
		self.loaded = true;
		self.rev += 1;
		self.move_to(space, false);
	}
	/// New values that the device gets in full.
	pub fn load_state(&mut self, s: MixerState, space: Option<String>) {
		self.take(s, space);
		self.resend();
	}
	/// The app wrote its file: the device gets the differences. First values are what the device already holds.
	pub fn follow(&mut self, s: MixerState, space: Option<String>) {
		if self.loaded {
			self.send(&diff_reports(&self.state, &s));
		}
		self.take(s, space);
	}
	/// Does nothing until values are loaded (a step from made-up defaults could jump the device) or while the device is away
	/// (repeated steps would add up to one jump when it is back).
	pub fn update(&mut self, f: impl FnOnce(&mut MixerState)) {
		if !self.loaded || !self.online() {
			return;
		}
		let mut next = self.state.clone();
		f(&mut next);
		self.send(&diff_reports(&self.state, &next));
		self.state = next;
		self.rev += 1;
	}
	/// Sends every value again.
	pub fn resend(&mut self) {
		if self.loaded {
			self.send(&state_reports(&self.state));
		}
	}
	/// Asks the device to keep its values after power off, after everything sent so far; false when it is not connected.
	pub fn store_on_device(&mut self) -> bool {
		self.send(&[STORE]);
		self.online()
	}
	/// The current values were saved as this workspace.
	pub fn saved_as(&mut self, space: &str) {
		self.move_to(Some(space.to_owned()), true);
	}

	fn move_to(&mut self, space: Option<String>, saved: bool) {
		self.space = space;
		self.space_saved = saved;
		self.space_rev += 1;
	}
	fn send(&mut self, reports: &[Report]) {
		if let Some(port) = &mut self.port {
			port.send(reports);
		}
	}

	pub fn on_data(&mut self, bytes: &[u8], now: u64) {
		if self.device_button(bytes) {
			return;
		}
		if let Some(Meter { channel, db }) = self.parser.parse(bytes) {
			self.last_meter = now;
			self.meters.insert(channel, db);
		}
	}

	/// A button pressed on the device: value in bytes 7..10, where meters have FF. The device has the value already.
	fn device_button(&mut self, b: &[u8]) -> bool {
		if b.len() < 16 || b[..5] != HEAD || b[7] == 0xff || b[13] != 0x66 || b[14] != 0x77 {
			return false;
		}
		let on = i32::from_be_bytes([b[7], b[8], b[9], b[10]]) == 1;
		let at = (b[5], b[6]);
		if at == p::GAIN_OUT12 {
			self.state.outputs.out12.gain_btn = Some(on);
		} else {
			let input = match at.0 {
				p::IN1 => &mut self.state.inputs.in1,
				p::IN2 => &mut self.state.inputs.in2,
				_ => return false,
			};
			match at.1 {
				p::ITEM_MON => input.mon = on,
				p::ITEM_48V => input.p48v = on,
				p::ITEM_INST => input.inst = on,
				_ => return false,
			}
		}
		self.rev += 1;
		true
	}

	/// Meters only flow while the audio stream runs: they go quiet when it stops.
	pub fn check_meters(&mut self, now: u64) {
		if now.saturating_sub(self.last_meter) > METER_TIMEOUT_MS {
			self.meters.clear();
		}
	}
	/// dBFS in the order of METERS; None = silence.
	pub fn levels(&self) -> Vec<Option<f64>> {
		// + 0.0: no -0
		METERS.iter().map(|m| self.meters.get(m).filter(|db| **db > -60.0).map(|db| js_round(db * 10.0) / 10.0 + 0.0)).collect()
	}
}
