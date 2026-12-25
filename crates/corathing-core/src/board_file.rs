//! 보드 파일: 보드 하나를 적은 JSON. AI 에게 쓰게 하거나 다른 PC 로 옮길 때 쓴다.
//!
//! ```json
//! { "corathing_board": 1, "name": "공부방",
//!   "sources": { "room": { "kind": "basics.variables", "name": "공부방", "config": { … } } },
//!   "cards": [ { "widget": "basics.toggle", "rect": [0, 0, 240, 120], "state": { "source": "@room", "point": "lamp" } } ] }
//! ```
//!
//! - 데이터소스는 `"@이름"` 으로 가리킨다. 번호(`ds3`)는 만들 때 붙는다. 그냥 `@` 로 시작하는 글은 `@@` 로 적는다.
//! - 종류와 이름이 같은 데이터소스가 이미 있으면 그것을 쓰고, 그 설정은 바꾸지 않는다.
//! - 남이나 AI 가 쓴 파일이다. [`check`] 는 아무것도 띄우지 않고 틀린 곳을 모두 찾고, 실행하게 되는 것을 글자 그대로 모은다.
//! - 비밀 값은 받지 않는다.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value as Json};

use crate::board::{Board, Rect, WidgetPlacement};
use crate::datasource::Vetted;
use crate::field::{Field, FieldKind, SOURCE};
use crate::live::{ActionInfo, actions, host};

/// 파일 맨 위에 있는 표시. 값은 파일 모양의 버전이다.
pub const MARK: &str = "corathing_board";
pub const VERSION: u64 = 1;

const MAX_BYTES: usize = 1 << 20;
const MAX_CARDS: usize = 200;
const MAX_SOURCES: usize = 50;
/// 카드를 놓을 수 있는 가장 먼 자리 (px).
const MAX_PLACE: f64 = 20_000.0;
const MAX_SNAP: u32 = 200;

/// 앱에 있는 위젯이나 데이터소스의 종류 하나.
#[derive(Debug, Clone, Default)]
pub struct Kind {
    pub name: String,
    /// 무엇인지 한 줄로. 위젯에는 없다.
    pub description: String,
    pub version: u32,
    pub fields: Vec<Field>,
    /// 새로 만들 때의 상태나 설정.
    pub default: Json,
    /// 값을 채운 예. 모르는 칸을 가려내는 데도 쓴다.
    pub example: Json,
    /// 새 카드의 크기. 데이터소스에는 없다.
    pub size: (u32, u32),
}

/// 앱에 있는 종류들. 플러그인을 아는 쪽이 만든다.
pub trait Catalog {
    fn widgets(&self) -> Vec<String>;
    fn sources(&self) -> Vec<String>;
    fn widget(&self, key: &str) -> Option<Kind>;
    fn source(&self, key: &str) -> Option<Kind>;
    /// `from` 버전의 카드 상태를 지금 모양으로.
    fn upgrade_state(&self, widget: &str, from: u32, state: Json) -> Result<Json, String>;
    /// `from` 버전의 설정을 지금 모양으로.
    fn upgrade_config(&self, source: &str, from: u32, config: Json) -> Result<Json, String>;
    /// 데이터소스를 띄우지 않고 설정을 살핀다. 틀린 곳은 설정 안의 자리부터 적는다 (`variables[1].id: 까닭`).
    fn vet(&self, source: &str, config: Json) -> Result<Vetted, Vec<String>>;
    /// 이 종류의 데이터소스가 할 수 있는 일. 목록에 항목을 더하고 고치는 일은 띄워야 알 수 있어서 빠진다.
    fn actions(&self, source: &str) -> Vec<ActionInfo>;
    /// 이 상태의 카드가 켜거나 여는 것.
    fn runs(&self, widget: &str, state: &Json) -> Vec<String>;
}

