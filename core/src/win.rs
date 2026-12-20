//! The real Windows: processes, the registry and the device. Not used in tests.
use crate::connection::Port;
use crate::device::{DeviceEvent, open_e2x2, run_port};
use crate::log::log;
use crate::world::{RunEntry, RunKey, RunKind, Seen, World, Plugin, is_plugin, listener_of};
use std::io::ErrorKind;
use std::mem::{size_of, zeroed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER};
use windows_sys::Win32::Networking::WinSock::AF_INET;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, NO_ERROR, ERROR_INVALID_PARAMETER, GetLastError, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE, UNICODE_STRING, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
	GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, RegType};

const TOPPING: &str = "toppingpro.exe";
const NODE: &str = "node.exe";
const KILL_WAIT: Duration = Duration::from_secs(2);

struct Handle(HANDLE);
impl Drop for Handle {
	fn drop(&mut self) {
		unsafe { CloseHandle(self.0) };
	}
}

/// The process IDs with these names (lower case).
fn processes(names: &[&str]) -> Option<Vec<(String, u32)>> {
	unsafe {
		let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
		if snapshot == INVALID_HANDLE_VALUE {
			return None;
		}
		let snapshot = Handle(snapshot);
		let mut e: PROCESSENTRY32W = zeroed();
		e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
		if Process32FirstW(snapshot.0, &mut e) == 0 {
			return None;
		}
		let mut found = Vec::new();
		loop {
			let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
			let name = String::from_utf16_lossy(&e.szExeFile[..end]).to_lowercase();
			if names.contains(&name.as_str()) {
				found.push((name, e.th32ProcessID));
			}
			if Process32NextW(snapshot.0, &mut e) == 0 {
				return Some(found);
			}
		}
	}
}

/// Err(true) = the process has ended since it was listed.
fn open(pid: u32, access: u32) -> Result<Handle, bool> {
	unsafe {
		let h = OpenProcess(access, 0, pid);
		if h.is_null() { Err(GetLastError() == ERROR_INVALID_PARAMETER) } else { Ok(Handle(h)) }
	}
}

fn image_path(h: &Handle) -> Option<String> {
	let mut buf = [0u16; 1024];
	let mut len = buf.len() as u32;
	let ok = unsafe { QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut len) };
	(ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn command_line(h: &Handle) -> Option<String> {
	// u64 for the alignment of UNICODE_STRING; its text follows in the same buffer (at most 64 KB)
	let mut buf = vec![0u64; (64 * 1024 + 64) / 8];
	unsafe {
		let size = (buf.len() * 8) as u32;
		if NtQueryInformationProcess(h.0, ProcessCommandLineInformation, buf.as_mut_ptr().cast(), size, &mut 0) < 0 {
			return None;
		}
		let text = &*buf.as_ptr().cast::<UNICODE_STRING>();
		if text.Buffer.is_null() {
			return None;
		}
		Some(String::from_utf16_lossy(std::slice::from_raw_parts(text.Buffer, text.Length as usize / 2)))
	}
}

fn session(pid: u32) -> Option<u32> {
	let mut id = 0;
	(unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}

fn node_is_plugin(pid: u32) -> Plugin {
	match open(pid, PROCESS_QUERY_LIMITED_INFORMATION) {
		Ok(h) => match is_plugin(image_path(&h).as_deref(), command_line(&h).as_deref()) {
			// a process that is just ending cannot be read either
			Plugin::Unsure if has_ended(&h) => Plugin::No,
			answer => answer,
		},
		Err(false) if session(pid) == session(std::process::id()) => Plugin::Unsure,
		Err(_) => Plugin::No, // it ended, or it is a service
	}
}
/// Every TCP port that is listened on: (process, address, port).
fn listeners() -> Option<Vec<(u32, [u8; 4], u16)>> {
	let mut size = 0u32;
	let mut buf: Vec<u32> = Vec::new();
	// the table can grow between the two calls
	for _ in 0..3 {
		let result = unsafe { GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut size, 0, AF_INET as u32, TCP_TABLE_OWNER_PID_LISTENER, 0) };
		if result == NO_ERROR {
			let table = unsafe { &*buf.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>() };
			let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize) };
			return Some(rows.iter().map(|r| (r.dwOwningPid, r.dwLocalAddr.to_ne_bytes(), u16::from_be(r.dwLocalPort as u16))).collect());
		}
		if result != ERROR_INSUFFICIENT_BUFFER {
			return None;
		}
		buf = vec![0; size as usize / 4 + 1];
	}
	None
}
fn has_ended(h: &Handle) -> bool {
	let mut code = 0;
	(unsafe { GetExitCodeProcess(h.0, &mut code) }) != 0 && code != STILL_ACTIVE as u32
}

