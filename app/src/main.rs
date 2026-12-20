//! The window and the tray icon. Everything else is in e2x2-core.
#![windows_subsystem = "windows"]
mod window;

use e2x2_core::engine::{Engine, Msg, Shared, spawn};
use e2x2_core::files::Folders;
use e2x2_core::log::{log, log_to};
use e2x2_core::settings::WindowPlace;
use e2x2_core::web::{open_window_port, run_dock, run_relay, serve};
use e2x2_core::win::RealWorld;
use std::error::Error;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::utils::config::Color;
use tauri::webview::NewWindowResponse;
use tauri::{App, AppHandle, Manager, PhysicalPosition, PhysicalSize, RunEvent, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent};
use tokio::sync::watch;
use window::{MIN_HEIGHT, MIN_WIDTH, Rect, place};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW};

const MAIN: &str = "main";
const SIZE: (f64, f64) = (1180.0, 860.0);

/// Korean, English, Japanese.
type Text = [&'static str; 3];
const TITLE: Text = ["E2x2 OTG 믹서", "E2x2 OTG Mixer", "E2x2 OTG ミキサー"];
const OPEN: Text = ["믹서 열기", "Open the mixer", "ミキサーを開く"];
const QUIT: Text = ["끝내기", "Quit", "終了"];
const STAYS: Text = [
	"창을 닫아도 트레이에서 계속 켜져 있습니다. 끝내려면 트레이 아이콘을 오른쪽 클릭하세요.",
	"The mixer keeps running in the tray after its window closes. To quit, right-click the tray icon.",
	"ウィンドウを閉じても、トレイで動作し続けます。終了するには、トレイアイコンを右クリックしてください。",
];
const CANNOT_START: Text = ["믹서를 시작하지 못했습니다.", "The mixer could not start.", "ミキサーを起動できませんでした。"];

fn in_language(text: Text, language: &str) -> &'static str {
	match language {
		"ko" => text[0],
		"ja" => text[2],
		_ => text[1],
	}
}

/// The language Windows itself is shown in.
fn windows_locale() -> &'static str {
	match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
		0x12 => "ko",
		0x11 => "ja",
		_ => "en",
	}
}

/// Waits for the user, so never on the main thread while the program runs.
fn message_box(text: &str, title: &str, icon: u32) {
	let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
	unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), MB_OK | MB_SETFOREGROUND | icon) };
}

fn cannot_start(why: &str) {
	log(&format!("not started: {why}"));
	let language = windows_locale();
	message_box(&format!("{}\n\n{why}", in_language(CANNOT_START, language)), in_language(TITLE, language), MB_ICONERROR);
}

struct Running {
	engine: Sender<Msg>,
	shared: watch::Receiver<Shared>,
	/// Of the page that the window shows.
	port: u16,
	/// One window at a time: two quick clicks on the tray icon must not make two.
	opening: Mutex<()>,
}

impl Running {
	fn text(&self, text: Text) -> &'static str {
		in_language(text, self.shared.borrow().language)
	}
}

/// Brings the window to the front, or makes it. On a thread of its own: making a window inside an event handler hangs on Windows.
fn show_window(app: &AppHandle) {
	let app = app.clone();
	std::thread::spawn(move || {
		let running = app.state::<Running>();
		let _one = running.opening.lock();
		let shown = match app.get_webview_window(MAIN) {
			Some(w) => w.unminimize().and_then(|()| w.show()).and_then(|()| w.set_focus()),
			None => make_window(&app, &running).and_then(|w| w.show()).and_then(|()| app.get_webview_window(MAIN).map_or(Ok(()), |w| w.set_focus())),
		};
		if let Err(e) = shown {
			log(&format!("window: {e}"));
		}
	});
}

fn make_window(app: &AppHandle, running: &Running) -> tauri::Result<WebviewWindow> {
	let port = running.port;
	let url = format!("http://127.0.0.1:{port}/").parse().expect("a valid address");
	let w = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::External(url))
		.title(running.text(TITLE))
		.inner_size(SIZE.0, SIZE.1)
		.min_inner_size(f64::from(MIN_WIDTH), f64::from(MIN_HEIGHT))
		.center()
		.visible(false)
		.theme(Some(Theme::Dark))
		.background_color(Color(0x2b, 0x30, 0x38, 0xff))
		.on_navigation(move |url| url.scheme() == "http" && url.host_str() == Some("127.0.0.1") && url.port() == Some(port))
		.on_new_window(|_, _| NewWindowResponse::Deny)
		.build()?;
	let saved = running.shared.borrow().window;
	let screens: Vec<Rect> = w.available_monitors()?.iter().map(|m| Rect { x: m.position().x, y: m.position().y, width: m.size().width, height: m.size().height }).collect();
	if let Some(p) = place(saved, &screens) {
		// first the place: a screen with another scale changes the size
		w.set_position(PhysicalPosition::new(p.x, p.y))?;
		w.set_size(PhysicalSize::new(p.width, p.height))?;
	}
	if saved.is_some_and(|p| p.maximized) {
		w.maximize()?;
	}
	Ok(w)
}