/// 이미 있는 데이터소스.
#[derive(Debug, Clone, Default)]
pub struct Existing {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub points: Vec<String>,
    /// 할 수 있는 일. 모르면 None.
    pub actions: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewSource {
    pub key: String,
    pub kind: String,
    /// 종류의 보이는 이름.
    pub kind_name: String,
    pub name: String,
    pub version: u32,
    /// 다른 데이터소스를 아직 `@이름` 으로 가리킨다.
    pub config: Json,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reused {
    pub key: String,
    pub id: String,
    pub kind_name: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewCard {
    pub widget: String,
    pub widget_name: String,
    pub title: Option<String>,
    pub rect: Option<Rect>,
    pub size: (u32, u32),
    pub version: u32,
    pub locked: bool,
    pub hidden: bool,
    pub group: Option<u32>,
    /// 데이터소스를 아직 `@이름` 으로 가리킨다.
    pub state: Json,
}

/// 파일대로 만들면 생기는 것.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub name: String,
    /// 놓을 때 맞출 간격 (px).
    pub snap: Option<u32>,
    pub sources: Vec<NewSource>,
    pub reused: Vec<Reused>,
    pub cards: Vec<NewCard>,
    /// 프로그램을 켜거나 파일을 여는 것. 글자 그대로다.
    pub runs: Vec<String>,
    /// 만들 수는 있지만 알아 둘 것.
    pub notes: Vec<String>,
}

/// 파일을 읽어서 만들 것을 정한다. 하나라도 틀리면 틀린 곳을 모두 돌려준다. `existing` 에는 본체([`host::ID`])도 넣는다.
pub fn check(text: &str, catalog: &dyn Catalog, existing: &[Existing]) -> Result<Plan, Vec<String>> {
    let file = read(text).map_err(|problem| vec![problem])?;
    let mut check = Check { catalog, existing, known: BTreeMap::new(), named: BTreeSet::new(), problems: Vec::new(), plan: Plan::default() };
    check.file(&file);
    if check.problems.is_empty() { Ok(check.plan) } else { Err(check.problems) }
}

/// AI 의 답을 통째로 복사하면 앞뒤에 ``` 줄이 붙는다. 그 안의 것만 읽는다.
fn read(text: &str) -> Result<Map<String, Json>, String> {
    if text.len() > MAX_BYTES {
        return Err("파일이 너무 커요 (1MB 까지)".into());
    }
    let text = text.trim_start_matches('\u{feff}').trim();
    let inside = match (text.find("```"), text.find('{'), text.rfind('}')) {
        (Some(fence), Some(from), Some(to)) if fence < from && from < to => &text[from..=to],
        _ => text,
    };
    if !inside.starts_with('{') {
        return Err(format!("보드 파일이 아니에요. {{ \"{MARK}\": {VERSION}, … }} 모양이어야 해요"));
    }
    let file: Map<String, Json> = serde_json::from_str(inside).map_err(|e| format!("JSON 으로 읽을 수 없어요 ({}번째 줄, {}번째 글자): {e}", e.line(), e.column()))?;
    match file.get(MARK).map(Json::as_u64) {
        Some(Some(VERSION)) => Ok(file),
        Some(Some(newer)) if newer > VERSION => Err("더 새 버전의 Corathing 이 만든 파일이에요".into()),
        _ => Err(format!("보드 파일이 아니에요. 맨 위에 \"{MARK}\": {VERSION} 이 있어야 해요")),
    }
}

/// `@이름` 이 가리키는 것에서 고를 수 있는 값.
enum Known {
    New { points: Vec<String>, more: bool },
    /// [`Check::existing`] 의 몇 번째.
    Old(usize),
    /// 틀린 데이터소스. 이미 알렸으므로 이것을 가리키는 곳은 더 보지 않는다.
    Wrong,
}

struct Check<'a> {
    catalog: &'a dyn Catalog,
    existing: &'a [Existing],
    known: BTreeMap<String, Known>,
    /// 파일에 적힌 (종류, 이름). 같은 것이 두 번 있으면 안 된다.
    named: BTreeSet<(String, String)>,
    problems: Vec<String>,
    plan: Plan,
}

impl Check<'_> {
    fn wrong(&mut self, path: &str, problem: impl std::fmt::Display) {
        self.problems.push(format!("{path}: {problem}"));
    }

    fn note(&mut self, path: &str, note: impl std::fmt::Display) {
        self.plan.notes.push(format!("{path}: {note}"));
    }

    fn file(&mut self, file: &Map<String, Json>) {
        self.only(file, "", &[MARK, "name", "snap", "sources", "cards"]);
        self.plan.name = self.text(file, "", "name").unwrap_or_else(|| "새 보드".into());
        self.plan.snap = self.count(file, "", "snap", MAX_SNAP);
        match file.get("sources") {
            None | Some(Json::Null) => {}
            Some(Json::Object(sources)) if sources.len() > MAX_SOURCES => self.wrong("sources", format!("너무 많아요 ({MAX_SOURCES}개까지)")),
            Some(Json::Object(sources)) => {
                // 서로 가리킬 수 있어서 이름부터 모두 안다.
                for key in sources.keys() {
                    self.known.insert(key.clone(), Known::Wrong);
                }
                for (key, source) in sources {
                    if let Some(known) = self.source(key, source) {
                        self.known.insert(key.clone(), known);
                    }
                }
                for i in 0..self.plan.sources.len() {
                    let (path, who) = (format!("sources.{}.config", self.plan.sources[i].key), self.plan.sources[i].name.clone());
                    let mut config = std::mem::take(&mut self.plan.sources[i].config);
                    self.look_inside(&path, &mut config, &[], &who);
                    self.plan.sources[i].config = config;
                }
            }
            Some(_) => self.wrong("sources", "{ \"이름\": { \"kind\": … } } 모양이어야 해요"),
        }
        match file.get("cards") {
            Some(Json::Array(cards)) if cards.len() > MAX_CARDS => self.wrong("cards", format!("너무 많아요 ({MAX_CARDS}장까지)")),
            Some(Json::Array(cards)) => cards.iter().enumerate().for_each(|(i, card)| self.card(&format!("cards[{i}]"), card)),
            _ => self.wrong("cards", "카드의 목록이 있어야 해요"),
        }
    }

