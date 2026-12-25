//! HTTP 요청, 웹소켓, 시리얼 포트.
//!
//! 운영체제 API 를 부르는 크레이트(ureq, tungstenite, serialport)는 SDK 안에서만 컴파일되게 한다.
//! 플러그인 DLL 이 이것들을 직접 쓰면 윈도우에서 플러그인이 열리지 않는다(os error 127, [`crate::system`] 참고).
//! 그래서 inline 하지 않는 함수와 SDK 의 구조체로만 내보낸다. 모두 막히는(blocking) 호출이라 백그라운드 스레드에서 부른다.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use corathing_core::field::Choice;

/// HTTP 응답.
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// HTTP 요청 하나를 보낸다. 4xx·5xx 도 응답으로 돌려준다 (오류는 연결 실패·시간 초과 등).
#[inline(never)]
pub fn http(method: &str, url: &str, headers: &[(String, String)], body: Option<&str>, timeout: Duration) -> Result<HttpResponse, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into();
    let mut builder = ureq::http::Request::builder().method(method.to_uppercase().as_str()).uri(url);
    let json = body.is_some_and(|b| b.starts_with('{') || b.starts_with('['));
    let mut has_type = false;
    for (name, value) in headers {
        has_type |= name.eq_ignore_ascii_case("content-type");
        builder = builder.header(name.as_str(), value.as_str());
    }
    if body.is_some() && !has_type {
        builder = builder.header("Content-Type", if json { "application/json" } else { "text/plain; charset=utf-8" });
    }
    let request = builder.body(body.unwrap_or("").to_string()).map_err(|e| e.to_string())?;
    let mut response = agent.run(request).map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    Ok(HttpResponse { status, body })
}

/// 웹소켓 연결 (글자 메시지만). OBS 에 쓴다.
///
/// 안의 tungstenite 값은 SDK 안에서만 지운다 ([`Drop`] 참고). 플러그인이 지우는 코드를 직접 만들지 않게 하려는 것이다.
pub struct WebSocket {
    socket: std::mem::ManuallyDrop<Box<tungstenite::WebSocket<TcpStream>>>,
}

impl Drop for WebSocket {
    #[inline(never)]
    fn drop(&mut self) {
        // SAFETY: 여기서 한 번만 지우고, 그 뒤로는 쓰지 않는다.
        unsafe { std::mem::ManuallyDrop::drop(&mut self.socket) }
    }
}

/// 받은 것.
pub enum WsMessage {
    Text(String),
    /// 상대가 닫았다 (닫는 코드, 이유).
    Closed(u16, String),
}

