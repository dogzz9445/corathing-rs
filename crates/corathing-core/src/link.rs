//! 소켓·시리얼처럼 바이트를 주고받는 연결의 공통 부분 (C# 판 `Links`).
//!
//! - 보낼 글자를 바이트로 ([`encode`]), 받은 바이트를 글자로 ([`decode`]). 16진수 모드도 있다.
//! - 받은 바이트 덩어리를 줄 단위 메시지로 나눈다 ([`Framer`]).
//! - 장치 포인트 ([`DevicePoint`]): "전원" 같은 값을 보낼 글자(`set`), 묻는 글자(`query`), 받은 글자에서 값을 찾는 정규식(`read`)으로 정한다.
//!   HTTP 장치도 같은 정의를 쓴다 (그때 `set`·`query` 는 요청 줄).
//!
//! 화면·네트워크와 상관없는 부분이라 여기서 테스트한다.

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::field::Field;
use crate::ids;
use crate::live::{PointInfo, Value, ValueKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Text,
    Hex,
}

impl Format {
    pub fn parse(text: &str) -> Option<Format> {
        match text.trim().to_lowercase().as_str() {
            "text" | "글자" | "" => Some(Format::Text),
            "hex" | "16진수" => Some(Format::Hex),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LineEnding {
    None,
    #[default]
    Lf,
    CrLf,
    Cr,
}

impl LineEnding {
    pub fn parse(text: &str) -> Option<LineEnding> {
        match text.trim().to_lowercase().replace(['\\', ' '], "").as_str() {
            "none" | "없음" => Some(LineEnding::None),
            "lf" | "n" | "" => Some(LineEnding::Lf),
            "crlf" | "rn" => Some(LineEnding::CrLf),
            "cr" | "r" => Some(LineEnding::Cr),
            _ => None,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            LineEnding::None => "",
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }
}

/// 보낼 바이트. 16진수는 공백·쉼표·`0x`·`-`·`:` 를 무시하고 두 글자씩 읽는다. 줄 끝은 글자 모드에만 붙인다.
pub fn encode(text: &str, format: Format, ending: LineEnding) -> Result<Vec<u8>, String> {
    match format {
        Format::Text => Ok(format!("{text}{}", ending.text()).into_bytes()),
        Format::Hex => parse_hex(text),
    }
}

/// 받은 바이트를 글자로. 16진수 모드면 "0A FF" 처럼.
pub fn decode(bytes: &[u8], format: Format) -> String {
    match format {
        Format::Text => String::from_utf8_lossy(bytes).into_owned(),
        Format::Hex => bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
    }
}

fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut digits = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '0' && matches!(chars.get(i + 1), Some('x' | 'X')) {
            i += 2;
            continue;
        }
        if c.is_whitespace() || matches!(c, ',' | '-' | ':') {
            i += 1;
            continue;
        }
        if !c.is_ascii_hexdigit() {
            return Err(format!("'{c}' 는 16진수 글자가 아니에요"));
        }
        digits.push(c);
        i += 1;
    }
    if digits.len() % 2 != 0 {
        return Err("16진수는 한 바이트에 두 글자씩 써요".into());
    }
    Ok((0..digits.len()).step_by(2).map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap_or(0)).collect())
}

/// 바이트 흐름을 메시지로 나눈다. Lf·CrLf 는 `\n` 에서 나누고 끝의 `\r` 을 떼며, Cr 은 `\r` 에서 나누고 앞의 `\n` 을 뗀다.
/// None 이면 받은 덩어리 그대로. 줄 끝 없이 너무 길어지면 그만큼을 한 메시지로 낸다.
pub struct Framer {
    ending: LineEnding,
    buffer: Vec<u8>,
}

impl Framer {
    pub const MAX: usize = 64 * 1024;

