//! Corathing 플러그인 SDK.
//!
//! 플러그인 규약 (자세한 이유는 전환 계획 문서 "플러그인 규약"):
//! - 플러그인은 `crate-type = ["dylib"]` 이고, 이 SDK 와 같은 워크스페이스·같은 컴파일러로 빌드한다.
//! - [`declare_plugin!`] 로 진입점 두 개를 연다. 본체는 `corathing_abi_line` 을 먼저 불러
//!   버전이 하나라도 다르면 그 플러그인을 불러오지 않는다.
//! - 불러온 플러그인은 내리지 않는다. 끄기·지우기는 다음 시작부터 적용된다.

pub use corathing_core;
pub use corathing_runtime;
pub use corathing_core::field::{Choice, Field, FieldKind, PointFilter, SecretShape};
pub use gpui_kit;
pub use serde_json;

mod catalog;
pub mod clock;
pub mod engine;
pub mod guard;
mod jobs;
pub mod live;
pub mod net;
pub mod system;

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Entity, EntityId, Render, View, ViewElement, Window};

/// 플러그인 규약 버전. `corathing_core::abi::PLUGIN_API_VERSION` 과 같아야 한다 (테스트가 확인).
#[cfg(test)]
const PLUGIN_API: &str = "7";

/// `plugin_api|rustc|sdk|gpui_kit`. sdk 는 버전 번호에 소스 지문을 붙인 것이다 (`0.0.1+…`).
/// 상수라서 플러그인을 컴파일할 때 플러그인 안에 박힌다.
pub const ABI_LINE: &str = concat!(
    "7",
    "|",
    env!("CORATHING_RUSTC"),
    "|",
    env!("CORATHING_SDK"),
    "|",
    env!("CORATHING_GPUI_KIT")
);

/// [`ABI_LINE`] 에 NUL 을 붙인 것. 진입점이 C 문자열로 돌려준다.
pub const ABI_LINE_NUL: &str = concat!(
    "7",
    "|",
    env!("CORATHING_RUSTC"),
    "|",
    env!("CORATHING_SDK"),
    "|",
    env!("CORATHING_GPUI_KIT"),
    "\0"
);

/// 본체 쪽 ABI 정보.
pub fn host_abi() -> corathing_core::abi::AbiInfo {
    corathing_core::abi::AbiInfo::parse(ABI_LINE).expect("SDK ABI line is well formed")
}

/// 카드가 지금 어떻게 보이는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Showing {
    /// 지금 보드에 있고, 숨기지 않았고, 창이 트레이로 들어가지 않았다. 창을 최소화하거나 다른 창에 가린 것은 보지 않는다.
    pub visible: bool,
    /// 카드의 크기 (px, 머리까지). 끄는 동안이 아니라 놓은 뒤의 크기다.
    pub width: u32,
    pub height: u32,
}

/// 보드에 놓인 위젯 하나. 화면과, 본체가 위젯에 말을 거는 함수들.
pub struct WidgetInstance {
    draw: Box<dyn Fn() -> AnyElement>,
    failed: Failure,
    save: Option<Box<dyn Fn(&App) -> serde_json::Value>>,
    update: Option<Box<UpdateFn>>,
    showing: Option<Box<dyn Fn(Showing, &mut App)>>,
}

type UpdateFn = dyn Fn(&serde_json::Value, &mut Window, &mut App);

impl WidgetInstance {
    pub fn new<V: Render>(view: Entity<V>) -> Self {
        let failed = Failure::default();
        let guarded = Guarded { view, failed: failed.clone() };
        Self { draw: Box::new(move || ViewElement::new(guarded.clone()).into_any_element()), failed, save: None, update: None, showing: None }
    }

    /// 보드에 그릴 요소.
    pub fn element(&self) -> AnyElement {
        (self.draw)()
    }

