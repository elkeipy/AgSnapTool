# AGENTS.md

Windows x64 트레이 앱. 캡처 동작은 SnapDrag 0.4.0과 같고, 창은 Tauri다.

## 명령

관리자로 실행하지 않는다.

```powershell
cargo run --bin agsnaptool
cargo test
node scripts/smoke.mjs --build
```

배포 전에 `cargo test`, 스모크, `docs/TEST-SCENARIOS.md`의 수동 체크를 모두 한다. 버그를 고치면 스모크에 시나리오를 더한다.

버전은 `Cargo.toml`의 `version`이다. `CHANGELOG.md` 첫 `##` 번호와 같아야 한다.

## 맵

- `src/logic.rs` — 모디파이어, 클릭 시리즈, 경로, 갤러리 목록, DIB, HDROP
- `src/strings.rs` — 영어 중립, 한국어
- `src/win.rs` — 훅, 캡처, WIC, 클립보드
- `src/main.rs` — Tauri 창, 트레이, 알림
- `ui/` — 모아보기
- `tests/behavior.rs` — 순수 동작
- `scripts/smoke.mjs` — 격리 실행 + 갤러리 시나리오. 테스트 모드는 `AGSNAP_TEST`

## 경계

- 테스트 모드(`AGSNAP_TEST`)가 아니면 동작은 똑같아야 한다. 실제 캡처 폴더를 쓰는 테스트는 만들지 않는다.
- 훅 프로시저 안에서 캡처, UI Automation, 클립보드를 호출하지 않는다.
- 좌클릭은 down만 삼킨다. 우클릭은 down과 up을 삼킨다.
- 영역 드래그의 up은 훅에서 삼킨다. move는 커서가 움직이도록 통과시키고, 딤 창이 대상 앱으로 가지 않게 막는다.
- `CF_HDROP` + `PNG` + `CF_DIB`만 넣는다.
- 클립보드에 넣은 직후 PNG를 지우지 않는다.
- 창을 닫아도 캡처는 남는다. 종료는 트레이 메뉴다.
