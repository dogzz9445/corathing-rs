//! 사용자 변수 데이터소스의 규칙 (C# 판 VariableDefinition / VariableValues).
//!
//! 변수 하나가 같은 id 의 포인트가 된다. 토글·슬라이더·글 입력 위젯이 `set`·`toggle` 로 바꾼다.

use serde::{Deserialize, Serialize};

use crate::live::{Args, CollectionInfo, FieldInfo, Item, PointInfo, Value, ValueKind, actions};

pub const COLLECTION: &str = "variables";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    /// 포인트 id. 영문자로 시작, 영문자·숫자·`_ - .` (예: "lights", "room.temp").
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: ValueKind,
    /// 지금 값을 글자로 ("true", "21.5", "글"). 비면 종류의 기본값.
    #[serde(default)]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Variables {
    #[serde(default)]
    pub variables: Vec<Variable>,
}

pub fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

impl Variable {
    pub fn display_name(&self) -> &str {
        self.name.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or(&self.id)
    }

    /// 저장된 값을 포인트 값으로. 종류와 맞지 않거나 범위 밖이면 오류 값.
    pub fn current(&self) -> Value {
        match self.check(&self.value) {
            Ok(v) => v,
            Err(e) => Value::Error(e),
        }
    }

    /// 글자를 이 변수의 값으로 해석한다. 숫자는 범위도 본다.
    pub fn check(&self, text: &str) -> Result<Value, String> {
        let value = Value::parse_as(self.kind, text)?;
        if let Value::Number(n) = value {
            if self.min.is_some_and(|m| n < m) || self.max.is_some_and(|m| n > m) {
                let show = |v: Option<f64>, inf: &str| v.map(|v| v.to_string()).unwrap_or(inf.into());
                return Err(format!("{n} 는 {}..{} 밖이에요", show(self.min, "-∞"), show(self.max, "∞")));
            }
        }
        Ok(value)
    }

    pub fn point(&self) -> PointInfo {
        PointInfo {
            id: self.id.clone(),
            name: self.display_name().to_string(),
            kind: self.kind,
            unit: self.unit.clone(),
            min: self.min,
            max: self.max,
            writable: true,
        }
    }

    fn to_item(&self) -> Item {
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("id".into(), self.id.clone());
        fields.insert("name".into(), self.name.clone().unwrap_or_default());
        fields.insert("kind".into(), self.kind.label().into());
        fields.insert("value".into(), self.value.clone());
        fields.insert("unit".into(), self.unit.clone().unwrap_or_default());
        fields.insert("min".into(), self.min.map(|v| v.to_string()).unwrap_or_default());
        fields.insert("max".into(), self.max.map(|v| v.to_string()).unwrap_or_default());
        let current = self.current();
        Item {
            id: self.id.clone(),
            title: self.display_name().to_string(),
            subtitle: Some(format!("{} · {}", self.kind.label(), crate::live::format(Some(&current), self.unit.as_deref(), None))),
            fields,
            active: current.as_bool().unwrap_or(false) && self.kind == ValueKind::Boolean,
        }
    }

    /// 항목 편집 인자로 바꾼다. 준 필드만 바꾼다.
    fn apply_fields(&mut self, args: &Args) -> Result<(), String> {
        let opt = |v: &String| if v.trim().is_empty() { None } else { Some(v.trim().to_string()) };
        let num = |v: &String| -> Result<Option<f64>, String> {
            if v.trim().is_empty() {
                Ok(None)
            } else {
                v.trim().parse::<f64>().map(Some).map_err(|_| format!("'{v}' 는 숫자가 아니에요"))
            }
        };
        if let Some(v) = args.get("name") {
            self.name = opt(v);
        }
        if let Some(v) = args.get("kind") {
            self.kind = ValueKind::parse(v).ok_or_else(|| format!("'{v}' 는 숫자·글자·참거짓 중 하나가 아니에요"))?;
        }
        if let Some(v) = args.get("unit") {
            self.unit = opt(v);
        }
        if let Some(v) = args.get("min") {
            self.min = num(v)?;
        }
        if let Some(v) = args.get("max") {
            self.max = num(v)?;
        }
        if let Some(v) = args.get("value") {
            self.value = v.trim().to_string();
        }
        Ok(())
    }
}

impl Variables {
    pub fn sample() -> Self {
        Variables {
            variables: vec![
                Variable { id: "lights".into(), name: Some("조명".into()), kind: ValueKind::Boolean, value: "true".into(), unit: None, min: None, max: None },
                Variable { id: "brightness".into(), name: Some("밝기".into()), kind: ValueKind::Number, value: "70".into(), unit: Some("%".into()), min: Some(0.0), max: Some(100.0) },
                Variable { id: "message".into(), name: Some("알림 문구".into()), kind: ValueKind::Text, value: "안녕하세요".into(), unit: None, min: None, max: None },
            ],
        }
    }

    pub fn find(&self, id: &str) -> Option<&Variable> {
        self.variables.iter().find(|v| v.id == id)
    }

