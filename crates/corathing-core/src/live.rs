//! 데이터소스가 내놓는 값(포인트)과 시킬 수 있는 일(액션), 항목 목록. C# 판 `Corathing.Contracts.Live` 를 옮겼다.
//!
//! - 포인트: 값 하나 (CPU 사용률, 변수 "조명" 등). 값은 숫자·글자·참거짓 중 하나이고, 읽기에 실패하면 오류다.
//! - 액션: 바꾸는 일은 모두 액션이다 (`set`, `toggle`, `refresh`, `run` …). 인자는 이름 → 글자.
//! - 항목 목록: 이름 붙은 설정 묶음 여러 개 (변수 목록, 할 일, 실행 앱). 필드 값은 글자로 주고받는다.
//!
//! 화면과 상관없는 부분이라 여기서 테스트한다.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::field::{Field, PointFilter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ValueKind {
    #[default]
    Number,
    Text,
    Boolean,
}

impl ValueKind {
    pub fn label(self) -> &'static str {
        match self {
            ValueKind::Number => "숫자",
            ValueKind::Text => "글자",
            ValueKind::Boolean => "참거짓",
        }
    }

    /// "number", "숫자", "bool" … 를 읽는다.
    pub fn parse(text: &str) -> Option<ValueKind> {
        match text.trim().to_lowercase().as_str() {
            "number" | "숫자" | "num" => Some(ValueKind::Number),
            "text" | "글자" | "string" => Some(ValueKind::Text),
            "boolean" | "bool" | "참거짓" => Some(ValueKind::Boolean),
            _ => None,
        }
    }
}

/// 한 시점의 값.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
    Boolean(bool),
    /// 읽기에 실패했다.
    Error(String),
}

impl Value {
    pub fn is_good(&self) -> bool {
        !matches!(self, Value::Error(_))
    }

    /// 그래프용 숫자. 참=1, 거짓=0, 그 밖에는 NaN.
    pub fn as_f64(&self) -> f64 {
        match self {
            Value::Number(n) => *n,
            Value::Boolean(b) => f64::from(u8::from(*b)),
            _ => f64::NAN,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Boolean(b) => Some(*b),
            Value::Number(n) => Some(*n != 0.0),
            _ => None,
        }
    }

    /// 액션 인자로 넘길 글자.
    pub fn to_arg(&self) -> String {
        match self {
            Value::Number(n) => trim_number(*n),
            Value::Text(t) => t.clone(),
            Value::Boolean(b) => b.to_string(),
            Value::Error(e) => e.clone(),
        }
    }

    /// 글자를 알아서 해석한다. "42" → 숫자, "true" → 참거짓, 나머지는 글자.
    pub fn guess(text: &str) -> Value {
        let t = text.trim();
        if let Ok(n) = t.parse::<f64>()
            && n.is_finite()
        {
            return Value::Number(n);
        }
        match t {
            "true" => Value::Boolean(true),
            "false" => Value::Boolean(false),
            _ => Value::Text(t.to_string()),
        }
    }

    /// 글자를 정해진 종류로 해석한다. 참거짓은 true/false/on/off/1/0/yes/no, 숫자는 소수점 '.'.
    pub fn parse_as(kind: ValueKind, text: &str) -> Result<Value, String> {
        let t = text.trim();
        match kind {
            ValueKind::Boolean => match t.to_lowercase().as_str() {
                "true" | "on" | "1" | "yes" | "켬" => Ok(Value::Boolean(true)),
                "false" | "off" | "0" | "no" | "끔" | "" => Ok(Value::Boolean(false)),
                _ => Err(format!("'{t}' 는 참거짓이 아니에요")),
            },
            ValueKind::Number => match t.parse::<f64>() {
                Ok(n) if n.is_finite() => Ok(Value::Number(n)),
                _ if t.is_empty() => Ok(Value::Number(0.0)),
                _ => Err(format!("'{t}' 는 숫자가 아니에요")),
            },
            ValueKind::Text => Ok(Value::Text(t.to_string())),
        }
    }
}

