//! The mixer screen with a made-up device, for development: cargo run -p e2x2-core --features fake --example demo
//! --plugin: the Stream Deck plugin runs. --empty: no workspace exists. --busy: the port for OBS docks is taken.
//! --topping: the TOPPING app runs. Nothing here touches the real device, registry, processes or folders.
use e2x2_core::device::DeviceEvent;
use e2x2_core::engine::{Engine, Msg, spawn};
use e2x2_core::files::Folders;
use e2x2_core::web::{Dock, open_window_port, serve};
use e2x2_core::world::{FakeWorld, Plugin};
use std::time::Duration;

const WORKSPACE: &str = include_str!("../tests/fixtures/workspace.TPwork");
/// The groups that send meters, without the mislabelled Mobile Out.
const GROUPS: [u8; 20] = [0x21, 0x23, 0x22, 0x24, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x31, 0x32, 0x5a, 0x5b, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56];

fn meter(group: u8, db: f64) -> [u8; 16] {
	let mut b = [0x22, 0x33, 0x20, 1, 1, group, 1, 0xff, 0, 0, 0, 0, 0, 0x66, 0x77, 0];
	b[6] = match group {
		0x21..=0x24 => 4,
		0x5a | 0x5b => 2,
		_ => 1,
	};
	b[8..12].copy_from_slice(&((db * 2560.0) as i32).to_be_bytes());
	b
}

#[tokio::main]
async fn main() {
	let has = |flag: &str| std::env::args().any(|a| a == flag);
	let temp = tempfile::tempdir().expect("a temp folder");
	let at = |name: &str| temp.path().join(name);
	let folders = Folders { own: [at("a"), at("b")], plugin: [at("c"), at("d")], topping: at("topping") };
	let spaces = folders.topping.join("E2X2_OTG");
	std::fs::create_dir_all(&spaces).expect("a temp folder");
	if !has("--empty") {
		for name in ["Streaming", "Music"] {
			std::fs::write(spaces.join(format!("E2X2_OTG_{name}.TPwork")), WORKSPACE).expect("a temp file");
		}
		std::fs::write(folders.topping.join("sound_card_workspace_file.TPconfig"), r#"{"LastWorkspaceOpened_E2x2_OTG":"Streaming"}"#).expect("a temp file");
	}
	let world = FakeWorld::new();
	if has("--plugin") {
		world.lock().plugin = Plugin::Running;
	}
	world.lock().topping = Some(has("--topping"));
	let (engine, shared) = Engine::new(folders, Box::new(world), "ko-KR".into());
	let (tx, rx) = std::sync::mpsc::channel();
	spawn(engine, rx);
	let _ = tx.send(Msg::Dock(if has("--busy") { Dock::Busy(8757) } else { Dock::On(8757) }));

	let listener = open_window_port().await.expect("a free port");
	println!("http://{}/", listener.local_addr().expect("an address"));
	tokio::spawn(serve(listener, tx.clone(), shared));
	let mut t = 0.0f64;
	loop {
		for (i, group) in GROUPS.into_iter().enumerate() {
			let db = -22.0 + 14.0 * (t * (1.0 + i as f64 * 0.07)).sin() + 6.0 * (t * 3.7 + i as f64).sin();
			let _ = tx.send(Msg::Device(DeviceEvent::Data(1, meter(group, db))));
		}
		t += 0.05;
		tokio::time::sleep(Duration::from_millis(50)).await;
	}
}
