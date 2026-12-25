//! 규칙 데이터소스: 다른 데이터소스의 값이 어떻게 되는 순간 일을 시킨다. "온도가 28을 넘으면 팬 켜기".
//!
//! - 그렇게 **되는 순간** 한 번만 시킨다. 그대로인 동안에는 다시 시키지 않는다.
//! - 규칙을 켰을 때(앱을 켰을 때도) 이미 그런 상태면 시키지 않고, 한 번 벗어났다가 다시 그렇게 되기를 기다린다.
//! - 끊기거나 읽지 못한 동안은 판단하지 않는다. 돌아왔을 때 전과 달라졌으면 그때 시킨다.
//! - 규칙 하나가 1분에 [`MAX_PER_MINUTE`]번 넘게 시키면 그 규칙만 끈다. 서로 부르는 규칙을 여기서 막는다.
//! - 규칙마다 참거짓 포인트가 하나 있어서 토글 위젯으로 켜고 끈다.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Duration;

use corathing_sdk::corathing_core::ids;
use corathing_sdk::corathing_runtime::{Command, Cx, Inputs, PointRef, Reply, Source};
use corathing_sdk::live::{ActionInfo, Args, CollectionInfo, DataSourceFactory, Vetted, Item, PointInfo, Texts, Value, ValueKind, actions, args_from_json, format, host, texts};
use corathing_sdk::{Field, PointFilter};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::common::{arg, first_config, new_item_fields, next_config, strict_config, truncate, unless, wrong_ids};

const RULES: &str = "rules";
const MAX_PER_MINUTE: usize = 20;
/// 시킬 규칙이 있을 때 맞추는 알람. 바로 시키지 않고 한 번 돌아가서, 서로 부르는 규칙이 화면을 붙잡거나 데이터소스째 멈추지 않게 한다.
const FIRE: &str = "fire";
/// 시킬 때 넣을 글에서 지켜보던 값으로 바뀌는 자리.
const VALUE_MARK: &str = "{value}";

pub struct RulesFactory;

