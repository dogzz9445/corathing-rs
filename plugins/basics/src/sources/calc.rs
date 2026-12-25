//! 계산 데이터소스: 다른 데이터소스의 값을 골라 식으로 잇는다. 식의 규칙은 `corathing_core::formula` 에 있다.
//!
//! - "쓸 값": 식에서 부를 이름과, 어느 데이터소스의 어느 값인지. 이름을 바꾸면 식에 적힌 것도 따라 바뀐다.
//! - "계산": 식 하나가 포인트 하나가 된다. 식에 나온 값이 하나라도 지금 값이 아니면(끊김, 읽기 실패) 결과도 옛 값이 된다.
//! - 식에 나온 값을 하나라도 다시 읽으면 결과가 그대로여도 다시 낸다. 그래서 그래프에 읽은 때마다 점이 찍힌다.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use corathing_sdk::corathing_core::formula::{self, Formula, valid_name};
use corathing_sdk::corathing_core::ids;
use corathing_sdk::corathing_runtime::{Cx, Inputs, PointRef, Reply, Source};
use corathing_sdk::live::{Args, CollectionInfo, DataSourceFactory, Vetted, Item, PointInfo, Texts, Value, ValueKind, actions, texts};
use corathing_sdk::{Field, PointFilter};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::common::{arg, first_config, new_item_fields, next_config, strict_config, unless, wrong_ids};

const INPUTS: &str = "inputs";
const RESULTS: &str = "results";

pub struct CalcFactory;

impl DataSourceFactory for CalcFactory {
    fn key(&self) -> &'static str {
        "basics.calc"
    }
    fn display_name(&self) -> &'static str {
        "계산"
    }
    fn description(&self) -> &'static str {
        "다른 데이터소스의 값을 골라 식으로 이어요. 예: (a + b) / 2, 온도 > 28"
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(CalcConfig::default()).unwrap_or_default()
    }
    fn config_fields(&self) -> Vec<Field> {
        vec![Field::number("history", "그래프에 남길 개수").hint("2 ~ 1000")]
    }
    fn example(&self) -> Json {
        serde_json::json!({
            "history": 60,
            "inputs": [{ "id": "used", "source": "@pc", "point": "memory.used" }, { "id": "total", "source": "@pc", "point": "memory.total" }],
            "results": [{ "id": "free", "name": "남은 메모리", "formula": "total - used", "unit": "B" }, { "id": "low", "name": "메모리 부족", "formula": "used / total > 0.9" }],
        })
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (config, vetted) = strict_config::<CalcConfig>(config)?;
        let mut problems = wrong_ids(INPUTS, config.inputs.iter().map(|i| i.id.as_str()));
        problems.extend(wrong_ids(RESULTS, config.results.iter().map(|r| r.id.as_str())));
        for (i, result) in config.results.iter().enumerate() {
            match Formula::parse(&result.formula) {
                Err(problem) => problems.push(format!("{RESULTS}[{i}].formula: {problem}")),
                Ok(formula) => {
                    let missing = formula.names().into_iter().filter(|name| config.inputs.iter().all(|input| input.id != *name)).map(String::from);
                    problems.extend(missing.map(|name| format!("{RESULTS}[{i}].formula: inputs 에 '{name}' 가 없어요")));
                }
            }
        }
        unless(problems, vetted.points(config.results.into_iter().map(|r| r.id)))
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(CalcSource::new(first_config(config)))
    }
}

