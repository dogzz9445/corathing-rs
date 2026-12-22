#!/usr/bin/env bash
# 리눅스에서 화면을 찍는다 (Xvfb 가상 화면). UI 를 바꿀 때 확인용.
#   scripts/screenshot.sh [출력폴더]
# 필요: xvfb, imagemagick(import), xdotool, xclip, mesa-vulkan-drivers, 그리고 README 의 빌드 패키지.
# 만드는 파일: board.png(처음 화면), drag.png(카드를 끄는 중), resize.png(크기 바꾸는 중),
#   tools.png(도구 보드), add-menu.png(위젯 추가 목록), quick-bar.png(빠른 실행 바), settings.png(설정창),
#   multi-move.png(두 개 골라 옮기는 중), layers.png(레이어 창), ctrl-duplicate.png(Ctrl 로 복제하는 중), marquee.png(사각형 고르기),
#   guides.png(맞춤선), group-align.png(그룹과 맞춤 메뉴), linked.png(데이터소스에 붙은 위젯), card-options.png(카드 설정), sources.png(데이터소스 창),
#   devices.png(소켓·HTTP 장치·지표에 붙은 위젯, 가짜 장치 scripts/sim 사용), sources-socket.png(소켓 데이터소스 설정),
#   calendar.png(일정 데이터소스에 붙은 달력·목록, scripts/sim/team.ics)
set -euo pipefail
OUT="${1:-target/screenshots}"
mkdir -p "$OUT"
DISP=":97"
Xvfb "$DISP" -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB=$!
HOME_DIR="$(mktemp -d)"
SIMS=()
cleanup() { kill "$APP" "$XVFB" "${SIMS[@]}" 2>/dev/null || true; rm -rf "$HOME_DIR"; }
trap cleanup EXIT
sleep 1
cargo build -q --workspace
CORATHING_HOME="$HOME_DIR" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
export DISPLAY="$DISP"
import -window root "$OUT/board.png"
# 슬라이더 카드 머리를 끌어서 옮기는 중
xdotool mousemove 150 435 mousedown 1 mousemove 300 470 sleep 0.3 mousemove 420 520
sleep 1
import -window root "$OUT/drag.png"
xdotool mouseup 1
sleep 1
# 할 일 카드 오른쪽 아래 모서리를 끌어서 크기 바꾸는 중
xdotool mousemove 600 300 sleep 0.3 mousemove 730 392 mousedown 1 mousemove 780 430 sleep 0.3 mousemove 830 470
sleep 1
import -window root "$OUT/resize.png"
xdotool mouseup 1
sleep 1
import -window root "$OUT/after.png"
# 도구 보드 (클립보드 기록·색 고르기·QR·열기)
xdotool mousemove 144 99 click 1
sleep 1
if command -v xclip >/dev/null; then
  for t in "회의실 예약 번호 4021" "https://github.com/dogzz9445/corathing-rs" "다음 주 화요일 3시"; do
    printf '%s' "$t" | timeout 3 xclip -selection clipboard -loops 1 &
    sleep 2.5
  done
  sleep 1
