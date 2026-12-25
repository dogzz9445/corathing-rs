//! 오류(panic)로 앱이 꺼질 때 앱을 다시 켜고 까닭을 알린다.
//!
//! 플러그인이 버튼을 누른 순간, `cx.spawn` 으로 띄운 일, 직접 칠하는 함수에서 낸 panic 은 GPUI 가 부르는 곳에서 나서
//! 그 카드만 멈출 수 없다. 그런 오류로 앱이 꺼지는 길은 넷이고, 모두 여기서 다시 켠다.
//! - panic 이 `main` 까지 올라온다 (리눅스). [`run`] 이 받는다.
//! - panic 이 운영체제가 부른 함수에 닿아 러스트가 앱을 바로 끝낸다 (윈도우에서 누를 때). 끝내기 직전에 panic 훅이 한 번 더 불린다.
//! - 그 함수를 커널이 불렀으면 윈도우가 앱을 바로 끝낸다 (윈도우에서 다시 그릴 때). 훅도 불리지 않는다 ([`crate::desktop::before_windows_ends_us`]).
//! - SDK 가 화면을 더 고칠 수 없다고 보고 앱을 끝낸다 ([`corathing_sdk::guard::gave_up`]).
//!
//! 이때는 화면의 상태를 믿을 수 없어서 새로 저장하지 않는다. 2초마다 하는 저장까지가 남는다.
//! 켜지자마자 또 꺼지거나 한 시간에 세 번 넘게 꺼지면 다시 켜지 않고 까닭을 보인다 ([`may_restart`]).
//! 기본 플러그인 말고도 켜 둔 것이 있으면, 그것들을 빼고 켤지 함께 묻는다 ([`tell`]).
//! 설정창에서 다시 켜는 것([`again`])도 여기서 한다. 이때는 평소처럼 저장하고 끝낸다.
//!
//! 메모리 오류나 스택 넘침처럼 panic 이 아닌 것으로 꺼질 때는 앱 안에서 할 수 있는 것이 없다. 윈도우에서는 같은 실행 파일을
//! 하나 더 켜서([`WATCH`]) 앱이 끝나기를 기다리게 하고, 끝난 번호가 오류이면 거기서 다시 켠다 ([`watch`]).
//! 작업 관리자로 끝내거나 윈도우를 끄는 것은 오류가 아니다 ([`sudden_end`]).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, PanicHookInfo, catch_unwind};
use std::process::{ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::ThreadId;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value as Json, json};

const AFTER_CRASH: &str = "--after-crash";
const TELL_CRASH: &str = "--tell-crash";
const RESTARTED: &str = "--restarted";
/// 이번 한 번만 기본 플러그인만으로 켠다. 직접 켤 때도 쓴다.
const NO_PLUGINS: &str = "--no-plugins";
/// 창 없이 앱이 끝나기를 기다린다. 뒤에 앱을 가리키는 핸들과 앱이 받은 인자가 온다.
const WATCH: &str = "--watch";
/// 앱이 지켜보는 쪽에 보내는 글자들. 창이 트레이에 들어갔다, 다시 보인다, 스스로 끝낸다.
const TRAY: u8 = b't';
const SHOWN: u8 = b's';
const LEAVING: u8 = b'q';
/// 한 시간에 이만큼까지만 다시 켠다.
const MOST: usize = 3;
const HOUR: u64 = 3600;
/// 다시 켠 지 이만큼(초) 안에 또 꺼지면 켜자마자 꺼지는 것으로 본다.
const SOON: u64 = 10;
/// 까닭이 길면 자른다. 명령줄로 넘긴다.
const LONGEST: usize = 400;

/// 앞서 꺼진 앱이 넘긴 것.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Crash {
    /// 오류로 다시 켠 때들 (1970년부터 센 초).
    times: Vec<u64>,
    pub reason: String,
    /// 창이 트레이에 들어가 있었다.
    pub in_tray: bool,
}

impl Crash {
    fn to_arg(&self) -> String {
        json!({ "times": self.times, "reason": self.reason, "in_tray": self.in_tray }).to_string()
    }

    fn from_args(args: &[String], flag: &str) -> Option<Crash> {
        let at = args.iter().position(|a| a == flag)?;
        let json: Json = serde_json::from_str(args.get(at + 1)?).ok()?;
        Some(Crash {
            times: json["times"].as_array().into_iter().flatten().filter_map(Json::as_u64).collect(),
            reason: json["reason"].as_str().unwrap_or_default().to_string(),
            in_tray: json["in_tray"].as_bool().unwrap_or_default(),
        })
    }

