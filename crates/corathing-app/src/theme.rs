//! Neon 테마: 어두운 회색 바탕에 채도를 낮춘 청록 강조색. C# 판의 기본 테마에서 왔고, 색은 더 차분하다.
//! 강조색은 켜진 상태(토글, 체크, 슬라이더, 고른 카드의 테두리)와 자리마다 하나뿐인 꼭 누를 버튼에만 쓴다. 고른 탭·칩은 `secondary_active` 회색이다.
//! gpui-component 의 Dark 테마를 바탕으로 몇 가지 색만 바꾼다.

use gpui_kit::component::{Theme, ThemeMode, ThemeTokens};
use gpui_kit::{App, Hsla, rgb};

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn apply_neon(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.background = c(0x14171b);
    theme.title_bar = c(0x181b20); // scripts/windows-window-check.ps1 도 이 색을 본다
    theme.popover = c(0x1c2025);
    theme.border = c(0x2b3037);
    theme.secondary = c(0x252a31);
    theme.secondary_hover = c(0x2f353d);
    theme.secondary_active = c(0x404a56); // 고른 탭과 칩의 바탕
    theme.muted_foreground = c(0x939aa5);
    theme.foreground = c(0xd9dde3);
    theme.secondary_foreground = theme.foreground;
    theme.accent_foreground = theme.foreground;
    theme.primary = c(0x6fb0bd);
    theme.primary_hover = c(0x86c0cb);
    theme.primary_active = c(0x5b98a5);
    theme.primary_foreground = c(0x10262b);
    theme.button_primary = theme.primary;
    theme.button_primary_hover = theme.primary_hover;
    theme.button_primary_active = theme.primary_active;
    theme.button_primary_foreground = theme.primary_foreground;
    theme.switch = c(0x363c45);
    theme.slider_bar = theme.primary;
    theme.slider_thumb = c(0xd9dde3);
    theme.ring = theme.primary;
    theme.caret = theme.primary;
    theme.input = c(0x363c45);
    theme.selection = c(0x2f4a52);
    // 달력의 토요일, 지우기, 주의. 그대로 두면 이 색들만 쨍하게 남는다.
    theme.info = c(0x85a8d8);
    theme.danger = c(0xdb7f7d);
    theme.danger_foreground = c(0x2b1313);
    theme.warning = c(0xd3b566);
    // 버튼·스위치 같은 컴포넌트는 tokens 를 읽으므로 바뀐 색으로 다시 만든다.
    theme.tokens = ThemeTokens::from(&theme.colors);
}