impl DataSourceFactory for RulesFactory {
    fn key(&self) -> &'static str {
        "basics.rules"
    }
    fn display_name(&self) -> &'static str {
        "규칙"
    }
    fn description(&self) -> &'static str {
        "값이 어떻게 되면 일을 시켜요. 예: 온도가 28을 넘으면 팬 켜기. 알릴 글에 {value} 를 적으면 그때의 값이 들어가요."
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(RulesConfig::default()).unwrap_or_default()
    }
    fn example(&self) -> Json {
        serde_json::json!({ "rules": [
            { "id": "rule1", "name": "더우면 알리기", "on": true, "source": "@room", "point": "temp", "test": "above", "value": "28", "target": "host", "action": "notify", "args": { "text": "지금 {value}" } },
            { "id": "rule2", "name": "불 켜면 타이머 켜기", "on": false, "source": "@room", "point": "lamp", "test": "on", "target": "@room", "action": "set", "args": { "point": "studying", "value": "true" } },
        ] })
    }
    fn vet(&self, config: Json) -> Result<Vetted, Vec<String>> {
        let (read, mut vetted) = strict_config::<RulesConfig>(config)?;
        let mut problems = wrong_ids(RULES, read.rules.iter().map(|r| r.id.as_str()));
        problems.extend(read.rules.iter().enumerate().filter_map(|(i, r)| Some(format!("{RULES}[{i}]: {}", r.missing()?))));
        for (i, rule) in vetted.config[RULES].as_array_mut().into_iter().flatten().enumerate() {
            if rule["on"] == Json::Bool(true) {
                rule["on"] = false.into();
                vetted.notes.push(format!("{RULES}[{i}].on: 규칙은 꺼진 채로 넣어요. 만든 뒤에 데이터소스 창에서 켜 주세요"));
            }
        }
        unless(problems, vetted.points(read.rules.into_iter().map(|r| r.id)))
    }
    fn source(&self, config: &Json) -> Box<dyn Source> {
        Box::new(RulesSource { config: first_config(config), ..Default::default() })
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
struct RulesConfig {
    #[serde(default)]
    rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Test {
    #[default]
    Above,
    Below,
    Equal,
    On,
    Off,
}

const TESTS: [(&str, &str, Test); 5] =
    [("above", "넘으면", Test::Above), ("below", "밑돌면", Test::Below), ("equal", "같으면", Test::Equal), ("on", "켜지면", Test::On), ("off", "꺼지면", Test::Off)];

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
struct Rule {
    /// 켜고 끄는 포인트의 id.
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    on: bool,
    /// 지켜볼 값.
    #[serde(default)]
    source: String,
    #[serde(default)]
    point: String,
    #[serde(default)]
    test: Test,
    /// 견줄 값. 켜지면·꺼지면에는 쓰지 않는다.
    #[serde(default)]
    value: String,
    /// 시킬 데이터소스와 일.
    #[serde(default)]
    target: String,
    #[serde(default)]
    action: String,
    /// 일의 인자: 이름 → 값.
    #[serde(default, skip_serializing_if = "Json::is_null")]
    args: Json,
}

impl Rule {
    fn shown(&self) -> &str {
        if self.name.is_empty() { &self.id } else { &self.name }
    }

    fn watched(&self) -> Option<PointRef> {
        (!self.source.is_empty() && !self.point.is_empty()).then(|| PointRef::new(&self.source, &self.point))
    }

    fn test_key(&self) -> &'static str {
        TESTS.iter().find(|(_, _, t)| *t == self.test).map_or("", |(key, ..)| key)
    }

    /// 아직 덜 적은 곳. 값을 보지 않고도 안다.
    fn missing(&self) -> Option<&'static str> {
        if self.watched().is_none() {
            Some("지켜볼 값을 골라 주세요")
        } else if matches!(self.test, Test::Above | Test::Below) && self.value.parse::<f64>().is_err() {
            Some("기준 값을 숫자로 적어 주세요")
        } else if self.test == Test::Equal && self.value.is_empty() {
            Some("기준 값을 적어 주세요")
        } else if self.target.is_empty() || self.action.is_empty() {
            Some("시킬 일을 골라 주세요")
        } else {
            None
        }
    }

    /// 지금 그런 상태인가. 견줄 수 없는 값이면 까닭.
    fn holds(&self, now: &Value) -> Result<bool, String> {
        let number = || match now {
            Value::Number(_) | Value::Boolean(_) => Ok(now.as_f64()),
            _ => Err("숫자가 아닌 값이라 크기를 견줄 수 없어요".to_string()),
        };
        let limit = || self.value.parse::<f64>().map_err(|_| "기준 값이 숫자가 아니에요".to_string());
        let on = || now.as_bool().ok_or("참거짓이 아닌 값이에요".to_string());
        match self.test {
            Test::Above => Ok(number()? > limit()?),
            Test::Below => Ok(number()? < limit()?),
            Test::On => on(),
            Test::Off => on().map(|on| !on),
            Test::Equal => Ok(match now {
                Value::Number(n) => self.value.parse() == Ok(*n),
                Value::Boolean(b) => Value::parse_as(ValueKind::Boolean, &self.value) == Ok(Value::Boolean(*b)),
                other => other.to_arg().trim() == self.value,
            }),
        }
    }

    fn command(&self, now: Option<&Value>) -> Command {
        let shown = format(now, None, None);
        let filled = args_from_json(&self.args).into_iter().map(|(name, value)| match value {
            Value::Text(text) => (name, Value::Text(text.replace(VALUE_MARK, &shown))),
            other => (name, other),
        });
        Command::new(&self.target, &self.action, filled.collect())
    }

    /// 준 칸만 바꾼다. 고르는 칸을 바꾸면 그 아래 칸은 비운다.
    fn apply(&mut self, fields: &Texts) -> Result<(), String> {
        let get = |key: &str| fields.get(key).map(|v| v.trim().to_string());
        if let Some(name) = get("name") {
            self.name = name;
        }
        if let Some(on) = get("on") {
            self.on = on == "true";
        }
        if let Some(source) = get("source").filter(|s| *s != self.source) {
            (self.source, self.point) = (source, String::new());
        }
        if let Some(point) = get("point") {
            self.point = point;
        }
        if let Some(test) = get("test") {
            self.test = TESTS.iter().find(|(key, ..)| *key == test).map(|(.., t)| *t).ok_or_else(|| format!("'{test}' 는 고를 수 없어요"))?;
        }
        if let Some(value) = get("value") {
            self.value = value;
        }
        if let Some(target) = get("target").filter(|t| *t != self.target) {
            (self.target, self.action, self.args) = (target, String::new(), Json::Null);
        }
        if let Some(action) = get("action").filter(|a| *a != self.action) {
            (self.action, self.args) = (action, Json::Null);
        }
        if let Some(args) = get("args").filter(|a| !a.is_empty()) {
            self.args = serde_json::from_str(&args).map_err(|_| "시킬 때 넣을 값을 읽을 수 없어요".to_string())?;
        }
        Ok(())
    }

    fn item(&self) -> Item {
        let args = if self.args.is_null() { String::new() } else { self.args.to_string() };
        let fields = [
            ("name", self.name.as_str()),
            ("on", if self.on { "true" } else { "false" }),
            ("source", &self.source),
            ("point", &self.point),
            ("test", self.test_key()),
            ("value", &self.value),
            ("target", &self.target),
            ("action", &self.action),
            ("args", &args),
        ];
        Item {
            id: self.id.clone(),
            title: self.shown().to_string(),
            subtitle: Some(if self.on { "켜짐" } else { "꺼짐" }.into()),
            fields: fields.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            active: self.on,
        }
    }
}

