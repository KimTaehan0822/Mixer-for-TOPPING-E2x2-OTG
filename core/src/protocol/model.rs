//! The numbers of the E2x2 OTG (docs/usb-protocol.md of the Stream Deck plugin).
use super::Report;

pub const MIX_GROUPS: [[u8; 2]; 4] = [[0x61, 0x62], [0x63, 0x64], [0x65, 0x66], [0x67, 0x68]];

pub const IN1: u8 = 0x21;
pub const MOBILE_IN: u8 = 0x22;
pub const IN2: u8 = 0x23;
pub const IN4: u8 = 0x24;
pub const ITEM_MON: u8 = 1;
pub const ITEM_48V: u8 = 2;
pub const ITEM_INST: u8 = 3;
pub const ITEM_GAIN: u8 = 5;

/// (group, item) of the headphone gain, and of the same button of Mobile Out.
pub const GAIN_OUT12: (u8, u8) = (0x35, 2);
pub const GAIN_MOBILE: (u8, u8) = (0x36, 2);
pub const PHONES: u8 = 0x37;

/// Stores the device's current values in its memory, so they stay after power off.
pub const STORE: Report = Report { group: 0x11, item: 5, value: 1 };
