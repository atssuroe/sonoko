//! A small client for ASP.NET Core SignalR's JSON hub protocol over WebSockets.
//!
//! Sonoko connects straight to the WebSocket (SignalR's "skip negotiation"
//! mode, which ASP.NET Core allows for the WebSocket transport), sends the
//! handshake, then reads records ended by the 0x1E character. It answers
//! nothing but pings: Shoko's hub pushes events and Sonoko never calls hub
//! methods in M0. Shoko drops a client it has not heard from for 60 seconds,
//! so a ping goes out every 15 seconds; Sonoko gives up on a server it has not
//! heard from for 45 seconds (Shoko pings every 15).

use std::collections::VecDeque;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::time::{Instant, Interval, MissedTickBehavior};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use url::Url;

use crate::error::ShokoError;
use crate::events::ShokoEvent;

const RECORD_SEPARATOR: char = '\u{1e}';
const PING_EVERY: Duration = Duration::from_secs(15);
const SERVER_TIMEOUT: Duration = Duration::from_secs(45);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
struct Frame {
    #[serde(rename = "type")]
    kind: u8,
    target: Option<String>,
    #[serde(default)]
    arguments: Vec<Value>,
    error: Option<String>,
}

/// An open connection to a SignalR hub.
pub struct HubConnection {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    pending: VecDeque<ShokoEvent>,
    ping: Interval,
    last_seen: Instant,
}

impl HubConnection {
    /// Opens the WebSocket and completes the JSON protocol handshake.
    pub async fn connect(url: &Url) -> Result<Self, ShokoError> {
        let (mut ws, _) = tokio::time::timeout(HANDSHAKE_TIMEOUT, tokio_tungstenite::connect_async(url.as_str()))
            .await
            .map_err(|_| ShokoError::SignalR("timed out opening the WebSocket".into()))?
            .map_err(|error| ShokoError::SignalR(format!("could not open the WebSocket: {}", redact(&error.to_string()))))?;
        ws.send(Message::text(format!("{{\"protocol\":\"json\",\"version\":1}}{RECORD_SEPARATOR}")))
            .await
            .map_err(|error| ShokoError::SignalR(format!("could not send the handshake: {error}")))?;

        let mut pending = VecDeque::new();
        let handshake = tokio::time::timeout(HANDSHAKE_TIMEOUT, async {
            loop {
                match ws.next().await {
                    Some(Ok(Message::Text(text))) => return Ok(text.to_string()),
                    Some(Ok(Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => continue,
                    Some(Ok(Message::Close(frame))) => {
                        return Err(ShokoError::SignalR(format!("Shoko closed the connection during the handshake: {frame:?}")));
                    }
                    Some(Err(error)) => return Err(ShokoError::SignalR(format!("handshake failed: {error}"))),
                    None => return Err(ShokoError::SignalR("Shoko closed the connection during the handshake".into())),
                }
            }
        })
        .await
        .map_err(|_| ShokoError::SignalR("timed out waiting for the handshake answer".into()))??;

        // The first record answers the handshake; any after it are already messages.
        let mut records = handshake.split(RECORD_SEPARATOR).filter(|record| !record.is_empty());
        let answer = records.next().unwrap_or("{}");
        let answer: Value = serde_json::from_str(answer).map_err(|error| ShokoError::SignalR(format!("bad handshake answer: {error}")))?;
        if let Some(error) = answer.get("error").and_then(Value::as_str) {
            return Err(ShokoError::SignalR(format!("Shoko refused the handshake: {error}")));
        }
        for record in records {
            if let Some(event) = parse_record(record)? {
                pending.push_back(event);
            }
        }

        let mut ping = tokio::time::interval_at(Instant::now() + PING_EVERY, PING_EVERY);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Ok(Self { ws, pending, ping, last_seen: Instant::now() })
    }

    /// The next event. `Ok(None)` means Shoko closed the connection cleanly.
    pub async fn next(&mut self) -> Result<Option<ShokoEvent>, ShokoError> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Ok(Some(event));
            }
            let deadline = self.last_seen + SERVER_TIMEOUT;
            tokio::select! {
                message = self.ws.next() => {
                    self.last_seen = Instant::now();
                    match message {
                        Some(Ok(Message::Text(text))) => {
                            for record in text.split(RECORD_SEPARATOR).filter(|record| !record.is_empty()) {
                                match parse_record(record) {
                                    Ok(Some(event)) => self.pending.push_back(event),
                                    Ok(None) => {}
                                    Err(ShokoError::SignalR(reason)) if reason == "closed" => return Ok(None),
                                    Err(error) => return Err(error),
                                }
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => return Ok(None),
                        Some(Ok(_)) => {}
                        Some(Err(error)) => return Err(ShokoError::SignalR(format!("connection lost: {error}"))),
                    }
                }
                _ = self.ping.tick() => {
                    self.ws
                        .send(Message::text(format!("{{\"type\":6}}{RECORD_SEPARATOR}")))
                        .await
                        .map_err(|error| ShokoError::SignalR(format!("could not send a ping: {error}")))?;
                }
                _ = tokio::time::sleep_until(deadline) => {
                    return Err(ShokoError::SignalR(format!("no message from Shoko for {} seconds", SERVER_TIMEOUT.as_secs())));
                }
            }
        }
    }

    /// Closes the connection politely.
    pub async fn close(mut self) {
        let _ = self.ws.close(None).await;
    }
}

/// Parses one record. Pings and other non-invocations give `None`; a close message gives an error,
/// or `SignalR("closed")` when Shoko closed without one.
fn parse_record(record: &str) -> Result<Option<ShokoEvent>, ShokoError> {
    let frame: Frame = serde_json::from_str(record).map_err(|error| ShokoError::SignalR(format!("bad message: {error}")))?;
    match frame.kind {
        1 => {
            let target = frame.target.unwrap_or_default();
            Ok(Some(ShokoEvent::parse(&target, &frame.arguments)))
        }
        7 => match frame.error {
            Some(error) => Err(ShokoError::SignalR(format!("Shoko closed the connection: {error}"))),
            None => Err(ShokoError::SignalR("closed".into())),
        },
        _ => Ok(None),
    }
}

/// Keeps the API key out of error messages that quote the URL.
fn redact(text: &str) -> String {
    match text.find("apikey=") {
        Some(start) => {
            let rest = &text[start + 7..];
            let end = rest.find(|c: char| c == '&' || c.is_whitespace() || c == '"').unwrap_or(rest.len());
            format!("{}apikey=********{}", &text[..start], &rest[end..])
        }
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_the_key() {
        assert_eq!(redact("GET ws://h/signalr?feeds=a&apikey=secret&x=1 failed"), "GET ws://h/signalr?feeds=a&apikey=********&x=1 failed");
        assert_eq!(redact("no key here"), "no key here");
    }

    #[test]
    fn parses_invocations_pings_and_closes() {
        let event = parse_record(r#"{"type":1,"target":"managedfolder:added","arguments":[{"FolderID":3}]}"#).unwrap();
        assert_eq!(event, Some(ShokoEvent::FoldersChanged));
        assert_eq!(parse_record(r#"{"type":6}"#).unwrap(), None);
        assert!(matches!(parse_record(r#"{"type":7,"error":"bye"}"#), Err(ShokoError::SignalR(reason)) if reason.contains("bye")));
    }
}
