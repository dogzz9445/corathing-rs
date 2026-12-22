//! 보드(워크플로우 하나) 상태: 위젯을 픽셀 단위로 놓는다.
//!
//! - 위치와 크기는 1픽셀 단위다. `snap` 이 1보다 크면 놓을 때 그 간격에 맞춘다.
//! - 위젯끼리 겹쳐도 된다. 목록 순서가 레이어 순서다 (뒤가 위). 위젯마다 잠금·숨기기가 있다.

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
    /// 잠그면 옮기거나 크기를 바꿀 수 없다 (안의 내용은 그대로 쓴다).
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// 숨기면 보드에 그리지 않는다. 레이어 목록에는 남는다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// 같은 번호끼리 한 그룹이다 (함께 고르고 함께 옮긴다). 그룹 안의 그룹은 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// 레이어 순서를 바꾸는 방법 (파워포인트의 정렬 메뉴와 같다).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    /// 맨 앞으로 가져오기
    ToFront,
    /// 앞으로 가져오기 (한 칸)
    Forward,
    /// 뒤로 보내기 (한 칸)
    Backward,
    /// 맨 뒤로 보내기
    ToBack,
}

/// 고른 것들을 맞추는 방법 (파워포인트의 맞춤 메뉴). 고른 것 전체를 감싸는 사각형에 맞춘다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    /// 가로 가운데
    Center,
    Right,
    Top,
    /// 세로 가운데
    Middle,
    Bottom,
}

/// 같은 간격으로 늘어놓는 방향.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Distribute {
    Horizontal,
    Vertical,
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

impl WidgetPlacement {
    pub fn new(widget: &str, rect: Rect, state: Value) -> Self {
        WidgetPlacement { widget: widget.into(), rect, title: None, state, locked: false, hidden: false, group: None }
    }
}

impl Rect {
    /// 두 사각형을 감싸는 사각형.
    pub fn union(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect::new(x, y, (self.right().max(other.right()) - x) as u32, (self.bottom().max(other.bottom()) - y) as u32)
    }

    /// 두 점으로 만드는 사각형 (끌어서 고르는 영역).
    pub fn from_points(a: (i32, i32), b: (i32, i32)) -> Rect {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Rect::new(x0, y0, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32)
    }
}

/// `order[새 자리] = 옛 자리` 대로 목록을 섞는다. 개수가 다르면 그대로 둔다.
pub fn permute<T>(items: &mut Vec<T>, order: &[usize]) {
    if order.len() != items.len() {
        return;
    }
    let mut old: Vec<Option<T>> = items.drain(..).map(Some).collect();
    items.extend(order.iter().filter_map(|&i| old.get_mut(i).and_then(Option::take)));
}

