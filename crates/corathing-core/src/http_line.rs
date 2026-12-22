//! HTTP 장치에 보낼 요청 한 줄: `[메서드] 경로또는URL [본문]` (C# 판 `HttpDeviceRequest`).
//!
//! 예: `/cm?cmnd=Power%20ON`, `POST /api/services/light/toggle {"entity_id":"light.desk"}`.
//! 메서드를 빼면 GET. 경로에는 공백을 쓰지 않고(`%20`), 그 뒤 나머지가 본문이다.

const METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestLine {
    pub method: String,
    pub target: String,
    pub body: Option<String>,
}

fn next_token(rest: &mut &str) -> String {
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let token = rest[..end].to_string();
    *rest = rest[end..].trim_start();
    token
}

impl RequestLine {
    pub fn parse(line: &str) -> Result<RequestLine, String> {
        let mut rest = line.trim();
        if rest.is_empty() {
            return Err("요청이 비었어요".into());
        }
        let mut method = "GET".to_string();
        let mut first = next_token(&mut rest);
        if METHODS.contains(&first.to_uppercase().as_str()) {
            method = first.to_uppercase();
            first = next_token(&mut rest);
            if first.is_empty() {
                return Err(format!("'{line}' 에 메서드만 있고 경로가 없어요"));
            }
        }
        Ok(RequestLine { method, target: first, body: if rest.is_empty() { None } else { Some(rest.to_string()) } })
    }

    /// 본문이 JSON 처럼 보이는가 (`{` 또는 `[` 로 시작).
    pub fn is_json(&self) -> bool {
        self.body.as_deref().is_some_and(|b| b.starts_with('{') || b.starts_with('['))
    }

    /// `{value}` 자리를 채운다. 경로에서는 URL 인코딩, JSON 본문에서는 JSON 문자열 이스케이프, 그 밖의 본문은 그대로.
    pub fn fill(&self, value: &str) -> RequestLine {
        let json = self.is_json();
        RequestLine {
            method: self.method.clone(),
            target: self.target.replace("{value}", &url_encode(value)),
            body: self.body.as_ref().map(|b| {
                let inserted = if json {
                    let quoted = serde_json::to_string(value).unwrap_or_default();
                    quoted[1..quoted.len() - 1].to_string()
                } else {
                    value.to_string()
                };
                b.replace("{value}", &inserted)
            }),
        }
    }

    /// 절대 URL 이면 그대로, 아니면 기본 주소 뒤에 붙인다.
    pub fn resolve(&self, base: &str) -> Result<String, String> {
        let lower = self.target.to_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Ok(self.target.clone());
        }
        if self.target.contains("://") {
            return Err(format!("'{}' 는 http(s) 주소가 아니에요", self.target));
        }
        let mut root = base.trim().to_string();
        if root.is_empty() {
            return Err(format!("'{}' 는 경로예요. 기본 주소를 정해 주세요", self.target));
        }
        if !root.contains("://") {
            root = format!("http://{root}");
        }
        let l = root.to_lowercase();
        if !(l.starts_with("http://") || l.starts_with("https://")) {
            return Err(format!("'{root}' 는 http(s) 주소가 아니에요"));
        }
        Ok(format!("{}/{}", root.trim_end_matches('/'), self.target.trim_start_matches('/')))
    }
}

pub fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// "이름: 값" 한 줄에 하나인 글자를 헤더 목록으로. 빈 줄과 # 으로 시작하는 줄은 건너뛴다. 줄은 `\n` 이나 ` | ` 로 나눈다.
pub fn parse_headers(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut problems = Vec::new();
    for raw in text.split('\n').flat_map(|l| l.split(" | ")) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.find(':') {
            Some(colon) if colon > 0 => {
                let name = line[..colon].trim().to_string();
                let value = line[colon + 1..].trim().to_string();
                headers.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                headers.push((name, value));
            }
            _ => problems.push(format!("헤더 '{line}' 는 '이름: 값' 으로 써 주세요")),
        }
    }
    (headers, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_fills() {
        let r = RequestLine::parse("/cm?cmnd=Power%20{value}").unwrap();
        assert_eq!(r.method, "GET");
        assert_eq!(r.fill("on off").target, "/cm?cmnd=Power%20on%20off");
        let p = RequestLine::parse(r#"post /api/x {"v":"{value}"}"#).unwrap();
        assert_eq!(p.method, "POST");
        assert!(p.is_json());
        assert_eq!(p.fill("a\"b").body.unwrap(), r#"{"v":"a\"b"}"#);
        assert!(RequestLine::parse("POST").is_err());
        assert!(RequestLine::parse("  ").is_err());
    }

    #[test]
    fn resolves_against_base() {
        let r = RequestLine::parse("/status").unwrap();
        assert_eq!(r.resolve("192.168.0.5/").unwrap(), "http://192.168.0.5/status");
        assert!(r.resolve("").is_err());
        let abs = RequestLine::parse("https://x.test/a").unwrap();
        assert_eq!(abs.resolve("").unwrap(), "https://x.test/a");
        assert!(RequestLine::parse("ftp://x").unwrap().resolve("h").is_err());
    }

    #[test]
    fn headers() {
        let (h, problems) = parse_headers("Authorization: Bearer x\n# note\nbad\nauthorization: y | X-A: 1");
        assert_eq!(h, vec![("authorization".into(), "y".into()), ("X-A".into(), "1".into())]);
        assert_eq!(problems.len(), 1);
    }
}
