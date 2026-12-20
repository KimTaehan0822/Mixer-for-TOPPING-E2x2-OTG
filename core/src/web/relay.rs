//! While the Stream Deck plugin runs, the screens show its values and send it their commands: one program writes to the device,
//! and both are seen on both sides. The plugin's mixer screen speaks the same way as ours.
use crate::engine::{Msg, Shared};
use crate::log::log;
use axum::body::Bytes;
use http_body_util::{BodyExt, Empty, Full};
use hyper::Request;
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde_json::Value;
use std::sync::mpsc::Sender;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::watch;

const ANSWER: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_secs(1);
const FAILED: &str = r#"{"ok":false,"error":"failed"}"#;

pub enum Relayed {
	/// Connected to the plugin on this port.
	On(u16),
	/// It has no mixer screen to follow: older than 2.0.0.
	Old(u16),
	Lost(u16),
	Event(u16, String, Value),
}

/// Takes the whole events out of what came so far; comments and unknown lines are skipped.
pub fn parse_sse(buf: &mut String) -> Vec<(String, String)> {
	let mut events = Vec::new();
	*buf = buf.replace("\r\n", "\n");
	while let Some(end) = buf.find("\n\n") {
		let block: String = buf.drain(..end + 2).collect();
		let (mut event, mut data) = (String::from("message"), String::new());
		for line in block.lines() {
			if let Some(v) = line.strip_prefix("event:") {
				event = v.trim().to_owned();
			} else if let Some(v) = line.strip_prefix("data:") {
				data.push_str(v.strip_prefix(' ').unwrap_or(v));
			}
		}
		if !data.is_empty() {
			events.push((event, data));
		}
	}
	events
}

/// As if from the plugin's own page: its checks are against web sites, and they stay on.
fn request<B>(port: u16, method: &str, path: &str, body: B) -> Request<B> {
	let host = format!("127.0.0.1:{port}");
	let r = Request::builder().method(method).uri(path).header("host", &host).header("origin", format!("http://{host}"));
	let r = if method == "POST" { r.header("content-type", "application/json") } else { r };
	r.body(body).expect("valid request")
}

async fn send<B>(port: u16, req: Request<B>) -> Option<hyper::Response<Incoming>>
where
	B: hyper::body::Body + Send + 'static,
	B::Data: Send,
	B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
	let stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
	let (mut sender, conn) = http1::handshake(TokioIo::new(stream)).await.ok()?;
	tokio::spawn(conn);
	sender.send_request(req).await.ok()
}

pub async fn forward(port: u16, body: Bytes) -> (u16, String) {
	forward_within(port, body, ANSWER).await
}

/// The plugin's answer as it is, or a failure when it gives none in time.
pub async fn forward_within(port: u16, body: Bytes, wait: Duration) -> (u16, String) {
	let answer = async {
		let res = send(port, request(port, "POST", "/command", Full::new(body))).await?;
		let status = res.status().as_u16();
		let body = res.into_body().collect().await.ok()?.to_bytes();
		Some((status, String::from_utf8_lossy(&body).into_owned()))
	};
	match tokio::time::timeout(wait, answer).await {
		Ok(Some(answer)) => answer,
		_ => (500, FAILED.to_owned()),
	}
}

enum End {
	Old,
	Lost,
}

async fn follow(port: u16, engine: &Sender<Msg>) -> End {
	let Some(res) = send(port, request(port, "GET", "/events", Empty::<Bytes>::new())).await else { return End::Lost };
	if res.status() == 404 {
		return End::Old;
	}
	if !res.status().is_success() {
		return End::Lost;
	}
	let _ = engine.send(Msg::Relay(Relayed::On(port)));
	let (mut body, mut buf) = (res.into_body(), String::new());
	while let Some(Ok(frame)) = body.frame().await {
		let Ok(data) = frame.into_data() else { continue };
		buf.push_str(&String::from_utf8_lossy(&data));
		for (event, data) in parse_sse(&mut buf) {
			if let Ok(v) = serde_json::from_str(&data) {
				let _ = engine.send(Msg::Relay(Relayed::Event(port, event, v)));
			}
		}
	}
	End::Lost
}

/// Follows the plugin on the port the engine found, until the program ends.
pub async fn run_relay(mut shared: watch::Receiver<Shared>, engine: Sender<Msg>) {
	loop {
		let Some(port) = shared.borrow_and_update().relay else {
			if shared.changed().await.is_err() {
				return;
			}
			continue;
		};
		let mut moved = shared.clone();
		let moved = moved.wait_for(|s| s.relay != Some(port));
		let end = tokio::select! {
			end = follow(port, &engine) => Some(end),
			_ = moved => None,
		};
		let told = match end {
			Some(End::Old) => Relayed::Old(port),
			_ => Relayed::Lost(port),
		};
		if matches!(told, Relayed::Old(_)) {
			log(&format!("the plugin on port {port} has no mixer screen"));
		}
		let old = matches!(told, Relayed::Old(_));
		let _ = engine.send(Msg::Relay(told));
		// an old plugin stays old; a lost one may be back soon
		let changed = shared.wait_for(|s| s.relay != Some(port));
		let gone = if old { changed.await.is_err() } else { tokio::time::timeout(AGAIN, changed).await.is_ok_and(|r| r.is_err()) };
		if gone || shared.has_changed().is_err() {
			return;
		}
	}
}
