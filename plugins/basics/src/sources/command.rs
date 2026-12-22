//! 다른 프로그램을 돌려 출력을 받는다. 지표와 네트워크 프로필이 쓴다.

use std::time::Duration;

use super::common::truncate;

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

/// 명령을 돌려 표준 출력을 받는다. 시간이 넘으면 끝낸다.
pub fn run_command(command: &str, arguments: &str, timeout: Duration) -> Result<String, String> {
    run_with(command, Arguments::Split(arguments), timeout)
}

/// 인자를 나누지 않고 명령줄 그대로 넘긴다 (윈도우). PowerShell 스크립트처럼 따옴표가 많은 인자에 쓴다.
pub fn run_command_raw(command: &str, arguments: &str, timeout: Duration) -> Result<String, String> {
    run_with(command, Arguments::Raw(arguments), timeout)
}

enum Arguments<'a> {
    Split(&'a str),
    Raw(&'a str),
}

fn run_with(command: &str, arguments: Arguments, timeout: Duration) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut c = Command::new(command.trim());
    match arguments {
        Arguments::Split(a) => {
            c.args(split_args(a));
        }
        #[cfg(windows)]
        Arguments::Raw(a) => {
            use std::os::windows::process::CommandExt as _;
            c.raw_arg(a);
        }
        #[cfg(not(windows))]
        Arguments::Raw(a) => {
            c.args(split_args(a));
        }
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = c.spawn().map_err(|e| format!("'{}' 를 실행하지 못했어요: {e}", command.trim()))?;
    let mut stdout = child.stdout.take().ok_or("출력을 받지 못했어요")?;
    let mut stderr = child.stderr.take().ok_or("출력을 받지 못했어요")?;
    let out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} 초 안에 끝나지 않았어요", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    if status.success() {
        Ok(out)
    } else {
        Err(format!("종료 코드 {}: {}", status.code().unwrap_or(-1), truncate(err.trim(), 200)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_a_command() {
        #[cfg(unix)]
        {
            assert_eq!(run_command("echo", "hello there", Duration::from_secs(5)).unwrap().trim(), "hello there");
            assert!(run_command("false", "", Duration::from_secs(5)).is_err());
            assert!(run_command("sleep", "5", Duration::from_secs(1)).is_err());
        }
        assert!(run_command("no-such-command-xyz", "", Duration::from_secs(1)).is_err());
    }

    #[test]
    fn split_args_keeps_quoted_parts() {
        assert_eq!(split_args(r#"-a "C:\My Files\x.txt"  b"#), ["-a", r"C:\My Files\x.txt", "b"]);
        assert_eq!(split_args(r#""""#), [""]);
        assert!(split_args("   ").is_empty());
    }
}
