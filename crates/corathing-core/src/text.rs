//! 사람이 적은 글을 나누고 읽는 법.

/// 인자 글을 나눈다. 큰따옴표로 묶으면 띄어쓰기가 있어도 하나다.
pub fn split_args(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut has = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has {
                    out.push(std::mem::take(&mut current));
                    has = false;
                }
            }
            c => {
                current.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(current);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_keeps_quoted_parts() {
        assert_eq!(split_args(r#"-a "C:\My Files\x.txt"  b"#), ["-a", r"C:\My Files\x.txt", "b"]);
        assert_eq!(split_args(r#""""#), [""]);
        assert!(split_args("   ").is_empty());
    }
}
