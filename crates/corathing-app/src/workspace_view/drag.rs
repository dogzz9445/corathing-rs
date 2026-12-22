//! 끌기: 옮기기·크기 바꾸기·사각형 고르기에서 놓일 자리와 맞춤선을 셈한다. 화면을 그리지 않으므로 여기서 시험한다.

use corathing_sdk::corathing_core::board::{Rect, WidgetPlacement};
use corathing_sdk::corathing_core::guides::{self, Edges, Guide};
use gpui_kit::{Modifiers, Pixels, Point};

/// 이만큼 움직여야 끌기로 본다 (그 전에는 클릭).
pub(super) const DRAG_THRESHOLD: f32 = 3.0;

pub(super) enum DragKind {
    /// 고른 카드들을 함께 옮긴다. `anchor` 는 잡은 카드.
    Move { anchor: usize, indices: Vec<usize>, origins: Vec<Rect> },
    Resize { index: usize, origin: Rect },
    /// 빈 곳을 끌어 고르는 사각형. `start` 는 캔버스 좌표.
    Marquee { start: (i32, i32), additive: bool, base: Vec<usize> },
}

pub(super) struct Drag {
    pub(super) kind: DragKind,
    pub(super) start: Point<Pixels>,
    pub(super) delta: Point<Pixels>,
    pub(super) modifiers: Modifiers,
    /// 문턱을 넘게 움직였는지. 넘지 않으면 클릭으로 본다.
    pub(super) moved: bool,
    /// 끌지 않고 놓았을 때 할 일: 고른 것에서 빼기(Some(index)) 또는 이것만 고르기.
    pub(super) click: ClickAction,
}

#[derive(Clone, Copy)]
pub(super) enum ClickAction {
    Nothing,
    SelectOnly(usize),
    Deselect(usize),
}

/// 끄는 중인 것을 지금 놓으면 생기는 일.
#[derive(Default)]
pub(super) struct DragPlan {
    pub(super) moving: Option<Moving>,
    /// 크기가 바뀌는 카드와 새 사각형.
    pub(super) resizing: Option<(usize, Rect)>,
    pub(super) guides: Vec<Guide>,
}

pub(super) struct Moving {
    pub(super) anchor: usize,
    pub(super) indices: Vec<usize>,
    pub(super) delta: (i32, i32),
    /// Ctrl: 원본은 두고 복제본을 놓는다.
    pub(super) copy: bool,
}

impl DragPlan {
    /// 카드를 지금 그릴 자리와, 끄는 카드인지.
    pub(super) fn shown(&self, index: usize, rect: Rect) -> (Rect, bool) {
        if let Some((i, resized)) = self.resizing
            && i == index
        {
            return (resized, true);
        }
        match &self.moving {
            Some(m) if m.indices.contains(&index) => {
                let (dx, dy) = if m.copy { (0, 0) } else { m.delta };
                (Rect { x: rect.x + dx, y: rect.y + dy, ..rect }, true)
            }
            _ => (rect, false),
        }
    }
}

pub(super) fn round(v: Pixels) -> i32 {
    f32::from(v).round() as i32
}

impl Drag {
    fn delta(&self) -> (i32, i32) {
        (round(self.delta.x), round(self.delta.y))
    }

    /// 옮길 때 실제로 쓸 거리. Shift 면 많이 움직인 쪽으로만, Alt 가 아니면 잡은 카드를 snap 에 맞춘다.
    fn move_delta(&self, anchor_origin: Rect, snap: u32) -> (i32, i32) {
        let (mut dx, mut dy) = self.delta();
        if self.modifiers.shift {
            if dx.abs() >= dy.abs() { dy = 0 } else { dx = 0 }
        }
        let snap = if self.modifiers.alt { 1 } else { snap };
        let target = Rect { x: anchor_origin.x + dx, y: anchor_origin.y + dy, ..anchor_origin }.normalized(snap);
        (target.x - anchor_origin.x, target.y - anchor_origin.y)
    }

    /// 크기를 바꿀 때의 사각형. Shift 는 비율 유지, Ctrl 은 가운데 기준.
    fn resized(&self, origin: Rect, snap: u32) -> Rect {
        let (mut dx, mut dy) = self.delta();
        if self.modifiers.shift && origin.height > 0 {
            let ratio = origin.width as f32 / origin.height as f32;
            // 많이 움직인 쪽을 따라간다.
            if (dx as f32).abs() >= (dy as f32 * ratio).abs() {
                dy = (dx as f32 / ratio).round() as i32;
            } else {
                dx = (dy as f32 * ratio).round() as i32;
            }
        }
        let grow = if self.modifiers.control { 2 } else { 1 };
        let width = (origin.width as i32 + dx * grow).max(1) as u32;
        let height = (origin.height as i32 + dy * grow).max(1) as u32;
        let (x, y) = if self.modifiers.control {
            (origin.x - (width as i32 - origin.width as i32) / 2, origin.y - (height as i32 - origin.height as i32) / 2)
        } else {
            (origin.x, origin.y)
        };
        let snap = if self.modifiers.alt { 1 } else { snap };
        Rect { x, y, width, height }.normalized(snap)
    }

