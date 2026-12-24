//! 시킬 일 하나를 고르고 적는 칸. 설정창의 버튼 줄과 단축키 줄이 같이 쓴다.
//!
//! 평소에는 한 줄이다: 종류, (있으면) 이름 칸, 그리고 여는 주소처럼 가장 자주 고치는 인자 하나나 무슨 일인지 적은 글.
//! 종류나 글을 누르면 아래에 데이터소스와 할 일, 나머지 인자를 고르는 칸이 펼쳐진다.

use corathing_sdk::Field;
use corathing_sdk::corathing_core::quick::SavedCommand;
use corathing_sdk::live::{self, ActionInfo, host};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, EventEmitter, MouseButton, MouseDownEvent, Window, div, px};
use serde_json::{Map, Value as Json};

use crate::commands;
use crate::field_form::{self, FieldForm};
use crate::picks::{self, Pick};
use crate::ui::{Palette, chip};

/// 일을 바꿨다.
pub struct Changed;

pub struct CommandEditor {
    command: SavedCommand,
    /// 버튼의 이름 칸. 단축키에는 없다.
    label: Option<Entity<InputState>>,
    open: bool,
    /// 줄에 바로 보이는 인자의 id 와 칸.
    inline: Option<(String, Entity<InputState>)>,
    /// 나머지 인자.
    form: Option<Entity<FieldForm>>,
}

impl EventEmitter<Changed> for CommandEditor {}

/// 줄에 바로 보일 인자.
fn inline_arg(command: &SavedCommand) -> Option<&'static str> {
    let by_action = [(host::OPEN, host::TARGET), (host::RUN, host::APP), (host::COPY, host::TEXT), (host::NOTIFY, host::TEXT)];
    by_action.into_iter().find(|(action, _)| command.is_host(action)).map(|(_, arg)| arg)
}

/// 다른 일로 바꾼다. 줄에 바로 적던 글은 새 일에도 그런 칸이 있으면 옮긴다.
fn switch_action(command: &mut SavedCommand, action: &str) {
    let typed = inline_arg(command).map(|arg| command.text(arg).to_string()).filter(|text| !text.is_empty());
    command.action = action.into();
    command.args = Map::new();
    if let (Some(arg), Some(text)) = (inline_arg(command), typed) {
        command.args.insert(arg.into(), text.into());
    }
}

impl CommandEditor {
    pub fn new(command: SavedCommand, label: Option<Entity<InputState>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self { command, label, open: false, inline: None, form: None };
        this.rebuild(window, cx);
        // 데이터소스를 더하거나 지우면 고를 것과 이름이 달라진다.
        cx.observe_global_in::<live::SourcesGeneration>(window, |this, window, cx| {
            this.rebuild(window, cx);
            cx.notify();
        })
        .detach();
        this
    }

    pub fn command(&self) -> &SavedCommand {
        &self.command
    }

    fn info(&self, cx: &Context<Self>) -> Option<ActionInfo> {
        live::actions_of(cx, &self.command.source).into_iter().find(|a| a.id == self.command.action)
    }

