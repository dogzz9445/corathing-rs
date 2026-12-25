//! 윈도우 전용: 트레이 아이콘과 전역 핫키, 한 번만 켜기. 본 창을 닫으면 트레이로 들어간다.
//! - 트레이 왼쪽 클릭: Corathing 창 앞으로 (감춰져 있으면 다시 보인다)
//! - 트레이 오른쪽 클릭: 메뉴 (보이기, 빠른 실행 바, 설정, 끝내기)
//! - 단축키: [`crate::hotkeys`] 의 목록대로 걸고, 누르면 그 일을 시킨다. 목록이 바뀌면 다시 건다.
//!
//! tray-icon·global-hotkey 는 숨은 Win32 창으로 메시지를 받는다. GPUI 가 메인 스레드에서 메시지 루프를 돌리므로 그대로 불리고,
//! 앱을 또 실행했다는 신호는 기다리는 스레드가 받는다. 모두 [`Event`] 로 모아 하나씩 한다.

use std::path::Path;
use std::time::Duration;

use gpui_kit::{App, Global, Window};

/// 트레이 아이콘이 떠 있다. 없으면 창을 감췄을 때 다시 열 길이 없으므로 닫기는 끝내기가 된다.
struct TrayReady;
impl Global for TrayReady {}

/// 본 창을 닫으려 할 때 (앱의 × 버튼, Alt+F4, 작업 표시줄의 닫기).
/// 트레이가 있으면 창만 감추고, 없으면 앱을 끝낸다.
/// 끝낼 때도 창을 따로 닫지 않는다. 먼저 닫으면 화면이 사라져서 마지막에 바뀐 것을 저장하지 못한다.
pub fn close_main(window: &mut Window, cx: &mut App) {
    if !send_to_tray(window, cx) {
        cx.quit();
    }
}

/// 창을 감춘다. 트레이가 없으면 다시 열 길이 없으므로 그대로 두고 `false`.
pub fn send_to_tray(window: &mut Window, cx: &mut App) -> bool {
    cx.has_global::<TrayReady>()
        && crate::app_settings::hide(window, cx).inspect_err(|reason| eprintln!("트레이로 보내기: {reason}")).is_ok()
}

/// 명령 창에서 켰으면 알리는 글을 그 창에 낸다. 탐색기에서 켰으면 낼 곳이 없고, 새로 열지도 않는다.
/// 파일로 돌려 둔 출력은 그대로 둔다.
pub fn use_the_terminal() {
    // SAFETY: 이 앱을 켠 프로세스의 명령 창에 붙기만 한다. 없으면 실패하고 아무것도 바뀌지 않는다.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// 방금 켠 앱이 창을 맨 앞으로 가져올 수 있게 한다. 이 앱이 맨 앞에 있을 때만 된다.
pub fn let_come_front(process: u32) {
    // SAFETY: 프로세스 번호만 넘긴다. 안 되면 새 창이 뒤에 뜰 뿐이다.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(process);
    }
    #[cfg(not(windows))]
    let _ = process;
}

/// 오류로 앱을 더 돌릴 수 없을 때 바로 끝낸다. 러스트가 끝내게 두면 윈도우가 오류 보고를 만드는 동안 앱이 남아 있다.
pub fn end_now() -> ! {
    // SAFETY: 이 프로세스를 끝낸다. 돌아오지 않는다.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 101);
    }
    std::process::abort()
}

/// 윈도우가 부른 함수(다시 그리기 등) 안에서 난 panic 은 커널을 거슬러 올라가지 못해, 러스트가 더 손쓰기 전에 윈도우가 앱을 끝낸다.
/// 그 직전에 `last_words` 를 부르게 한다.
pub fn before_windows_ends_us(last_words: fn()) {
    #[cfg(windows)]
    last::install(last_words);
    #[cfg(not(windows))]
    let _ = last_words;
}

#[cfg(windows)]
mod last {
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::STATUS_FATAL_USER_CALLBACK_EXCEPTION;
    use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};

    static LAST_WORDS: OnceLock<fn()> = OnceLock::new();
    /// 러스트의 panic 이 쓰는 예외 번호 (C++ 예외와 같다).
    const PANIC: i32 = 0xE06D_7363_u32 as i32;
    const CONTINUE_SEARCH: i32 = 0;

    pub fn install(last_words: fn()) {
        let _ = LAST_WORDS.set(last_words);
        // SAFETY: 아래 함수는 프로그램이 끝날 때까지 있다.
        unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    }

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: 윈도우가 이 호출 동안 살아 있는 값을 준다.
        let code = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()).map(|r| r.ExceptionCode) };
        if let (Some(PANIC | STATUS_FATAL_USER_CALLBACK_EXCEPTION), Some(last_words)) = (code, LAST_WORDS.get()) {
            last_words();
        }
        // 나머지는 윈도우가 하던 대로 한다.
        CONTINUE_SEARCH
    }
}

