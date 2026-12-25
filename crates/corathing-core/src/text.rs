//! 사람이 적은 글을 나누고 읽는 법.

/// 눈에 보이지 않거나 글의 방향을 바꾸는 글자를 `\u{202e}` 처럼 적는다. 남이 쓴 글을 그대로 보일 때 쓴다. 줄바꿈은 그대로 둔다.
pub fn in_plain_sight(text: &str) -> String {
    let hidden = |c: char| c.is_control() && c != '\n' || matches!(c, '\u{00ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}');
    text.chars().flat_map(|c| if hidden(c) { c.escape_unicode().collect::<Vec<_>>() } else { vec![c] }).collect()
}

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

    #[test]
    fn hidden_letters_are_written_out() {
        assert_eq!(in_plain_sight("한글 a\n\u{202e}exe.txt\u{200b}\r"), "한글 a\n\\u{202e}exe.txt\\u{200b}\\u{d}");
    }
}
