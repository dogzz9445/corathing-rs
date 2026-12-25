//! 색 고르기 위젯: 색을 모아 두고 누르면 #RRGGBB 를 복사한다.
//! 윈도우에서는 "화면에서 고르기" 를 누르고 3초 안에 마우스를 원하는 곳에 올리면 그 점의 색을 읽는다.
//! (ShareX 의 화면 색 고르기에서 떠올린 기능. 코드는 따로 썼다.)

use std::time::Duration;

use corathing_sdk::{WidgetFactory, WidgetInstance};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ClipboardItem, Context, Entity, MouseButton, MouseDownEvent, SharedString, Window, div, px, rgb};
use serde::Deserialize;

const MAX_COLORS: usize = 12;

#[derive(Deserialize)]
struct ColorOption {
    #[serde(default = "default_colors")]
    colors: Vec<String>,
}

fn default_colors() -> Vec<String> {
    ["#22D3EE", "#A78BFA", "#F472B6", "#FBBF24", "#34D399", "#0B0E14"].map(String::from).to_vec()
}

pub struct ColorFactory;

impl WidgetFactory for ColorFactory {
    fn key(&self) -> &'static str {
        "basics.color"
    }

    fn display_name(&self) -> &'static str {
        "색 고르기"
    }

    fn default_size(&self) -> (u32, u32) {
        (280, 200)
    }

    fn example(&self) -> serde_json::Value {
        serde_json::json!({ "colors": ["#22D3EE", "#FBBF24"] })
    }

    fn create(&self, state: &serde_json::Value, window: &mut Window, cx: &mut App) -> WidgetInstance {
        let option: ColorOption =
            serde_json::from_value(state.clone()).unwrap_or(ColorOption { colors: default_colors() });
        let view = cx.new(|cx| ColorWidget::new(option.colors, window, cx));
        let read = view.clone();
        WidgetInstance::new(view).with_save(move |cx| serde_json::json!({ "colors": read.read(cx).colors }))
    }
}

/// "#22d3ee", "22D3EE", "#2de" → 0x22D3EE
pub fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.trim().trim_start_matches('#');
    let full = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex.to_string(),
        _ => return None,
    };
    u32::from_str_radix(&full, 16).ok()
}

fn hex_string(value: u32) -> String {
    format!("#{value:06X}")
}

#[cfg(windows)]
fn pixel_under_cursor() -> Result<u32, String> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{CLR_INVALID, GetDC, GetPixel, ReleaseDC};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    // SAFETY: 화면 DC 를 빌려 한 점을 읽고 바로 돌려준다.
    unsafe {
        let mut point = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut point) == 0 {
            return Err("마우스 위치를 읽지 못했어요".into());
        }
        let dc = GetDC(std::ptr::null_mut());
        let color = GetPixel(dc, point.x, point.y);
        ReleaseDC(std::ptr::null_mut(), dc);
        if color == CLR_INVALID {
            return Err("그 점의 색을 읽지 못했어요".into());
        }
        // COLORREF 는 0x00BBGGRR
        let r = color & 0xff;
        let g = (color >> 8) & 0xff;
        let b = (color >> 16) & 0xff;
        Ok((r << 16) | (g << 8) | b)
    }
}

#[cfg(not(windows))]
fn pixel_under_cursor() -> Result<u32, String> {
    Err("화면에서 고르기는 지금 윈도우만 돼요".into())
}

struct ColorWidget {
    colors: Vec<String>,
    input: Entity<InputState>,
    message: Option<SharedString>,
    countdown: Option<u32>,
}

impl ColorWidget {
    fn new(colors: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("#22D3EE 입력 후 Enter"));
        cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let text = input.read(cx).value().to_string();
                match parse_hex(&text) {
                    Some(v) => {
                        this.add(v);
                        input.update(cx, |input, cx| input.set_value("", window, cx));
                    }
                    None => this.message = Some("#RRGGBB 형식으로 넣어 주세요".into()),
                }
                cx.notify();
            }
        })
        .detach();
        Self { colors, input, message: None, countdown: None }
    }

    fn add(&mut self, value: u32) {
        let hex = hex_string(value);
        self.colors.retain(|c| !c.eq_ignore_ascii_case(&hex));
        self.colors.insert(0, hex.clone());
        self.colors.truncate(MAX_COLORS);
        self.message = Some(format!("{hex} 추가함").into());
    }

    fn copy(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(hex) = self.colors.get(index).cloned() {
            cx.write_to_clipboard(ClipboardItem::new_string(hex.clone()));
            self.message = Some(format!("{hex} 복사함").into());
            cx.notify();
        }
    }

    fn pick_from_screen(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.countdown.is_some() {
            return;
        }
        self.countdown = Some(3);
        cx.notify();
        cx.spawn(async move |this, cx| {
            for left in (0..3).rev() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = this.update(cx, |this, cx| {
                    this.countdown = (left > 0).then_some(left);
                    cx.notify();
                });
            }
            let picked = pixel_under_cursor();
            let _ = this.update(cx, |this, cx| {
                match picked {
                    Ok(v) => {
                        this.add(v);
                        cx.write_to_clipboard(ClipboardItem::new_string(hex_string(v)));
                    }
                    Err(e) => this.message = Some(e.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ColorWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let ring = cx.theme().border;
        let swatches = self.colors.iter().enumerate().filter_map(|(i, hex)| {
            let value = parse_hex(hex)?;
            Some(
                div()
                    .size(px(30.0))
                    .rounded_md()
                    .border_1()
                    .border_color(ring)
                    .bg(rgb(value))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _w, cx| this.copy(i, cx))),
            )
        });
        let pick_label = match self.countdown {
            Some(n) => format!("{n}초 뒤에 읽어요"),
            None => "화면에서 고르기".into(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().flex_wrap().gap_1p5().children(swatches))
            .child(div().text_xs().text_color(muted).child(self.message.clone().unwrap_or_else(|| "색을 누르면 복사돼요".into())))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.input).small()))
                    .child(Button::new("color-pick").small().primary().label(pick_label).on_click(cx.listener(Self::pick_from_screen))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_forms() {
        assert_eq!(parse_hex("#22d3ee"), Some(0x22d3ee));
        assert_eq!(parse_hex("22D3EE"), Some(0x22d3ee));
        assert_eq!(parse_hex("#2de"), Some(0x22ddee));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(hex_string(0x22d3ee), "#22D3EE");
    }
}
