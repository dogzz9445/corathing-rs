//! 윈도우 전용: 트레이 아이콘과 전역 핫키.
//! - Ctrl+Alt+C: Corathing 창 앞으로
//! - Ctrl+Alt+Space: 빠른 실행 바 열기·닫기
//!
//! tray-icon·global-hotkey 는 숨은 Win32 창으로 메시지를 받는다. GPUI 가 메인 스레드에서
//! 메시지 루프를 돌리므로 이벤트가 채널로 온다. 0단계는 그 채널을 100ms 마다 확인한다.

use gpui_kit::{AnyWindowHandle, App};

#[cfg(windows)]
pub fn install(window: AnyWindowHandle, cx: &mut App) -> Result<(), String> {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use std::time::Duration;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, MouseButton, TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::new("보이기", true, None);
    let bar = MenuItem::new("빠른 실행 바", true, None);
    let settings = MenuItem::new("설정", true, None);
    let quit = MenuItem::new("끝내기", true, None);
    let menu = Menu::new();
    menu.append(&show).map_err(|e| e.to_string())?;
    menu.append(&bar).map_err(|e| e.to_string())?;
    menu.append(&settings).map_err(|e| e.to_string())?;
    menu.append(&quit).map_err(|e| e.to_string())?;

    let icon = Icon::from_rgba(neon_icon(32), 32, 32).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Corathing 시험판")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .build()
        .map_err(|e| e.to_string())?;

    let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyC);
    manager.register(hotkey).map_err(|e| e.to_string())?;
    let bar_hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
    manager.register(bar_hotkey).map_err(|e| e.to_string())?;

    let show_id = show.id().clone();
    let quit_id = quit.id().clone();
    let hotkey_id = hotkey.id();
    let bar_id = bar.id().clone();
    let settings_id = settings.id().clone();
    let bar_hotkey_id = bar_hotkey.id();

    cx.spawn(async move |cx| {
        // 트레이와 핫키는 이 작업이 살아 있는 동안 유지된다.
        let _keep = (tray, manager);
        loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let mut bring_front = false;
            let mut quit_now = false;
            let mut toggle_bar = false;
            let mut open_settings = false;
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == quit_id {
                    quit_now = true;
                } else if event.id == show_id {
                    bring_front = true;
                } else if event.id == bar_id {
                    toggle_bar = true;
                } else if event.id == settings_id {
                    open_settings = true;
                }
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = event {
                    bring_front = true;
                }
            }
            while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
                if event.state == HotKeyState::Pressed {
                    if event.id == hotkey_id {
                        bring_front = true;
                    } else if event.id == bar_hotkey_id {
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
                let _ = cx.update(|cx| {
                    cx.activate(true);
                    let _ = window.update(cx, |_, window, _| window.activate_window());
                });
            }
        }
    })
    .detach();
    Ok(())
}

#[cfg(not(windows))]
pub fn install(_window: AnyWindowHandle, _cx: &mut App) -> Result<(), String> {
    Err("트레이·핫키는 0단계에서 윈도우만 시험한다".into())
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
