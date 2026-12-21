# Corathing (Rust + GPUI)

[Corathing](https://github.com/dogzz9445/Corathing) 위젯 대시보드를 Rust + [GPUI](https://github.com/zed-industries/gpui) 로 다시 만드는 저장소다.
지금은 **0단계 시험판**이다. 위험한 것부터 작게 확인한다.

## 0단계에서 확인하는 것

| 항목 | 어디 | 상태 |
| --- | --- | --- |
| GPUI 창과 격자 위 위젯 | `crates/corathing-app` | 리눅스(Xvfb)에서 창 열림 확인 |
| dylib 플러그인 불러오기 | `crates/corathing-app/src/plugins.rs` | 리눅스 확인, 윈도우는 CI |
| 버전이 다른 플러그인 거절 | `corathing-core::abi` | 리눅스에서 SDK 버전만 바꾼 복사본이 거절됨 |
| 한글 입력 (메모 위젯) | `plugins/basics/src/memo.rs` | **윈도우에서 직접 확인 필요** |
| 트레이 아이콘, Ctrl+Alt+C 핫키 | `crates/corathing-app/src/desktop.rs` | **윈도우에서 직접 확인 필요** |
| Mica 배경, WebView | — | 아직 없음 |

## 구조

```
crates/corathing-core   UI 없는 부분: 보드 상태, ABI 정보 (리눅스 테스트)
crates/corathing-sdk    플러그인 SDK. dylib 이라 GPUI 가 한 벌만 들어간다
crates/corathing-app    본체 (실행 파일 corathing)
plugins/basics          기본 위젯 플러그인 (메모, 토글)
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
   - 토글을 누르면 바뀌는지, "없는 위젯" 카드가 보이는지
   - 트레이에 파란 원 아이콘이 생기고, 메뉴의 "끝내기"로 꺼지는지
   - 다른 창을 앞에 둔 채 Ctrl+Alt+C 를 누르면 Corathing 창이 앞으로 오는지
