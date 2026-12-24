#!/usr/bin/env bash
# 리눅스 가상 화면에서 일부러 오류를 내고, 앱이 다시 켜지는지와 자꾸 꺼지면 멈추는지 본다.
#   scripts/crash-check.sh [출력폴더]
# WHEN="click" 처럼 주면 그것만 본다. 필요: scripts/screenshot.sh 와 같다. 오류는 plugins/crash-test 의 카드가 낸다.
set -euo pipefail
OUT="${1:-target/crash-check}"
mkdir -p "$OUT"
cargo build -q --workspace
TARGET="${CARGO_TARGET_DIR:-target}/debug"
APP_DIR="$(mktemp -d)"
trap 'pkill -f "$APP_DIR/corathing" || true; kill "$XVFB" 2>/dev/null || true; rm -rf "$APP_DIR"' EXIT
# 시험용 플러그인은 따로 만든 폴더에만 넣는다.
mkdir "$APP_DIR/plugins"
cp "$TARGET/corathing" "$TARGET/libcorathing_sdk.so" "$APP_DIR/"
cp "$TARGET/libcorathing_plugin_basics.so" "$APP_DIR/plugins/"
cp "$TARGET/libcorathing_crash_test.so" "$APP_DIR/plugins/libcorathing_plugin_crash_test.so"
export LD_LIBRARY_PATH="$APP_DIR:$(rustc --print target-libdir):$(rustc --print sysroot)/lib"
export DISPLAY=":98"
Xvfb "$DISPLAY" -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB=$!
sleep 1

FAILED=0
check() { if eval "$2"; then echo "통과  $1"; else echo "실패  $1"; FAILED=1; fi; }
running() { pgrep -f "^$APP_DIR/corathing" | tail -1; }
wait_for() { for _ in $(seq 1 $(($2 * 10))); do eval "$1" && return 0; sleep 0.1; done; return 1; }
open_with() { # 언제 오류를 낼지
  export CORATHING_HOME="$APP_DIR/home-$1"
  mkdir "$CORATHING_HOME"
  sed "s/WHEN/$1/" scripts/sim/crash.json > "$CORATHING_HOME/workspace.json"
  "$APP_DIR/corathing" > "$OUT/$1.log" 2>&1 &
}

for when in ${WHEN:-click spawn paint}; do
  open_with "$when"
  sleep 8
  first="$(running)"
  xdotool mousemove 150 260 click 1; sleep 0.5
  xdotool type "kept$when"; sleep 3 # 2초마다 저장한다
  import -window root "$OUT/$when-1.png"
  xdotool mousemove 520 260 click 1
  check "$when: 다시 켜진다" 'wait_for "[ -n \"\$(running)\" ] && [ \"\$(running)\" != \"$first\" ]" 10'
  sleep 8
  import -window root "$OUT/$when-2.png"
  check "$when: 다시 켜진 앱이 하나 돌고 있다" '[ "$(pgrep -cf "^$APP_DIR/corathing")" = 1 ]'
  check "$when: 저장한 것이 남아 있다" 'grep -q "kept$when" "$CORATHING_HOME/workspace.json"'
  pkill -f "^$APP_DIR/corathing" || true
  sleep 1
done

# 켤 때마다 오류가 나면 한 번만 다시 켜 보고 멈춘다.
open_with start
check "start: 멈춘다" 'wait_for "grep -q \"다시 켜지 않았어요\" \"$OUT/start.log\"" 40'
sleep 2
check "start: 남은 앱이 없다" '[ -z "$(running)" ]'
check "start: 다시 켜 본 것은 한 번" '[ "$(grep -c "꺼져서 다시 켠다" "$OUT/start.log")" = 1 ]'
exit "$FAILED"