/// 규칙 하나의 지금 모습. 저장하지 않는다.
#[derive(Default)]
struct Seen {
    /// 마지막으로 판단했을 때 그런 상태였는가. 아직 판단하지 않았으면 None.
    held: Option<bool>,
    /// 최근 1분 동안 시킨 때.
    fired: VecDeque<i64>,
    /// 견줄 수 없는 값이면 그 까닭.
    problem: Option<String>,
}

#[derive(Default)]
struct RulesSource {
    config: RulesConfig,
    /// 지켜보는 값. 지금 믿을 수 없으면 None.
    values: BTreeMap<PointRef, Option<Value>>,
    seen: HashMap<String, Seen>,
    /// 곧 시킬 규칙과 그때의 값.
    due: Vec<(String, Value)>,
    /// 너무 자주 시켜서 끈 규칙.
    tired: Vec<String>,
}

impl RulesSource {
    fn find(&self, id: &str) -> Result<usize, String> {
        self.config.rules.iter().position(|r| r.id == id).ok_or_else(|| format!("'{id}' 규칙이 없어요"))
    }

    /// 켜거나 고친 규칙은 지금 상태부터 다시 본다.
    fn forget(&mut self, id: &str) {
        self.seen.remove(id);
        self.due.retain(|(rule, _)| rule != id);
        self.tired.retain(|rule| rule != id);
    }

    /// 켜진 규칙을 모두 판단하고, 막 그렇게 된 것을 시킬 목록에 넣는다.
    fn judge(&mut self, cx: &mut Cx) {
        for rule in self.config.rules.iter().filter(|r| r.on && r.missing().is_none()) {
            let Some(Some(now)) = rule.watched().and_then(|p| self.values.get(&p)) else { continue };
            let seen = self.seen.entry(rule.id.clone()).or_default();
            let holds = rule.holds(now);
            seen.problem = holds.as_ref().err().cloned();
            let Ok(holds) = holds else { continue };
            if holds && seen.held == Some(false) {
                self.due.push((rule.id.clone(), now.clone()));
            }
            seen.held = Some(holds);
        }
        if !self.due.is_empty() {
            cx.after(Duration::ZERO, FIRE);
        }
    }

    fn publish(&mut self, cx: &mut Cx) {
        let rules = &self.config.rules;
        let wrong = rules.iter().filter_map(|rule| {
            let problem = if self.tired.contains(&rule.id) {
                format!("1분에 {MAX_PER_MINUTE}번 넘게 시켜서 껐어요. 서로 부르는 규칙이 있는지 봐 주세요")
            } else if !rule.on {
                return None;
            } else {
                rule.missing().map(str::to_string).or_else(|| self.seen.get(&rule.id)?.problem.clone())?
            };
            Some(format!("{}: {problem}", rule.shown()))
        });
        let wrong: Vec<String> = wrong.collect();
        let state = cx.state_mut();
        state.set_points(rules.iter().map(|r| PointInfo::new(&r.id, r.shown(), ValueKind::Boolean).writable()).collect());
        state.set_collections(vec![collection()]);
        state.set_items(RULES, rules.iter().map(Rule::item).collect());
        state.status = (!wrong.is_empty()).then(|| wrong.join(" / "));
        for rule in rules {
            if cx.state().latest(&rule.id) != Some(&Value::Boolean(rule.on)) {
                cx.publish(&rule.id, Value::Boolean(rule.on));
            }
        }
    }