    /// 그리다가 panic 이 났으면 그 글. 이때부터는 이 위젯을 다시 그리지 않는다.
    pub fn failed(&self) -> Option<String> {
        self.failed.borrow().clone()
    }

    /// 저장할 상태가 있는 위젯은 이걸로 상태를 읽는 함수를 단다.
    pub fn with_save(mut self, save: impl Fn(&App) -> serde_json::Value + 'static) -> Self {
        self.save = Some(Box::new(save));
        self
    }

    /// 카드 설정이나 붙은 데이터소스가 바뀌었을 때 위젯을 새로 만들지 않고 고치려면 단다. 적던 글이나 스크롤 자리가 남는다.
    /// 받는 상태는 [`WidgetFactory::create`] 가 받는 것과 같다. 데이터소스에도 다시 붙어야 한다.
    pub fn with_update(mut self, update: impl Fn(&serde_json::Value, &mut Window, &mut App) + 'static) -> Self {
        self.update = Some(Box::new(update));
        self
    }

    /// 카드가 보이는지와 크기를 받으려면 단다. 만든 뒤 한 번, 그 뒤로는 바뀔 때마다 부른다.
    pub fn with_showing(mut self, showing: impl Fn(Showing, &mut App) + 'static) -> Self {
        self.showing = Some(Box::new(showing));
        self
    }

    /// 위젯에 새 상태를 준다. 받지 않는 위젯이면 `false` 이고, 본체가 새로 만들어야 한다.
    pub fn update(&self, state: &serde_json::Value, window: &mut Window, cx: &mut App) -> bool {
        self.update.as_ref().map(|f| f(state, window, cx)).is_some()
    }

    /// 어떻게 보이는지 알린다.
    pub fn show(&self, showing: Showing, cx: &mut App) {
        if let Some(f) = &self.showing {
            f(showing, cx);
        }
    }

    /// 저장할 상태. 저장 함수가 없으면 None (보드 파일의 원래 값을 그대로 둔다).
    pub fn save(&self, cx: &App) -> Option<serde_json::Value> {
        self.save.as_ref().map(|f| f(cx))
    }
}

type Failure = Rc<RefCell<Option<String>>>;

/// 위젯 화면을 그대로 그리되, 그리다가 panic 이 나면 앱 대신 이 위젯만 멈춘다.
struct Guarded<V> {
    view: Entity<V>,
    failed: Failure,
}

impl<V> Clone for Guarded<V> {
    fn clone(&self) -> Self {
        Guarded { view: self.view.clone(), failed: self.failed.clone() }
    }
}

impl<V: Render> View for Guarded<V> {
    fn entity_id(&self) -> Option<EntityId> {
        Some(self.view.entity_id())
    }

    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.failed.borrow().is_some() {
            return Empty.into_any_element();
        }
        // 엔티티를 고치는 중(`update` 안쪽)에 잡아야 GPUI 상태가 어긋나지 않는다.
        self.view.update(cx, |view, cx| {
            let drawn = guard::catch(|| view.render(window, cx).into_any_element());
            drawn.unwrap_or_else(|error| {
                *self.failed.borrow_mut() = Some(error);
                guard::quit_if_stuck(cx);
                // 본체가 카드에 오류를 보여 주도록 다시 그린다.
                let window = window.window_handle();
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, _| window.refresh());
                });
                Empty.into_any_element()
            })
        })
    }
}

