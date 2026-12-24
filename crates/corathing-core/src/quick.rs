//! 빠른 실행 바와 단축키: 누르면 데이터소스(또는 본체)에 일 하나를 시킨다.
//!
//! 저장하는 모양은 규칙과 실행 버튼이 시키는 일과 같다: 어느 데이터소스에(`source`) 무슨 일을(`action`) 어떤 인자로(`args`).
//! 이 판이 모르는 줄이 있어도 파일을 못 읽게 되지 않도록, 읽지 못한 줄은 적힌 그대로 들고 있다가 그대로 저장한다 ([`Kept`]).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};

use crate::live::host;

/// 한 줄에 놓는 버튼 수 (넘치면 다음 줄).
pub const QUICK_BAR_COLUMNS: usize = 10;

/// 시킬 일.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SavedCommand {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub action: String,
    /// 이름 → 값.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub args: Map<String, Json>,
    /// 모르는 칸.
    #[serde(flatten)]
    pub rest: Map<String, Json>,
}

impl SavedCommand {
    /// 본체에 시킬 일. 빈 인자는 뺀다.
    pub fn host(action: &str, args: &[(&str, &str)]) -> Self {
        let args = args.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_string(), Json::from(*v))).collect();
        SavedCommand { source: host::ID.into(), action: action.into(), args, rest: Map::new() }
    }

    pub fn is_host(&self, action: &str) -> bool {
        self.source == host::ID && self.action == action
    }

    /// 글자 인자. 없으면 빈 글.
    pub fn text(&self, arg: &str) -> &str {
        self.args.get(arg).and_then(Json::as_str).unwrap_or("")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickButton {
    pub label: String,
    pub command: SavedCommand,
    /// 모르는 칸.
    #[serde(flatten)]
    pub rest: Map<String, Json>,
}

impl QuickButton {
    pub fn new(label: &str, command: SavedCommand) -> Self {
        QuickButton { label: label.into(), command, rest: Map::new() }
    }
}

/// 다른 앱을 쓰고 있을 때도 듣는 단축키.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hotkey {
    /// `Ctrl+Alt+K` 모양 ([`Keys`]).
    pub keys: String,
    pub command: SavedCommand,
    /// 모르는 칸.
    #[serde(flatten)]
    pub rest: Map<String, Json>,
}

impl Hotkey {
    pub fn new(keys: &str, command: SavedCommand) -> Self {
        Hotkey { keys: keys.into(), command, rest: Map::new() }
    }
}

/// 읽은 것. 모양을 모르면 적힌 그대로 둔다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Kept<T> {
    Known(T),
    Unknown(Json),
}

impl<T> Kept<T> {
    pub fn known(&self) -> Option<&T> {
        match self {
            Kept::Known(it) => Some(it),
            Kept::Unknown(_) => None,
        }
    }
}

/// 처음부터 있는 단축키.
pub fn default_hotkeys() -> Vec<Kept<Hotkey>> {
    vec![
        Kept::Known(Hotkey::new("Ctrl+Alt+C", SavedCommand::host(host::SHOW, &[]))),
        Kept::Known(Hotkey::new("Ctrl+Alt+Space", SavedCommand::host(host::QUICK_BAR, &[]))),
    ]
}

/// 처음 쓸 때 들어가는 버튼들. `home` 은 사용자 폴더.
pub fn default_buttons(home: Option<&std::path::Path>) -> Vec<Kept<QuickButton>> {
    let mut buttons = Vec::new();
    for (label, name) in [("문서", "Documents"), ("다운로드", "Downloads"), ("바탕 화면", "Desktop")] {
        if let Some(home) = home {
            buttons.push(QuickButton::new(label, SavedCommand::host(host::OPEN, &[(host::TARGET, &home.join(name).display().to_string())])));
        }
    }
    if cfg!(windows) {
        for (label, app) in [("메모장", "notepad.exe"), ("계산기", "calc.exe"), ("작업 관리자", "taskmgr.exe")] {
            buttons.push(QuickButton::new(label, SavedCommand::host(host::RUN, &[(host::APP, app)])));
        }
    }
    for (label, link) in [("Corathing", "https://corathing.com"), ("GitHub", "https://github.com")] {
        buttons.push(QuickButton::new(label, SavedCommand::host(host::OPEN, &[(host::TARGET, link)])));
    }
    for (label, text) in [("메일 주소", "me@example.com"), ("인사말", "오늘도 수고 많으셨습니다.")] {
        buttons.push(QuickButton::new(label, SavedCommand::host(host::COPY, &[(host::TEXT, text)])));
    }
    buttons.into_iter().map(Kept::Known).collect()
}

/// 형식 2 까지의 버튼(`kind`, `target`, `args`)을 새 모양으로 바꾼다. 모르는 버튼은 그대로 둔다.
pub fn from_format_2(button: Json) -> Json {
    let text = |key: &str| button.get(key).and_then(Json::as_str).unwrap_or("");
    let target = text("target");
    let command = match text("kind") {
        "link" | "file" | "folder" => SavedCommand::host(host::OPEN, &[(host::TARGET, target)]),
        "app" => SavedCommand::host(host::RUN, &[(host::APP, target), (host::ARGS, text("args"))]),
        "copy" => SavedCommand::host(host::COPY, &[(host::TEXT, target)]),
        _ => return button,
    };
    json!(QuickButton::new(text("label"), command))
}

/// 단축키: 같이 누르는 키(둘 이상)와 글쇠 하나. 하나만 쓰면 Ctrl+C 처럼 다른 앱에서 늘 쓰는 키를 빼앗는다.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Keys {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    key: String,
}

/// 글자·숫자·F1~F12 말고 쓸 수 있는 글쇠.
const NAMED_KEYS: [&str; 11] = ["Space", "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown", "Insert", "Delete"];