    /// 틀렸으면 None.
    fn source(&mut self, key: &str, source: &Json) -> Option<Known> {
        let path = &format!("sources.{key}");
        let before = self.problems.len();
        if !plain_key(key) {
            self.wrong(path, "이름은 영문자·숫자·_ - 로만 적어 주세요");
        }
        let Some(source) = self.object(path, source) else { return None };
        self.only(source, path, &["kind", "name", "version", "config"]);
        let kind = self.needed(source, path, "kind")?;
        let Some(found) = self.catalog.source(&kind) else {
            self.wrong(&format!("{path}.kind"), format!("'{kind}' 종류가 없어요. 있는 것: {}", or_none(&self.catalog.sources())));
            return None;
        };
        let name = self.text(source, path, "name").unwrap_or_else(|| found.name.clone());
        if !self.named.insert((kind.clone(), name.clone())) {
            self.wrong(path, format!("종류와 이름('{name}')이 같은 데이터소스가 파일에 또 있어요"));
        }
        if let Some(at) = self.existing.iter().position(|e| e.kind == kind && e.name == name) {
            let old = &self.existing[at];
            self.plan.reused.push(Reused { key: key.into(), id: old.id.clone(), kind_name: found.name, name });
            return (self.problems.len() == before).then_some(Known::Old(at));
        }
        let config_path = &format!("{path}.config");
        let version = self.version(source, path, found.version);
        let config = match source.get("config") {
            None | Some(Json::Null) => found.default.clone(),
            Some(config @ Json::Object(_)) => match self.catalog.upgrade_config(&kind, version, config.clone()) {
                Ok(config) => config,
                Err(problem) => {
                    self.wrong(config_path, problem);
                    return None;
                }
            },
            Some(_) => {
                self.wrong(config_path, "{ … } 모양이어야 해요");
                return None;
            }
        };
        let config = self.settings(config_path, config, &found);
        let vetted = match self.catalog.vet(&kind, config) {
            Ok(vetted) => vetted,
            Err(problems) => {
                self.problems.extend(problems.into_iter().map(|p| format!("{config_path}.{p}")));
                return None;
            }
        };
        self.plan.runs.extend(vetted.runs.iter().map(|run| format!("{name}: {run}")));
        self.plan.notes.extend(vetted.notes.iter().map(|note| format!("{config_path}.{note}")));
        self.plan.sources.push(NewSource { key: key.into(), kind, kind_name: found.name, name, version: found.version, config: vetted.config });
        (self.problems.len() == before).then_some(Known::New { points: vetted.points, more: vetted.more_points })
    }

    fn card(&mut self, path: &str, card: &Json) {
        let Some(card) = self.object(path, card) else { return };
        self.only(card, path, &["widget", "rect", "title", "locked", "hidden", "group", "version", "state"]);
        let title = self.text(card, path, "title");
        let rect = card.get("rect").filter(|r| !r.is_null()).and_then(|rect| {
            let rect = place(rect);
            if rect.is_none() {
                self.wrong(&format!("{path}.rect"), format!("[왼쪽, 위, 너비, 높이] 를 0 ~ {MAX_PLACE} 사이의 숫자로 적어 주세요"));
            }
            rect
        });
        let (locked, hidden, group) = (self.flag(card, path, "locked"), self.flag(card, path, "hidden"), self.count(card, path, "group", u32::MAX));
        let Some(widget) = self.needed(card, path, "widget") else { return };
        let Some(found) = self.catalog.widget(&widget) else {
            return self.wrong(&format!("{path}.widget"), format!("'{widget}' 위젯이 없어요. 있는 것: {}", or_none(&self.catalog.widgets())));
        };
        let state_path = &format!("{path}.state");
        let version = self.version(card, path, found.version);
        let state = match card.get("state") {
            None | Some(Json::Null) => Ok(found.default.clone()),
            Some(state @ Json::Object(_)) => self.catalog.upgrade_state(&widget, version, state.clone()),
            Some(_) => Err("{ … } 모양이어야 해요".into()),
        };
        let state = match state {
            Ok(state) => state,
            Err(problem) => return self.wrong(state_path, problem),
        };
        let mut state = self.settings(state_path, state, &found);
        let who = title.clone().unwrap_or_else(|| found.name.clone());
        self.look_inside(state_path, &mut state, &found.fields, &who);
        self.plan.runs.extend(self.catalog.runs(&widget, &state).into_iter().map(|run| format!("{who}: {run}")));
        self.plan.cards.push(NewCard { widget, widget_name: found.name, title, rect, size: found.size, version: found.version, locked, hidden, group, state });
    }