fn trim_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

/// 포인트 하나의 설명.
#[derive(Debug, Clone, PartialEq)]
pub struct PointInfo {
    pub id: String,
    pub name: String,
    pub kind: ValueKind,
    /// "%", "B", "B/s", "ms" 는 보여 줄 때 맞게 줄인다. 그 밖은 값 뒤에 붙인다.
    pub unit: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// `set` 액션으로 바꿀 수 있다.
    pub writable: bool,
}

impl PointInfo {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: ValueKind) -> Self {
        PointInfo { id: id.into(), name: name.into(), kind, unit: None, min: None, max: None, writable: false }
    }

    pub fn unit(mut self, unit: &str) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn range(mut self, min: Option<f64>, max: Option<f64>) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    pub fn writable(mut self) -> Self {
        self.writable = true;
        self
    }
}

/// 여러 데이터소스가 같은 뜻으로 쓰는 액션 id 와 인자 이름.
pub mod actions {
    /// 지금 값을 다시 읽는다.
    pub const REFRESH: &str = "refresh";
    /// 쓸 수 있는 포인트 값을 바꾼다. 인자: point, value.
    pub const SET: &str = "set";
    /// 참거짓 포인트를 뒤집는다. 인자: point.
    pub const TOGGLE: &str = "toggle";
    /// 항목을 적용·실행한다. 인자: item.
    pub const APPLY: &str = "apply";
    pub const RUN: &str = "run";
    /// 새 항목. 인자: collection + 필드 id 들.
    pub const ADD: &str = "add";
    /// 항목 고치기. 인자: item + 바꿀 필드.
    pub const UPDATE: &str = "update";
    pub const REMOVE: &str = "remove";
    pub const DUPLICATE: &str = "duplicate";

    pub const POINT: &str = "point";
    pub const VALUE: &str = "value";
    pub const ITEM: &str = "item";
    pub const COLLECTION: &str = "collection";
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActionInfo {
    pub id: String,
    pub name: String,
    pub params: Vec<Field>,
}

impl ActionInfo {
    pub fn new(id: &str, name: &str, params: Vec<Field>) -> Self {
        ActionInfo { id: id.into(), name: name.into(), params }
    }

    /// `set`: 바꿀 값과 새 값을 받는다.
    pub fn set(name: &str) -> Self {
        let params = vec![Field::own_point(actions::POINT, "값", PointFilter::Writable), Field::value_of(actions::VALUE, "새 값", actions::POINT)];
        Self::new(actions::SET, name, params)
    }

    /// `toggle`: 뒤집을 참거짓 값을 받는다.
    pub fn toggle(name: &str) -> Self {
        Self::new(actions::TOGGLE, name, vec![Field::own_point(actions::POINT, "참거짓 값", PointFilter::Boolean)])
    }

    /// 값 하나(`value`)만 받는 일인가. 데이터소스 창이 입력칸 하나로 보여 준다.
    pub fn takes_one_value(&self) -> bool {
        matches!(self.params.as_slice(), [param] if param.id == actions::VALUE)
    }
}

/// 데이터소스 창이 새 항목을 더할 때 `name` 인자로 보내는 임시 이름. 데이터소스는 이 이름을 자기 기본 이름으로 바꿔도 된다.
pub const NEW_ITEM_NAME: &str = "새 항목";

pub type Args = BTreeMap<String, String>;

/// 인자 목록을 짧게 만든다: `args(&[("point", "lights")])`.
pub fn args(pairs: &[(&str, &str)]) -> Args {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionResult {
    pub ok: bool,
    pub message: Option<String>,
}

impl ActionResult {
    pub fn ok() -> Self {
        ActionResult { ok: true, message: None }
    }

    pub fn ok_with(message: impl Into<String>) -> Self {
        ActionResult { ok: true, message: Some(message.into()) }
    }

    pub fn fail(message: impl Into<String>) -> Self {
        ActionResult { ok: false, message: Some(message.into()) }
    }
}

/// 항목 목록 하나의 설명.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionInfo {
    pub id: String,
    pub name: String,
    /// 항목의 칸. 참거짓은 체크, 그 밖은 글자 입력. 값은 늘 글자다.
    pub fields: Vec<Field>,
    /// 항목 하나에 하는 액션 id. 첫 번째가 기본 동작 (예: run).
    pub item_actions: Vec<String>,
    /// add / update / remove 로 고칠 수 있다.
    pub editable: bool,
}

/// 항목 하나. 값은 필드 id → 글자.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub fields: BTreeMap<String, String>,
    /// 지금 적용된(켜진·끝난) 항목.
    pub active: bool,
}

