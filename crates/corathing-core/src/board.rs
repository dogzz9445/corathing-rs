//! 보드(워크플로우 하나) 상태: 위젯을 픽셀 단위로 놓는다.
//!
//! - 위치와 크기는 1픽셀 단위다. `snap` 이 1보다 크면 놓을 때 그 간격에 맞춘다.
//! - 위젯끼리 겹쳐도 된다. 목록 순서가 그리는 순서(뒤가 위)다. 레이어는 나중에.
//! - 나중에 C# 판의 상태 파일(cora-organizer-settings.json)을 읽는 변환기를 여기에 둔다.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 위젯이 가질 수 있는 가장 작은 크기 (px).
pub const MIN_WIDTH: u32 = 60;
pub const MIN_HEIGHT: u32 = 40;

fn default_snap() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Board {
    pub name: String,
    /// 놓을 때 맞출 간격 (px). 1 이면 맞추지 않는다.
    #[serde(default = "default_snap")]
    pub snap: u32,
    pub widgets: Vec<WidgetPlacement>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetPlacement {
    /// 플러그인이 등록한 위젯 key (예: `basics.memo`). 바뀌지 않는 이름이다.
    pub widget: String,
    pub rect: Rect,
    /// 사용자가 붙인 제목. 없으면 위젯 종류 이름을 보여 준다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 위젯마다 다른 옵션. 위젯이 직접 해석한다.
    #[serde(default)]
    pub state: Value,
}

/// 픽셀 단위 사각형.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    pub fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.x + other.width as i32
            && other.x < self.x + self.width as i32
            && self.y < other.y + other.height as i32
            && other.y < self.y + self.height as i32
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height as i32
    }

    pub fn right(&self) -> i32 {
        self.x + self.width as i32
    }

    /// 보드 안(0 이상), 최소 크기 이상, `snap` 간격에 맞춘 사각형.
    pub fn normalized(self, snap: u32) -> Rect {
        let snap = snap.max(1) as i32;
        let round = |v: i32| ((v as f32 / snap as f32).round() as i32) * snap;
        let round_len = |v: u32, min: u32| (round(v as i32).max(min as i32)) as u32;
        Rect {
            x: round(self.x).max(0),
            y: round(self.y).max(0),
            width: round_len(self.width, MIN_WIDTH),
            height: round_len(self.height, MIN_HEIGHT),
        }
    }
}

impl Board {
    pub fn empty(name: impl Into<String>) -> Self {
        Board { name: name.into(), snap: 1, widgets: Vec::new() }
    }

    /// 위젯을 옮기거나 크기를 바꾼다. 실제로 놓인 사각형을 돌려준다.
    pub fn place(&mut self, index: usize, rect: Rect) -> Option<Rect> {
        let snap = self.snap;
        let placement = self.widgets.get_mut(index)?;
        placement.rect = rect.normalized(snap);
        Some(placement.rect)
    }

    /// 새 위젯을 둘 자리: 위에서 아래, 왼쪽에서 오른쪽으로 `area_width` 안에서 처음 비는 곳.
    pub fn free_rect(&self, width: u32, height: u32, area_width: u32, gap: u32) -> Rect {
        let width = width.max(MIN_WIDTH);
        let height = height.max(MIN_HEIGHT);
        let step = 8;
        let max_x = area_width.saturating_sub(width) as i32;
        let mut y = 0;
        loop {
            let mut x = 0;
            while x <= max_x.max(0) {
                let padded = Rect::new(x - gap as i32, y - gap as i32, width + 2 * gap, height + 2 * gap);
                if self.widgets.iter().all(|w| !w.rect.overlaps(&padded)) {
                    return Rect::new(x, y, width, height).normalized(self.snap);
                }
                x += step;
            }
            y += step;
        }
    }

    pub fn add_widget(&mut self, widget: &str, rect: Rect, state: Value) -> usize {
        self.widgets.push(WidgetPlacement { widget: widget.into(), rect: rect.normalized(self.snap), title: None, state });
        self.widgets.len() - 1
    }

    /// 위젯이 차지하는 전체 크기 (스크롤 영역용).
    pub fn extent(&self) -> (i32, i32) {
        self.widgets
            .iter()
            .fold((0, 0), |(w, h), p| (w.max(p.rect.right()), h.max(p.rect.bottom())))
    }

