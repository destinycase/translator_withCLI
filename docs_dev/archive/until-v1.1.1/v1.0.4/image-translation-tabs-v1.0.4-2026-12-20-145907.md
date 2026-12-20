# v1.0.4 이미지 번역과 탭 화면

## 사용자 결정

- 그림 속 글은 CLI에 그림을 넘겨 읽는다(Windows OCR 대신).
- 결과는 읽은 원문과 번역을 나란히 보여 준다.

## CLI별 그림 넘기기 조사 (지어낸 표지판 그림 520×160, 두 줄)

| CLI | 방법 | 권한 | 결과 |
| --- | --- | --- | --- |
| Claude | `--input-format stream-json`, base64 그림 | `--tools ""` 그대로 | 됨, 3.4초 |
| Codex | `exec -i <파일>` | `-s read-only` 그대로 | 됨, 4.7~6.0초 |
| Antigravity | stream-json 그림 | — | "only text" 오류 |
| Antigravity | `read_file(폴더/**)` 허용 + 나머지 거부 규칙 | 폴더 밖 파일도 읽힘(시험용 가짜 파일) | 권한 원칙에 어긋나 쓰지 않음 |
| Antigravity | `read_file(*)` 거부 + 폴더 허용 | 거부가 이겨 그림도 못 읽음 | 안 됨 |

→ Claude·Codex만 지원한다. Antigravity를 고르면 이미지 탭에서 안내한다.

## 만든 것

- 탭: 글 번역 / 파일 번역 / 이미지 번역. 고른 탭은 다음 실행 때도 유지한다. 파일 번역은 창에서 탭으로 옮겼다.
- `src/picture.rs`: 그림 읽기(png, jpg, bmp, gif, webp), 클립보드 그림, 영역 잘라 PNG로(긴 변 2000px 이하).
- `runner::translate_image`: 설정의 `image_cmd`/`image_input`으로 CLI를 부르고, "원문 / --- / 번역"을 나눈다. 임시 그림·결과 파일은 끝나면 지운다.
- 설정 판 8: 비어 있는 기본 CLI(claude, codex)에만 `image_cmd`를 채운다.
- 화면: 그림 위를 끌면 영역(밖은 어둡게)을 고르고 바로 번역. 원문을 고쳐 글로 다시 번역할 수 있다.
- 끌어 놓기: 그림이면 이미지 탭, 문서면 파일 탭.
- 시험용 `--image <그림> [x,y,w,h]`.

## 확인

- `--image`: Claude 전체 3.4초, 영역(둘째 줄만) 2.6초 → 둘째 줄만 읽고 번역. Codex 4.7초. Antigravity는 안내 오류. 임시 그림 파일이 남지 않음.
- 화면(디버그, 임시 설정 폴더, Codex): 클립보드 그림 붙여넣기 → 그림 표시 → 둘째 줄을 끌어 고름 → 원문 "Please use the north entrance." / 번역 "북쪽 입구를 이용해 주세요."
- 파일 번역 탭·글 번역 탭 화면 확인.
- `cargo test` 25/25, 배포용 빌드 exe에 이 PC 경로 없음.

## 확인하지 못함

- 창에 그림 파일 끌어 놓기, "그림 고르기…" 대화 상자로 고르기(코드만).
- 화면에서 Claude로 이미지 번역(같은 실행기를 `--image`로 확인함).
- 큰 그림, 세로쓰기·손글씨 같은 어려운 글.
