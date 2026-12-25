//! 보드를 [보드 파일](crate::board_file)로 적고, AI 가 보드 파일을 쓸 수 있게 설명을 만든다.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{Map, Value as Json, json};

use crate::board::Board;
use crate::board_file::{Catalog, Existing, Kind, MARK, VERSION, source_keys};
use crate::datasource::{DataSourceDef, SOURCE_PREFIX};
use crate::field::{Field, FieldKind};
use crate::ids;
use crate::live::{ActionInfo, host};

/// 파일의 글과, 그대로 옮기지 못한 것.
pub struct Exported {
    pub text: String,
    pub notes: Vec<String>,
}

/// 보드와 그 보드가 쓰는 데이터소스를 적는다. 비밀 값은 빼고, 없는 플러그인의 카드도 뺀다.
pub fn export(board: &Board, sources: &[DataSourceDef], catalog: &dyn Catalog) -> Exported {
    let mut out = Export { sources, catalog, keys: BTreeMap::new(), waiting: Vec::new(), notes: Vec::new() };
    let cards: Vec<Json> = board
        .widgets
        .iter()
        .filter_map(|w| {
            let Some(kind) = catalog.widget(&w.widget) else {
                out.notes.push(format!("'{}' 위젯은 플러그인이 없어서 뺐어요", w.widget));
                return None;
            };
            let mut card = json!({ "widget": w.widget, "rect": [w.rect.x.max(0), w.rect.y.max(0), w.rect.width, w.rect.height] });
            for (key, value) in [("title", w.title.as_deref().map(Json::from)), ("locked", w.locked.then_some(true.into())), ("hidden", w.hidden.then_some(true.into())), ("group", w.group.map(Json::from))] {
                if let Some(value) = value {
                    card[key] = value;
                }
            }
            let mut state = escaped(&w.state);
            out.name_sources(&mut state, &kind.fields);
            if state.is_object() {
                card["version"] = w.version.into();
                card["state"] = state;
            }
            Some(card)
        })
        .collect();
    let mut written = Map::new();
    while let Some((key, def)) = out.waiting.pop() {
        let fields = catalog.source(&def.kind).map(|k| k.fields).unwrap_or_default();
        let mut config = escaped(&def.config);
        if let Some(config) = config.as_object_mut() {
            config.retain(|key, _| !fields.iter().any(|f| f.id == *key && matches!(f.kind, FieldKind::Secret { .. })));
        }
        out.name_sources(&mut config, &[]);
        let mut source = json!({ "kind": def.kind, "name": def.name });
        if config.is_object() {
            source["version"] = def.version.into();
            source["config"] = config;
        }
        written.insert(key, source);
    }
    let mut file = json!({ MARK: VERSION, "name": board.name });
    if board.snap > 1 {
        file["snap"] = board.snap.into();
    }
    file["sources"] = Json::Object(written);
    file["cards"] = cards.into();
    Exported { text: format!("{file:#}\n"), notes: out.notes }
}

struct Export<'a> {
    sources: &'a [DataSourceDef],
    catalog: &'a dyn Catalog,
    /// 데이터소스 번호 → 파일 안의 이름.
    keys: BTreeMap<String, String>,
    /// 이름을 붙였지만 아직 적지 않은 것.
    waiting: Vec<(String, &'a DataSourceDef)>,
    notes: Vec<String>,
}

impl Export<'_> {
    /// 데이터소스를 가리키는 번호를 모두 `@이름` 으로 바꾼다.
    fn name_sources(&mut self, json: &mut Json, fields: &[Field]) {
        match json {
            Json::Array(items) => items.iter_mut().for_each(|item| self.name_sources(item, &[])),
            Json::Object(object) => {
                for (key, _) in source_keys(object, fields) {
                    if let Some(Json::String(source)) = object.get_mut(key)
                        && ids::number(SOURCE_PREFIX, source).is_some()
                    {
                        *source = self.key(source);
                    }
                }
                object.values_mut().for_each(|value| self.name_sources(value, &[]));
            }
            _ => {}
        }
    }

    /// 없는 데이터소스면 빈 글자.
    fn key(&mut self, id: &str) -> String {
        if let Some(key) = self.keys.get(id) {
            return format!("@{key}");
        }
        let Some(def) = self.sources.iter().find(|d| d.id == id && self.catalog.source(&d.kind).is_some()) else {
            let note = "지워졌거나 플러그인이 없는 데이터소스는 비워 뒀어요".to_string();
            if !self.notes.contains(&note) {
                self.notes.push(note);
            }
            return String::new();
        };
        // `basics.http_device` → `http_device`, 또 있으면 `http_device2`.
        let base: String = def.kind.rsplit('.').next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let base = if base.is_empty() { "source".to_string() } else { base };
        let taken = |key: &String| self.keys.values().any(|k| k == key);
        let key = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}{n}"))).find(|key| !taken(key)).expect("안 쓴 이름이 있다");
        self.keys.insert(id.into(), key.clone());
        self.waiting.push((key.clone(), def));
        format!("@{key}")
    }
}

/// `@` 로 시작하는 보통 글에 `@` 를 하나 더 붙인다.
fn escaped(json: &Json) -> Json {
    match json {
        Json::String(s) if s.starts_with('@') => format!("@{s}").into(),
        Json::Array(items) => items.iter().map(escaped).collect(),
        Json::Object(fields) => Json::Object(fields.iter().map(|(k, v)| (k.clone(), escaped(v))).collect()),
        other => other.clone(),
    }
}

