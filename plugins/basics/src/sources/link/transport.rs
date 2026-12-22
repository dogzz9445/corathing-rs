//! 바이트가 오가는 길: TCP, UDP, 시리얼 포트를 같은 모양으로 열고 읽고 쓴다. 모두 막히는 호출이라 스레드에서 부른다.

use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use corathing_sdk::net::{SerialPort, SerialSettings};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Transport {
    Tcp { host: String, port: u16 },
    Udp { host: String, port: u16, local_port: u16 },
    Serial(SerialSettings),
}

impl Transport {
    pub(super) fn describe(&self) -> String {
        match self {
            Transport::Tcp { host, port } => format!("TCP {host}:{port}"),
            Transport::Udp { host, port, .. } => format!("UDP {host}:{port}"),
            Transport::Serial(s) => format!("{} ({} bps)", s.port, s.baud),
        }
    }

    pub(super) fn validate(&self) -> Option<String> {
        match self {
            Transport::Tcp { host, port } | Transport::Udp { host, port, .. } if host.trim().is_empty() || *port == 0 => {
                Some("주소와 포트를 정해 주세요".into())
            }
            Transport::Serial(s) if s.port.trim().is_empty() => Some("포트 이름을 정해 주세요 (예: COM3)".into()),
            _ => None,
        }
    }

    /// 스트림이면 줄 단위로 나눈다. UDP 는 받은 덩어리가 메시지 하나다.
    pub(super) fn is_stream(&self) -> bool {
        !matches!(self, Transport::Udp { .. })
    }
}

/// 읽기·쓰기 양쪽.
pub(super) enum Conn {
    Tcp(TcpStream),
    Udp(Arc<UdpSocket>),
    Serial(SerialPort),
}

impl Conn {
    pub(super) fn open(t: &Transport, timeout: Duration) -> Result<(Conn, Conn), String> {
        let resolve = |host: &str, port: u16| {
            (host.trim(), port).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or_else(|| format!("{host} 의 주소를 찾지 못했어요"))
        };
        match t {
            Transport::Tcp { host, port } => {
                let stream = TcpStream::connect_timeout(&resolve(host, *port)?, timeout).map_err(|e| e.to_string())?;
                stream.set_read_timeout(Some(Duration::from_millis(200))).ok();
                stream.set_nodelay(true).ok();
                let writer = stream.try_clone().map_err(|e| e.to_string())?;
                Ok((Conn::Tcp(stream), Conn::Tcp(writer)))
            }
            Transport::Udp { host, port, local_port } => {
                let socket = UdpSocket::bind(("0.0.0.0", *local_port)).map_err(|e| e.to_string())?;
                socket.connect(resolve(host, *port)?).map_err(|e| e.to_string())?;
                socket.set_read_timeout(Some(Duration::from_millis(200))).ok();
                let socket = Arc::new(socket);
                Ok((Conn::Udp(socket.clone()), Conn::Udp(socket)))
            }
            Transport::Serial(s) => {
                let port = SerialPort::open(s)?;
                let writer = port.try_clone()?;
                Ok((Conn::Serial(port), Conn::Serial(writer)))
            }
        }
    }

    /// Ok(0) 은 잠깐 아무것도 없음. 닫혔으면 Err.
    pub(super) fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        use std::io::{ErrorKind, Read};
        let quiet = |e: &std::io::Error| matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted);
        match self {
            Conn::Tcp(s) => match s.read(buffer) {
                Ok(0) => Err("상대가 연결을 닫았어요".into()),
                Ok(n) => Ok(n),
                Err(e) if quiet(&e) => Ok(0),
                Err(e) => Err(e.to_string()),
            },
            Conn::Udp(s) => match s.recv(buffer) {
                Ok(n) => Ok(n),
                Err(e) if quiet(&e) => Ok(0),
                // 상대 포트가 닫혀 있으면 윈도우는 recv 에서 오류를 낸다. 연결이 끊긴 것은 아니다.
                Err(e) if e.kind() == ErrorKind::ConnectionReset || e.kind() == ErrorKind::ConnectionRefused => Ok(0),
                Err(e) => Err(e.to_string()),
            },
            Conn::Serial(p) => p.read(buffer),
        }
    }

    pub(super) fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        match self {
            Conn::Tcp(s) => s.write_all(bytes).map_err(|e| e.to_string()),
            Conn::Udp(s) => s.send(bytes).map(|_| ()).map_err(|e| e.to_string()),
            Conn::Serial(p) => p.write(bytes),
        }
    }

    pub(super) fn shutdown(&self) {
        if let Conn::Tcp(s) = self {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}
