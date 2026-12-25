//! 데이터소스가 내놓는 값(포인트)과 시킬 수 있는 일(액션), 항목 목록. C# 판 `Corathing.Contracts.Live` 를 옮겼다.
//!
//! - 포인트: 값 하나 (CPU 사용률, 변수 "조명" 등). 값마다 언제 읽었는지([`Reading`])가 붙는다.
//!   읽기에 실패하면 마지막으로 잘 읽은 값과 실패한 까닭이 함께 남는다.
//! - 연결 상태([`Link`]): 장치에 붙는 데이터소스마다 하나. 끊기면 그 데이터소스의 값은 모두 옛 값이다.
//! - 액션: 바꾸는 일은 모두 액션이다 (`set`, `toggle`, `refresh`, `run` …). 인자는 이름 → 값이고, 어떤 인자를 받는지는 [`Field`] 로 적는다.
//! - 항목 목록: 이름 붙은 설정 묶음 여러 개 (변수 목록, 할 일, 실행 앱). 필드 값은 글자로 주고받는다.
//!
//! 화면과 상관없는 부분이라 여기서 테스트한다.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::field::{Choice, Field, PointFilter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ValueKind {
    #[default]
    Number,
    Text,
    Boolean,
    /// 시각. 변수나 장치 포인트의 종류로는 고를 수 없고, 데이터소스가 직접 낸다 (목록도 같다).
    Time,
    List,
}

impl ValueKind {
    pub fn label(self) -> &'static str {
        match self {
            ValueKind::Number => "숫자",
            ValueKind::Text => "글자",
            ValueKind::Boolean => "참거짓",
            ValueKind::Time => "시각",
            ValueKind::List => "목록",
        }
    }

    /// "number", "숫자", "bool" … 를 읽는다. 사람이 적어 넣을 수 있는 세 종류만.
    pub fn parse(text: &str) -> Option<ValueKind> {
        match text.trim().to_lowercase().as_str() {
            "number" | "숫자" | "num" => Some(ValueKind::Number),
            "text" | "글자" | "string" => Some(ValueKind::Text),
            "boolean" | "bool" | "참거짓" => Some(ValueKind::Boolean),
            _ => None,
        }
    }
}

/// 한 시점의 값. JSON 으로는 종류를 같이 적는다: `{"kind":"time","value":1766448000}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum Value {
    /// 아직 없거나 해당 없음 (다음 일정이 없을 때 등). 오류가 아니다.
    Empty,
    Number(#[serde(deserialize_with = "number_or_nan")] f64),
    Text(String),
    Boolean(bool),
    /// UTC 초.
    Time(i64),
    List(Vec<Value>),
}

/// JSON 에는 숫자가 아닌 값(NaN)이 없어서 null 로 적힌다. 다시 읽을 때 되돌린다.
fn number_or_nan<'de, D: serde::Deserializer<'de>>(from: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(from)?.unwrap_or(f64::NAN))
}

impl Value {
    /// 값의 종류. 값이 없으면 None.
    pub fn kind(&self) -> Option<ValueKind> {
        match self {
            Value::Empty => None,
            Value::Number(_) => Some(ValueKind::Number),
            Value::Text(_) => Some(ValueKind::Text),
            Value::Boolean(_) => Some(ValueKind::Boolean),
            Value::Time(_) => Some(ValueKind::Time),
            Value::List(_) => Some(ValueKind::List),
        }
    }

    pub fn texts<S: Into<String>>(items: impl IntoIterator<Item = S>) -> Value {
        Value::List(items.into_iter().map(|s| Value::Text(s.into())).collect())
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
            Value::Empty => String::new(),
            Value::Time(t) => t.to_string(),
            Value::List(items) => items.iter().map(Value::to_arg).collect::<Vec<_>>().join(", "),
        }
    }

    /// 설정에 저장한 값을 읽는다. 객체는 글자로 둔다.
    pub fn from_json(json: &Json) -> Value {
        match json {
            Json::Null => Value::Empty,
            Json::Bool(b) => Value::Boolean(*b),
            Json::Number(n) => n.as_f64().map_or(Value::Empty, Value::Number),
            Json::String(s) => Value::Text(s.clone()),
            Json::Array(items) => Value::List(items.iter().map(Value::from_json).collect()),
            Json::Object(_) => Value::Text(json.to_string()),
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
            ValueKind::Time | ValueKind::List => Err(format!("{} 값은 적어 넣을 수 없어요", kind.label())),
        }
    }
}