/// `indices` 자리의 것을 목록에서 뺀다.
pub fn remove_indices<T>(items: &mut Vec<T>, indices: &[usize]) {
    let mut i = 0;
    items.retain(|_| {
        let keep = !indices.contains(&i);
        i += 1;
        keep
    });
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
        self.widgets.push(WidgetPlacement::new(widget, rect.normalized(self.snap), state));
        self.widgets.len() - 1
    }

    /// 여러 위젯을 같이 옮긴다. 잠긴 위젯은 그대로 둔다.
    /// 묶음 전체가 보드 밖(음수)으로 나가지 않게 맞춘다. 옮긴 위젯 수를 돌려준다.
    pub fn move_many(&mut self, indices: &[usize], dx: i32, dy: i32) -> usize {
        let movable: Vec<usize> =
            indices.iter().copied().filter(|&i| self.widgets.get(i).is_some_and(|w| !w.locked)).collect();
        if movable.is_empty() {
            return 0;
        }
        let min_x = movable.iter().map(|&i| self.widgets[i].rect.x).min().unwrap_or(0);
        let min_y = movable.iter().map(|&i| self.widgets[i].rect.y).min().unwrap_or(0);
        let dx = dx.max(-min_x);
        let dy = dy.max(-min_y);
        for &i in &movable {
            let r = &mut self.widgets[i].rect;
            r.x += dx;
            r.y += dy;
        }
        movable.len()
    }

    /// 레이어 순서를 바꾼다. 고른 위젯끼리의 순서는 그대로 둔다.
    /// 돌려주는 값 `order[새 자리] = 옛 자리` 로 다른 목록(화면 카드 등)도 같이 맞출 수 있다.
    pub fn arrange(&mut self, indices: &[usize], how: Arrange) -> Vec<usize> {
        let n = self.widgets.len();
        let picked = |i: usize| indices.contains(&i);
        let mut order: Vec<usize> = (0..n).collect();
        match how {
            Arrange::ToFront => {
                order.sort_by_key(|&i| picked(i));
            }
            Arrange::ToBack => {
                order.sort_by_key(|&i| !picked(i));
            }
            Arrange::Forward => {
                // 위(뒤쪽)부터 보면서, 고른 위젯을 바로 위의 고르지 않은 위젯과 바꾼다.
                for pos in (0..n.saturating_sub(1)).rev() {
                    if picked(order[pos]) && !picked(order[pos + 1]) {
                        order.swap(pos, pos + 1);
                    }
                }
            }
            Arrange::Backward => {
                for pos in 1..n {
                    if picked(order[pos]) && !picked(order[pos - 1]) {
                        order.swap(pos, pos - 1);
                    }
                }
            }
        }
        self.reorder(&order);
        order
    }

    /// `order[새 자리] = 옛 자리` 대로 위젯 순서를 바꾼다.
    pub fn reorder(&mut self, order: &[usize]) {
        permute(&mut self.widgets, order);
    }

    /// 위젯을 복제해 맨 위에 붙인다. 위치는 `dx`, `dy` 만큼 비킨다. 새 위젯의 자리를 돌려준다.
    /// 복제본은 잠금·숨기기를 물려받지 않는다.
    pub fn duplicate(&mut self, indices: &[usize], dx: i32, dy: i32) -> Vec<usize> {
        // 복제본끼리는 원본과 같은 모양의 새 그룹이 된다. 그룹 일부만 복제하면 그룹을 떼어 낸다.
        let mut next = self.next_group();
        let mut mapping: Vec<(u32, u32)> = Vec::new();
        let groups: Vec<Option<u32>> = indices
            .iter()
            .filter_map(|&i| self.widgets.get(i))
            .map(|w| {
                let g = w.group?;
                let copied = indices.iter().filter(|&&j| self.widgets.get(j).is_some_and(|o| o.group == Some(g))).count();
                if copied < 2 {
                    return None;
                }
                Some(match mapping.iter().find(|(old, _)| *old == g) {
                    Some((_, new)) => *new,
                    None => {
                        mapping.push((g, next));
                        next += 1;
                        next - 1
                    }
                })
            })
            .collect();
        let copies: Vec<WidgetPlacement> = indices
            .iter()
            .filter_map(|&i| self.widgets.get(i))
            .map(|w| {
                let mut copy = w.clone();
                copy.rect.x = (copy.rect.x + dx).max(0);
                copy.rect.y = (copy.rect.y + dy).max(0);
                copy.locked = false;
                copy.hidden = false;
                copy
            })
            .zip(groups)
            .map(|(mut copy, group)| {
                copy.group = group;
                copy
            })
            .collect();
        let start = self.widgets.len();
        self.widgets.extend(copies);
        (start..self.widgets.len()).collect()
    }

    /// 여러 위젯을 지운다. 지운 수를 돌려준다.
    pub fn remove_many(&mut self, indices: &[usize]) -> usize {
        let before = self.widgets.len();
        remove_indices(&mut self.widgets, indices);
        before - self.widgets.len()
    }

    /// `area` 와 겹치는, 보이는 위젯들 (끌어서 여러 개 고르기용).
    pub fn hit(&self, area: &Rect) -> Vec<usize> {
        self.widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.hidden && w.rect.overlaps(area))
            .map(|(i, _)| i)
            .collect()
    }

    fn next_group(&self) -> u32 {
        self.widgets.iter().filter_map(|w| w.group).max().map_or(1, |g| g + 1)
    }

    /// 고른 위젯을 한 그룹으로 묶는다 (두 개 이상). 이미 다른 그룹에 있던 것은 그 그룹 전체를 함께 묶는다.
    /// 새 그룹 번호를 돌려준다.
    pub fn group(&mut self, indices: &[usize]) -> Option<u32> {
        let members = self.expand_groups(indices);
        if members.len() < 2 {
            return None;
        }
        let id = self.next_group();
        for i in members {
            self.widgets[i].group = Some(id);
        }
        Some(id)
    }

    /// 고른 위젯이 들어 있는 그룹을 모두 푼다. 푼 위젯 수를 돌려준다.
    pub fn ungroup(&mut self, indices: &[usize]) -> usize {
        let members = self.expand_groups(indices);
        let mut count = 0;
        for i in members {
            if self.widgets[i].group.take().is_some() {
                count += 1;
            }
        }
        count
    }

    /// 고른 위젯에 같은 그룹의 위젯을 더한다 (순서: 처음 고른 순서, 더한 것은 뒤에).
    pub fn expand_groups(&self, indices: &[usize]) -> Vec<usize> {
        let mut out: Vec<usize> = indices.iter().copied().filter(|&i| i < self.widgets.len()).collect();
        let groups: Vec<u32> = out.iter().filter_map(|&i| self.widgets[i].group).collect();
        for (i, w) in self.widgets.iter().enumerate() {
            if w.group.is_some_and(|g| groups.contains(&g)) && !out.contains(&i) {
                out.push(i);
            }
        }
        out
    }

    /// 맞추기·늘어놓기의 단위: 그룹은 한 덩어리, 나머지는 하나씩. 잠긴 위젯이 든 덩어리는 뺀다.
    fn units(&self, indices: &[usize]) -> Vec<(Vec<usize>, Rect)> {
        let mut units: Vec<(Vec<usize>, Rect)> = Vec::new();
        let mut seen: Vec<u32> = Vec::new();
        for &i in indices {
            let Some(w) = self.widgets.get(i) else { continue };
            match w.group {
                Some(g) if seen.contains(&g) => continue,
                Some(g) => {
                    seen.push(g);
                    let members = self.expand_groups(&[i]);
                    let rect = members.iter().skip(1).fold(self.widgets[members[0]].rect, |r, &m| r.union(&self.widgets[m].rect));
                    units.push((members, rect));
                }
                None => units.push((vec![i], w.rect)),
            }
        }
        units.retain(|(members, _)| members.iter().all(|&m| !self.widgets[m].locked));
        units
    }

    fn shift_unit(&mut self, members: &[usize], dx: i32, dy: i32) {
        for &m in members {
            let r = &mut self.widgets[m].rect;
            r.x = (r.x + dx).max(0);
            r.y = (r.y + dy).max(0);
        }
    }

    /// 고른 것들을 감싸는 사각형의 한쪽에 맞춘다 (두 덩어리 이상). 움직인 덩어리 수를 돌려준다.
    pub fn align(&mut self, indices: &[usize], how: Align) -> usize {
        let units = self.units(indices);
        if units.len() < 2 {
            return 0;
        }
        let bounds = units.iter().skip(1).fold(units[0].1, |r, (_, u)| r.union(u));
        let mut moved = 0;
        for (members, r) in &units {
            let (dx, dy) = match how {
                Align::Left => (bounds.x - r.x, 0),
                Align::Right => (bounds.right() - r.right(), 0),
                Align::Center => ((bounds.x + bounds.width as i32 / 2) - (r.x + r.width as i32 / 2), 0),
                Align::Top => (0, bounds.y - r.y),
                Align::Bottom => (0, bounds.bottom() - r.bottom()),
                Align::Middle => (0, (bounds.y + bounds.height as i32 / 2) - (r.y + r.height as i32 / 2)),
            };
            if (dx, dy) != (0, 0) {
                self.shift_unit(members, dx, dy);
                moved += 1;
            }
        }
        moved
    }

    /// 처음과 끝 덩어리는 그대로 두고, 사이 간격이 같도록 늘어놓는다 (세 덩어리 이상).
    /// 덩어리가 겹칠 만큼 좁으면 간격은 0 보다 작아질 수 있다(파워포인트와 같다). 움직인 덩어리 수를 돌려준다.
    pub fn distribute(&mut self, indices: &[usize], how: Distribute) -> usize {
        let mut units = self.units(indices);
        if units.len() < 3 {
            return 0;
        }
        let horizontal = how == Distribute::Horizontal;
        let start = |r: &Rect| if horizontal { r.x } else { r.y };
        let length = |r: &Rect| if horizontal { r.width as i32 } else { r.height as i32 };
        units.sort_by_key(|(_, r)| (start(r), start(r) + length(r)));
        let first = start(&units[0].1);
        let last = units.iter().map(|(_, r)| start(r) + length(r)).max().unwrap_or(first);
        let total: i32 = units.iter().map(|(_, r)| length(r)).sum();
        let n = units.len() as i32;
        let gaps = last - first - total;
        let mut position = first;
        let mut moved = 0;
        for (k, (members, r)) in units.iter().enumerate() {
            let k = k as i32;
            // 나머지 픽셀은 앞쪽 간격부터 하나씩 나눠 준다.
            let target = if k == n - 1 { last - length(r) } else { position };
            let delta = target - start(r);
            if delta != 0 {
                let (dx, dy) = if horizontal { (delta, 0) } else { (0, delta) };
                self.shift_unit(members, dx, dy);
                moved += 1;
            }
            position = target + length(r) + gaps.div_euclid(n - 1) + i32::from(k < gaps.rem_euclid(n - 1));
        }
        moved
    }

    /// 위젯이 차지하는 전체 크기 (스크롤 영역용).
    pub fn extent(&self) -> (i32, i32) {
        self.widgets
            .iter()
            .fold((0, 0), |(w, h), p| (w.max(p.rect.right()), h.max(p.rect.bottom())))
    }

    /// 등록되지 않은 위젯은 건너뛰되 상태는 지우지 않는다 (플러그인이 빠져도 배치를 잃지 않게).
    pub fn known_widgets<'a>(
        &'a self,
        is_known: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a WidgetPlacement> + 'a {
        self.widgets.iter().filter(move |w| is_known(&w.widget))
    }

    /// 처음 실행할 때 들어 있는 두 번째 보드: 도구 위젯 모음.
    pub fn tools() -> Self {
        let w = |widget: &str, rect: Rect, state: Value| WidgetPlacement::new(widget, rect, state);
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
                w("basics.calendar", Rect::new(0, 316, 320, 250), Value::Null),
                w(
                    "basics.web_query",
                    Rect::new(652, 316, 248, 150),
                    serde_json::json!({ "urls": "https://www.google.com/search?q={query} | https://search.naver.com/search.naver?query={query}" }),
                ),
            ],
        }
    }

    /// 처음 실행할 때 들어 있는 세 번째 보드: 데이터소스에 붙은 위젯 모음 (`Workspace::sample_sources` 의 id 를 쓴다).
    pub fn linked() -> Self {
        let w = |widget: &str, rect: Rect, state: Value| WidgetPlacement::new(widget, rect, state);
        Board {
            name: "연결".into(),
            snap: 1,
            widgets: vec![
                w("basics.system_monitor", Rect::new(0, 0, 360, 236), serde_json::json!({ "source": "ds3" })),
                w("basics.value", Rect::new(376, 0, 220, 110), serde_json::json!({ "source": "ds3", "point": "cpu", "label": "CPU", "warn": 70, "critical": 90 })),
                w("basics.value", Rect::new(612, 0, 220, 110), serde_json::json!({ "source": "ds3", "point": "memory", "label": "메모리", "warn": 80, "critical": 95 })),
                w("basics.toggle", Rect::new(376, 126, 220, 110), serde_json::json!({ "source": "ds1", "point": "lights" })),
                w("basics.slider", Rect::new(612, 126, 300, 110), serde_json::json!({ "source": "ds1", "point": "brightness" })),
                w("basics.item_list", Rect::new(0, 252, 360, 220), serde_json::json!({ "source": "ds1", "collection": "variables" })),
                w("basics.text_input", Rect::new(376, 252, 300, 150), serde_json::json!({ "source": "ds1", "point": "message" })),
                w("basics.action", Rect::new(692, 252, 220, 110), serde_json::json!({ "source": "ds1", "action": "toggle", "label": "조명 켜고 끄기", "args": { "point": "lights" } })),
                w("basics.todo", Rect::new(376, 418, 300, 240), serde_json::json!({ "source": "ds2" })),
                w("basics.item_list", Rect::new(692, 378, 220, 160), serde_json::json!({ "source": "ds4", "collection": "apps" })),
            ],
        }
    }

    /// 처음 실행할 때 보이는 예제 보드.
    pub fn sample() -> Self {
        let w = |widget: &str, rect: Rect, state: Value| WidgetPlacement::new(widget, rect, state);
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

    fn boxes(rects: &[(i32, i32, u32, u32)]) -> Board {
        let mut b = Board::empty("t");
        for &(x, y, w, h) in rects {
            b.widgets.push(WidgetPlacement::new("basics.memo", Rect::new(x, y, w, h), Value::Null));
        }
        b
    }

    #[test]
    fn groups_select_together_and_duplicate_as_new_groups() {
        let mut b = boxes(&[(0, 0, 100, 100), (200, 0, 100, 100), (400, 0, 100, 100)]);
        assert_eq!(b.group(&[0]), None);
        assert_eq!(b.group(&[0, 1]), Some(1));
        assert_eq!(b.expand_groups(&[1]), vec![1, 0]);
        // 그룹에 든 것과 다른 것을 묶으면 그룹 전체가 새 그룹으로
        assert_eq!(b.group(&[0, 2]), Some(2));
        assert!(b.widgets.iter().all(|w| w.group == Some(2)));
        let copies = b.duplicate(&[0, 1, 2], 10, 10);
        assert!(copies.iter().all(|&i| b.widgets[i].group == Some(3)));
        let single = b.duplicate(&[0], 10, 10);
        assert_eq!(b.widgets[single[0]].group, None);
        assert_eq!(b.ungroup(&[1]), 3);
        assert_eq!(b.widgets[0].group, None);
        let text = serde_json::to_string(&b.widgets[3]).unwrap();
        assert!(text.contains("\"group\":3"));
        assert!(!serde_json::to_string(&b.widgets[0]).unwrap().contains("group"));
    }

    #[test]
    fn align_uses_selection_bounds_and_moves_groups_as_one() {
        let mut b = boxes(&[(10, 0, 100, 50), (50, 100, 200, 50), (300, 200, 50, 50), (400, 200, 50, 50)]);
        assert_eq!(b.align(&[0, 1], Align::Left), 1);
        assert_eq!(b.widgets[1].rect.x, 10);
        b.align(&[0, 1], Align::Right);
        assert_eq!((b.widgets[0].rect.right(), b.widgets[1].rect.right()), (210, 210));
        b.align(&[0, 1], Align::Center);
        assert_eq!(b.widgets[0].rect.x, 60);
        // 2·3 을 묶고 0 과 위쪽 맞추기: 그룹은 덩어리째 움직여 모양이 그대로
        b.group(&[2, 3]);
        b.widgets[3].rect.y = 230;
        b.align(&[0, 2], Align::Top);
        assert_eq!((b.widgets[2].rect.y, b.widgets[3].rect.y), (0, 30));
        b.align(&[0, 2], Align::Bottom);
        assert_eq!(b.widgets[0].rect.bottom(), b.widgets[3].rect.bottom());
        // 잠긴 것은 움직이지 않는다
        b.widgets[1].locked = true;
        assert_eq!(b.align(&[1, 0], Align::Middle), 0);
    }

    #[test]
    fn distribute_makes_equal_gaps() {
        let mut b = boxes(&[(0, 0, 100, 50), (130, 0, 60, 50), (400, 0, 100, 50), (250, 0, 40, 50)]);
        assert_eq!(b.distribute(&[0, 1], Distribute::Horizontal), 0);
        b.distribute(&[0, 1, 2, 3], Distribute::Horizontal);
        let mut xs: Vec<(i32, i32)> = b.widgets.iter().map(|w| (w.rect.x, w.rect.right())).collect();
        xs.sort();
        let gaps: Vec<i32> = xs.windows(2).map(|p| p[1].0 - p[0].1).collect();
        assert_eq!(xs[0].0, 0);
        assert_eq!(xs[3].1, 500);
        assert!(gaps.iter().max().unwrap() - gaps.iter().min().unwrap() <= 1, "{gaps:?}");
        let mut v = boxes(&[(0, 0, 50, 10), (0, 15, 50, 10), (0, 90, 50, 10)]);
        v.distribute(&[0, 1, 2], Distribute::Vertical);
        assert_eq!(v.widgets[1].rect.y, 45);
    }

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

    fn keys(board: &Board) -> Vec<&str> {
        board.widgets.iter().map(|w| w.widget.as_str()).collect()
    }

    fn abc() -> Board {
        let mut b = Board::empty("t");
        for k in ["a", "b", "c", "d"] {
            b.add_widget(k, Rect::new(100, 100, 100, 100), Value::Null);
        }
        b
    }

    #[test]
    fn arrange_to_front_and_back_keeps_relative_order() {
        let mut b = abc();
        let order = b.arrange(&[0, 2], Arrange::ToFront);
        assert_eq!(keys(&b), ["b", "d", "a", "c"]);
        assert_eq!(order, [1, 3, 0, 2]);
        b.arrange(&[2, 3], Arrange::ToBack);
        assert_eq!(keys(&b), ["a", "c", "b", "d"]);
    }

    #[test]
    fn arrange_one_step() {
        let mut b = abc();
        b.arrange(&[1], Arrange::Forward);
        assert_eq!(keys(&b), ["a", "c", "b", "d"]);
        b.arrange(&[3], Arrange::Forward);
        assert_eq!(keys(&b), ["a", "c", "b", "d"], "맨 위는 그대로");
        b.arrange(&[2, 3], Arrange::Backward);
        assert_eq!(keys(&b), ["a", "b", "d", "c"]);
        b.arrange(&[0], Arrange::Backward);
        assert_eq!(keys(&b), ["a", "b", "d", "c"], "맨 아래는 그대로");
    }

    #[test]
    fn move_many_skips_locked_and_stays_on_board() {
        let mut b = abc();
        b.widgets[1].locked = true;
        b.widgets[2].rect.x = 30;
        assert_eq!(b.move_many(&[0, 1, 2], -50, 5), 2);
        assert_eq!(b.widgets[0].rect, Rect::new(70, 105, 100, 100));
        assert_eq!(b.widgets[1].rect, Rect::new(100, 100, 100, 100));
        assert_eq!(b.widgets[2].rect, Rect::new(0, 105, 100, 100), "묶음이 0 에서 멈춤");
    }

    #[test]
    fn duplicate_and_remove_many() {
        let mut b = abc();
        b.widgets[0].locked = true;
        let new = b.duplicate(&[0, 2], 16, 16);
        assert_eq!(new, [4, 5]);
        assert_eq!(keys(&b), ["a", "b", "c", "d", "a", "c"]);
        assert!(!b.widgets[4].locked);
        assert_eq!(b.widgets[4].rect.x, 116);
        assert_eq!(b.remove_many(&[1, 4]), 2);
        assert_eq!(keys(&b), ["a", "c", "d", "c"]);
    }

    #[test]
    fn hit_ignores_hidden() {
        let mut b = Board::sample();
        b.widgets[0].hidden = true;
        let found = b.hit(&Rect::from_points((10, 10), (400, 20)));
        assert_eq!(found, [1]);
    }

    #[test]
    fn lock_and_hide_are_saved_only_when_set() {
        let mut b = abc();
        let plain = serde_json::to_string(&b).unwrap();
        assert!(!plain.contains("locked") && !plain.contains("hidden"));
        b.widgets[0].locked = true;
        b.widgets[1].hidden = true;
        let text = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&text).unwrap(), b);
    }

    #[test]
    fn unknown_widgets_are_skipped_but_kept() {
        let board = Board::sample();
        let shown = board.known_widgets(|key| key.starts_with("basics.")).count();
        assert_eq!(shown, board.widgets.len() - 1);
    }
}
