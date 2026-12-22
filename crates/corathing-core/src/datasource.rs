//! 작업 공간에 저장되는 데이터소스 목록. 위젯은 `id` 로 데이터소스를 가리킨다.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataSourceDef {
    /// 바뀌지 않는 id. 위젯 설정의 `source` 에 이 값이 들어간다.
    pub id: String,
    /// 플러그인이 등록한 데이터소스 종류 (예: `basics.variables`).
    pub kind: String,
    pub name: String,
    /// 종류마다 다른 설정. 데이터소스가 직접 해석한다 (변수 목록, 할 일 목록 등도 여기에 둔다).
    #[serde(default)]
    pub config: Value,
}

/// 겹치지 않는 새 id: `ds1`, `ds2` …
pub fn new_id<'a>(existing: impl Iterator<Item = &'a str> + Clone) -> String {
    (1..).map(|n| format!("ds{n}")).find(|c| existing.clone().all(|e| e != c)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_id_skips_used() {
        let used = ["ds1", "ds3"];
        assert_eq!(new_id(used.iter().copied()), "ds2");
    }
}
