use super::*;
use crate::device::*;
use crate::protocol::STORE;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
struct FakeHid {
	written: Arc<Mutex<Vec<(Instant, [u8; 17])>>>,
	slow: bool,
	fail_write: Arc<AtomicBool>,
	fail_read: Arc<AtomicBool>,
	input: Arc<Mutex<Option<[u8; 16]>>>,
}
impl Hid for FakeHid {
	fn write(&mut self, b: &[u8; 17]) -> Result<(), String> {
		if self.fail_write.load(Ordering::SeqCst) {
			return Err("boom".into());
		}
		if self.slow {
			std::thread::sleep(Duration::from_millis(2));
		}
		self.written.lock().unwrap().push((Instant::now(), *b));
		Ok(())
	}
	fn read(&mut self, timeout_ms: i32) -> Result<Option<[u8; 16]>, String> {
		if self.fail_read.load(Ordering::SeqCst) {
			return Err("gone".into());
		}
		let input = self.input.lock().unwrap().take();
		if input.is_none() {
			std::thread::sleep(Duration::from_millis(timeout_ms as u64));
		}
		Ok(input)
	}
}
fn open(hid: &FakeHid) -> (Box<dyn crate::connection::Port>, mpsc::Receiver<DeviceEvent>) {
	let (tx, rx) = mpsc::channel();
	(run_port(Box::new(hid.clone()), 7, move |e| drop(tx.send(e))), rx)
}
fn volumes(n: i32) -> Vec<Report> {
	(0..n).map(|value| Report { group: 0x31, item: 1, value }).collect()
}
fn wait(what: &str, done: impl Fn() -> bool) {
	let start = Instant::now();
	while !done() {
		assert!(start.elapsed() < Duration::from_secs(5), "{what}");
		std::thread::sleep(Duration::from_millis(1));
	}
}

#[test]
fn writes_keep_order_and_at_least_2_ms_apart() {
	let hid = FakeHid::default();
	let (mut port, _rx) = open(&hid);
	port.send(&volumes(25));
	port.send(&volumes(50)[25..]);
	wait("50 writes", || hid.written.lock().unwrap().len() == 50);
	let w = hid.written.lock().unwrap();
	assert_eq!(w.iter().map(|x| x.1).collect::<Vec<_>>(), volumes(50).into_iter().map(encode).collect::<Vec<_>>());
	assert!(w.windows(2).all(|p| p[1].0 - p[0].0 >= Duration::from_millis(2)));
}

#[test]
fn dropping_the_port_discards_the_rest() {
	let hid = FakeHid { slow: true, ..FakeHid::default() };
	let (mut port, _rx) = open(&hid);
	port.send(&volumes(138));
	drop(port);
	let n = hid.written.lock().unwrap().len();
	assert!(n < 138);
	std::thread::sleep(Duration::from_millis(30));
	assert_eq!(hid.written.lock().unwrap().len(), n);
	// the device is closed by now: only this test holds the list
	assert_eq!(Arc::strong_count(&hid.written), 1);
}

#[test]
fn finishing_writes_the_rest_first() {
	let hid = FakeHid::default();
	let (mut port, rx) = open(&hid);
	port.send(&volumes(138));
	port.finish();
	assert_eq!(hid.written.lock().unwrap().len(), 138);
	port.send(&volumes(1));
	drop(port);
	assert_eq!(hid.written.lock().unwrap().len(), 138);
	assert!(rx.recv().is_err(), "the device is not gone");
}

#[test]
fn a_write_or_read_error_reports_gone_once() {
	for read in [false, true] {
		let hid = FakeHid::default();
		let (mut port, rx) = open(&hid);
		if read { &hid.fail_read } else { &hid.fail_write }.store(true, Ordering::SeqCst);
		port.send(&volumes(5));
		assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(DeviceEvent::Gone(7))));
		port.send(&volumes(5));
		drop(port);
		assert!(rx.recv().is_err(), "nothing after it");
		assert!(hid.written.lock().unwrap().len() <= 5);
	}
}

#[test]
fn what_the_device_sends_arrives_with_the_port_number() {
	let hid = FakeHid::default();
	let (_port, rx) = open(&hid);
	*hid.input.lock().unwrap() = Some([9; 16]);
	assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(DeviceEvent::Data(7, b)) if b == [9; 16]));
}

#[test]
fn the_48v_filter() {
	for group in [0x21, 0x22, 0x23, 0x24] {
		for value in [0, 1] {
			let r = Report { group, item: 2, value };
			assert!(!sendable(r, true) && sendable(r, false));
		}
	}
	assert!(sendable(Report { group: 0x35, item: 2, value: 1 }, true)); // the headphone gain
	assert!(sendable(STORE, true));
}

#[test]
fn a_test_build_never_writes_48v() {
	let hid = FakeHid::default();
	let (mut port, _rx) = open(&hid);
	port.send(&[Report { group: 0x21, item: 2, value: 1 }, STORE]);
	wait("the next report", || !hid.written.lock().unwrap().is_empty());
	assert_eq!(hid.written.lock().unwrap()[0].1, encode(STORE));
}