    /// 등록되지 않은 위젯은 건너뛰되 상태는 지우지 않는다 (C# 판과 같은 규칙).
    pub fn known_widgets<'a>(
        &'a self,
        is_known: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a WidgetPlacement> + 'a {
        self.widgets.iter().filter(move |w| is_known(&w.widget))
    }

    /// 처음 실행할 때 들어 있는 두 번째 보드: 도구 위젯 모음.
    pub fn tools() -> Self {
        let w = |widget: &str, rect: Rect, state: Value| WidgetPlacement { widget: widget.into(), rect, title: None, state };
        Board {
            name: "도구".into(),
            snap: 1,
            widgets: vec![
                w("basics.clipboard", Rect::new(0, 0, 320, 300), serde_json::json!({ "keep": false })),
                w("basics.color", Rect::new(336, 0, 300, 196), Value::Null),
                w("basics.qr", Rect::new(652, 0, 248, 300), serde_json::json!({ "text": "https://corathing.com" })),
                w(
                    "basics.opener",
                    Rect::new(336, 212, 300, 188),
                    serde_json::json!({ "entries": [
                        { "kind": "link", "target": "https://github.com/dogzz9445/corathing-rs" },
                        { "kind": "link", "target": "https://corathing.com" }
                    ] }),
                ),
            ],
        }
    }

    /// 처음 실행할 때 보이는 예제 보드.
    pub fn sample() -> Self {
        let w = |widget: &str, rect: Rect, state: Value| WidgetPlacement { widget: widget.into(), rect, title: None, state };
        Board {
            name: "일상".into(),
            snap: 1,
            widgets: vec![
                w("basics.memo", Rect::new(0, 0, 360, 260), serde_json::json!({ "text": "한글 입력을 시험해 보세요." })),
                w("basics.todo", Rect::new(376, 0, 300, 260), serde_json::json!({ "items": [
                    { "text": "위젯 하나 추가해 보기", "done": false },
                    { "text": "카드 끌어서 옮겨 보기", "done": false },
                    { "text": "보드 둘러보기", "done": true }
                ] })),
                w("basics.timer", Rect::new(692, 0, 220, 124), serde_json::json!({ "minutes": 25 })),
                w("basics.toggle", Rect::new(692, 136, 220, 124), serde_json::json!({ "label": "조명", "on": true })),
                w("basics.slider", Rect::new(0, 276, 360, 110), serde_json::json!({ "label": "밝기", "value": 70 })),
                w("missing.widget", Rect::new(376, 276, 220, 110), Value::Null),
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
    fn place_is_pixel_exact_without_snap() {
        let mut board = Board::sample();
        assert_eq!(board.place(1, Rect::new(377, 3, 301, 255)), Some(Rect::new(377, 3, 301, 255)));
    }

    #[test]
    fn place_snaps_clamps_and_keeps_min_size() {
        let mut board = Board::sample();
        board.snap = 8;
        assert_eq!(board.place(1, Rect::new(13, -20, 301, 10)), Some(Rect::new(16, 0, 304, MIN_HEIGHT)));
        assert_eq!(board.place(99, Rect::new(0, 0, 100, 100)), None);
    }

    #[test]
    fn free_rect_avoids_existing_widgets() {
        let board = Board::sample();
        let rect = board.free_rect(200, 100, 1000, 16);
        let padded = Rect::new(rect.x - 16, rect.y - 16, rect.width + 32, rect.height + 32);
        assert!(board.widgets.iter().all(|w| !w.rect.overlaps(&padded)));
        assert!(rect.right() <= 1000);
    }

    #[test]
    fn overlap_rules() {
        let a = Rect::new(0, 0, 100, 100);
        assert!(a.overlaps(&Rect::new(99, 99, 10, 10)));
        assert!(!a.overlaps(&Rect::new(100, 0, 10, 10)));
    }

    #[test]
    fn unknown_widgets_are_skipped_but_kept() {
        let board = Board::sample();
        let shown = board.known_widgets(|key| key.starts_with("basics.")).count();
        assert_eq!(shown, board.widgets.len() - 1);
    }
}
