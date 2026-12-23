//! 플러그인 코드를 부를 때 panic 을 막는다.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// panic 이 나면 그 글을 Err 로 돌려준다.
pub fn catch<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|panic| message(&*panic))
}

fn message(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned());
    text.unwrap_or_else(|| "알 수 없는 오류".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catch_returns_the_panic_text() {
        assert_eq!(catch(|| 3), Ok(3));
        assert_eq!(catch(|| -> i32 { panic!("고장") }), Err("고장".into()));
        assert_eq!(catch(|| -> i32 { panic!("{}번 고장", 2) }), Err("2번 고장".into()));
    }
}
