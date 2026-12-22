//! 앱 설정을 들고 있는 전역 값과, 창 자리를 실제로 옮기는 부분.
//!
//! GPUI 0.3 에는 열린 창을 옮기는 API 가 없다. 윈도우에서는 창 핸들로 SetWindowPos 를 부르고
//! (항상 위도 같이), 다른 OS 에서는 크기만 바꾸고 자리는 다음에 켤 때 적용한다.

use corathing_sdk::corathing_core::settings::{Area, Settings, window_area};
use gpui_kit::{App, Bounds, Global, Pixels, Window, point, px, size};

pub struct AppSettings(pub Settings);
impl Global for AppSettings {}

pub fn get(cx: &App) -> Settings {
    cx.try_global::<AppSettings>().map(|s| s.0.clone()).unwrap_or_default()
}

pub fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let mut settings = get(cx);
    f(&mut settings);
    cx.set_global(AppSettings(settings));
}

/// 주 모니터에서 작업 표시줄을 뺀 영역.
pub fn screen_area(cx: &App) -> Area {
    match cx.primary_display().map(|d| d.visible_bounds()) {
        Some(b) => Area {
            x: f32::from(b.origin.x),
            y: f32::from(b.origin.y),
            width: f32::from(b.size.width),
            height: f32::from(b.size.height),
        },
        None => Area { x: 0.0, y: 0.0, width: 1280.0, height: 800.0 },
    }
}

pub fn to_bounds(area: Area) -> Bounds<Pixels> {
    Bounds { origin: point(px(area.x), px(area.y)), size: size(px(area.width), px(area.height)) }
}

pub fn from_bounds(bounds: Bounds<Pixels>) -> Area {
    Area {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    }
}

/// 켤 때 쓸 창 자리.
pub fn startup_bounds(settings: &Settings, cx: &App) -> Bounds<Pixels> {
    to_bounds(window_area(&settings.window, screen_area(cx)))
}

/// 설정대로 창을 지금 옮긴다. 돌려주는 글은 사용자에게 보여 줄 한 줄.
pub fn apply_now(window: &mut Window, cx: &App) -> String {
    let settings = get(cx);
    let area = window_area(&settings.window, screen_area(cx));
    match native::place(window, area, settings.window.always_on_top) {
        Ok(()) => "창을 옮겼어요".into(),
        Err(reason) => {
            window.resize(size(px(area.width), px(area.height)));
            reason
        }
    }
}

/// 항상 위만 바꾼다 (창을 켤 때 부른다).
pub fn apply_topmost(window: &Window, cx: &App) {
    let on = get(cx).window.always_on_top;
    if on {
        if let Err(reason) = native::set_topmost(window, on) {
            eprintln!("항상 위: {reason}");
        }
    }
}

#[cfg(windows)]
mod native {
    use super::Area;
    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };

    fn hwnd(window: &Window) -> Result<HWND, String> {
        let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
        match handle.as_raw() {
            RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as HWND),
            _ => Err("윈도우 창 핸들이 아니에요".into()),
        }
    }

    pub fn place(window: &Window, area: Area, topmost: bool) -> Result<(), String> {
        let hwnd = hwnd(window)?;
        let scale = window.scale_factor();
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: 이 창의 핸들로 자리와 크기만 바꾼다.
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                after,
                (area.x * scale).round() as i32,
                (area.y * scale).round() as i32,
                (area.width * scale).round() as i32,
                (area.height * scale).round() as i32,
                SWP_NOACTIVATE,
            )
        };
        if ok == 0 { Err("창을 옮기지 못했어요".into()) } else { Ok(()) }
    }

    pub fn set_topmost(window: &Window, on: bool) -> Result<(), String> {
        let hwnd = hwnd(window)?;
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: 이 창의 앞뒤 순서만 바꾼다.
        let ok = unsafe { SetWindowPos(hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        if ok == 0 { Err("항상 위를 바꾸지 못했어요".into()) } else { Ok(()) }
    }
}

#[cfg(not(windows))]
mod native {
    use super::Area;
    use gpui_kit::Window;

    pub fn place(_window: &Window, _area: Area, _topmost: bool) -> Result<(), String> {
        Err("이 OS 에서는 크기만 바꿨어요. 자리는 다음에 켤 때 적용돼요".into())
    }

    pub fn set_topmost(_window: &Window, _on: bool) -> Result<(), String> {
        Err("항상 위는 지금 윈도우만 돼요".into())
    }
}
