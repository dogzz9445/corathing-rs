//! 포인트·변수·항목의 id 규칙.

/// 쓸 수 있는 포인트 id 인지: 영문자로 시작하고 영문자·숫자·`_ - .` 만 (예: "lights", "room.temp").
pub fn valid(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// 겹치지 않는 새 id: `prefix` 뒤에 1, 2 … 를 붙여 `used` 에 없는 첫 이름.
pub fn next<'a>(prefix: &str, used: impl IntoIterator<Item = &'a str>) -> String {
    let used: Vec<&str> = used.into_iter().collect();
    (1..).map(|n| format!("{prefix}{n}")).find(|id| !used.contains(&id.as_str())).expect("안 쓴 번호가 있다")
}

/// `prefix` 뒤의 번호. 그 모양이 아니면 None (예: "ds12" → 12).
pub fn number(prefix: &str, id: &str) -> Option<u64> {
    let digits = id.strip_prefix(prefix)?;
    if digits.starts_with('+') { None } else { digits.parse().ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_csharp_rule() {
        assert!(valid("room.temp"));
        assert!(valid("a_b-c1"));
        assert!(!valid("1abc"));
        assert!(!valid("한글"));
        assert!(!valid(""));
    }

    #[test]
    fn next_skips_used() {
        assert_eq!(next("point", []), "point1");
        assert_eq!(next("ds", ["ds1", "ds3"]), "ds2");
        assert_eq!(next("보드 ", ["일상", "보드 1"]), "보드 2");
    }
}
