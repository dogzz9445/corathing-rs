//! 빠른 실행 바: 핫키를 누르면 화면 위쪽에 뜨는 버튼 줄 (매크로 키패드처럼).
//! 버튼 하나가 할 일 하나: 링크·파일·폴더 열기, 앱 실행, 글 복사.

use serde::{Deserialize, Serialize};

/// 한 줄에 놓는 버튼 수 (넘치면 다음 줄).
pub const QUICK_BAR_COLUMNS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuickKind {
    Link,
    File,
    Folder,
    App,
    /// `target` 글자를 클립보드에 복사한다.
    Copy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickAction {
    pub label: String,
    pub kind: QuickKind,
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
}

impl QuickAction {
    fn new(label: &str, kind: QuickKind, target: impl Into<String>) -> Self {
        Self { label: label.into(), kind, target: target.into(), args: String::new() }
    }
}

/// 처음 쓸 때 들어가는 버튼들. `home` 은 사용자 폴더.
pub fn default_actions(home: Option<&std::path::Path>) -> Vec<QuickAction> {
    let folder = |name: &str| home.map(|h| h.join(name).display().to_string()).unwrap_or_default();
    let mut actions = vec![
        QuickAction::new("문서", QuickKind::Folder, folder("Documents")),
        QuickAction::new("다운로드", QuickKind::Folder, folder("Downloads")),
        QuickAction::new("바탕 화면", QuickKind::Folder, folder("Desktop")),
    ];
    if cfg!(windows) {
        actions.push(QuickAction::new("메모장", QuickKind::App, "notepad.exe"));
        actions.push(QuickAction::new("계산기", QuickKind::App, "calc.exe"));
        actions.push(QuickAction::new("작업 관리자", QuickKind::App, "taskmgr.exe"));
    }
    actions.extend([
        QuickAction::new("Corathing", QuickKind::Link, "https://corathing.com"),
        QuickAction::new("GitHub", QuickKind::Link, "https://github.com"),
        QuickAction::new("메일 주소", QuickKind::Copy, "me@example.com"),
        QuickAction::new("인사말", QuickKind::Copy, "오늘도 수고 많으셨습니다."),
    ]);
    actions.retain(|a| !a.target.is_empty());
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_fill_one_row_and_round_trip() {
        let actions = default_actions(Some(std::path::Path::new("/home/me")));
        assert!(actions.len() <= QUICK_BAR_COLUMNS);
        assert!(actions.len() >= 7);
        let text = serde_json::to_string(&actions).unwrap();
        assert_eq!(serde_json::from_str::<Vec<QuickAction>>(&text).unwrap(), actions);
        assert!(text.contains("\"kind\":\"folder\""));
    }

    #[test]
    fn skips_folders_without_home() {
        let actions = default_actions(None);
        assert!(actions.iter().all(|a| a.kind != QuickKind::Folder));
    }
}
