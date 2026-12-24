//! 입력칸 하나의 설명. 카드 설정, 데이터소스 설정, 항목의 칸, 할 일의 인자를 모두 이것으로 적는다.
//!
//! 화면을 모르는 자료라서 JSON 으로도 낼 수 있다 (`corathing --describe`).

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::live::ValueKind;

/// 위젯 설정에서 데이터소스를 고르는 칸의 id. 카드가 붙은 데이터소스를 본체도 이 이름으로 찾는다.
pub const SOURCE: &str = "source";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    /// 값이 들어가는 자리: 설정 JSON 의 key, 항목의 칸 id, 할 일의 인자 이름.
    pub id: String,
    /// 보이는 이름.
    pub name: String,
    #[serde(flatten)]
    pub kind: FieldKind,
    /// 빈 칸에 흐리게 보일 예.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
    },
    Boolean,
    /// 비밀번호 같은 값. 작업 공간 파일에 남기지 않고 화면에도 그대로 보이지 않는다 ([`crate::secrets`]).
    /// 지금은 데이터소스 설정에서만 쓴다.
    Secret { shape: SecretShape },
    /// 정해진 값 중 고르기.
    Choice { choices: Vec<Choice> },
    /// 데이터소스 고르기. 값은 데이터소스 id. `kinds` 가 비면 어떤 종류든.
    Source { kinds: Vec<String> },
    /// 데이터소스의 값 고르기. `source` 는 데이터소스를 고르는 칸의 id 이고, 비면 이 데이터소스 자신이다 (아래도 같다).
    Point { source: String, filter: PointFilter },
    /// 데이터소스가 할 수 있는 일 고르기.
    Action { source: String },
    /// 데이터소스의 항목 목록 고르기.
    Collection { source: String },
    /// 이 데이터소스의 목록 `collection` 에 있는 항목 하나.
    Item { collection: String },
    /// 칸 `point` 에서 고른 값에 새로 넣을 값. 종류와 범위는 그 값을 따른다.
    ValueOf { point: String },
    /// 칸 `action` 에서 고른 일의 인자들. 값은 이름 → 값 객체이고, 칸은 그 일의 `params` 를 따른다.
    Args { action: String },
}

/// 비밀 값의 모양. 어디까지 보여도 되는지가 다르다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretShape {
    /// 아무것도 보이지 않는다.
    Password,
    /// `이름: 값 | 이름: 값`. 이름만 보인다.
    Headers,
    /// 주소나 파일 여러 개 (값은 글자 목록). 사이트 이름이나 파일 이름만 보인다.
    Addresses,
}

impl SecretShape {
    /// 저장된 값을 알아볼 만큼만 보인다. 여러 개면 하나씩.
    pub fn shown(self, value: &Json) -> Vec<String> {
        const HIDDEN: &str = "••••••••";
        match (self, value) {
            (SecretShape::Addresses, Json::Array(items)) => items.iter().filter_map(Json::as_str).map(place_of).collect(),
            (_, Json::String(s)) if s.is_empty() => Vec::new(),
            (SecretShape::Headers, Json::String(s)) => {
                let names: Vec<&str> = s.split(['|', '\n']).filter_map(|h| Some(h.split_once(':')?.0.trim())).collect();
                vec![if names.is_empty() { HIDDEN.into() } else { format!("{} {HIDDEN}", names.join(", ")) }]
            }
            (_, Json::String(_)) => vec![HIDDEN.into()],
            _ => Vec::new(),
        }
    }
}

