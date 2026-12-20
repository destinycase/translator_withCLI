# v0.0.1 첫 빌드와 저장소 구조 정리

작성: 2026-12-20 07:28 (한국 시간)

## 한 것

1. 계획서(`docs_dev/proposal/plan-v0.0.1-2026-12-20-072849.md`)대로 egui 화면, 언어 인식, CLI 실행기, 전역 단축키·`Ctrl+C` 두 번을 만들었다.
2. 버전·문서 관리를 TL_UI와 같은 구조로 맞췄다: `VERSION`(원본), `AGENTS.md`·`MAINTAINING.md`·`CLAUDE.md`·`GEMINI.md`, `docs/`(가이드 둘, 용어 사전, 변경 이력), `docs_dev/`(`v<버전>/`, `stable/`, `proposal/`, `archive/`), `assets/update_notes.json`. git 저장소를 만들고 태그 `v0.0.1`을 붙였다.

## TL_UI와 다른 점

- 언어·빌드 도구가 달라서 시험은 `python tests/…` 대신 `cargo test`, 버전 일치는 `cargo test`의 시험으로 확인한다(`VERSION` ↔ `Cargo.toml`).
- 배포 묶음은 `pack` 도구가 아직 없어서, 규칙(`MAINTAINING.md`)에 묶음 이름과 넣을 파일만 정해 두었다.
- 업데이트 노트 파일은 `tools/` 대신 `assets/`에 두었다. 띄우는 화면은 아직 없다.
- 설정 파일은 저장소 안이 아니라 `%APPDATA%`에 있어서 `.gitignore`에 넣을 설정 파일이 없다.

## 확인

- `cargo build --release`: 성공.
- `cargo test`: 5개 통과(자리 채우기 3, 결과 정리 1, 버전 일치 1).
- 한 번 번역(`--once`), 지어낸 시험 문장으로 영어→한국어, 한국어→영어:
  - Claude(`claude-haiku-5-5`, low): 둘 다 맞게 번역.
  - Codex(`gpt-5.6-luna`, low): 둘 다 맞게 번역.
  - Antigravity(`gemini-4-neon-low`): 둘 다 맞게 번역. 계획서에 적었던 `gemini-3.8-flash-low`는 이 PC의 `agy models`에 없어 기본값을 바꿨다.
- 화면: 띄워서 한글 표시 확인. `Ctrl+Alt+T`로 클립보드 번역(영어 감지 → 한국어, 약 2.2초) 확인.

## 확인하지 못함

- `Ctrl+C` 두 번(다른 프로그램에 복사를 보내야 해서 시험하지 않음).
- 화면에서 직접 입력 후 자동 번역, 언어·CLI·모델 선택 바꾸기, ↻ 모델, 설정 창 저장(백그라운드 조작으로는 egui 화면을 누를 수 없었음).