/// 켜는 프로세스에 넘겨줄 수 있는, 이 앱을 가리키는 핸들로 `give` 를 부른다. 윈도우가 아니면 부르지 않는다.
pub fn with_handle_to_us<T>(give: impl FnOnce(isize) -> T) -> Option<T> {
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

        use windows_sys::Win32::Foundation::DuplicateHandle;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE};

        let mut handle = std::ptr::null_mut();
        // SAFETY: 이 프로세스의 핸들을 이 프로세스에 하나 더 만든다. 물려줄 수 있게 한다.
        let made = unsafe {
            let us = GetCurrentProcess();
            DuplicateHandle(us, us, us, &mut handle, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 1, 0)
        };
        if made == 0 {
            return None;
        }
        // SAFETY: 방금 만들었고 다른 곳에서 닫지 않는다. 물려준 것은 받은 쪽에 따로 남는다.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Some(give(handle.as_raw_handle() as isize))
    }
    #[cfg(not(windows))]
    {
        let _ = give;
        None
    }
}

/// [`with_handle_to_us`] 로 받은 앱이 끝나기를 기다렸다가 끝난 번호를 돌려준다.
pub fn wait_for_end(app: isize) -> Option<u32> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};

        let app = app as HANDLE;
        let mut code = 0;
        // SAFETY: 틀린 핸들이면 두 함수가 실패를 돌려준다.
        let ended = unsafe { WaitForSingleObject(app, INFINITE) == WAIT_OBJECT_0 && GetExitCodeProcess(app, &mut code) != 0 };
        ended.then_some(code)
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        None
    }
}

/// 오류로 꺼질 때 트레이 아이콘을 지운다. 그냥 끝나면 마우스를 올릴 때까지 남는다.
pub fn drop_tray_icon() {
    #[cfg(windows)]
    tray::drop_icon();
}

/// 앱의 창 없이 오류를 알린다.
pub fn tell_error(text: &str) {
    #[cfg(windows)]
    error_box(text, windows_sys::Win32::UI::WindowsAndMessaging::MB_OK);
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// 앱의 창 없이 오류를 알리고 예·아니요를 묻는다. 물을 수 없는 OS 에서는 알리기만 한다.
pub fn ask_error(text: &str) -> bool {
    #[cfg(windows)]
    return {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_YESNO};
        error_box(text, MB_YESNO) == IDYES
    };
    #[cfg(not(windows))]
    {
        eprintln!("{text}");
        false
    }
}

#[cfg(windows)]
fn error_box(text: &str, buttons: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_SETFOREGROUND, MessageBoxW};
    let wide = |s: &str| s.replace('\0', " ").encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Corathing 오류"));
    // SAFETY: 0 으로 끝나는 글 둘을 넘긴다.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), buttons | MB_ICONERROR | MB_SETFOREGROUND) }
}

#[cfg(windows)]
pub fn install(cx: &mut App) {
    use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
    use tray_icon::menu::MenuEvent;
    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

    // 부르는 쪽은 모두 창 메시지를 받는 중이거나 다른 스레드라서, 여기서는 넣어 두기만 하고 아래에서 하나씩 한다.
    let (sender, events) = async_channel::unbounded();
    let send = move |event: Event| drop(sender.try_send(event));
    // 트레이를 만들기 전에 정해야 한다. 먼저 온 이벤트가 있으면 두 크레이트는 그 뒤로 바꾸지 못하게 한다.
    TrayIconEvent::set_event_handler(Some({
        let send = send.clone();
        move |event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                send(Event::Show);
            }
        }
    }));
    MenuEvent::set_event_handler(Some(std::sync::Arc::new({
        let send = send.clone();
        move |event: MenuEvent| send(Event::Menu(event.id))
    })));
    GlobalHotKeyEvent::set_event_handler(Some({
        let send = send.clone();
        move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                send(Event::Key(event.id));
            }
        }
    }));
    single::on_show_request(move || send(Event::Show));

    let tray = tray::build();
    match &tray {
        Ok(_) => cx.set_global(TrayReady),
        Err(reason) => eprintln!("트레이: {reason}"),
    }
    let held = keys::install(cx);

    cx.spawn(async move |cx| {
        // 트레이와 단축키는 이 작업이 살아 있는 동안 유지된다.
        while let Ok(event) = events.recv().await {
            match event {
                Event::Show => cx.update(crate::host::show_main),
                Event::Key(id) => {
                    if let Some((keys, command)) = held.find(id) {
                        cx.update(|cx| crate::commands::run_unseen(&keys, &command, cx));
                    }
                }
                Event::Menu(item) => {
                    let Ok(tray) = &tray else { continue };
                    if item == tray.quit {
                        cx.update(|cx| cx.quit());
                        return;
                    } else if item == tray.show {
                        cx.update(crate::host::show_main);
                    } else if item == tray.bar {
                        cx.update(crate::quick_bar::toggle);
                    } else if item == tray.settings {
                        cx.update(crate::settings_view::open);
                    }
                }
            }
        }
    })
    .detach();
}