/// AI 대화에 붙일 설명: 파일의 모양, 쓸 수 있는 위젯과 데이터소스, 지금 있는 데이터소스의 이름과 값의 id.
/// 주소, 설정, 지금 값은 넣지 않는다. `example` 은 파일의 예.
pub fn guide(catalog: &dyn Catalog, existing: &[Existing], example: &str) -> String {
    let mut out = format!(
        "Corathing 대시보드의 보드 파일(JSON)을 써 줘. 원하는 보드는 맨 아래에 적었어. JSON 하나만 코드 블록으로 답하고, 아래에 없는 위젯·데이터소스·칸은 지어내지 마.

# 모양

```json
{example}
```

- \"{MARK}\": {VERSION} 은 꼭 있어야 해.
- sources: 이 보드가 쓰는 데이터소스. 이름(영문자·숫자·_)을 붙이고, 카드와 다른 데이터소스는 \"@이름\" 으로 가리켜.
- cards: rect 는 [왼쪽, 위, 너비, 높이] px. 겹치지 않게 16px 씩 띄우고 너비 1150 안에 놓아 줘. rect 를 빼면 앱이 빈자리에 놓아.
- state 와 config 에서 적지 않은 칸은 기본값을 써. 숫자와 참거짓은 따옴표 없이 적어. 단, 변수의 value 와 규칙의 value 는 글자야.
- point 는 그 데이터소스에 있는 값의 id 여야 해.
- `@` 로 시작하는 보통 글은 `@@` 로 적어.
- 비밀번호나 토큰은 적지 마. 앱에서 따로 적어.
"
    );
    out.push_str("\n# 위젯\n");
    for key in catalog.widgets() {
        if let Some(kind) = catalog.widget(&key) {
            let _ = write!(out, "\n## {key} — {} ({}×{})\n", kind.name, kind.size.0, kind.size.1);
            describe(&mut out, "state", &kind);
        }
    }
    out.push_str("\n# 데이터소스\n");
    for key in catalog.sources() {
        if let Some(kind) = catalog.source(&key) {
            let _ = write!(out, "\n## {key} — {}\n{}\n", kind.name, kind.description);
            describe(&mut out, "config", &kind);
            let points = catalog.vet(&key, kind.example.clone()).map(|v| v.points).unwrap_or_default();
            if !points.is_empty() {
                let _ = writeln!(out, "이 예의 값(point): {}", points.join(", "));
            }
            let actions: Vec<String> = catalog.actions(&key).iter().map(shown_action).collect();
            if !actions.is_empty() {
                let _ = writeln!(out, "일(action): {}", actions.join(", "));
            }
        }
    }
    let _ = write!(
        out,
        "\n# 앱이 하는 일\n\n버튼과 규칙은 데이터소스 자리에 \"{}\" 를 적으면 앱에 시킬 수 있어. action 과 args:\n{}",
        host::ID,
        [
            (host::NOTIFY, "알림 띄우기", "{ \"text\": \"…\" }"),
            (host::OPEN, "링크·파일·폴더 열기", "{ \"target\": \"https://…\" }"),
            (host::RUN, "앱 켜기", "{ \"app\": \"notepad.exe\", \"args\": \"\" }"),
            (host::COPY, "글 복사", "{ \"text\": \"…\" }"),
            (host::SHOW, "본 창 보이기", "{}"),
            (host::QUICK_BAR, "빠른 실행 바 열기", "{}"),
        ]
        .map(|(id, name, args)| format!("- {id}: {name} {args}\n"))
        .concat()
    );
    let mine: Vec<&Existing> = existing.iter().filter(|e| e.id != host::ID).collect();
    if !mine.is_empty() {
        out.push_str("\n# 지금 앱에 있는 데이터소스\n\nsources 에 kind 와 name 을 똑같이 적고 config 를 빼면 이것을 그대로 써.\n");
        for source in mine {
            let points = if source.points.is_empty() { "아직 모름".to_string() } else { source.points.join(", ") };
            let _ = writeln!(out, "- {{ \"kind\": {}, \"name\": {} }} 값: {points}", json!(source.kind), json!(source.name));
        }
    }
    out.push_str("\n# 원하는 보드\n\n");
    out
}

/// `set { point, value }` 처럼 인자의 이름까지.
fn shown_action(action: &ActionInfo) -> String {
    let args: Vec<&str> = action.params.iter().map(|f| f.id.as_str()).collect();
    if args.is_empty() { action.id.clone() } else { format!("{} {{ {} }}", action.id, args.join(", ")) }
}

/// 칸들과 예.
fn describe(out: &mut String, holder: &str, kind: &Kind) {
    for field in &kind.fields {
        let shape = match &field.kind {
            FieldKind::Text | FieldKind::Collection { .. } | FieldKind::Item { .. } => "글자".to_string(),
            FieldKind::Number { min: Some(min), max: Some(max) } => format!("숫자 {min}~{max}"),
            FieldKind::Number { .. } => "숫자".into(),
            FieldKind::Boolean => "true/false".into(),
            FieldKind::Secret { .. } => continue,
            FieldKind::Choice { choices } => choices.iter().map(|c| c.value.as_str()).collect::<Vec<_>>().join("/"),
            FieldKind::Source { kinds } if kinds.is_empty() => "\"@이름\"".into(),
            FieldKind::Source { kinds } => format!("\"@이름\" ({} 만)", kinds.join(", ")),
            FieldKind::Point { .. } => "값의 id".into(),
            FieldKind::Action { .. } => "일의 id".into(),
            FieldKind::ValueOf { .. } => "넣을 값".into(),
            FieldKind::Args { .. } => "{ 이름: 값 }".into(),
        };
        let _ = writeln!(out, "- {}: {} ({shape})", field.id, field.name);
    }
    if !kind.example.is_null() {
        let _ = writeln!(out, "{holder} 예: {}", kind.example);
    }
}
