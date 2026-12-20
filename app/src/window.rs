use e2x2_core::settings::WindowPlace;

/// A screen in physical pixels.
#[derive(Clone, Copy)]
pub struct Rect {
	pub x: i32,
	pub y: i32,
	pub width: u32,
	pub height: u32,
}

pub const MIN_WIDTH: u32 = 360;
pub const MIN_HEIGHT: u32 = 480;
/// Roughly a title bar, and how much of it must be on a screen to drag the window by.
const TITLE: i64 = 40;
const GRIP: (i64, i64) = (100, 30);

/// Where the window opens. None: in the centre with its normal size, because nothing is saved or the screen it was on is gone.
pub fn place(saved: Option<WindowPlace>, screens: &[Rect]) -> Option<WindowPlace> {
	let p = saved?;
	let p = WindowPlace { width: p.width.max(MIN_WIDTH), height: p.height.max(MIN_HEIGHT), ..p };
	let shared = |a: i32, a_len: i64, b: i32, b_len: u32| (i64::from(a) + a_len).min(i64::from(b) + i64::from(b_len)) - i64::from(a.max(b));
	let reachable = screens.iter().any(|s| shared(p.x, p.width.into(), s.x, s.width) >= GRIP.0 && shared(p.y, TITLE, s.y, s.height) >= GRIP.1);
	reachable.then_some(p)
}

#[cfg(test)]
mod tests {
	use super::*;

	const ONE: Rect = Rect { x: 0, y: 0, width: 1920, height: 1080 };
	const LEFT: Rect = Rect { x: -2560, y: -200, width: 2560, height: 1440 };
	fn at(x: i32, y: i32, width: u32, height: u32) -> WindowPlace {
		WindowPlace { x, y, width, height, maximized: false }
	}

	#[test]
	fn a_window_outside_every_screen_is_centred() {
		for (x, y) in [(-1500, 100), (1850, 100), (100, 1060), (100, -600), (-32000, -32000), (i32::MAX, i32::MAX), (i32::MIN, i32::MIN)] {
			assert_eq!(place(Some(at(x, y, 1180, 860)), &[ONE]), None, "{x} {y}");
		}
		assert_eq!(place(Some(at(0, 0, 1180, 860)), &[]), None);
		assert_eq!(place(None, &[ONE]), None);
	}

	#[test]
	fn a_window_on_the_second_screen_stays() {
		for p in [at(-1500, 100, 1180, 860), at(-2567, -200, 1180, 860), at(1800, 1040, 1180, 860)] {
			assert_eq!(place(Some(p), &[ONE, LEFT]), Some(p));
		}
	}

	#[test]
	fn a_tiny_saved_size_is_raised_to_the_minimum() {
		assert_eq!(place(Some(at(10, 10, 0, 5)), &[ONE]), Some(at(10, 10, 360, 480)));
	}
}