/// Registry text as Windows stores it: UTF-16 with a closing zero.
pub(crate) fn to_wide(text: &str) -> Vec<u8> {
	text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
pub(crate) fn from_wide(bytes: &[u8]) -> String {
	let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
	String::from_utf16_lossy(&units).trim_end_matches('\0').to_owned()
}

fn run_name(key: RunKey) -> &'static str {
	match key {
		RunKey::Topping => "ToppingPro",
		RunKey::Own => "Mixer for TOPPING E2x2 OTG",
	}
}
fn run_key(access: u32) -> Result<RegKey, String> {
	RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", access).map_err(|e| e.to_string())
}

pub struct RealWorld {
	events: Arc<dyn Fn(DeviceEvent) + Send + Sync>,
	opened: u32,
}

impl RealWorld {
	pub fn new(device_events: impl Fn(DeviceEvent) + Send + Sync + 'static) -> Self {
		Self { events: Arc::new(device_events), opened: 0 }
	}
}

impl World for RealWorld {
	fn look(&mut self) -> Seen {
		let Some(all) = processes(&[TOPPING, NODE]) else { return Seen { topping: None, plugin: Plugin::Unsure, plugin_port: None } };
		let nodes: Vec<(u32, Plugin)> = all.iter().filter(|p| p.0 == NODE).map(|p| (p.1, node_is_plugin(p.1))).collect();
		let plugin = nodes.iter().map(|n| n.1).max().unwrap_or(Plugin::No);
		let running = nodes.iter().find(|n| n.1 == Plugin::Running).map(|n| n.0);
		let plugin_port = running.and_then(|pid| listener_of(&listeners()?, pid));
		Seen { topping: Some(all.iter().any(|p| p.0 == TOPPING)), plugin, plugin_port }
	}

	fn kill_app(&mut self) -> bool {
		let start = Instant::now();
		let Some(all) = processes(&[TOPPING]) else { return false };
		let mut killed = Vec::new();
		for (_, pid) in all {
			match open(pid, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE) {
				Ok(h) => {
					unsafe { TerminateProcess(h.0, 1) };
					killed.push(h);
				}
				Err(true) => {}
				Err(false) => return false,
			}
		}
		killed.iter().all(|h| {
			let left = KILL_WAIT.saturating_sub(start.elapsed()).as_millis() as u32;
			unsafe { WaitForSingleObject(h.0, left) == WAIT_OBJECT_0 }
		})
	}

	fn read_run(&mut self, key: RunKey) -> Result<Option<RunEntry>, String> {
		let value = match run_key(winreg::enums::KEY_READ)?.get_raw_value(run_name(key)) {
			Ok(v) => v,
			Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
			Err(e) => return Err(e.to_string()),
		};
		let kind = match value.vtype {
			RegType::REG_SZ => RunKind::String,
			RegType::REG_EXPAND_SZ => RunKind::ExpandString,
			other => return Err(format!("the autostart value has an unknown kind: {other:?}")),
		};
		Ok(Some(RunEntry { kind, value: from_wide(&value.bytes) }))
	}

	fn write_run(&mut self, key: RunKey, entry: &RunEntry) -> Result<(), String> {
		let vtype = match entry.kind {
			RunKind::String => RegType::REG_SZ,
			RunKind::ExpandString => RegType::REG_EXPAND_SZ,
		};
		let value = winreg::RegValue { bytes: to_wide(&entry.value).into(), vtype };
		run_key(winreg::enums::KEY_WRITE)?.set_raw_value(run_name(key), &value).map_err(|e| e.to_string())
	}

	fn remove_run(&mut self, key: RunKey) -> Result<(), String> {
		run_key(winreg::enums::KEY_WRITE)?.delete_value(run_name(key)).map_err(|e| e.to_string())
	}

	fn open_device(&mut self) -> Option<Box<dyn Port>> {
		let hid = open_e2x2()?;
		self.opened += 1;
		log("device opened");
		let events = self.events.clone();
		Some(run_port(hid, self.opened, move |e| events(e)))
	}
}
