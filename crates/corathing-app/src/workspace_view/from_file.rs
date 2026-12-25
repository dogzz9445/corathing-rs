//! 보드 파일([`board_file`](corathing_sdk::corathing_core::board_file))로 새 보드 만들기.
//!
//! 복사한 글이나 고른 파일을 살펴서, 틀린 곳을 모두 알리거나 무엇이 생기는지 보인다. "만들기" 를 눌러야 만든다.
//! 남이나 AI 가 쓴 파일일 수 있어서, 실행하는 것과 새 데이터소스의 설정을 글자 그대로 보인다.

use corathing_sdk::corathing_core::board_file::{self, Plan};
use corathing_sdk::corathing_core::text::in_plain_sight;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ClipboardItem, Context, Div, Hsla, MouseButton, MouseDownEvent, PathPromptOptions, SharedString, Window, div, px};

use super::WorkspaceView;
use super::boards::{TabWork, menu_item};
use super::edit::{GAP, board_width};
use crate::confirm::answer_button;
use crate::data_sources;
use crate::ui::{Palette, dropdown, main_pill, panel, pill};

/// 살펴본 결과: 만들 것이거나, 틀린 곳들.
pub(super) type Checked = Result<Plan, Vec<String>>;

impl WorkspaceView {
    /// "＋ 보드" 옆의 ▾ 에서 열리는 메뉴.
    pub(super) fn new_board_menu(&self, p: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let items = vec![
            menu_item("복사한 파일로 만들기", p.foreground, p, cx, |this, window, cx| {
                let copied = cx.read_from_clipboard().and_then(|item| item.text());
                this.look_at_file(copied.ok_or_else(|| "복사한 글이 없어요. 보드 파일의 내용을 복사한 뒤에 다시 눌러 주세요".into()), window, cx);
            }),
            menu_item("저장한 파일 고르기…", p.foreground, p, cx, Self::pick_board_file),
            menu_item("AI에게 줄 설명 복사", p.foreground, p, cx, Self::copy_guide),
        ];
        gpui_kit::deferred(dropdown(32.0, 190.0, items, p).left_0()).with_priority(1)
    }

    fn pick_board_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_work = None;
        cx.notify();
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("보드 파일 열기".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let text = match picked.await {
                Ok(Ok(Some(paths))) if !paths.is_empty() => std::fs::read_to_string(&paths[0]).map_err(|e| format!("파일을 읽지 못했어요: {e}")),
                Ok(Err(e)) => Err(format!("파일을 고르는 창을 열지 못했어요: {e}")),
                _ => return,
            };
            let _ = this.update_in(cx, |this, window, cx| this.look_at_file(text, window, cx));
        })
        .detach();
    }

    /// 파일의 글을 살피고 결과를 보인다. 아직 아무것도 만들지 않는다.
    pub(super) fn look_at_file(&mut self, text: Result<String, String>, window: &mut Window, cx: &mut Context<Self>) {
        let existing = data_sources::existing(cx);
        let checked = text.map_err(|problem| vec![problem]).and_then(|text| board_file::check(&text, &*self.registry, &existing));
        window.focus(&self.focus, cx);
        self.tab_work = Some(TabWork::FromFile(checked));
        cx.notify();
    }

    /// 보여 준 대로 데이터소스와 보드를 만들고 그 보드를 연다.
    pub(super) fn make_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(TabWork::FromFile(Ok(plan))) = self.tab_work.take() else { return };
        // 데이터소스 창은 따로 떠 있어서, 보여 준 뒤에 지웠을 수 있다.
        let now = data_sources::existing(cx);
        if let Some(gone) = plan.reused.iter().find(|r| now.iter().all(|e| e.id != r.id)) {
            self.tab_work = Some(TabWork::FromFile(Err(vec![format!("그사이 '{}' 데이터소스가 지워졌어요. 파일을 다시 열어 주세요", gone.name)])));
            return cx.notify();
        }
        let ids = data_sources::add_from_file(&plan, cx);
        let board = plan.board(&ids, board_width(window), GAP);
        self.switch_board(|ws| ws.add_board(board), window, cx);
        self.tell_choices(cx);
    }

    /// 살펴본 결과를 보이는 창.
    pub(super) fn file_window(&self, window: &Window, p: &Palette, cx: &Context<Self>) -> Option<Div> {
        let Some(TabWork::FromFile(checked)) = &self.tab_work else { return None };
        let close = |label| {
            answer_button(pill(label, false, p.border, p), cx, |this: &mut Self, _, cx| {
                this.tab_work = None;
                cx.notify();
            })
        };
        let (title, body, buttons) = match checked {
            Ok(plan) => {
                let make = answer_button(main_pill("만들기", p), cx, |this: &mut Self, window, cx| this.make_board(window, cx));
                (format!("새 보드: {}", in_plain_sight(&plan.name)), shown(plan, p), [close("그만두기"), make])
            }
            Err(problems) => {
                let text = problems.join("\n");
                let copy = answer_button(pill("틀린 곳 복사", false, p.border, p), cx, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())));
                let lead = "아무것도 만들지 않았어요. 아래 글을 복사해서 파일을 써 준 AI 에게 주면 고쳐 줘요.";
                let mut body = vec![div().text_xs().text_color(p.muted).child(lead).into_any_element()];
                body.extend(problems.iter().map(|line| literal(line.clone(), p.foreground, p)));
                (format!("파일에 고칠 곳이 {}군데 있어요", problems.len()), body, [copy, close("닫기")])
            }
        };
        let room = (f32::from(window.viewport_size().height) - 220.0).max(120.0);
        let card = panel(p)
            .w(px(560.0))
            .gap_3()
            .shadow_lg()
            .child(div().text_sm().child(SharedString::from(title)))
            .child(div().id("board-file").max_h(px(room)).overflow_y_scroll().flex().flex_col().gap_2().children(body))
            .child(div().flex().justify_end().gap_2().children(buttons));
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.background.opacity(0.7))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| cx.stop_propagation())
                .child(card),
        )
    }
}