    /// 쓸 수 있는 변수만 (id 가 틀렸거나 겹치면 빼고 이유를 남긴다).
    pub fn valid(&self, problems: &mut Vec<String>) -> Vec<&Variable> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for v in &self.variables {
            if !valid_id(&v.id) {
                problems.push(format!("변수 id '{}' 는 쓸 수 없어요 (영문자로 시작, 영문자·숫자·_ - . 만)", v.id));
            } else if !seen.insert(v.id.as_str()) {
                problems.push(format!("변수 id '{}' 가 두 번 있어요", v.id));
            } else {
                out.push(v);
            }
        }
        out
    }

    pub fn points(&self) -> Vec<PointInfo> {
        self.valid(&mut Vec::new()).into_iter().map(Variable::point).collect()
    }

    pub fn collection() -> CollectionInfo {
        CollectionInfo {
            id: COLLECTION.into(),
            name: "변수".into(),
            fields: vec![
                FieldInfo::new("id", "id", ValueKind::Text),
                FieldInfo::new("name", "이름", ValueKind::Text),
                FieldInfo::new("kind", "종류 (숫자·글자·참거짓)", ValueKind::Text),
                FieldInfo::new("value", "값", ValueKind::Text),
                FieldInfo::new("unit", "단위", ValueKind::Text),
                FieldInfo::new("min", "최소", ValueKind::Text),
                FieldInfo::new("max", "최대", ValueKind::Text),
            ],
            item_actions: vec![actions::TOGGLE.into()],
            editable: true,
        }
    }

    pub fn items(&self) -> Vec<Item> {
        self.variables.iter().map(Variable::to_item).collect()
    }

    /// `set`: point 의 값을 value 로. 종류·범위가 맞지 않으면 거절한다.
    pub fn set(&mut self, id: &str, text: &str) -> Result<Value, String> {
        let var = self.variables.iter_mut().find(|v| v.id == id).ok_or_else(|| format!("변수 '{id}' 가 없어요"))?;
        let value = var.check(text)?;
        var.value = value.to_arg();
        Ok(value)
    }

    /// `toggle`: 참거짓 변수를 뒤집는다.
    pub fn toggle(&mut self, id: &str) -> Result<Value, String> {
        let var = self.variables.iter().find(|v| v.id == id).ok_or_else(|| format!("변수 '{id}' 가 없어요"))?;
        if var.kind != ValueKind::Boolean {
            return Err(format!("'{id}' 는 참거짓 변수가 아니에요"));
        }
        let now = var.current().as_bool().unwrap_or(false);
        self.set(id, if now { "false" } else { "true" })
    }

    pub fn add(&mut self, args: &Args) -> Result<String, String> {
        let id = args.get("id").map(|s| s.trim().to_string()).unwrap_or_default();
        let id = if id.is_empty() {
            (1..).map(|n| format!("var{n}")).find(|c| self.find(c).is_none()).unwrap_or_default()
        } else {
            id
        };
        if !valid_id(&id) {
            return Err(format!("변수 id '{id}' 는 쓸 수 없어요 (영문자로 시작, 영문자·숫자·_ - . 만)"));
        }
        if self.find(&id).is_some() {
            return Err(format!("변수 id '{id}' 가 이미 있어요"));
        }
        let mut var = Variable { id: id.clone(), name: None, kind: ValueKind::Boolean, value: String::new(), unit: None, min: None, max: None };
        var.apply_fields(args)?;
        var.check(&var.value)?;
        self.variables.push(var);
        Ok(id)
    }

    pub fn update(&mut self, args: &Args) -> Result<(), String> {
        let id = args.get(actions::ITEM).cloned().unwrap_or_default();
        let pos = self.variables.iter().position(|v| v.id == id).ok_or_else(|| format!("변수 '{id}' 가 없어요"))?;
        let mut var = self.variables[pos].clone();
        if let Some(new_id) = args.get("id").map(|s| s.trim()).filter(|s| *s != id) {
            if !valid_id(new_id) || self.find(new_id).is_some() {
                return Err(format!("변수 id '{new_id}' 는 쓸 수 없거나 이미 있어요"));
            }
            var.id = new_id.to_string();
        }
        var.apply_fields(args)?;
        var.check(&var.value)?;
        self.variables[pos] = var;
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.variables.len();
        self.variables.retain(|v| v.id != id);
        before != self.variables.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::args;

    #[test]
    fn ids_follow_the_csharp_rule() {
        assert!(valid_id("room.temp"));
        assert!(valid_id("a_b-c1"));
        assert!(!valid_id("1abc"));
        assert!(!valid_id("한글"));
        assert!(!valid_id(""));
    }

    #[test]
    fn set_checks_kind_and_range() {
        let mut v = Variables::sample();
        assert_eq!(v.set("brightness", "55"), Ok(Value::Number(55.0)));
        assert!(v.set("brightness", "120").is_err());
        assert!(v.set("brightness", "abc").is_err());
        assert_eq!(v.find("brightness").unwrap().value, "55");
        assert_eq!(v.toggle("lights"), Ok(Value::Boolean(false)));
        assert!(v.toggle("brightness").is_err());
        assert!(v.set("nope", "1").is_err());
    }

    #[test]
    fn add_update_remove() {
        let mut v = Variables::default();
        assert_eq!(v.add(&args(&[("kind", "숫자"), ("value", "3"), ("min", "0")])), Ok("var1".into()));
        assert!(v.add(&args(&[("id", "var1")])).is_err());
        assert!(v.add(&args(&[("id", "x"), ("kind", "숫자"), ("value", "-1"), ("min", "0")])).is_err());
        v.update(&args(&[("item", "var1"), ("id", "speed"), ("unit", "km/h")])).unwrap();
        assert_eq!(v.find("speed").unwrap().unit.as_deref(), Some("km/h"));
        assert_eq!(v.points()[0].id, "speed");
        assert!(v.remove("speed"));
        assert!(v.points().is_empty());
    }

    #[test]
    fn invalid_or_duplicate_ids_are_skipped() {
        let mut v = Variables::sample();
        v.variables.push(v.variables[0].clone());
        v.variables.push(Variable { id: "9x".into(), ..v.variables[0].clone() });
        let mut problems = Vec::new();
        assert_eq!(v.valid(&mut problems).len(), 3);
        assert_eq!(problems.len(), 2);
    }
}