fn trim_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

/// 포인트 하나의 설명.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointInfo {
    pub id: String,
    pub name: String,
    pub kind: ValueKind,
    /// "%", "B", "B/s", [`DURATION`] 은 보여 줄 때 맞게 바꾼다. 그 밖은 값 뒤에 붙인다.
    pub unit: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// `set` 액션으로 바꿀 수 있다.
    pub writable: bool,
    /// 넣을 수 있는 값이 정해져 있으면 그 목록 (OBS 장면 등). 비면 아무 값이나.
    pub choices: Vec<Choice>,
    /// 읽은 지 이만큼(초) 지나면 옛 값이다. 일정한 간격으로 묻는 값에 간격의 세 배쯤으로 둔다. None 이면 시간만으로는 낡지 않는다.
    pub fresh_for: Option<i64>,
    /// 켜거나 끄기 전에 본체가 물을 글 (참거짓 값만).
    pub confirm: Option<Confirm>,
}

/// 참거짓 값을 바꾸기 전에 물을 글.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirm {
    pub on: String,
    pub off: String,
}

impl PointInfo {
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: ValueKind) -> Self {
        PointInfo { id: id.into(), name: name.into(), kind, unit: None, min: None, max: None, writable: false, choices: Vec::new(), fresh_for: None, confirm: None }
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

    /// 켜기 전과 끄기 전에 물을 글을 정한다.
    pub fn confirm(mut self, on: &str, off: &str) -> Self {
        self.confirm = Some(Confirm { on: on.into(), off: off.into() });
        self
    }

    pub fn fresh_for(mut self, seconds: Option<u64>) -> Self {
        self.fresh_for = seconds.map(|s| s as i64);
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

/// 본체가 직접 하는 일. 데이터소스처럼 이 id 로 시킨다. 작업 공간에는 저장하지 않고 늘 하나 있다.
/// 위젯이 본체에 부탁하는 길도 이것이다: `live::invoke(cx, host::ID, host::COPY, &args(&[(host::TEXT, "글")]))`.
pub mod host {
    pub const ID: &str = "host";
    /// 알림을 띄운다. 인자: text.
    pub const NOTIFY: &str = "notify";
    /// 링크·파일·폴더를 연다. 인자: target.
    pub const OPEN: &str = "open";
    /// 프로그램을 켠다. 인자: app, args (큰따옴표로 묶으면 띄어쓰기가 있어도 하나).
    pub const RUN: &str = "run";
    /// 글을 클립보드에 복사한다. 인자: text.
    pub const COPY: &str = "copy";
    /// 본 창을 앞으로 가져온다. 트레이에 있으면 다시 보인다.
    pub const SHOW: &str = "show";
    /// 빠른 실행 바를 열거나 닫는다.
    pub const QUICK_BAR: &str = "quick_bar";
    /// 보드를 열고 본 창을 앞으로 가져온다. 인자: board (보드의 id).
    pub const BOARD: &str = "board";
    /// 카드를 하나 만든다. 인자: widget (위젯 key), board (비우면 지금 보드), title (비워도 된다).
    pub const ADD_CARD: &str = "add_card";

    /// 본체가 할 수 있는 일 모두.
    pub const ACTIONS: [&str; 8] = [OPEN, RUN, COPY, NOTIFY, SHOW, QUICK_BAR, BOARD, ADD_CARD];

    pub const TEXT: &str = "text";
    pub const TARGET: &str = "target";
    pub const APP: &str = "app";
    pub const ARGS: &str = "args";
    pub const WIDGET: &str = "widget";
    pub const TITLE: &str = "title";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionInfo {
    pub id: String,
    pub name: String,
    pub params: Vec<Field>,
    /// 있으면 하기 전에 본체가 이 글로 묻는다. `{item}` 자리에는 고른 항목의 이름이 들어간다.
    pub confirm: Option<String>,
}

impl ActionInfo {
    pub fn new(id: &str, name: &str, params: Vec<Field>) -> Self {
        ActionInfo { id: id.into(), name: name.into(), params, confirm: None }
    }

    pub fn confirm(mut self, question: &str) -> Self {
        self.confirm = Some(question.into());
        self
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

/// 할 일의 인자: 이름 → 값.
pub type Args = BTreeMap<String, Value>;

/// 글자로 된 필드들: 이름 → 글자. 항목을 고칠 때 쓴다.
pub type Texts = BTreeMap<String, String>;

/// 글자 인자 목록을 짧게 만든다: `args(&[("point", "lights")])`.
pub fn args(pairs: &[(&str, &str)]) -> Args {
    pairs.iter().map(|(k, v)| (k.to_string(), Value::Text(v.to_string()))).collect()
}

/// 설정에 저장한 인자(JSON 객체)를 읽는다. 비운 칸은 뺀다.
pub fn args_from_json(json: &Json) -> Args {
    let given = json.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null());
    given.map(|(k, v)| (k.clone(), Value::from_json(v))).collect()
}

/// 인자를 글자로. 항목의 필드는 글자로 주고받는다.
pub fn texts(args: &Args) -> Texts {
    args.iter().map(|(k, v)| (k.clone(), v.to_arg())).collect()
}

/// 항목 목록 하나의 설명.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub fields: BTreeMap<String, String>,
    /// 지금 적용된(켜진·끝난) 항목.
    pub active: bool,
}

/// 포인트의 마지막 읽기.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// 마지막으로 잘 읽은 값. 한 번도 읽지 못했으면 [`Value::Empty`].
    pub value: Value,
    /// 그 값을 읽은 때 (UTC 초).
    pub at: i64,
    /// 그 뒤로 읽지 못했으면 그 까닭.
    pub problem: Option<String>,
}

/// 장치와의 연결. 바꾸면 `connected`·`online`·`status` 포인트가 따라 바뀐다.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Link {
    /// 연결이라는 것이 없다 (변수, 할 일).
    #[default]
    None,
    Connecting { note: String },
    Up { note: String },
    Down { reason: String },
}

impl Link {
    /// 연결되지 않았으면 지금 상태 한 줄.
    pub fn trouble(&self) -> Option<&str> {
        match self {
            Link::None | Link::Up { .. } => None,
            Link::Connecting { note } => Some(note),
            Link::Down { reason } => Some(reason),
        }
    }
}

/// [`Link`] 에서 만들어 내는 포인트. 데이터소스가 설명을 내놓은 것만 채운다.
pub const CONNECTED: &str = "connected";
pub const ONLINE: &str = "online";
pub const STATUS: &str = "status";

/// 이력 한 칸. 읽지 못했거나 연결이 끊긴 자리는 NaN.
#[derive(Debug, Clone, Copy)]
struct Sample {
    at: i64,
    value: f64,
}

/// 데이터소스 하나의 지금 상태: 포인트·최근 값·이력·항목. 화면 쪽에서는 이걸 보고 그린다.
#[derive(Debug, Clone, Default)]
pub struct LiveState {
    points: Vec<PointInfo>,
    latest: HashMap<String, Reading>,
    history: HashMap<String, VecDeque<Sample>>,
    history_capacity: usize,
    collections: Vec<CollectionInfo>,
    items: HashMap<String, Vec<Item>>,
    link: Link,
    /// 알릴 것 한 줄 (잘못된 설정 등). 연결 상태는 [`LiveState::link`] 에 따로 있다.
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

    /// 고를 수 있는 값의 목록을 바꾼다.
    pub fn set_choices(&mut self, point: &str, choices: Vec<Choice>) {
        if let Some(info) = self.points.iter_mut().find(|p| p.id == point) {
            info.choices = choices;
        }
    }

    /// `now` 에 읽은 값을 낸다. 이력에도 쌓는다.
    pub fn publish(&mut self, point: &str, value: Value, now: i64) {
        self.push_sample(point, value.as_f64(), now);
        self.latest.insert(point.to_string(), Reading { value, at: now, problem: None });
    }

    /// 읽지 못했다. 전에 읽은 값은 옛 값으로 남는다.
    pub fn fail(&mut self, point: &str, problem: String, now: i64) {
        self.push_sample(point, f64::NAN, now);
        let reading = self.latest.entry(point.to_string()).or_insert(Reading { value: Value::Empty, at: now, problem: None });
        reading.problem = Some(problem);
    }

    fn push_sample(&mut self, point: &str, value: f64, at: i64) {
        let history = self.history.entry(point.to_string()).or_default();
        history.push_back(Sample { at, value });
        while history.len() > self.history_capacity.max(2) {
            history.pop_front();
        }
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    /// 연결 상태를 바꾸고 `connected`·`online`·`status` 포인트에도 낸다. 끊기면 그래프에 빈칸이 생긴다.
    pub fn set_link(&mut self, link: Link, now: i64) {
        let up = matches!(link, Link::Up { .. });
        let note = match &link {
            Link::None => String::new(),
            Link::Connecting { note } | Link::Up { note } => note.clone(),
            Link::Down { reason } => reason.clone(),
        };
        self.link = link;
        for (id, value) in [(CONNECTED, Value::Boolean(up)), (ONLINE, Value::Boolean(up)), (STATUS, Value::Text(note))] {
            if self.point(id).is_some() {
                self.publish(id, value, now);
            }
        }
        if !up {
            let broken: Vec<String> = self
                .history
                .iter()
                .filter(|(id, h)| !is_link_point(id) && h.back().is_some_and(|s| s.value.is_finite()))
                .map(|(id, _)| id.clone())
                .collect();
            for id in broken {
                self.push_sample(&id, f64::NAN, now);
            }
        }
    }

    pub fn reading(&self, point: &str) -> Option<&Reading> {
        self.latest.get(point)
    }

    /// 마지막으로 잘 읽은 값. 옛 값일 수 있다 ([`LiveState::stale_since`]).
    pub fn latest(&self, point: &str) -> Option<&Value> {
        self.latest.get(point).map(|r| &r.value)
    }

    /// 지금 값이 아니라 옛 값이면, 그 값을 읽은 때. 연결이 끊겼거나, 마지막 읽기가 실패했거나, 읽은 지 오래됐다.
    pub fn stale_since(&self, point: &str, now: i64) -> Option<i64> {
        let reading = self.latest.get(point).filter(|r| r.value != Value::Empty && !is_link_point(point))?;
        let old = || self.point(point).and_then(|p| p.fresh_for).is_some_and(|limit| now - reading.at > limit);
        (self.link.trouble().is_some() || reading.problem.is_some() || old()).then_some(reading.at)
    }

    /// 옛 값이 하나라도 있는가. 있으면 시간이 지나면서 화면의 "3분 전" 을 고쳐야 한다.
    pub fn any_stale(&self, now: i64) -> bool {
        self.points.iter().any(|p| self.stale_since(&p.id, now).is_some())
    }

    /// 그래프에 그릴 이력. 읽지 못한 동안은 그 길이만큼 NaN 으로 채운다.
    pub fn history(&self, point: &str) -> Vec<f64> {
        let Some(samples) = self.history.get(point) else { return Vec::new() };
        let mut steps: Vec<i64> =
            samples.iter().zip(samples.iter().skip(1)).filter(|(a, b)| a.value.is_finite() && b.value.is_finite()).map(|(a, b)| b.at - a.at).collect();
        steps.sort_unstable();
        let step = steps.get(steps.len() / 2).copied().unwrap_or(1).max(1);
        let mut out: Vec<f64> = Vec::with_capacity(samples.len());
        let mut last_good: Option<i64> = None;
        let mut blanks = 0;
        for sample in samples {
            if sample.value.is_finite() {
                if blanks > 0 && let Some(last) = last_good {
                    let missing = ((sample.at - last) / step - 1).clamp(0, self.history_capacity as i64) as usize;
                    out.extend(std::iter::repeat_n(f64::NAN, missing.saturating_sub(blanks)));
                }
                last_good = Some(sample.at);
                blanks = 0;
            } else {
                blanks += 1;
            }
            out.push(sample.value);
        }
        out.split_off(out.len().saturating_sub(self.history_capacity.max(2)))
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

fn is_link_point(id: &str) -> bool {
    [CONNECTED, ONLINE, STATUS].contains(&id)
}

/// 초 단위 숫자를 "01:02:03" 으로 보이는 단위. 방송 시간처럼 걸린 시간에 쓴다.
pub const DURATION: &str = "hms";

/// 값을 단위에 맞게 짧게 쓴다. 위젯마다 다르지 않게 한곳에 둔다. 시각은 `now` 와 시차 `offset`(초)으로 지역 시각을 쓴다.
pub fn format_at(value: Option<&Value>, unit: Option<&str>, decimals: Option<usize>, now: i64, offset: i32) -> String {
    match value {
        None | Some(Value::Empty) => "-".into(),
        Some(Value::Time(t)) => format_time(*t, now, offset),
        Some(Value::List(items)) if items.is_empty() => "-".into(),
        Some(Value::List(items)) => items.iter().map(|v| format_at(Some(v), unit, decimals, now, offset)).collect::<Vec<_>>().join(", "),
        Some(Value::Boolean(b)) => if *b { "켜짐" } else { "꺼짐" }.into(),
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Number(n)) => format_number(*n, unit, decimals),
    }
}

/// 오늘이면 "14:00", 아니면 "12월 25일 14:00".
fn format_time(at: i64, now: i64, offset: i32) -> String {
    let local = |t: i64| chrono::DateTime::from_timestamp(t + i64::from(offset), 0).map(|d| d.naive_utc()).unwrap_or_default();
    let (at, now) = (local(at), local(now));
    if at.date() == now.date() { at.format("%H:%M").to_string() } else { at.format("%-m월 %-d일 %H:%M").to_string() }
}

/// 지난 시간을 짧게: "방금 전", "3분 전", "2시간 전", "5일 전".
pub fn ago(seconds: i64) -> String {
    match seconds {
        ..60 => "방금 전".into(),
        60..3600 => format!("{}분 전", seconds / 60),
        3600..86_400 => format!("{}시간 전", seconds / 3600),
        _ => format!("{}일 전", seconds / 86_400),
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
        Some(DURATION) => {
            let s = n.max(0.0) as u64;
            format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        }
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
            s.publish("cpu", Value::Number(i as f64), i);
        }
        assert_eq!(s.history("cpu"), [2.0, 3.0, 4.0]);
        assert_eq!(s.latest("cpu"), Some(&Value::Number(4.0)));
        s.fail("cpu", "x".into(), 5);
        assert!(s.history("cpu").last().unwrap().is_nan());
        s.set_points(vec![]);
        assert!(s.latest("cpu").is_none());
    }

    fn device() -> LiveState {
        let mut s = LiveState::new();
        s.set_points(vec![
            PointInfo::new(CONNECTED, "연결됨", ValueKind::Boolean),
            PointInfo::new(STATUS, "상태", ValueKind::Text),
            PointInfo::new("temp", "온도", ValueKind::Number).fresh_for(Some(30)),
            PointInfo::new("name", "이름", ValueKind::Text),
        ]);
        s.set_link(Link::Up { note: "연결됨".into() }, 100);
        s.publish("temp", Value::Number(21.0), 100);
        s.publish("name", Value::Text("거실".into()), 100);
        s
    }

    #[test]
    fn values_get_old_when_the_link_is_lost() {
        let mut s = device();
        assert_eq!((s.stale_since("temp", 110), s.any_stale(110)), (None, false));
        s.set_link(Link::Down { reason: "끊김".into() }, 120);
        assert_eq!((s.stale_since("temp", 121), s.stale_since("name", 121)), (Some(100), Some(100)));
        assert_eq!(s.latest("temp"), Some(&Value::Number(21.0)), "옛 값은 지우지 않는다");
        // 연결 상태 자체는 지금 값이다.
        assert_eq!((s.stale_since(CONNECTED, 121), s.latest(CONNECTED)), (None, Some(&Value::Boolean(false))));
        assert_eq!(s.latest(STATUS), Some(&Value::Text("끊김".into())));
        assert_eq!(s.link().trouble(), Some("끊김"));
        s.set_link(Link::Up { note: String::new() }, 130);
        s.publish("temp", Value::Number(22.0), 130);
        assert_eq!(s.stale_since("temp", 131), None);
    }

    #[test]
    fn values_get_old_by_time_or_by_a_failed_read() {
        let mut s = device();
        assert_eq!((s.stale_since("temp", 130), s.stale_since("temp", 131)), (None, Some(100)));
        assert_eq!(s.stale_since("name", 9999), None, "낡는 시간을 정하지 않은 값");
        s.fail("name", "못 읽음".into(), 110);
        assert_eq!(s.stale_since("name", 110), Some(100));
        assert_eq!(s.reading("name").unwrap().problem.as_deref(), Some("못 읽음"));
        s.publish("name", Value::Text("거실".into()), 111);
        assert_eq!(s.stale_since("name", 111), None);
        // 한 번도 읽지 못한 것은 옛 값도 없다.
        s.fail("temp2", "못 읽음".into(), 110);
        assert_eq!((s.stale_since("temp2", 110), s.latest("temp2")), (None, Some(&Value::Empty)));
    }

    #[test]
    fn the_graph_leaves_a_gap_while_disconnected() {
        let mut s = device();
        s.publish("temp", Value::Number(22.0), 102);
        s.publish("temp", Value::Number(23.0), 104);
        s.set_link(Link::Down { reason: String::new() }, 105);
        s.set_link(Link::Connecting { note: String::new() }, 110);
        s.set_link(Link::Up { note: String::new() }, 111);
        s.publish("temp", Value::Number(24.0), 112);
        let shown: Vec<String> = s.history("temp").iter().map(f64::to_string).collect();
        assert_eq!(shown, ["21", "22", "23", "NaN", "NaN", "NaN", "24"], "2초 간격으로 세 번이 빠졌다");
    }

    #[test]
    fn shared_actions_describe_their_params() {
        assert_eq!(crate::field::problems(&ActionInfo::set("값 바꾸기").params), Vec::<String>::new());
        assert!(!ActionInfo::set("값 바꾸기").takes_one_value());
        assert!(ActionInfo::new("send", "보내기", vec![Field::text(actions::VALUE, "보낼 글자")]).takes_one_value());
    }

    #[test]
    fn arguments_keep_their_kind() {
        let args = args_from_json(&serde_json::json!({ "point": "lights", "value": true, "n": 3, "empty": null }));
        assert_eq!(args.get("value"), Some(&Value::Boolean(true)));
        assert_eq!(args.len(), 3);
        assert_eq!(texts(&args), [("n", "3"), ("point", "lights"), ("value", "true")].map(|(k, v)| (k.to_string(), v.to_string())).into());
    }

    #[test]
    fn formatting() {
        assert_eq!(format_number(42.4, Some("%"), None), "42%");
        assert_eq!(format_number(1536.0, Some("B"), None), "1.5 KB");
        assert_eq!(format_number(2048.0, Some("B/s"), None), "2.0 KB/s");
        assert_eq!(format_number(120.0, Some("ms"), None), "120 ms");
        assert_eq!(format_number(3.14159, None, None), "3.14");
        assert_eq!(format_number(3723.4, Some(DURATION), None), "01:02:03");
        let format = |value: Value| format_at(Some(&value), None, None, 0, 9 * 3600);
        assert_eq!(format(Value::Boolean(true)), "켜짐");
        assert_eq!(format(Value::Empty), "-");
        assert_eq!(format(Value::texts(["A", "B"])), "A, B");
        assert_eq!((format(Value::Time(3600)), format(Value::Time(20 * 3600))), ("10:00".into(), "1월 2일 05:00".into()));
        assert_eq!([0, 59, 60, 7200, 200_000].map(ago), ["방금 전", "방금 전", "1분 전", "2시간 전", "2일 전"]);
    }

    /// 데이터소스가 다른 프로세스나 WASM 에 있어도 같은 것을 주고받을 수 있어야 한다.
    #[test]
    fn values_and_descriptions_survive_json() {
        fn same<T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(value: T) {
            let text = serde_json::to_string(&value).unwrap();
            assert_eq!(serde_json::from_str::<T>(&text).unwrap(), value, "{text}");
        }
        let values = [Value::Empty, Value::Number(-2.5), Value::Text("3".into()), Value::Boolean(false), Value::Time(3), Value::List(vec![Value::Number(3.0), Value::Empty])];
        same(values.to_vec());
        assert_eq!(serde_json::to_value(Value::Time(3)).unwrap(), serde_json::json!({ "kind": "time", "value": 3 }));
        let nan = serde_json::to_string(&Value::Number(f64::NAN)).unwrap();
        assert!(matches!(serde_json::from_str(&nan).unwrap(), Value::Number(n) if n.is_nan()), "{nan}");

        let mut scene = PointInfo::new("scene", "장면", ValueKind::Text).unit("%").range(Some(0.0), None).writable().confirm("켤까요?", "끌까요?").fresh_for(Some(30));
        scene.choices = vec![Choice { value: "a".into(), name: "A".into() }];
        same(scene);
        same(ActionInfo::set("값 바꾸기").confirm("'{item}' 을 할까요?"));
        let fields = vec![Field::text("name", "이름"), Field::number("port", "포트").range(0.0, 9.0)];
        same(CollectionInfo { id: "p".into(), name: "프로필".into(), fields, item_actions: vec!["apply".into()], editable: true });
        same(Item { id: "p1".into(), title: "사무실".into(), subtitle: None, fields: [("name".to_string(), "사무실".to_string())].into(), active: true });
        same(Reading { value: Value::Number(1.0), at: 5, problem: Some("응답 없음".into()) });
        for link in [Link::None, Link::Connecting { note: "a".into() }, Link::Up { note: String::new() }, Link::Down { reason: "끊김".into() }] {
            same(link);
        }
    }
}
