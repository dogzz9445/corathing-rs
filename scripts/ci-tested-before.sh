#!/usr/bin/env bash
# main 에 들어온 커밋이 PR 에서 이미 CI 를 통과한 것과 똑같으면, 통과한 실행의 주소를 낸다. CI 가 같은 것을 또 돌리지 않으려고 쓴다.
#   scripts/ci-tested-before.sh <커밋>
# 하나라도 다르거나 알 수 없으면 아무것도 내지 않는다. 그러면 CI 가 모두 돈다.
# 필요: GITHUB_REPOSITORY, GH_TOKEN, 부모 커밋까지 받은 저장소.
set -uo pipefail
commit="$1"
# PR 을 합친 커밋이면 둘째 부모가 PR 의 마지막 커밋이다.
tested="$(git rev-parse -q --verify "$commit^2^{commit}")" || exit 0
[ "$(git rev-parse "$commit^{tree}")" = "$(git rev-parse "$tested^{tree}")" ] || exit 0
# 라이브러리나 컴파일러가 바뀌었으면 main 에서도 돌려서 다음 PR 들이 쓸 캐시를 만든다.
git diff --quiet "$commit^1" "$commit" -- Cargo.lock rust-toolchain.toml || exit 0
passed="$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?head_sha=$tested&event=pull_request&status=success&per_page=1" \
  --jq '.workflow_runs[0].html_url // empty')" || exit 0
case "$passed" in https://*) echo "$passed" ;; esac