    pub fn new(ending: LineEnding) -> Self {
        Framer { ending, buffer: Vec::new() }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<Vec<u8>> {
        if self.ending == LineEnding::None {
            return if chunk.is_empty() { vec![] } else { vec![chunk.to_vec()] };
        }
        let delimiter = if self.ending == LineEnding::Cr { b'\r' } else { b'\n' };
        let mut out = Vec::new();
        for &b in chunk {
            if b == delimiter {
                let mut message = std::mem::take(&mut self.buffer);
                if self.ending != LineEnding::Cr && message.last() == Some(&b'\r') {
                    message.pop();
                }
                out.push(message);
                continue;
            }
            if self.ending == LineEnding::Cr && b == b'\n' && self.buffer.is_empty() {
                continue;
            }
            self.buffer.push(b);
            if self.buffer.len() >= Self::MAX {
                out.push(std::mem::take(&mut self.buffer));
            }
        }
        out
    }
}

/// 참거짓 글자. true/on/1/yes, false/off/0/no (대소문자 무시).
pub fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "true" | "on" | "1" | "yes" | "켬" => Some(true),
        "false" | "off" | "0" | "no" | "끔" => Some(false),
        _ => None,
    }
}

pub fn parse_number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn format_number(n: f64) -> String {
    Value::Number(n).to_arg()
}

/// 장치 포인트 하나의 정의.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicePoint {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default = "boolean")]
    pub kind: ValueKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// 값을 바꿀 때 보낼 글자. `{value}` 자리에 값이 들어간다. 비면 읽기만.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub set: String,
    /// 값을 물을 때 보낼 글자.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub query: String,
    /// 받은 글자에서 값을 찾는 정규식. `(?P<value>…)` 이름 그룹 → 첫 그룹 → 맞은 글자 전체 순.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub read: String,
    #[serde(default = "on_text")]
    pub on: String,
    #[serde(default = "off_text")]
    pub off: String,
}

fn boolean() -> ValueKind {
    ValueKind::Boolean
}
fn on_text() -> String {
    "1".into()
}
fn off_text() -> String {
    "0".into()
}

impl DevicePoint {
    pub fn new(id: &str) -> Self {
        DevicePoint {
            id: id.into(),
            name: String::new(),
            kind: ValueKind::Boolean,
            unit: String::new(),
            min: None,
            max: None,
            set: String::new(),
            query: String::new(),
            read: String::new(),
            on: on_text(),
            off: off_text(),
        }
    }

    fn parse_bool(&self, text: &str) -> Option<bool> {
        let t = text.trim();
        if t.eq_ignore_ascii_case(&self.on) {
            Some(true)
        } else if t.eq_ignore_ascii_case(&self.off) {
            Some(false)
        } else {
            parse_bool(t)
        }
    }

    /// 받은 글자를 이 포인트의 값으로.
    pub fn parse(&self, text: &str) -> Result<Value, String> {
        match self.kind {
            ValueKind::Boolean => {
                self.parse_bool(text).map(Value::Boolean).ok_or_else(|| format!("'{text}' 는 {}/{} 가 아니에요", self.on, self.off))
            }
            ValueKind::Number => parse_number(text).map(Value::Number).ok_or_else(|| format!("'{text}' 는 숫자가 아니에요")),
            _ => Ok(Value::Text(text.to_string())),
        }
    }

    /// 값 글자를 장치에 보낼 글자로 (`{value}` 에 넣을 것) 바꾸고, 그 값을 돌려준다.
    pub fn format_value(&self, text: &str) -> Result<(String, Value), String> {
        match self.kind {
            ValueKind::Boolean => {
                let on = self.parse_bool(text).ok_or_else(|| format!("'{text}' 는 참거짓이 아니에요"))?;
                Ok((if on { self.on.clone() } else { self.off.clone() }, Value::Boolean(on)))
            }
            ValueKind::Number => {
                let n = parse_number(text).ok_or_else(|| format!("'{text}' 는 숫자가 아니에요"))?;
                if self.min.is_some_and(|lo| n < lo) || self.max.is_some_and(|hi| n > hi) {
                    let lo = self.min.map(format_number).unwrap_or_else(|| "-∞".into());
                    let hi = self.max.map(format_number).unwrap_or_else(|| "∞".into());
                    return Err(format!("{} 는 {lo}..{hi} 밖이에요", format_number(n)));
                }
                Ok((format_number(n), Value::Number(n)))
            }
            _ => Ok((text.to_string(), Value::Text(text.to_string()))),
        }
    }