/// 데이터소스 하나의 지금 상태: 포인트·최근 값·이력·항목. 화면 쪽에서는 이걸 보고 그린다.
#[derive(Debug, Clone, Default)]
pub struct LiveState {
    points: Vec<PointInfo>,
    latest: HashMap<String, Value>,
    history: HashMap<String, VecDeque<f64>>,
    history_capacity: usize,
    collections: Vec<CollectionInfo>,
    items: HashMap<String, Vec<Item>>,
    /// 데이터소스 자체의 상태 한 줄 (연결 안 됨 등).
    pub status: Option<String>,
}

impl LiveState {
    pub fn new() -> Self {
        LiveState { history_capacity: 60, ..Default::default() }
    }

    pub fn set_points(&mut self, points: Vec<PointInfo>) {
        let ids: Vec<&str> = points.iter().map(|p| p.id.as_str()).collect();
        self.latest.retain(|k, _| ids.contains(&k.as_str()));
        self.history.retain(|k, _| ids.contains(&k.as_str()));
        self.points = points;
    }

    pub fn points(&self) -> &[PointInfo] {
        &self.points
    }

    pub fn point(&self, id: &str) -> Option<&PointInfo> {
        self.points.iter().find(|p| p.id == id)
    }

    pub fn set_history_capacity(&mut self, capacity: usize) {
        self.history_capacity = capacity.clamp(2, 3600);
        for h in self.history.values_mut() {
            while h.len() > self.history_capacity {
                h.pop_front();
            }
        }
    }

    /// 새 값을 낸다. 숫자로 바꿀 수 있으면 이력에도 쌓는다.
    pub fn publish(&mut self, point: &str, value: Value) {
        let n = if value.is_good() { value.as_f64() } else { f64::NAN };
        let history = self.history.entry(point.to_string()).or_default();
        history.push_back(n);
        while history.len() > self.history_capacity.max(2) {
            history.pop_front();
        }
        self.latest.insert(point.to_string(), value);
    }

    pub fn latest(&self, point: &str) -> Option<&Value> {
        self.latest.get(point)
    }

