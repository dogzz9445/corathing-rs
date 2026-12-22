//! 플러그인 코드를 부를 때 panic 을 막는 곳. 본체와 SDK 가 쓴다.
//!
//! GPUI 는 `cx.update` 안쪽에서 panic 이 나서 밖으로 빠져나가면 "고치는 중" 횟수를 되돌리지 못한다.
//! 그래서 되도록 플러그인 함수 바로 바깥에서 잡는다. 플러그인이 안에서 다시 `update` 를 부르다 panic 이 났으면
//! 화면이 더 바뀌지 않으므로, 그때는 저장할 시간을 두고 앱을 끝낸다 ([`run`]).

use std::any::Any;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::App;

/// 화면이 멈춘 채로 두는 시간. 그사이 본체가 2초마다 하는 저장이 한 번은 돈다.
const SAVE_TIME: Duration = Duration::from_secs(3);

/// panic 이 나면 그 글을 Err 로 돌려준다.
pub fn catch<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|panic| message(&*panic))
}

/// [`catch`] 와 같고, panic 뒤에도 GPUI 가 화면을 고치는지 확인한다. 못 고치면 앱을 끝낸다.
pub fn run<R>(cx: &mut App, f: impl FnOnce(&mut App) -> R) -> Result<R, String> {
    let result = catch(|| f(cx));
    if result.is_err() {
        quit_if_stuck(cx);
    }
    result
}

/// 미뤄 둔 일이 돌지 않으면 화면도 더는 바뀌지 않는다.
pub(crate) fn quit_if_stuck(cx: &mut App) {
    let ran = Rc::new(Cell::new(false));
    let mark = ran.clone();
    cx.defer(move |_| mark.set(true));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_TIME).await;
        if !ran.get() {
            eprintln!("플러그인 오류로 화면을 더 고칠 수 없어 앱을 끝낸다");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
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
