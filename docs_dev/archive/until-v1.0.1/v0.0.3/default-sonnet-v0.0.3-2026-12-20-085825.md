# v0.0.3 Claude 기본 모델 sonnet

## 한 것

- 기본 설정의 Claude 모델을 `claude-sonnet-5-5`로 바꿨다(v0.0.2 시험에서 haiku의 번역이 어색했던 것이 계기).
- 설정 판 3: 파일의 판이 3보다 낮고 Claude 모델이 예전 기본값 `claude-haiku-5-5`이면 sonnet으로 바꾼다. 다른 모델을 고른 경우는 그대로. 고치기 전 파일은 `config.json.before-v3.bak`.

## 확인

- `cargo test` 8개 통과(판 3 옮기기, 기본 모델 시험 추가).
- 이 PC의 설정(판 1, haiku)에서 `--once`를 실행 → 판 3, `claude-sonnet-5-5`로 바뀌고 `.bak`이 생김. 지어낸 시험 문장 두 개가 sonnet으로 자연스럽게 번역됨(영→한, 한→영).

## 확인하지 못함 / 남은 일

- 릴리스 빌드: 사용자가 v0.0.2 실행 파일을 쓰는 중이라 `target\release\cli-translator.exe`를 덮어쓰지 못했다. 디버그 빌드와 시험은 성공. 사용자가 끝낸 뒤 `cargo build --release`가 필요하다.
- 실행 중인 v0.0.2는 예전 설정(haiku)을 메모리에 들고 있어서, 끝날 때나 설정을 바꿀 때 파일에 haiku를 다시 쓸 수 있다. 그 경우 새 버전으로 열어도 판이 이미 3이라 옮기지 않으므로, 화면에서 sonnet을 한 번 골라야 한다.