    /// 값을 바꿀 때 보낼 글자.
    pub fn format_set(&self, text: &str) -> Result<(String, Value), String> {
        if self.set.is_empty() {
            return Err(format!("'{}' 는 읽기만 하는 포인트예요 (set 이 비었어요)", self.id));
        }
        let (inserted, value) = self.format_value(text)?;
        Ok((self.set.replace("{value}", &inserted), value))
    }

    pub fn point_info(&self) -> PointInfo {
        let name = if self.name.trim().is_empty() { self.id.clone() } else { self.name.clone() };
        let mut info = PointInfo::new(self.id.clone(), name, self.kind).range(self.min, self.max);
        if !self.unit.is_empty() {
            info = info.unit(&self.unit);
        }
        if !self.set.is_empty() {
            info = info.writable();
        }
        info
    }
}

/// 검사를 마친 장치 포인트 목록.
#[derive(Debug, Clone, Default)]
pub struct DevicePoints {
    entries: Vec<(DevicePoint, Option<Regex>)>,
    /// 빠진 정의와 이유.
    pub problems: Vec<String>,
}

impl DevicePoints {
    pub fn new(definitions: &[DevicePoint], reserved: &[&str]) -> Self {
        let mut seen: Vec<String> = reserved.iter().map(|s| s.to_string()).collect();
        let mut entries = Vec::new();
        let mut problems = Vec::new();
        for d in definitions {
            if !ids::valid(&d.id) {
                problems.push(format!("포인트 id '{}' 는 쓸 수 없어요 (영문자로 시작, 영문·숫자·_ - . 만)", d.id));
                continue;
            }
            if seen.contains(&d.id) {
                problems.push(if reserved.contains(&d.id.as_str()) {
                    format!("포인트 id '{}' 는 이미 정해진 이름이에요", d.id)
                } else {
                    format!("포인트 id '{}' 가 두 번 있어요", d.id)
                });
                continue;
            }
            if !matches!(d.kind, ValueKind::Number | ValueKind::Text | ValueKind::Boolean) {
                problems.push(format!("포인트 '{}': 종류는 숫자·글자·참거짓 중 하나예요", d.id));
                continue;
            }
            let read = if d.read.is_empty() {
                None
            } else {
                match Regex::new(&d.read) {
                    Ok(r) => Some(r),
                    Err(e) => {
                        problems.push(format!("포인트 '{}': read 정규식이 잘못됐어요 ({e})", d.id));
                        continue;
                    }
                }
            };
            seen.push(d.id.clone());
            entries.push((d.clone(), read));
        }
        DevicePoints { entries, problems }
    }