    /// 카드의 상태나 데이터소스의 설정에서 칸마다 값의 모양을 보고, 빠진 칸을 새로 만들 때의 값으로 채운다.
    fn settings(&mut self, path: &str, given: Json, kind: &Kind) -> Json {
        let Json::Object(mut given) = given else { return given };
        for field in &kind.fields {
            let path = format!("{path}.{}", field.id);
            if matches!(field.kind, FieldKind::Secret { .. }) {
                if given.remove(&field.id).is_some_and(|v| !is_blank(&v)) {
                    self.note(&path, "비밀 값은 파일에서 넣지 않아요. 만든 뒤에 데이터소스 창에서 적어 주세요");
                }
            } else if let Some(problem) = given.get(&field.id).and_then(|value| mismatch(field, value)) {
                self.wrong(&path, problem);
            }
        }
        if let Json::Object(example) = &kind.example {
            let known = |key: &str| example.contains_key(key) || kind.default.get(key).is_some() || kind.fields.iter().any(|f| f.id == key);
            for key in given.keys().filter(|key| !known(key)) {
                self.note(&format!("{path}.{key}"), "모르는 칸이라 쓰이지 않을 수 있어요");
            }
        }
        // 카드는 적지 않은 칸을 스스로 정한다 (이름은 값의 이름을 쓴다). 고르기 칸만 처음 값을 적어 둬야 설정 창에 제대로 보인다.
        let filled = |key: &str| match kind.fields.iter().find(|f| f.id == key).map(|f| &f.kind) {
            Some(FieldKind::Secret { .. }) => false,
            Some(FieldKind::Boolean | FieldKind::Choice { .. }) => true,
            _ => kind.size == (0, 0),
        };
        for (key, value) in kind.default.as_object().into_iter().flatten() {
            if !given.contains_key(key) && filled(key) {
                given.insert(key.clone(), value.clone());
            }
        }
        Json::Object(given)
    }

    /// 데이터소스를 가리키는 곳을 모두 본다. `fields` 는 이 객체의 칸들이고, 안쪽 객체(계산의 쓸 값, 규칙)에는 없다.
    /// `who` 는 이것을 들고 있는 카드나 데이터소스의 이름.
    fn look_inside(&mut self, path: &str, json: &mut Json, fields: &[Field], who: &str) {
        match json {
            Json::Array(items) => {
                for (i, item) in items.iter_mut().enumerate() {
                    self.look_inside(&format!("{path}[{i}]"), item, &[], who);
                }
            }
            Json::Object(object) => {
                self.pointers(path, object, fields, who);
                for (key, value) in object.iter_mut().filter(|(_, v)| v.is_object() || v.is_array()) {
                    self.look_inside(&format!("{path}.{key}"), value, &[], who);
                }
            }
            _ => {}
        }
    }

