# Corathing (Rust + GPUI)

[Corathing](https://github.com/dogzz9445/Corathing) 위젯 대시보드를 Rust + [GPUI](https://github.com/zed-industries/gpui) 로 다시 만드는 저장소다.
지금은 **0단계 시험판 + 1단계 일부**다. 위험한 것부터 작게 확인한다.

## 지금 되는 것

- 프로젝트 탭 → 보드 탭 → 캔버스 위 위젯. 탭과 보드는 ＋ 로 추가한다.
  고른 보드 탭의 ▾ 나 오른쪽 클릭으로 이름을 바꾸고, 파일로 내보내고, 지운다. 두 번 눌러도 이름을 바꾼다. 지운 보드는 되돌릴 수 없고, 데이터소스는 남는다.
- **파일로 보드 만들기**: "＋ 보드" 옆의 ▾ 에서 복사한 글이나 저장한 파일로 새 보드를 만든다. AI 에게 쓰게 해도 된다. 모양은 아래 "보드 파일" 에 있다.
  틀린 곳이 있으면 자리와 함께 모두 알리고, 맞으면 무엇이 생기는지 보인 뒤 "만들기" 를 눌러야 만든다. 쓰던 보드는 바뀌지 않는다.
  같은 메뉴의 "AI에게 줄 설명 복사" 를 쓰는 AI 의 대화에 붙이고 원하는 보드를 적으면 된다. 설명에는 위젯과 데이터소스의 종류와 예, 지금 있는 데이터소스의 이름과 값의 id 만 들어간다.
- 위젯은 1픽셀 단위로 놓인다. 카드 머리를 끌면 옮기고, 오른쪽 아래 모서리를 끌면 크기가 바뀐다. 끄는 동안 좌표·크기가 보인다.
  보드의 `snap` 을 1보다 크게 하면 그 간격에 맞춘다. 겹쳐도 된다.
- **파워포인트처럼 다루기**
  - 고르기: 카드 머리를 누르면 고르고, Shift·Ctrl 을 누른 채 누르면 더하거나 뺀다. 빈 곳을 끌면 사각형에 걸린 카드를 고른다. Ctrl+A 모두, Esc 풀기.
  - 고른 카드는 함께 옮긴다. 끌 때 Shift 는 가로·세로로만, Ctrl 을 누른 채 놓으면 복제, Alt 는 맞춤 간격을 끈다.
  - 크기: Shift 는 비율 유지, Ctrl 은 가운데 기준, Alt 는 맞춤 간격 끔.
  - 방향키 1px (Shift 10px), Delete 삭제, Ctrl+D 복제, Ctrl+L 잠그기·풀기.
  - **맞춤선**: 끄는 카드의 가장자리·가운데가 다른 카드의 가장자리·가운데와 6px 안이면 붙고 노란 안내선이 보인다.
    크기를 바꿀 때는 오른쪽·아래 끝이 붙는다. Alt 를 누르면 붙지 않는다.
  - **그룹**: 두 개 이상 골라 Ctrl+G (또는 "그룹 묶기"), 풀기는 Ctrl+Shift+G. 그룹의 카드 하나를 누르면 그룹 전체가 골라지고
    함께 옮겨지며 점선으로 둘러싸인다. 그룹째 복제하면 새 그룹이 된다. 레이어 창의 줄을 누르면 그 카드 하나만 고른다.
  - **맞춤** (보드 탭 오른쪽 "맞춤 ▾"): 고른 것 전체를 감싸는 사각형의 왼쪽·가로 가운데·오른쪽·위·세로 가운데·아래에 맞추기,
    처음과 끝은 두고 가로·세로 간격 같게 (세 개 이상). 그룹은 한 덩어리로 움직이고, 잠긴 카드는 움직이지 않는다.
    같은 너비·높이·크기로는 마지막에 고른 카드에 맞춘다 (끌어서 한꺼번에 골랐으면 맨 앞에 있는 카드). 자리는 그대로고, 잠긴 카드와 그룹에 든 카드는 바뀌지 않는다.
  - **되돌리기**: Ctrl+Z, 다시 하기 Ctrl+Y (또는 Ctrl+Shift+Z), 보드 탭 오른쪽 버튼. 옮기기·크기·추가·삭제·복제·순서·잠금·숨기기·그룹·맞춤을
    100번까지 기억한다. 위젯 안의 글은 되돌리지 않고 지금 내용을 그대로 둔다. 다른 보드로 바꾸면 기록이 지워진다.
- **레이어**: 목록 순서가 앞뒤 순서다. 고르면 보드 탭 오른쪽에 "순서 ▾"(맨 앞으로·앞으로·뒤로·맨 뒤로, Ctrl+Shift+] · Ctrl+] · Ctrl+[ · Ctrl+Shift+[),
  "맞춤 ▾", 그룹 묶기·풀기, 잠그기, 숨기기, 복제, 삭제가 뜬다. "레이어" 버튼은 위에 있는 카드부터 보여 주는 창을 열고, 줄마다 보임·숨김과 잠김·풀림을 바꾼다.
  잠긴 카드는 옮기거나 크기를 바꿀 수 없고 안의 내용은 그대로 쓴다. 숨긴 카드는 레이어 창에만 남는다.
- 위젯: 메모, 할 일, 타이머, 토글, 슬라이더, 열기, 클립보드 기록, 색 고르기, QR 만들기. 위쪽 ＋ 위젯 메뉴로 추가, 카드 위에 마우스를 올리면 × 로 삭제.
  - 클립보드 기록: 1초마다 확인해 최근 30개를 보여 주고, 누르면 다시 복사한다. 기록은 기본으로 파일에 저장하지 않는다.
  - 색 고르기: 색 모음과 16진 입력, 누르면 복사. "화면에서 고르기" 는 윈도우에서만 되고 3초 뒤 마우스 아래 색을 읽는다.
  - QR 만들기: 글을 넣으면 바로 QR 을 그린다.
- **빠른 실행 바**: Ctrl+Alt+Space, 트레이 메뉴, 위쪽 "빠른 실행 바" 버튼으로 연다. 화면 위쪽 가운데에 버튼 10개가 뜨고,
  숫자키 1~0 이나 클릭으로 실행, Esc 나 다른 곳을 누르면 닫힌다. 버튼과 띄울 자리(위·가운데·아래)는 설정창에서 고친다.
  - 버튼 하나가 일 하나를 시킨다. 본체의 일(폴더·파일·링크 열기, 앱 켜기, 글 복사, 알림, 본 창 보이기, 보드 열기, 카드 만들기)이나
    데이터소스의 일(조명 켜고 끄기, 장면 바꾸기 …). 방송 시작처럼 먼저 묻는 일은 본 창이 앞으로 오면서 묻는다.
  - 앱 인자는 `"C:\My Files\a.txt"` 처럼 큰따옴표로 묶으면 띄어쓰기가 있어도 하나다.
- **단축키** (윈도우): 다른 앱을 쓰고 있을 때도 듣는다. 처음에는 Ctrl+Alt+C(본 창)와 Ctrl+Alt+Space(빠른 실행 바)이고, 설정창에서 바꾸고 더한다 (20개까지).
  Ctrl·Alt·Shift·Win 가운데 둘 이상과 글자, 숫자, F1~F12, 방향키 등 하나. 다른 앱이 먼저 쓰고 있으면 그 줄에 알린다.
- **창**: 윈도우 기본 제목줄과 강조색 테두리 대신 앱이 맨 윗줄을 그린다. "Corathing" 글자나 윗줄의 빈 곳을 잡고 끌면 옮기고, 두 번 누르면 최대화.
  가장자리로 크기를 바꾸고 화면 끝에 붙이는 것(스냅)은 윈도우가 그대로 해 준다. 오른쪽 위에 최소화·최대화·× 버튼이 있다.
  - **× 는 끝내기가 아니라 트레이로 보내기**다 (Alt+F4 와 작업 표시줄의 닫기도 같다). 데이터소스와 타이머는 계속 돈다.
    트레이 아이콘 왼쪽 클릭, 단축키 Ctrl+Alt+C, 또는 앱을 다시 실행하면 창이 다시 보인다. 완전히 끄려면 트레이 오른쪽 클릭 → "끝내기".
  - 트레이 아이콘을 만들지 못했으면 × 는 앱을 끝낸다. 설정창과 데이터소스 창의 × 는 그 창만 닫는다.
  - 같은 `workspace.json` 을 여는 앱은 한 번만 켜진다. 다시 실행하면 켜져 있던 창이 앞으로 온다.
- **설정창** (위쪽 "설정" 버튼, 트레이 메뉴): 켤 때 창 자리(지난 자리, 가운데, 위쪽 가운데, 왼쪽·오른쪽 절반, 화면 채우기),
  크기, 항상 위, "지금 적용". 빠른 실행 바 버튼의 이름과 할 일 고치기, 순서 바꾸기, 추가·삭제 (20개까지), 단축키 고치기.
  창을 지금 옮기기와 항상 위는 윈도우에서만 된다 (GPUI 에 창 옮기기 API 가 없어 SetWindowPos 를 쓴다). 다른 OS 는 켤 때 적용.
- **데이터소스** (위쪽 "데이터소스" 버튼): 여러 위젯이 함께 쓰는 값과 일. C# 판의 Live 규약(포인트·액션·항목 목록)을 옮겼다.
  - 변수: 참거짓·숫자·글자 값. id·이름·단위·최소·최대를 창에서 고친다. `set`, `toggle`.
  - 할 일 목록: 여러 할 일 위젯이 같은 목록을 본다. `add`, `toggle`, `update`, `remove`, `clear_done`.
  - 시스템 지표: CPU, 메모리, 디스크, 네트워크를 정한 간격으로 잰다 (sysinfo). `refresh`.
  - 실행 앱: 경로·인자·작업 폴더를 모아 두고 `run` 으로 켠다.
  - 소켓 (TCP·UDP), 시리얼 포트: 장치와 글자(또는 16진수)를 주고받는다. 줄 끝(LF·CRLF·CR·없음)으로 메시지를 나눈다.
    시리얼 포트는 칸 아래에 나오는 꽂혀 있는 것 가운데 고르거나 이름을 직접 적는다.
    `connected` 를 바꾸면 연결·끊기, 끊기면 정한 초 뒤에 다시 연결. `send`, `set`, `toggle`, `refresh`.
  - 장치 포인트 (소켓·시리얼·HTTP 장치 공통): "전원" 같은 값을 보낼 글자(`POWER {value}`), 묻는 글자(`POWER?`),
    받은 글자에서 값을 찾는 정규식(`POWER=(?P<value>\w+)`), 켬·끔 글자로 정한다. 정한 간격마다 물어본다.
  - HTTP 장치: 요청 한 줄 `[메서드] 경로 [본문]` 으로 장치를 읽고 바꾼다 (Tasmota, Shelly, Home Assistant REST).
    `{value}` 는 경로에서는 URL 인코딩, JSON 본문에서는 JSON 이스케이프. 헤더는 `이름: 값 | 이름: 값`.
  - 지표: HTTP 주소나 명령의 출력에서 값 하나를 읽는다. JSON 이면 `data.items[0].value` 같은 경로로 고른다.
  - 연결이 끊기거나 읽지 못하면 마지막 값을 지우지 않고 흐리게 두며 "3분 전" 처럼 언제 값인지 붙인다. 그래프는 그동안을 빈칸으로 둔다.
  - OBS: obs-websocket 5 (OBS 28 이상)로 장면 전환, 방송·녹화 시작/정지, 오디오 입력 음소거. 아무 요청이나 보내는 `request` 도 있다.
  - 일정 (iCal): 구글 캘린더의 "iCal 형식의 비공개 주소", 아웃룩의 게시한 일정, `webcal://` 주소, .ics 파일에서 일정을 읽는다 (RFC 5545).
    하루 종일, 시간대(IANA 이름, 흔한 윈도우 이름, 모르면 파일의 VTIMEZONE), 반복(일·주·월·년, 간격·횟수·끝 날짜·요일·날짜),
    빼는 날, 한 번만 바꾼 날, 취소된 일정을 읽는다. 여기서 적은 일정은 `export` 로 .ics 파일로 내보내 다른 앱에서 가져간다.
    포인트 `next`·`next_title`·`next_time`·`next_start`·`next_in_minutes`·`today_count`, 목록 `upcoming`·`all`·`events`(내가 적은 일정).
    지금은 읽기만 한다 (CalDAV 로 서버에 쓰기는 나중에).
  - 네트워크 프로필: 고정 IP·DHCP·DNS 묶음을 저장해 두고 `apply` 로 바꾼다 (netsh, 관리자 확인 창). 윈도우에서만 된다.
    지금 설정과 맞는 프로필에 표시가 붙고, `capture` 로 지금 설정을 새 프로필로 저장한다.
  - 계산: 다른 데이터소스의 값을 골라 이름을 붙이고 식으로 잇는다. 식 하나가 값 하나가 되고 값 타일 같은 위젯에 그대로 붙는다.
    셈 `+ - * / %`, 비교 `= != < <= > >=`, `and or not`, `if(조건, 참일 때, 거짓일 때)`, `min max avg abs round floor ceil`,
    글 `"…"`(`+` 로 이어 붙인다). 이름은 한글도 된다. 예: `(a + b) / 2`, `온도 > 28 and 창문`, `if(전원, "켜짐", "꺼짐")`.
    쓰는 값을 다시 읽을 때마다 그래프에 점이 찍힌다. 몇 개를 남길지는 설정의 "그래프에 남길 개수" 로 정한다.
    식에 나온 값이 하나라도 끊기거나 읽지 못하면 계산한 값도 마지막 값으로 남아 흐려지고, 다시 읽으면 돌아온다.
  - 규칙: 값 하나를 지켜보다가 넘으면·밑돌면·같으면·켜지면·꺼지면 다른 데이터소스의 할 일 하나를 시킨다. 조건이 맞게 된 순간에 한 번만 시키고, 벗어났다가 다시 맞으면 또 시킨다.
    앱을 켜거나 규칙을 켤 때 이미 맞아 있으면 시키지 않고, 값이 끊긴 동안에는 가리지 않는다. 할 일에 적는 글의 `{value}` 는 그때의 값으로 바뀐다.
    규칙 하나가 참거짓 값 하나라서 토글 위젯으로 켜고 끈다. 새 규칙은 꺼진 채로 생기고 "지금 해 보기" 로 먼저 시켜 볼 수 있다.
    1분에 20번 넘게 시키는 규칙(서로 부르는 규칙)은 그 규칙만 끄고 알린다. 묻고 하는 일은 규칙이 시켜도 매번 묻는다.
  - 데이터소스 창에서 추가·이름 바꾸기·지우기, 설정 칸(고르는 칸은 칩), 항목(변수·할 일·앱·장치 포인트·프로필) 고치기,
    인자 없는 일은 버튼, 값 하나를 받는 일(보내기)은 입력칸, 인자가 여럿인 일은 누르면 칸이 펼쳐지는 버튼, 참거짓 포인트는 "뒤집기", 지금 값 보기를 한다.
    설정 글자를 고치면 0.7초 기다렸다가 넣는다 (치는 동안 다시 연결하지 않게).
  - 비밀 값(OBS 비밀번호, HTTP 헤더, 일정 주소)은 저장한 뒤에는 점, 헤더 이름, 사이트 이름만 보인다. "바꾸기" 로 새로 적고 "지우기" 로 지운다.
  - 방송 시작·끝과 IP 프로필 적용은 하기 전에 한 번 묻는다. 오래 걸리는 일(OBS·HTTP 요청, 연결, 적용)은 끝난 뒤 성공이나 실패가 누른 자리에 나온다.
- **알림**: 규칙이나 실행 버튼에서 데이터소스로 "Corathing", 할 일로 "알림 띄우기" 를 고른다. 화면 오른쪽 아래에 작은 창으로 8초 동안, 세 개까지 뜨고 누르면 앱 창이 열린다.
  규칙이 시킨 일이 실패했거나 물을 것이 있을 때도 알린다.
- **카드 설정** (카드 머리의 ⚙, 또는 카드를 고르고 "카드 설정"): 제목, 위젯 옵션, 데이터소스·값·할 일·목록 고르기.
- 데이터소스에 붙는 위젯: 값 타일(주의·위험 색, 작은 그래프, 다른 데이터소스의 값을 셋까지 아래에 더하기), 글 입력(Enter 로 set, OBS 장면처럼 정해진 값은 고르기), 실행 버튼(할 일과, 그 일에 맞는 인자 칸),
  시스템 모니터(CPU·메모리·디스크·네트워크), 항목 목록(누르면 기본 동작, 추가·삭제). 토글·슬라이더·할 일도 붙일 수 있다.
  처음 켜면 "연결" 보드에 예제가 있다.
- 달력 (한 주의 시작: 일·월요일, 오늘 표시, 일정 데이터소스를 고르면 일정 있는 날에 점과 고른 날의 일정), 웹 열기 (주소 여러 개를 한 번에, `{query}` 가 있으면 적은 글로 채워 연다). "도구" 보드에 있다.
- 2초마다 바뀐 내용을 `workspace.json` 에 저장한다 (윈도우: `%APPDATA%\corathing-rs`, `CORATHING_HOME` 으로 바꿀 수 있음).
  - 비밀 값은 그 옆의 `secrets.json` 에 윈도우 계정으로 잠가서 따로 둔다(DPAPI). `workspace.json` 에는 자리만 남는다.
    다른 PC 나 다른 계정에서는 열 수 없어서 다시 적어야 한다. 개발용인 리눅스에서는 잠그지 않고 파일 권한만 좁힌다.
  - 파일 형식은 3 이다. 형식 2 파일은 처음 켤 때 `workspace.v2.json` 으로 똑같이 복사해 두고 옮긴다. 형식 1 파일은 비밀 값을 빼고 `workspace.v1.json` 으로 남긴다.
    백업이나 새 파일을 쓰지 못하면 옮기지 않고 예전 파일을 그대로 두며, 그번에는 저장하지 않는다고 알린다.
    예전 버전의 앱은 형식 3 파일을 열지 못한다. 되돌아가려면 백업의 이름을 `workspace.json` 으로 바꾼다 (옮긴 뒤에 고친 것은 없다).
  - 이 판이 모르는 버튼과 단축키는 "모르는 버튼" 으로 보이고, 저장할 때 적힌 그대로 남는다.
- Neon 테마: 어두운 회색 바탕, 차분한 청록 강조색, 둥근 카드.

## 화면

리눅스 가상 화면에서 `scripts/screenshot.sh` 로 찍은 화면이다.

| 처음 화면 | 카드 옮기기 (좌표 표시) |
| --- | --- |
| ![처음 화면](docs/screenshots/board.png) | ![카드 옮기기](docs/screenshots/drag.png) |
| **크기 바꾸기** | **도구 보드: 클립보드 기록·색 고르기·QR·열기** |
| ![크기 바꾸기](docs/screenshots/resize.png) | ![도구 보드](docs/screenshots/tools.png) |
| **＋ 위젯 메뉴** | **빠른 실행 바 (Ctrl+Alt+Space)** |
| ![위젯 메뉴](docs/screenshots/add-menu.png) | ![빠른 실행 바](docs/screenshots/quick-bar.png) |
| **그룹 (점선)과 맞춤 메뉴** | **플러그인 끄고 켜기** (`scripts/plugins-check.sh` 가 찍는다) |
| ![그룹과 맞춤](docs/screenshots/group-align.png) | ![플러그인](docs/screenshots/plugins.png) |
| **설정창** | **맞춤선 (다른 카드 가장자리에 붙기)** |
| ![설정창](docs/screenshots/settings.png) | ![맞춤선](docs/screenshots/guides.png) |
| **여러 개 골라 함께 옮기기** | **레이어 창 (잠김·숨김)** |
| ![여러 개 옮기기](docs/screenshots/multi-move.png) | ![레이어 창](docs/screenshots/layers.png) |
| **Ctrl 을 누른 채 끌어 복제** | **빈 곳을 끌어 고르기** |
| ![복제](docs/screenshots/ctrl-duplicate.png) | ![사각형 고르기](docs/screenshots/marquee.png) |
| **"연결" 보드: 데이터소스에 붙은 위젯** | **카드 설정 (데이터소스·값 고르기)** |
| ![연결 보드](docs/screenshots/linked.png) | ![카드 설정](docs/screenshots/card-options.png) |
| **데이터소스 창** | **소켓 데이터소스 설정 (고르는 칸은 칩)** |
| ![데이터소스 창](docs/screenshots/sources.png) | ![소켓 설정](docs/screenshots/sources-socket.png) |
| **"장치" 보드: 소켓·HTTP 장치·지표·IP 프로필, 달력, 웹 열기** | **"일정" 보드: iCal 일정에 붙은 달력과 목록** |
| ![장치 보드](docs/screenshots/devices.png) | ![일정 보드](docs/screenshots/calendar.png) |

## 0단계에서 확인하는 것

| 항목 | 어디 | 상태 |
| --- | --- | --- |
| GPUI 창과 캔버스 위 위젯 | `crates/corathing-app` | 리눅스(Xvfb)에서 화면 확인 (`scripts/screenshot.sh`) |
| dylib 플러그인 불러오기 | `crates/corathing-app/src/plugins.rs` | 리눅스 확인, 윈도우는 CI |
| 버전이 다른 플러그인 거절 | `corathing-core::abi` | 리눅스에서 SDK 버전만 바꾼 복사본이 거절됨 |
| 한글 입력 (메모 위젯) | `plugins/basics/src/widgets/memo.rs` | 윈도우에서 입력 확인 (2026-12-22). 후보창 자리는 아직 |
| 트레이 아이콘, 단축키, 화면 색 고르기, 창 옮기기·항상 위 | `crates/corathing-app/src/desktop.rs` | **윈도우에서 직접 확인 필요** |
| Mica 배경 | — | 아직 없음 |
| 웹 페이지 위젯 | — | 당분간 넣지 않음 |

## 할 일과 작업 방식

할 일, 정할 것, 알려진 문제는 [docs/backlog.md](docs/backlog.md) 에, 이 저장소에서 작업하는 방식은 [CLAUDE.md](CLAUDE.md) 에 있다.

## 화면 찍기

`scripts/screenshot.sh [폴더]` 가 가상 화면에서 앱을 띄우고 처음 화면, 카드 끌기, 크기 바꾸기, 도구 보드, 위젯 메뉴, 빠른 실행 바, 설정창,
여러 개 옮기기, 레이어 창, Ctrl 복제, 사각형 고르기, 맞춤선, 그룹과 맞춤 메뉴, 데이터소스 화면을 찍는다.
"장치" 보드는 `scripts/sim` 의 가짜 TCP·HTTP 장치(파이썬)를 켜고 찍는다.
CI 의 `screenshots-linux` 작업도 같은 걸 돌려서 `corathing-screenshots` 아티팩트로 올린다.

`scripts/windows-window-check.ps1` 은 윈도우에서 창을 마우스로 눌러 보며 × → 트레이 → 다시 열기, 옮기기, 최대화, 끝내기를 확인한다.
`scripts/crash-check.sh`(리눅스)와 `scripts/windows-crash-check.ps1` 은 시험용 플러그인으로 일부러 오류를 내고, 앱이 다시 켜지는지와 자꾸 꺼지면 멈추는지 확인한다.
`scripts/plugins-check.sh`(리눅스)와 `scripts/windows-plugins-check.ps1` 은 설정창에서 플러그인을 끄고 켜며, 앱이 다시 켜지고 카드에 적은 것이 남는지 확인한다.
CI 의 `windows` 작업이 묶음을 만든 뒤 돌리고, 캡처를 `corathing-window-check` 아티팩트로 올린다.

## 구조

```
crates/corathing-core            UI 없는 부분: 보드 상태, 값과 id 규칙, 계산식, 일정·HTTP·OBS 해석, ABI 정보 (리눅스 테스트)
  src/samples.rs                 처음 실행할 때 들어 있는 예제 보드와 데이터소스
crates/corathing-runtime         UI 없이 데이터소스를 돌리는 부분 (리눅스 테스트). 모든 데이터소스가 여기서 돈다
crates/corathing-sdk             플러그인 SDK. dylib 이라 GPUI 가 한 벌만 들어간다
  src/engine.rs                  런타임을 화면에 잇는 곳. 띄우고 설정을 읽는 권한은 본체만 갖는다
crates/corathing-app             본체 (실행 파일 corathing)
  src/workspace_view/            작업 공간 창: 캔버스, 끌기 계산(drag), 고치기, 되돌리기, 도구줄, 레이어 창, 카드 설정, 보드 파일로 만들기와 내보내기
  src/storage.rs                 작업 공간과 비밀 값 파일 열기, 예전 형식 옮기기, 윈도우 계정으로 잠그기
  src/field_form.rs, confirm.rs  할 일의 인자를 적는 칸들, 하기 전에 묻는 창
  src/host.rs, notices.rs        본체가 하는 일을 받는 데이터소스 `host`, 알림 창
  src/commands.rs                버튼과 단축키가 시키는 일. 고르는 칸은 command_editor.rs
  src/hotkeys.rs, desktop.rs     단축키 목록, 윈도우에 거는 일과 트레이
  src/plugins.rs                 플러그인 불러오기, 꺼 둔 목록(`plugins.json`), 카드가 없는 까닭
  src/restart.rs                 오류로 꺼지거나 설정창에서 시키면 앱을 다시 켜기
  src/picks.rs                   데이터소스와 그 안의 값·할 일·목록을 고르는 칸의 고를 것들
  src/settings_view.rs           설정창
  src/sources_view/              데이터소스 창 (mod 는 상태, render 는 그리기)
  src/ui.rs                      창들이 같이 쓰는 색 모음, 버튼, 패널
plugins/basics                   기본 위젯·데이터소스 플러그인
  src/widgets/                   위젯. 파일 하나가 위젯 하나, 같이 쓰는 것은 common.rs
  src/sources/                   데이터소스. 파일이나 폴더 하나가 종류 하나, 같이 쓰는 것은 common.rs
plugins/crash-test               일부러 오류를 내는 시험용 플러그인. 받아 가는 빌드에는 없다
scripts/screenshot.sh            리눅스 가상 화면에서 화면 찍기
scripts/sim                      화면 확인용 가짜 장치 (TCP, HTTP, OBS)
```

위젯이나 데이터소스를 더할 때는 `plugins/basics/src` 의 `widgets/` 나 `sources/` 에 파일을 하나 만들고 `lib.rs` 에서 등록한다.
보드·값·글자 해석처럼 화면과 상관없는 규칙은 `corathing-core` 에 두고 거기서 테스트한다.

## 보드 파일

보드 하나를 적은 JSON 이다. 예는 [`docs/board-example.json`](docs/board-example.json), 쓸 수 있는 위젯과 데이터소스와 그 예는 `corathing --describe` 가 낸다.

- `sources` 는 이 보드가 쓰는 데이터소스다. 카드와 다른 데이터소스는 `"@room"` 처럼 이름으로 가리킨다. `@` 로 시작하는 보통 글은 `@@` 로 적는다.
  종류와 이름이 같은 데이터소스가 이미 있으면 그것을 쓰고, 그 설정은 바꾸지 않는다.
- `cards` 의 `rect` 는 `[왼쪽, 위, 너비, 높이]` (px)이고, 빼면 빈자리에 놓는다. `state` 와 `config` 는 `workspace.json` 에 적히는 것과 같은 모양이고, 빼면 새로 만들 때의 값을 쓴다.
- 카드에는 `title`, `locked`, `hidden`, `group` 도, 맨 위에는 `snap` 도 적을 수 있다.
- 보드 탭의 메뉴에서 내보내면 그 보드가 쓰는 데이터소스도 함께 적힌다. 비밀 값은 빠지고, 메모나 변수에 적은 글은 들어간다.
- 남이 쓴 파일일 수 있어서, 만들기 전에 실행하거나 여는 것과 새 데이터소스의 설정을 글자 그대로 보인다. 규칙은 꺼진 채로 넣고, 비밀 값은 넣지 않는다.
- `corathing --check-board 파일` 은 창 없이 틀린 곳만 알린다. 틀린 곳이 있으면 1 로 끝난다.

## 플러그인 규약

- 플러그인은 `crate-type = ["dylib"]` 이고 이 워크스페이스에서 같은 컴파일러(`rust-toolchain.toml`)로 빌드한다.
- `corathing_sdk::declare_plugin!(MyPlugin);` 이 진입점 두 개를 연다.
- 본체는 `corathing_abi_line` 을 먼저 불러 `플러그인 규약|rustc|SDK|gpui-kit` 이 하나라도 다르면 불러오지 않는다.
  SDK 는 버전 번호에 SDK·core·runtime 소스와 `Cargo.lock` 의 지문을 붙여 비교한다. 그래서 SDK 를 조금이라도 고치면 플러그인도 다시 빌드해야 한다.
- 데이터소스의 코드는 어디서 panic 이 나도(뒤에서 하는 `Cx::work` 까지) 그 데이터소스만 멈춘다. 위젯은 만들고 그리고 저장하는 함수의 panic 을 잡아 그 카드만 멈춘다. 둘 다 "다시 켜기" 로 되살린다.
  위젯에서 버튼을 눌렀을 때 도는 함수와 `cx.spawn` 으로 띄운 일, 그림을 직접 칠하는 함수의 panic 은 잡을 자리가 없어서 앱이 꺼졌다가 스스로 다시 켜진다. 저장은 2초마다 하므로 그 뒤에 바뀐 것은 사라진다.
  메모리 오류나 스택 넘침처럼 panic 이 아닌 것으로 꺼져도 다시 켜진다(윈도우). 앱 안에서는 알 수 없어서 같은 실행 파일이 하나 더 떠서 앱을 지켜본다. 작업 관리자에 둘로 보이고, 앱이 끝나면 함께 끝난다.
  켜고 10초 안에 또 꺼지거나, 한 시간에 세 번 다시 켠 뒤에 또 꺼지면 켜지 않고 까닭만 알린다.
- 설정창에 보이는 버전, 만든 사람, 설명은 플러그인의 `Cargo.toml` 에서 온다. `declare_plugin!` 이 진입점 `corathing_plugin_info` 로 담아 두므로 따로 적을 것은 없다.
  버전이 달라 거절한 플러그인의 것도 읽는다. 이 진입점이 없는 예전 플러그인은 "버전 정보 없음" 으로 보인다.
- 불러온 플러그인은 내리지 않는다. 설정창에서 끄고 켠 것은 앱을 다시 켤 때 적용된다.
  꺼 둔 것은 `workspace.json` 옆의 `plugins.json` 에 파일 이름으로 적고(`"off": ["corathing_plugin_weather"]`), 다음부터 그 파일을 열지 않는다.
  기본 플러그인은 끌 수 없다.
- 플러그인 오류로 앱이 자꾸 꺼지면 기본 플러그인만으로 켤지 묻는다. 직접 켤 때는 `corathing --no-plugins`. 이번 한 번만 그렇고, 설정창에서 말썽인 것을 끄면 된다.
- 위젯은 바뀌지 않는 key(`basics.memo`)로 보드 파일에 저장된다. 모르는 key 는 건너뛰고 상태는 지우지 않는다.
- 규약 버전 7: `Registry::data_source` 로 데이터소스 종류를, `WidgetFactory::options` 로 카드 설정 칸을 낸다.
- 보드 파일과 AI 를 위해 위젯과 데이터소스는 `example()` 로 값을 채운 예를 낸다. 모두 기본 동작이 있어서 적지 않아도 된다.
  프로그램을 켜거나 파일을 여는 위젯은 `WidgetFactory::runs` 에, 데이터소스는 `DataSourceFactory::vet` 에 무엇을 실행하는지 적는다. 만들기 전에 사용자에게 보인다.
  `vet` 은 틀린 설정도 알리고, 생기는 값의 id 도 알려서 카드가 없는 값을 가리키면 본체가 잡아낸다.
- 위젯이 본체에 부탁할 때도 데이터소스에 일을 시키듯이 한다: `live::invoke(cx, host::ID, host::NOTIFY, &live::args(&[(host::TEXT, "다 됐어요")]))`.
  할 수 있는 일은 `corathing-core` 의 `live::host` 에 있다 (열기, 앱 켜기, 글 복사, 알림, 본 창, 빠른 실행 바, 보드 열기, 카드 만들기).
- 입력칸은 모두 `Field` 하나로 적는다: 카드 설정(`options`), 데이터소스 설정(`config_fields`), 항목의 칸(`CollectionInfo::fields`), 할 일의 인자(`ActionInfo::params`).
  예: `Field::number("port", "포트").range(0.0, 65535.0)`, `Field::source("데이터소스", &[])`, `Field::point("point", "보여 줄 값", PointFilter::Any)`.
  적는 칸에 고를 것도 함께 보이려면 `DataSourceFactory::suggestions` 에서 그 칸의 목록을 돌려준다 (데이터소스 설정만, `sources/link` 의 포트 참고).
  범위를 벗어난 숫자는 본체가 막는다. `corathing --describe` 가 모든 위젯·데이터소스와 그 칸을 JSON 으로 낸다.
- 카드 설정의 참거짓·고르기 칸은 `default_state()` 에 처음 값을 적는다. 고른 적 없는 칸은 카드 설정 창이 그 값으로 보인다.
- 설정 모양을 바꾸면 `config_version()` 을 하나 올리고 `migrate(옛 버전, 옛 설정)` 으로 한 버전씩 옮긴다 (위젯과 데이터소스 모두).
  옮기지 못했거나 저장된 것이 더 새 버전이면 띄우지 않고, 저장된 내용은 그대로 둔다.
- 카드 설정이나 붙은 데이터소스가 바뀌면 본체가 `WidgetInstance::with_update` 로 새 상태를 준다. 위젯은 새로 만들어지지 않아서 적던 글이 남는다.
  받지 않는 위젯은 예전처럼 새로 만든다. 기본 플러그인은 `widgets/common.rs` 의 `Configured` 로 만들 때와 바뀔 때 같은 함수를 쓴다.
  카드가 보이는지와 크기를 알고 싶으면 `WidgetInstance::with_showing` 을 단다. 다른 보드로 가거나, 카드를 숨기거나, 창이 트레이로 들어가면 안 보이는 것이다.
- 데이터소스의 비밀 값은 `Field::secret`, `Field::secret_headers`, `Field::secret_addresses` 로 적는다. 플러그인은 `source` 에서 채워진 값을 받고, 저장할 때는 본체가 다시 뺀다.
  다른 데이터소스의 설정은 SDK 로 읽을 수 없다. 위젯 상태에는 비밀 값을 둘 수 없다.
- 데이터소스는 `DataSourceFactory::source` 로 `corathing_runtime::Source` 를 돌려준다. 화면을 모르고, 할 수 있는 일은 모두 `Cx` 에 있다: 값 내기(`publish`), 알람(`after`), 뒤에서 할 일(`work`).
  계속 이어 두는 연결은 `work` 로 맡기고, 오는 소식은 `outbox` 로 보내 `received` 에서 받는다(`sources/link` 참고).
  다른 데이터소스의 값을 쓰려면 `Source::inputs` 에 적는다. 바뀌거나 옛 값이 되면 `inputs_changed` 로, 다시 읽었는데 값이 그대로면 `inputs_read` 로 온다(`sources/calc.rs` 참고).
- 위젯은 `live::Binding::from_state` 로 데이터소스의 상태(`live::Hub`)에 붙어 `cx.observe` 로 지켜본다. 읽기만 할 수 있다.
  데이터소스를 여럿 보려면 `Field::source(…).named("source2")` 처럼 칸을 더하고 `Binding::from_field(state, "source2", cx)` 로 하나씩 붙는다(`widgets/value.rs` 참고).
  값의 종류는 숫자·글자·참거짓·시각·목록과 값 없음(`Value::Empty`)이다. 걸린 시간은 단위가 `DURATION` 인 숫자로 낸다.
  읽지 못했으면 `publish_results` 에 까닭을, 장치와의 연결이 바뀌면 `set_link` 를 준다. 그러면 `connected`·`online`·`status` 포인트와 옛 값 표시는 본체가 맡는다.
  정한 간격으로 읽는 값에는 `PointInfo::fresh_for` 를 준다. 위젯은 `Binding::stale_note` 로 옛 값인지 안다. 넣을 수 있는 값이 정해져 있으면 `choices` 에 적는다.
  바꾸는 일은 모두 액션(`live::invoke`)이다. 받는 인자는 `ActionInfo::params` 에 `Field` 로 적고, 값은 글자가 아니라 `Value` 로 온다.
  바로 끝나면 `Reply::done()` 이나 `Reply::fail(까닭)` 을 돌려주고, 오래 걸리면 `Cx::start_job` 으로 시작하고 `Reply::Started` 를 돌려준 뒤 끝날 때 알린다. 알리지 않고 버린 일은 실패로 남는다.
  하기 전에 물어야 하는 일은 `ActionInfo::confirm`, 켜고 끄는 값은 `PointInfo::confirm` 에 물을 글을 적는다. 묻는 창은 본체가 띄운다. 데이터소스가 `Cx::command` 로 시킨 일도 똑같이 묻고, 먼저 묻던 것이 있으면 차례를 기다린다.
  고칠 수 있는 항목 목록이 하나면 항목 추가·고치기·지우기 액션은 목록의 칸 설명에서 본체가 만든다. 목록이 여러 개면 `collection` 인자로 어느 목록인지 가린다(`sources/calc.rs` 참고). 항목의 칸에도 `Field::source`, `Field::point`, `Field::action`, `Field::args` 를 쓸 수 있다.
  고르는 칸은 앞에 있는 데이터소스 칸을 따른다. 데이터소스 칸이 둘이면 `Field::named` 로 id 를 붙이고 따르는 칸에 `Field::of` 를 적는다(`sources/rules.rs` 참고).
  본체도 데이터소스처럼 할 일을 낸다: id 는 `host`, 할 일은 `notify`(인자 `text`). 저장되지 않고 데이터소스 창에도 나오지 않는다. 모르는 종류의 데이터소스는 띄우지 않고 설정을 그대로 둔다.
- 운영체제 API 를 부르는 크레이트(sysinfo, ureq, tungstenite, serialport, chrono 의 지역 시각)는 플러그인이 직접 쓰지 않고
  SDK 의 `system`, `net`, `clock` 모듈을 거친다. 플러그인 DLL 이 이것들을 직접 부르면 윈도우에서 열리지 않았다(os error 127).

### 4판 플러그인을 5판으로 옮기기

위젯만 있으면 다시 빌드하면 된다. 데이터소스가 있으면 아래처럼 바꾼다. 저장된 설정은 그대로 쓴다.

| 4판 | 5판 |
|---|---|
| `DataSourceFactory::create(config, hub, cx)` | `DataSourceFactory::source(config)`. 처음 할 일은 `Source::start` 로 옮긴다 |
| `impl DataSource` | `impl corathing_runtime::Source`. `Hub` 와 `App` 대신 `Cx` 하나를 받는다 |
| `hub.publish_all`, `hub.set_link`, `hub.state` 고치기 | `cx.publish`, `cx.set_link`, `cx.state_mut()` |
| `cx.spawn` 반복문 | `cx.work` 와 `cx.after`. 끝난 것은 `received`, 알람은 `timer` 로 온다 |
| `run_job`, `hub.start_job`, `Outcome` | `cx.start_job`, `Reply` |

## 빌드와 실행

Rust 는 `rust-toolchain.toml` 의 버전이 자동으로 쓰인다 (GPUI 는 최신 안정판을 요구한다).

```bash
cargo build --workspace
cargo run -p corathing-app                       # 창 열기
cargo run -p corathing-app -- --check-plugins    # 창 없이 플러그인만 불러 보기
cargo run -p corathing-app -- --describe         # 위젯·데이터소스와 설정 칸, 예를 JSON 으로
cargo run -p corathing-app -- --check-board docs/board-example.json   # 보드 파일의 틀린 곳 찾기
cargo test --workspace
```

`.cargo/config.toml` 이 `-C prefer-dynamic` 을 켠다. 그래서 실행 파일만 따로 옮기면 안 되고,
`corathing_sdk.dll` 과 Rust 표준 라이브러리 `std-*.dll` 이 옆에 있어야 한다. CI 의 Package 단계가 그렇게 묶는다.

리눅스에서 빌드하려면 `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libvulkan-dev` 가 필요하다.

## 윈도우에서 확인하는 법

1. Actions 의 최신 CI 실행에서 `corathing-stage0-windows` 를 내려받아 압축을 푼다. 윈도우 작업을 건너뛴 실행이면 그 요약에 적힌 실행에서 받는다.
2. `corathing.exe` 를 실행한다.
3. 확인할 것:
   - 메모 칸에 한글을 입력할 때 조합이 제자리에 보이고, 후보창(한자 등)이 커서 근처에 뜨는지
   - 카드를 끌어 옮기고 크기를 바꿀 수 있는지, 껐다 켜도 그대로인지
   - Shift·Ctrl·Alt 를 누르고 끌기, 여러 개 골라 옮기기, 방향키, 레이어 창의 잠김·숨김, 맞춤선, Ctrl+Z 가 되는지
   - 토글을 누르면 바뀌는지, "없는 위젯" 카드가 보이는지
   - 트레이에 파란 원 아이콘이 생기고, × 를 누르면 창이 트레이로 들어갔다가 아이콘을 누르면 다시 나오고, 오른쪽 클릭 메뉴의 "끝내기"로 꺼지는지
   - 창을 화면 끝으로 끌어 붙이기, 모니터 두 대나 화면 배율 125·150% 에서 윗줄 버튼이 제자리에 눌리는지
   - 다른 창을 앞에 둔 채 Ctrl+Alt+C 를 누르면 Corathing 창이 앞으로 오는지
