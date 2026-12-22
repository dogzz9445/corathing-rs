//! 기본 위젯 플러그인: 메모(한글 입력 시험), 할 일, 타이머, 열기, 토글, 슬라이더,
//! 클립보드 기록, 색 고르기, QR 만들기, 값 타일, 글 입력, 실행 버튼, 시스템 모니터, 항목 목록, 달력, 웹 열기.
//! 데이터소스: 변수, 할 일 목록, 시스템 지표, 실행 앱, 소켓, 시리얼 포트, HTTP 장치, 지표, OBS, 네트워크 프로필, 일정(iCal).

mod sources;
mod widgets;

use corathing_sdk::{Plugin, Registry};

use crate::sources::{apps, http_device, ical, link, metric, net_profiles, obs, system, todos, variables};
use crate::widgets::{
    action, calendar, clipboard, color, item_list, memo, opener, qr, slider, system_monitor, text_input, timer, todo, toggle, value, web_query,
};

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
        registry.widget(value::ValueFactory);
        registry.widget(text_input::TextInputFactory);
        registry.widget(action::ActionFactory);
        registry.widget(system_monitor::MonitorFactory);
        registry.widget(item_list::ItemListFactory);
        registry.widget(calendar::CalendarFactory);
        registry.widget(web_query::WebQueryFactory);
        registry.data_source(variables::VariablesFactory);
        registry.data_source(todos::TodosFactory);
        registry.data_source(system::SystemFactory);
        registry.data_source(apps::AppsFactory);
        registry.data_source(link::SocketFactory);
        registry.data_source(link::SerialFactory);
        registry.data_source(http_device::HttpDeviceFactory);
        registry.data_source(metric::MetricFactory);
        registry.data_source(obs::ObsFactory);
        registry.data_source(net_profiles::NetProfilesFactory);
        registry.data_source(ical::IcalFactory);
    }
}

corathing_sdk::declare_plugin!(BasicsPlugin);
