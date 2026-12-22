#!/usr/bin/env bash
# 리눅스에서 화면을 찍는다 (Xvfb 가상 화면). UI 를 바꿀 때 확인용.
#   scripts/screenshot.sh [출력폴더] [C# 상태 파일]
#   C# 상태 파일을 주면 먼저 가져온 뒤 그 보드를 찍는다 (import.png).
# 필요: xvfb, imagemagick(import), xdotool, xclip, mesa-vulkan-drivers, 그리고 README 의 빌드 패키지.
# 만드는 파일: board.png(처음 화면), drag.png(카드를 끄는 중), resize.png(크기 바꾸는 중),
#   tools.png(도구 보드), add-menu.png(위젯 추가 목록), quick-bar.png(빠른 실행 바), settings.png(설정창)
set -euo pipefail
OUT="${1:-target/screenshots}"
mkdir -p "$OUT"
DISP=":97"
Xvfb "$DISP" -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB=$!
HOME_DIR="$(mktemp -d)"
cleanup() { kill "$APP" "$XVFB" 2>/dev/null || true; rm -rf "$HOME_DIR"; }
trap cleanup EXIT
sleep 1
cargo build -q --workspace
if [ -n "${2:-}" ]; then
  CORATHING_HOME="$HOME_DIR" cargo run -q -p corathing-app -- --import-csharp "$2" --no-window
fi
CORATHING_HOME="$HOME_DIR" DISPLAY="$DISP" cargo run -q -p corathing-app &
APP=$!
sleep 12
export DISPLAY="$DISP"
if [ -n "${2:-}" ]; then
  import -window root "$OUT/import.png"
  # 첫 번째 보드 탭으로 바꿔서 한 장 더
  xdotool mousemove 88 99 click 1
  sleep 2
  import -window root "$OUT/import-first-board.png"
  exit 0
fi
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
xdotool mousemove 899 55 click 1
sleep 1
import -window root "$OUT/add-menu.png"
xdotool mousemove 899 55 click 1
sleep 1
# 빠른 실행 바
xdotool mousemove 985 55 click 1
sleep 3
import -window root "$OUT/quick-bar.png"
xdotool key Escape
sleep 1
# 설정창 (창 자리, 빠른 실행 바 버튼)
xdotool mousemove 1064 55 click 1
sleep 3
import -window root "$OUT/settings.png"
echo "saved to $OUT"