/// 앱의 창 밖에서 온 일.
#[cfg(windows)]
enum Event {
    /// 트레이 아이콘을 눌렀거나, 앱을 또 실행했다.
    Show,
    Menu(tray_icon::menu::MenuId),
    /// 운영체제에 건 단축키의 번호.
    Key(u32),
}

/// 운영체제에 건 단축키.
#[cfg(windows)]
mod keys {
    use std::cell::RefCell;
    use std::rc::Rc;

    use corathing_sdk::corathing_core::quick::{Keys, SavedCommand, wanted};
    use global_hotkey::GlobalHotKeyManager;
    use global_hotkey::hotkey::HotKey;
    use gpui_kit::App;

    use crate::hotkeys::{Hotkeys, Paused, Refused, list};

    pub struct Held {
        manager: GlobalHotKeyManager,
        /// 걸려고 한 것 모두. 운영체제가 받지 않은 것은 `HotKey` 가 없다.
        keys: Vec<(Keys, Option<HotKey>, SavedCommand)>,
    }

    /// 놓으면 걸어 둔 단축키도 풀린다.
    #[derive(Clone, Default)]
    pub struct Shared(Rc<RefCell<Option<Held>>>);

    impl Shared {
        /// 눌린 단축키의 이름과 시킬 일.
        pub fn find(&self, id: u32) -> Option<(String, SavedCommand)> {
            let held = self.0.borrow();
            let (keys, _, command) = held.as_ref()?.keys.iter().find(|(_, held, _)| held.is_some_and(|h| h.id() == id))?;
            Some((keys.to_string(), command.clone()))
        }
    }

    /// 지금 목록대로 걸고, 목록이 바뀌면 다시 건다.
    pub fn install(cx: &mut App) -> Shared {
        let held = Shared::default();
        match GlobalHotKeyManager::new() {
            Ok(manager) => *held.0.borrow_mut() = Some(Held { manager, keys: Vec::new() }),
            Err(e) => eprintln!("핫키: {e}"),
        }
        sync(&held, cx);
        let (listed, paused) = (held.clone(), held.clone());
        cx.observe_global::<Hotkeys>(move |cx| sync(&listed, cx)).detach();
        cx.observe_global::<Paused>(move |cx| sync(&paused, cx)).detach();
        held
    }

    fn sync(held: &Shared, cx: &mut App) {
        let mut held = held.0.borrow_mut();
        let Some(held) = held.as_mut() else { return };
        let hotkeys = if cx.try_global::<Paused>().is_some_and(|p| p.0) { Vec::new() } else { list(cx) };
        let now: Vec<(Keys, SavedCommand)> =
            hotkeys.iter().zip(wanted(&hotkeys)).filter_map(|(hotkey, keys)| Some((keys?.ok()?, hotkey.known()?.command.clone()))).collect();
        if now.iter().map(|(keys, _)| keys).eq(held.keys.iter().map(|(keys, _, _)| keys)) {
            // 시킬 일만 바뀌었다.
            for ((_, new), (_, _, command)) in now.into_iter().zip(&mut held.keys) {
                *command = new;
            }
            return;
        }
        for (_, old, _) in held.keys.drain(..) {
            if let Some(Err(e)) = old.map(|key| held.manager.unregister(key)) {
                eprintln!("핫키 놓기: {e}");
            }
        }
        held.keys = now
            .into_iter()
            .map(|(keys, command)| {
                let registered = hot_key(&keys).and_then(|key| held.manager.register(key).map(|()| key).map_err(|e| e.to_string()));
                let key = registered.inspect_err(|e| eprintln!("핫키 {keys}: {e}")).ok();
                (keys, key, command)
            })
            .collect();
        // 새 단축키를 누르는 동안에는 모두 놓았을 뿐이라 지난 결과를 둔다.
        if !cx.try_global::<Paused>().is_some_and(|p| p.0) {
            let refused = held.keys.iter().filter(|(_, key, _)| key.is_none()).map(|(keys, _, _)| keys.clone()).collect();
            cx.set_global(Refused(refused));
        }
    }

