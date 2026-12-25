# CLAUDE.md

이 저장소에서 작업하는 Claude(와 사람)를 위한 작업 방식이다. 앱이 무엇을 하고 어떻게 생겼는지는 [README.md](README.md), 할 일과 정할 것은 [docs/backlog.md](docs/backlog.md) 에 있다.

Corathing 은 윈도우용 위젯 대시보드이고, 여기는 Rust + GPUI 판이다. C# 판(`corathing-wpf`)은 그만뒀다. 동작을 참고할 때만 본다.

## 시작하기 전에

1. `docs/backlog.md` 를 읽는다. 하려는 일이 있는지, "정할 것" 에 막혀 있는지, "정한 것" 과 어긋나지 않는지 본다.
2. 최신 `main` 에서 새 브랜치를 만든다. 열린 PR 이 같은 파일을 고치고 있는지 본다.
3. 노트나 백로그에 적힌 문제는 지금 코드에서 다시 확인하고 고친다. 재현할 수 있으면 `main` 에서 먼저 재현한다.

## 할 일과 결정은 백로그에

- 새로 생긴 할 일, 고치지 못하고 남긴 문제, 새로 안 제약은 작업을 끝낼 때 같은 PR 에서 `docs/backlog.md` 에 적는다. 끝낸 항목은 `[x]` 로 바꾼다. 쓰는 규칙은 그 파일 맨 위에 있다.
- 저장소 주인이 골라야 하는 일은 혼자 정하지 않는다. "정할 것" 에 고를 수 있는 것과 추천을 적고 물어본다. 정해지면 "정한 것" 에 옮긴다.
- 주인이 정할 일: 화면이나 동작이 눈에 띄게 바뀌는 것, `workspace.json` 형식, 플러그인 규약, 기능을 넣고 빼는 것, 릴리스.
  되돌리기 쉬운 구현 세부는 정하고 진행한 뒤 무엇을 골랐는지 알린다.
- 규약이나 저장 형식처럼 여러 곳에 퍼지는 변경은 코드보다 설계안을 먼저 쓰고 확인받는다.

## 브랜치, PR, 합치기

- `main` 에 바로 커밋하지 않는다. 브랜치는 `fix/…`, `refactor/…`, `docs/…` 처럼 짓고 초안 PR 을 올린다.
- 커밋은 주제 하나에 하나. 리팩터링과 버그 수정은 섞지 않는다.
- 커밋 메시지와 PR 제목·본문은 영어로, 코드 주석·문서·화면 글자는 한국어로 쓴다.
- PR 본문은 `Before:` / `After:` 로 시작하고, 어떻게 바꿨는지, 무엇을 확인했고 무엇을 확인하지 못했는지 적는다.
  저장 파일 형식이나 플러그인 규약이 바뀌는지도 적는다.
- **`main` 에 합치는 것은 저장소 주인이 말했을 때만 한다.** 앞서 받은 허락은 그 PR 에만 해당한다.
  합치기 직전에 `main` 이 움직였는지 다시 보고, `main` 에 강제로 푸시하지 않는다.
- 합친 뒤 `main` 의 CI 가 통과하는지 확인하고 알린다. PR 에서 통과한 것과 내용이 똑같으면 `core-linux` 만 돌고 나머지 둘은 건너뛴다.

## 빌드와 확인

```bash
cargo build --workspace                          # 플러그인까지 모두
cargo test -p corathing-core -p corathing-runtime  # 가장 빠르다. 시스템 패키지가 필요 없다
cargo test --workspace                           # GPUI 를 링크하므로 README 의 리눅스 패키지가 필요하다
cargo run -p corathing-app -- --check-plugins    # 창 없이 플러그인만 불러 보기
cargo run -p corathing-app
scripts/screenshot.sh docs/screenshots           # 리눅스 가상 화면에서 화면 찍기
```

- CI(`.github/workflows/ci.yml`)는 PR 과 `main`·`poc/**` 푸시에서 돈다. 다른 브랜치는 PR 을 열어야 돈다.
  무료 시간이 한 달에 2,000분이고 한 번에 26분쯤 쓴다(윈도우는 두 배로 센다). 푸시를 모아서 한다.
  작업은 셋이다: `core-linux`, `screenshots-linux`(플러그인 테스트와 화면), `windows`(릴리스 빌드, 테스트, 플러그인 불러오기, 창 눌러 보기).
- **화면을 바꾸면 찍어서 본다.** README 에 실린 화면이 달라졌으면 `docs/screenshots` 도 새로 찍어 같은 PR 에 넣는다.
- 동작이 그대로여야 하는 변경은 `main` 과 화면, 저장된 `workspace.json` 을 비교한다. 시험할 때는 `CORATHING_HOME` 을 빈 폴더로 준다.
- 장치가 필요한 것은 `scripts/sim` 의 가짜 장치로 확인한다.
- 리눅스에서 확인할 수 없는 것(한글 조합, 트레이, 핫키, 관리자 확인 창, 화면 배율, 실제 장치)은 확인했다고 쓰지 않는다.
  백로그 "윈도우에서 직접 확인" 에 적고, 주인에게 CI 아티팩트 `corathing-stage0-windows` 로 봐 달라고 한다.
