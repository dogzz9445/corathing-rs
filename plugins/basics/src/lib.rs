//! 기본 위젯 플러그인: 메모(한글 입력 시험), 할 일, 타이머, 열기, 토글, 슬라이더,
//! 클립보드 기록, 색 고르기, QR 만들기.

mod clipboard;
mod color;
mod memo;
mod opener;
mod qr;
mod slider;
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
    }
}

corathing_sdk::declare_plugin!(BasicsPlugin);
