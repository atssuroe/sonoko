//! A small SignalR server for the UI's live updates: `/signalr/messages`, as Sonarr's UI expects it.
//!
//! Only what Microsoft's JavaScript client uses with the JSON protocol over WebSockets: `negotiate`, the handshake,
//! pings, and `receiveMessage` invocations carrying Sonarr's `{name, body: {action, resource}, version}` messages.
//! The client authenticates with `access_token` (the API key) on both requests.

use std::time::Duration;

use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{AppState, constant_time_eq};

const RECORD: char = '\u{1e}';
/// The version Sonarr's UI requires before it acts on a message.
const MESSAGE_VERSION: i64 = 5;

/// Fans messages out to every connected browser.
#[derive(Clone)]
pub struct Hub {
    sender: broadcast::Sender<String>,
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(512);
        Self { sender }
    }

    /// Sends a Sonarr message (`name` such as `series`, `action` such as `updated`) to every browser.
    pub fn send(&self, name: &str, action: &str, resource: Value) {
        let message = json!({
            "type": 1,
            "target": "receiveMessage",
            "arguments": [{ "name": name, "body": { "action": action, "resource": resource }, "version": MESSAGE_VERSION }],
        });
        let _ = self.sender.send(format!("{message}{RECORD}"));
    }
}

#[derive(Debug, Deserialize)]
pub struct HubQuery {
    access_token: Option<String>,
}

fn authorized(state: &AppState, query: &HubQuery) -> bool {
    query.access_token.as_deref().is_some_and(|token| constant_time_eq(token.as_bytes(), state.api_key.as_bytes()))
}

/// `POST /signalr/messages/negotiate`: WebSockets only.
pub async fn negotiate(State(state): State<AppState>, Query(query): Query<HubQuery>) -> Response {
    if !authorized(&state, &query) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let token: String = (0..22).map(|_| char::from(b'a' + rand::random_range(0..26u8))).collect();
    Json(json!({
        "negotiateVersion": 1,
        "connectionId": token,
        "connectionToken": token,
        "availableTransports": [{ "transport": "WebSockets", "transferFormats": ["Text"] }],
    }))
    .into_response()
}

/// `GET /signalr/messages`: the WebSocket.
pub async fn connect(State(state): State<AppState>, Query(query): Query<HubQuery>, upgrade: WebSocketUpgrade) -> Response {
    if !authorized(&state, &query) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let messages = state.hub.sender.subscribe();
    let version = state.info.version.clone();
    upgrade.on_upgrade(move |socket| serve(socket, messages, version))
}

async fn serve(mut socket: WebSocket, mut messages: broadcast::Receiver<String>, version: String) {
    // Handshake: the client names the protocol; anything but JSON is refused.
    let handshake = loop {
        match socket.recv().await {
            Some(Ok(Message::Text(text))) => break text.to_string(),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
            _ => return,
        }
    };
    let accepted = handshake.trim_end_matches(RECORD).parse::<Value>().ok().is_some_and(|value| value["protocol"] == "json");
    if !accepted {
        let _ = socket.send(Message::text(format!("{}{RECORD}", json!({ "error": "Only the JSON protocol is supported." })))).await;
        return;
    }
    if socket.send(Message::text(format!("{{}}{RECORD}"))).await.is_err() {
        return;
    }
    let hello = json!({
        "type": 1, "target": "receiveMessage",
        "arguments": [{ "name": "version", "body": { "version": version }, "version": MESSAGE_VERSION }],
    });
    if socket.send(Message::text(format!("{hello}{RECORD}"))).await.is_err() {
        return;
    }

    let mut ping = tokio::time::interval(Duration::from_secs(15));
    ping.tick().await;
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    // The client sends pings (type 6) and a close (type 7); it invokes nothing on this hub.
                    if text.split(RECORD).filter(|part| !part.is_empty()).any(|part| {
                        part.parse::<Value>().ok().is_some_and(|value| value["type"] == 7)
                    }) {
                        return;
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
            message = messages.recv() => match message {
                Ok(text) => {
                    if socket.send(Message::text(text)).await.is_err() {
                        return;
                    }
                }
                // Too slow to keep up: let the client reconnect, which reloads its data.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let _ = socket.send(Message::text(format!("{}{RECORD}", json!({ "type": 7, "allowReconnect": true })))).await;
                    return;
                }
                Err(broadcast::error::RecvError::Closed) => return,
            },
            _ = ping.tick() => {
                if socket.send(Message::text(format!("{}{RECORD}", json!({ "type": 6 })))).await.is_err() {
                    return;
                }
            }
        }
    }
}