- `cargo fmt` 를 저장소 전체에 돌리지 않는다. 정해진 설정이 없어서 관계없는 줄까지 모두 바뀐다. 주변 코드의 모양을 따른다.

## 코드를 어디에 두나

- 화면과 상관없는 규칙(배치 계산, 값·글자 해석, id)은 `crates/corathing-core` 에 두고 거기서 테스트한다.
- 데이터소스를 돌리는 규칙(차례, 알람, 뒤에서 하는 일, 묻기, 다른 데이터소스의 값 받기)은 `crates/corathing-runtime`. 여기는 GPUI 를 쓰지 않고, 시각은 밖에서 받아 가짜 시계로 테스트한다.
  화면과 잇는 곳은 `corathing-sdk` 의 `engine.rs` 하나다.
- 플러그인이 쓰는 것은 `crates/corathing-sdk`, 창과 저장은 `crates/corathing-app`.
- 위젯과 데이터소스는 `plugins/basics/src/widgets/`, `sources/` 에 파일 하나씩 만들고 `lib.rs` 에 등록한다. 새 데이터소스는 `DataSourceFactory::source` 로 만든다(바로 끝나는 것은 `variables.rs`, 가끔 읽는 것은 `metric.rs`, 이어 두는 것은 `link/`, 다른 데이터소스의 값을 쓰는 것은 `calc.rs` 참고). 창 없이 돌려 보는 테스트는 `bench.rs` 로 쓴다. 겹치는 코드는 `common.rs` 로 모은다.
- 자세한 구조는 README "구조", 규약은 README "플러그인 규약".

## 이미 한 번 걸린 함정

- **운영체제 API 를 부르는 크레이트를 플러그인에서 직접 쓰지 않는다.** sysinfo, ureq, tungstenite, serialport, chrono 의 지역 시각은 SDK 의 `system`, `net`, `clock` 을 거친다.
  직접 부르면 리눅스에서는 되고 윈도우에서만 플러그인 DLL 이 열리지 않는다(os error 127). `windows` CI 가 통과해야 확인된 것이다.
- **SDK, core, runtime 을 고치면 플러그인도 다시 빌드한다.** ABI 줄에 소스 지문이 들어 있어서 `cargo run -p corathing-app` 만 하면 옛 플러그인이 거절된다. `cargo build --workspace` 를 먼저 한다.
- SDK 는 dylib 이고 `prefer-dynamic` 으로 링크한다. 실행 파일만 옮기면 안 돌아간다.
- `cargo test` 는 시험용 기능(`test-support`)을 켠 SDK 를 `target/debug` 에 덮어쓴다. 테스트한 뒤 앱을 켤 때는 실행 파일을 바로 부르지 말고 `cargo run` 이나 `cargo build --workspace` 를 거친다. 그러면 제 것으로 돌아온다.
- `gpui-kit` 과 rustc 는 버전을 고정해 뒀다. 올리는 것은 따로 PR 로 한다.
- 위젯·데이터소스의 key(`basics.memo`)와 데이터소스 id 는 저장 파일에 들어간다. key 는 바꾸지 않고, 지운 id 는 다시 쓰지 않는다.
- 설정은 `sources/common.rs` 의 `read_config` 로 읽는다. 통째로 읽다 실패하면 기본값으로 바꾸는 방식은 사용자의 설정을 모두 지웠다.
- 모르는 위젯이나 데이터소스는 건너뛰고 저장된 내용은 그대로 둔다. `workspace.json` 을 읽지 못하면 덮어쓰지 않는다.
- 플러그인 함수를 부르는 곳은 `corathing_sdk::guard` 로 감싼다.
- 바꾸는 일은 모두 액션(`set`, `toggle`, `add` …)으로 한다. 그래야 어떤 위젯이든 어떤 데이터소스에나 붙는다.

## 공개 저장소다

- 예제 데이터, 테스트, 화면 캡처, 문서, 커밋 메시지에 개인 정보, 실제 비밀번호·토큰·주소를 넣지 않는다. 예제는 "위젯 하나 추가해 보기" 처럼 누구에게나 맞는 글로 쓴다.
- 한 번 푸시한 것은 기록을 고쳐도 GitHub 에 남을 수 있다. 푸시하기 전에 본다.
- 다른 프로젝트의 코드를 가져올 때는 라이선스를 먼저 본다. GPL 코드는 가져오지 않는다.
