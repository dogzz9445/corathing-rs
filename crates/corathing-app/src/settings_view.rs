//! 설정창: 창 자리(켤 때 자리, 크기, 항상 위), 빠른 실행 바(자리, 버튼 목록), 단축키, 플러그인.
//! 바꾸면 바로 전역 설정에 들어가고, 본 창이 2초마다 workspace.json 에 저장한다. 플러그인을 끄고 켠 것만 바로 plugins.json 에 적는다.

use corathing_sdk::corathing_core::live::host;
use corathing_sdk::corathing_core::plugin_list::ALWAYS_ON;
use corathing_sdk::corathing_core::quick::{Hotkey, Kept, Keys, QuickButton, SavedCommand};
use corathing_sdk::corathing_core::settings::{BarPosition, Placement};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Div, Entity, FocusHandle, Global, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    SharedString, Window, div, px, size,
};

use crate::app_settings;
use crate::command_editor::{self, CommandEditor};
use crate::hotkeys::{self, Hotkeys, Paused};
use crate::plugins::{self, Outcome, PluginReport, Plugins};
use crate::quick_bar::{self, QuickButtons};
use crate::ui::{Palette, main_pill, panel, pill};

/// 쉽게 고를 수 있게 버튼 수를 묶어 둔다 (한 줄 10개 × 2줄). 단축키도 같은 수까지.
const MAX_ROWS: usize = 20;

/// 본 창. "지금 적용" 이 옮길 창.
pub struct MainWindow(pub AnyWindowHandle);
impl Global for MainWindow {}

#[derive(Default)]
struct OpenSettings(Option<AnyWindowHandle>);
impl Global for OpenSettings {}

pub fn open(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenSettings>().and_then(|s| s.0) {
        if handle.update(cx, |_, window, _| window.activate_window()).is_ok() {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(680.0), px(760.0)), cx);
    let options = crate::chrome::window_options(bounds, "Corathing 설정");
    let task = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| SettingsView::new(window, cx)));
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = task.await {
            let _ = cx.update(|cx| cx.set_global(OpenSettings(Some(handle))));
        }
    })
    .detach();
}

/// 버튼이나 단축키 한 줄. 모르는 줄은 고칠 수 없고 옮기고 지울 수만 있다.
struct Row<T> {
    kept: Kept<T>,
    editor: Option<Entity<CommandEditor>>,
}

struct ButtonRow {
    row: Row<QuickButton>,
    label: Option<Entity<InputState>>,
}

pub struct SettingsView {
    width: Entity<InputState>,
    height: Entity<InputState>,
    buttons: Vec<ButtonRow>,
    hotkeys: Vec<Row<Hotkey>>,
    /// 새 단축키를 누르기를 기다리는 줄.
    recording: Option<usize>,
    record_focus: FocusHandle,
    message: Option<SharedString>,
}

