//! The log file. Without `log_to` (tests) nothing is written.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const MAX: u64 = 512 * 1024;
static FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn log_to(path: PathBuf) {
	let _ = FILE.set(path);
}

pub fn log(message: &str) {
	if let Some(path) = FILE.get() {
		append(path, message);
	}
}

/// A full file becomes `<name>.old` and a new one starts. A log that cannot be written is no reason to stop.
pub fn append(path: &Path, message: &str) {
	if std::fs::metadata(path).is_ok_and(|m| m.len() >= MAX) {
		let _ = std::fs::rename(path, path.with_extension("old"));
	}
	if let Some(folder) = path.parent() {
		let _ = std::fs::create_dir_all(folder);
	}
	let t = unsafe {
		let mut t = std::mem::zeroed();
		GetLocalTime(&mut t);
		t
	};
	if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
		let _ = writeln!(f, "{}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {message}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
	}
}
