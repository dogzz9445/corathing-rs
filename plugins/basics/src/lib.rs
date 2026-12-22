//! 기본 위젯 플러그인: 메모(한글 입력 시험), 할 일, 타이머, 열기, 토글, 슬라이더,
//! 클립보드 기록, 색 고르기, QR 만들기, 값 타일, 글 입력, 실행 버튼, 시스템 모니터, 항목 목록, 달력, 웹 열기.
//! 데이터소스: 변수, 할 일 목록, 시스템 지표, 실행 앱, 소켓, 시리얼 포트, HTTP 장치, 지표, OBS, 네트워크 프로필, 일정(iCal).

mod calendar;
mod clipboard;
mod webquery;
mod http_sources;
mod ical_source;
mod links;
mod netprofiles;
mod obs_source;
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
        registry.widget(calendar::CalendarFactory);
        registry.widget(webquery::WebQueryFactory);
        registry.data_source(sources::VariablesFactory);
        registry.data_source(sources::TodosFactory);
        registry.data_source(sources::SystemFactory);
        registry.data_source(sources::AppsFactory);
        registry.data_source(links::SocketFactory);
        registry.data_source(links::SerialFactory);
        registry.data_source(http_sources::HttpDeviceFactory);
        registry.data_source(http_sources::MetricFactory);
        registry.data_source(obs_source::ObsFactory);
        registry.data_source(netprofiles::NetProfilesFactory);
        registry.data_source(ical_source::IcalFactory);
    }
}

corathing_sdk::declare_plugin!(BasicsPlugin);
