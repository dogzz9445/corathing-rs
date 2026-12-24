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
    Event(Json),
    Response { id: String, kind: String, tag: String, result: Result<Json, String> },
}

/// 연결부터 끝날 때까지. 보낼 쪽(`cmds`)을 버리면 닫고 끝난다. 끊겼으면 그 까닭을 돌려준다.
pub(super) fn worker(config: &ObsConfig, cmds: &mpsc::Receiver<Cmd>, send: &dyn Fn(Event)) -> Result<(), String> {
    let timeout = Duration::from_secs(config.connect_timeout_seconds.clamp(1, 60));
    let mut socket = WebSocket::connect(config.host.trim(), config.port, obs::SUB_PROTOCOL, timeout)
        .map_err(|e| format!("{}:{}: {e}", config.host, config.port))?;
    // Hello → Identify → Identified
    let mut identified = false;
    let started = std::time::Instant::now();
    while !identified {
        if started.elapsed() > timeout {
            return Err("OBS 가 답하지 않아요".into());
        }
        match socket.recv(Duration::from_millis(200))? {
            Some(WsMessage::Text(text)) => match obs::parse(&text) {
                Some((obs::HELLO, hello)) => match obs::identify(&hello, &config.password) {
                    Ok(message) => socket.send(&message.to_string())?,
                    Err(e) => {
                        socket.close();
                        return Err(e);
                    }
                },
                Some((obs::IDENTIFIED, _)) => identified = true,
                _ => {}
            },
            Some(WsMessage::Closed(code, _)) if code == obs::AUTH_FAILED_CLOSE => return Err("OBS 비밀번호가 맞지 않아요".into()),
            Some(WsMessage::Closed(code, reason)) => return Err(closed(code, &reason)),
            None => {}
        }
    }
    send(Event::Connected);
    let mut pending: HashMap<String, (String, String)> = HashMap::new();
    loop {
        loop {
            match cmds.try_recv() {
                Ok(Cmd::Request { id, kind, data, tag }) => {
                    let message = obs::request(&kind, &id, data);
                    pending.insert(id, (kind, tag));
                    socket.send(&message.to_string())?;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    socket.close();
                    return Ok(());
                }
            }
        }
        match socket.recv(Duration::from_millis(50))? {
            Some(WsMessage::Text(text)) => match obs::parse(&text) {
                Some((obs::EVENT, d)) => send(Event::Event(d)),
                Some((obs::RESPONSE, d)) => {
                    let id = d.get("requestId").and_then(Json::as_str).unwrap_or("").to_string();
                    let (kind, tag) = pending.remove(&id).unwrap_or_default();
                    let result = obs::check(&d).map(|_| d.get("responseData").cloned().unwrap_or(Json::Null));
                    send(Event::Response { id, kind, tag, result });
                }
                _ => {}
            },
            Some(WsMessage::Closed(code, reason)) => return Err(closed(code, &reason)),
            None => {}
        }
    }
}

fn closed(code: impl std::fmt::Display, reason: &str) -> String {
    format!("OBS 가 연결을 닫았어요 ({code} {reason})")
}
