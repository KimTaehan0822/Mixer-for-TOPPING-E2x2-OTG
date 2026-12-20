use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;

/// A screen this many messages behind gets no meters; one that is QUEUE behind is dropped, and the page connects again by itself.
const SLOW: usize = 32;
pub const QUEUE: usize = 64;

/// The open screens, and the last message of each kind.
#[derive(Default)]
pub struct Hub {
	screens: Vec<mpsc::Sender<Arc<str>>>,
	last: Vec<(&'static str, Arc<str>)>,
}

impl Hub {
	pub fn screens(&self) -> usize {
		self.screens.iter().filter(|s| !s.is_closed()).count()
	}

	/// Sends a value to every screen, unless it is the one sent last.
	pub fn push(&mut self, event: &'static str, v: &Value) {
		let message: Arc<str> = format!("event: {event}\ndata: {v}\n\n").into();
		match self.last.iter_mut().find(|l| l.0 == event) {
			Some(last) if last.1 == message => return,
			Some(last) => last.1 = message.clone(),
			None => self.last.push((event, message.clone())),
		}
		self.screens.retain(|s| {
			let behind = s.max_capacity() - s.capacity();
			if event == "meters" && behind >= SLOW {
				return !s.is_closed();
			}
			!matches!(s.try_send(message.clone()), Err(TrySendError::Full(_) | TrySendError::Closed(_)))
		});
	}

	/// A screen opened: it gets the last of everything.
	pub fn join(&mut self, s: mpsc::Sender<Arc<str>>) {
		if self.last.iter().all(|(_, message)| s.try_send(message.clone()).is_ok()) {
			self.screens.push(s);
		}
	}
}
