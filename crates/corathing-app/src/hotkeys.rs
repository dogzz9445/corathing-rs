//! 다른 앱을 쓰고 있을 때도 듣는 단축키의 목록. 운영체제에 거는 일은 [`crate::desktop`] 이 한다 (윈도우만).

use corathing_sdk::corathing_core::quick::{Hotkey, Kept, Keys, wanted};
use gpui_kit::{App, Global};

/// 단축키들. 설정창이 바꾸고, 본 창이 저장한다.
pub struct Hotkeys(pub Vec<Kept<Hotkey>>);
impl Global for Hotkeys {}

/// 설정창에서 새 단축키를 누르는 동안에는 걸어 둔 것을 놓는다. 그러지 않으면 누른 키가 창까지 오지 않는다.
#[derive(Default)]
pub struct Paused(#[cfg_attr(not(windows), allow(dead_code))] pub bool);
impl Global for Paused {}

/// 운영체제가 받아 주지 않은 단축키.
#[derive(Default)]
pub struct Refused(pub Vec<Keys>);
impl Global for Refused {}

pub fn list(cx: &App) -> Vec<Kept<Hotkey>> {
    cx.try_global::<Hotkeys>().map(|h| h.0.clone()).unwrap_or_default()
}

/// 줄마다 단축키를 쓸 수 없는 까닭.
pub fn problems(cx: &App) -> Vec<Option<String>> {
    let refused = |keys: &Keys| cx.try_global::<Refused>().is_some_and(|r| r.0.contains(keys));
    wanted(&list(cx))
        .into_iter()
        .map(|line| match line? {
            Err(problem) => Some(problem),
            Ok(keys) => refused(&keys).then(|| "다른 앱이 이미 쓰고 있어서 듣지 못해요".to_string()),
        })
        .collect()
}
