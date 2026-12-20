//! The mixer screen: a page on this computer only. Any web site open in a browser can send requests to a local port too,
//! so every request must name our own Host, and a command our own Origin.
use super::{Dock, QUEUE, forward};
use crate::engine::{Msg, Shared};
use crate::log::log;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use futures_core::Stream;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};

const MAX_BODY: usize = 4096;
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
	Some(match path {
		"/" => ("text/html", include_bytes!("../../../ui/index.html")),
		"/mixer.css" => ("text/css", include_bytes!("../../../ui/mixer.css")),
		"/mixer.js" => ("text/javascript", include_bytes!("../../../ui/mixer.js")),
		"/i18n.js" => ("text/javascript", include_bytes!("../../../ui/i18n.js")),
		_ => return None,
	})
}

fn answer(status: u16, kind: &str, body: impl Into<Body>) -> Response {
	Response::builder()
		.status(StatusCode::from_u16(status).expect("a known status"))
		.header(header::CONTENT_TYPE, format!("{kind}; charset=utf-8"))
		.header(header::CACHE_CONTROL, "no-store")
		.header(header::CONTENT_SECURITY_POLICY, CSP)
		.header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
		.header(header::REFERRER_POLICY, "no-referrer")
		.body(body.into())
		.expect("valid headers")
}
fn refuse(status: u16) -> Response {
	answer(status, "text/plain", Body::empty())
}

#[derive(Clone)]
struct Server {
	port: u16,
	engine: Sender<Msg>,
	shared: watch::Receiver<Shared>,
	/// Ends when its sender is gone: the screens are closed then.
	open: watch::Receiver<()>,
}

async fn handle(State(server): State<Server>, req: Request) -> Response {
	let text = |h: &HeaderMap, name: &str| h.get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
	let headers = req.headers();
	let host = text(headers, "host").unwrap_or_default();
	if host != format!("127.0.0.1:{}", server.port) && host != format!("localhost:{}", server.port) {
		return refuse(403);
	}
	let ours = text(headers, "origin").is_some_and(|o| o == format!("http://{host}"));
	let path = req.uri().path();
	if path == "/command" {
		if req.method() != Method::POST {
			return refuse(405);
		}
		if !ours {
			return refuse(403);
		}
		// a form or a plain-text request needs no permission from us to be sent from another site; JSON does
		let kind = text(headers, "content-type").unwrap_or_default();
		if !kind.split(';').next().unwrap_or_default().trim().eq_ignore_ascii_case("application/json") {
			return refuse(415);
		}
		return command(&server, req.into_body()).await;
	}
	if req.method() != Method::GET {
		return refuse(405);
	}
	if path == "/events" {
		let site = text(headers, "sec-fetch-site").unwrap_or_default();
		if (headers.contains_key("origin") && !ours) || site == "cross-site" || site == "same-site" {
			return refuse(403);
		}
		return events(&server);
	}
	file(path).map_or_else(|| refuse(404), |(kind, bytes)| answer(200, kind, bytes))
}

async fn command(server: &Server, body: Body) -> Response {
	let Ok(bytes) = to_bytes(body, MAX_BODY).await else { return refuse(413) };
	let result = |status, v: Value| answer(status, "application/json", v.to_string());
	let Ok(body) = serde_json::from_slice::<Value>(&bytes) else { return result(400, json!({ "ok": false, "error": "bad-command" })) };
	// the settings are this program's own; everything else is the plugin's while it is followed
	let relaying = server.shared.borrow().relaying;
	if let Some(port) = relaying.filter(|_| body["op"] != "settings") {
		let (status, text) = forward(port, bytes).await;
		return answer(if (100..600).contains(&status) { status } else { 500 }, "application/json", text);
	}
	let (reply, done) = oneshot::channel();
	let _ = server.engine.send(Msg::Command(body, reply));
	match done.await {
		Ok(Ok(())) => result(200, json!({ "ok": true })),
		Ok(Err(r)) => result(r.status, json!({ "ok": false, "error": r.code })),
		// the program is closing
		Err(_) => result(500, json!({ "ok": false, "error": "failed" })),
	}
}

/// The messages of one screen, until it or the server closes.
struct Events {
	messages: mpsc::Receiver<Arc<str>>,
	closed: Pin<Box<dyn Future<Output = ()> + Send>>,
}
impl Stream for Events {
	type Item = Result<Bytes, Infallible>;
	fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
		if self.closed.as_mut().poll(cx).is_ready() {
			return Poll::Ready(None);
		}
		self.messages.poll_recv(cx).map(|m| m.map(|m| Ok(Bytes::copy_from_slice(m.as_bytes()))))
	}
}

fn events(server: &Server) -> Response {
	let (tx, messages) = mpsc::channel(QUEUE);
	let _ = server.engine.send(Msg::Join(tx));
	let mut open = server.open.clone();
	let closed = Box::pin(async move { while open.changed().await.is_ok() {} });
	answer(200, "text/event-stream", Body::from_stream(Events { messages, closed }))
}

/// Runs until `stop` is done; then every connection ends as well.
async fn serve_until(listener: TcpListener, engine: Sender<Msg>, shared: watch::Receiver<Shared>, stop: impl Future<Output = ()> + Send + 'static) {
	let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
	let (keep, open) = watch::channel(());
	let router = Router::new().fallback(handle).with_state(Server { port, engine, shared, open });
	let stop = async move {
		stop.await;
		drop(keep);
	};
	if let Err(e) = axum::serve(listener, router).with_graceful_shutdown(stop).await {
		log(&format!("port {port} ended: {e}"));
	}
}

pub async fn serve(listener: TcpListener, engine: Sender<Msg>, shared: watch::Receiver<Shared>) {
	serve_until(listener, engine, shared, std::future::pending()).await;
}

/// The window has a port of its own, so it works whatever happens to the one for OBS docks.
pub async fn open_window_port() -> std::io::Result<TcpListener> {
	TcpListener::bind(("127.0.0.1", 0)).await
}

/// Returns false when the program ends.
async fn other_port(shared: &mut watch::Receiver<Shared>, port: u16) -> bool {
	shared.wait_for(|s| s.port != port).await.is_ok()
}

/// Keeps the port for OBS docks open. A busy one is tried again and never swapped: its number is written down in OBS.
pub async fn run_dock(mut shared: watch::Receiver<Shared>, engine: Sender<Msg>, retry: Duration) {
	let mut told_busy = None;
	loop {
		let port = shared.borrow_and_update().port;
		match TcpListener::bind(("127.0.0.1", port)).await {
			Ok(listener) => {
				told_busy = None;
				let _ = engine.send(Msg::Dock(Dock::On(port)));
				let mut watching = shared.clone();
				let moved = async move {
					other_port(&mut watching, port).await;
				};
				serve_until(listener, engine.clone(), shared.clone(), moved).await;
			}
			Err(e) => {
				if told_busy.replace(port) != Some(port) {
					log(&format!("port {port} for OBS docks not opened: {e}"));
					let _ = engine.send(Msg::Dock(Dock::Busy(port)));
				}
				let _ = tokio::time::timeout(retry, other_port(&mut shared, port)).await;
			}
		}
		if shared.has_changed().is_err() {
			return;
		}
	}
}
