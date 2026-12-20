use super::*;
use crate::engine::*;
use crate::web::*;
use crate::world::FakeWorld;
use serde_json::json;
use std::sync::mpsc::Sender;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

const PAGE: &[u8] = include_bytes!("../../../ui/index.html");

/// The server on a free port with a real engine and a made-up world.
struct T {
	port: u16,
	engine: Sender<Msg>,
	shared: tokio::sync::watch::Receiver<Shared>,
	_p: Place,
}
impl T {
	async fn new() -> Self {
		Self::with(FakeWorld::new()).await
	}
	async fn with(w: FakeWorld) -> Self {
		let mut t = Self::engine_with(w);
		let listener = open_window_port().await.unwrap();
		assert!(listener.local_addr().unwrap().ip().to_string() == "127.0.0.1");
		t.port = listener.local_addr().unwrap().port();
		tokio::spawn(serve(listener, t.engine.clone(), t.shared.clone()));
		tokio::spawn(run_relay(t.shared.clone(), t.engine.clone()));
		t
	}
	fn engine_with(w: FakeWorld) -> Self {
		let p = Place::new();
		let (engine, shared) = Engine::new(p.folders.clone(), Box::new(w), "ko-KR".into());
		let (tx, rx) = std::sync::mpsc::channel();
		spawn(engine, rx);
		Self { port: 0, engine: tx, shared, _p: p }
	}
	fn own(&self) -> String {
		format!("127.0.0.1:{}", self.port)
	}
	async fn ask(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
		let own = self.own();
		let mut all: Vec<(&str, &str)> = headers.to_vec();
		if !headers.iter().any(|h| h.0 == "host") {
			all.push(("host", &own));
		}
		ask(self.port, method, path, &all, body).await
	}
	async fn get(&self, path: &str, headers: &[(&str, &str)]) -> Answer {
		self.ask("GET", path, headers, "").await
	}
	/// A command as the page sends it; `headers` replace its own.
	async fn post(&self, body: &str, headers: &[(&str, &str)]) -> Answer {
		let origin = format!("http://{}", self.own());
		let mut all = headers.to_vec();
		for h in [("content-type", "application/json"), ("origin", origin.as_str())] {
			if !headers.iter().any(|x| x.0 == h.0) {
				all.push(h);
			}
		}
		self.ask("POST", "/command", &all, body).await
	}
	async fn muted(&self) -> bool {
		let mut s = Screen::open(self.port).await;
		s.until("event: state").await;
		s.last_state()["routes"]["out12"]["mute"][0] == true
	}
}

