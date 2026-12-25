//! 보드를 파일로 내보내기와, AI 에게 줄 설명 복사 ([`board_export`](corathing_sdk::corathing_core::board_export)).

use corathing_sdk::corathing_core::board_export::{export, guide};
use corathing_sdk::corathing_core::board_file::{Existing, check};
use corathing_sdk::corathing_core::workspace::write_whole;
use corathing_sdk::live::host;
use gpui_kit::{ClipboardItem, Context, Window};

use super::WorkspaceView;
use crate::data_sources;

/// 설명에 넣는 예. 시험이 이 파일을 살펴본다.
const EXAMPLE: &str = include_str!("../../../../docs/board-example.json");

impl WorkspaceView {
    pub(super) fn copy_guide(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.tab_work = None;
        let text = guide(&*self.registry, &data_sources::existing(cx), EXAMPLE.trim());
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.tell("설명을 복사했어요. 쓰시는 AI 의 대화에 붙이고, 맨 아래에 원하는 보드를 적어 주세요".into(), cx);
    }

    pub(super) fn copy_board(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((_, text, said)) = self.board_as_file(index, cx) else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.tell(format!("보드를 복사했어요. {said}"), cx);
    }

    pub(super) fn save_board(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, text, said)) = self.board_as_file(index, cx) else { return };
        let folder = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default();
        let picked = cx.prompt_for_new_path(&folder, Some(&file_name(&name)));
        cx.spawn_in(window, async move |this, cx| {
            let said = match picked.await {
                Ok(Ok(Some(path))) => match write_whole(&path, &text) {
                    Ok(()) => format!("보드를 저장했어요: {}. {said}", path.display()),
                    Err(e) => format!("보드를 저장하지 못했어요: {e}"),
                },
                Ok(Err(e)) => format!("저장할 곳을 고르는 창을 열지 못했어요: {e}"),
                _ => return,
            };
            let _ = this.update(cx, |this, cx| this.tell(said, cx));
        })
        .detach();
    }

    /// (보드 이름, 파일의 글, 내보낸 뒤에 할 말).
    fn board_as_file(&mut self, index: usize, cx: &mut Context<Self>) -> Option<(String, String, String)> {
        self.tab_work = None;
        cx.notify();
        self.gather(cx);
        let board = self.ws.projects[self.ws.selected_project].workflows.get(index)?;
        let file = export(board, &self.ws.data_sources, &*self.registry);
        let mut said = vec!["비밀번호와 토큰은 뺐어요. 메모나 변수에 적은 글은 들어 있으니 남에게 주기 전에 봐 주세요".to_string()];
        said.extend(file.notes);
        // 이 PC 에서도 이미 맞지 않는 곳(지운 값을 가리키는 카드)은 다른 곳에서 열 때 막힌다.
        let host = Existing { id: host::ID.into(), actions: Some(host::ACTIONS.map(String::from).into()), ..Default::default() };
        if let Err(problems) = check(&file.text, &*self.registry, &[host]) {
            said.push(format!("다른 곳에서 열기 전에 고칠 곳이 있어요: {}", problems.join(", ")));
        }
        Some((board.name.clone(), file.text, said.join(". ")))
    }

    fn tell(&mut self, text: String, cx: &mut Context<Self>) {
        self.notice = Some(text.into());
        cx.notify();
    }
}

/// 파일 이름에 쓸 수 없는 글자를 `_` 로 바꾼다.
fn file_name(board: &str) -> String {
    let name: String = board.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let name = name.trim().trim_end_matches('.');
    format!("{}.json", if name.is_empty() { "보드" } else { name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_names_become_file_names() {
        assert_eq!(file_name("공부방 2/3: \"a\""), "공부방 2_3_ _a_.json");
        assert_eq!((file_name(" .. "), file_name("일상.")), ("보드.json".into(), "일상.json".into()));
    }
}
