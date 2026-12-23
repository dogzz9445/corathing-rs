//! OBS 웹소켓을 맡는 스레드. 화면 쪽과는 채널로만 이야기한다.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use corathing_sdk::corathing_core::obs;
use corathing_sdk::net::{WebSocket, WsMessage};
use serde_json::Value as Json;

use super::ObsConfig;

pub(super) enum Cmd {
    Request { id: String, kind: String, data: Option<Json>, tag: String },
}

pub(super) enum Event {
    Connected,
    Failed(String),
    Event(Json),
    Response { id: String, kind: String, tag: String, result: Result<Json, String> },
}

/// 웹소켓 스레드. 연결부터 끝날 때까지.
pub(super) fn worker(config: ObsConfig, cmds: mpsc::Receiver<Cmd>, events: async_channel::Sender<Event>) {
    let send = |e: Event| events.send_blocking(e).is_ok();
    let timeout = Duration::from_secs(config.connect_timeout_seconds.clamp(1, 60));
    let mut socket = match WebSocket::connect(config.host.trim(), config.port, obs::SUB_PROTOCOL, timeout) {
        Ok(s) => s,
        Err(e) => {
            send(Event::Failed(format!("{}:{}: {e}", config.host, config.port)));
            return;
        }
    };
    // Hello → Identify → Identified
    let mut identified = false;
    let started = std::time::Instant::now();
    while !identified {
        if started.elapsed() > timeout {
            send(Event::Failed("OBS 가 답하지 않아요".into()));
            return;
        }
        match socket.recv(Duration::from_millis(200)) {
            Ok(Some(WsMessage::Text(text))) => match obs::parse(&text) {
                Some((obs::HELLO, hello)) => match obs::identify(&hello, &config.password) {
                    Ok(message) => {
                        if let Err(e) = socket.send(&message.to_string()) {
                            send(Event::Failed(e));
                            return;
                        }
                    }
                    Err(e) => {
                        send(Event::Failed(e));
                        socket.close();
                        return;
                    }
                },
                Some((obs::IDENTIFIED, _)) => identified = true,
                _ => {}
            },
            Ok(Some(WsMessage::Closed(code, reason))) => {
                send(Event::Failed(if code == obs::AUTH_FAILED_CLOSE { "OBS 비밀번호가 맞지 않아요".into() } else { format!("OBS 가 연결을 닫았어요 ({code} {reason})") }));
                return;
            }
            Ok(None) => {}
            Err(e) => {
                send(Event::Failed(e));
                return;
            }
        }
    }
    if !send(Event::Connected) {
        socket.close();
        return;
    }
    let mut pending: HashMap<String, (String, String)> = HashMap::new();
    loop {
        loop {
            match cmds.try_recv() {
                Ok(Cmd::Request { id, kind, data, tag }) => {
                    let message = obs::request(&kind, &id, data);
                    pending.insert(id, (kind, tag));
                    if let Err(e) = socket.send(&message.to_string()) {
                        send(Event::Failed(e));
                        return;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    socket.close();
                    return;
                }
            }
        }
        match socket.recv(Duration::from_millis(50)) {
            Ok(Some(WsMessage::Text(text))) => match obs::parse(&text) {
                Some((obs::EVENT, d)) => {
                    if !send(Event::Event(d)) {
                        socket.close();
                        return;
                    }
                }
                Some((obs::RESPONSE, d)) => {
                    let id = d.get("requestId").and_then(Json::as_str).unwrap_or("").to_string();
                    let (kind, tag) = pending.remove(&id).unwrap_or_default();
                    let result = obs::check(&d).map(|_| d.get("responseData").cloned().unwrap_or(Json::Null));
                    if !send(Event::Response { id, kind, tag, result }) {
                        socket.close();
                        return;
                    }
                }
                _ => {}
            },
            Ok(Some(WsMessage::Closed(code, reason))) => {
                send(Event::Failed(format!("OBS 가 연결을 닫았어요 ({code} {reason})")));
                return;
            }
            Ok(None) => {}
            Err(e) => {
                send(Event::Failed(e));
                return;
            }
        }
    }
}