impl SettingsView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::chrome::soften_border(window, cx);
        let prefs = app_settings::get(cx).window;
        let width = Self::number_input(prefs.width, window, cx);
        let height = Self::number_input(prefs.height, window, cx);
        let buttons = cx.try_global::<QuickButtons>().map(|b| b.0.clone()).unwrap_or_default();
        let buttons = buttons.into_iter().map(|b| Self::button_row(b, window, cx)).collect();
        let hotkeys = hotkeys::list(cx).into_iter().map(|h| Self::hotkey_row(h, window, cx)).collect();
        let record_focus = cx.focus_handle();
        cx.on_blur(&record_focus, window, |this, _, cx| this.stop_recording(cx)).detach();
        // 누르기를 기다리다 창을 닫아도 단축키가 다시 듣게 한다.
        cx.on_release(|_, cx| cx.set_global(Paused(false))).detach();
        cx.observe_global::<hotkeys::Refused>(|_, cx| cx.notify()).detach();
        Self { width, height, buttons, hotkeys, recording: None, record_focus, message: None }
    }

    fn number_input(value: f32, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(format!("{}", value.round() as i32)));
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _window, cx| {
            if let InputEvent::Change = event {
                this.store_size(cx);
            }
        })
        .detach();
        input
    }

    fn editor(command: SavedCommand, label: Option<Entity<InputState>>, window: &mut Window, cx: &mut Context<Self>) -> Entity<CommandEditor> {
        let editor = cx.new(|cx| CommandEditor::new(command, label, window, cx));
        cx.subscribe(&editor, |this, _, _: &command_editor::Changed, cx| this.store_rows(cx)).detach();
        editor
    }

    fn button_row(kept: Kept<QuickButton>, window: &mut Window, cx: &mut Context<Self>) -> ButtonRow {
        let Some(button) = kept.known().cloned() else { return ButtonRow { row: Row { kept, editor: None }, label: None } };
        let label = cx.new(|cx| InputState::new(window, cx).placeholder("이름").default_value(button.label));
        cx.subscribe_in(&label, window, |this, _, event: &InputEvent, _window, cx| {
            if let InputEvent::Change = event {
                this.store_rows(cx);
            }
        })
        .detach();
        let editor = Self::editor(button.command, Some(label.clone()), window, cx);
        ButtonRow { row: Row { kept, editor: Some(editor) }, label: Some(label) }
    }

    fn hotkey_row(kept: Kept<Hotkey>, window: &mut Window, cx: &mut Context<Self>) -> Row<Hotkey> {
        let editor = kept.known().map(|h| h.command.clone()).map(|command| Self::editor(command, None, window, cx));
        Row { kept, editor }
    }

    fn store_size(&mut self, cx: &mut Context<Self>) {
        let w = self.width.read(cx).value().trim().parse::<f32>().ok();
        let h = self.height.read(cx).value().trim().parse::<f32>().ok();
        app_settings::update(cx, |s| {
            if let Some(w) = w {
                s.window.width = w;
            }
            if let Some(h) = h {
                s.window.height = h;
            }
        });
    }

    /// 칸에 적힌 것을 버튼과 단축키 목록에 옮기고 전역에 넣는다.
    fn store_rows(&mut self, cx: &mut Context<Self>) {
        for ButtonRow { row, label } in &mut self.buttons {
            if let (Kept::Known(button), Some(editor), Some(label)) = (&mut row.kept, &row.editor, label) {
                button.label = label.read(cx).value().to_string();
                button.command = editor.read(cx).command().clone();
            }
        }
        for row in &mut self.hotkeys {
            if let (Kept::Known(hotkey), Some(editor)) = (&mut row.kept, &row.editor) {
                hotkey.command = editor.read(cx).command().clone();
            }
        }
        cx.set_global(QuickButtons(self.buttons.iter().map(|b| b.row.kept.clone()).collect()));
        cx.set_global(Hotkeys(self.hotkeys.iter().map(|h| h.kept.clone()).collect()));
        cx.notify();
    }

    fn set_placement(&mut self, placement: Placement, cx: &mut Context<Self>) {
        app_settings::update(cx, |s| s.window.placement = placement);
        self.message = Some(format!("다음에 켤 때 {} 에 놓아요", placement.label()).into());
        cx.notify();
    }

    fn set_topmost(&mut self, on: bool, cx: &mut Context<Self>) {
        app_settings::update(cx, |s| s.window.always_on_top = on);
        self.apply_now(cx);
    }

    fn apply_now(&mut self, cx: &mut Context<Self>) {
        self.store_size(cx);
        let Some(main) = cx.try_global::<MainWindow>().map(|m| m.0) else { return };
        let line = main.update(cx, |_, window, cx| app_settings::apply_now(window, cx)).unwrap_or_else(|_| "본 창이 없어요".into());
        self.message = Some(line.into());
        cx.notify();
    }

    fn is_full(&mut self, count: usize, what: &str) -> bool {
        if count >= MAX_ROWS {
            self.message = Some(format!("{what} {MAX_ROWS}개까지예요").into());
        }
        count >= MAX_ROWS
    }

    fn add_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_full(self.buttons.len(), "버튼은") {
            let button = QuickButton::new("새 버튼", SavedCommand::host(host::OPEN, &[]));
            self.buttons.push(Self::button_row(Kept::Known(button), window, cx));
        }
        self.store_rows(cx);
    }

    fn add_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_full(self.hotkeys.len(), "단축키는") {
            let hotkey = Hotkey::new("", SavedCommand::host(host::OPEN, &[]));
            self.hotkeys.push(Self::hotkey_row(Kept::Known(hotkey), window, cx));
            self.record(self.hotkeys.len() - 1, window, cx);
        }
        self.store_rows(cx);
    }

    fn remove_button(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.buttons.len() {
            self.buttons.remove(index);
        }
        self.store_rows(cx);
    }

    fn remove_hotkey(&mut self, index: usize, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        if index < self.hotkeys.len() {
            self.hotkeys.remove(index);
        }
        self.store_rows(cx);
    }

    fn move_button(&mut self, index: usize, up: bool, cx: &mut Context<Self>) {
        let other = if up { index.checked_sub(1) } else { Some(index + 1) };
        if let Some(other) = other.filter(|&o| o < self.buttons.len()) {
            self.buttons.swap(index, other);
        }
        self.store_rows(cx);
    }

    /// 이 줄의 단축키를 새로 누르기를 기다린다.
    fn record(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = Some(index);
        cx.set_global(Paused(true));
        window.focus(&self.record_focus, cx);
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            cx.set_global(Paused(false));
            cx.notify();
        }
    }

    /// 기다리던 줄에 누른 단축키를 넣는다. 쓸 수 없는 것이면 까닭을 보이고 계속 기다린다.
    fn pressed(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(index) = self.recording else { return };
        cx.stop_propagation();
        let (held, key) = (event.keystroke.modifiers, event.keystroke.key.as_str());
        if key == "escape" {
            return self.stop_recording(cx);
        }
        match Keys::new(held.control, held.alt, held.shift, held.platform, key) {
            Ok(keys) => {
                if let Some(Row { kept: Kept::Known(hotkey), .. }) = self.hotkeys.get_mut(index) {
                    hotkey.keys = keys.to_string();
                }
                self.message = None;
                self.stop_recording(cx);
                self.store_rows(cx);
            }
            Err(problem) => {
                self.message = Some(problem.into());
                cx.notify();
            }
        }
    }

    /// 버튼 한 줄: 번호, 시킬 일, 옮기기와 지우기.
    fn button_line(&self, i: usize, ButtonRow { row, .. }: &ButtonRow, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let number = if i < 10 { format!("{}", (i + 1) % 10) } else { "·".into() };
        let button = |label: &'static str| small_button(label, p.border);
        line()
            .child(div().w(px(14.0)).pt_1p5().text_xs().text_color(p.muted).child(number))
            .child(what(&row.editor, quick_bar::UNKNOWN, p))
            .child(button("↑").on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.move_button(i, true, cx))))
            .child(button("↓").on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.move_button(i, false, cx))))
            .child(button("×").on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.remove_button(i, cx))))
            .into_any_element()
    }

    /// 단축키 한 줄: 누르는 키, 시킬 일, 지우기. 쓸 수 없으면 아래에 까닭.
    fn hotkey_line(&self, i: usize, row: &Row<Hotkey>, problem: Option<String>, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let recording = self.recording == Some(i);
        let keys = row.kept.known().map(|hotkey| {
            let text = if recording { "누르세요 · Esc 취소" } else if hotkey.keys.is_empty() { "눌러서 정하기" } else { &hotkey.keys };
            let keys = if recording { main_pill(text.to_string(), p) } else { pill(text.to_string(), false, p.border, p) };
            keys
                .w(px(150.0))
                .flex_none()
                .text_center()
                .truncate()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        this.record(i, w, cx);
                    }),
                )
        });
        let remove = small_button("×", p.border)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.remove_hotkey(i, cx)));
        let problem = problem.filter(|_| !recording);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(line().children(keys).child(what(&row.editor, "모르는 단축키", p)).child(remove))
            .children(problem.map(|text| div().text_xs().text_color(p.warning).child(text)))
            .into_any_element()
    }

    fn set_plugin(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        self.message = plugins::set_on(id, on, cx).err().map(|e| format!("플러그인을 끄거나 켜지 못했어요: {e}").into());
        cx.notify();
    }

    fn open_plugin_folder(&mut self, cx: &mut Context<Self>) {
        let opened = plugins::folder().ok_or("폴더가 없어요".to_string()).and_then(|dir| open::that_detached(dir).map_err(|e| e.to_string()));
        self.message = opened.err().map(|e| format!("플러그인 폴더를 열지 못했어요: {e}").into());
        cx.notify();
    }

    /// 플러그인 한 줄: 이름과 파일, 지금 어떤지, 끄고 켜기.
    fn plugin_line(&self, plugins: &Plugins, report: &PluginReport, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let (name, counts) = plugins.about(report);
        let counts = counts.map(|(widgets, sources)| format!("위젯 {widgets}개 · 데이터소스 {sources}개"));
        let (now, color) = match &report.outcome {
            Outcome::Loaded { .. } => ("켜짐", p.accent),
            Outcome::Off => ("꺼 둠", p.muted),
            Outcome::LeftOut => ("이번에는 빼고 켬", p.muted),
            Outcome::Rejected { .. } | Outcome::Failed(_) => ("불러오지 못함", p.warning),
        };
        let on = plugins.will_be_on(report);
        let next = plugins.is_waiting(report).then_some(if on { "앱을 다시 켜면 켜져요" } else { "앱을 다시 켜면 꺼져요" });
        let id = report.id.clone();
        let switch = if report.id == ALWAYS_ON {
            div().text_xs().text_color(p.muted).child("늘 켜 둬요").into_any_element()
        } else {
            Switch::new(SharedString::from(id.clone()))
                .checked(on)
                .on_click(cx.listener(move |this, checked: &bool, _w, cx| this.set_plugin(&id, *checked, cx)))
                .into_any_element()
        };
        let info = plugins.info(report);
        let version = info.map_or("버전 정보 없음".into(), |i| i.version.clone());
        let authors = info.map(|i| i.authors.join(", ")).filter(|a| !a.is_empty());
        let about = authors.into_iter().chain([report.id.clone()]).chain(counts).collect::<Vec<_>>().join(" · ");
        let description = info.map(|i| i.description.clone()).filter(|d| !d.is_empty());
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().child(name))
                            .child(div().text_xs().text_color(p.muted).child(version))
                            .child(div().text_xs().text_color(color).child(now))
                            .children(next.map(|text| div().text_xs().text_color(p.warning).child(text))),
                    )
                    .children(description.map(|text| div().text_xs().child(text)))
                    .child(div().text_xs().text_color(p.muted).child(about))
                    .children(report.trouble().map(|text| div().text_xs().text_color(p.warning).child(text))),
            )
            .child(div().flex_none().child(switch))
            .into_any_element()
    }
}

