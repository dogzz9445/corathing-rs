//! 보드(워크플로우 하나) 상태. 0단계에서는 위젯 배치만 다룬다.
//!
//! 나중에 C# 판의 상태 파일(cora-organizer-settings.json)을 읽는 변환기를 여기에 둔다.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Board {
    pub name: String,
    /// 격자 칸 수(가로).
    pub columns: u32,
    pub widgets: Vec<WidgetPlacement>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetPlacement {
    /// 플러그인이 등록한 위젯 key (예: `basics.memo`). 바뀌지 않는 이름이다.
    pub widget: String,
    pub column: u32,
    pub row: u32,
    pub width: u32,
    pub height: u32,
    /// 위젯마다 다른 옵션. 위젯이 직접 해석한다.
    #[serde(default)]
    pub state: Value,
}

impl Board {
    /// 등록되지 않은 위젯은 건너뛰되 상태는 지우지 않는다 (C# 판과 같은 규칙).
    pub fn known_widgets<'a>(
        &'a self,
        is_known: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a WidgetPlacement> + 'a {
        self.widgets.iter().filter(move |w| is_known(&w.widget))
    }

    /// 0단계 시험판이 처음 띄우는 보드.
    pub fn sample() -> Self {
        Board {
            name: "시험판".into(),
            columns: 4,
            widgets: vec![
                WidgetPlacement {
                    widget: "basics.memo".into(),
                    column: 0,
                    row: 0,
                    width: 2,
                    height: 2,
                    state: serde_json::json!({ "text": "한글 입력을 시험해 보세요." }),
                },
                WidgetPlacement {
                    widget: "basics.toggle".into(),
                    column: 2,
                    row: 0,
                    width: 1,
                    height: 1,
                    state: serde_json::json!({ "label": "조명", "on": false }),
                },
                WidgetPlacement {
                    widget: "missing.widget".into(),
                    column: 3,
                    row: 0,
                    width: 1,
                    height: 1,
                    state: Value::Null,
                },
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let board = Board::sample();
        let text = serde_json::to_string(&board).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&text).unwrap(), board);
    }

    #[test]
    fn unknown_widgets_are_skipped_but_kept() {
        let board = Board::sample();
        let shown: Vec<_> = board
            .known_widgets(|key| key.starts_with("basics."))
            .map(|w| w.widget.as_str())
            .collect();
        assert_eq!(shown, vec!["basics.memo", "basics.toggle"]);
        assert_eq!(board.widgets.len(), 3);
    }
}