    fn pointers(&mut self, path: &str, object: &mut Map<String, Json>, fields: &[Field], who: &str) {
        let texts: BTreeMap<String, String> = object.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str().filter(|s| !s.is_empty())?.to_string()))).collect();
        let get = |key: &str| texts.get(key).map(String::as_str);
        for (key, kinds) in source_keys(object, fields) {
            if let Some(source) = get(key) {
                self.pointer(&format!("{path}.{key}"), source, kinds);
            }
        }
        let by_field = fields.iter().filter_map(|f| match &f.kind {
            FieldKind::Point { source, .. } => Some((source.as_str(), f.id.as_str())),
            _ => None,
        });
        let points: Vec<(&str, &str)> = if fields.is_empty() { vec![(SOURCE, "point")] } else { by_field.collect() };
        for (leader, key) in points {
            if let (Some(source), Some(point)) = (get(leader), get(key)) {
                self.point(&format!("{path}.{key}"), source, point);
            }
        }
        // 규칙은 `target` 에 시키고, 버튼은 `source` 에 시킨다.
        if let (Some(source), Some(action)) = (get(TARGET).filter(|_| object.contains_key("action") && fields.is_empty()).or(get(SOURCE)), get("action")) {
            self.action(path, source, action, object.get_mut("args"), who);
        }
    }

    fn pointer(&mut self, path: &str, source: &str, kinds: &[String]) {
        if source == host::ID {
            return;
        }
        let Some(key) = source.strip_prefix('@') else {
            return self.wrong(path, format!("데이터소스는 \"@이름\" 으로 적어 주세요 (지금: \"{source}\")"));
        };
        let kind = match self.known.get(key) {
            None => {
                let all: Vec<&str> = self.known.keys().map(String::as_str).collect();
                return self.wrong(path, format!("sources 에 '{key}' 가 없어요. 있는 것: {}", or_none(&all)));
            }
            Some(Known::Old(at)) => Some(self.existing[*at].kind.clone()),
            Some(_) => self.plan.sources.iter().find(|s| s.key == key).map(|s| s.kind.clone()),
        };
        if let Some(kind) = kind.filter(|kind| !kinds.is_empty() && !kinds.contains(kind)) {
            self.wrong(path, format!("'{kind}' 는 여기에 쓸 수 없어요. 쓸 수 있는 종류: {}", kinds.join(", ")));
        }
    }

    fn point(&mut self, path: &str, source: &str, point: &str) {
        let (points, sure) = match source.strip_prefix('@').and_then(|key| self.known.get(key)) {
            Some(Known::New { points, more }) => (points, !more),
            Some(Known::Old(at)) => (&self.existing[*at].points, false),
            _ => return,
        };
        if points.iter().any(|p| p == point) {
            return;
        }
        let all: Vec<&str> = points.iter().map(String::as_str).take(20).collect();
        let text = format!("'{point}' 값이 없어요. 있는 것: {}", or_none(&all));
        if sure {
            self.wrong(path, text);
        } else {
            // 연결한 뒤에 생기는 값일 수 있다.
            self.note(path, format!("지금은 {text}"));
        }
    }

    fn action(&mut self, path: &str, source: &str, action: &str, args: Option<&mut Json>, who: &str) {
        let key = source.strip_prefix('@');
        let (known, sure) = match key.and_then(|key| self.known.get(key)) {
            Some(Known::Old(at)) => (self.existing[*at].actions.clone(), false),
            Some(Known::New { .. }) => {
                let kind = self.plan.sources.iter().find(|s| Some(s.key.as_str()) == key).map(|s| s.kind.as_str()).unwrap_or_default();
                let own = self.catalog.actions(kind).into_iter().map(|a| a.id);
                (Some(own.chain([actions::ADD, actions::UPDATE, actions::REMOVE].map(String::from)).collect()), false)
            }
            None if source == host::ID => (self.existing.iter().find(|e| e.id == host::ID).and_then(|e| e.actions.clone()), true),
            _ => (None, false),
        };
        if let Some(actions) = known.filter(|known| !known.iter().any(|a| a == action)) {
            let all: Vec<&str> = actions.iter().map(String::as_str).collect();
            let (path, text) = (format!("{path}.action"), format!("'{action}' 라는 일이 없어요. 있는 것: {}", or_none(&all)));
            return if sure { self.wrong(&path, text) } else { self.note(&path, text) };
        }
        let Some(args) = args.filter(|_| source == host::ID).and_then(Json::as_object_mut) else { return };
        let get = |name: &str| args.get(name).and_then(Json::as_str).unwrap_or("").trim().to_string();
        match action {
            host::RUN => self.plan.runs.push(format!("{who}: 켜요: {} {}", get(host::APP), get(host::ARGS)).trim_end().to_string()),
            host::OPEN => self.plan.runs.push(format!("{who}: 열어요: {}", get(host::TARGET))),
            // 보드의 번호는 이 앱의 것이라 다른 파일에서는 엉뚱한 보드를 가리킨다.
            _ if !get(host::BOARD).is_empty() => {
                args.remove(host::BOARD);
                self.note(&format!("{path}.args.{}", host::BOARD), "보드 번호는 옮길 수 없어서 비워 뒀어요. 만든 뒤에 골라 주세요");
            }
            _ => {}
        }
    }

    fn object<'j>(&mut self, path: &str, json: &'j Json) -> Option<&'j Map<String, Json>> {
        let object = json.as_object();
        if object.is_none() {
            self.wrong(path, "{ … } 모양이어야 해요");
        }
        object
    }

    /// 다른 칸이 있으면 틀린 것이다. 이름을 잘못 적은 것이 조용히 빠지지 않게 한다.
    fn only(&mut self, object: &Map<String, Json>, path: &str, keys: &[&str]) {
        for key in object.keys().filter(|k| !keys.contains(&k.as_str())) {
            self.wrong(&join(path, key), format!("모르는 칸이에요. 쓸 수 있는 칸: {}", keys.join(", ")));
        }
    }

    /// 글자 칸. 비었으면 None.
    fn text(&mut self, object: &Map<String, Json>, path: &str, key: &str) -> Option<String> {
        match object.get(key) {
            None | Some(Json::Null) => None,
            Some(Json::String(s)) => Some(s.trim()).filter(|s| !s.is_empty()).map(String::from),
            Some(_) => {
                self.wrong(&join(path, key), "글자로 적어 주세요");
                None
            }
        }
    }

    fn flag(&mut self, object: &Map<String, Json>, path: &str, key: &str) -> bool {
        let given = object.get(key).filter(|v| !v.is_null());
        if given.is_some_and(|v| !v.is_boolean()) {
            self.wrong(&join(path, key), "true 나 false 로 적어 주세요");
        }
        given.and_then(Json::as_bool).unwrap_or_default()
    }

    /// 1 이상의 숫자 칸. 없으면 None.
    fn count(&mut self, object: &Map<String, Json>, path: &str, key: &str, most: u32) -> Option<u32> {
        let given = object.get(key).filter(|v| !v.is_null())?;
        let count = given.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| (1..=most).contains(n));
        if count.is_none() {
            self.wrong(&join(path, key), "1 이상의 알맞은 숫자로 적거나 빼 주세요");
        }
        count
    }

    fn needed(&mut self, object: &Map<String, Json>, path: &str, key: &str) -> Option<String> {
        let before = self.problems.len();
        let text = self.text(object, path, key);
        if text.is_none() && self.problems.len() == before {
            self.wrong(&join(path, key), "꼭 있어야 해요");
        }
        text
    }

    /// 상태나 설정의 모양 버전. 적지 않으면 지금 것으로 본다.
    fn version(&mut self, object: &Map<String, Json>, path: &str, now: u32) -> u32 {
        self.count(object, path, "version", u32::MAX).unwrap_or(now)
    }
}

