//! USB: one thread per open device writes the reports and reads what the device sends.
use crate::connection::Port;
use crate::log::log;
use crate::protocol::{IN1, IN2, IN4, ITEM_48V, MOBILE_IN, Report, encode};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const VID: u16 = 0x152a;
const PID: u16 = 0x8756;
const INTERFACE: i32 = 4;
const WRITE_GAP: Duration = Duration::from_millis(2);
/// All values take about 0.3 s.
const FINISH: Duration = Duration::from_secs(1);
const IDLE_READ_MS: i32 = 10;
/// Development builds cannot switch phantom power at all.
const NO_48V: bool = cfg!(any(debug_assertions, feature = "no-48v"));

pub enum DeviceEvent {
	/// The number is the one of the port.
	Data(u32, [u8; 16]),
	Gone(u32),
}

pub trait Hid: Send {
	fn write(&mut self, b: &[u8; 17]) -> Result<(), String>;
	/// None when nothing came in time.
	fn read(&mut self, timeout_ms: i32) -> Result<Option<[u8; 16]>, String>;
}

pub fn sendable(r: Report, no_48v: bool) -> bool {
	!(no_48v && r.item == ITEM_48V && [IN1, MOBILE_IN, IN2, IN4].contains(&r.group))
}

struct UsbPort {
	id: u32,
	/// None once nothing more will come.
	reports: Option<Sender<Vec<Report>>>,
	stop: Arc<AtomicBool>,
	thread: Option<JoinHandle<()>>,
}

impl Port for UsbPort {
	fn send(&mut self, reports: &[Report]) {
		// a thread that ended has told so with Gone
		let _ = self.reports.as_ref().map(|tx| tx.send(reports.to_vec()));
	}
	fn finish(&mut self) {
		self.reports = None;
		let start = Instant::now();
		while self.thread.as_ref().is_some_and(|t| !t.is_finished()) && start.elapsed() < FINISH {
			std::thread::sleep(Duration::from_millis(2));
		}
	}
	fn id(&self) -> u32 {
		self.id
	}
}

impl Drop for UsbPort {
	/// Waits for the thread: once this returns, not one more byte goes to the device.
	fn drop(&mut self) {
		self.stop.store(true, Ordering::SeqCst);
		if let Some(thread) = self.thread.take() {
			let _ = thread.join();
		}
	}
}

pub fn run_port(hid: Box<dyn Hid>, id: u32, events: impl Fn(DeviceEvent) + Send + 'static) -> Box<dyn Port> {
	let (reports, rx) = channel();
	let stop = Arc::new(AtomicBool::new(false));
	let stopped = stop.clone();
	let thread = std::thread::spawn(move || {
		if let Err(e) = pump(hid, &rx, &stopped, |data| events(DeviceEvent::Data(id, data))) {
			log(&format!("device gone: {e}"));
			events(DeviceEvent::Gone(id));
		}
	});
	Box::new(UsbPort { id, reports: Some(reports), stop, thread: Some(thread) })
}

fn pump(mut hid: Box<dyn Hid>, rx: &Receiver<Vec<Report>>, stop: &AtomicBool, data: impl Fn([u8; 16])) -> Result<(), String> {
	let mut queue = VecDeque::new();
	let mut last: Option<Instant> = None;
	while !stop.load(Ordering::SeqCst) {
		let more = loop {
			match rx.try_recv() {
				Ok(reports) => queue.extend(reports.into_iter().filter(|r| sendable(*r, NO_48V))),
				Err(e) => break e == TryRecvError::Empty,
			}
		};
		if !more && queue.is_empty() {
			return Ok(());
		}
		let Some(&next) = queue.front() else {
			if let Some(b) = hid.read(IDLE_READ_MS)? {
				data(b);
			}
			continue;
		};
		match last.and_then(|at| WRITE_GAP.checked_sub(at.elapsed())).filter(|rest| !rest.is_zero()) {
			// sleep, not a read with a timeout: Windows rounds those up to 15 ms
			Some(rest) => {
				if let Some(b) = hid.read(0)? {
					data(b);
				}
				std::thread::sleep(rest);
			}
			None => {
				hid.write(&encode(next))?;
				last = Some(Instant::now());
				queue.pop_front();
			}
		}
	}
	Ok(())
}

struct RealHid(hidapi::HidDevice);

impl Hid for RealHid {
	fn write(&mut self, b: &[u8; 17]) -> Result<(), String> {
		self.0.write(b).map(drop).map_err(|e| e.to_string())
	}
	fn read(&mut self, timeout_ms: i32) -> Result<Option<[u8; 16]>, String> {
		let mut b = [0; 16];
		let n = self.0.read_timeout(&mut b, timeout_ms).map_err(|e| e.to_string())?;
		Ok((n > 0).then_some(b))
	}
}

/// The E2x2's own interface (shared with the TOPPING app), or None when it is not there.
pub fn open_e2x2() -> Option<Box<dyn Hid>> {
	let api = hidapi::HidApi::new().ok()?;
	let device = api.device_list().find(|d| (d.vendor_id(), d.product_id(), d.interface_number()) == (VID, PID, INTERFACE))?.open_device(&api);
	Some(Box::new(RealHid(device.map_err(|e| log(&format!("device not opened: {e}"))).ok()?)))
}
