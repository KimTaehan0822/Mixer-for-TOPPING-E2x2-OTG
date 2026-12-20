//! The plugin here is a made-up server on a free port of this computer.
use crate::engine::{Msg, Shared};
use crate::web::*;
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::response::Response;
use serde_json::json;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;

#[derive(Clone, Default)]
pub struct Plugin {
	/// path, Host, Origin, Content-Type, body
	pub seen: Arc<Mutex<Vec<[String; 5]>>>,
	old: bool,
	slow: bool,
}

async fn plugin_answer(State(p): State<Plugin>, req: Request) -> Response {
	// a Body is not Sync: nothing may borrow the request across an await
	let (path, host, origin, kind) = {
		let h = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
		(req.uri().path().to_owned(), h("host"), h("origin"), h("content-type"))
	};
	let body = String::from_utf8(axum::body::to_bytes(req.into_body(), 4096).await.unwrap().to_vec()).unwrap();
	p.seen.lock().unwrap().push([path.clone(), host, origin, kind, body]);
	let answer = |status: u16, body: Body| Response::builder().status(status).body(body).unwrap();
	match path.as_str() {
		"/events" if p.old => answer(404, Body::empty()),
		"/events" => {
			// one event cut in the middle, then one whole, then the connection stays open
			let parts: Vec<Result<Bytes, std::convert::Infallible>> =
				vec![Ok("event: state\nda".into()), Ok("ta: {\"online\":true}\n\nevent: meters\ndata: [1]\n\n".into())];
			let open = futures_util_stream(parts);
			answer(200, Body::from_stream(open))
		}
		"/command" if p.slow => {
			tokio::time::sleep(Duration::from_secs(5)).await;
			answer(200, Body::empty())
		}
		"/command" => answer(409, Body::from(r#"{"ok":false,"error":"not-loaded"}"#)),
		_ => answer(404, Body::empty()),
	}
}

/// The parts, then nothing more without an end.
fn futures_util_stream(parts: Vec<Result<Bytes, std::convert::Infallible>>) -> impl futures_core::Stream<Item = Result<Bytes, std::convert::Infallible>> + Send {
	struct S(std::collections::VecDeque<Result<Bytes, std::convert::Infallible>>);
	impl futures_core::Stream for S {
		type Item = Result<Bytes, std::convert::Infallible>;
		fn poll_next(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Option<Self::Item>> {
			match self.0.pop_front() {
				Some(part) => std::task::Poll::Ready(Some(part)),
				None => std::task::Poll::Pending,
			}
		}
	}
	S(parts.into())
}

pub async fn start(p: Plugin) -> u16 {
	let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
	let port = listener.local_addr().unwrap().port();
	tokio::spawn(async move { axum::serve(listener, Router::new().fallback(plugin_answer).with_state(p)).await });
	port
}

fn shared(relay: Option<u16>) -> Shared {
	Shared { port: 8757, language: "ko", window: None, tray_told: false, relay, relaying: None }
}

fn next(rx: &Receiver<Msg>) -> Relayed {
	loop {
		match rx.recv_timeout(Duration::from_secs(5)).expect("a message") {
			Msg::Relay(r) => return r,
			_ => continue,
		}
	}
}

#[test]
fn events_are_taken_only_when_whole() {
	let mut buf = String::from("event: state\ndata: {\"a\":1}\n\nevent: meters\nda");
	assert_eq!(parse_sse(&mut buf), [("state".to_owned(), "{\"a\":1}".to_owned())]);
	buf.push_str("ta: [1]\r\n\r\n: a comment\n\n");
	assert_eq!(parse_sse(&mut buf), [("meters".to_owned(), "[1]".to_owned())]);
	assert_eq!(buf, "");
}

#[tokio::test]
async fn a_command_goes_to_the_plugin_as_from_its_own_page() {
	let p = Plugin::default();
	let port = start(p.clone()).await;
	let (status, body) = forward(port, Bytes::from(r#"{"op":"vol"}"#)).await;
	assert_eq!((status, body.as_str()), (409, r#"{"ok":false,"error":"not-loaded"}"#));
	let host = format!("127.0.0.1:{port}");
	assert_eq!(p.seen.lock().unwrap()[0], ["/command".to_owned(), host.clone(), format!("http://{host}"), "application/json".to_owned(), r#"{"op":"vol"}"#.to_owned()]);
}

#[tokio::test]
async fn a_plugin_that_does_not_answer_is_a_failure() {
	let port = start(Plugin { slow: true, ..Plugin::default() }).await;
	let (status, body) = forward_within(port, Bytes::from("{}"), Duration::from_millis(200)).await;
	assert_eq!((status, serde_json::from_str::<serde_json::Value>(&body).unwrap()), (500, json!({ "ok": false, "error": "failed" })));
	// nobody listens: the same
	let gone = TcpListener::bind(("127.0.0.1", 0)).await.unwrap().local_addr().unwrap().port();
	assert_eq!(forward(gone, Bytes::from("{}")).await.0, 500);
}

#[tokio::test]
async fn the_relay_passes_the_plugins_events_on() {
	let port = start(Plugin::default()).await;
	let (engine, rx) = channel();
	let (tx, rx_shared) = watch::channel(shared(Some(port)));
	tokio::spawn(run_relay(rx_shared, engine));
	let rx = tokio::task::spawn_blocking(move || {
		assert!(matches!(next(&rx), Relayed::On(p) if p == port));
		assert!(matches!(next(&rx), Relayed::Event(p, e, v) if p == port && e == "state" && v == json!({ "online": true })));
		assert!(matches!(next(&rx), Relayed::Event(_, e, v) if e == "meters" && v == json!([1])));
		rx
	})
	.await
	.unwrap();
	tx.send_modify(|s| s.relay = None);
	let rx = tokio::task::spawn_blocking(move || {
		assert!(matches!(next(&rx), Relayed::Lost(p) if p == port));
		rx
	})
	.await
	.unwrap();
	drop(tx);
	tokio::task::spawn_blocking(move || assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Err(_)), "ends with the program")).await.unwrap();
}

#[tokio::test]
async fn an_old_plugin_is_told_once() {
	let p = Plugin { old: true, ..Plugin::default() };
	let port = start(p.clone()).await;
	let (engine, rx) = channel();
	let (_tx, rx_shared) = watch::channel(shared(Some(port)));
	tokio::spawn(run_relay(rx_shared, engine));
	tokio::task::spawn_blocking(move || {
		assert!(matches!(next(&rx), Relayed::Old(p) if p == port));
		std::thread::sleep(Duration::from_millis(1500));
		assert!(rx.try_recv().is_err());
	})
	.await
	.unwrap();
	assert_eq!(p.seen.lock().unwrap().len(), 1, "not tried again");
}
