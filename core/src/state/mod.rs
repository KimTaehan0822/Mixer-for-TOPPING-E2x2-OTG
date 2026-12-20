//! The mixer values and the reports they mean.
mod crosspoints;
mod labels;
mod mixer;
pub use crosspoints::*;
pub use labels::*;
pub use mixer::*;

/// An enum whose values have the names the plugin and the page use.
macro_rules! named {
	($(#[$doc:meta])* $T:ident { $($V:ident = $name:literal),* $(,)? }) => {
		$(#[$doc])*
		#[derive(Clone, Copy, PartialEq, Eq, Debug)]
		pub enum $T { $($V),* }
		impl $T {
			pub const ALL: [$T; [$($name),*].len()] = [$($T::$V),*];
			pub fn name(self) -> &'static str {
				match self { $($T::$V => $name),* }
			}
			pub fn from_name(name: &str) -> Option<Self> {
				Self::ALL.into_iter().find(|x| x.name() == name)
			}
		}
	};
}
pub(crate) use named;
