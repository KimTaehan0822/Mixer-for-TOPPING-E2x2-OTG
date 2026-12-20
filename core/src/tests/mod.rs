//! Tests never touch the real device, registry, processes or the TOPPING folder.
mod actions;
mod protocol;
mod state;

use crate::protocol::{Report, encode};
use serde_json::Value;

pub fn fixture(name: &str) -> String {
	std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
/// Answers made by tools/golden.mjs with the plugin's own code.
pub fn golden(name: &str) -> Value {
	serde_json::from_str(&fixture(&format!("golden/{name}"))).unwrap()
}
pub fn hex(bytes: &[u8]) -> String {
	bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn unhex(text: &str) -> Vec<u8> {
	(0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}
pub fn hexes(reports: &[Report]) -> Vec<String> {
	reports.iter().map(|r| hex(&encode(*r))).collect()
}
/// What the TOPPING app sent at its start, without the 11 01 start command.
pub fn startup_reports() -> Vec<String> {
	fixture("app-startup-reports.tsv").lines().skip(1).map(|l| format!("00{}", l.split('\t').nth(1).unwrap().to_lowercase())).collect()
}