    /// 옮길 거리와 맞춤선. 맞춤선은 Alt 가 아닐 때, Shift 로 막은 방향은 빼고 붙인다.
    fn plan_move(&self, widgets: &[WidgetPlacement], snap: u32) -> Option<((i32, i32), Vec<Guide>)> {
        let DragKind::Move { anchor, indices, origins } = &self.kind else { return None };
        if indices.is_empty() {
            return None;
        }
        let anchor_origin = indices.iter().position(|i| i == anchor).map(|p| origins[p]).unwrap_or(origins[0]);
        let (mut dx, mut dy) = self.move_delta(anchor_origin, snap);
        if self.modifiers.alt {
            return Some(((dx, dy), Vec::new()));
        }
        let group = Rect::bounds(origins.iter().copied())?;
        let group = Rect { x: group.x + dx, y: group.y + dy, ..group };
        let (raw_dx, raw_dy) = self.delta();
        let lock_y = self.modifiers.shift && raw_dx.abs() >= raw_dy.abs();
        let lock_x = self.modifiers.shift && !lock_y;
        let x_edges = if lock_x { Edges::NONE } else { Edges::ALL };
        let y_edges = if lock_y { Edges::NONE } else { Edges::ALL };
        // Ctrl 로 복제할 때는 원본도 맞춤 대상이다.
        let skip: &[usize] = if self.modifiers.control { &[] } else { indices };
        let snapped = guides::snap(group, x_edges, y_edges, &others(widgets, skip), guides::THRESHOLD);
        dx += snapped.dx;
        dy += snapped.dy;
        Some(((dx, dy), snapped.guides))
    }

    /// 크기를 바꿀 사각형과 맞춤선. 비율 유지·가운데 기준·Alt 일 때는 붙이지 않는다.
    fn plan_resize(&self, widgets: &[WidgetPlacement], snap: u32) -> Option<(usize, Rect, Vec<Guide>)> {
        let DragKind::Resize { index, origin } = &self.kind else { return None };
        let rect = self.resized(*origin, snap);
        if self.modifiers.alt || self.modifiers.shift || self.modifiers.control {
            return Some((*index, rect, Vec::new()));
        }
        let snapped = guides::snap(rect, Edges::END, Edges::END, &others(widgets, &[*index]), guides::THRESHOLD);
        let rect = Rect {
            width: (rect.width as i32 + snapped.dx).max(1) as u32,
            height: (rect.height as i32 + snapped.dy).max(1) as u32,
            ..rect
        }
        .normalized(1);
        Some((*index, rect, snapped.guides))
    }

    /// 지금 놓으면 어떻게 되는지. 화면에 그릴 때와 실제로 놓을 때 같은 계산을 쓴다.
    pub(super) fn plan(&self, widgets: &[WidgetPlacement], snap: u32) -> DragPlan {
        let mut plan = DragPlan::default();
        if let (DragKind::Move { anchor, indices, .. }, Some((delta, guides))) = (&self.kind, self.plan_move(widgets, snap)) {
            plan.moving = Some(Moving { anchor: *anchor, indices: indices.clone(), delta, copy: self.modifiers.control });
            plan.guides = guides;
        }
        if let Some((index, rect, guides)) = self.plan_resize(widgets, snap) {
            plan.resizing = Some((index, rect));
            plan.guides = guides;
        }
        plan
    }

    /// 옮기는 동안 잡은 카드 위에 보이는 글.
    pub(super) fn move_label(&self, target: Rect, moving: &Moving) -> String {
        let mut text = format!("x {}  y {}", target.x, target.y);
        if moving.indices.len() > 1 {
            text.push_str(&format!("  ·  {}개", moving.indices.len()));
        }
        self.add_notes(text, [(moving.copy, "복제"), (self.modifiers.shift, "한 방향"), (self.modifiers.alt, "맞춤 끔")])
    }

    /// 크기를 바꾸는 동안 보이는 글.
    pub(super) fn resize_label(&self, rect: Rect) -> String {
        let text = format!("{} × {}", rect.width, rect.height);
        let m = &self.modifiers;
        self.add_notes(text, [(m.shift, "비율 유지"), (m.control, "가운데 기준"), (m.alt, "맞춤 끔")])
    }

    fn add_notes(&self, mut text: String, notes: [(bool, &str); 3]) -> String {
        for (_, note) in notes.iter().filter(|(on, _)| *on) {
            text.push_str("  ·  ");
            text.push_str(note);
        }
        text
    }

    pub(super) fn marquee(&self) -> Option<Rect> {
        match &self.kind {
            DragKind::Marquee { start, .. } => {
                let (dx, dy) = self.delta();
                Some(Rect::from_points(*start, (start.0 + dx, start.1 + dy)))
            }
            _ => None,
        }
    }
}

