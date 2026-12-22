//! 기본 위젯 플러그인: 메모(한글 입력 시험), 할 일, 타이머, 열기, 토글, 슬라이더,
//! 클립보드 기록, 색 고르기, QR 만들기, 값 타일, 글 입력, 실행 버튼, 시스템 모니터, 항목 목록.
//! 데이터소스: 변수, 할 일 목록, 시스템 지표, 실행 앱.

mod clipboard;
mod live_widgets;
mod color;
mod memo;
mod opener;
mod qr;
mod slider;
mod sources;
mod timer;
mod todo;
mod toggle;

use corathing_sdk::{Plugin, Registry};

pub struct BasicsPlugin;

impl Plugin for BasicsPlugin {
    fn name(&self) -> &'static str {
        "basics"
    }

    fn register(&self, registry: &mut Registry) {
        registry.widget(memo::MemoFactory);
        registry.widget(todo::TodoFactory);
        registry.widget(timer::TimerFactory);
        registry.widget(opener::OpenerFactory);
        registry.widget(toggle::ToggleFactory);
        registry.widget(slider::SliderFactory);
        registry.widget(clipboard::ClipboardFactory);
        registry.widget(color::ColorFactory);
        registry.widget(qr::QrFactory);
        registry.widget(live_widgets::ValueFactory);
        registry.widget(live_widgets::TextInputFactory);
        registry.widget(live_widgets::ActionFactory);
        registry.widget(live_widgets::MonitorFactory);
        registry.widget(live_widgets::ItemListFactory);
        registry.data_source(sources::VariablesFactory);
        registry.data_source(sources::TodosFactory);
        registry.data_source(sources::SystemFactory);
        registry.data_source(sources::AppsFactory);
    }
}

corathing_sdk::declare_plugin!(BasicsPlugin);