    /// 다시 켠 창 아래에 적는 글.
    pub fn notice(&self) -> String {
        format!("오류가 나서 앱을 다시 켰어요. 마지막 2초 안에 바꾼 것은 사라졌을 수 있어요. 까닭: {}", self.reason)
    }
}

/// 앞의 앱이 오류로 꺼지면서 이 앱을 켰으면, 그때 넘긴 것.
pub fn after_crash(args: &[String]) -> Option<Crash> {
    Crash::from_args(args, AFTER_CRASH)
}

/// 끝나는 중인 앱이 켠 것이다. 그 앱이 다 끝나기를 기다려야 한다.
pub fn is_restart(args: &[String]) -> bool {
    args.iter().any(|a| a == AFTER_CRASH || a == RESTARTED)
}

/// 설정창에서 다시 켠 것이다. 쓰던 창이므로 맨 앞에 보인다.
pub fn by_hand(args: &[String]) -> bool {
    args.iter().any(|a| a == RESTARTED)
}

/// 저장하고 끝낸 뒤에 다시 켠다.
///
/// 윈도우는 맨 앞에 있는 앱이 켠 앱만 창을 앞으로 가져오게 둔다. 그래서 창이 닫히기 전에 켠다.
/// 새 앱은 이 앱이 저장하고 다 끝나기를 기다렸다가 저장한 것을 읽는다 ([`is_restart`]).
/// 다른 OS 에서는 기다리지 않으므로 다 끝낸 뒤에 켠다.
pub fn again(cx: &mut gpui_kit::App) {
    if cfg!(windows) {
        match start_new(&[RESTARTED]) {
            Ok(new) => crate::desktop::let_come_front(new.id()),
            Err(e) => return crate::notices::show(format!("앱을 다시 켜지 못했어요: {e}"), cx),
        }
    } else {
        AGAIN.store(true, Ordering::Relaxed);
    }
    cx.quit();
}

pub fn without_plugins(args: &[String]) -> bool {
    args.iter().any(|a| a == NO_PLUGINS)
}

/// 다시 켜지 않는다고 알리려고 켠 것이면 알리고 `true` 를 돌려준다. 플러그인은 부르지 않는다.
/// 빼고 켜 볼 플러그인이 있으면 그렇게 켤지 묻는다. 어느 것 탓인지는 확실히 알 수 없어서 저절로 끄지는 않는다.
pub fn tell(args: &[String], plugin_list: Option<&std::path::Path>) -> bool {
    let Some(crash) = Crash::from_args(args, TELL_CRASH) else { return false };
    let what = format!("오류로 자꾸 꺼져서 다시 켜지 않았어요. 저장한 내용은 그대로 있어요.\n\n까닭: {}", crash.reason);
    if without_plugins(args) || !crate::plugins::has_others(plugin_list) {
        crate::desktop::tell_error(&format!("{what}\n\n앱을 직접 켜면 다시 해 볼 수 있어요."));
    } else if crate::desktop::ask_error(&format!(
        "{what}\n\n이번 한 번만 기본 플러그인만으로 켤까요? 켜진 뒤에 설정창에서 말썽인 플러그인을 끌 수 있어요. 직접 켤 때는 corathing {NO_PLUGINS} 로도 돼요."
    )) && let Err(e) = start_new(&[NO_PLUGINS])
    {
        crate::desktop::tell_error(&format!("앱을 켜지 못했어요: {e}"));
    }
    true
}

/// `past` 는 앞서 다시 켠 때들.
fn may_restart(past: &[u64], now: u64) -> bool {
    let soon = past.last().is_some_and(|last| now.saturating_sub(*last) < SOON);
    !soon && past.iter().filter(|t| now.saturating_sub(**t) < HOUR).count() < MOST
}

/// 앞서 다시 켠 때들. [`run`] 이 정하고, 그 전에는 다시 켜지 않는다.
static PAST: OnceLock<Vec<u64>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);
static IN_TRAY: AtomicBool = AtomicBool::new(false);
/// 스레드마다 마지막 panic 의 글.
static LAST: Mutex<Option<HashMap<ThreadId, String>>> = Mutex::new(None);

/// 창을 트레이로 보내거나 다시 보일 때 알려 둔다. 꺼지는 중에는 GPUI 에 물을 수 없다.
pub fn remember_tray(hidden: bool) {
    IN_TRAY.store(hidden, Ordering::Relaxed);
    say(if hidden { TRAY } else { SHOWN });
}

