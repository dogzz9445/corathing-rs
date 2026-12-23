//! 어느 데이터소스에나 똑같이 적용하는 규칙: 목록에서 만드는 일, 인자 확인, 하기 전에 물을 글.

use corathing_core::field::Field;
use corathing_core::live::{ActionInfo, Args, CollectionInfo, LiveState, Value, ValueKind, actions};

/// 고칠 수 있는 목록이 하나면 항목을 더하고 고치고 지우는 일을 목록의 칸 설명에서 만들어 붙인다.
/// 고칠 수 있는 목록이 여러 개인 데이터소스는 어느 목록인지 알 수 있게 직접 적어야 한다.
pub fn with_item_actions(mut own: Vec<ActionInfo>, state: &LiveState) -> Vec<ActionInfo> {
    let editable: Vec<&CollectionInfo> = state.collections().iter().filter(|c| c.editable).collect();
    if let [collection] = editable[..] {
        for action in item_actions(collection) {
            if !own.iter().any(|a| a.id == action.id) {
                own.push(action);
            }
        }
    }
    own
}

fn item_actions(collection: &CollectionInfo) -> [ActionInfo; 3] {
    let item = || Field::item(actions::ITEM, &collection.name, &collection.id);
    let named = |what: &str| format!("{} {what}", collection.name);
    let fields = || collection.fields.clone();
    [
        ActionInfo::new(actions::ADD, &named("추가"), fields()),
        ActionInfo::new(actions::UPDATE, &named("고치기"), [vec![item()], fields()].concat()),
        ActionInfo::new(actions::REMOVE, &named("지우기"), vec![item()]),
    ]
}

/// 인자가 칸의 범위를 벗어났으면 그 까닭.
pub fn problem_in(args: &Args, info: &ActionInfo) -> Option<String> {
    info.params.iter().find_map(|field| field.check(&field.parse(&args.get(&field.id)?.to_arg())?).err())
}

/// 하기 전에 물을 글. 이미 그 상태거나 연결이 끊겨 어차피 할 수 없으면 묻지 않는다.
pub fn question(state: &LiveState, info: Option<&ActionInfo>, action: &str, args: &Args) -> Option<String> {
    if state.link().trouble().is_some() {
        return None;
    }
    if let Some(text) = info.and_then(|a| a.confirm.as_ref()) {
        let id = args.get(actions::ITEM).map(Value::to_arg).unwrap_or_default();
        let title = state.collections().iter().flat_map(|c| state.items(&c.id)).find(|i| i.id == id).map(|i| i.title.clone());
        return Some(text.replace("{item}", &title.unwrap_or(id)));
    }
    let point = args.get(actions::POINT)?.to_arg();
    let confirm = state.point(&point)?.confirm.as_ref()?;
    let now = state.latest(&point).and_then(Value::as_bool);
    let on = match action {
        actions::TOGGLE => !now.unwrap_or(false),
        actions::SET => Value::parse_as(ValueKind::Boolean, &args.get(actions::VALUE)?.to_arg()).ok()?.as_bool()?,
        _ => return None,
    };
    (now != Some(on)).then(|| if on { confirm.on.clone() } else { confirm.off.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use corathing_core::live::{Item, Link, PointInfo, args};

    fn obs(streaming: bool) -> LiveState {
        let mut state = LiveState::new();
        state.set_points(vec![
            PointInfo::new("streaming", "방송 중", ValueKind::Boolean).writable().confirm("시작할까요?", "끝낼까요?"),
            PointInfo::new("recording", "녹화 중", ValueKind::Boolean).writable(),
        ]);
        state.set_link(Link::Up { note: String::new() }, 0);
        state.publish("streaming", Value::Boolean(streaming), 0);
        state
    }

    fn asked(state: &LiveState, action: &str, value: Option<Value>) -> Option<String> {
        let mut args = args(&[(actions::POINT, "streaming")]);
        args.extend(value.map(|v| (actions::VALUE.to_string(), v)));
        question(state, None, action, &args)
    }

    #[test]
    fn asks_before_turning_a_guarded_value_on_or_off() {
        assert_eq!(asked(&obs(false), actions::TOGGLE, None), Some("시작할까요?".into()));
        assert_eq!(asked(&obs(true), actions::TOGGLE, None), Some("끝낼까요?".into()));
        // 예전 카드에는 글자로 저장되어 있다.
        assert_eq!(asked(&obs(false), actions::SET, Some(Value::Text("true".into()))), Some("시작할까요?".into()));
        assert_eq!(asked(&obs(true), actions::SET, Some(Value::Boolean(true))), None, "이미 그 상태");
        assert_eq!(question(&obs(false), None, actions::TOGGLE, &args(&[(actions::POINT, "recording")])), None);
        let mut lost = obs(true);
        lost.set_link(Link::Down { reason: "끊김".into() }, 1);
        assert_eq!(asked(&lost, actions::TOGGLE, None), None, "끊겨서 어차피 할 수 없다");
    }

    #[test]
    fn a_question_names_the_item() {
        let mut state = LiveState::new();
        let profiles = CollectionInfo { id: "profiles".into(), name: "프로필".into(), fields: vec![Field::text("name", "이름")], item_actions: vec![], editable: true };
        state.set_items("profiles", vec![Item { id: "p1".into(), title: "사무실".into(), subtitle: None, fields: Default::default(), active: false }]);
        state.set_collections(vec![profiles.clone()]);
        let apply = ActionInfo::new(actions::APPLY, "적용", vec![]).confirm("'{item}' 을 적용할까요?");
        assert_eq!(question(&state, Some(&apply), actions::APPLY, &args(&[(actions::ITEM, "p1")])), Some("'사무실' 을 적용할까요?".into()));
        // 항목을 고치는 일은 목록의 칸 설명에서 만든다.
        let made = item_actions(&profiles);
        assert_eq!(made.each_ref().map(|a| (a.name.as_str(), a.params.len())), [("프로필 추가", 1), ("프로필 고치기", 2), ("프로필 지우기", 1)]);
    }
}