fi
import -window root "$OUT/tools.png"
# 위젯 추가 목록
xdotool mousemove 1039 55 click 1
sleep 1
import -window root "$OUT/add-menu.png"
xdotool mousemove 1039 55 click 1
sleep 1
# 빠른 실행 바
xdotool mousemove 1121 55 click 1
sleep 3
import -window root "$OUT/quick-bar.png"
xdotool key Escape
sleep 1
# 설정창 (창 자리, 빠른 실행 바 버튼)
xdotool mousemove 1197 55 click 1
sleep 3
import -window root "$OUT/settings.png"
xdotool key Escape
sleep 1
# 설정창을 닫고 새로 켜서 PPT 식 조작을 찍는다 (위의 끌기로 순서가 바뀌었으니 처음 보드로).
kill "$APP" 2>/dev/null || true
sleep 1
PPT_HOME="$HOME_DIR/ppt"
mkdir -p "$PPT_HOME"
CORATHING_HOME="$PPT_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
# 메모를 고르고 Shift 로 할 일을 더한 뒤 함께 끈다
xdotool mousemove 200 158 click 1
sleep 0.5
xdotool keydown shift mousemove 560 158 click 1 keyup shift
sleep 0.5
xdotool mousemove 200 158 mousedown 1 mousemove 230 200 sleep 0.3 mousemove 260 250 sleep 0.3 mousemove 280 300
sleep 1
import -window root "$OUT/multi-move.png"
xdotool mouseup 1
sleep 1
# 고른 두 카드를 맨 앞으로 보내고 ("순서" 메뉴), 레이어 창을 열어 메모를 잠그고 슬라이더를 숨긴다
xdotool mousemove 687 101 click 1
sleep 0.5
xdotool mousemove 720 134 click 1
sleep 0.5
xdotool mousemove 1191 101 click 1
sleep 1
xdotool mousemove 1208 201 click 1
sleep 0.5
xdotool mousemove 1170 267 click 1
sleep 1
import -window root "$OUT/layers.png"
# 할 일을 Ctrl 로 끌어 복제하는 중
xdotool mousemove 600 301 click 1
sleep 0.3
xdotool keydown ctrl mousedown 1 mousemove 620 320 sleep 0.3 mousemove 650 380 sleep 0.3 mousemove 680 430
sleep 1
import -window root "$OUT/ctrl-duplicate.png"
xdotool mouseup 1 keyup ctrl
sleep 1
# 빈 곳에서 끌어 사각형으로 고르기
xdotool mousemove 100 620 mousedown 1 mousemove 200 500 sleep 0.3 mousemove 700 260 sleep 0.3 mousemove 720 250
sleep 1
import -window root "$OUT/marquee.png"
xdotool mouseup 1
sleep 1
# 맞춤선: 새로 켜서 슬라이더를 할 일 카드 왼쪽 끝 근처로 끈다
kill "$APP" 2>/dev/null || true
sleep 1
GUIDE_HOME="$HOME_DIR/guides"
mkdir -p "$GUIDE_HOME"
CORATHING_HOME="$GUIDE_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
xdotool mousemove 150 435 mousedown 1 mousemove 300 440 sleep 0.3 mousemove 500 445 sleep 0.3 mousemove 529 448
sleep 1
import -window root "$OUT/guides.png"
xdotool mouseup 1
# 그룹: 새로 켜서 메모와 할 일을 Ctrl+G 로 묶고, 메모만 눌러도 둘 다 골라지는지, "맞춤" 메뉴
kill "$APP" 2>/dev/null || true
sleep 1
GROUP_HOME="$HOME_DIR/group"
mkdir -p "$GROUP_HOME"
CORATHING_HOME="$GROUP_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
xdotool mousemove 200 158 click 1
sleep 0.4
xdotool keydown shift mousemove 560 158 click 1 keyup shift
sleep 0.4
xdotool key ctrl+g
sleep 0.5
xdotool mousemove 1100 650 click 1
sleep 0.4
xdotool mousemove 200 158 click 1
sleep 0.4
xdotool keydown shift mousemove 120 435 click 1 mousemove 820 295 click 1 keyup shift
sleep 0.4
xdotool mousemove 736 101 click 1
sleep 0.4
xdotool mousemove 1100 650
sleep 0.6
import -window root "$OUT/group-align.png"
# 데이터소스: "연결" 보드, 카드 설정, 데이터소스 창
kill "$APP" 2>/dev/null || true
sleep 1
LIVE_HOME="$HOME_DIR/live"
mkdir -p "$LIVE_HOME"
CORATHING_HOME="$LIVE_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
xdotool mousemove 200 101 click 1
sleep 4
import -window root "$OUT/linked.png"
# 토글을 고르고 카드 설정을 연다
xdotool mousemove 520 285 click 1
sleep 0.5
xdotool mousemove 940 101 click 1
sleep 0.5
xdotool mousemove 700 760
sleep 1
import -window root "$OUT/card-options.png"
kill "$APP" 2>/dev/null || true
sleep 1
CORATHING_HOME="$LIVE_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app -- --show-sources &
APP=$!
sleep 12
import -window root "$OUT/sources.png"
# 2차 데이터소스: 가짜 TCP·HTTP 장치를 켜고 '장치' 보드를 더한 작업 공간으로
kill "$APP" 2>/dev/null || true
sleep 1
python3 scripts/sim/tcp_device.py &
SIMS+=($!)
python3 scripts/sim/http_device.py &
SIMS+=($!)
DEV_HOME="$HOME_DIR/devices"
mkdir -p "$DEV_HOME"
CORATHING_HOME="$DEV_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 10
kill "$APP" 2>/dev/null || true
sleep 1
python3 scripts/sim/make_ws.py "$DEV_HOME/workspace.json"
CORATHING_HOME="$DEV_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
# 거실 전원을 켜고 플러그를 켠다
xdotool mousemove 143 195 click 1
sleep 1
xdotool mousemove 152 321 click 1
sleep 4
xdotool mousemove 900 680
import -window root "$OUT/devices.png"
xdotool mousemove 1123 55 click 1
sleep 3
xdotool mousemove 245 370 click 1
sleep 2
import -window root "$OUT/sources-socket.png"
# 일정 보드 (데이터소스 창을 닫으려고 앱을 새로 켠다)
kill "$APP" 2>/dev/null || true
sleep 1
TZ=Asia/Seoul CORATHING_HOME="$DEV_HOME" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
xdotool mousemove 303 101 click 1
sleep 2
xdotool mousemove 1100 650
import -window root "$OUT/calendar.png"
echo "saved to $OUT"