/// 주소에서 사이트 이름만, 파일 경로에서 파일 이름만.
fn place_of(address: &str) -> String {
    match address.split_once("://") {
        Some((_, rest)) => {
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            host.rsplit('@').next().unwrap_or(host).to_string()
        }
        None => address.rsplit(['/', '\\']).next().unwrap_or(address).to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointFilter {
    Any,
    Number,
    Boolean,
    Writable,
}

impl PointFilter {
    pub fn accepts(self, kind: ValueKind, writable: bool) -> bool {
        match self {
            PointFilter::Any => true,
            PointFilter::Number => kind == ValueKind::Number,
            PointFilter::Boolean => kind == ValueKind::Boolean,
            PointFilter::Writable => writable,
        }
    }
}

impl Field {
    fn new(id: &str, name: &str, kind: FieldKind) -> Self {
        Field { id: id.into(), name: name.into(), kind, hint: None }
    }

    pub fn text(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Text)
    }

    pub fn number(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Number { min: None, max: None })
    }

    pub fn boolean(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Boolean)
    }

    /// 비밀번호처럼 아무것도 보이지 않는 값.
    pub fn secret(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Secret { shape: SecretShape::Password })
    }

    /// 토큰이 들어갈 수 있는 HTTP 헤더.
    pub fn secret_headers(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Secret { shape: SecretShape::Headers })
    }

    /// 아는 사람은 누구나 볼 수 있는 비공개 주소들. 값은 글자 목록이다.
    pub fn secret_addresses(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Secret { shape: SecretShape::Addresses })
    }

    /// (값, 보이는 이름) 중 고르기.
    pub fn choice(id: &str, name: &str, choices: &[(&str, &str)]) -> Self {
        let choices = choices.iter().map(|(value, name)| Choice { value: value.to_string(), name: name.to_string() }).collect();
        Self::new(id, name, FieldKind::Choice { choices })
    }

    /// 값을 그대로 이름으로 보이는 고르기.
    pub fn choice_of(id: &str, name: &str, values: &[&str]) -> Self {
        let pairs: Vec<(&str, &str)> = values.iter().map(|v| (*v, *v)).collect();
        Self::choice(id, name, &pairs)
    }

    /// 위젯이 붙을 데이터소스. `kinds` 가 비면 어떤 종류든.
    pub fn source(name: &str, kinds: &[&str]) -> Self {
        Self::new(SOURCE, name, FieldKind::Source { kinds: kinds.iter().map(|k| k.to_string()).collect() })
    }

    /// [`Field::source`] 로 고른 데이터소스의 값.
    pub fn point(id: &str, name: &str, filter: PointFilter) -> Self {
        Self::new(id, name, FieldKind::Point { source: SOURCE.into(), filter })
    }

    /// [`Field::source`] 로 고른 데이터소스가 할 수 있는 일.
    pub fn action(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Action { source: SOURCE.into() })
    }

    /// [`Field::source`] 로 고른 데이터소스의 항목 목록.
    pub fn collection(id: &str, name: &str) -> Self {
        Self::new(id, name, FieldKind::Collection { source: SOURCE.into() })
    }

    /// 할 일의 인자: 이 데이터소스의 값 하나.
    pub fn own_point(id: &str, name: &str, filter: PointFilter) -> Self {
        Self::new(id, name, FieldKind::Point { source: String::new(), filter })
    }

    /// 할 일의 인자: 이 데이터소스의 항목 하나.
    pub fn item(id: &str, name: &str, collection: &str) -> Self {
        Self::new(id, name, FieldKind::Item { collection: collection.into() })
    }

    /// 할 일의 인자: 칸 `point` 에서 고른 값에 넣을 값.
    pub fn value_of(id: &str, name: &str, point: &str) -> Self {
        Self::new(id, name, FieldKind::ValueOf { point: point.into() })
    }

    /// [`Field::action`] 으로 고른 일의 인자들.
    pub fn args(id: &str, name: &str, action: &str) -> Self {
        Self::new(id, name, FieldKind::Args { action: action.into() })
    }

    /// 칸의 id 를 바꾼다. 한 묶음에서 데이터소스를 둘 고를 때 쓴다.
    pub fn named(mut self, id: &str) -> Self {
        self.id = id.into();
        self
    }

    /// 어느 데이터소스 칸을 따를지 바꾼다. 적지 않으면 [`SOURCE`] 칸이다.
    pub fn of(mut self, leader: &str) -> Self {
        if let FieldKind::Point { source, .. } | FieldKind::Action { source } | FieldKind::Collection { source } = &mut self.kind {
            *source = leader.into();
        }
        self
    }

    pub fn hint(mut self, hint: &str) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// 숫자 칸의 범위 (양 끝 포함). 벗어난 값은 본체가 막는다.
    pub fn range(mut self, from: f64, to: f64) -> Self {
        if let FieldKind::Number { min, max } = &mut self.kind {
            (*min, *max) = (Some(from), Some(to));
        }
        self
    }

    /// 글자를 쳐서 넣는 칸인가. 아니면 칩으로 고른다.
    pub fn is_typed(&self) -> bool {
        matches!(self.kind, FieldKind::Text | FieldKind::Number { .. })
    }

    /// 늘 같은 고르기 칸(참거짓, 정해진 값)의 (값, 보이는 이름) 들. 다른 칸은 비어 있다.
    pub fn fixed_choices(&self) -> Vec<(Json, String)> {
        match &self.kind {
            FieldKind::Boolean => vec![(Json::Bool(true), "예".into()), (Json::Bool(false), "아니요".into())],
            FieldKind::Choice { choices } => choices.iter().map(|c| (Json::from(c.value.as_str()), c.name.clone())).collect(),
            _ => Vec::new(),
        }
    }

    /// 이 칸이 따르는 칸의 id. 그 칸이 바뀌면 이 칸의 값은 더 맞지 않는다.
    pub fn follows(&self) -> Option<&str> {
        match &self.kind {
            FieldKind::Point { source, .. } | FieldKind::Action { source } | FieldKind::Collection { source } => Some(source),
            FieldKind::ValueOf { point } => Some(point),
            FieldKind::Args { action } => Some(action),
            _ => None,
        }
    }

    /// 입력칸에 보일 글자.
    pub fn to_text(&self, value: Option<&Json>) -> String {
        match value {
            Some(Json::String(s)) => s.clone(),
            Some(Json::Null) | None => String::new(),
            Some(other) => other.to_string(),
        }
    }

    /// 입력칸에 적은 글자를 저장할 값으로. 숫자 칸이 비면 null, 아직 숫자가 아니면 None.
    pub fn parse(&self, text: &str) -> Option<Json> {
        let text = text.trim();
        match self.kind {
            FieldKind::Number { .. } if text.is_empty() => Some(Json::Null),
            FieldKind::Number { .. } => {
                let n = text.parse::<f64>().ok().filter(|n| n.is_finite())?;
                Some(if n.fract() == 0.0 && n.abs() < 1e15 { Json::from(n as i64) } else { Json::from(n) })
            }
            _ => Some(Json::from(text)),
        }
    }

    /// 넣어도 되는 값인지 본다. 안 되면 그 까닭.
    pub fn check(&self, value: &Json) -> Result<(), String> {
        let FieldKind::Number { min, max } = self.kind else { return Ok(()) };
        let Some(n) = value.as_f64() else { return Ok(()) };
        if min.is_none_or(|min| n >= min) && max.is_none_or(|max| n <= max) {
            return Ok(());
        }
        Err(match (min, max) {
            (Some(min), Some(max)) => format!("{}: {min} ~ {max} 사이로 적어 주세요", self.name),
            (Some(min), None) => format!("{}: {min} 이상으로 적어 주세요", self.name),
            (_, max) => format!("{}: {} 이하로 적어 주세요", self.name, max.unwrap_or_default()),
        })
    }
}