impl Plan {
    /// 만들 보드. `ids` 는 파일의 이름 → 데이터소스 번호. 자리를 적지 않은 카드는 `area` 너비 안의 빈자리에 놓는다.
    pub fn board(&self, ids: &BTreeMap<String, String>, area: u32, gap: u32) -> Board {
        let mut board = Board::empty(self.name.clone());
        board.snap = self.snap.unwrap_or(board.snap);
        let place = |card: &NewCard, rect: Rect| {
            let placed = WidgetPlacement::new(&card.widget, rect.normalized(1), resolve(&card.state, ids));
            WidgetPlacement { title: card.title.clone(), version: card.version, locked: card.locked, hidden: card.hidden, group: card.group, ..placed }
        };
        board.widgets = self.cards.iter().filter_map(|card| Some(place(card, card.rect?))).collect();
        for card in self.cards.iter().filter(|c| c.rect.is_none()) {
            let rect = board.free_rect(card.size.0, card.size.1, area.max(card.size.0), gap);
            board.widgets.push(place(card, rect));
        }
        board
    }
}

/// `@이름` 을 데이터소스 번호로 바꾼다. `@@` 로 시작하는 글은 `@` 하나를 뗀다.
pub fn resolve(json: &Json, ids: &BTreeMap<String, String>) -> Json {
    match json {
        Json::String(s) => match s.strip_prefix('@') {
            Some(rest) if rest.starts_with('@') => rest.into(),
            Some(key) => ids.get(key).unwrap_or(s).as_str().into(),
            None => json.clone(),
        },
        Json::Array(items) => items.iter().map(|v| resolve(v, ids)).collect(),
        Json::Object(fields) => Json::Object(fields.iter().map(|(k, v)| (k.clone(), resolve(v, ids))).collect()),
        other => other.clone(),
    }
}

const TARGET: &str = "target";

/// 이 객체에서 데이터소스를 가리키는 칸들과 받는 종류.
/// 칸(`fields`)으로 알려 주지 않은 곳은 옆에 값이나 일이 적혀 있을 때만 데이터소스로 본다. 링크의 `target` 처럼 다른 뜻일 수 있다.
pub(crate) fn source_keys<'f>(object: &Map<String, Json>, fields: &'f [Field]) -> Vec<(&'f str, &'f [String])> {
    let by_field = fields.iter().filter_map(|f| match &f.kind {
        FieldKind::Source { kinds } => Some((f.id.as_str(), kinds.as_slice())),
        _ => None,
    });
    let mut keys: Vec<(&str, &[String])> = by_field.collect();
    for (key, beside) in [(SOURCE, &["point", "action"][..]), (TARGET, &["action"][..])] {
        if keys.iter().all(|(k, _)| *k != key) && beside.iter().any(|b| object.contains_key(*b)) {
            keys.push((key, &[]));
        }
    }
    keys
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() { key.into() } else { format!("{path}.{key}") }
}

fn plain_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

fn or_none<S: AsRef<str>>(names: &[S]) -> String {
    if names.is_empty() {
        return "없음".into();
    }
    names.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", ")
}

fn is_blank(value: &Json) -> bool {
    match value {
        Json::Null => true,
        Json::String(s) => s.is_empty(),
        Json::Array(items) => items.is_empty(),
        _ => false,
    }
}

fn place(rect: &Json) -> Option<Rect> {
    let numbers: Vec<f64> = rect.as_array()?.iter().map(Json::as_f64).collect::<Option<_>>()?;
    let [x, y, width, height] = numbers[..] else { return None };
    numbers.iter().all(|n| (0.0..=MAX_PLACE).contains(n)).then(|| Rect::new(x as i32, y as i32, width as u32, height as u32))
}

