//! 윈도우 전용: 트레이 아이콘과 전역 핫키, 한 번만 켜기. 본 창을 닫으면 트레이로 들어간다.
//! - 트레이 왼쪽 클릭·Ctrl+Alt+C: Corathing 창 앞으로 (감춰져 있으면 다시 보인다)
//! - 트레이 오른쪽 클릭: 메뉴 (보이기, 빠른 실행 바, 설정, 끝내기)
//! - Ctrl+Alt+Space: 빠른 실행 바 열기·닫기
//!
//! tray-icon·global-hotkey 는 숨은 Win32 창으로 메시지를 받는다. GPUI 가 메인 스레드에서
//! 메시지 루프를 돌리므로 이벤트가 채널로 온다. 0단계는 그 채널을 100ms 마다 확인한다.

use std::path::Path;

use gpui_kit::{AnyWindowHandle, App, Global, Window};

/// 트레이 아이콘이 떠 있다. 없으면 창을 감췄을 때 다시 열 길이 없으므로 닫기는 끝내기가 된다.
struct TrayReady;
impl Global for TrayReady {}

/// 본 창을 닫으려 할 때 (앱의 × 버튼, Alt+F4, 작업 표시줄의 닫기).
/// 트레이가 있으면 창만 감추고 `false`, 없으면 앱을 끝내고 `true` 를 돌려준다.
pub fn close_main(window: &mut Window, cx: &mut App) -> bool {
    if cx.has_global::<TrayReady>() {
        match crate::app_settings::hide(window, cx) {
            Ok(()) => return false,
            Err(reason) => eprintln!("트레이로 보내기: {reason}"),
        }
    }
    cx.quit();
    true
}

#[cfg(windows)]
pub fn install(window: AnyWindowHandle, cx: &mut App) {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use std::time::Duration;
    use tray_icon::menu::MenuEvent;
    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

    let tray = tray::build();
    match &tray {
        Ok(_) => cx.set_global(TrayReady),
        Err(reason) => eprintln!("트레이: {reason}"),
    }

    // 다른 앱이 핫키를 먼저 잡고 있어도 트레이는 그대로 쓴다.
    let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyC);
    let bar_hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
    let manager = GlobalHotKeyManager::new().inspect_err(|e| eprintln!("핫키: {e}")).ok();
    for key in [hotkey, bar_hotkey] {
        if let Some(Err(e)) = manager.as_ref().map(|m| m.register(key)) {
            eprintln!("핫키: {e}");
        }
    }

    cx.spawn(async move |cx| {
        // 트레이와 핫키는 이 작업이 살아 있는 동안 유지된다.
        let _keep = manager;
        loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let mut bring_front = single::take_show_request();
            let mut quit_now = false;
            let mut toggle_bar = false;
            let mut open_settings = false;
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                let Ok(tray) = &tray else { continue };
                if event.id == tray.quit {
                    quit_now = true;
                } else if event.id == tray.show {
                    bring_front = true;
                } else if event.id == tray.bar {
                    toggle_bar = true;
                } else if event.id == tray.settings {
                    open_settings = true;
                }
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                    bring_front = true;
                }
            }
            while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
                if event.state == HotKeyState::Pressed {
                    if event.id == hotkey.id() {
                        bring_front = true;
                    } else if event.id == bar_hotkey.id() {
                        toggle_bar = true;
                    }
                }
            }
            if quit_now {
                let _ = cx.update(|cx| cx.quit());
                return;
            }
            if open_settings {
                let _ = cx.update(crate::settings_view::open);
            }
            if toggle_bar {
                let _ = cx.update(crate::quick_bar::toggle);
            }
            if bring_front {
                let _ = cx.update(|cx| window.update(cx, |_, window, cx| crate::app_settings::show(window, cx)));
                // 창이 보인 다음에 앞으로 가져온다.
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let _ = cx.update(|cx| {
                    cx.activate(true);
                    let _ = window.update(cx, |_, window, _| window.activate_window());
                });
            }
        }
    })
    .detach();
}