impl Keys {
    /// 누른 것에서 만든다. 단축키로 쓸 수 없으면 까닭.
    pub fn new(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> Result<Self, String> {
        let one = key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric());
        let function = key.strip_prefix(['f', 'F']).and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (1..=12).contains(&n));
        let key = match NAMED_KEYS.iter().find(|name| name.eq_ignore_ascii_case(key)) {
            Some(name) => name.to_string(),
            None if one || function => key.to_uppercase(),
            None => return Err(format!("'{key}' 는 단축키로 쓸 수 없어요. 글자, 숫자, F1~F12, 방향키를 쓸 수 있어요")),
        };
        if [ctrl, alt, shift, win].iter().filter(|on| **on).count() < 2 {
            return Err("Ctrl, Alt, Shift, Win 가운데 둘 이상과 같이 눌러 주세요".into());
        }
        Ok(Keys { ctrl, alt, shift, win, key })
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or("");
        let known = ["ctrl", "alt", "shift", "win"];
        let held: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
        if key.is_empty() || held.iter().any(|p| !known.contains(&p.as_str())) {
            return Err(format!("'{text}' 는 단축키로 읽을 수 없어요"));
        }
        let on = |name: &str| held.iter().any(|p| p == name);
        Self::new(on("ctrl"), on("alt"), on("shift"), on("win"), key)
    }
}

impl std::fmt::Display for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&self.key)
    }
}

/// 단축키마다 등록할 것, 또는 등록하지 못하는 까닭. 같은 키를 두 번 쓰면 앞의 것만 등록한다. 모르는 줄은 None.
pub fn wanted(hotkeys: &[Kept<Hotkey>]) -> Vec<Option<Result<Keys, String>>> {
    let mut used: Vec<Keys> = Vec::new();
    let mut check = |hotkey: &Hotkey| {
        if hotkey.keys.is_empty() {
            return Err("눌러서 정해 주세요".to_string());
        }
        let keys = Keys::parse(&hotkey.keys)?;
        if used.contains(&keys) {
            return Err("위에서 이미 쓰는 단축키예요".into());
        }
        used.push(keys.clone());
        Ok(keys)
    };
    hotkeys.iter().map(|h| h.known().map(&mut check)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_buttons_fill_one_row_and_round_trip() {
        let buttons = default_buttons(Some(std::path::Path::new("/home/me")));
        assert!((7..=QUICK_BAR_COLUMNS).contains(&buttons.len()));
        let text = serde_json::to_string(&buttons).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Kept<QuickButton>>>(&text).unwrap(), buttons);
        assert!(buttons.iter().all(|b| b.known().is_some()));
        assert!(default_buttons(None).iter().all(|b| !b.known().unwrap().command.text(host::TARGET).contains("Documents")));
    }

    #[test]
    fn old_buttons_become_commands() {
        let command = |button: Json| from_format_2(button)["command"].clone();
        for kind in ["link", "file", "folder"] {
            assert_eq!(command(json!({ "label": "a", "kind": kind, "target": "x" })), json!({ "source": "host", "action": "open", "args": { "target": "x" } }));
        }
        let app = json!({ "label": "메모장", "kind": "app", "target": "notepad.exe", "args": "\"C:\\My Files\\a.txt\"" });
        assert_eq!(
            from_format_2(app),
            json!({ "label": "메모장", "command": { "source": "host", "action": "run", "args": { "app": "notepad.exe", "args": "\"C:\\My Files\\a.txt\"" } } })
        );
        assert_eq!(command(json!({ "label": "a", "kind": "copy", "target": "글" })), json!({ "source": "host", "action": "copy", "args": { "text": "글" } }));
        assert_eq!(command(json!({ "label": "빈 것", "kind": "link", "target": "" })), json!({ "source": "host", "action": "open" }));
        let odd = json!({ "label": "a", "kind": "teleport", "target": "x" });
        assert_eq!(from_format_2(odd.clone()), odd);
    }

    #[test]
    fn unknown_lines_and_fields_are_kept() {
        let saved = json!([
            { "label": "조명", "command": { "source": "ds1", "action": "toggle", "args": { "point": "light", "level": 3 }, "when": "night" }, "icon": "bulb" },
            { "label": "나중 버튼", "widget": { "a": 1 } },
            "글자만",
        ]);
        let buttons: Vec<Kept<QuickButton>> = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(buttons.iter().map(|b| b.known().is_some()).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(json!(buttons), saved);
    }

    #[test]
    fn keys_are_read_and_written_the_same_way() {
        for text in ["Ctrl+Alt+C", "Ctrl+Alt+Space", "Ctrl+Alt+Shift+Win+F12", "Alt+Shift+0", "Ctrl+Win+PageUp"] {
            assert_eq!(Keys::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Keys::parse("alt + ctrl + k").unwrap().to_string(), "Ctrl+Alt+K");
        for text in ["", "C", "Ctrl+C", "Ctrl+Alt+", "Ctrl+Alt", "Ctrl+Meta+C", "Ctrl+Alt+F13", "Ctrl+Alt+한", "Ctrl+Alt+A+B"] {
            assert!(Keys::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn the_first_of_two_equal_hotkeys_wins() {
        let mut hotkeys = default_hotkeys();
        hotkeys.push(Kept::Known(Hotkey::new("alt+ctrl+c", SavedCommand::default())));
        hotkeys.push(Kept::Unknown(json!(1)));
        hotkeys.push(Kept::Known(Hotkey::new("", SavedCommand::default())));
        let wanted = wanted(&hotkeys);
        assert!(matches!(&wanted[..], [Some(Ok(_)), Some(Ok(_)), Some(Err(_)), None, Some(Err(_))]));
    }
}
