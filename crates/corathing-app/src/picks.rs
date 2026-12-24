//! 데이터소스와 그 안의 것(값, 할 수 있는 일, 목록)을 고르는 칸에서 고를 수 있는 것들. 카드 설정과 데이터소스 창이 같이 쓴다.

use corathing_sdk::live;
use corathing_sdk::{Field, FieldKind};
use gpui_kit::App;

/// 고를 것 하나: (저장할 값, 보이는 이름).
pub type Pick = (String, String);

/// 데이터소스에서 고르는 칸인가.
pub fn is_picked(field: &Field) -> bool {
    matches!(field.kind, FieldKind::Source { .. } | FieldKind::Point { .. } | FieldKind::Action { .. } | FieldKind::Collection { .. })
}

/// 이 칸에서 고를 수 있는 것들. `value` 는 같은 묶음의 다른 칸에 지금 든 값이다.
/// 데이터소스를 먼저 골라야 하면 None.
pub fn choices(field: &Field, value: &dyn Fn(&str) -> String, cx: &App) -> Option<Vec<Pick>> {
    let of = |source: &str| Some(value(source)).filter(|id| !id.is_empty());
    let hub = |source: &str| live::hub(cx, &of(source)?);
    Some(match &field.kind {
        FieldKind::Source { kinds } => {
            live::list(cx).into_iter().filter(|(_, _, kind)| kinds.is_empty() || kinds.contains(kind)).map(|(id, name, _)| (id, name)).collect()
        }
        FieldKind::Point { source, filter } => {
            let hub = hub(source)?;
            let points = hub.read(cx).state.points();
            points.iter().filter(|p| filter.accepts(p.kind, p.writable)).map(|p| (p.id.clone(), p.name.clone())).collect()
        }
        FieldKind::Collection { source } => hub(source)?.read(cx).state.collections().iter().map(|c| (c.id.clone(), c.name.clone())).collect(),
        FieldKind::Action { source } => live::actions_of(cx, &of(source)?).into_iter().map(|a| (a.id, a.name)).collect(),
        _ => Vec::new(),
    })
}