/// 칸에 맞지 않는 값이면 그 까닭. 비어 있는 것(null)은 고르지 않은 것이다.
fn mismatch(field: &Field, value: &Json) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let want = match &field.kind {
        FieldKind::Number { .. } if value.is_number() => return field.check(value).err(),
        FieldKind::Number { .. } => "따옴표 없이 숫자로 적어 주세요",
        FieldKind::Boolean if !value.is_boolean() => "true 나 false 로 적어 주세요",
        FieldKind::Args { .. } if !value.is_object() => "{ \"이름\": 값 } 모양이어야 해요",
        FieldKind::Choice { choices } if !choices.iter().any(|c| value.as_str() == Some(&c.value)) => {
            let all: Vec<&str> = choices.iter().map(|c| c.value.as_str()).collect();
            return Some(format!("{} 중에서 골라 주세요", all.join(", ")));
        }
        FieldKind::Text | FieldKind::Source { .. } | FieldKind::Point { .. } | FieldKind::Action { .. } | FieldKind::Collection { .. } | FieldKind::Item { .. }
            if !value.is_string() =>
        {
            "글자로 적어 주세요"
        }
        _ => return None,
    };
    Some(want.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::PointFilter;
    use serde_json::json;

    /// 값 타일 `t.value` 와, 설정의 `points` 가 그대로 값이 되는 데이터소스 `t.points`.
    struct Fake;

    impl Catalog for Fake {
        fn widgets(&self) -> Vec<String> {
            vec!["t.value".into(), "t.button".into()]
        }
        fn sources(&self) -> Vec<String> {
            vec!["t.points".into()]
        }
        fn widget(&self, key: &str) -> Option<Kind> {
            let fields = match key {
                "t.value" => vec![Field::source("볼 곳", &["t.points"]), Field::point("point", "값", PointFilter::Any), Field::number("limit", "기준").range(0.0, 10.0), Field::choice_of("look", "모양", &["a", "b"])],
                "t.button" => vec![Field::source("시킬 곳", &[]), Field::action("action", "일"), Field::args("args", "인자", "action")],
                _ => return None,
            };
            Some(Kind { name: key.into(), version: 2, fields, default: json!({ "look": "a", "name": "새 카드" }), example: json!({ "note": "" }), size: (200, 100), ..Default::default() })
        }
        fn source(&self, key: &str) -> Option<Kind> {
            let fields = vec![Field::secret("password", "비밀번호")];
            (key == "t.points").then(|| Kind { name: "값들".into(), version: 1, fields, default: json!({ "points": [], "password": "" }), ..Default::default() })
        }
        fn upgrade_state(&self, _: &str, from: u32, mut state: Json) -> Result<Json, String> {
            if from == 1 {
                state["note"] = "옮김".into();
            }
            (from <= 2).then_some(state).ok_or("더 새 버전".into())
        }
        fn upgrade_config(&self, _: &str, _: u32, config: Json) -> Result<Json, String> {
            Ok(config)
        }
        fn vet(&self, _: &str, config: Json) -> Result<Vetted, Vec<String>> {
            let points: Vec<String> = config["points"].as_array().into_iter().flatten().filter_map(|p| Some(p.as_str()?.to_string())).collect();
            Ok(Vetted::new(config).points(points))
        }
        fn actions(&self, _: &str) -> Vec<ActionInfo> {
            vec![ActionInfo::new("set", "바꾸기", vec![])]
        }
        fn runs(&self, _: &str, _: &Json) -> Vec<String> {
            Vec::new()
        }
    }

    fn here() -> Vec<Existing> {
        let host = Existing { id: host::ID.into(), kind: "host".into(), name: "앱".into(), actions: Some([host::RUN, host::OPEN, host::BOARD].map(String::from).into()), ..Default::default() };
        vec![host, Existing { id: "ds7".into(), kind: "t.points".into(), name: "있던 것".into(), points: vec!["old".into()], actions: Some(Vec::new()) }]
    }

    fn file(sources: Json, cards: Json) -> Json {
        json!({ "corathing_board": 1, "name": "시험", "sources": sources, "cards": cards })
    }

    fn checked(file: &Json) -> Result<Plan, Vec<String>> {
        check(&file.to_string(), &Fake, &here())
    }

    #[test]
    fn a_file_becomes_a_board() {
        let plan = checked(&file(
            json!({ "a": { "kind": "t.points", "name": "새것", "config": { "points": ["x"], "password": "1234" } }, "b": { "kind": "t.points", "name": "있던 것", "config": { "points": ["다른 설정"] } } }),
            json!([
                { "widget": "t.value", "title": "하나", "rect": [10, 20, 300, 150], "state": { "source": "@a", "point": "x", "look": "b" } },
                { "widget": "t.value", "version": 1, "state": { "source": "@b", "point": "new", "note": "@@a", "limit": null } },
                { "widget": "t.button" },
            ]),
        ))
        .unwrap();
        assert_eq!((plan.sources.len(), plan.reused[0].id.as_str()), (1, "ds7"));
        assert_eq!(plan.sources[0].config, json!({ "points": ["x"] }), "비밀 값은 빠진다");
        assert_eq!(plan.notes.len(), 2, "비밀 값과, 있던 데이터소스에 지금 없는 값: {:?}", plan.notes);

        let ids = BTreeMap::from([("a".to_string(), "ds8".to_string()), ("b".to_string(), "ds7".to_string())]);
        let board = plan.board(&ids, 1000, 16);
        assert_eq!((board.name.as_str(), board.widgets.len()), ("시험", 3));
        let states: Vec<&Json> = board.widgets.iter().map(|w| &w.state).collect();
        assert_eq!(states[0], &json!({ "source": "ds8", "point": "x", "look": "b" }));
        assert_eq!(states[1], &json!({ "source": "ds7", "point": "new", "look": "a", "note": "옮김", "limit": null }));
        assert_eq!((board.widgets[0].rect, board.widgets[0].title.as_deref()), (Rect::new(10, 20, 300, 150), Some("하나")));
        assert!(!board.widgets[1].rect.overlaps(&board.widgets[0].rect) && !board.widgets[2].rect.overlaps(&board.widgets[1].rect));
        assert_eq!(resolve(&json!(["@@a", "@a", "@z"]), &ids), json!(["@a", "ds8", "@z"]));
    }

    #[test]
    fn every_wrong_place_is_told_at_once() {
        let wrong = checked(&json!({
            "corathing_board": 1, "title": "x",
            "sources": { "a": { "kind": "t.points", "config": { "points": ["x"] } }, "c": { "name": "종류 없음" }, "나": { "kind": "없음" } },
            "cards": [
                { "widget": "t.value", "position": [0, 0], "rect": [0, 0, 100], "state": { "source": "@a", "point": "y", "limit": "3", "look": "c" } },
                { "widget": "t.valeu" },
                { "widget": "t.value", "state": { "source": "@q", "limit": 11 } },
                { "widget": "t.value", "state": { "source": "ds7" } },
                { "widget": "t.value", "state": { "source": "@나", "point": "?" } },
                { "widget": "t.button", "state": { "source": "host", "action": "fly" } },
                { "widget": "t.value", "version": 9, "state": {} },
            ],
        }))
        .unwrap_err();
        let places: Vec<&str> = wrong.iter().map(|p| p.split(": ").next().unwrap()).collect();
        let expected = [
            "title", "sources.c.kind", "sources.나", "sources.나.kind", "cards[0].position", "cards[0].rect", "cards[0].state.limit", "cards[0].state.look", "cards[0].state.point",
            "cards[1].widget", "cards[2].state.limit", "cards[2].state.source", "cards[3].state.source", "cards[5].state.action", "cards[6].state",
        ];
        assert_eq!(places, expected, "{wrong:#?}");
    }

    #[test]
    fn what_it_runs_is_shown_word_for_word_and_board_numbers_are_dropped() {
        let button = |action: &str, args: Json| json!({ "widget": "t.button", "title": "버튼", "state": { "source": "host", "action": action, "args": args } });
        let plan = checked(&file(json!({}), json!([button("run", json!({ "app": "cmd.exe", "args": "/c del *" })), button("open", json!({ "target": "C:\\\\a.exe" })), button("board", json!({ "board": "b2" }))]))).unwrap();
        assert_eq!(plan.runs, ["버튼: 켜요: cmd.exe /c del *", "버튼: 열어요: C:\\\\a.exe"]);
        assert_eq!((plan.cards[2].state["args"].clone(), plan.notes.len()), (json!({}), 1));
        // 새 데이터소스가 할 수 있는 일은 띄워 봐야 다 알 수 있어서 막지 않고 알린다.
        let press = |action: &str| json!({ "widget": "t.button", "state": { "source": "@a", "action": action } });
        let plan = checked(&file(json!({ "a": { "kind": "t.points" } }), json!([press("set"), press("add"), press("fly")]))).unwrap();
        assert!(plan.notes.len() == 1 && plan.notes[0].starts_with("cards[2].state.action"), "{:?}", plan.notes);
    }

    #[test]
    fn only_board_files_are_read() {
        let good = file(json!({}), json!([])).to_string();
        assert!(check(&format!("여기 있어요.\n```json\n{good}\n```\n열어 보세요."), &Fake, &[]).is_ok());
        assert!(check(&format!("\u{feff}{good}\n"), &Fake, &[]).is_ok());
        for (text, why) in [("안녕", "보드 파일이 아니에요"), ("{ \"a\": 1 }", "보드 파일이 아니에요"), ("{ \"corathing_board\": 2 }", "더 새 버전"), ("{ \"corathing_board\": 1, }", "1번째 줄"), ("", "보드 파일이 아니에요")] {
            let problems = check(text, &Fake, &[]).unwrap_err();
            assert!(problems.len() == 1 && problems[0].contains(why), "{text}: {problems:?}");
        }
        assert!(check(&" ".repeat(MAX_BYTES + 1), &Fake, &[]).unwrap_err()[0].contains("너무 커요"));
    }
}