/// 스스로 끝내기 시작할 때 알려 둔다. 이 뒤에 꺼지는 것은 어떻게 꺼지든 다시 켜지 않는다.
pub fn leaving() {
    say(LEAVING);
}

/// 지켜보는 쪽이 읽는 곳. 앱이 끝나면 저절로 닫힌다.
static WATCHER: Mutex<Option<ChildStdin>> = Mutex::new(None);

fn say(what: u8) {
    if let Some(watcher) = WATCHER.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        let _ = watcher.write_all(&[what]);
    }
}

/// 지켜볼 프로세스를 켠다. 켜지 못해도 앱은 그대로 쓴다.
fn start_watcher() {
    let watcher = crate::desktop::with_handle_to_us(|us| {
        let args = std::env::args().skip(1);
        std::process::Command::new(std::env::current_exe()?).args([WATCH, &us.to_string()]).args(args).stdin(Stdio::piped()).spawn()
    });
    match watcher {
        Some(Ok(mut child)) => *WATCHER.lock().unwrap_or_else(PoisonError::into_inner) = child.stdin.take(),
        Some(Err(e)) => eprintln!("지켜볼 프로세스를 켜지 못했다: {e}"),
        None => {}
    }
}

/// 지켜보라고 켠 것이면 앱이 끝날 때까지 기다렸다가, 오류로 끝났으면 다시 켜고 `true` 를 돌려준다.
pub fn watch(args: &[String]) -> bool {
    let Some(at) = args.iter().position(|a| a == WATCH) else { return false };
    let mut heard = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut heard);
    let code = args.get(at + 1).and_then(|h| h.parse().ok()).and_then(crate::desktop::wait_for_end);
    if let Some(reason) = code.and_then(sudden_end)
        && !heard.contains(&LEAVING)
    {
        let past = after_crash(args).map(|c| c.times).unwrap_or_default();
        let in_tray = heard.iter().rfind(|b| [TRAY, SHOWN].contains(b)) == Some(&TRAY);
        start_after(Crash { times: past, reason, in_tray });
    }
    true
}

/// 끝난 번호가 윈도우의 오류이면 그 까닭. 작업 관리자는 1, `Stop-Process` 는 0xFFFFFFFF, 로그아웃은 0x40010004 로 끝낸다.
fn sudden_end(code: u32) -> Option<String> {
    let what = match code {
        // 명령 창에서 Ctrl+C 를 누르거나 그 창을 닫았다. 윈도우를 끄는 중에 켜졌다.
        0xC000_013A | 0xC000_0142 => return None,
        0xC000_0005 => "메모리 오류",
        0xC000_00FD => "스택 넘침",
        0xC000_0374 => "망가진 메모리",
        _ if code >> 28 == 0xC => "갑자기 꺼짐",
        _ => return None,
    };
    Some(format!("{what} (윈도우 오류 번호 0x{code:08X})"))
}

/// 앱을 돌린다. 오류로 꺼지면 다시 켠다.
pub fn run(before: Option<&Crash>, app: impl FnOnce()) {
    let _ = PAST.set(before.map(|c| c.times.clone()).unwrap_or_default());
    start_watcher();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        let text = info.payload_as_str().unwrap_or("알 수 없는 오류");
        if ends_the_app(text) {
            start_again();
            crate::desktop::end_now();
        }
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        last.get_or_insert_default().insert(std::thread::current().id(), describe(text, info));
    }));
    crate::desktop::before_windows_ends_us(|| {
        if last_reason().is_some() {
            start_again();
            crate::desktop::end_now();
        }
    });
    let ended = catch_unwind(AssertUnwindSafe(app));
    if ended.is_err() {
        start_again();
        crate::desktop::end_now();
    } else if corathing_sdk::guard::gave_up() {
        start_again();
    } else if AGAIN.load(Ordering::Relaxed)
        && let Err(e) = start_new(&[RESTARTED])
    {
        crate::desktop::tell_error(&format!("앱을 다시 켜지 못했어요. 직접 켜 주세요: {e}"));
    }
}

/// panic 이 더 올라갈 수 없는 곳에 닿으면 러스트가 이 글로 훅을 한 번 더 부르고 앱을 끝낸다.
/// `PanicHookInfo::can_unwind` 가 아직 안정판이 아니라서 글로 알아본다. `scripts/crash-check` 가 확인한다.
fn ends_the_app(text: &str) -> bool {
    ["panic in a function that cannot unwind", "panic in a destructor during cleanup"].contains(&text)
}

