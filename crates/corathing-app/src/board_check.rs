//! `corathing --check-board 파일`: 창 없이 보드 파일의 틀린 곳을 알린다. 앱에서 "만들기" 전에 보는 것과 같다.

use std::path::Path;

use corathing_sdk::Registry;
use corathing_sdk::corathing_core::board_file::{Catalog, Existing, Plan, check};
use corathing_sdk::corathing_core::text::in_plain_sight;
use corathing_sdk::corathing_core::workspace::Workspace;
use corathing_sdk::live::host;

/// 프로그램이 끝날 때 줄 번호: 만들 수 있으면 0, 틀린 곳이 있으면 1, 파일을 읽지 못하면 2.
pub fn run(file: Option<&str>, registry: &Registry, workspace: Option<&Path>) -> i32 {
    let Some(file) = file else {
        println!("보드 파일을 적어 주세요: corathing --check-board 파일");
        return 2;
    };
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => {
            println!("파일을 읽지 못했어요: {e}");
            return 2;
        }
    };
    let (said, code) = match check(&text, registry, &saved_sources(registry, workspace)) {
        Ok(plan) => (told(&plan), 0),
        Err(problems) => (problems.join("\n"), 1),
    };
    println!("{}", in_plain_sight(&said));
    code
}

/// 저장된 작업 공간의 데이터소스들. 띄우지 않으므로 값은 설정에서 아는 것까지만 안다.
fn saved_sources(registry: &Registry, workspace: Option<&Path>) -> Vec<Existing> {
    let defs = workspace.and_then(|path| Workspace::load(path).ok()).map(|ws| ws.data_sources).unwrap_or_default();
    let points = |kind: &str, config| registry.vet(kind, config).map(|v| v.points).unwrap_or_default();
    let saved = defs.into_iter().map(|d| Existing { points: points(&d.kind, d.config), id: d.id, kind: d.kind, name: d.name, actions: None });
    let actions = Some(host::ACTIONS.map(String::from).into());
    std::iter::once(Existing { id: host::ID.into(), actions, ..Default::default() }).chain(saved).collect()
}

fn told(plan: &Plan) -> String {
    let mut lines = vec![format!("만들 수 있어요: '{}' 보드, 카드 {}장, 새 데이터소스 {}개, 그대로 쓰는 데이터소스 {}개", plan.name, plan.cards.len(), plan.sources.len(), plan.reused.len())];
    lines.extend(plan.runs.iter().map(|run| format!("실행하는 것: {run}")));
    lines.extend(plan.notes.iter().map(|note| format!("알아 둘 것: {note}")));
    lines.join("\n")
}
