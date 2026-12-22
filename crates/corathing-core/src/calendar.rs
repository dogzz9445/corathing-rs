//! 달력 계산 (그레고리력). 달력 위젯이 쓴다.

pub fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        _ => 28,
    }
}

/// 요일: 0 = 일요일 … 6 = 토요일 (Sakamoto 방법).
pub fn weekday(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    ((y + y / 4 - y / 100 + y / 400 + T[(month - 1) as usize] + day as i32).rem_euclid(7)) as u32
}

/// 달을 더하거나 뺀다.
pub fn add_months(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let index = year * 12 + month as i32 - 1 + delta;
    (index.div_euclid(12), (index.rem_euclid(12) + 1) as u32)
}

/// 달력 한 장: 주마다 7칸. `week_start` 요일(0 = 일요일, 1 = 월요일)부터. 이번 달이 아닌 칸은 None.
pub fn month_grid(year: i32, month: u32, week_start: u32) -> Vec<[Option<u32>; 7]> {
    let first = ((weekday(year, month, 1) + 7 - week_start % 7) % 7) as usize;
    let days = days_in_month(year, month) as usize;
    let mut weeks = Vec::new();
    let mut week = [None; 7];
    for cell in 0..first + days {
        if cell >= first {
            week[cell % 7] = Some((cell - first + 1) as u32);
        }
        if cell % 7 == 6 {
            weeks.push(week);
            week = [None; 7];
        }
    }
    if week.iter().any(Option::is_some) {
        weeks.push(week);
    }
    weeks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(weekday(2026, 12, 22), 2); // 화요일
        assert_eq!(weekday(2000, 1, 1), 6);
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(add_months(2026, 12, 1), (2027, 1));
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
        let grid = month_grid(2026, 12, 0);
        assert_eq!(grid[0], [None, None, Some(1), Some(2), Some(3), Some(4), Some(5)]);
        assert_eq!(grid.len(), 5);
        assert_eq!(grid.last().unwrap()[4], Some(31));
        let monday = month_grid(2026, 11, 1); // 11월 1일은 일요일
        assert_eq!(monday[0], [None, None, None, None, None, None, Some(1)]);
    }
}
