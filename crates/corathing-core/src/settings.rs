//! 앱 설정: 창을 어디에 띄울지, 빠른 실행 바를 어디에 띄울지.
//! workspace.json 의 `settings` 에 저장한다. 화면 크기를 받아 자리를 계산하는 부분은 여기서 시험한다.

use serde::{Deserialize, Serialize};

/// 화면 위 사각형 (논리 px). 작업 표시줄을 뺀 화면 영역이나 창 자리에 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 앱을 켤 때 창을 놓는 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// 마지막으로 닫을 때 자리. 처음이면 가운데.
    #[default]
    Remember,
    Center,
    /// 화면 위쪽 가운데에 붙인다.
    TopCenter,
    LeftHalf,
    RightHalf,
    /// 작업 표시줄을 뺀 화면을 꽉 채운다.
    Fill,
}

impl Placement {
    pub const ALL: [Placement; 6] =
        [Placement::Remember, Placement::Center, Placement::TopCenter, Placement::LeftHalf, Placement::RightHalf, Placement::Fill];

    pub fn label(self) -> &'static str {
        match self {
            Placement::Remember => "지난 자리",
            Placement::Center => "가운데",
            Placement::TopCenter => "위쪽 가운데",
            Placement::LeftHalf => "왼쪽 절반",
            Placement::RightHalf => "오른쪽 절반",
            Placement::Fill => "화면 채우기",
        }
    }
}

/// 빠른 실행 바를 띄우는 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarPosition {
    #[default]
    Top,
    Center,
    Bottom,
}

impl BarPosition {
    pub const ALL: [BarPosition; 3] = [BarPosition::Top, BarPosition::Center, BarPosition::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            BarPosition::Top => "위쪽",
            BarPosition::Center => "가운데",
            BarPosition::Bottom => "아래쪽",
        }
    }
}

pub const MIN_WINDOW_WIDTH: f32 = 640.0;
pub const MIN_WINDOW_HEIGHT: f32 = 420.0;
/// 위쪽·아래쪽에 붙일 때 화면 가장자리와 띄우는 간격.
pub const EDGE_GAP: f32 = 24.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPrefs {
    pub placement: Placement,
    pub width: f32,
    pub height: f32,
    /// 다른 창보다 늘 위에 둔다 (윈도우만).
    pub always_on_top: bool,
    /// 마지막 창 자리. `Remember` 일 때 쓴다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Area>,
}

impl Default for WindowPrefs {
    fn default() -> Self {
        Self { placement: Placement::Remember, width: 1200.0, height: 760.0, always_on_top: false, last: None }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window: WindowPrefs,
    pub quick_bar_position: BarPosition,
}

fn clamp_size(width: f32, height: f32, screen: Area) -> (f32, f32) {
    let w = width.max(MIN_WINDOW_WIDTH).min(screen.width);
    let h = height.max(MIN_WINDOW_HEIGHT).min(screen.height);
    (w, h)
}

/// `screen` (작업 표시줄을 뺀 화면) 안에서 창 자리를 정한다.
pub fn window_area(prefs: &WindowPrefs, screen: Area) -> Area {
    let (w, h) = clamp_size(prefs.width, prefs.height, screen);
    let center_x = screen.x + (screen.width - w) / 2.0;
    let center_y = screen.y + (screen.height - h) / 2.0;
    match prefs.placement {
        Placement::Remember => match prefs.last {
            // 화면 밖으로 나간 자리(모니터를 뺐을 때)면 가운데로.
            Some(last) if overlaps(last, screen) => {
                let (w, h) = clamp_size(last.width, last.height, screen);
                Area { x: last.x, y: last.y, width: w, height: h }
            }
            _ => Area { x: center_x, y: center_y, width: w, height: h },
        },
        Placement::Center => Area { x: center_x, y: center_y, width: w, height: h },
        Placement::TopCenter => Area { x: center_x, y: screen.y + EDGE_GAP.min((screen.height - h).max(0.0)), width: w, height: h },
        Placement::LeftHalf => Area { x: screen.x, y: screen.y, width: screen.width / 2.0, height: screen.height },
        Placement::RightHalf => {
            Area { x: screen.x + screen.width / 2.0, y: screen.y, width: screen.width / 2.0, height: screen.height }
        }
        Placement::Fill => screen,
    }
}

/// 빠른 실행 바의 왼쪽 위 자리.
pub fn bar_origin(position: BarPosition, bar_width: f32, bar_height: f32, screen: Area) -> (f32, f32) {
    let x = screen.x + (screen.width - bar_width) / 2.0;
    let y = match position {
        BarPosition::Top => screen.y + EDGE_GAP,
        BarPosition::Center => screen.y + (screen.height - bar_height) / 2.0,
        BarPosition::Bottom => screen.y + screen.height - bar_height - EDGE_GAP,
    };
    (x, y)
}

/// 두 사각형이 100px 넘게 겹치는지 (창 머리를 잡을 수 있을 만큼 화면에 보이는지).
fn overlaps(a: Area, b: Area) -> bool {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    w >= 100.0 && h >= 40.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area { x: 0.0, y: 0.0, width: 1920.0, height: 1040.0 };

    fn prefs(placement: Placement) -> WindowPrefs {
        WindowPrefs { placement, ..Default::default() }
    }

    #[test]
    fn center_and_top() {
        assert_eq!(window_area(&prefs(Placement::Center), SCREEN), Area { x: 360.0, y: 140.0, width: 1200.0, height: 760.0 });
        assert_eq!(window_area(&prefs(Placement::TopCenter), SCREEN).y, EDGE_GAP);
    }

    #[test]
    fn halves_and_fill_use_whole_screen() {
        let left = window_area(&prefs(Placement::LeftHalf), SCREEN);
        let right = window_area(&prefs(Placement::RightHalf), SCREEN);
        assert_eq!(left, Area { x: 0.0, y: 0.0, width: 960.0, height: 1040.0 });
        assert_eq!(right.x, 960.0);
        assert_eq!(window_area(&prefs(Placement::Fill), SCREEN), SCREEN);
    }

    #[test]
    fn remember_falls_back_to_center_when_off_screen() {
        let mut p = prefs(Placement::Remember);
        p.last = Some(Area { x: 100.0, y: 50.0, width: 900.0, height: 600.0 });
        assert_eq!(window_area(&p, SCREEN), Area { x: 100.0, y: 50.0, width: 900.0, height: 600.0 });
        p.last = Some(Area { x: 4000.0, y: 50.0, width: 900.0, height: 600.0 });
        assert_eq!(window_area(&p, SCREEN).x, 360.0);
    }

    #[test]
    fn size_is_clamped_to_screen() {
        let mut p = prefs(Placement::Center);
        p.width = 5000.0;
        p.height = 100.0;
        let a = window_area(&p, SCREEN);
        assert_eq!((a.width, a.height), (1920.0, MIN_WINDOW_HEIGHT));
    }

    #[test]
    fn bar_positions() {
        assert_eq!(bar_origin(BarPosition::Top, 920.0, 130.0, SCREEN), (500.0, EDGE_GAP));
        assert_eq!(bar_origin(BarPosition::Bottom, 920.0, 130.0, SCREEN).1, 1040.0 - 130.0 - EDGE_GAP);
    }

    #[test]
    fn old_files_without_settings_still_load() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, Settings::default());
        let s: Settings = serde_json::from_str(r#"{"window":{"placement":"top_center"}}"#).unwrap();
        assert_eq!(s.window.placement, Placement::TopCenter);
        assert_eq!(s.window.width, 1200.0);
    }
}
