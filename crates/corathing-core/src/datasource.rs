//! 작업 공간에 저장되는 데이터소스 목록. 위젯은 `id` 로 데이터소스를 가리킨다.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 데이터소스 id 의 앞부분: `ds1`, `ds2` …
pub const SOURCE_PREFIX: &str = "ds";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataSourceDef {
    /// 바뀌지 않는 id. 위젯 설정의 `source` 에 이 값이 들어간다.
    pub id: String,
    /// 플러그인이 등록한 데이터소스 종류 (예: `basics.variables`).
    pub kind: String,
    pub name: String,
    /// 설정 모양의 버전. 플러그인이 모양을 바꾸면 올린다. 1 이면 파일에 적지 않는다.
    #[serde(default = "first_version", skip_serializing_if = "is_first_version")]
    pub version: u32,
    /// 종류마다 다른 설정. 데이터소스가 직접 해석한다 (변수 목록, 할 일 목록 등도 여기에 둔다).
    #[serde(default)]
    pub config: Value,
}

/// 파일에서 온 설정을 데이터소스로 띄우기 전에 플러그인이 살펴본 것 ([`crate::board_file`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vetted {
    /// 넣어도 되게 고친 설정. 스스로 시키는 것(규칙)은 꺼 둔다.
    pub config: Value,
    /// 이 설정이 실행하는 프로그램. 넣기 전에 사용자에게 글자 그대로 보인다. 스스로 하든 눌러서 하든 모두 적는다.
    pub runs: Vec<String>,
    /// 이 설정으로 생기는 값들의 id.
    pub points: Vec<String>,
    /// `points` 말고도 나중에 생기는 값이 있을 수 있다.
    pub more_points: bool,
    /// 사용자가 알아 둘 것. 설정 안의 자리부터 적는다 (`rules[0].on: …`).
    pub notes: Vec<String>,
}

impl Vetted {
    /// 살필 것이 없는 설정.
    pub fn new(config: Value) -> Self {
        Vetted { config, more_points: true, ..Default::default() }
    }

    /// 값이 이것뿐이다.
    pub fn points(mut self, points: impl IntoIterator<Item = impl Into<String>>) -> Self {
        (self.points, self.more_points) = (points.into_iter().map(Into::into).collect(), false);
        self
    }
}

pub(crate) fn first_version() -> u32 {
    1
}

pub(crate) fn is_first_version(version: &u32) -> bool {
    *version == 1
}

/// 저장된 설정을 지금 모양으로 옮긴다. `step(from, 설정)` 은 `from` 버전을 그다음 버전으로 바꾼다.
/// 옮기지 못하면 저장된 설정을 그대로 두어야 하므로 새 값만 돌려준다.
pub fn upgrade(saved: u32, now: u32, config: Value, step: impl Fn(u32, Value) -> Result<Value, String>) -> Result<Value, String> {
    if saved > now {
        return Err("더 새 버전의 플러그인이 저장한 설정이에요".into());
    }
    (saved.max(1)..now).try_fold(config, |config, from| step(from, config)).map_err(|e| format!("설정을 새 모양으로 옮기지 못했어요: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn upgrades_one_version_at_a_time() {
        let step = |from: u32, mut config: Value| {
            config["path"].as_array_mut().ok_or("path 가 없음")?.push(json!(from));
            Ok(config)
        };
        assert_eq!(upgrade(1, 4, json!({ "path": [] }), step), Ok(json!({ "path": [1, 2, 3] })));
        assert_eq!(upgrade(4, 4, json!({ "path": [] }), step), Ok(json!({ "path": [] })));
        assert!(upgrade(5, 4, json!({ "path": [] }), step).is_err());
        assert!(upgrade(1, 2, json!({}), step).unwrap_err().contains("path 가 없음"));
    }

    #[test]
    fn version_one_is_not_written() {
        let text = r#"{"id":"ds1","kind":"k","name":"n","config":{}}"#;
        let def: DataSourceDef = serde_json::from_str(text).unwrap();
        assert_eq!(def.version, 1);
        assert_eq!(serde_json::to_string(&def).unwrap(), text);
        assert!(serde_json::to_string(&DataSourceDef { version: 2, ..def }).unwrap().contains(r#""version":2"#));
    }
}
