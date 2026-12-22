//! 맞춤선: 끄는 카드가 다른 카드의 가장자리·가운데와 가까우면 거기에 붙이고, 그 자리에 안내선을 그린다.
//!
//! 파워포인트의 "스마트 가이드" 와 같다. 화면과 상관없는 계산만 여기에 둔다.

use crate::board::Rect;

/// 붙을 거리 (px). 이보다 가까우면 붙는다.
pub const THRESHOLD: i32 = 6;

/// 사각형에서 맞춤에 쓸 자리. 옮길 때는 셋 다, 크기를 바꿀 때는 끝만 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edges {
    pub start: bool,
    pub center: bool,
    pub end: bool,
}

impl Edges {
    pub const ALL: Edges = Edges { start: true, center: true, end: true };
    pub const END: Edges = Edges { start: false, center: false, end: true };
    pub const NONE: Edges = Edges { start: false, center: false, end: false };

    fn pick(self, start: i32, len: u32) -> Vec<i32> {
        let mut out = Vec::new();
        if self.start {
            out.push(start);
        }
        if self.center {
            out.push(start + len as i32 / 2);
        }
        if self.end {
            out.push(start + len as i32);
        }
        out
    }
}

/// 안내선 하나. `vertical` 이면 x = `pos` 인 세로선이 y `from`..`to` 에 그려진다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guide {
    pub vertical: bool,
    pub pos: i32,
    pub from: i32,
    pub to: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapped {
    /// 붙이려고 더 옮길 거리.
    pub dx: i32,
    pub dy: i32,
    pub guides: Vec<Guide>,
}

fn all_points(r: &Rect, horizontal: bool) -> [i32; 3] {
    if horizontal {
        [r.x, r.x + r.width as i32 / 2, r.right()]
    } else {
        [r.y, r.y + r.height as i32 / 2, r.bottom()]
    }
}

/// 가장 가까운 맞춤 거리 (THRESHOLD 안일 때만).
fn nearest(mine: &[i32], others: &[Rect], horizontal: bool, threshold: i32) -> Option<i32> {
    let mut best: Option<i32> = None;
    for other in others {
        for target in all_points(other, horizontal) {
            for &m in mine {
                let d = target - m;
                if d.abs() <= threshold && best.is_none_or(|b| d.abs() < b.abs()) {
                    best = Some(d);
                }
            }
        }
    }
    best
}

/// `rect` 를 다른 사각형들에 붙인다. 가로(`x_edges`)와 세로(`y_edges`)를 따로 고른다.
pub fn snap(rect: Rect, x_edges: Edges, y_edges: Edges, others: &[Rect], threshold: i32) -> Snapped {
    let dx = nearest(&x_edges.pick(rect.x, rect.width), others, true, threshold).unwrap_or(0);
    let dy = nearest(&y_edges.pick(rect.y, rect.height), others, false, threshold).unwrap_or(0);
    let moved = Rect { x: rect.x + dx, y: rect.y + dy, ..rect };
    let mut guides: Vec<Guide> = Vec::new();
    let mut add = |guide: Guide| {
        if let Some(g) = guides.iter_mut().find(|g| g.vertical == guide.vertical && g.pos == guide.pos) {
            g.from = g.from.min(guide.from);
            g.to = g.to.max(guide.to);
        } else {
            guides.push(guide);
        }
    };
    let my_x = x_edges.pick(moved.x, moved.width);
    let my_y = y_edges.pick(moved.y, moved.height);
    for other in others {
        for target in all_points(other, true) {
            if my_x.contains(&target) {
                add(Guide {
                    vertical: true,
                    pos: target,
                    from: moved.y.min(other.y),
                    to: moved.bottom().max(other.bottom()),
                });
            }
        }
        for target in all_points(other, false) {
            if my_y.contains(&target) {
                add(Guide {
                    vertical: false,
                    pos: target,
                    from: moved.x.min(other.x),
                    to: moved.right().max(other.right()),
                });
            }
        }
    }
    Snapped { dx, dy, guides }
}

/// 여러 사각형을 감싸는 사각형.
pub fn union(rects: &[Rect]) -> Option<Rect> {
    let first = rects.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.right(), first.bottom());
    for r in &rects[1..] {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.right());
        y1 = y1.max(r.bottom());
    }
    Some(Rect::new(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_left_edge_to_neighbour_right_edge() {
        let other = Rect::new(0, 0, 100, 100);
        let s = snap(Rect::new(104, 200, 50, 50), Edges::ALL, Edges::ALL, &[other], THRESHOLD);
        assert_eq!((s.dx, s.dy), (-4, 0));
        assert_eq!(s.guides, [Guide { vertical: true, pos: 100, from: 0, to: 250 }]);
    }

    #[test]
    fn snaps_centers_and_picks_the_nearest() {
        let other = Rect::new(0, 0, 200, 100);
        // 가운데 x: 내 것 102+20=122 → 상대 100 은 너무 멀고, 왼쪽 102 → 100 이 2 로 가장 가깝다.
        let s = snap(Rect::new(102, 47, 40, 10), Edges::ALL, Edges::ALL, &[other], THRESHOLD);
        assert_eq!((s.dx, s.dy), (-2, -2), "왼쪽은 가운데(100)에, 세로 가운데는 50 에");
        assert!(s.guides.iter().any(|g| g.vertical && g.pos == 100));
        assert!(s.guides.iter().any(|g| !g.vertical && g.pos == 50));
    }

    #[test]
    fn far_away_does_not_snap() {
        let s = snap(Rect::new(300, 300, 50, 50), Edges::ALL, Edges::ALL, &[Rect::new(0, 0, 100, 100)], THRESHOLD);
        assert_eq!(s, Snapped::default());
    }

    #[test]
    fn resize_uses_only_end_edges() {
        let other = Rect::new(300, 0, 100, 100);
        // 왼쪽 296 은 붙으면 안 되고, 오른쪽 끝 397 → 400 에 붙는다.
        let s = snap(Rect::new(296, 150, 101, 50), Edges::END, Edges::NONE, &[other], THRESHOLD);
        assert_eq!((s.dx, s.dy), (3, 0));
        assert_eq!(s.guides.len(), 1);
    }

    #[test]
    fn union_covers_all() {
        assert_eq!(union(&[Rect::new(10, 10, 10, 10), Rect::new(50, 0, 10, 40)]), Some(Rect::new(10, 0, 50, 40)));
        assert_eq!(union(&[]), None);
    }
}