impl WebSocket {
    /// `ws://host:port` 에 연결한다. `protocol` 은 Sec-WebSocket-Protocol.
    #[inline(never)]
    pub fn connect(host: &str, port: u16, protocol: &str, timeout: Duration) -> Result<WebSocket, String> {
        use tungstenite::client::IntoClientRequest as _;
        let address = (host, port)
            .to_socket_addrs()
            .map_err(|e| format!("{host}:{port}: {e}"))?
            .next()
            .ok_or_else(|| format!("{host} 의 주소를 찾지 못했어요"))?;
        let stream = TcpStream::connect_timeout(&address, timeout).map_err(|e| e.to_string())?;
        stream.set_read_timeout(Some(timeout)).ok();
        stream.set_nodelay(true).ok();
        let mut request = format!("ws://{host}:{port}").into_client_request().map_err(|e| e.to_string())?;
        if !protocol.is_empty() {
            request.headers_mut().insert("Sec-WebSocket-Protocol", protocol.parse().map_err(|_| "잘못된 프로토콜 이름")?);
        }
        let (socket, _) = tungstenite::client(request, stream).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(e) => e.to_string(),
            tungstenite::HandshakeError::Interrupted(_) => "연결이 끊겼어요".into(),
        })?;
        Ok(WebSocket { socket: std::mem::ManuallyDrop::new(Box::new(socket)) })
    }

    #[inline(never)]
    pub fn send(&mut self, text: &str) -> Result<(), String> {
        self.socket.send(tungstenite::Message::Text(text.to_string().into())).map_err(|e| e.to_string())
    }

    /// 메시지 하나를 기다린다. `timeout` 안에 아무것도 없으면 None.
    #[inline(never)]
    pub fn recv(&mut self, timeout: Duration) -> Result<Option<WsMessage>, String> {
        self.socket.get_mut().set_read_timeout(Some(timeout.max(Duration::from_millis(1)))).ok();
        loop {
            match self.socket.read() {
                Ok(tungstenite::Message::Text(t)) => return Ok(Some(WsMessage::Text(t.to_string()))),
                Ok(tungstenite::Message::Close(frame)) => {
                    let (code, reason) = frame.map(|f| (u16::from(f.code), f.reason.to_string())).unwrap_or((1000, String::new()));
                    return Ok(Some(WsMessage::Closed(code, reason)));
                }
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    return Ok(None);
                }
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    return Ok(Some(WsMessage::Closed(1006, String::new())));
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    #[inline(never)]
    pub fn close(&mut self) {
        let _ = self.socket.close(None);
        let _ = self.socket.flush();
    }
}

/// 시리얼 포트 설정.
#[derive(Debug, Clone, PartialEq)]
pub struct SerialSettings {
    pub port: String,
    pub baud: u32,
    /// 5~8
    pub data_bits: u8,
    /// "none", "odd", "even"
    pub parity: String,
    /// 1 또는 2
    pub stop_bits: u8,
    /// "none", "software", "hardware"
    pub flow: String,
    pub dtr: bool,
    pub rts: bool,
}

/// 열린 시리얼 포트. 읽기와 쓰기를 다른 스레드에서 하려면 [`SerialPort::try_clone`].
pub struct SerialPort {
    port: Box<dyn serialport::SerialPort>,
}

impl SerialPort {
    #[inline(never)]
    pub fn open(s: &SerialSettings) -> Result<SerialPort, String> {
        use serialport::{DataBits, FlowControl, Parity, StopBits};
        let data_bits = match s.data_bits {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            _ => DataBits::Eight,
        };
        let parity = match s.parity.to_lowercase().as_str() {
            "odd" => Parity::Odd,
            "even" => Parity::Even,
            _ => Parity::None,
        };
        let stop_bits = if s.stop_bits == 2 { StopBits::Two } else { StopBits::One };
        let flow = match s.flow.to_lowercase().as_str() {
            "software" | "xonxoff" => FlowControl::Software,
            "hardware" | "rtscts" => FlowControl::Hardware,
            _ => FlowControl::None,
        };
        let mut port = serialport::new(s.port.trim(), s.baud)
            .data_bits(data_bits)
            .parity(parity)
            .stop_bits(stop_bits)
            .flow_control(flow)
            .timeout(Duration::from_millis(200))
            .open()
            .map_err(|e| format!("{}: {e}", s.port))?;
        port.write_data_terminal_ready(s.dtr).ok();
        port.write_request_to_send(s.rts).ok();
        Ok(SerialPort { port })
    }

    #[inline(never)]
    pub fn try_clone(&self) -> Result<SerialPort, String> {
        self.port.try_clone().map(|port| SerialPort { port }).map_err(|e| e.to_string())
    }

    /// 읽은 바이트 수. 잠깐 동안 아무것도 오지 않으면 Ok(0) (끊긴 것이 아님).
    #[inline(never)]
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        match self.port.read(buffer) {
            Ok(n) => Ok(n),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => Ok(0),
            Err(e) => Err(e.to_string()),
        }
    }

    #[inline(never)]
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.port.write_all(bytes).and_then(|_| self.port.flush()).map_err(|e| e.to_string())
    }
}

/// 이 PC 의 시리얼 포트들을 고를 수 있게. USB 장치의 이름을 알면 함께 보인다. 찾지 못하면 빈 목록.
#[inline(never)]
pub fn serial_port_choices() -> Vec<Choice> {
    let ports = serialport::available_ports().unwrap_or_default();
    ports
        .into_iter()
        .map(|p| {
            let product = if let serialport::SerialPortType::UsbPort(usb) = p.port_type { usb.product } else { None };
            Choice { name: port_name(&p.port_name, product.as_deref()), value: p.port_name }
        })
        .collect()
}

/// 윈도우는 장치 이름 끝에 포트를 붙여 준다: `USB-SERIAL CH340 (COM3)`.
fn port_name(port: &str, product: Option<&str>) -> String {
    match product.map(|name| name.trim().trim_end_matches(&format!("({port})")).trim_end()).filter(|name| !name.is_empty()) {
        Some(name) => format!("{port} · {name}"),
        None => port.into(),
    }
}

/// 이 PC 의 시리얼 포트 이름들 (COM3, /dev/ttyUSB0 …). 찾지 못하면 빈 목록.
#[inline(never)]
pub fn serial_ports() -> Vec<String> {
    serialport::available_ports().map(|ports| ports.into_iter().map(|p| p.port_name).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_says_what_is_plugged_in() {
        assert_eq!(port_name("COM3", Some("USB-SERIAL CH340 (COM3)")), "COM3 · USB-SERIAL CH340");
        assert_eq!(port_name("/dev/ttyUSB0", Some("FT232R USB UART")), "/dev/ttyUSB0 · FT232R USB UART");
        assert_eq!((port_name("COM1", None), port_name("COM1", Some(" (COM1)"))), ("COM1".into(), "COM1".into()));
    }
}