fn default_history() -> usize {
    60
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct CalcConfig {
    #[serde(default = "default_history")]
    history: usize,
    #[serde(default)]
    inputs: Vec<Input>,
    #[serde(default)]
    results: Vec<Calculation>,
}

impl Default for CalcConfig {
    fn default() -> Self {
        CalcConfig { history: default_history(), inputs: Vec::new(), results: Vec::new() }
    }
}

/// 식에서 쓸 값 하나. 아직 고르지 않았으면 `source` 나 `point` 가 비어 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Input {
    /// 식에서 부르는 이름.
    id: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    point: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Calculation {
    /// 포인트 id. 위젯이 이것으로 찾는다.
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    formula: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    unit: String,
}

impl Input {
    fn picked(&self) -> Option<PointRef> {
        (!self.source.is_empty() && !self.point.is_empty()).then(|| PointRef::new(&self.source, &self.point))
    }

    fn apply(&mut self, fields: &Texts) {
        if let Some(source) = fields.get("source").filter(|s| **s != self.source) {
            self.source = source.clone();
            self.point.clear();
        }
        if let Some(point) = fields.get("point") {
            self.point = point.clone();
        }
    }
}

impl Calculation {
    fn shown(&self) -> &str {
        if self.name.is_empty() { &self.id } else { &self.name }
    }

    fn apply(&mut self, fields: &Texts) {
        for (key, slot) in [("name", &mut self.name), ("formula", &mut self.formula), ("unit", &mut self.unit)] {
            if let Some(text) = fields.get(key) {
                *slot = text.trim().to_string();
            }
        }
    }
}

/// 지켜보는 값 하나의 마지막 모습.
struct Known {
    /// 읽은 때.
    at: Option<i64>,
    /// 지금 믿을 수 있는 값이거나, 아닌 까닭.
    value: Result<Value, String>,
    /// 끊기거나 읽지 못했어도 남아 있는 값의 종류.
    kind: Option<ValueKind>,
    /// 옛 값이면 그 값을 읽은 때.
    stale_since: Option<i64>,
}

impl Known {
    fn of(point: &PointRef, inputs: &Inputs) -> Self {
        let reading = inputs.reading(point);
        let stale_since = inputs.stale_since(point);
        let value = match reading {
            None => Err("아직 읽지 못했거나 없어진 값이에요".to_string()),
            Some(reading) => match &reading.problem {
                Some(problem) => Err(problem.clone()),
                None if stale_since.is_some() => Err("지금 값이 아니에요".into()),
                None => Ok(reading.value.clone()),
            },
        };
        Known { at: reading.map(|r| r.at), value, kind: reading.and_then(|r| r.value.kind()), stale_since }
    }
}

struct CalcSource {
    config: CalcConfig,
    /// 런타임이 알려 준 값들. 새로 고른 값은 곧 알려 주므로 그때까지 없다.
    known: BTreeMap<PointRef, Known>,
    /// 계산마다 마지막으로 나온 종류.
    kinds: HashMap<String, ValueKind>,
}

/// 계산 하나의 결과.
enum Outcome {
    /// 새로 고른 값을 기다린다.
    Soon,
    /// 식이나 고른 값이 잘못됐다. 고쳐야 한다.
    Wrong(String),
    Value(Value),
    /// 쓰는 값이 지금 값이 아니거나 계산할 수 없다. 옛 값이면 그 값을 읽은 때.
    Failed(String, Option<i64>),
}

impl CalcSource {
    fn new(config: CalcConfig) -> Self {
        CalcSource { config, known: BTreeMap::new(), kinds: HashMap::new() }
    }

    fn input(&self, name: &str) -> Option<&Input> {
        self.config.inputs.iter().find(|i| i.id == name)
    }

    fn known_as(&self, name: &str) -> Option<&Known> {
        self.known.get(&self.input(name)?.picked()?)
    }

    fn calculate(&self, result: &Calculation, formula: &Result<Formula, String>) -> Outcome {
        let formula = match formula {
            Ok(formula) => formula,
            // 막 더해서 아직 적지 않은 것은 틀린 설정이 아니다.
            Err(problem) if result.formula.is_empty() => return Outcome::Failed(problem.clone(), None),
            Err(problem) => return Outcome::Wrong(problem.clone()),
        };
        let mut used = Vec::new();
        for name in formula.names() {
            let Some(input) = self.input(name) else { return Outcome::Wrong(format!("'쓸 값' 에 '{name}' 라는 이름이 없어요")) };
            let Some(point) = input.picked() else { return Outcome::Wrong(format!("'{name}' 에 쓸 값을 골라 주세요")) };
            used.push((name, self.known.get(&point)));
        }
        if used.iter().any(|(_, known)| known.is_none()) {
            return Outcome::Soon;
        }
        let known = || used.iter().filter_map(|(name, known)| Some((*name, (*known)?)));
        if let Some((name, problem)) = known().find_map(|(name, known)| Some((name, known.value.as_ref().err()?))) {
            return Outcome::Failed(format!("{name}: {problem}"), known().filter_map(|(_, known)| known.stale_since).min());
        }
        let value_of = |name: &str| known().find(|(n, _)| *n == name).map_or(Ok(Value::Empty), |(_, known)| known.value.clone());
        match formula.eval(&value_of) {
            Ok(value) => Outcome::Value(value),
            Err(problem) => Outcome::Failed(problem, None),
        }
    }

    /// 런타임이 알려 준 값들을 받아 적고 다시 계산한다.
    fn take(&mut self, inputs: &Inputs, cx: &mut Cx) {
        let known: BTreeMap<PointRef, Known> = self.inputs().into_iter().map(|point| (point.clone(), Known::of(&point, inputs))).collect();
        let read = known.iter().filter(|(point, now)| self.known.get(point).is_none_or(|old| old.at != now.at || old.value != now.value)).map(|(point, _)| point.clone()).collect();
        self.known = known;
        self.publish(&read, cx);
    }

    /// 목록과 포인트를 알리고 모두 다시 계산한다. `read` 는 방금 다시 읽은 값들.
    fn publish(&mut self, read: &BTreeSet<PointRef>, cx: &mut Cx) {
        let results: Vec<&Calculation> = self.config.results.iter().collect();
        // 계산마다 결과와, 그 식에 쓰는 값을 방금 다시 읽었는지.
        let outcomes: Vec<(String, Outcome, bool)> = {
            let formulas: Vec<_> = results.iter().map(|r| Formula::parse(&r.formula)).collect();
            let outcomes: Vec<Outcome> = results.iter().zip(&formulas).map(|(r, f)| self.calculate(r, f)).collect();
            for ((result, formula), outcome) in results.iter().zip(&formulas).zip(&outcomes) {
                let kind = match outcome {
                    Outcome::Value(value) => value.kind(),
                    _ => formula.as_ref().ok().and_then(|f| f.kind(&|name| self.known_as(name)?.kind)),
                };
                if let Some(kind) = kind {
                    self.kinds.insert(result.id.clone(), kind);
                }
            }
            let reads = |f: &Formula| f.names().into_iter().filter_map(|name| self.input(name)?.picked()).any(|point| read.contains(&point));
            let again: Vec<bool> = formulas.iter().map(|f| f.as_ref().is_ok_and(reads)).collect();
            results.iter().zip(outcomes).zip(again).map(|((r, outcome), again)| (r.id.clone(), outcome, again)).collect()
        };
        let points: Vec<PointInfo> = results
            .iter()
            .map(|r| {
                let point = PointInfo::new(&r.id, r.shown(), self.kinds.get(&r.id).copied().unwrap_or_default());
                if r.unit.is_empty() { point } else { point.unit(&r.unit) }
            })
            .collect();
        let wrong: Vec<String> = results
            .iter()
            .zip(&outcomes)
            .filter_map(|(r, (_, outcome, _))| if let Outcome::Wrong(problem) = outcome { Some(format!("{}: {problem}", r.shown())) } else { None })
            .collect();

        let now = cx.now();
        let state = cx.state_mut();
        state.set_points(points);
        state.set_history_capacity(self.config.history.clamp(2, 1000));
        state.set_collections(vec![inputs_collection(), results_collection()]);
        state.set_items(INPUTS, self.config.inputs.iter().map(input_item).collect());
        state.set_items(RESULTS, self.config.results.iter().map(result_item).collect());
        state.status = (!wrong.is_empty()).then(|| wrong.join(" / "));
        for (id, outcome, again) in outcomes {
            let last = state.reading(&id).cloned();
            match outcome {
                Outcome::Soon => {}
                Outcome::Value(value) => {
                    if again || last.is_none_or(|last| last.value != value || last.problem.is_some()) {
                        state.publish(&id, value, now);
                    }
                }
                Outcome::Wrong(problem) | Outcome::Failed(problem, None) => fail(state, &id, problem, now),
                Outcome::Failed(problem, Some(since)) => {
                    // 다시 읽자마자 끊겼으면 그때의 결과를 낸 적이 없으므로, 마지막으로 맞았던 때를 여기서 알린다.
                    if let Some(last) = last.filter(|last| last.problem.is_none() && last.at < since) {
                        state.publish(&id, last.value, since);
                    }
                    fail(state, &id, problem, now);
                }
            }
        }
    }

    fn add(&mut self, args: &Args) -> Result<(), String> {
        let fields = new_item_fields(args);
        match arg(args, actions::COLLECTION).as_str() {
            INPUTS => {
                let id = match fields.get("id").map(|id| id.trim()).filter(|id| !id.is_empty()) {
                    Some(id) => self.free_name(id, None)?,
                    None => self.next_name(),
                };
                let mut input = Input { id, source: String::new(), point: String::new() };
                input.apply(&fields);
                self.config.inputs.push(input);
            }
            RESULTS => {
                let id = ids::next("calc", self.config.results.iter().map(|r| r.id.as_str()));
                let mut result = Calculation { id, name: String::new(), formula: String::new(), unit: String::new() };
                result.apply(&fields);
                self.config.results.push(result);
            }
            _ => return Err("'쓸 값' 과 '계산' 가운데 어디에 더할지 정해 주세요".into()),
        }
        Ok(())
    }

    fn update(&mut self, args: &Args) -> Result<(), String> {
        let (index, fields) = (self.find(args)?, texts(args));
        match index {
            Found::Input(index) => {
                if let Some(id) = fields.get("id") {
                    let name = self.free_name(id.trim(), Some(index))?;
                    let old = std::mem::replace(&mut self.config.inputs[index].id, name.clone());
                    for result in &mut self.config.results {
                        if let Some(formula) = formula::rename(&result.formula, &old, &name) {
                            result.formula = formula;
                        }
                    }
                }
                self.config.inputs[index].apply(&fields);
            }
            Found::Result(index) => self.config.results[index].apply(&fields),
        }
        Ok(())
    }

    fn remove(&mut self, args: &Args) -> Result<(), String> {
        match self.find(args)? {
            Found::Input(index) => drop(self.config.inputs.remove(index)),
            Found::Result(index) => drop(self.kinds.remove(&self.config.results.remove(index).id)),
        }
        Ok(())
    }

    /// 인자가 가리키는 항목. 두 목록에 같은 id 가 있을 수 있어서 목록 이름도 본다.
    fn find(&self, args: &Args) -> Result<Found, String> {
        let (collection, item) = (arg(args, actions::COLLECTION), arg(args, actions::ITEM));
        let input = || self.config.inputs.iter().position(|i| i.id == item).map(Found::Input);
        let result = || self.config.results.iter().position(|r| r.id == item).map(Found::Result);
        match collection.as_str() {
            INPUTS => input(),
            RESULTS => result(),
            _ => None,
        }
        .ok_or_else(|| format!("'{item}' 항목이 없어요"))
    }

    /// `index` 번째가 아닌 다른 값이 쓰지 않는 이름인지 본다.
    fn free_name(&self, name: &str, index: Option<usize>) -> Result<String, String> {
        if !valid_name(name) {
            return Err(format!("식에 쓸 수 없는 이름이에요: '{name}' (글자로 시작하고 글자·숫자·_ 만)"));
        }
        if self.config.inputs.iter().enumerate().any(|(i, input)| input.id == name && Some(i) != index) {
            return Err(format!("'{name}' 라는 이름이 이미 있어요"));
        }
        Ok(name.into())
    }

    /// a, b, c … 가운데 안 쓴 것. 다 썼으면 a1, a2 …
    fn next_name(&self) -> String {
        let free = ('a'..='z').map(String::from).find(|name| self.input(name).is_none());
        free.unwrap_or_else(|| ids::next("a", self.config.inputs.iter().map(|i| i.id.as_str())))
    }
}

enum Found {
    Input(usize),
    Result(usize),
}

/// 이미 같은 까닭으로 옛 값이면 그대로 둔다.
fn fail(state: &mut corathing_sdk::live::LiveState, id: &str, problem: String, now: i64) {
    if state.reading(id).and_then(|r| r.problem.as_ref()) != Some(&problem) {
        state.fail(id, problem, now);
    }
}

fn inputs_collection() -> CollectionInfo {
    CollectionInfo {
        id: INPUTS.into(),
        name: "쓸 값".into(),
        fields: vec![Field::text("id", "식에서 쓸 이름"), Field::source("데이터소스", &[]), Field::point("point", "값", PointFilter::Any)],
        item_actions: vec![],
        editable: true,
    }
}

fn results_collection() -> CollectionInfo {
    CollectionInfo {
        id: RESULTS.into(),
        name: "계산".into(),
        fields: vec![Field::text("name", "이름"), Field::text("formula", "식").hint("예: (a + b) / 2"), Field::text("unit", "단위")],
        item_actions: vec![],
        editable: true,
    }
}

fn item(id: &str, title: &str, subtitle: Option<String>, fields: &[(&str, &str)]) -> Item {
    let fields = fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    Item { id: id.into(), title: title.into(), subtitle, fields, active: false }
}

fn input_item(input: &Input) -> Item {
    item(&input.id, &input.id, None, &[("id", &input.id), ("source", &input.source), ("point", &input.point)])
}

fn result_item(result: &Calculation) -> Item {
    let fields = [("name", result.name.as_str()), ("formula", &result.formula), ("unit", &result.unit)];
    item(&result.id, result.shown(), Some(result.formula.clone()), &fields)
}

impl Source for CalcSource {
    fn start(&mut self, cx: &mut Cx) {
        self.publish(&BTreeSet::new(), cx);
    }

    fn inputs(&self) -> Vec<PointRef> {
        self.config.inputs.iter().filter_map(Input::picked).collect()
    }

    fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
        self.take(inputs, cx);
    }

    fn inputs_read(&mut self, inputs: &Inputs, cx: &mut Cx) {
        self.take(inputs, cx);
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        let result = match action {
            actions::ADD => self.add(args),
            actions::UPDATE => self.update(args),
            actions::REMOVE => self.remove(args),
            other => Err(format!("'{other}' 는 계산이 할 수 없는 일이에요")),
        };
        if result.is_ok() {
            self.publish(&BTreeSet::new(), cx);
        }
        result.map(|()| None).into()
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        self.config = next_config(config, &self.config);
        self.publish(&BTreeSet::new(), cx);
    }
}