/// 위젯 종류 하나. 지금의 `[EntryCoraWidget]` 속성 자리다.
pub trait WidgetFactory: 'static {
    /// 바뀌지 않는 key. 보드 파일에 이 값이 저장된다 (예: `basics.memo`).
    fn key(&self) -> &'static str;
    /// 사용자에게 보이는 이름 (한국어).
    fn display_name(&self) -> &'static str;
    /// 새로 추가할 때의 크기 (px: 가로, 세로).
    fn default_size(&self) -> (u32, u32) {
        (220, 140)
    }
    /// 새로 추가할 때의 상태. 참거짓과 정해진 값 칸은 여기에 처음 값을 적는다.
    /// 고른 적 없는 칸은 카드 설정 창이 이 값으로 보인다. 적지 않은 참거짓은 "아니요" 로 보인다.
    fn default_state(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
    /// 카드 설정 창에 보여 줄 입력칸. 값은 위젯 상태 JSON 의 같은 id 에 들어간다. 바꾸면 본체가 상태를 고쳐
    /// 위젯에 준다([`WidgetInstance::with_update`]). 받지 않는 위젯은 새로 만든다.
    fn options(&self) -> Vec<Field> {
        Vec::new()
    }
    /// 값을 채운 상태의 예. `corathing --describe` 와 AI 에게 줄 설명에 나온다. 데이터소스는 `"@이름"` 으로 적는다.
    /// 여기와 [`WidgetFactory::options`] 에 없는 칸이 보드 파일에 있으면 본체가 알린다.
    fn example(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
    /// 이 상태의 카드가 켜거나 여는 프로그램과 파일 (누르면 하는 것도). 보드 파일을 넣기 전에 사용자에게 글자 그대로 보인다.
    /// 본체에 시키는 일(`host` 의 `run`, `open`)은 본체가 찾으므로 적지 않아도 된다.
    fn runs(&self, state: &serde_json::Value) -> Vec<String> {
        let _ = state;
        Vec::new()
    }
    /// 상태 모양의 버전. 저장된 상태를 그대로 읽을 수 없게 바꾸면 올리고 [`WidgetFactory::migrate`] 에 옮기는 법을 적는다.
    fn config_version(&self) -> u32 {
        1
    }
    /// `from` 버전의 상태를 그다음 버전으로 바꾼다. 실패하면 카드에 오류를 보이고 저장된 상태를 그대로 둔다.
    fn migrate(&self, from: u32, state: serde_json::Value) -> Result<serde_json::Value, String> {
        let _ = state;
        Err(format!("{from} 버전에서 옮기는 법이 없어요"))
    }
    /// 보드에 놓인 위젯 하나를 만든다. `state` 는 보드 파일의 위젯 옵션이다.
    fn create(&self, state: &serde_json::Value, window: &mut Window, cx: &mut App) -> WidgetInstance;
}

/// 플러그인 하나.
pub trait Plugin: 'static {
    fn name(&self) -> &'static str;
    fn register(&self, registry: &mut Registry);
}

/// 플러그인이 위젯을 등록하는 곳.
#[derive(Default)]
pub struct Registry {
    widgets: Vec<Box<dyn WidgetFactory>>,
    sources: Vec<Box<dyn live::DataSourceFactory>>,
}

impl Registry {
    pub fn data_source(&mut self, factory: impl live::DataSourceFactory) {
        self.sources.push(Box::new(factory));
    }

    pub fn data_sources(&self) -> &[Box<dyn live::DataSourceFactory>] {
        &self.sources
    }

    pub fn find_source(&self, key: &str) -> Option<&dyn live::DataSourceFactory> {
        self.sources.iter().find(|s| s.key() == key).map(|s| s.as_ref())
    }

    pub fn widget(&mut self, factory: impl WidgetFactory) {
        self.widgets.push(Box::new(factory));
    }

    pub fn widgets(&self) -> &[Box<dyn WidgetFactory>] {
        &self.widgets
    }

    pub fn find(&self, key: &str) -> Option<&dyn WidgetFactory> {
        self.widgets.iter().find(|w| w.key() == key).map(|w| w.as_ref())
    }

