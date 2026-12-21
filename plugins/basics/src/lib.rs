//! 기본 위젯 플러그인. 0단계에는 메모(한글 입력 시험)와 토글 두 개만 있다.

mod memo;
mod toggle;

use corathing_sdk::{Plugin, Registry};

pub struct BasicsPlugin;

impl Plugin for BasicsPlugin {
    fn name(&self) -> &'static str {
        "basics"
    }

    fn register(&self, registry: &mut Registry) {
        registry.widget(memo::MemoFactory);
        registry.widget(toggle::ToggleFactory);
    }
}

corathing_sdk::declare_plugin!(BasicsPlugin);