    fn switch(&mut self, id: &str, on: bool) -> Result<(), String> {
        let index = self.find(id)?;
        self.config.rules[index].on = on;
        self.forget(id);
        Ok(())
    }

    fn change(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Result<Option<String>, String> {
        // 토글 위젯은 point 로, 항목 목록은 item 으로 가리킨다. 고칠 때의 point 는 지켜볼 값이다.
        let by_point = action != actions::UPDATE && args.contains_key(actions::POINT);
        let id = arg(args, if by_point { actions::POINT } else { actions::ITEM });
        match action {
            actions::SET => {
                let on = Value::parse_as(ValueKind::Boolean, &arg(args, actions::VALUE))?;
                self.switch(&id, on == Value::Boolean(true))?;
            }
            actions::TOGGLE => {
                let on = self.config.rules[self.find(&id)?].on;
                self.switch(&id, !on)?;
            }
            actions::RUN => {
                let rule = &self.config.rules[self.find(&id)?];
                if rule.target.is_empty() || rule.action.is_empty() {
                    return Err("시킬 일을 골라 주세요".into());
                }
                let now = rule.watched().and_then(|p| self.values.get(&p)?.as_ref());
                cx.command(rule.command(now));
                return Ok(Some(format!("'{}' 를 시켰어요", rule.shown())));
            }
            actions::ADD => {
                let id = ids::next("rule", self.config.rules.iter().map(|r| r.id.as_str()));
                // 다 적기 전에 시키지 않도록 꺼진 채로 더한다.
                let mut rule = Rule { id, ..Default::default() };
                rule.apply(&new_item_fields(args))?;
                self.config.rules.push(rule);
            }
            actions::UPDATE => {
                let index = self.find(&id)?;
                let mut rule = self.config.rules[index].clone();
                rule.apply(&texts(args))?;
                self.config.rules[index] = rule;
                self.forget(&id);
            }
            actions::REMOVE => {
                self.config.rules.remove(self.find(&id)?);
                self.forget(&id);
            }
            other => return Err(format!("'{other}' 는 규칙이 할 수 없는 일이에요")),
        }
        Ok(None)
    }
}

fn collection() -> CollectionInfo {
    CollectionInfo {
        id: RULES.into(),
        name: "규칙".into(),
        fields: vec![
            Field::text("name", "이름"),
            Field::boolean("on", "켜기"),
            Field::source("지켜볼 데이터소스", &[]),
            Field::point("point", "지켜볼 값", PointFilter::Any),
            Field::choice("test", "어떻게 되면", &TESTS.map(|(key, name, _)| (key, name))),
            Field::text("value", "기준 값").hint("예: 28"),
            Field::source("시킬 데이터소스", &[]).named("target"),
            Field::action("action", "시킬 일").of("target"),
            Field::args("args", "시킬 때 넣을 값", "action"),
        ],
        item_actions: vec![actions::TOGGLE.into(), actions::RUN.into()],
        editable: true,
    }
}

impl Source for RulesSource {
    fn start(&mut self, cx: &mut Cx) {
        self.publish(cx);
    }

    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::set("규칙 켜고 끄기"),
            ActionInfo::toggle("켜고 끄기"),
            ActionInfo::new(actions::RUN, "지금 해 보기", vec![Field::item(actions::ITEM, "규칙", RULES)]),
        ]
    }

    fn inputs(&self) -> Vec<PointRef> {
        self.config.rules.iter().filter(|r| r.on).filter_map(Rule::watched).collect()
    }

    fn inputs_changed(&mut self, inputs: &Inputs, cx: &mut Cx) {
        let fresh = |point: &PointRef| inputs.fresh(point).filter(|v| !v.as_f64().is_nan() || !matches!(v, Value::Number(_))).cloned();
        self.values = self.inputs().into_iter().map(|point| (point.clone(), fresh(&point))).collect();
        self.judge(cx);
        self.publish(cx);
    }

    fn timer(&mut self, _name: &str, cx: &mut Cx) {
        let now = cx.now();
        for (id, value) in std::mem::take(&mut self.due) {
            let Ok(index) = self.find(&id) else { continue };
            let seen = self.seen.entry(id.clone()).or_default();
            seen.fired.retain(|at| (0..60).contains(&(now - at)));
            let rule = &mut self.config.rules[index];
            if seen.fired.len() < MAX_PER_MINUTE {
                seen.fired.push_back(now);
                cx.command(rule.command(Some(&value)));
                continue;
            }
            rule.on = false;
            let text = format!("'{}' 규칙을 껐어요. 1분에 {MAX_PER_MINUTE}번 넘게 시켰어요.", truncate(rule.shown(), 30));
            cx.command(Command::new(host::ID, host::NOTIFY, [(host::TEXT.to_string(), Value::Text(text))].into()));
            self.forget(&id);
            self.tired.push(id);
        }
        self.publish(cx);
    }

    fn invoke(&mut self, action: &str, args: &Args, cx: &mut Cx) -> Reply {
        let result = self.change(action, args, cx);
        if result.is_ok() {
            self.judge(cx);
            self.publish(cx);
        }
        result.into()
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, cx: &mut Cx) {
        self.config = next_config(config, &self.config);
        self.seen.clear();
        self.due.clear();
        self.tired.clear();
        self.judge(cx);
        self.publish(cx);
    }
}