#[cfg(test)]
mod tests {
    use corathing_sdk::corathing_runtime::{Command, Event, Status};
    use corathing_sdk::live::{Link, NEW_ITEM_NAME, args};
    use serde_json::json;

    use super::super::bench::{Bench, START, failed};
    use super::*;

    const DONE: Status = Status::Done(None);

    /// 연결을 끊었다 이을 수 있는 장치. 값은 `value` 하나.
    struct Device;

    impl Source for Device {
        fn start(&mut self, cx: &mut Cx) {
            cx.state_mut().set_points(vec![PointInfo::new("value", "값", ValueKind::Number)]);
            cx.set_link(Link::Connecting { note: "연결하는 중".into() });
        }
        fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
            match action {
                "off" => cx.set_link(Link::Down { reason: "끊겼어요".into() }),
                _ => {
                    cx.set_link(Link::Up { note: String::new() });
                    cx.publish("value", Value::guess(&arg(args, "value")));
                }
            }
            Reply::done()
        }
    }

    fn config(inputs: &[(&str, &str, &str)], formulas: &[&str]) -> Json {
        let inputs: Vec<Json> = inputs.iter().map(|(id, source, point)| json!({ "id": id, "source": source, "point": point })).collect();
        let results: Vec<Json> = formulas.iter().enumerate().map(|(i, f)| json!({ "id": format!("calc{}", i + 1), "formula": f })).collect();
        json!({ "inputs": inputs, "results": results })
    }

    /// 계산(ds1)이 두 장치(ds2, ds3)의 값을 쓴다.
    fn joined(formulas: &[&str]) -> Bench {
        let mut b = Bench::new(CalcFactory, config(&[("a", "ds2", "value"), ("b", "ds3", "value")], formulas));
        b.0.add("ds2", Box::new(Device));
        b.0.add("ds3", Box::new(Device));
        b
    }

    fn send(b: &mut Bench, source: &str, action: &str, value: &str) {
        let command = Command::new(source, action, args(&[("value", value)]));
        assert_eq!(b.0.command(command).1, DONE);
        b.pass(0);
    }

    fn update(b: &mut Bench, collection: &str, item: &str, key: &str, value: &str) -> Status {
        b.run(actions::UPDATE, &[(actions::COLLECTION, collection), (actions::ITEM, item), (key, value)])
    }

    fn at(b: &Bench) -> i64 {
        b.state().reading("calc1").unwrap().at - START
    }

    #[test]
    fn a_result_fades_when_one_side_is_lost_and_comes_back() {
        let mut b = joined(&["(a + b) / 2", "a * 2"]);
        assert_eq!((b.text("calc1"), b.stale("calc1")), (String::new(), false), "아직 읽은 것이 없다");
        send(&mut b, "ds2", "on", "20");
        assert_eq!((b.text("calc1"), b.text("calc2")), (String::new(), "40".into()), "모두 읽어야 계산한다");
        send(&mut b, "ds3", "on", "30");
        assert_eq!((b.text("calc1"), b.stale("calc1")), ("25".into(), false));

        send(&mut b, "ds3", "off", "");
        assert_eq!((b.text("calc1"), b.stale("calc1")), ("25".into(), true), "마지막 값이 옛 값으로 남는다");
        assert_eq!(b.state().reading("calc1").unwrap().problem.as_deref(), Some("b: 지금 값이 아니에요"));
        assert_eq!((b.text("calc2"), b.stale("calc2")), ("40".into(), false), "그 값을 쓰지 않는 계산은 그대로다");
        send(&mut b, "ds2", "on", "50");
        assert_eq!((b.text("calc1"), b.stale("calc1"), b.text("calc2")), ("25".into(), true, "100".into()), "옛 값으로는 새로 계산하지 않는다");

        send(&mut b, "ds3", "on", "30");
        assert_eq!((b.text("calc1"), b.stale("calc1")), ("40".into(), false));
        b.0.remove("ds3");
        assert_eq!((b.text("calc1"), b.stale("calc1")), ("40".into(), true), "데이터소스를 지워도 같다");
    }

    #[test]
    fn a_lost_result_says_when_it_was_last_right() {
        let mut b = joined(&["a + b"]);
        send(&mut b, "ds2", "on", "1");
        send(&mut b, "ds3", "on", "2");
        // 같은 값을 다시 읽으면 계산은 그대로지만, 끊긴 뒤에는 마지막으로 읽은 때를 말해야 한다.
        b.pass(60);
        send(&mut b, "ds3", "on", "2");
        b.pass(5);
        send(&mut b, "ds3", "off", "");
        assert_eq!((b.stale("calc1"), at(&b)), (true, 60));
        // 다른 쪽이 먼저 바뀌었으면 그때 계산한 것이 마지막이다.
        send(&mut b, "ds3", "on", "2");
        b.pass(5);
        send(&mut b, "ds2", "on", "5");
        b.pass(5);
        send(&mut b, "ds3", "off", "");
        assert_eq!((b.text("calc1"), at(&b)), ("7".into(), 70));
    }

    #[test]
    fn the_graph_gets_a_point_every_time_an_input_is_read() {
        let mut b = joined(&["a + b", "a > 28", "b"]);
        let points = |b: &Bench| ["calc1", "calc2", "calc3"].map(|id| b.state().history(id).iter().filter(|v| v.is_finite()).count());
        send(&mut b, "ds2", "on", "20");
        send(&mut b, "ds3", "on", "1");
        assert_eq!(points(&b), [1, 1, 1]);
        for _ in 0..3 {
            b.pass(10);
            send(&mut b, "ds2", "on", "20");
        }
        assert_eq!((points(&b), at(&b)), ([4, 4, 1], 30), "값이 그대로여도, 그 값을 쓰는 계산에만 찍힌다");
        send(&mut b, "ds2", "on", "20");
        assert_eq!(points(&b), [4, 4, 1], "같은 초에 다시 읽은 것은 세지 않는다");
        b.pass(10);
        send(&mut b, "ds2", "on", "21");
        assert_eq!((points(&b), b.text("calc1"), b.text("calc2")), ([5, 5, 1], "22".into(), "false".into()), "결과가 그대로인 계산에도 찍힌다");
        update(&mut b, RESULTS, "calc3", "name", "이름");
        assert_eq!(points(&b), [5, 5, 1], "설정만 고친 것은 읽은 것이 아니다");
        b.pass(10);
        send(&mut b, "ds2", "off", "");
        b.pass(10);
        send(&mut b, "ds3", "on", "1");
        assert_eq!((b.stale("calc1"), points(&b)[2]), (true, 2), "한쪽이 끊긴 계산은 옛 값으로 남는다");
    }

    #[test]
    fn a_calculation_of_a_calculation_is_drawn_too() {
        let mut b = joined(&["a"]);
        b.0.add("ds4", CalcFactory.source(&config(&[("x", "ds1", "calc1"), ("me", "ds4", "calc1")], &["x * 2"])));
        for n in 1..=3 {
            send(&mut b, "ds2", "on", "5");
            assert_eq!(b.0.snapshot("ds4").unwrap().history("calc1").iter().filter(|v| **v == 10.0).count(), n);
            b.pass(10);
        }
    }

    #[test]
    fn the_graph_keeps_as_many_points_as_the_settings_say() {
        let mut settings = config(&[("a", "ds2", "value")], &["a"]);
        settings["history"] = json!(3);
        let mut b = Bench::new(CalcFactory, settings);
        b.0.add("ds2", Box::new(Device));
        for n in 0..5 {
            send(&mut b, "ds2", "on", &n.to_string());
            b.pass(1);
        }
        assert_eq!(b.state().history("calc1"), [2.0, 3.0, 4.0]);
        assert_eq!(b.config()["history"], 3);
        assert_eq!(first_config::<CalcConfig>(&json!({ "inputs": [], "results": [] })).history, 60, "예전에 저장한 계산");
    }

    #[test]
    fn kinds_follow_the_formula() {
        let mut b = joined(&["a > 28", "if(a > 28, '더움', '괜찮음')", "a", "a / (b - b)"]);
        let kinds = |b: &Bench| b.state().points().iter().map(|p| p.kind).collect::<Vec<_>>();
        use ValueKind::{Boolean, Number, Text};
        assert_eq!(kinds(&b), [Boolean, Text, Number, Number], "값을 읽기 전에도 식을 보고 안다");
        send(&mut b, "ds2", "on", "30");
        send(&mut b, "ds3", "on", "1");
        assert_eq!((b.value("calc1"), b.text("calc2"), b.text("calc4")), (Some(Value::Boolean(true)), "더움".into(), String::new()));
        assert_eq!(b.state().reading("calc4").unwrap().problem.as_deref(), Some("0 으로 나눌 수 없어요"));
        assert_eq!(b.state().status, None, "값 때문에 안 되는 것은 설정이 틀린 것이 아니다");
        send(&mut b, "ds2", "on", "맑음");
        assert_eq!((kinds(&b)[2], b.text("calc3"), b.stale("calc1")), (Text, "맑음".into(), true));
    }

    #[test]
    fn inputs_and_formulas_are_edited_one_by_one() {
        let mut b = Bench::new(CalcFactory, CalcFactory.default_config());
        b.0.add("ds2", Box::new(Device));
        send(&mut b, "ds2", "on", "20");
        let add = |b: &mut Bench, collection: &str| b.run(actions::ADD, &[(actions::COLLECTION, collection), ("text", "새 할 일"), ("name", NEW_ITEM_NAME)]);
        assert_eq!((add(&mut b, INPUTS), add(&mut b, INPUTS), add(&mut b, RESULTS)), (DONE, DONE, DONE));
        assert_eq!((b.titles(INPUTS), b.titles(RESULTS)), (vec!["a".to_string(), "b".into()], vec!["calc1".to_string()]));
        let status = |b: &Bench| b.state().status.clone().unwrap_or_default();
        assert_eq!(status(&b), "", "막 더한 것은 아직 틀린 것이 아니다");

        update(&mut b, RESULTS, "calc1", "formula", "온도 *");
        assert_eq!(status(&b), "calc1: 식이 끝나지 않았어요");
        assert_eq!(b.config()["results"][0]["formula"], "온도 *", "적다 만 식도 남는다");
        update(&mut b, RESULTS, "calc1", "formula", "온도 * 2");
        assert_eq!(status(&b), "calc1: '쓸 값' 에 '온도' 라는 이름이 없어요");
        assert_eq!(update(&mut b, INPUTS, "a", "id", "온도"), DONE);
        assert_eq!(status(&b), "calc1: '온도' 에 쓸 값을 골라 주세요");
        update(&mut b, INPUTS, "온도", "source", "ds2");
        update(&mut b, INPUTS, "온도", "point", "value");
        assert_eq!((b.text("calc1"), status(&b)), ("40".into(), String::new()));
        update(&mut b, RESULTS, "calc1", "formula", "온도 * 3");
        assert_eq!(b.text("calc1"), "60", "식만 고쳐도 바로 계산한다");
        update(&mut b, RESULTS, "calc1", "unit", "°C");
        update(&mut b, RESULTS, "calc1", "name", "세 배");
        let point = b.state().point("calc1").cloned().unwrap();
        assert_eq!((point.name.as_str(), point.unit.as_deref()), ("세 배", Some("°C")));

        for (name, problem) in [("b", "이미"), ("1a", "쓸 수 없는"), ("and", "쓸 수 없는"), ("", "쓸 수 없는")] {
            assert!(failed(update(&mut b, INPUTS, "온도", "id", name)).contains(problem), "{name}");
        }
        assert_eq!(update(&mut b, INPUTS, "온도", "source", "ds9"), DONE);
        assert_eq!(b.config()["inputs"][0], json!({ "id": "온도", "source": "ds9", "point": "" }), "데이터소스를 바꾸면 고른 값은 비운다");
        assert_eq!((b.text("calc1"), b.stale("calc1")), ("60".into(), true));

        failed(b.run(actions::REMOVE, &[(actions::ITEM, "온도")]));
        assert_eq!(b.run(actions::REMOVE, &[(actions::COLLECTION, INPUTS), (actions::ITEM, "온도")]), DONE);
        assert_eq!(b.run(actions::REMOVE, &[(actions::COLLECTION, RESULTS), (actions::ITEM, "calc1")]), DONE);
        assert_eq!((b.titles(INPUTS), b.value("calc1")), (vec!["b".to_string()], None));
    }

    #[test]
    fn formulas_follow_a_renamed_input() {
        let mut b = joined(&["(a + b) / 2", "a *", "b", "a + 온"]);
        send(&mut b, "ds2", "on", "20");
        send(&mut b, "ds3", "on", "30");
        // 이름 칸은 한 글자 칠 때마다 바뀐다.
        for (from, to) in [("a", "온"), ("온", "온도")] {
            assert_eq!(update(&mut b, INPUTS, from, "id", to), DONE);
        }
        let formulas: Vec<Json> = b.config()["results"].as_array().unwrap().iter().map(|r| r["formula"].clone()).collect();
        assert_eq!(formulas, ["(온도 + b) / 2", "온도 *", "b", "a + 온도"], "없는 이름과 섞일 식은 그대로 둔다");
        assert_eq!((b.text("calc1"), b.stale("calc1")), ("25".into(), false));
        failed(update(&mut b, INPUTS, "온도", "id", "b"));
        assert_eq!(b.config()["results"][0]["formula"], "(온도 + b) / 2", "바꾸지 못했으면 식도 그대로다");
    }

    #[test]
    fn a_formula_needs_no_inputs_and_a_wrong_file_loses_only_the_wrong_parts() {
        let b = Bench::new(CalcFactory, config(&[], &["1 + 2"]));
        assert_eq!(b.text("calc1"), "3");
        let b = Bench::new(CalcFactory, json!({ "inputs": [{ "source": "ds2" }, { "id": "a" }], "results": [{ "id": "calc1", "formula": "1" }] }));
        assert_eq!((b.titles(INPUTS), b.text("calc1")), (vec!["a".to_string()], "1".into()));
    }

    #[test]
    fn calculations_can_use_each_other_but_not_in_a_circle() {
        let on = |source: &str| [("a", source, "calc1")].map(|(a, s, p)| (a, s.to_string(), p));
        let make = |source: &str, formula: &str| {
            let inputs = on(source);
            CalcFactory.source(&config(&inputs.each_ref().map(|(a, s, p)| (*a, s.as_str(), *p)), &[formula]))
        };
        // 먼저 뜬 계산이 나중에 뜬 계산을 쓴다.
        let mut b = Bench::with(make("ds2", "a + 1"));
        b.0.add("ds2", make("ds3", "a * 10"));
        b.0.add("ds3", CalcFactory.source(&config(&[], &["4"])));
        assert_eq!(b.text("calc1"), "41");
        b.0.take_events();

        // 돌고 도는 계산은 하나만 멈추고 다른 데이터소스는 그대로 돈다.
        b.0.add("ds3", make("ds1", "a + 1"));
        let broken: Vec<String> =
            b.0.take_events().into_iter().filter_map(|e| if let Event::Broken { source, .. } = e { Some(source) } else { None }).collect();
        assert_eq!(broken.len(), 1, "{broken:?}");
        // 남은 쪽에서 고리를 끊고 멈춘 것을 다시 켜면 된다.
        let left = if broken[0] == "ds1" { "ds2" } else { "ds1" };
        b.0.command(Command::new(left, actions::UPDATE, args(&[(actions::COLLECTION, RESULTS), (actions::ITEM, "calc1"), ("formula", "7")])));
        assert_eq!(b.0.snapshot(left).unwrap().latest("calc1"), Some(&Value::Number(7.0)));
        b.0.add("ds4", CalcFactory.source(&config(&[], &["2 * 2"])));
        assert_eq!(b.0.snapshot("ds4").unwrap().latest("calc1"), Some(&Value::Number(4.0)));
    }
}