    /// 고른 일의 인자 칸을 만든다.
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.inline, self.form) = (None, None);
        let Some(info) = self.info(cx) else { return };
        let inline = inline_arg(&self.command);
        let (here, rest): (Vec<Field>, Vec<Field>) = info.params.into_iter().partition(|f| Some(f.id.as_str()) == inline);
        if let Some(field) = here.into_iter().next() {
            let hint = field.hint.clone().unwrap_or(field.name);
            let text = self.command.text(&field.id).to_string();
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text));
            let id = field.id.clone();
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _window, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().to_string();
                    if text.is_empty() { this.command.args.remove(&id) } else { this.command.args.insert(id.clone(), text.into()) };
                    cx.emit(Changed);
                    cx.notify();
                }
            })
            .detach();
            self.inline = Some((field.id, input));
        }
        if !rest.is_empty() {
            let values = Json::Object(self.command.args.clone());
            let form = cx.new(|cx| FieldForm::new(self.command.source.clone(), rest, &values, window, cx));
            cx.subscribe(&form, |this, form, _: &field_form::Changed, cx| {
                let Json::Object(mut args) = form.read(cx).json() else { return };
                // 줄에 바로 적는 칸은 이 묶음이 모르는 새 글을 들고 있다.
                if let Some((id, _)) = &this.inline {
                    args.remove(id);
                    args.extend(this.command.args.get(id).map(|text| (id.clone(), text.clone())));
                }
                this.command.args = args;
                cx.emit(Changed);
                cx.notify();
            })
            .detach();
            self.form = Some(form);
        }
    }

    fn pick_source(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.command.source != id {
            self.command.source = id.into();
            self.command.action.clear();
            self.command.args = Map::new();
            // 할 수 있는 일이 하나면 그것이다.
            if let [only] = &live::actions_of(cx, id)[..] {
                self.command.action = only.id.clone();
            }
            self.changed(window, cx);
        }
    }

    fn pick_action(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.command.action != id {
            switch_action(&mut self.command, id);
            self.changed(window, cx);
        }
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rebuild(window, cx);
        cx.emit(Changed);
        cx.notify();
    }

    fn toggle(&mut self, _: &MouseDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.open = !self.open;
        cx.notify();
    }

    /// 펼친 칸: 데이터소스, 할 일, 나머지 인자.
    fn details(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let fields = [Field::source("데이터소스", &[]), Field::action("action", "시킬 일")];
        let value = |key: &str| if key == fields[0].id { self.command.source.clone() } else { self.command.action.clone() };
        let picks = |field: &Field| picks::choices(field, &fields, &value, cx).unwrap_or_default();
        let sources: Vec<Pick> = picks(&fields[0]).into_iter().filter(|(id, _)| !live::actions_of(cx, id).is_empty()).collect();
        type Picked = fn(&mut CommandEditor, &str, &mut Window, &mut Context<CommandEditor>);
        let row = |name: &'static str, now: &str, picks: Vec<Pick>, picked: Picked| {
            let chips = picks.into_iter().map(|(id, name)| {
                chip(name, id == now, p)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, w, cx| picked(this, &id, w, cx)))
            });
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().text_color(p.muted).child(name))
                .child(div().flex().flex_wrap().gap_1().children(chips))
        };
        div()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(p.border)
            .child(row("데이터소스", &self.command.source, sources, Self::pick_source))
            .child(row("시킬 일", &self.command.action, picks(&fields[1]), Self::pick_action))
            .children(self.form.clone())
    }
}

impl Render for CommandEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        let kind = div()
            .min_w(px(46.0))
            .max_w(px(110.0))
            .px_2()
            .py_1()
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(p.accent)
            .when(self.open, |d| d.bg(p.accent).text_color(p.on_accent))
            .when(!self.open, |d| d.text_color(p.accent))
            .text_xs()
            .text_center()
            .truncate()
            .cursor_pointer()
            .child(commands::kind_label(&self.command, cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::toggle));
        let what = match &self.inline {
            Some((_, input)) => div().flex_1().min_w_0().child(Input::new(input).small()),
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .cursor_pointer()
                .child(commands::describe(&self.command, cx))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::toggle)),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(kind)
                    .children(self.label.as_ref().map(|label| div().w(px(120.0)).flex_none().child(Input::new(label).small())))
                    .child(what),
            )
            .children(self.open.then(|| self.details(&p, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_moves_to_the_new_action() {
        let mut command = SavedCommand::host(host::OPEN, &[(host::TARGET, "https://example.com")]);
        switch_action(&mut command, host::COPY);
        assert_eq!(command, SavedCommand::host(host::COPY, &[(host::TEXT, "https://example.com")]));
        switch_action(&mut command, host::SHOW);
        assert_eq!(command, SavedCommand::host(host::SHOW, &[]));
    }
}