/// 만들면 생기는 것. 실행하는 것을 맨 위에 둔다.
fn shown(plan: &Plan, p: &Palette) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let heading = |text: String, color: Hsla| div().pt_1().text_xs().text_color(color).child(text).into_any_element();
    let counts = [(plan.cards.len(), "카드 ", "장"), (plan.sources.len(), "새 데이터소스 ", "개"), (plan.reused.len(), "그대로 쓰는 데이터소스 ", "개")];
    let counts: Vec<String> = counts.iter().filter(|(n, ..)| *n > 0).map(|(n, name, unit)| format!("{name}{n}{unit}")).collect();
    out.push(div().text_xs().text_color(p.muted).child(format!("{} 만들기를 누르기 전에는 아무것도 바뀌지 않아요.", counts.join(", ") + ".")).into_any_element());
    if !plan.runs.is_empty() {
        out.push(heading("이 PC 에서 실행하거나 여는 것이 있어요. 아는 것인지 꼭 봐 주세요".into(), p.warning));
        out.extend(plan.runs.iter().map(|run| literal(run.clone(), p.foreground, p)));
    }
    if !plan.notes.is_empty() {
        out.push(heading("알아 둘 것".into(), p.muted));
        out.extend(plan.notes.iter().map(|note| literal(note.clone(), p.muted, p)));
    }
    if !plan.sources.is_empty() {
        out.push(heading(format!("새 데이터소스 {}개와 그 설정", plan.sources.len()), p.muted));
        for source in &plan.sources {
            out.push(literal(format!("{} ({})\n{:#}", source.name, source.kind_name, source.config), p.foreground, p));
        }
    }
    if !plan.reused.is_empty() {
        out.push(heading("이미 있어서 그대로 쓰는 데이터소스 (설정은 바꾸지 않아요)".into(), p.muted));
        out.extend(plan.reused.iter().map(|r| literal(format!("{} ({})", r.name, r.kind_name), p.foreground, p)));
    }
    out.push(heading(format!("카드 {}장", plan.cards.len()), p.muted));
    for card in &plan.cards {
        let name = card.title.as_ref().map_or(card.widget_name.clone(), |title| format!("{title} ({})", card.widget_name));
        let state = if card.state.is_null() { String::new() } else { format!("\n{}", card.state) };
        out.push(literal(format!("{name}{state}"), p.foreground, p));
    }
    out
}

/// 파일에 적힌 글을 줄이지 않고 보인다. 눈에 안 보이는 글자도 드러낸다.
fn literal(text: String, color: Hsla, p: &Palette) -> AnyElement {
    let text = in_plain_sight(&text);
    div().w_full().px_2().py_1().rounded_md().bg(p.background).text_xs().text_color(color).child(SharedString::from(text)).into_any_element()
}
