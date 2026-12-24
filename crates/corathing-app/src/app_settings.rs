//! 앱 설정을 들고 있는 전역 값과, 창 자리를 실제로 옮기는 부분.
//!
//! GPUI 0.3 에는 열린 창을 옮기는 API 가 없다. 윈도우에서는 창 핸들로 SetWindowPos 를 부르고
//! (항상 위도 같이), 다른 OS 에서는 크기만 바꾸고 자리는 다음에 켤 때 적용한다.

use corathing_sdk::corathing_core::settings::{Area, Placement, Settings, window_area};
use gpui_kit::{App, Bounds, Global, Hsla, Pixels, Window, point, px, size};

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

/// 창을 켠 직후 자리를 다시 맞춘다. GPUI 는 창 둘레(크기 조절용 투명 테두리)를 위아래로 똑같이 나눠 셈해서,
/// 기본 제목줄이 없는 창을 화면 끝에 붙이면 위쪽이 몇 px 잘린다. "지난 자리" 는 같은 셈으로 저장하므로 그대로 둔다.
pub fn settle(window: &Window, cx: &App) {
    let settings = get(cx);
    if settings.window.placement != Placement::Remember {
        let area = window_area(&settings.window, screen_area(cx));
        let _ = native::place(window, area, settings.window.always_on_top);
    }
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

/// 창 테두리 색 (윈도우 11 부터). 안 되는 OS 에서는 그대로 둔다.
pub fn set_border_color(window: &Window, color: Hsla) {
    native::set_border_color(window, color);
}

/// 본 창이 트레이에 들어가 있는가. 바뀌면 위젯에 알린다.
#[derive(Default)]
pub struct InTray(pub bool);
impl Global for InTray {}

/// 본 창을 화면과 작업 표시줄에서 감춘다. 앱은 계속 돈다.
pub fn hide(window: &Window, cx: &mut App) -> Result<(), String> {
    native::set_visible(window, false)?;
    crate::restart::remember_tray(true);
    cx.set_global(InTray(true));
    Ok(())
}

/// 감춘 창을 다시 보인다.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn show(window: &Window, cx: &mut App) -> Result<(), String> {
    native::set_visible(window, true)?;
    crate::restart::remember_tray(false);
    // 이미 보이는 창을 앞으로 가져올 때도 부른다.
    if cx.try_global::<InTray>().is_some_and(|t| t.0) {
        cx.set_global(InTray(false));
    }
    Ok(())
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
    use gpui_kit::{Hsla, Rgba, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DwmSetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        ShowWindowAsync,
    };

    fn hwnd(window: &Window) -> Result<HWND, String> {
        let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
        match handle.as_raw() {
            RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as HWND),
            _ => Err("윈도우 창 핸들이 아니에요".into()),
        }
    }

    /// 창 둘레의 보이지 않는 크기 조절 테두리 두께 (왼쪽, 위, 오른쪽, 아래).
    fn frame(hwnd: HWND) -> (i32, i32, i32, i32) {
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        let mut origin = POINT::default();
        // SAFETY: 이 창의 핸들로 지금 크기를 읽기만 한다.
        let ok = unsafe {
            GetWindowRect(hwnd, &mut outer) != 0 && GetClientRect(hwnd, &mut inner) != 0 && ClientToScreen(hwnd, &mut origin) != 0
        };
        if !ok {
            return (0, 0, 0, 0);
        }
        let (left, top) = (origin.x - outer.left, origin.y - outer.top);
        (left, top, outer.right - origin.x - inner.right, outer.bottom - origin.y - inner.bottom)
    }

    /// 창의 보이는 부분이 `area` 에 꼭 맞게 놓는다.
    pub fn place(window: &Window, area: Area, topmost: bool) -> Result<(), String> {
        let hwnd = hwnd(window)?;
        let (left, top, right, bottom) = frame(hwnd);
        let scale = window.scale_factor();
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: 이 창의 핸들로 자리와 크기만 바꾼다.
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                after,
                (area.x * scale).round() as i32 - left,
                (area.y * scale).round() as i32 - top,
                (area.width * scale).round() as i32 + left + right,
                (area.height * scale).round() as i32 + top + bottom,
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

    pub fn set_visible(window: &Window, visible: bool) -> Result<(), String> {
        let hwnd = hwnd(window)?;
        // GPUI 가 이 창을 다루는 중에 부르므로, 창 메시지가 바로 되돌아오지 않게 Async 를 쓴다.
        // SAFETY: 이 창을 감추거나 보이기만 한다.
        let ok = unsafe { ShowWindowAsync(hwnd, if visible { SW_SHOW } else { SW_HIDE }) };
        if ok == 0 { Err("창을 감추거나 보이지 못했어요".into()) } else { Ok(()) }
    }

    pub fn set_border_color(window: &Window, color: Hsla) {
        let Ok(hwnd) = hwnd(window) else { return };
        let c = Rgba::from(color);
        let byte = |v: f32| (v * 255.0).round() as u32;
        // COLORREF 는 0x00BBGGRR.
        let value: u32 = byte(c.r) | byte(c.g) << 8 | byte(c.b) << 16;
        // SAFETY: 4바이트 색 값 하나를 넘긴다. 윈도우 10 은 오류를 돌려주고 아무것도 안 한다.
        unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, (&raw const value).cast(), size_of::<u32>() as u32);
        }
    }
}

#[cfg(not(windows))]
mod native {
    use super::Area;
    use gpui_kit::{Hsla, Window};

    pub fn set_visible(_window: &Window, _visible: bool) -> Result<(), String> {
        Err("창 감추기는 지금 윈도우만 돼요".into())
    }

    pub fn set_border_color(_window: &Window, _color: Hsla) {}

    pub fn place(_window: &Window, _area: Area, _topmost: bool) -> Result<(), String> {
        Err("이 OS 에서는 크기만 바꿨어요. 자리는 다음에 켤 때 적용돼요".into())
    }

    pub fn set_topmost(_window: &Window, _on: bool) -> Result<(), String> {
        Err("항상 위는 지금 윈도우만 돼요".into())
    }
}