struct Answer {
	status: u16,
	head: String,
	body: Vec<u8>,
}
impl Answer {
	fn header(&self, name: &str) -> Option<&str> {
		self.head.lines().filter_map(|l| l.split_once(": ")).find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1)
	}
	fn json(&self) -> Value {
		serde_json::from_slice(&self.body).unwrap()
	}
}
/// Plain HTTP/1.1, so a test can also send what a browser never would.
async fn ask(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
	let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
	let headers: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
	let request = format!("{method} {path} HTTP/1.1\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
	s.write_all(request.as_bytes()).await.unwrap();
	let mut all = Vec::new();
	timeout(Duration::from_secs(5), s.read_to_end(&mut all)).await.expect("an answer").unwrap();
	let at = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
	let head = String::from_utf8(all[..at].to_vec()).unwrap();
	Answer { status: head.split(' ').nth(1).unwrap().parse().unwrap(), head, body: all[at + 4..].to_vec() }
}

struct Screen {
	socket: TcpStream,
	text: String,
}
impl Screen {
	async fn open(port: u16) -> Self {
		let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
		socket.write_all(format!("GET /events HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).await.unwrap();
		Self { socket, text: String::new() }
	}
	/// Reads until this arrived; false when the connection ended.
	async fn until(&mut self, what: &str) -> bool {
		let mut buf = vec![0; 64 * 1024];
		while !self.text.contains(what) {
			match timeout(Duration::from_secs(5), self.socket.read(&mut buf)).await.expect(what) {
				Ok(0) | Err(_) => return false,
				Ok(n) => self.text.push_str(&String::from_utf8_lossy(&buf[..n])),
			}
		}
		true
	}
	fn last_state(&self) -> Value {
		let data = self.text.rsplit("event: state\ndata: ").next().unwrap();
		serde_json::from_str(data.split("\n\n").next().unwrap()).unwrap()
	}
}

const MUTE: &str = r#"{"op":"mute","kind":"output","channel":"out12","on":true}"#;

#[tokio::test]
async fn serves_the_four_page_files_and_nothing_else() {
	let t = T::new().await;
	let page = t.get("/", &[]).await;
	assert_eq!((page.status, page.body.as_slice()), (200, PAGE));
	for (path, kind) in [("/", "text/html"), ("/mixer.js", "text/javascript"), ("/mixer.css", "text/css"), ("/i18n.js?x=1", "text/javascript")] {
		let a = t.get(path, &[]).await;
		assert_eq!((a.status, a.header("content-type").unwrap()), (200, format!("{kind}; charset=utf-8").as_str()), "{path}");
	}
	for path in ["/../manifest.json", "/..%2fmanifest.json", "/__proto__", "/index.html", "/index.html/..", "//x", "/mixer.js/"] {
		assert_eq!(t.get(path, &[]).await.status, 404, "{path}");
	}
	assert_eq!(t.ask("HEAD", "/", &[], "").await.status, 405);
}

#[tokio::test]
async fn a_foreign_host_is_refused_everywhere() {
	let t = T::new().await;
	for host in ["evil.example", &format!("evil.example:{}", t.port), "127.0.0.1", "127.0.0.1:1", ""] {
		assert_eq!(t.get("/", &[("host", host)]).await.status, 403, "{host}");
		assert_eq!(t.get("/events", &[("host", host)]).await.status, 403);
		assert_eq!(t.post(MUTE, &[("host", host), ("origin", &format!("http://{host}"))]).await.status, 403);
	}
	assert!(!t.muted().await);
}

#[tokio::test]
async fn localhost_works_as_well() {
	let t = T::new().await;
	let host = format!("localhost:{}", t.port);
	assert_eq!(t.get("/", &[("host", &host)]).await.status, 200);
	assert_eq!(t.post(MUTE, &[("host", &host), ("origin", &format!("http://{host}"))]).await.status, 200);
	assert!(t.muted().await);
}

#[tokio::test]
async fn a_command_needs_our_origin() {
	let t = T::new().await;
	for origin in ["null", "https://evil.example", &format!("https://127.0.0.1:{}", t.port), "http://127.0.0.1:1", &format!("http://localhost:{}", t.port)] {
		assert_eq!(t.post(MUTE, &[("origin", origin)]).await.status, 403, "{origin}");
	}
	assert_eq!(t.ask("POST", "/command", &[("content-type", "application/json")], MUTE).await.status, 403);
	assert!(!t.muted().await);
}

#[tokio::test]
async fn a_command_must_be_a_json_post_of_at_most_4_kb() {
	let t = T::new().await;
	for kind in ["text/plain", "application/x-www-form-urlencoded", "", "application/jsonx"] {
		assert_eq!(t.post(MUTE, &[("content-type", kind)]).await.status, 415, "{kind}");
	}
	for body in ["{nope", "", "\u{feff}{}"] {
		let a = t.post(body, &[]).await;
		assert_eq!((a.status, a.json()), (400, json!({ "ok": false, "error": "bad-command" })));
	}
	assert_eq!(t.post(&format!("{}{}", MUTE, " ".repeat(4097 - MUTE.len())), &[]).await.status, 413);
	for method in ["GET", "PUT", "OPTIONS"] {
		assert_eq!(t.ask(method, "/command", &[], "").await.status, 405);
	}
	assert!(!t.muted().await);
	let full = format!("{}{}", MUTE, " ".repeat(4096 - MUTE.len()));
	let ok = t.post(&full, &[("content-type", "Application/JSON; charset=utf-8")]).await;
	assert_eq!((ok.status, ok.json()), (200, json!({ "ok": true })));
	assert!(ok.header("content-type").unwrap().starts_with("application/json"));
	assert!(t.muted().await);
	let no = t.post(r#"{"op":"nope"}"#, &[]).await;
	assert_eq!((no.status, no.json()), (400, json!({ "ok": false, "error": "bad-command" })));
	let no = t.post(r#"{"op":"input","input":"in1","option":"p48v","on":true}"#, &[]).await;
	assert_eq!((no.status, no.json()), (409, json!({ "ok": false, "error": "confirm" })));
}

#[tokio::test]
async fn events_for_another_site_are_refused() {
	let t = T::new().await;
	for h in [("origin", "https://evil.example"), ("sec-fetch-site", "cross-site"), ("sec-fetch-site", "same-site")] {
		assert_eq!(t.get("/events", &[h]).await.status, 403, "{h:?}");
	}
}

#[tokio::test]
async fn no_answer_opens_itself_to_other_sites_and_the_page_cannot_be_framed() {
	let t = T::new().await;
	let evil = [("origin", "https://evil.example")];
	for a in [t.get("/", &[]).await, t.get("/nope", &[]).await, t.post(MUTE, &[]).await, t.post(MUTE, &evil).await] {
		assert!(!a.head.to_lowercase().contains("access-control"));
		assert!(a.header("content-security-policy").unwrap().contains("frame-ancestors 'none'"));
		assert_eq!(a.header("x-content-type-options"), Some("nosniff"));
		assert_eq!(a.header("cache-control"), Some("no-store"));
	}
}

#[tokio::test]
async fn a_screen_gets_everything_at_once_and_then_each_change() {
	let t = T::new().await;
	let mut s = Screen::open(t.port).await;
	for what in ["content-type: text/event-stream", "event: state", "event: meters", "event: workspaces\ndata: [\"App\",\"Other\"]"] {
		assert!(s.until(what).await);
	}
	s.text.clear();
	assert_eq!(t.post(MUTE, &[]).await.status, 200);
	assert!(s.until("event: state").await && s.until("\n\n").await);
	assert_eq!(s.last_state()["routes"]["out12"]["mute"], json!([true, true]));
}

// --- the port for OBS docks ---

async fn free_port() -> u16 {
	TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port()
}
/// Waits until the screen behind `t.port` says this about the dock.
async fn dock_is(t: &T, port: u16, state: &str) {
	let want = json!({ "port": port, "state": state });
	for _ in 0..200 {
		let mut s = Screen::open(t.port).await;
		s.until("event: state").await;
		s.until("event: meters").await;
		if s.last_state()["program"]["dock"] == want {
			return;
		}
		sleep(Duration::from_millis(20)).await;
	}
	panic!("the dock is never {want}");
}

#[tokio::test]
async fn a_busy_port_is_reported_and_tried_again() {
	let t = T::new().await;
	let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
	let port = other.local_addr().unwrap().port();
	t.post(&json!({ "op": "settings", "port": port }).to_string(), &[]).await;
	tokio::spawn(run_dock(t.shared.clone(), t.engine.clone(), Duration::from_millis(30)));
	dock_is(&t, port, "port-busy").await;
	drop(other);
	dock_is(&t, port, "on").await; // never another number
	let own = format!("127.0.0.1:{port}");
	assert_eq!(ask(port, "GET", "/", &[("host", &own)], "").await.status, 200);
}

#[tokio::test]
async fn another_port_closes_the_old_one_with_its_screens() {
	let t = T::new().await;
	let first = free_port().await;
	t.post(&json!({ "op": "settings", "port": first }).to_string(), &[]).await;
	tokio::spawn(run_dock(t.shared.clone(), t.engine.clone(), Duration::from_millis(30)));
	dock_is(&t, first, "on").await;
	let mut dock = Screen::open(first).await;
	assert!(dock.until("event: workspaces").await);
	// a connection that waits for its next request
	let mut idle = TcpStream::connect(("127.0.0.1", first)).await.unwrap();
	idle.write_all(format!("GET / HTTP/1.1\r\nhost: 127.0.0.1:{first}\r\n\r\n").as_bytes()).await.unwrap();
	let mut buf = [0; 4096];
	assert!(idle.read(&mut buf).await.unwrap() > 0);
	// something else of the settings changes nothing here
	t.post(r#"{"op":"settings","language":"en"}"#, &[]).await;
	dock.text.clear();
	assert!(dock.until("\"language\":\"en\"").await);
	let second = free_port().await;
	t.post(&json!({ "op": "settings", "port": second }).to_string(), &[]).await;
	assert!(!dock.until("never").await, "the old screen is closed");
	while timeout(Duration::from_secs(5), idle.read(&mut buf)).await.expect("closed").is_ok_and(|n| n > 0) {}
	dock_is(&t, second, "on").await;
	assert!(TcpStream::connect(("127.0.0.1", first)).await.is_err());
}

#[tokio::test]
async fn without_the_engine_a_command_fails_and_a_screen_ends() {
	let t = T::new().await;
	let (tx, rx) = std::sync::mpsc::channel();
	let mut s = Screen::open(t.port).await;
	assert!(s.until("event: workspaces").await);
	t.engine.send(Msg::Quit(tx)).unwrap();
	rx.recv().unwrap();
	assert!(s.until("\r\n0\r\n\r\n").await, "the last chunk: the page sees the end and connects again");
	assert_eq!(t.post(MUTE, &[]).await.status, 500);
}

#[tokio::test]
async fn while_the_plugin_is_followed_commands_go_to_it_but_settings_stay_here() {
	let plugin = super::relay::Plugin::default();
	let port = super::relay::start(plugin.clone()).await;
	let w = FakeWorld::new();
	{
		let mut w = w.lock();
		(w.plugin, w.plugin_port) = (crate::world::Plugin::Running, Some(port));
	}
	let mut t = T::with(w).await;
	timeout(Duration::from_secs(5), t.shared.wait_for(|s| s.relaying == Some(port))).await.unwrap().unwrap();
	let vol = r#"{"op":"vol","kind":"output","channel":"out12","db":-20}"#;
	let a = t.post(vol, &[]).await;
	assert_eq!((a.status, a.json()), (409, json!({ "ok": false, "error": "not-loaded" })), "the plugin's answer");
	assert!(plugin.seen.lock().unwrap().iter().any(|r| r[0] == "/command" && r[4] == vol));
	let a = t.post(r#"{"op":"settings","language":"ja"}"#, &[]).await;
	assert_eq!(a.status, 200);
	assert!(!plugin.seen.lock().unwrap().iter().any(|r| r[4].contains("settings")));
	// the checks of our own address stay first
	assert_eq!(t.post(vol, &[("origin", "http://evil.example")]).await.status, 403);
}
