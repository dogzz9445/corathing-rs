# Corathing (Rust + GPUI)

[Corathing](https://github.com/dogzz9445/Corathing) 위젯 대시보드를 Rust + [GPUI](https://github.com/zed-industries/gpui) 로 다시 만드는 저장소다.
지금은 **0단계 시험판 + 1단계 일부**다. 위험한 것부터 작게 확인한다.

## 지금 되는 것

- 프로젝트 탭 → 보드 탭 → 캔버스 위 위젯. 탭과 보드는 ＋ 로 추가한다.
- 위젯은 1픽셀 단위로 놓인다. 카드 머리를 끌면 옮기고, 오른쪽 아래 모서리를 끌면 크기가 바뀐다. 끄는 동안 좌표·크기가 보인다.
  보드의 `snap` 을 1보다 크게 하면 그 간격에 맞춘다. 겹쳐도 된다.
- **파워포인트처럼 다루기**
  - 고르기: 카드 머리를 누르면 고르고, Shift·Ctrl 을 누른 채 누르면 더하거나 뺀다. 빈 곳을 끌면 사각형에 걸린 카드를 고른다. Ctrl+A 모두, Esc 풀기.
  - 고른 카드는 함께 옮긴다. 끌 때 Shift 는 가로·세로로만, Ctrl 을 누른 채 놓으면 복제, Alt 는 맞춤 간격을 끈다.
  - 크기: Shift 는 비율 유지, Ctrl 은 가운데 기준, Alt 는 맞춤 간격 끔.
  - 방향키 1px (Shift 10px), Delete 삭제, Ctrl+D 복제, Ctrl+L 잠그기·풀기.
- **레이어**: 목록 순서가 앞뒤 순서다. 고르면 보드 탭 오른쪽에 맨 앞으로·앞으로·뒤로·맨 뒤로(Ctrl+Shift+] · Ctrl+] · Ctrl+[ · Ctrl+Shift+[),
  잠그기, 숨기기, 복제, 삭제가 뜬다. "레이어" 버튼은 위에 있는 카드부터 보여 주는 창을 열고, 줄마다 보임·숨김과 잠김·풀림을 바꾼다.
  잠긴 카드는 옮기거나 크기를 바꿀 수 없고 안의 내용은 그대로 쓴다. 숨긴 카드는 레이어 창에만 남는다.
- 위젯: 메모, 할 일, 타이머, 토글, 슬라이더, 열기, 클립보드 기록, 색 고르기, QR 만들기. 위쪽 ＋ 위젯 메뉴로 추가, 카드 위에 마우스를 올리면 × 로 삭제.
  - 클립보드 기록: 1초마다 확인해 최근 30개를 보여 주고, 누르면 다시 복사한다. 기록은 기본으로 파일에 저장하지 않는다.
  - 색 고르기: 색 모음과 16진 입력, 누르면 복사. "화면에서 고르기" 는 윈도우에서만 되고 3초 뒤 마우스 아래 색을 읽는다.
  - QR 만들기: 글을 넣으면 바로 QR 을 그린다.
- **빠른 실행 바**: Ctrl+Alt+Space, 트레이 메뉴, 위쪽 "빠른 실행 바" 버튼으로 연다. 화면 위쪽 가운데에 버튼 10개가 뜨고,
  숫자키 1~0 이나 클릭으로 실행, Esc 나 다른 곳을 누르면 닫힌다. 버튼은 폴더·파일·링크·앱 열기, 글 복사.
  버튼과 띄울 자리(위·가운데·아래)는 설정창에서 고친다.
- **설정창** (위쪽 "설정" 버튼, 트레이 메뉴): 켤 때 창 자리(지난 자리, 가운데, 위쪽 가운데, 왼쪽·오른쪽 절반, 화면 채우기),
  크기, 항상 위, "지금 적용". 빠른 실행 바 버튼 이름·종류·대상 고치기, 순서 바꾸기, 추가·삭제 (20개까지).
  창을 지금 옮기기와 항상 위는 윈도우에서만 된다 (GPUI 에 창 옮기기 API 가 없어 SetWindowPos 를 쓴다). 다른 OS 는 켤 때 적용.
- 2초마다 바뀐 내용을 `workspace.json` 에 저장한다 (윈도우: `%APPDATA%\corathing-rs`, `CORATHING_HOME` 으로 바꿀 수 있음).
- Neon 테마: 어두운 바탕, 청록 강조색, 둥근 카드.
- **C# 판 보드 가져오기** (아래 절).

## 화면

리눅스 가상 화면에서 `scripts/screenshot.sh` 로 찍은 화면이다 (윈도우에서는 창 테두리가 붙는다).

| 처음 화면 | 카드 옮기기 (좌표 표시) |
| --- | --- |
| ![처음 화면](docs/screenshots/board.png) | ![카드 옮기기](docs/screenshots/drag.png) |
| **크기 바꾸기** | **도구 보드: 클립보드 기록·색 고르기·QR·열기** |
| ![크기 바꾸기](docs/screenshots/resize.png) | ![도구 보드](docs/screenshots/tools.png) |
| **＋ 위젯 메뉴** | **빠른 실행 바 (Ctrl+Alt+Space)** |
| ![위젯 메뉴](docs/screenshots/add-menu.png) | ![빠른 실행 바](docs/screenshots/quick-bar.png) |
| **설정창** | **C# 판 보드 가져오기** |
| ![설정창](docs/screenshots/settings.png) | ![C# 보드 가져오기](docs/screenshots/csharp-import.png) |
| **여러 개 골라 함께 옮기기** | **레이어 창 (잠김·숨김)** |
| ![여러 개 옮기기](docs/screenshots/multi-move.png) | ![레이어 창](docs/screenshots/layers.png) |
| **Ctrl 을 누른 채 끌어 복제** | **빈 곳을 끌어 고르기** |
| ![복제](docs/screenshots/ctrl-duplicate.png) | ![사각형 고르기](docs/screenshots/marquee.png) |

## C# 판 보드 가져오기

C# 판 상태 파일 `cora-organizer-settings.json` 을 읽어 프로젝트로 **붙인다** (지금 보드는 지우지 않고, 원본 파일은 읽기만 한다).
같은 프로젝트는 두 번 가져오지 않는다. 변환은 `crates/corathing-core/src/csharp_import.rs`.

- **위쪽 "C# 보드 가져오기" 버튼**으로 파일을 고른다.
- 명령줄: `corathing --import-csharp <파일>` (창 없이 저장만: `--no-window` 추가)
- 새 앱을 처음 켤 때 `%APPDATA%\Corathing\AppData\Current\cora-organizer-settings.json` 이 있으면 저절로 가져온다.
  C# 판 기본 설정은 파일을 **C# 실행 파일 옆** `AppData\Current\` 에 두므로 그때는 버튼으로 고른다.

| C# 위젯 | 새 위젯 | 옮기는 것 |
| --- | --- | --- |
| 열기(Opener) | 열기 | 파일·폴더·링크 목록, 실행 앱 데이터소스의 경로·인자 |
| 할 일 | 할 일 | 할 일 데이터소스의 항목, 완료 여부(DONE 포함) |
| 토글, 슬라이더 | 토글, 슬라이더 | 사용자 변수 데이터소스의 값, 이름, 최소·최대 |
| 메모, 타이머 | 메모, 타이머 | 자리만 (C# 판이 내용을 저장하지 않음) |
| 그 밖 | `csharp.<클래스>` 카드 | 원래 설정을 `state.csharp` 에 보관, 위젯을 만들면 거기서 읽는다 |

위치는 C# 판 64px 칸 격자를 80px 칸으로 바꾼다 (카드 머리줄 때문에 64px 로는 작은 위젯이 잘린다). 비율은 같다.

## 0단계에서 확인하는 것

| 항목 | 어디 | 상태 |
| --- | --- | --- |
| GPUI 창과 캔버스 위 위젯 | `crates/corathing-app` | 리눅스(Xvfb)에서 화면 확인 (`scripts/screenshot.sh`) |
| dylib 플러그인 불러오기 | `crates/corathing-app/src/plugins.rs` | 리눅스 확인, 윈도우는 CI |
| 버전이 다른 플러그인 거절 | `corathing-core::abi` | 리눅스에서 SDK 버전만 바꾼 복사본이 거절됨 |
| 한글 입력 (메모 위젯) | `plugins/basics/src/memo.rs` | **윈도우에서 직접 확인 필요** |
| 트레이 아이콘, Ctrl+Alt+C·Ctrl+Alt+Space 핫키, 화면 색 고르기, 창 옮기기·항상 위 | `crates/corathing-app/src/desktop.rs` | **윈도우에서 직접 확인 필요** |
| Mica 배경 | — | 아직 없음 |
| 웹 페이지 위젯 | — | 당분간 넣지 않음 |

## 나중에 할 것

- 맞춤선(다른 카드 가장자리·가운데에 붙는 안내선), 그룹 묶기, 되돌리기
- 데이터소스(할 일·변수·소켓 …)

## 화면 찍기

`scripts/screenshot.sh [폴더]` 가 가상 화면에서 앱을 띄우고 처음 화면, 카드 끌기, 크기 바꾸기, 도구 보드, 위젯 메뉴, 빠른 실행 바, 설정창,
여러 개 옮기기, 레이어 창, Ctrl 복제, 사각형 고르기를 찍는다.
`scripts/screenshot.sh [폴더] [C# 상태 파일]` 은 그 파일을 가져온 화면을 찍는다.
CI 의 `screenshots-linux` 작업도 같은 걸 돌려서 `corathing-screenshots` 아티팩트로 올린다.

## 구조

```
crates/corathing-core   UI 없는 부분: 보드 상태, ABI 정보 (리눅스 테스트)
crates/corathing-sdk    플러그인 SDK. dylib 이라 GPUI 가 한 벌만 들어간다
crates/corathing-app    본체 (실행 파일 corathing)
plugins/basics          기본 위젯 플러그인 (메모, 할 일, 타이머, 열기, 토글, 슬라이더)
scripts/screenshot.sh   리눅스 가상 화면에서 화면 찍기
```

## 플러그인 규약

- 플러그인은 `crate-type = ["dylib"]` 이고 이 워크스페이스에서 같은 컴파일러(`rust-toolchain.toml`)로 빌드한다.
- `corathing_sdk::declare_plugin!(MyPlugin);` 이 진입점 두 개를 연다.
- 본체는 `corathing_abi_line` 을 먼저 불러 `플러그인 규약|rustc|SDK|gpui-kit` 버전이 하나라도 다르면 불러오지 않는다.
- 플러그인 함수는 `catch_unwind` 안에서 부른다. 불러온 플러그인은 내리지 않는다(끄기·지우기는 재시작 후).
- 위젯은 바뀌지 않는 key(`basics.memo`)로 보드 파일에 저장된다. 모르는 key 는 건너뛰고 상태는 지우지 않는다.

## 빌드와 실행

Rust 는 `rust-toolchain.toml` 의 버전이 자동으로 쓰인다 (GPUI 는 최신 안정판을 요구한다).

```bash
cargo build --workspace
cargo run -p corathing-app                       # 창 열기
cargo run -p corathing-app -- --check-plugins    # 창 없이 플러그인만 불러 보기
cargo test --workspace
```

`.cargo/config.toml` 이 `-C prefer-dynamic` 을 켠다. 그래서 실행 파일만 따로 옮기면 안 되고,
`corathing_sdk.dll` 과 Rust 표준 라이브러리 `std-*.dll` 이 옆에 있어야 한다. CI 의 Package 단계가 그렇게 묶는다.

리눅스에서 빌드하려면 `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libvulkan-dev` 가 필요하다.

## 윈도우에서 확인하는 법

1. Actions 의 최신 CI 실행에서 `corathing-stage0-windows` 를 내려받아 압축을 푼다.
2. `corathing.exe` 를 실행한다.
3. 확인할 것:
   - 메모 칸에 한글을 입력할 때 조합이 제자리에 보이고, 후보창(한자 등)이 커서 근처에 뜨는지
   - 카드를 끌어 옮기고 크기를 바꿀 수 있는지, 껐다 켜도 그대로인지
   - Shift·Ctrl·Alt 를 누르고 끌기, 여러 개 골라 옮기기, 방향키, 레이어 창의 잠김·숨김이 되는지
   - 토글을 누르면 바뀌는지, "없는 위젯" 카드가 보이는지
   - 트레이에 파란 원 아이콘이 생기고, 메뉴의 "끝내기"로 꺼지는지
   - 다른 창을 앞에 둔 채 Ctrl+Alt+C 를 누르면 Corathing 창이 앞으로 오는지