    /// 등록된 위젯과 데이터소스, 그 설정 칸을 적은 JSON (`corathing --describe`).
    pub fn describe(&self) -> serde_json::Value {
        let widgets = self.widgets.iter().map(|w| serde_json::json!({ "key": w.key(), "name": w.display_name(), "fields": w.options(), "example": w.example() }));
        let sources = self.sources.iter().map(|s| {
            serde_json::json!({ "key": s.key(), "name": s.display_name(), "description": s.description(), "fields": s.config_fields(), "example": s.example() })
        });
        serde_json::json!({
            "plugin_api": corathing_core::abi::PLUGIN_API_VERSION,
            "widgets": widgets.collect::<Vec<_>>(),
            "data_sources": sources.collect::<Vec<_>>(),
        })
    }

    /// 다른 레지스트리(플러그인 하나 분량)를 합친다. 이미 있는 key 는 버리고 그 key 를 돌려준다.
    pub fn merge(&mut self, other: Registry) -> Vec<&'static str> {
        let mut skipped = Vec::new();
        for widget in other.widgets {
            if self.find(widget.key()).is_some() {
                skipped.push(widget.key());
            } else {
                self.widgets.push(widget);
            }
        }
        for source in other.sources {
            if self.find_source(source.key()).is_some() {
                skipped.push(source.key());
            } else {
                self.sources.push(source);
            }
        }
        skipped
    }
}

/// 진입점 이름. 본체 로더가 쓴다.
pub const ABI_SYMBOL: &[u8] = b"corathing_abi_line\0";
pub const PLUGIN_SYMBOL: &[u8] = b"corathing_plugin\0";
pub const INFO_SYMBOL: &[u8] = b"corathing_plugin_info\0";

/// `corathing_plugin` 진입점의 모양.
pub type PluginConstructor = fn() -> Box<dyn Plugin>;
/// `corathing_abi_line` 과 `corathing_plugin_info` 진입점의 모양.
pub type TextFn = extern "C" fn() -> *const std::ffi::c_char;

/// 플러그인 진입점 세 개를 연다. 버전, 만든 사람, 설명은 플러그인의 `Cargo.toml` 에서 가져온다.
///
/// ```ignore
/// corathing_sdk::declare_plugin!(BasicsPlugin);
/// ```
#[macro_export]
macro_rules! declare_plugin {
    ($ctor:expr) => {
        /// 이 플러그인을 컴파일할 때의 SDK ABI 정보.
        #[unsafe(no_mangle)]
        pub extern "C" fn corathing_abi_line() -> *const ::std::ffi::c_char {
            $crate::ABI_LINE_NUL.as_ptr().cast()
        }

        /// `corathing_core::plugin_list::PluginInfo` 가 읽는 글. 버전이 달라 거절한 플러그인의 것도 읽으므로 모양을 바꾸지 않는다.
        #[unsafe(no_mangle)]
        pub extern "C" fn corathing_plugin_info() -> *const ::std::ffi::c_char {
            ::std::concat!(
                ::std::env!("CARGO_PKG_VERSION"), "\n", ::std::env!("CARGO_PKG_AUTHORS"), "\n", ::std::env!("CARGO_PKG_DESCRIPTION"), "\0"
            )
            .as_ptr()
            .cast()
        }

        /// 본체가 ABI 확인을 마친 뒤에만 부른다.
        #[unsafe(no_mangle)]
        pub fn corathing_plugin() -> ::std::boxed::Box<dyn $crate::Plugin> {
            ::std::boxed::Box::new($ctor)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_line_matches_core_api_version() {
        assert_eq!(PLUGIN_API, corathing_core::abi::PLUGIN_API_VERSION.to_string());
        let info = host_abi();
        assert_eq!(info.plugin_api, corathing_core::abi::PLUGIN_API_VERSION);
        assert_eq!(format!("{ABI_LINE}\0"), ABI_LINE_NUL);
        assert!(info.rustc.starts_with("rustc "));
        // 버전 번호가 같아도 소스가 다르면 구별되어야 한다.
        let (version, fingerprint) = info.sdk.split_once('+').expect("version+fingerprint");
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        assert_eq!(fingerprint.len(), 16);
    }
}