fn place_of(w: &Window, before: Option<WindowPlace>) -> tauri::Result<Option<WindowPlace>> {
	if w.is_minimized()? {
		return Ok(before);
	}
	let (at, size, maximized) = (w.outer_position()?, w.inner_size()?, w.is_maximized()?);
	let now = WindowPlace { x: at.x, y: at.y, width: size.width, height: size.height, maximized };
	// the size to go back to is the one before it was maximized
	Ok(Some(match before {
		Some(before) if maximized => WindowPlace { maximized, ..before },
		_ => now,
	}))
}

fn save_place(w: &Window) {
	let running = w.state::<Running>();
	let before = running.shared.borrow().window;
	if let Ok(Some(place)) = place_of(w, before) {
		let _ = running.engine.send(Msg::Window(place));
	}
}

/// The closed window is gone, not hidden: that gives its memory back. Only the first time the user is told that the program stays.
fn window_event(w: &Window, event: &WindowEvent) {
	if !matches!(event, WindowEvent::CloseRequested { .. }) {
		return;
	}
	save_place(w);
	let running = w.state::<Running>();
	if !running.shared.borrow().tray_told {
		let _ = running.engine.send(Msg::TrayTold);
		let (text, title) = (running.text(STAYS), running.text(TITLE));
		std::thread::spawn(move || message_box(text, title, MB_ICONINFORMATION));
	}
}

/// Saves what still waits and lets go of the device.
fn stop(app: &AppHandle) {
	let (done, rx) = channel();
	if app.state::<Running>().engine.send(Msg::Quit(done)).is_ok() && rx.recv_timeout(Duration::from_secs(3)).is_err() {
		log("stopped without an answer of the engine");
	}
}

fn quit(app: &AppHandle) {
	if let Some(w) = app.get_webview_window(MAIN) {
		save_place(&w.as_ref().window());
	}
	let app = app.clone();
	std::thread::spawn(move || {
		stop(&app);
		app.exit(0);
	});
}

fn setup(app: &mut App) -> Result<(), Box<dyn Error>> {
	let folders = Folders::real();
	log_to(folders.own[1].join("mixer.log"));
	log(&format!("version {} starts", env!("CARGO_PKG_VERSION")));
	std::panic::set_hook(Box::new(|info| log(&format!("panic: {info}"))));

	let (engine, rx) = channel();
	let events = engine.clone();
	let world = RealWorld::new(move |e| {
		let _ = events.send(Msg::Device(e));
	});
	let (core, shared) = Engine::new(folders, Box::new(world), windows_locale().into());
	let listener = tauri::async_runtime::block_on(open_window_port())?;
	let port = listener.local_addr()?.port();
	spawn(core, rx);
	tauri::async_runtime::spawn(serve(listener, engine.clone(), shared.clone()));
	tauri::async_runtime::spawn(run_relay(shared.clone(), engine.clone()));
	tauri::async_runtime::spawn(run_dock(shared.clone(), engine.clone(), Duration::from_secs(3)));

	let language = shared.borrow().language;
	let open = MenuItem::with_id(app, "open", in_language(OPEN, language), true, None::<&str>)?;
	let end = MenuItem::with_id(app, "quit", in_language(QUIT, language), true, None::<&str>)?;
	let tray = TrayIconBuilder::new()
		.icon(app.default_window_icon().ok_or("no icon")?.clone())
		.tooltip(in_language(TITLE, language))
		.menu(&Menu::with_items(app, &[&open, &end])?)
		.show_menu_on_left_click(false)
		.on_menu_event(|app, e| if e.id() == "quit" { quit(app) } else { show_window(app) })
		.on_tray_icon_event(|tray, e| {
			if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
				show_window(tray.app_handle());
			}
		})
		.build(app)?;

	let (handle, mut changes) = (app.handle().clone(), shared.clone());
	tauri::async_runtime::spawn(async move {
		let mut shown = language;
		while changes.changed().await.is_ok() {
			let now = changes.borrow_and_update().language;
			if now == shown {
				continue;
			}
			shown = now;
			let _ = open.set_text(in_language(OPEN, now));
			let _ = end.set_text(in_language(QUIT, now));
			let _ = tray.set_tooltip(Some(in_language(TITLE, now)));
			if let Some(w) = handle.get_webview_window(MAIN) {
				let _ = w.set_title(in_language(TITLE, now));
			}
		}
	});

	app.manage(Running { engine, shared, port, opening: Mutex::new(()) });
	if !std::env::args().any(|a| a == "--tray") {
		show_window(app.handle());
	}
	Ok(())
}

fn main() {
	let app = tauri::Builder::default()
		// first, so that a second start ends before it touches anything
		.plugin(tauri_plugin_single_instance::init(|app, args, _| {
			if !args.iter().any(|a| a == "--tray") {
				show_window(app);
			}
		}))
		.setup(|app| {
			if let Err(e) = setup(app) {
				cannot_start(&e.to_string());
				std::process::exit(1);
			}
			Ok(())
		})
		.on_window_event(window_event)
		.build(tauri::generate_context!());
	match app {
		// without a code it is only the last window that closed
		Ok(app) => app.run(|app, e| {
			match e {
				RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
				// also when Windows shuts down, where nobody pressed Quit; after Quit the engine is gone and this does nothing
				RunEvent::Exit => stop(app),
				_ => {}
			}
		}),
		Err(e) => cannot_start(&e.to_string()),
	}
}