    pub fn definitions(&self) -> impl Iterator<Item = &DevicePoint> {
        self.entries.iter().map(|(d, _)| d)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn find(&self, id: &str) -> Option<&DevicePoint> {
        self.definitions().find(|d| d.id == id)
    }

    /// 묻는 글자들 (같은 것은 한 번만).
    pub fn queries(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for d in self.definitions() {
            if !d.query.is_empty() && !out.contains(&d.query) {
                out.push(d.query.clone());
            }
        }
        out
    }

    /// `fresh_for`: 물어서 읽는 포인트가 낡기까지의 시간(초). 정한 간격으로 묻지 않으면 None.
    pub fn points(&self, fresh_for: Option<u64>) -> Vec<PointInfo> {
        self.definitions().map(|d| d.point_info().fresh_for(fresh_for.filter(|_| !d.query.is_empty()))).collect()
    }

    /// `query` 를 보내 읽는 포인트들. 그 물음이 실패하면 이 포인트들을 읽지 못한 것이다.
    pub fn asked_by(&self, query: &str) -> Vec<String> {
        self.definitions().filter(|d| !d.query.is_empty() && d.query == query).map(|d| d.id.clone()).collect()
    }

    /// 받은 글자에 맞는 포인트 값들.
    pub fn read(&self, message: &str) -> Vec<(String, Result<Value, String>)> {
        let mut out = Vec::new();
        for (d, read) in &self.entries {
            let Some(read) = read else { continue };
            let Some(caps) = read.captures(message) else { continue };
            let text = caps
                .name("value")
                .or_else(|| caps.get(1))
                .or_else(|| caps.get(0))
                .map(|m| m.as_str())
                .unwrap_or("");
            out.push((d.id.clone(), d.parse(text)));
        }
        out
    }
}

/// 장치 포인트를 항목 목록으로 고칠 때의 필드 (id, 이름, 종류).
pub fn point_fields() -> Vec<Field> {
    vec![
        Field::text("id", "id"),
        Field::text("name", "이름"),
        Field::text("kind", "종류"),
        Field::text("unit", "단위"),
        Field::text("min", "최소"),
        Field::text("max", "최대"),
        Field::text("set", "바꿀 때 보낼 글자"),
        Field::text("query", "물을 때 보낼 글자"),
        Field::text("read", "읽는 정규식"),
        Field::text("on", "켬 글자"),
        Field::text("off", "끔 글자"),
    ]
}

fn kind_name(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Number => "number",
        ValueKind::Text => "text",
        ValueKind::Boolean => "boolean",
        ValueKind::Time => "time",
        ValueKind::List => "list",
    }
}

