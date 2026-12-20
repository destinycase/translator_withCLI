# v1.0.2 배포 exe에서 빌드 PC 경로 지우기

## 문제

GitHub 릴리스에 올린 v1.0.1 exe 안에 빌드한 PC의 경로가 들어 있었다. 사용자 폴더 아래 Cargo 저장소 경로와 프로젝트 폴더 경로로, 사용자 이름이 보인다. Rust가 오류 메시지용 소스 위치를 exe에 넣기 때문이다. 공개 저장소이므로 지우기로 했다. v1.0.1 기준판 문서와 묶음은 고정이라 1.0.2로 새로 만든다.

## 한 것

- `release-build.ps1` 추가: `RUSTFLAGS`의 `--remap-path-prefix`로 경로를 바꿔 쓴다.
  - 사용자 폴더 → `~`
  - rustup → `rustup`
  - Cargo 저장소 소스 → `crates`
  - 프로젝트 폴더 → `.`
  - 빌드한 뒤 exe에 사용자 이름, 사용자 폴더, 프로젝트 폴더, PC 이름이 있으면 실패한다.
  - 스크립트 안에는 이 PC의 경로를 적지 않는다(실행할 때 환경 변수에서 읽음).
- MAINTAINING.md의 배포 절차와 개발자 가이드에 이 스크립트를 쓰라고 적었다.

## 확인

- 새 exe를 따로 검색했다. 사용자 이름, PC 이름, 프로젝트 폴더 경로, 사용자 폴더 경로가 모두 0건이다. Cargo 저장소 경로는 `crates\…`로 바뀌었다.
- `cargo test` 16/16.
- `dist/CLI_Translator_v1.0.2.zip`: 24,035,929바이트, SHA-256 `582C33B41EECF9FF67168BD69103D5BD728CF34A635FB2A8A036D67BF511F653`.
  - 안의 파일: `cli-translator.exe`, `docs/user-guide.md`
  - 풀어 낸 exe가 빌드와 같다.
  - 창 제목 "CLI 번역기 v1.0.2".
  - 풀어 낸 exe로 Claude 번역 2.4초.