fn line() -> Div {
    div().flex().items_start().gap_2()
}

fn what(editor: &Option<Entity<CommandEditor>>, unknown: &'static str, p: &Palette) -> Div {
    let place = div().flex_1().min_w_0();
    match editor {
        Some(editor) => place.child(editor.clone()),
        None => place.pt_1().text_xs().text_color(p.muted).child(format!("{unknown} — 더 새 판에서 만든 것이라 그대로 둬요")),
    }
}

fn small_button(label: &'static str, border: Hsla) -> gpui_kit::Div {
    div()
        .w(px(26.0))
        .h(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(border)
        .text_xs()
        .cursor_pointer()
        .child(label)
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = app_settings::get(cx);
        let p = Palette::of(cx);
        let (accent, on_accent, muted, border) = (p.accent, p.on_accent, p.muted, p.border);

        let section = |title: &'static str, hint: &'static str| {
            panel(&p).gap_3().child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().text_sm().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().text_color(muted).child(hint)),
            )
        };
        let field = |label: &'static str| div().w(px(84.0)).text_xs().text_color(muted).child(label);

        let placements = Placement::ALL.map(|place| {
            pill(place.label(), settings.window.placement == place, border, &p)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.set_placement(place, cx)))
        });
        let bar_positions = BarPosition::ALL.map(|place| {
            pill(place.label(), settings.quick_bar_position == place, border, &p).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _: &MouseDownEvent, _w, cx| {
                    app_settings::update(cx, |s| s.quick_bar_position = place);
                    cx.notify();
                }),
            )
        });

        let buttons: Vec<AnyElement> = self.buttons.iter().enumerate().map(|(i, row)| self.button_line(i, row, &p, cx)).collect();
        let problems = hotkeys::problems(cx).into_iter().chain(std::iter::repeat(None));
        let hotkeys: Vec<AnyElement> =
            self.hotkeys.iter().zip(problems).enumerate().map(|(i, (row, problem))| self.hotkey_line(i, row, problem, &p, cx)).collect();

        let found = cx.try_global::<Plugins>();
        let plugin_lines: Vec<AnyElement> = found.iter().flat_map(|f| f.reports.iter().map(|report| self.plugin_line(f, report, &p, cx))).collect();
        let waiting = found.is_some_and(|f| f.is_left_out() || f.reports.iter().any(|report| f.is_waiting(report)));

        let content = div()
            .id("settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                section("창 자리", "켤 때 본 창을 어디에 둘지 고르고, 지금 적용으로 바로 옮겨 볼 수 있어요")
                    .child(div().flex().flex_wrap().gap_2().children(placements))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(field("크기 (px)"))
                            .child(div().w(px(90.0)).child(Input::new(&self.width).small()))
                            .child(div().text_xs().text_color(muted).child("×"))
                            .child(div().w(px(90.0)).child(Input::new(&self.height).small()))
                            .child(div().text_xs().text_color(muted).child("절반·채우기는 크기를 무시해요")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                Switch::new("always-on-top")
                                    .checked(settings.window.always_on_top)
                                    .label("항상 위 (윈도우)")
                                    .on_click(cx.listener(|this, checked: &bool, _w, cx| this.set_topmost(*checked, cx))),
                            )
                            .child(
                                div()
                                    .px_4()
                                    .py_1()
                                    .rounded_full()
                                    .bg(accent)
                                    .text_color(on_accent)
                                    .text_xs()
                                    .cursor_pointer()
                                    .child("지금 적용")
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _w, cx| this.apply_now(cx))),
                            ),
                    ),
            )
            .child(
                section("빠른 실행 바", "버튼마다 일 하나를 시켜요. 왼쪽 종류를 누르면 할 일을 고르고, 숫자는 바가 열렸을 때 누르는 키예요")
                    .child(div().flex().items_center().gap_2().child(field("띄울 자리")).children(bar_positions))
                    .child(div().flex().flex_col().gap_2().children(buttons))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(pill("＋ 버튼 추가", false, border, &p).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, w, cx| this.add_button(w, cx)),
                            ))
                            .child(pill("바 열어 보기", false, border, &p).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _: &MouseDownEvent, _w, cx| crate::quick_bar::toggle(cx)),
                            )),
                    ),
            )
            .child(
                section("단축키 (윈도우)", "다른 앱을 쓰고 있을 때도 들어요. 왼쪽을 누르고 새 단축키를 누르면 바뀌어요")
                    .child(
                        div()
                            .track_focus(&self.record_focus)
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _w, cx| this.pressed(event, cx)))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(hotkeys),
                    )
                    .child(div().flex().child(pill("＋ 단축키 추가", false, border, &p).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            this.add_hotkey(w, cx);
                        }),
                    ))),
            )
            .child(
                section("플러그인", "끄면 그 위젯과 데이터소스가 멈춰요. 내용과 설정은 남아 있어서 다시 켜면 돌아와요. 앱을 다시 켜야 적용돼요")
                    .children(plugin_lines)
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(pill("폴더 열기", false, border, &p).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _w, cx| this.open_plugin_folder(cx)),
                            ))
                            .children(waiting.then(|| {
                                // 누를 때가 아니라 뗄 때 켠다. 켠 뒤에 단추가 올라오면 윈도우가 새 창을 앞에 두지 않는다.
                                main_pill("지금 다시 켜기", &p)
                                    .id("restart-now")
                                    .on_click(cx.listener(|_, _, _w, cx| crate::restart::again(cx)))
                            })),
                    ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background)
            .text_color(p.foreground)
            .child(crate::chrome::sub_window_bar("설정", self.message.clone(), cx))
            .child(content)
    }
}