impl DevicePoint {
    pub fn fields(&self) -> std::collections::BTreeMap<String, String> {
        let n = |v: Option<f64>| v.map(format_number).unwrap_or_default();
        [
            ("id", self.id.clone()),
            ("name", self.name.clone()),
            ("kind", kind_name(self.kind).to_string()),
            ("unit", self.unit.clone()),
            ("min", n(self.min)),
            ("max", n(self.max)),
            ("set", self.set.clone()),
            ("query", self.query.clone()),
            ("read", self.read.clone()),
            ("on", self.on.clone()),
            ("off", self.off.clone()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }

    /// 인자에 있는 필드만 바꾼다. id 를 바꿀 때는 [`ids::valid`] 를 지켜야 한다.
    pub fn apply_fields(&mut self, fields: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
        let number = |key: &str, text: &str| -> Result<Option<f64>, String> {
            if text.trim().is_empty() { Ok(None) } else { parse_number(text).map(Some).ok_or_else(|| format!("{key}: '{text}' 는 숫자가 아니에요")) }
        };
        for (key, value) in fields {
            match key.as_str() {
                "id" => {
                    let id = value.trim();
                    if !ids::valid(id) {
                        return Err(format!("포인트 id '{id}' 는 쓸 수 없어요 (영문자로 시작, 영문·숫자·_ - . 만)"));
                    }
                    self.id = id.to_string();
                }
                "name" => self.name = value.trim().to_string(),
                "kind" => self.kind = ValueKind::parse(value).ok_or_else(|| format!("종류 '{value}' 는 number, boolean, text 중 하나예요"))?,
                "unit" => self.unit = value.trim().to_string(),
                "min" => self.min = number("min", value)?,
                "max" => self.max = number("max", value)?,
                "set" => self.set = value.clone(),
                "query" => self.query = value.clone(),
                "read" => {
                    if !value.is_empty() {
                        Regex::new(value).map_err(|e| format!("read 정규식이 잘못됐어요 ({e})"))?;
                    }
                    self.read = value.clone();
                }
                "on" => self.on = value.trim().to_string(),
                "off" => self.off = value.trim().to_string(),
                _ => {}
            }
        }
        Ok(())
    }

    /// 목록 한 줄의 부제.
    pub fn describe(&self) -> String {
        let mut parts = vec![kind_name(self.kind).to_string()];
        if !self.set.is_empty() {
            parts.push(format!("set: {}", self.set));
        }
        if !self.query.is_empty() {
            parts.push(format!("query: {}", self.query));
        }
        if !self.read.is_empty() {
            parts.push(format!("read: {}", self.read));
        }
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_text_encoding() {
        assert_eq!(encode("hi", Format::Text, LineEnding::CrLf).unwrap(), b"hi\r\n");
        assert_eq!(encode("0x01 ff,0A-bc:00", Format::Hex, LineEnding::Lf).unwrap(), vec![1, 0xff, 0x0a, 0xbc, 0]);
        assert!(encode("abc", Format::Hex, LineEnding::None).is_err());
        assert!(encode("zz", Format::Hex, LineEnding::None).is_err());
        assert_eq!(decode(&[1, 0xab], Format::Hex), "01 AB");
        assert_eq!(LineEnding::parse("\\r\\n"), Some(LineEnding::CrLf));
    }

    #[test]
    fn framer_splits_lines() {
        let mut f = Framer::new(LineEnding::Lf);
        assert!(f.push(b"ab").is_empty());
        assert_eq!(f.push(b"c\r\nde\nf"), vec![b"abc".to_vec(), b"de".to_vec()]);
        let mut cr = Framer::new(LineEnding::Cr);
        assert_eq!(cr.push(b"one\r\ntwo\r"), vec![b"one".to_vec(), b"two".to_vec()]);
        let mut none = Framer::new(LineEnding::None);
        assert_eq!(none.push(b"x\ny"), vec![b"x\ny".to_vec()]);
    }

    #[test]
    fn device_points_read_and_set() {
        let mut power = DevicePoint::new("power");
        power.set = "POWER {value}".into();
        power.query = "POWER?".into();
        power.read = r"POWER=(?P<value>\w+)".into();
        power.on = "ON".into();
        power.off = "OFF".into();
        let mut temp = DevicePoint::new("temp");
        temp.kind = ValueKind::Number;
        temp.read = r"T:([\d.]+)".into();
        temp.query = "POWER?".into();
        temp.set = "T{value}".into();
        temp.max = Some(30.0);
        let bad = DevicePoint::new("status");
        let mut broken = DevicePoint::new("x");
        broken.read = "(".into();
        let map = DevicePoints::new(&[power, temp, bad, broken], &["status"]);
        assert_eq!(map.problems.len(), 2);
        assert_eq!(map.queries(), vec!["POWER?".to_string()]);
        let read = map.read("POWER=ON T:21.5");
        assert_eq!(read, vec![("power".into(), Ok(Value::Boolean(true))), ("temp".into(), Ok(Value::Number(21.5)))]);
        let p = map.find("power").unwrap();
        assert_eq!(p.format_set("false").unwrap().0, "POWER OFF");
        assert_eq!(p.format_set("on").unwrap().0, "POWER ON");
        assert!(map.find("temp").unwrap().format_set("31").is_err());
        assert_eq!(map.find("temp").unwrap().format_set("20").unwrap().0, "T20");
        assert!(map.points(None)[0].writable);
    }

    #[test]
    fn point_fields_round_trip() {
        let mut p = DevicePoint::new("power");
        let mut f = p.fields();
        f.insert("kind".into(), "number".into());
        f.insert("max".into(), "30".into());
        p.apply_fields(&f).unwrap();
        assert_eq!(p.kind, ValueKind::Number);
        assert_eq!(p.max, Some(30.0));
        assert!(p.apply_fields(&[("id".to_string(), "1x".to_string())].into()).is_err());
        assert!(p.apply_fields(&[("read".to_string(), "(".to_string())].into()).is_err());
    }
}