#[cfg(windows)]
mod tray {
    use tray_icon::menu::{Menu, MenuId, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct Tray {
        _icon: TrayIcon,
        pub show: MenuId,
        pub bar: MenuId,
        pub settings: MenuId,
        pub quit: MenuId,
    }

    pub fn build() -> Result<Tray, String> {
        let show = MenuItem::new("보이기", true, None);
        let bar = MenuItem::new("빠른 실행 바", true, None);
        let settings = MenuItem::new("설정", true, None);
        let quit = MenuItem::new("끝내기", true, None);
        let menu = Menu::new();
        for item in [&show, &bar, &settings, &quit] {
            menu.append(item).map_err(|e| e.to_string())?;
        }
        let icon = Icon::from_rgba(super::neon_icon(32), 32, 32).map_err(|e| e.to_string())?;
        // 왼쪽 클릭은 창 열기, 오른쪽 클릭은 메뉴.
        let icon = TrayIconBuilder::new()
            .with_tooltip("Corathing 시험판")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray {
            _icon: icon,
            show: show.id().clone(),
            bar: bar.id().clone(),
            settings: settings.id().clone(),
            quit: quit.id().clone(),
        })
    }
}

#[cfg(not(windows))]
pub fn install(_window: AnyWindowHandle, _cx: &mut App) {
    eprintln!("트레이·핫키는 0단계에서 윈도우만 시험한다");
}

/// 같은 작업 공간을 여는 앱이 이미 켜져 있으면, 그 앱에 창을 보이라고 알리고 `false` 를 돌려준다.
#[cfg(windows)]
pub fn claim_single_instance(workspace: Option<&Path>) -> bool {
    single::claim(workspace)
}

#[cfg(not(windows))]
pub fn claim_single_instance(_workspace: Option<&Path>) -> bool {
    true
}

/// 이름 붙은 이벤트 하나로 두 가지를 한다: 이미 있으면 켜져 있는 것이고, 신호를 주면 창을 보인다.
#[cfg(windows)]
mod single {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::path::Path;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    /// 이벤트 핸들. 앱이 끝날 때까지 열어 둔다.
    static SHOW_EVENT: OnceLock<isize> = OnceLock::new();

    pub fn claim(workspace: Option<&Path>) -> bool {
        let mut hasher = DefaultHasher::new();
        workspace.hash(&mut hasher);
        let name: Vec<u16> = format!("Local\\corathing-rs-{:016x}\0", hasher.finish()).encode_utf16().collect();
        // SAFETY: 0 으로 끝나는 이름을 넘기고, 받은 핸들은 아래에서 닫거나 보관한다.
        unsafe {
            let event = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            if event.is_null() {
                // 이벤트를 못 만들면 확인하지 못한 채 그냥 켠다.
                return true;
            }
            if exists {
                // 켜져 있는 쪽이 자기 창을 앞으로 가져올 수 있게 한다.
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(event);
                CloseHandle(event);
                return false;
            }
            let _ = SHOW_EVENT.set(event as isize);
            true
        }
    }

    /// 다른 실행이 창을 보이라고 했는지. 읽으면 신호가 지워진다.
    pub fn take_show_request() -> bool {
        let Some(&event) = SHOW_EVENT.get() else { return false };
        // SAFETY: 이 프로세스가 열어 둔 핸들이고, 기다리지 않고 상태만 본다.
        unsafe { WaitForSingleObject(event as _, 0) == WAIT_OBJECT_0 }
    }
}

/// 네온 테마 느낌의 단색 원 아이콘 (RGBA).
#[cfg_attr(not(windows), allow(dead_code))]
fn neon_icon(size: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let c = (size as f32 - 1.0) / 2.0;
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            let inside = d <= c;
            rgba.extend_from_slice(if inside { &[0x00, 0xE5, 0xFF, 0xFF] } else { &[0, 0, 0, 0] });
        }
    }
    rgba
}
