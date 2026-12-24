#!/usr/bin/env bash
# 리눅스 가상 화면에서 설정창으로 플러그인을 끄고 켜며, "지금 다시 켜기" 와 카드에 적은 것이 남는지 본다.
#   scripts/plugins-check.sh [출력폴더]
# 필요: scripts/screenshot.sh 와 같다. 끄는 것은 켤 때마다 오류를 내는 plugins/crash-test 다.
set -euo pipefail
OUT="${1:-target/plugins-check}"
mkdir -p "$OUT"
cargo build -q --workspace
TARGET="${CARGO_TARGET_DIR:-target}/debug"
APP_DIR="$(mktemp -d)"
trap 'pkill -f "$APP_DIR/corathing" || true; kill "$XVFB" 2>/dev/null || true; rm -rf "$APP_DIR"' EXIT
mkdir "$APP_DIR/plugins" "$APP_DIR/home"
cp "$TARGET/corathing" "$TARGET/libcorathing_sdk.so" "$APP_DIR/"
cp "$TARGET/libcorathing_plugin_basics.so" "$APP_DIR/plugins/"
cp "$TARGET/libcorathing_crash_test.so" "$APP_DIR/plugins/libcorathing_plugin_crash_test.so"
export LD_LIBRARY_PATH="$APP_DIR:$(rustc --print target-libdir):$(rustc --print sysroot)/lib"
export DISPLAY=":96" CORATHING_HOME="$APP_DIR/home"
WS="$CORATHING_HOME/workspace.json"; LIST="$CORATHING_HOME/plugins.json"
Xvfb "$DISPLAY" -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB=$!
sleep 1

FAILED=0
check() { if eval "$2"; then echo "통과  $1"; else echo "실패  $1"; FAILED=1; fi; }
running() { pgrep -f "^$APP_DIR/corathing" | tail -1; }
wait_for() { for _ in $(seq 1 $(($2 * 10))); do eval "$1" && return 0; sleep 0.1; done; return 1; }
open_app() { "$APP_DIR/corathing" "$@" >> "$OUT/app.log" 2>&1 & sleep 5; }
close_app() { pkill -f "^$APP_DIR/corathing" || true; sleep 1; }
is_off() { python3 -c 'import json,sys; sys.exit("corathing_plugin_crash_test" not in json.load(open(sys.argv[1]))["off"])' "$LIST"; }
# 설정창(가운데 680x760)을 맨 아래까지 내리면 플러그인 칸이 보인다. 줄은 파일 이름 순서다.
to_plugins() { xdotool mousemove 640 500; for _ in $(seq 1 30); do xdotool click 5; done; sleep 0.7; }
flip() { xdotool mousemove 926 669 click 1; sleep 0.7; }
restart() { xdotool mousemove 460 729 click 1; }

: > "$OUT/app.log"
sed "s/WHEN/click/" scripts/sim/crash.json > "$WS"
open_app --show-settings
check "불러온 플러그인을 적어 둔다" 'grep -q "crash.card" "$LIST"'
check "버전과 만든 사람을 읽는다" 'grep -q "\"version\": \"$(sed -n "s/^version = \"\(.*\)\"/\1/p" Cargo.toml | head -1)\"" "$LIST" && grep -q "\"Corathing\"" "$LIST"'
to_plugins
import -window root "$OUT/on.png"
flip
import -window root "$OUT/turned-off.png"
check "끄면 바로 적는다" is_off
first="$(running)"
restart
check "지금 다시 켜기: 새로 켜진다" 'wait_for "[ -n \"\$(running)\" ] && [ \"\$(running)\" != \"$first\" ]" 10'
sleep 6
check "지금 다시 켜기: 앱이 하나 돌고 있다" '[ "$(pgrep -cf "^$APP_DIR/corathing")" = 1 ]'
xdotool mousemove 150 260 click 1; sleep 0.5
xdotool type "keptwhileoff"; sleep 3 # 2초마다 저장한다
import -window root "$OUT/off-card.png"
check "꺼 둔 동안 저장한 것이 남는다" 'grep -q keptwhileoff "$WS"'
check "꺼 둔 카드의 상태가 그대로다" 'grep -q "\"when\": \"click\"" "$WS"'
first="$(running)"
xdotool mousemove 520 260 click 1; sleep 2
check "꺼 둔 카드는 눌러도 오류가 없다" '[ "$(running)" = "$first" ]'
close_app

# 다시 켜면 카드가 돌아온다.
open_app --show-settings
to_plugins
import -window root "$OUT/off.png"
flip
check "켜면 바로 적는다" '! is_off'
restart
sleep 8
import -window root "$OUT/back.png"
first="$(running)"
xdotool mousemove 520 260 click 1
check "카드가 돌아왔다 (누르면 오류를 낸다)" 'wait_for "grep -q \"누를 때 낸 오류\" \"$OUT/app.log\"" 5'
sleep 1
close_app

# 켤 때마다 오류를 내는 플러그인도 목록에 적으면 앱이 켜진다. 목록이 망가지면 따로 남긴다.
sed "s/WHEN/start/" scripts/sim/crash.json > "$WS"
echo '{ "format": 1, "off": ["corathing_plugin_crash_test"] }' > "$LIST"
open_app
check "켤 때마다 오류를 내던 플러그인을 끄면 앱이 켜져 있다" '[ -n "$(running)" ]'
close_app

# 끄지 않았어도 --no-plugins 로는 켜지고, 거기서 끄고 다시 켤 수 있다.
rm "$LIST"
sed "s/WHEN/click/" scripts/sim/crash.json > "$WS"
open_app # 이름과 카드의 주인을 적어 두게 한다
close_app
sed "s/WHEN/start/" scripts/sim/crash.json > "$WS"
open_app --no-plugins --show-settings
to_plugins
import -window root "$OUT/no-plugins.png"
check "기본 플러그인만으로 켜면 앱이 켜져 있다" '[ -n "$(running)" ] && ! is_off'
flip
check "빼고 켠 앱에서도 끌 수 있다" is_off
first="$(running)"
restart
check "끄고 다시 켜면 계속 켜져 있다" 'wait_for "[ -n \"\$(running)\" ] && [ \"\$(running)\" != \"$first\" ]" 10 && sleep 4 && [ -n "$(running)" ]'
import -window root "$OUT/no-plugins-after.png"
close_app
sed "s/WHEN/click/" scripts/sim/crash.json > "$WS"
echo '{ 망가진 목록' > "$LIST"
open_app
import -window root "$OUT/broken-list.png"
check "망가진 목록은 따로 남기고 켜진다" '[ -n "$(running)" ] && grep -q 망가진 "$CORATHING_HOME/plugins.broken.json" && grep -q crash.card "$LIST"'
exit "$FAILED"