#[cfg(test)]
mod tests {
    use corathing_sdk::corathing_core::field::problems;
    use corathing_sdk::corathing_runtime::{Event, Status};
    use corathing_sdk::live::args;
    use serde_json::json;

    use super::super::bench::{Bench, failed};
    use super::super::variables::VariablesFactory;
    use super::*;

    const DONE: Status = Status::Done(None);

    /// 시킨 일을 모두 적어 두는 본체.
    struct Host;

    impl Source for Host {
        fn start(&mut self, cx: &mut Cx) {
            cx.state_mut().set_points(vec![PointInfo::new("said", "", ValueKind::List)]);
        }
        fn invoke(&mut self, _action: &str, args: &Args, cx: &mut Cx) -> Reply {
            let mut said = match cx.state().latest("said") {
                Some(Value::List(said)) => said.clone(),
                _ => Vec::new(),
            };
            said.push(Value::Text(arg(args, host::TEXT)));
            cx.publish("said", Value::List(said));
            Reply::done()
        }
    }

    /// 규칙(ds1)과 변수(ds2: temp, fan, x, y)와 본체.
    fn bench(rules: Json) -> Bench {
        let mut b = Bench::new(RulesFactory, json!({ "rules": rules }));
        let number = |id: &str, value: &str| json!({ "id": id, "kind": "number", "value": value });
        let flag = |id: &str| json!({ "id": id, "kind": "boolean", "value": "false" });
        let variables = json!({ "variables": [number("temp", "20"), flag("fan"), flag("x"), flag("y")] });
        b.0.add("ds2", VariablesFactory.source(&variables));
        b.0.add(host::ID, Box::new(Host));
        b.pass(0);
        b
    }

    fn set(b: &mut Bench, point: &str, value: &str) {
        assert_eq!(b.0.command(Command::new("ds2", actions::SET, args(&[("point", point), ("value", value)]))).1, DONE);
        b.pass(0);
    }

    fn get(b: &Bench, point: &str) -> String {
        b.0.snapshot("ds2").unwrap().latest(point).unwrap().to_arg()
    }

    fn said(b: &Bench) -> Vec<String> {
        match b.0.snapshot(host::ID).unwrap().latest("said") {
            Some(Value::List(said)) => said.iter().map(Value::to_arg).collect(),
            _ => Vec::new(),
        }
    }

    fn say(id: &str, point: &str, test: &str, value: &str, text: &str) -> Json {
        json!({ "id": id, "on": true, "source": "ds2", "point": point, "test": test, "value": value, "target": "host", "action": "notify", "args": { "text": text } })
    }