    pub fn history(&self, point: &str) -> Vec<f64> {
        self.history.get(point).map(|h| h.iter().copied().collect()).unwrap_or_default()
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn set_collections(&mut self, collections: Vec<CollectionInfo>) {
        self.collections = collections;
    }

    pub fn collections(&self) -> &[CollectionInfo] {
        &self.collections
    }

    pub fn collection(&self, id: &str) -> Option<&CollectionInfo> {
        self.collections.iter().find(|c| c.id == id)
    }

    pub fn set_items(&mut self, collection: &str, items: Vec<Item>) {
        self.items.insert(collection.to_string(), items);
    }

    pub fn items(&self, collection: &str) -> &[Item] {
        self.items.get(collection).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// 값을 단위에 맞게 짧게 쓴다. 위젯마다 다르지 않게 한곳에 둔다.
pub fn format(value: Option<&Value>, unit: Option<&str>, decimals: Option<usize>) -> String {
    match value {
        None => "-".into(),
        Some(Value::Error(_)) => "!".into(),
        Some(Value::Boolean(b)) => if *b { "켜짐" } else { "꺼짐" }.into(),
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Number(n)) => format_number(*n, unit, decimals),
    }
}

pub fn format_number(n: f64, unit: Option<&str>, decimals: Option<usize>) -> String {
    if n.is_nan() {
        return "-".into();
    }
    let auto = |n: f64| if n.abs() >= 100.0 { 0 } else if n.abs() >= 10.0 { 1 } else { 2 };
    let num = |n: f64, d: usize| format!("{n:.d$}");
    match unit {
        Some("%") => format!("{}%", num(n, decimals.unwrap_or(0))),
        Some("B") => format_bytes(n, decimals),
        Some("B/s") => format!("{}/s", format_bytes(n, decimals)),
        None | Some("") => num(n, decimals.unwrap_or_else(|| if n.fract() == 0.0 { 0 } else { auto(n) })),
        Some(u) => format!("{} {u}", num(n, decimals.unwrap_or_else(|| if n.fract() == 0.0 { 0 } else { auto(n) }))),
    }
}

fn format_bytes(n: f64, decimals: Option<usize>) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = n;
    let mut i = 0;
    while v.abs() >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let d = decimals.unwrap_or(if i == 0 { 0 } else { 1 });
    format!("{v:.d$} {}", UNITS[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_as_follows_kind_rules() {
        assert_eq!(Value::parse_as(ValueKind::Boolean, " ON "), Ok(Value::Boolean(true)));
        assert_eq!(Value::parse_as(ValueKind::Boolean, "0"), Ok(Value::Boolean(false)));
        assert!(Value::parse_as(ValueKind::Boolean, "maybe").is_err());
        assert_eq!(Value::parse_as(ValueKind::Number, "21.5"), Ok(Value::Number(21.5)));
        assert!(Value::parse_as(ValueKind::Number, "abc").is_err());
        assert_eq!(Value::parse_as(ValueKind::Text, " hi "), Ok(Value::Text("hi".into())));
        assert_eq!(Value::guess("3"), Value::Number(3.0));
        assert_eq!(Value::guess("false"), Value::Boolean(false));
        assert_eq!(Value::Number(3.0).to_arg(), "3");
    }

    #[test]
    fn publish_keeps_bounded_history() {
        let mut s = LiveState::new();
        s.set_points(vec![PointInfo::new("cpu", "CPU", ValueKind::Number)]);
        s.set_history_capacity(3);
        for i in 0..5 {
            s.publish("cpu", Value::Number(i as f64));
        }
        assert_eq!(s.history("cpu"), [2.0, 3.0, 4.0]);
        assert_eq!(s.latest("cpu"), Some(&Value::Number(4.0)));
        s.publish("cpu", Value::Error("x".into()));
        assert!(s.history("cpu").last().unwrap().is_nan());
        s.set_points(vec![]);
        assert!(s.latest("cpu").is_none());
    }

    #[test]
    fn shared_actions_describe_their_params() {
        assert_eq!(crate::field::problems(&ActionInfo::set("값 바꾸기").params), Vec::<String>::new());
        assert!(!ActionInfo::set("값 바꾸기").takes_one_value());
        assert!(ActionInfo::new("send", "보내기", vec![Field::text(actions::VALUE, "보낼 글자")]).takes_one_value());
    }

    #[test]
    fn formatting() {
        assert_eq!(format_number(42.4, Some("%"), None), "42%");
        assert_eq!(format_number(1536.0, Some("B"), None), "1.5 KB");
        assert_eq!(format_number(2048.0, Some("B/s"), None), "2.0 KB/s");
        assert_eq!(format_number(120.0, Some("ms"), None), "120 ms");
        assert_eq!(format_number(3.14159, None, None), "3.14");
        assert_eq!(format(Some(&Value::Boolean(true)), None, None), "켜짐");
        assert_eq!(format(None, None, None), "-");
    }
}
