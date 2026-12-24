//! 장치 포인트 목록 고치기와 값 바꾸기. 소켓·시리얼·HTTP 장치가 같이 쓴다.
//! 포인트의 뜻과 읽기·쓰기 규칙은 `corathing_core::link` 에 있다.

use corathing_sdk::corathing_core::ids;
use corathing_sdk::corathing_core::link::{self, DevicePoint, DevicePoints};
use corathing_sdk::live::{Args, CollectionInfo, Item, LiveState, Value, ValueKind, actions, texts};

use super::common::{arg, new_item_fields};

/// 장치 포인트 항목 목록의 id.
pub const POINTS: &str = "points";

pub fn points_collection() -> CollectionInfo {
    CollectionInfo {
        id: POINTS.into(),
        name: "장치 포인트".into(),
        fields: link::point_fields(),
        item_actions: vec![],
        editable: true,
    }
}

pub fn point_items(defs: &[DevicePoint]) -> Vec<Item> {
    defs.iter()
        .map(|d| Item {
            id: d.id.clone(),
            title: if d.name.is_empty() { d.id.clone() } else { d.name.clone() },
            subtitle: Some(d.describe()),
            fields: d.fields(),
            active: false,
        })
        .collect()
}

/// add / update / remove / duplicate 를 장치 포인트 목록에 한다. 다른 액션이면 None.
/// `reserved` 는 그 데이터소스가 스스로 내는 포인트라 쓸 수 없는 id.
pub fn edit_points(defs: &mut Vec<DevicePoint>, reserved: &[&str], action: &str, args: &Args) -> Option<Result<(), String>> {
    let collection = arg(args, actions::COLLECTION);
    let item = arg(args, actions::ITEM);
    let index = defs.iter().position(|d| d.id == item);
    let result = match action {
        actions::ADD if collection.is_empty() || collection == POINTS => {
            let mut fields = new_item_fields(args);
            // 항목 목록 위젯은 id 칸에 이름을 적어 보낸다. id 로 쓸 수 없으면 새로 짓는다.
            let given = fields.remove("id").filter(|id| ids::valid(id) && !reserved.contains(&id.as_str()) && defs.iter().all(|d| d.id != *id));
            let id = given.unwrap_or_else(|| ids::next("point", defs.iter().map(|d| d.id.as_str())));
            let mut d = DevicePoint::new(&id);
            d.apply_fields(&fields).map(|_| defs.push(d))
        }
        actions::UPDATE | actions::REMOVE | actions::DUPLICATE if index.is_none() => {
            if collection.is_empty() && item.is_empty() {
                return None;
            }
            Err(format!("장치 포인트 '{item}' 가 없어요"))
        }
        actions::UPDATE => {
            let i = index?;
            let mut d = defs[i].clone();
            let mut fields = texts(args);
            fields.remove(actions::ITEM);
            d.apply_fields(&fields).and_then(|_| {
                if defs.iter().enumerate().any(|(j, o)| j != i && o.id == d.id) || reserved.contains(&d.id.as_str()) {
                    Err(format!("포인트 id '{}' 는 이미 있어요", d.id))
                } else {
                    defs[i] = d;
                    Ok(())
                }
            })
        }
        actions::REMOVE => {
            defs.remove(index?);
            Ok(())
        }
        actions::DUPLICATE => {
            let mut d = defs[index?].clone();
            d.id = ids::next("point", defs.iter().map(|d| d.id.as_str()));
            defs.push(d);
            Ok(())
        }
        _ => return None,
    };
    Some(result)
}

/// 바꿀 포인트와 넣을 값 글자를 정한다. `toggle` 이면 지금 값의 반대, 아니면 인자의 value.
/// `extra` 는 장치 포인트 말고도 바꿀 수 있는 포인트 (안내 글에 쓴다).
pub fn settable_value(
    devices: &DevicePoints,
    extra: &[&str],
    point: &str,
    toggle: bool,
    args: &Args,
    state: &LiveState,
) -> Result<(DevicePoint, String), String> {
    let Some(def) = devices.find(point) else {
        let own = devices.definitions().filter(|d| !d.set.is_empty()).map(|d| d.id.as_str());
        let settable: Vec<&str> = extra.iter().copied().chain(own).collect();
        return Err(format!("'{point}' 는 바꿀 수 없어요. 바꿀 수 있는 것: {}", settable.join(", ")));
    };
    if !toggle {
        return Ok((def.clone(), arg(args, actions::VALUE)));
    }
    if def.kind != ValueKind::Boolean {
        return Err(format!("'{point}' 는 참거짓 포인트가 아니라 뒤집을 수 없어요"));
    }
    match state.latest(point).and_then(Value::as_bool) {
        Some(current) => Ok((def.clone(), (!current).to_string())),
        None => Err(format!("'{point}' 의 지금 값을 아직 몰라요. set 으로 정해 주세요")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use corathing_sdk::live::args;

    #[test]
    fn edits_device_points() {
        let mut defs = vec![];
        let add = args(&[(actions::COLLECTION, POINTS), ("name", "새 항목")]);
        edit_points(&mut defs, &["status"], actions::ADD, &add).unwrap().unwrap();
        assert_eq!(defs[0].id, "point1");
        assert_eq!(defs[0].name, "");
        let up = args(&[(actions::ITEM, "point1"), ("id", "power"), ("set", "P {value}")]);
        edit_points(&mut defs, &["status"], actions::UPDATE, &up).unwrap().unwrap();
        assert_eq!(defs[0].id, "power");
        let reserved = args(&[(actions::ITEM, "power"), ("id", "status")]);
        assert!(edit_points(&mut defs, &["status"], actions::UPDATE, &reserved).unwrap().is_err());
        edit_points(&mut defs, &["status"], actions::DUPLICATE, &args(&[(actions::ITEM, "power")])).unwrap().unwrap();
        assert_eq!(defs.len(), 2);
        assert!(edit_points(&mut defs, &["status"], super::super::common::SEND, &Args::new()).is_none());
        assert!(edit_points(&mut defs, &["status"], actions::SET, &Args::new()).is_none());
    }

    /// 값 이름이 겹치면 안 되는 것은 데이터소스마다 다르다.
    #[test]
    fn each_kind_keeps_its_own_names() {
        use super::super::bench::{Bench, failed};
        use super::super::{http_device::HttpDeviceFactory, link::SocketFactory};
        let mut http = Bench::new(HttpDeviceFactory, serde_json::json!({}));
        let mut socket = Bench::new(SocketFactory, serde_json::json!({ "auto_connect": false }));
        let kinds = [(&mut http, ["online", "status", "response"], ["connected", "received"]), (&mut socket, ["connected", "received", "status"], ["online", "response"])];
        for (bench, taken, free) in kinds {
            bench.run(actions::ADD, &[(actions::COLLECTION, POINTS), ("id", taken[0])]);
            assert_eq!(bench.config()["points"][0]["id"], "point1", "쓸 수 없는 이름이면 새로 짓는다");
            for id in taken {
                assert!(failed(bench.run(actions::UPDATE, &[(actions::ITEM, "point1"), ("id", id)])).contains("이미 있어요"), "{id}");
            }
            for id in free {
                let before = bench.config()["points"][0]["id"].as_str().unwrap().to_string();
                bench.run(actions::UPDATE, &[(actions::ITEM, &before), ("id", id)]);
                assert_eq!(bench.config()["points"][0]["id"], id);
            }
        }
    }
}
