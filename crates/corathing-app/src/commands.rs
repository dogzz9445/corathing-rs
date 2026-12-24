//! 빠른 실행 바의 버튼과 단축키가 시키는 일: 시키고, 이름을 짓는다.

use corathing_sdk::corathing_core::field::{Field, FieldKind};
use corathing_sdk::corathing_core::quick::SavedCommand;
use corathing_sdk::live::{self, Outcome, Value, ValueKind, host};
use gpui_kit::{App, SharedString};
use serde_json::Value as Json;
use std::time::Duration;

use crate::{host as desk, notices};

/// 일을 시킨다. 바로 실패하면 까닭을 돌려준다. 오래 걸리는 일이 나중에 실패하면 `label` 과 함께 알림으로 알린다.
/// 먼저 묻는 일이면 본 창을 앞으로 가져와서 묻는다.
pub fn run(label: &str, command: &SavedCommand, cx: &mut App) -> Result<(), String> {
    if command.source.is_empty() || command.action.is_empty() {
        return Err("시킬 일을 아직 고르지 않았어요. 설정에서 골라 주세요".into());
    }
    let outcome = live::invoke(cx, &command.source, &command.action, &live::args_from_json(&Json::Object(command.args.clone())));
    if let Some(problem) = outcome.problem() {
        return Err(problem);
    }
    if outcome.running() {
        if live::pending_question(cx).is_some_and(|q| !q.from_source) {
            cx.defer(desk::show_main);
        }
        tell_later(label.to_string(), outcome, cx);
    }
    Ok(())
}

/// 결과를 볼 창이 없는 곳(단축키)에서 시킨다. 실패는 모두 알림으로 알린다.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn run_unseen(label: &str, command: &SavedCommand, cx: &mut App) {
    if let Err(problem) = run(label, command, cx) {
        notices::show(failed(label, &problem), cx);
    }
}

pub fn failed(label: &str, problem: &str) -> String {
    format!("{label}: 하지 못했어요. {problem}")
}

fn tell_later(label: String, outcome: Outcome, cx: &mut App) {
    cx.spawn(async move |cx| {
        while outcome.running() {
            cx.background_executor().timer(Duration::from_millis(200)).await;
        }
        if let Some(problem) = outcome.problem() {
            cx.update(|cx| notices::show(failed(&label, &problem), cx));
        }
    })
    .detach();
}

/// 버튼 위에 작게 보이는 종류.
pub fn kind_label(command: &SavedCommand, cx: &App) -> SharedString {
    if command.source != host::ID {
        return live::name(cx, &command.source).unwrap_or_else(|| "없음".into()).into();
    }
    match command.action.as_str() {
        host::OPEN => opened_kind(command.text(host::TARGET)).into(),
        host::RUN => "앱".into(),
        host::COPY => "복사".into(),
        host::NOTIFY => "알림".into(),
        host::SHOW => "창".into(),
        host::QUICK_BAR => "바".into(),
        host::BOARD => "보드".into(),
        host::ADD_CARD => "카드".into(),
        _ => "모름".into(),
    }
}

/// 여는 것의 종류. 파일이 실제로 있는지는 보지 않는다 (네트워크 폴더면 그릴 때마다 느려진다).
fn opened_kind(target: &str) -> &'static str {
    let last = target.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or("");
    match target {
        "" => "열기",
        _ if target.contains("://") || target.starts_with("mailto:") => "링크",
        _ if last.trim_start_matches('.').contains('.') => "파일",
        _ => "폴더",
    }
}

/// 무슨 일인지 한 줄로: "내 변수 · 켜고 끄기 · 조명".
pub fn describe(command: &SavedCommand, cx: &App) -> String {
    if command.source.is_empty() || command.action.is_empty() {
        return "시킬 일을 골라 주세요".into();
    }
    let Some(source) = live::name(cx, &command.source) else { return format!("데이터소스 '{}' 가 없어요", command.source) };
    let Some(info) = live::actions_of(cx, &command.source).into_iter().find(|a| a.id == command.action) else {
        return format!("{source} · '{}' 는 할 수 없는 일이에요", command.action);
    };
    let mut parts = if command.source == host::ID { vec![info.name] } else { vec![source, info.name] };
    parts.extend(info.params.iter().filter_map(|field| command.args.get(&field.id).map(|value| arg_name(command, field, value, cx))));
    parts.join(" · ")
}

/// 인자의 보이는 이름. 고른 것이 없어졌으면 저장된 값을 그대로 보인다.
fn arg_name(command: &SavedCommand, field: &Field, value: &Json, cx: &App) -> String {
    let text = Value::from_json(value).to_arg();
    let hub = live::hub(cx, &command.source);
    let state = hub.as_ref().map(|h| &h.read(cx).state);
    let found = match &field.kind {
        FieldKind::Choice { .. } => field.fixed_choices().into_iter().find(|(v, _)| v == value).map(|(_, name)| name),
        FieldKind::Point { .. } => state.and_then(|s| s.point(&text)).map(|p| p.name.clone()),
        FieldKind::Item { collection } => state.and_then(|s| s.items(collection).iter().find(|i| i.id == text)).map(|i| i.title.clone()),
        FieldKind::ValueOf { point } => state.and_then(|s| s.point(command.text(point))).and_then(|p| match p.kind {
            ValueKind::Boolean => Some(if value == &Json::Bool(true) { "켬" } else { "끔" }.to_string()),
            _ => p.choices.iter().find(|c| c.value == text).map(|c| c.name.clone()),
        }),
        _ => None,
    };
    found.unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_opened_is_told_from_the_text() {
        for (target, kind) in [
            ("https://example.com/a.txt", "링크"),
            ("mailto:me@example.com", "링크"),
            (r"C:\My Files\a.txt", "파일"),
            (r"C:\Users\me\Documents\", "폴더"),
            ("/home/me/.config", "폴더"),
            ("", "열기"),
        ] {
            assert_eq!(opened_kind(target), kind, "{target}");
        }
    }
}