/// 카드의 설정이 데이터소스를 하나라도 가리키는가. [`SOURCE`] 말고 다른 이름의 데이터소스 칸도 본다.
pub fn is_bound(fields: &[Field], state: &Json) -> bool {
    let sources = fields.iter().filter(|f| matches!(f.kind, FieldKind::Source { .. })).map(|f| f.id.as_str());
    sources.chain([SOURCE]).any(|key| state.get(key).is_some())
}

/// 한 창에 같이 나오는 칸들이 서로 맞는지 본다: 같은 id 가 없고, 가리키는 칸이 있다. 틀린 곳을 돌려준다.
pub fn problems(fields: &[Field]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        if fields[..i].iter().any(|f| f.id == field.id) {
            out.push(format!("'{}' 칸이 두 개다", field.id));
        }
        let has = |id: &str, ok: fn(&FieldKind) -> bool| fields.iter().any(|f| f.id == id && ok(&f.kind));
        let leader: fn(&FieldKind) -> bool = match field.kind {
            FieldKind::ValueOf { .. } => |k| matches!(k, FieldKind::Point { .. }),
            FieldKind::Args { .. } => |k| matches!(k, FieldKind::Action { .. }),
            _ => |k| matches!(k, FieldKind::Source { .. }),
        };
        if let Some(id) = field.follows().filter(|s| !s.is_empty() && !has(s, leader)) {
            out.push(format!("'{}' 칸이 따르는 칸 '{id}' 가 없다", field.id));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn describes_itself_as_json() {
        let port = Field::number("port", "포트").range(0.0, 65535.0).hint("예: 5055");
        assert_eq!(serde_json::to_value(&port).unwrap(), json!({ "id": "port", "name": "포트", "kind": "number", "min": 0.0, "max": 65535.0, "hint": "예: 5055" }));
        let all = [
            port,
            Field::text("a", "A"),
            Field::boolean("b", "B"),
            Field::choice("c", "C", &[("sun", "일요일")]),
            Field::source("데이터소스", &["basics.todos"]),
            Field::point("point", "값", PointFilter::Writable),
            Field::action("action", "일"),
            Field::collection("list", "목록"),
            Field::item("item", "항목", "todos"),
            Field::value_of("value", "값", "point"),
            Field::args("args", "인자", "action"),
        ];
        let text = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Field>>(&text).unwrap(), all);
        assert_eq!(problems(&all), Vec::<String>::new());
    }

    #[test]
    fn finds_fields_that_do_not_fit_together() {
        let fields = [Field::text("a", "A"), Field::text("a", "A"), Field::point("p", "값", PointFilter::Any), Field::value_of("v", "값", "a")];
        assert_eq!(problems(&fields).len(), 3);
        assert!(problems(&[Field::own_point("p", "값", PointFilter::Any)]).is_empty(), "빈 source 는 자기 자신");
        let two = [Field::source("볼 곳", &[]), Field::source("시킬 곳", &[]).named("target"), Field::action("action", "일").of("target")];
        assert!(problems(&two).is_empty());
        assert_eq!(two[2].follows(), Some("target"));
    }

    #[test]
    fn a_card_is_bound_by_any_of_its_source_fields() {
        let fields = [Field::source("첫째", &[]), Field::source("둘째", &[]).named("source2"), Field::text("label", "이름")];
        assert!(is_bound(&fields, &json!({ "source": "ds1" })));
        assert!(is_bound(&fields, &json!({ "source2": "ds2", "label": "온도" })));
        assert!(!is_bound(&fields, &json!({ "label": "온도" })));
        // 칸을 적지 않은 위젯도 `source` 는 본다.
        assert!(is_bound(&[], &json!({ "source": "ds1" })) && !is_bound(&[], &Json::Null));
    }

    #[test]
    fn reads_typed_text() {
        let number = Field::number("n", "N");
        assert_eq!(number.parse(" 5 "), Some(json!(5)));
        assert_eq!(number.parse("2.5"), Some(json!(2.5)));
        assert_eq!(number.parse(""), Some(Json::Null));
        assert_eq!(number.parse("-"), None);
        assert_eq!(Field::text("t", "T").parse(" a b "), Some(json!("a b")));
        for value in [json!("글"), json!(5), json!(2.5)] {
            let field = if value.is_string() { Field::text("x", "X") } else { Field::number("x", "X") };
            assert_eq!(field.parse(&field.to_text(Some(&value))), Some(value));
        }
    }

    #[test]
    fn secrets_show_only_what_tells_them_apart() {
        assert_eq!(SecretShape::Password.shown(&json!("pw")), ["••••••••"]);
        assert_eq!(SecretShape::Headers.shown(&json!("Authorization: Bearer abc | X-Key: 1")), ["Authorization, X-Key ••••••••"]);
        assert_eq!(SecretShape::Headers.shown(&json!("abc")), ["••••••••"]);
        let addresses = json!(["https://me:pw@calendar.test/private-abc/basic.ics?key=1", "C:\\Users\\me\\cal.ics", "/home/me/team.ics"]);
        assert_eq!(SecretShape::Addresses.shown(&addresses), ["calendar.test", "cal.ics", "team.ics"]);
        for shape in [SecretShape::Password, SecretShape::Headers, SecretShape::Addresses] {
            assert!(shape.shown(&json!("")).is_empty() && shape.shown(&Json::Null).is_empty() && shape.shown(&json!([])).is_empty());
        }
    }

    #[test]
    fn checks_the_range() {
        let port = Field::number("port", "포트").range(0.0, 65535.0);
        assert!(port.check(&json!(65535)).is_ok() && port.check(&Json::Null).is_ok());
        assert_eq!(port.check(&json!(70000)), Err("포트: 0 ~ 65535 사이로 적어 주세요".into()));
        assert!(Field::number("n", "N").check(&json!(1e9)).is_ok());
    }
}