/// 끄는 동안 맞춤에 쓸 다른 카드들: 보이고, 지금 움직이지 않는 카드.
fn others(widgets: &[WidgetPlacement], moving: &[usize]) -> Vec<Rect> {
    widgets
        .iter()
        .enumerate()
        .filter(|(i, w)| !w.hidden && !moving.contains(i))
        .map(|(_, w)| w.rect)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, px};
    use serde_json::Value;

    const FREE: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };

    fn board(rects: &[(i32, i32, u32, u32)]) -> Vec<WidgetPlacement> {
        rects.iter().map(|&(x, y, w, h)| WidgetPlacement::new("t", Rect::new(x, y, w, h), Value::Null)).collect()
    }

    fn drag(kind: DragKind, delta: (f32, f32), modifiers: Modifiers) -> Drag {
        let delta = point(px(delta.0), px(delta.1));
        Drag { kind, start: Point::default(), delta, modifiers, moved: true, click: ClickAction::Nothing }
    }

    fn move_all(widgets: &[WidgetPlacement], delta: (f32, f32), modifiers: Modifiers) -> Drag {
        let origins = widgets.iter().map(|w| w.rect).collect();
        drag(DragKind::Move { anchor: 0, indices: (0..widgets.len()).collect(), origins }, delta, modifiers)
    }

    #[test]
    fn shift_moves_along_the_longer_side_only() {
        let w = board(&[(100, 100, 100, 100)]);
        let plan = move_all(&w, (30.0, 12.0), Modifiers { shift: true, ..FREE }).plan(&w, 1);
        assert_eq!(plan.moving.unwrap().delta, (30, 0));
        let plan = move_all(&w, (12.0, -30.0), Modifiers { shift: true, ..FREE }).plan(&w, 1);
        assert_eq!(plan.moving.unwrap().delta, (0, -30));
    }

    #[test]
    fn alt_turns_off_grid_and_guides() {
        let mut w = board(&[(0, 0, 100, 100)]);
        let grid = move_all(&w, (13.0, 0.0), FREE).plan(&w, 8);
        assert_eq!(grid.moving.unwrap().delta, (16, 0));
        let free = move_all(&w, (13.0, 0.0), Modifiers { alt: true, ..FREE }).plan(&w, 8);
        assert_eq!(free.moving.unwrap().delta, (13, 0));

        // 옆 카드 왼쪽 끝(300)까지 4px 남기고 놓는다.
        w.push(WidgetPlacement::new("t", Rect::new(300, 300, 100, 100), Value::Null));
        let one = |modifiers| drag(DragKind::Move { anchor: 0, indices: vec![0], origins: vec![w[0].rect] }, (296.0, 0.0), modifiers);
        let snapped = one(FREE).plan(&w, 1);
        assert_eq!(snapped.moving.unwrap().delta, (300, 0));
        assert!(!snapped.guides.is_empty());
        let free = one(Modifiers { alt: true, ..FREE }).plan(&w, 1);
        assert_eq!(free.moving.unwrap().delta, (296, 0));
        assert!(free.guides.is_empty());
    }

    #[test]
    fn copying_leaves_the_original_in_place() {
        let w = board(&[(0, 0, 100, 100), (400, 400, 100, 100)]);
        let kind = || DragKind::Move { anchor: 0, indices: vec![0], origins: vec![w[0].rect] };
        let copy = drag(kind(), (150.0, 40.0), Modifiers { control: true, alt: true, ..FREE }).plan(&w, 1);
        assert_eq!(copy.shown(0, w[0].rect), (w[0].rect, true));
        assert_eq!(copy.moving.unwrap().delta, (150, 40));
        let moved = drag(kind(), (150.0, 40.0), Modifiers { alt: true, ..FREE }).plan(&w, 1);
        assert_eq!(moved.shown(0, w[0].rect), (Rect::new(150, 40, 100, 100), true));
        assert_eq!(moved.shown(1, w[1].rect), (w[1].rect, false));
    }

    #[test]
    fn resize_keeps_ratio_or_center() {
        let w = board(&[(100, 100, 200, 100)]);
        let resize = |modifiers| drag(DragKind::Resize { index: 0, origin: w[0].rect }, (40.0, 0.0), modifiers).plan(&w, 1).resizing.unwrap().1;
        assert_eq!(resize(FREE), Rect::new(100, 100, 240, 100));
        assert_eq!(resize(Modifiers { shift: true, ..FREE }), Rect::new(100, 100, 240, 120));
        assert_eq!(resize(Modifiers { control: true, ..FREE }), Rect::new(60, 100, 280, 100));
    }

    #[test]
    fn labels_say_which_keys_are_held() {
        let w = board(&[(0, 0, 100, 100), (400, 400, 100, 100)]);
        let d = move_all(&w, (10.0, 20.0), Modifiers { control: true, alt: true, ..FREE });
        let moving = d.plan(&w, 1).moving.unwrap();
        assert_eq!(d.move_label(Rect::new(10, 20, 100, 100), &moving), "x 10  y 20  ·  2개  ·  복제  ·  맞춤 끔");
        assert_eq!(d.resize_label(Rect::new(0, 0, 30, 40)), "30 × 40  ·  가운데 기준  ·  맞춤 끔");
    }
}
