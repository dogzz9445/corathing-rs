//! HTTP 응답이나 명령 출력에서 값 하나를 뽑는다 (C# 판 `MetricValueExtractor`).
//!
//! 경로가 비면 출력 전체(앞뒤 공백 제거)가 값이다. 경로는 점과 대괄호 인덱스: `data.items[0].value`, `[2]`, 앞의 `$.` 는 있어도 된다.
//! 글자 값은 숫자·참거짓으로 읽히면 그렇게 바꾼다. 객체·배열은 JSON 글자로 돌려준다.

use serde_json::Value as Json;

use crate::live::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Name(String),
    Index(usize),
}

pub fn parse_path(path: &str) -> Result<Vec<Segment>, String> {
    let mut text = path.trim();
    if let Some(rest) = text.strip_prefix('$') {
        text = rest.trim_start_matches('.');
    }
    let mut out = Vec::new();
    if text.is_empty() {
        return Ok(out);
    }
    for part in text.split('.') {
        let bad = || format!("경로 '{path}' 의 '{part}' 를 읽을 수 없어요 (name, name[0], [0] 처럼 써 주세요)");
        let (name, mut rest) = match part.find('[') {
            Some(i) => (&part[..i], &part[i..]),
            None => (part, ""),
        };
        if name.contains(']') {
            return Err(bad());
        }
        if !name.is_empty() {
            out.push(Segment::Name(name.to_string()));
        } else if rest.is_empty() {
            return Err(bad());
        }
        while !rest.is_empty() {
            let close = rest.find(']').ok_or_else(bad)?;
            let digits = &rest[1..close];
            if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
                return Err(bad());
            }
            out.push(Segment::Index(digits.parse().map_err(|_| bad())?));
            rest = &rest[close + 1..];
            if !rest.is_empty() && !rest.starts_with('[') {
                return Err(bad());
            }
        }
    }
    Ok(out)
}

pub fn extract(output: &str, path: &str) -> Value {
    if path.trim().is_empty() {
        return whole(output);
    }
    let mut node: Json = match serde_json::from_str(output) {
        Ok(n) => n,
        Err(e) => return Value::Error(format!("출력이 JSON 이 아니에요: {e}")),
    };
    let segments = match parse_path(path) {
        Ok(s) => s,
        Err(e) => return Value::Error(e),
    };
    for segment in segments {
        let next = match (&segment, &mut node) {
            (Segment::Name(n), Json::Object(map)) => map.remove(n),
            (Segment::Index(i), Json::Array(items)) if *i < items.len() => Some(items.swap_remove(*i)),
            _ => None,
        };
        match next {
            Some(n) => node = n,
            None => return Value::Error(format!("경로 '{path}' 를 찾지 못했어요")),
        }
    }
    match node {
        Json::Null => Value::Error("값이 null 이에요".into()),
        Json::Bool(b) => Value::Boolean(b),
        Json::Number(n) => n.as_f64().map(Value::Number).unwrap_or_else(|| Value::Error("숫자가 너무 커요".into())),
        Json::String(s) => Value::guess(&s),
        other => Value::Text(other.to_string()),
    }
}

fn whole(output: &str) -> Value {
    let t = output.trim();
    if t.len() >= 2
        && t.starts_with('"')
        && t.ends_with('"')
        && let Ok(s) = serde_json::from_str::<String>(t)
    {
        return Value::guess(&s);
    }
    Value::guess(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(
            parse_path("$.data.items[0][2]").unwrap(),
            vec![Segment::Name("data".into()), Segment::Name("items".into()), Segment::Index(0), Segment::Index(2)]
        );
        assert_eq!(parse_path("[1]").unwrap(), vec![Segment::Index(1)]);
        assert!(parse_path("a[x]").is_err());
        assert!(parse_path("a..b").is_err());
    }

    #[test]
    fn extracts_values() {
        let json = r#"{"data":{"items":[{"value":"42"},{"value":true}],"name":"x"},"list":[1,2]}"#;
        assert_eq!(extract(json, "data.items[0].value"), Value::Number(42.0));
        assert_eq!(extract(json, "data.items[1].value"), Value::Boolean(true));
        assert_eq!(extract(json, "list"), Value::Text("[1,2]".into()));
        assert!(!extract(json, "data.nope").is_good());
        assert!(!extract("not json", "a").is_good());
        assert_eq!(extract(" 12.5\n", ""), Value::Number(12.5));
        assert_eq!(extract("\"hello\"", ""), Value::Text("hello".into()));
    }
}