    #[test]
    fn a_hot_room_turns_the_fan_on_once() {
        let mut b = bench(json!([
            { "id": "rule1", "on": true, "source": "ds2", "point": "temp", "test": "above", "value": "28", "target": "ds2", "action": "set", "args": { "point": "fan", "value": true } },
            say("rule2", "temp", "above", "28", "지금 {value}도예요"),
        ]));
        set(&mut b, "temp", "28");
        assert_eq!((get(&b, "fan"), said(&b).len()), ("false".into(), 0), "넘지 않았다");
        set(&mut b, "temp", "30.5");
        assert_eq!((get(&b, "fan"), said(&b)), ("true".into(), vec!["지금 30.5도예요".to_string()]));
        // 넘어 있는 동안에는 손으로 꺼도 다시 켜지 않는다.
        set(&mut b, "fan", "false");
        set(&mut b, "temp", "31");
        assert_eq!((get(&b, "fan"), said(&b).len()), ("false".into(), 1));
        set(&mut b, "temp", "27");
        set(&mut b, "temp", "29");
        assert_eq!((get(&b, "fan"), said(&b).len()), ("true".into(), 2));
    }

    #[test]
    fn a_rule_waits_for_the_next_time_when_it_already_holds() {
        let mut b = bench(json!([say("rule1", "temp", "below", "25", "추워요")]));
        assert!(said(&b).is_empty(), "앱을 켤 때마다 시키지 않는다");
        set(&mut b, "temp", "26");
        set(&mut b, "temp", "10");
        assert_eq!(said(&b).len(), 1);
        // 껐다 켜도, 고쳐도 마찬가지다.
        assert_eq!((b.run(actions::TOGGLE, &[("point", "rule1")]), b.value("rule1")), (DONE, Some(Value::Boolean(false))));
        set(&mut b, "temp", "30");
        set(&mut b, "temp", "10");
        assert_eq!(b.run(actions::SET, &[("point", "rule1"), ("value", "true")]), DONE);
        assert_eq!(b.run(actions::UPDATE, &[("item", "rule1"), ("value", "15")]), DONE);
        b.pass(0);
        assert_eq!(said(&b).len(), 1);
        set(&mut b, "temp", "15");
        set(&mut b, "temp", "14");
        assert_eq!(said(&b).len(), 2);
        assert_eq!(b.config()["rules"][0]["on"], true);
    }

    #[test]
    fn a_lost_value_is_not_judged() {
        let mut b = bench(json!([say("rule1", "temp", "above", "28", "더워요")]));
        let variables = |temp: &str| VariablesFactory.source(&json!({ "variables": [{ "id": "temp", "kind": "number", "value": temp }] }));
        b.0.remove("ds2");
        b.pass(0);
        b.0.add("ds2", variables("20"));
        b.pass(0);
        assert!(said(&b).is_empty());
        // 없는 동안 넘어 있었으면 돌아왔을 때 안다.
        b.0.remove("ds2");
        b.0.add("ds2", variables("35"));
        b.pass(0);
        assert_eq!(said(&b).len(), 1);
        b.0.remove("ds2");
        b.pass(0);
        b.0.add("ds2", variables("36"));
        b.pass(0);
        assert_eq!(said(&b).len(), 1, "끊겼다 돌아온 것은 새로 넘은 것이 아니다");
    }

    #[test]
    fn rules_that_call_each_other_stop_alone() {
        let flip = |id: &str, test: &str, value: bool| {
            json!({ "id": id, "on": true, "source": "ds2", "point": "x", "test": test, "target": "ds2", "action": "set", "args": { "point": "x", "value": value } })
        };
        let mut b = bench(json!([flip("rule1", "on", false), flip("rule2", "off", true), say("rule3", "y", "on", "", "y")]));
        set(&mut b, "x", "true");
        for _ in 0..200 {
            b.0.pump(corathing_sdk::corathing_runtime::Now { utc: super::super::bench::START, elapsed: Duration::ZERO });
        }
        assert!(!b.0.take_events().iter().any(|e| matches!(e, Event::Broken { .. })), "데이터소스째 멈추지 않는다");
        let on: Vec<Json> = b.config()["rules"].as_array().unwrap().iter().map(|r| r["on"].clone()).collect();
        assert_eq!(on.iter().filter(|on| **on == json!(false)).count(), 1, "{on:?}");
        assert_eq!(on[2], true);
        assert!(b.state().status.as_ref().unwrap().contains("20번 넘게"));
        assert_eq!(said(&b).len(), 1, "껐다고 알린다: {:?}", said(&b));
        set(&mut b, "y", "true");
        assert_eq!(said(&b).last().unwrap(), "y", "다른 규칙은 계속 돈다");
        // 다시 켜면 처음부터 센다.
        let off = if on[0] == json!(false) { "rule1" } else { "rule2" };
        assert_eq!(b.run(actions::TOGGLE, &[("item", off)]), DONE);
        assert_eq!(b.state().status, None);
    }

