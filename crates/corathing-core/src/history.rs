//! 되돌리기·다시 하기 기록. 바꾸기 직전의 상태를 쌓아 둔다.

/// 기록을 얼마나 남길지.
pub const LIMIT: usize = 100;

#[derive(Debug, Clone)]
pub struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History { undo: Vec::new(), redo: Vec::new() }
    }
}

impl<T> History<T> {
    /// 바꾸기 직전 상태를 남긴다. 새로 바꾸면 "다시 하기" 는 사라진다.
    pub fn record(&mut self, before: T) {
        self.undo.push(before);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// 되돌릴 상태를 꺼낸다. `now` 는 다시 하기 쪽에 쌓는다.
    pub fn undo(&mut self, now: T) -> Option<T> {
        let before = self.undo.pop()?;
        self.redo.push(now);
        Some(before)
    }

    pub fn redo(&mut self, now: T) -> Option<T> {
        let after = self.redo.pop()?;
        self.undo.push(now);
        Some(after)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_round_trip() {
        let mut h = History::default();
        h.record(1);
        h.record(2);
        assert_eq!(h.undo(3), Some(2));
        assert_eq!(h.undo(2), Some(1));
        assert_eq!(h.undo(1), None);
        assert_eq!(h.redo(1), Some(2));
        assert_eq!(h.redo(2), Some(3));
        assert!(!h.can_redo());
    }

    #[test]
    fn new_change_drops_redo_and_limit_holds() {
        let mut h = History::default();
        h.record(1);
        h.undo(2);
        assert!(h.can_redo());
        h.record(5);
        assert!(!h.can_redo());
        for i in 0..(LIMIT + 10) {
            h.record(i);
        }
        let mut count = 0;
        while h.undo(0).is_some() {
            count += 1;
        }
        assert_eq!(count, LIMIT);
    }
}
