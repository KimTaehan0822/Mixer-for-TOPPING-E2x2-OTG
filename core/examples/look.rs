//! Read only: prints whether the plugin and the TOPPING app run.
use e2x2_core::world::World;

fn main() {
	let start = std::time::Instant::now();
	println!("{:?} in {:?}", e2x2_core::win::RealWorld::new(|_| {}).look(), start.elapsed());
}