    #[test]
    fn often_is_counted_by_the_minute() {
        let mut b = bench(json!([say("rule1", "x", "on", "", "x")]));
        for _ in 0..50 {
            set(&mut b, "x", "true");
            set(&mut b, "x", "false");
            b.pass(4);
        }
        assert_eq!((said(&b).len(), b.value("rule1")), (50, Some(Value::Boolean(true))));
    }

    #[test]
    fn every_test_reads_its_own_kind() {
        let holds = |test: &str, value: &str, now: Value| {
            let mut rule = Rule::default();
            rule.apply(&texts(&args(&[("test", test), ("value", value)]))).unwrap();
            rule.holds(&now)
        };
        let text = |t: &str| Value::Text(t.into());
        assert_eq!(holds("equal", "게임", text("게임")), Ok(true));
        assert_eq!(holds("equal", "5.0", Value::Number(5.0)), Ok(true));
        assert_eq!(holds("equal", "켬", Value::Boolean(true)), Ok(true));
        assert_eq!(holds("equal", "아무거나", Value::Boolean(false)), Ok(false));
        assert_eq!((holds("on", "", Value::Boolean(true)), holds("off", "", Value::Boolean(true))), (Ok(true), Ok(false)));
        assert!(holds("above", "3", text("게임")).is_err() && holds("on", "", text("게임")).is_err());
    }

    #[test]
    fn rules_are_written_step_by_step() {
        let mut b = bench(json!([]));
        assert_eq!(problems(&collection().fields), Vec::<String>::new());
        assert_eq!(b.actions(), ["set", "toggle", "run", "add", "update", "remove"]);
        assert_eq!(b.run(actions::ADD, &[(actions::COLLECTION, RULES), ("name", corathing_sdk::live::NEW_ITEM_NAME)]), DONE);
        assert_eq!((b.titles(RULES), b.value("rule1"), b.state().status.clone()), (vec!["rule1".to_string()], Some(Value::Boolean(false)), None));
        let update = |b: &mut Bench, key: &str, value: &str| assert_eq!(b.run(actions::UPDATE, &[("item", "rule1"), (key, value)]), DONE);
        assert_eq!(failed(b.run(actions::RUN, &[("item", "rule1")])), "시킬 일을 골라 주세요");
        update(&mut b, "on", "true");
        assert_eq!(b.state().status.as_deref(), Some("rule1: 지켜볼 값을 골라 주세요"));
        for (key, value) in [("name", "더위"), ("source", "ds2"), ("point", "temp"), ("target", "host"), ("action", "notify"), ("args", r#"{"text":"{value}도"}"#)] {
            update(&mut b, key, value);
        }
        assert_eq!(b.state().status.as_deref(), Some("더위: 기준 값을 숫자로 적어 주세요"));
        update(&mut b, "value", "28");
        assert_eq!(b.state().status, None);
        assert_eq!(b.run(actions::RUN, &[("item", "rule1")]), Status::Done(Some("'더위' 를 시켰어요".into())));
        b.pass(0);
        assert_eq!(said(&b), ["20도"], "지금 값으로 해 본다");

        update(&mut b, "test", "on");
        update(&mut b, "point", "fan");
        update(&mut b, "test", "above");
        update(&mut b, "action", "other");
        let rule = b.config()["rules"][0].clone();
        assert_eq!((&rule["action"], &rule["args"], &rule["value"]), (&json!("other"), &Json::Null, &json!("28")), "일을 바꾸면 인자를 비운다");
        update(&mut b, "source", "ds9");
        assert_eq!(b.config()["rules"][0]["point"], "");
        assert_eq!(b.run(actions::REMOVE, &[("item", "rule1")]), DONE);
        assert_eq!((b.value("rule1"), failed(b.run(actions::TOGGLE, &[("point", "rule1")]))), (None, "'rule1' 규칙이 없어요".into()));
    }
}