    fn hot_key(keys: &Keys) -> Result<HotKey, String> {
        keys.to_string().replace("Win+", "Super+").parse().map_err(|e: global_hotkey::hotkey::HotKeyParseError| e.to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_key_we_accept_has_a_windows_key() {
            let letters = ('A'..='Z').chain('0'..='9').map(String::from);
            let functions = (1..=12).map(|n| format!("F{n}"));
            let named = ["Space", "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown", "Insert", "Delete"].map(String::from);
            for key in letters.chain(functions).chain(named) {
                let keys = Keys::new(true, true, true, true, &key).unwrap();
                assert!(hot_key(&keys).is_ok(), "{keys}");
            }
        }
    }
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

    /// 이 프로세스의 트레이 아이콘을 지운다. tray-icon 의 창은 하나이고, 아이콘 번호는 1 부터 센다.
    pub fn drop_icon() {
        use windows_sys::Win32::UI::Shell::{NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW};
        use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
        let class: Vec<u16> = "tray_icon_app\0".encode_utf16().collect();
        // SAFETY: 0 으로 끝나는 이름과, 크기를 적은 구조체를 넘긴다. 없는 아이콘을 지우라고 하면 실패만 한다.
        unsafe {
            let mut window = std::ptr::null_mut();
            loop {
                window = FindWindowExW(std::ptr::null_mut(), window, class.as_ptr(), std::ptr::null());
                if window.is_null() {
                    return;
                }
                let mut process = 0;
                GetWindowThreadProcessId(window, &mut process);
                if process == std::process::id() {
                    break;
                }
            }
            for number in 0..8 {
                let icon = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: number, ..std::mem::zeroed() };
                Shell_NotifyIconW(NIM_DELETE, &icon);
            }
        }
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
pub fn install(_cx: &mut App) {
    eprintln!("트레이·핫키는 0단계에서 윈도우만 시험한다");
}

/// 같은 작업 공간을 여는 앱이 이미 켜져 있으면, 그 앱에 창을 보이라고 알리고 `false` 를 돌려준다.
/// 끝나는 중인 앱이면 `patience` 만큼 기다린다.
#[cfg(windows)]
pub fn claim_single_instance(workspace: Option<&Path>, patience: Duration) -> bool {
    single::claim(workspace, patience)
}

#[cfg(not(windows))]
pub fn claim_single_instance(_workspace: Option<&Path>, _patience: Duration) -> bool {
    true
}

/// 이름 붙은 이벤트 하나로 두 가지를 한다: 이미 있으면 켜져 있는 것이고, 신호를 주면 창을 보인다.
#[cfg(windows)]
mod single {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::path::Path;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    /// 이벤트 핸들. 앱이 끝날 때까지 열어 둔다.
    static SHOW_EVENT: OnceLock<isize> = OnceLock::new();

    pub fn claim(workspace: Option<&Path>, patience: Duration) -> bool {
        let mut hasher = DefaultHasher::new();
        workspace.hash(&mut hasher);
        let name: Vec<u16> = format!("Local\\corathing-rs-{:016x}\0", hasher.finish()).encode_utf16().collect();
        let until = Instant::now() + patience;
        // SAFETY: 0 으로 끝나는 이름을 넘기고, 받은 핸들은 아래에서 닫거나 보관한다.
        unsafe {
            let (event, exists) = loop {
                let event = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
                let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                if event.is_null() || !exists || Instant::now() >= until {
                    break (event, exists);
                }
                CloseHandle(event);
                std::thread::sleep(Duration::from_millis(50));
            };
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

    /// 다른 실행이 창을 보이라고 할 때마다 부른다. 부르기 전에 온 신호도 남아 있다.
    pub fn on_show_request(tell: impl Fn() + Send + 'static) {
        let Some(&event) = SHOW_EVENT.get() else { return };
        std::thread::spawn(move || {
            // SAFETY: 이 프로세스가 끝날 때까지 열어 둔 핸들이다. 기다림이 끝나면 신호는 지워진다.
            while unsafe { WaitForSingleObject(event as _, INFINITE) } == WAIT_OBJECT_0 {
                tell();
            }
        });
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