/// "글 (widgets/memo.rs:12)". 폴더 이름은 뒤의 둘만 남긴다.
fn describe(text: &str, info: &PanicHookInfo) -> String {
    let text: String = if text.chars().count() > LONGEST { text.chars().take(LONGEST).chain(['…']).collect() } else { text.into() };
    match info.location() {
        Some(at) => format!("{text} ({}:{})", short(at.file()), at.line()),
        None => text,
    }
}

fn short(file: &str) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    parts[parts.len().saturating_sub(3)..].join("/")
}

/// 이 스레드의 마지막 panic.
fn last_reason() -> Option<String> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner).as_ref()?.get(&std::thread::current().id()).cloned()
}

/// 새로 켜거나, 자꾸 꺼지면 까닭을 알리는 창만 띄운다. 한 번만 한다.
fn start_again() {
    let Some(past) = PAST.get() else { return };
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    leaving();
    crate::desktop::drop_tray_icon();
    start_after(Crash { times: past.clone(), reason: last_reason().unwrap_or_else(|| "알 수 없는 오류".into()), in_tray: IN_TRAY.load(Ordering::Relaxed) });
}

/// `crash.times` 는 앞서 다시 켠 때들.
fn start_after(mut crash: Crash) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let again = may_restart(&crash.times, now);
    if again {
        crash.times.retain(|t| now.saturating_sub(*t) < HOUR);
        crash.times.push(now);
    }
    eprintln!("{}", if again { "오류로 앱이 꺼져서 다시 켠다" } else { "오류로 앱이 자꾸 꺼져서 다시 켜지 않는다" });
    let crash = crash.to_arg();
    let mut args = vec![if again { AFTER_CRASH } else { TELL_CRASH }, &crash];
    // 빼고 켠 앱이 꺼졌으면 다시 켤 때도 뺀다.
    if std::env::args().any(|a| a == NO_PLUGINS) {
        args.push(NO_PLUGINS);
    }
    if let Err(e) = start_new(&args) {
        eprintln!("다시 켜지 못했다: {e}");
    }
}

fn start_new(args: &[&str]) -> std::io::Result<std::process::Child> {
    std::process::Command::new(std::env::current_exe()?).args(args).stdin(Stdio::null()).spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stops_when_it_keeps_ending() {
        let now = 1_000_000;
        assert!(may_restart(&[], now));
        assert!(may_restart(&[now - 60], now));
        assert!(!may_restart(&[now - 5], now), "켜자마자 또 꺼졌다");
        assert!(may_restart(&[now - 1800, now - 600], now));
        assert!(!may_restart(&[now - 1800, now - 600, now - 60], now), "한 시간에 세 번");
        assert!(may_restart(&[now - 3700, now - 600, now - 60], now), "한 시간이 지난 것은 세지 않는다");
        assert!(!may_restart(&[now + 30], now), "시계를 뒤로 돌려도 끝없이 켜지 않는다");
    }

    #[test]
    fn only_errors_are_sudden() {
        for (code, what) in [(0xC000_0005, "메모리 오류"), (0xC000_00FD, "스택 넘침"), (0xC000_0409, "갑자기 꺼짐"), (0xC000_041D, "갑자기 꺼짐")] {
            assert!(sudden_end(code).is_some_and(|why| why.starts_with(what) && why.contains(&format!("{code:08X}"))));
        }
        for by_someone in [0, 1, 101, 0xFFFF_FFFF, 0x4001_0004, 0xC000_013A] {
            assert_eq!(sudden_end(by_someone), None, "{by_someone:X}");
        }
    }

    #[test]
    fn a_crash_is_handed_over_whole() {
        let crash = Crash { times: vec![3, 9], reason: "\"따옴표\"와 줄\n바꿈\0".into(), in_tray: true };
        let args = ["x".to_string(), AFTER_CRASH.into(), crash.to_arg()];
        assert!(!args[2].contains('\0'), "명령줄에는 0 을 넣을 수 없다");
        assert_eq!(after_crash(&args), Some(crash));
        assert_eq!(after_crash(&args[..2]), None);
        assert_eq!(Crash::from_args(&args, TELL_CRASH), None);
    }

    #[test]
    fn a_place_is_short() {
        assert_eq!(short(r"plugins\basics\src\widgets\memo.rs"), "src/widgets/memo.rs");
        assert_eq!(short("a.rs"), "a.rs");
    }
}
