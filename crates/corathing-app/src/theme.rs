//! Neon 테마: C# 판의 기본 테마처럼 어두운 바탕에 청록 강조색.
//! gpui-component 의 Dark 테마를 바탕으로 몇 가지 색만 바꾼다.

use gpui_kit::component::{Theme, ThemeMode, ThemeTokens};
use gpui_kit::{App, Hsla, rgb};

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn apply_neon(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.background = c(0x0b0e14);
    theme.title_bar = c(0x0f131b);
    theme.popover = c(0x141923);
    theme.border = c(0x232a37);
    theme.secondary = c(0x1b2130);
    theme.secondary_hover = c(0x252d40);
    theme.muted_foreground = c(0x8a94a8);
    theme.foreground = c(0xe6ebf5);
    theme.primary = c(0x22d3ee);
    theme.primary_hover = c(0x67e8f9);
    theme.primary_active = c(0x06b6d4);
    theme.primary_foreground = c(0x06222a);
    theme.button_primary = theme.primary;
    theme.button_primary_hover = theme.primary_hover;
    theme.button_primary_active = theme.primary_active;
    theme.button_primary_foreground = theme.primary_foreground;
    theme.switch = c(0x2a3142);
    theme.slider_bar = theme.primary;
    theme.slider_thumb = c(0xe6ebf5);
    theme.ring = theme.primary;
    theme.caret = theme.primary;
    theme.input = c(0x2a3142);
    theme.selection = c(0x164e63);
    // 버튼·스위치 같은 컴포넌트는 tokens 를 읽으므로 바뀐 색으로 다시 만든다.
    theme.tokens = ThemeTokens::from(&theme.colors);
}
