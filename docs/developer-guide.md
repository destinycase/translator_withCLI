# CLI 번역기 개발자 가이드

기준: **4차 안정 버전 v1.3.1** · 업데이트: 2026-12-23

이 문서는 개발 용어를 이해하지만 직접 코드를 작성하지는 않는 독자를 대상으로 합니다. 프로그램이 어떤 순서로 동작하고, 각 구성 요소가 무엇을 책임지며, 바꿀 때 무엇을 확인해야 하는지 설명합니다. 사용법은 [사용자 가이드](user-guide.md), 공통 이름은 [용어 사전](Glossary.md), 버전별 변경은 [변경 이력](history.md)에 있습니다. AI CLI가 따르는 규칙은 저장소 루트의 `AGENTS.md`와 `MAINTAINING.md`가 원본입니다.

## 목차

- [1. 전체 동작 흐름](#1-전체-동작-흐름)
- [2. 구성 요소와 책임](#2-구성-요소와-책임)
- [3. 저장소 폴더 구조](#3-저장소-폴더-구조)
- [4. 설정 파일](#4-설정-파일)
- [5. 빌드와 시험](#5-빌드와-시험)
- [6. 알려진 제약](#6-알려진-제약)
- [7. 해 보았지만 효과가 없었던 개선](#7-해-보았지만-효과가-없었던-개선)

## 1. 전체 동작 흐름

1. 사용자가 원문 칸에 쓰거나, `Ctrl+C` 두 번·트레이 메뉴·**붙여넣고 번역**으로 클립보드 글이 들어옵니다.
2. 자동 번역이면 입력이 멈춘 뒤(기본 0.7초) 시작합니다. 같은 글·언어·CLI·모델·추론 수준으로 이미 번역했으면 다시 부르지 않습니다.
3. 언어 인식이 원문 언어와 확신도를 구하고, 번역 언어를 정합니다(원문이 주 언어면 보조 언어, 아니면 주 언어).
4. 원문이 `chunk_chars`보다 길면 실행기가 조각으로 나눕니다(빈 줄 → 줄 → 문장 끝 → 글자 순으로 끊을 곳을 찾고, 조각을 이으면 원문과 같습니다). 조각마다 앞뒤 공백을 떼어 두었다가 번역 뒤에 다시 붙이므로 문단 사이의 빈 줄이 남습니다. 조각은 `chunk_parallel`개씩 동시에 번역하고, 두 번째 조각부터는 바로 앞 조각의 원문 끝부분(`chunk_context_chars`자, 줄이나 문장 시작부터 자름)을 `<prev_src>`로 요청문의 본문 앞에 넣습니다. `chunk_parallel`이 1이면 차례로 번역하며 앞 조각의 번역 끝부분도 `<prev_translation>`으로 넣어 용어·말투를 잇게 합니다. 끝난 조각은 `ChunkCache`(메모리에만, 200개까지)에 CLI·모델·추론 수준·언어·용어집·글을 열쇠로 기억해 두고 같은 조각은 다시 번역하지 않습니다. 다 된 번역을 **다시** 시키면 비웁니다. 조각이 실패하면 한 번 더 하고, 또 실패하면 새 조각을 시작하지 않고 하던 조각만 끝냅니다. 글이 나올 때마다 앞에서부터 이어진 데까지(`joined_so_far`)를 화면에 보냅니다. 실행기가 요청문을 만들고, 고른 CLI 묶음의 명령에서 자리를 채워 CLI를 실행합니다. 진행 중인 앞 번역이 있으면 그 프로세스 트리를 끊습니다.
5. CLI의 답(표준 출력 또는 `{last}` 파일)을 결과 정리 후 번역 칸에 보여 주고, 번역 기록에 남깁니다. 실패·시간 초과면 상태 줄에 이유를 보여 주고 기록하지 않습니다.

번역은 별도 스레드에서 돌고, 결과는 채널로 화면에 전해집니다. 번역마다 번호(`generation`)를 붙여, 늦게 도착한 앞 번역의 결과는 버립니다.

## 2. 구성 요소와 책임

| 구성 요소 | 책임 | 바꿀 때 확인할 것 |
| --- | --- | --- |
| 화면 (`src/app.rs`) | 창, 언어·CLI 선택, 자동 번역 대기, 긴 글 진행 표시, 옆 패널(용어집·기록·설정), 한글 글꼴(시스템의 맑은 고딕) 넣기 | 화면을 띄워 직접 입력·클립보드 번역·설정 저장 |
| 화면 모양 (`src/theme.rs`) | 색·여백·크기(밝은·어두운 테마), 테두리 칸 `pane`·`text_pane`, 칸의 머리 `header`, 중요한 단추 `primary`(화면마다 하나), 옆 패널 `side_panel`, 도는 표시 `spinner`(1초에 10번만 그린다. egui의 `Spinner`는 쉬지 않고 다시 그린다). 새 화면 요소도 이것을 써서 모양을 맞춘다 | 두 테마(설정의 테마)와 가장 작은 창에서 띄워 본다 |
| 설정 (`src/config.rs`) | 설정 파일 형식, 기본 CLI 묶음, 읽기·저장, 빠진 기본 CLI 채우기 | 기본값을 바꾸면 `CONFIG_VERSION`을 올리고, 기존 설정 파일이 그대로 열리는지 |
| 언어 인식 (`src/lang.rs`) | 지원 언어 목록, 자동 감지, 대상 언어 결정 | 언어를 더하면 `Cargo.toml`의 `lingua` 기능 목록도 더한다 |
| 실행기 (`src/runner.rs`) | 요청문, 자리 채우기, 프로세스 실행·취소·시간 제한, 결과 정리, 모델 목록 받기 | `cargo test`와 CLI 셋 모두 `--once`로 실제 번역 |
| 단축키 (`src/hotkey.rs`) | `Ctrl+C` 두 번 감지(키 상태를 15ms마다 살핀다. 훅을 걸지 않아 다른 프로그램의 `Ctrl+C`를 막지 않는다) | 다른 프로그램에서 두 번 눌러 번역되는지 |
| 용어집 (`src/glossary.rs`) | `원문 = 번역` 줄 읽기, 패널에서 고칠 목록과 저장할 글 사이 바꾸기, 요청문에 넣을 부분 만들기(합쳐 2,000자까지는 모두, 넘으면 글에 나오는 것만) | `cargo test`, 용어집을 넣은 `--once` |
| 용어집 CSV (`src/glossary_csv.rs`) | 내보내기(BOM 있는 UTF-8), 가져오기: 인코딩(UTF-8·UTF-16·Windows 기본 코드 페이지)과 구분 글자(쉼표·탭·`;`) 알아내기, 줄마다 검사해 걸러내기, 지금 용어집과 견주기·합치기 | `cargo test`, 화면에서 가져오기 |
| 띄워 두기 (`src/session.rs`) | 미리 띄워 둔 CLI 하나(Claude, Codex, Antigravity), 나오는 대로 받기, 미리 띄우기·새로 띄우기·끝내기 | `TRANSLATOR_DEBUG=1`로 `--once` |
| 하나만 실행 (`src/single.rs`) | 이름 붙은 뮤텍스·이벤트로 둘째 실행을 막고 첫 창을 부름 | 두 번 실행 |
| 파일 번역 탭 (`src/app/files.rs`) | 파일 목록, 읽기와 번역을 한 번에 하나씩 차례로 시작하기(`file_pump`), 저장할 곳과 이름. 번역하는 동안 다음 파일을 미리 읽는다 | `cargo test`(차례·중복·다시 하기), 여러 파일을 넣고 번역 중에 더 넣기·중지 |
| 파일 번역 (`src/doc.rs`) | docx·pptx·pdf에서 번역할 문단 꺼내기, 번역한 글로 새 파일 쓰기, 기본 저장 경로. 병렬 번역은 `runner::translate_segments` | `cargo test`(docx·pptx 왕복, PDF 문단 잇기), `--file` |
| 이미지 번역의 그림 (`src/picture.rs`) | 그림 파일·클립보드 그림 읽기, 고른 영역을 잘라 줄이기, PNG 만들기. CLI를 부르는 것은 `runner::translate_image` | `cargo test`, Claude와 Codex로 `--image` |
| 자동 실행 (`src/autostart.rs`) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`의 `translator_withCLI` 값 쓰기·지우기. 값은 `"<exe>" --hidden`. 시작할 때 적힌 exe가 없어졌을 때만 지금 exe로 고친다 | 설정 패널에서 켜고 끄기, `--hidden` 실행 |
| 트레이 (`src/tray.rs`) | 트레이 아이콘(`assets/icon/icon-32.rgba`)과 메뉴. 메뉴·아이콘 이벤트는 화면 스레드 밖에서 오므로 창은 Win32로 바로 띄우고 신호를 보낸다. **끝내기**는 신호를 보내 화면 스레드가 정상으로 끝내게 하고(숨은 창은 `window::wake`로 깨운다), 1.5초 안에 끝나지 않으면 프로세스를 끝낸다(정상 끝내기가 시작됐으면 5초 더 기다린다) | 트레이 메뉴 넷과 아이콘 누르기 |
| 창 다루기 (`src/window.rs`) | 창 핸들을 나눠 갖고 Win32로 보이기·숨기기. 숨긴 창은 egui가 다시 그리지 않으므로 egui 명령 대신 이것을 쓴다. 다시 그리기도 egui를 바로 부르지 않고 `wake`(다른 스레드에서 깨우기)와 `repaint_after`(잠시 뒤)로 한다. 숨은 창에 예약하면 eframe이 쉬지 않고 돈다 | 숨긴 뒤 `Ctrl+C` 두 번·트레이로 다시 나오는지, 트레이에 숨긴 채 CPU가 0%에 가까운지(eframe을 올렸을 때도) |
| 기록 (`src/history.rs`) | `history.jsonl` 읽기·쓰기, 종류 `kind`(없으면 글 번역. 파일은 경로만, 이미지는 읽은 원문과 번역만 남긴다), 같은 글의 마지막 기록 바꾸기, 남길 수 넘으면 오래된 것 지우기, 시작할 때 `history_days`일보다 오래된 것 지우기(시각을 읽지 못한 기록은 남김). 쓸 때는 `.part`에 쓴 뒤 바꿔 넣는다. 읽지 못하면(잠김, UTF-8 아님) 그 실행 동안 쓰지 않고(`read_only`), 읽지 못한 줄이 있으면 `history.jsonl.broken-<시각>.bak` 사본을 남긴 뒤 계속한다 | `cargo test`, 기록 패널 |
| 진입점 (`src/main.rs`) | 창 띄우기(창 상태 저장 켜기: `persist_window`, `persistence_path` = `window.ron`), 한 번 번역(`--once`), 버전 일치 시험 | |
| PDF 변환 (`src/pdf_word.rs`, `src/pdf_to_docx.ps1`) | 숨은 Word로 PDF를 docx로 바꾸기, 시간 제한, 멈춘 Word 끄기 | PDF를 `--file`로 번역해 Word에서 열어 본다. 끝난 뒤 `WINWORD`·`PDFREFLOW`가 남지 않는지 본다 |
| 문단 안 서식 지키기 (`src/rich.rs`) | 문단을 글과 서식 표시로 바꾸고, 번역문의 표시 자리에 서식을 되돌린다 | `cargo test`, 서식이 섞인 문서를 `--file`로 번역해 Word·PowerPoint에서 열어 본다 |
| 아이콘 (`assets/icon/`) | 원본 `icon.svg`(16칸 좌표), 만드는 스크립트 `make_icon.py`(Pillow, 맑은 고딕 굵게, 8배로 그려 줄임). 만든 것: `app.ico`(16~256px, `build.rs`가 `winresource`로 실행 파일에 넣음), `icon-64.rgba`(창), `icon-32.rgba`(트레이), 확인용 PNG. 모양을 바꾸면 스크립트를 고쳐 다시 실행하고 만든 파일도 함께 커밋한다 | 실행 파일·창·트레이에 보이는지 |
| 업데이트 노트 (`assets/update_notes.json`, `src/notes.rs`) | 안정 버전 단위의 사용자용 변경 요약과 그 팝업. 지금 버전보다 높은 줄의 노트는 "지금 버전" 탭으로 보인다. 셋째 탭부터는 "이전 버전" 하나로 모은다(`tabs`) | `cargo test`(버전 순서, 쉬운 말, 길이), 설정에서 열어 본다 |

### CLI별 실행 방법(기본값)

| CLI | 요청문 전달 | 결과 읽기 | 권한 | 추론 수준 |
| --- | --- | --- | --- | --- |
| Claude(기본 모델 `claude-sonnet-5-5`, 추론 low) | 표준 입력 | 표준 출력(`--output-format text`) | `--tools ""`(도구 없음), `--strict-mcp-config`, `--no-session-persistence` | `--effort` |
| Codex | 표준 입력(`-`) | `-o {last}` 파일 | `-s read-only`, `--ephemeral` | `-c model_reasoning_effort="…"`, 모델별 값(`efforts_by_model`) |
| Antigravity | 인자 `-p={prompt}` | 표준 출력(`--output-format text`) | `--settings`의 거부 규칙(`AGY_DENY`: 명령 실행, 파일 읽고 쓰기, MCP, 웹) | 모델 이름에 포함(따로 주면 실패) |

Windows에서 npm으로 설치한 `claude`는 `claude.cmd`이므로 실행기는 `which`로 실제 파일을 찾아 실행합니다. `.cmd`에는 줄바꿈이 든 인자를 넘길 수 없어서 Claude는 반드시 표준 입력으로 요청문을 줍니다. 모든 CLI는 콘솔 창 없이(`CREATE_NO_WINDOW`) 빈 임시 폴더에서 실행합니다.

## 3. 저장소 폴더 구조

| 경로 | 내용 | git |
| --- | --- | --- |
| `src/` | 프로그램 코드(위 구성 요소) | 포함 |
| `assets/` | 프로그램 자료(업데이트 노트, 아이콘 `icon/`) | 포함 |
| `build.rs` | 실행 파일에 아이콘과 파일 정보(제품 이름)를 넣음 | 포함 |
| `release-build.ps1` | 배포용 릴리스 빌드(exe에서 빌드한 PC의 경로 지우기) | 포함 |
| `docs/` | 프로젝트 문서(가이드, 용어 사전, 변경 이력, 기준판 문서) | 포함 |
| `docs_dev/` | 내부 보고서: `v<버전>/`, `stable/`, `proposal/`(계획서 포함), `archive/` | 포함 |
| `AGENTS.md`, `CLAUDE.md`, `GEMINI.md` | AI CLI가 따르는 규칙. 뒤의 둘은 `AGENTS.md`를 가리키기만 합니다 | 포함 |
| `MAINTAINING.md` | 프로그램을 고치고 관리할 때의 규칙(버전과 문서 관리) | 포함 |
| `VERSION` | 버전 한 줄(원본) | 포함 |
| `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml` | 빌드 설정, 고정한 의존성, 설치된 Rust에 맞는 의존성 버전 고르기 | 포함 |
| `README.md` | 프로젝트 소개와 문서 안내 | 포함 |
| `.gitignore`, `.gitattributes` | 저장소에 넣지 않을 것, 줄바꿈 고정 | 포함 |
| `target/` | 빌드 결과 | 제외 |
| `dist/` | 배포 묶음 | 제외 |
| `work/` | 확인용 임시 묶음 등. 지워도 됩니다 | 제외 |

## 4. 설정 파일

위치: `%APPDATA%\translator_withCLI\config\config.json`. 없으면 기본값으로 만듭니다. 시작할 때 기본 CLI(같은 `id`)가 빠져 있으면 그것만 더하고, 사용자가 바꾼 값과 더한 CLI는 그대로 둡니다.

| 항목 | 뜻 |
| --- | --- |
| `config_version` | 설정 판 번호. 기본값에 항목을 더하거나 바꾸면 올립니다. 파일의 번호가 낮으면 프로그램이 `Config::migrate`의 단계대로 고치고, 고치기 전의 파일을 `config.json.before-v<번호>.bak`으로 남긴 뒤 다시 씁니다. 판 3: Claude 모델이 예전 기본값 `claude-haiku-5-5`이면 `claude-sonnet-5-5`로. 판 4: `hotkey` 항목을 없앰(읽을 때 무시, 다시 쓸 때 빠짐), `chunk_chars`를 더함. 판 5: `chunk_context_chars`를 더함. 판 6: 예전 기본 agy 명령이면 `session_cmd`를 채움. 판 7: 예전 기본 agy 명령·`session_cmd`에 `--settings AGY_DENY`(도구 거부 규칙)를 더함. 판 8: 비어 있는 claude·codex의 `image_cmd`를 채움. 판 9: 예전 기본 claude 명령이면 `session_cmd`·`session_format`을 채움. 판 10: 예전 기본 codex 명령이면 같은 두 항목을 채움. 판 11: 예전 기본 claude 명령이면 `models_cmd`·`models_format`을 채움. 판 12: `file_out_custom`을 더함(`file_out_dir`이 있으면 참). 설정 파일이 **없을 때만** 처음 실행으로 보고 기본값을 저장합니다. 읽지 못하거나(잠김, UTF-8 아님) 형식이 틀리면 원본은 그대로 두고 `config.json.broken-<시각>.bak` 사본을 남긴 뒤, 기본값으로 시작하되 그 실행 동안 저장을 막고(`SAVE_BLOCKED`) 화면에 알립니다. 저장은 `.part`에 쓴 뒤 바꿔 넣습니다 |
| `active_runner` | 고른 CLI의 `id` |
| `close_to_tray` | 창을 닫으면 트레이로 숨김 |
| `history_max` | 남길 번역 기록 수(0이면 남기지 않음) |
| `history_days` | 기록 남길 날수, 기본 30(0이면 날짜로 지우지 않음). 없는 설정 파일에는 기본값이 들어가므로 판 번호를 올리지 않았다 |
| `primary_lang`, `secondary_lang` | 주 언어, 보조 언어(언어 코드) |
| `chunk_chars` | 긴 글 나누기 기준 글자 수(기본 2000, 0이면 나누지 않음) |
| `chunk_context_chars` | 다음 조각에 함께 보낼 앞 조각 끝부분의 길이(원문·번역 각각, 기본 500, 0이면 보내지 않음) |
| `chunk_parallel` | 긴 글에서 동시에 번역할 조각 수(기본 3, 1~8. 1이면 차례로) |
| `glossary` | 용어집. 한 줄에 하나씩 `원문 = 번역`. 기본은 빈 글이라 판 번호를 올리지 않았다 |
| `theme` | 테마. `system`(기본), `light`, `dark`. 모르는 값이면 `system`처럼 다룬다 |
| `file_parallel` | 한 파일 안에서 동시에 번역할 문단 묶음 수(기본 3, 1~8). 화면 이름은 "한 파일을 나눠 동시에 번역할 수" |
| `file_out_custom`, `file_out_dir` | 파일 번역 결과를 저장할 곳(파일 번역 탭에서 고름). 앞의 것이 거짓이면 원본 파일과 같은 폴더, 참이면 `file_out_dir`. 참인데 폴더가 비어 있으면 번역을 시작하지 않는다(`Config::file_dir`) |
| `double_copy`, `double_copy_ms` | `Ctrl+C` 두 번 사용과 간격 |
| `auto_translate`, `debounce_ms` | 자동 번역과 기다리는 시간 |
| `timeout_secs` | 번역 한 번의 시간 제한 |
| `runners` | CLI 묶음 목록(아래) |

`runners`의 한 묶음은 TL_UI의 `tlui.config.json`과 같은 구조입니다.

| 항목 | 뜻 |
| --- | --- |
| `id`, `name` | 내부 이름과 화면 이름 |
| `cmd` | 실행 명령. `{model_args}`, `{effort_args}`, `{prompt}`, `{last}` 자리 |
| `stdin` | 요청문을 표준 입력으로(참) / `{prompt}` 자리로(거짓) |
| `output` | 결과를 읽을 곳: `stdout` 또는 `last`(`{last}` 파일). TL_UI에 없는 항목 |
| `model`, `model_args`, `models` | 고른 모델, 끼워 넣을 옵션, 목록. 모델이 비면 옵션을 통째로 빼고 CLI 기본 모델을 씁니다 |
| `models_cmd`, `models_format` | 모델 목록을 받는 명령과 그 출력 형식(`lines`, `codex_json`, `claude_json`). `claude_json`은 Claude에 시작 요청만 보내고 그 답에서 모델과 추론 수준을 읽는다(번역할 글은 보내지 않는다). `models_format`은 TL_UI에 없는 항목 |
| `effort`, `effort_args`, `efforts`, `efforts_by_model` | 추론 수준. 고른 값, 옵션, 고를 수 있는 값, 모델별 값. 고를 값이 없으면(Antigravity) 옵션을 뺍니다 |
| `env` | 실행할 때 더할 환경 변수 |
| `note` | 사람이 읽는 메모 |
| `session_cmd` | 띄워 두기 명령(stream-json). 비어 있으면 번역마다 `cmd`를 새로 실행. 기본은 세 CLI 모두 |
| `session_format` | 띄워 두기의 주고받는 형식. `claude`면 한 번 쓰고 새로 띄우며 나오는 대로 받음, `codex`면 `codex app-server`와 JSON-RPC로 주고받으며 한 번 쓰고 새로 띄움, 비면 Antigravity 형식 |
| `image_cmd`, `image_input` | 이미지 번역 명령과 그림을 넘기는 방법(`stream_json`은 표준 입력, `arg`는 `{image}` 자리의 임시 파일). 비면 그 CLI로는 이미지를 번역하지 않음 |

### 창 상태 저장

eframe의 저장 기능(`persistence`)으로 창 위치·크기, egui 메모리(옆 패널 너비), 열어 둔 옆 패널 `side`를 `window.ron`에 남깁니다. eframe은 **화면을 그릴 때만** 자동 저장(5초마다, `auto_save_interval`)을 하므로, 창을 옮기거나 크기를 바꾼 뒤, 또는 마우스를 놓은 뒤에는 5.5초 뒤에 한 번 더 그리게 해서 저장을 놓치지 않게 합니다. 정상으로 끝날 때도 저장합니다. `persistence_path`는 폴더가 아닌 **파일** 경로여야 합니다.

### 설치된 CLI 찾기

`Runner::installed()`는 실행 명령의 첫 단어를 PATH에서 찾습니다(`which`). 화면은 시작할 때 모든 CLI를 찾고, CLI를 고를 때 그 CLI를 다시 찾습니다. 찾지 못한 CLI는 목록에 붉게, 고르면 모델·추론 대신 안내 문구를 보이고 미리 띄우기도 하지 않습니다. 설정 파일이 없을 때(처음 실행)만 `Config::pick_first_runner`가 `FIRST_RUNNER_ORDER`(codex, claude, agy) 순서로 설치된 것을 고릅니다. 하나도 없으면 기본값(Claude)을 둡니다. 로그인 여부는 확인하지 않습니다.

### 하나만 실행 (`src/single.rs`)

시작할 때 이름 붙은 뮤텍스 `Local\translator_withCLI.single`을 만듭니다. 이미 있으면 이름 붙은 이벤트 `Local\translator_withCLI.show`를 켜고 끝납니다. 그 전에 `AllowSetForegroundWindow`로 먼저 뜬 프로그램이 창을 앞으로 가져올 수 있게 허락합니다. 먼저 뜬 프로그램은 이 이벤트를 기다리는 스레드가 `window::show()`로 창을 보이고 다시 그리게 합니다. `--once`는 막지 않습니다. 디버그·릴리스 빌드도 같은 이름을 쓰므로 함께 뜨지 않습니다.

### 띄워 두고 번역 (`src/session.rs`)

**Claude**(`session_format` = `claude`): 보통 명령과 같은 권한(`--tools ""`)에 `--input-format stream-json --include-partial-messages`를 더해 미리 띄워 둡니다. 번역할 때 `{"type":"user",...}` 한 줄을 보내고, `text_delta`를 이어 붙여 나오는 대로 화면에 넘기고, `result` 줄의 글을 결과로 씁니다. 한 번 쓰면 끝내고(취소·실패 포함) 바로 새로 띄우므로 대화가 쌓이지 않습니다. 긴 글을 동시에 번역하면 첫 조각이 띄워 둔 것을 쓰고 나머지는 그때 새로 띄웁니다.

**Codex**(`session_format` = `codex`): `codex exec`는 답이 끝나야 글을 주므로 `codex app-server`를 씁니다. 띄울 때 `initialize`와 `thread/start`(보통 명령과 같게 `sandbox: read-only`, `ephemeral`, 승인은 `never`)까지 보내 두고, 번역할 때 `turn/start`로 글을 보냅니다. `item/agentMessage/delta`를 이어 붙여 보이고 마지막 `agentMessage`를 결과로 씁니다. 모델·추론 수준은 명령이 아니라 메시지로 줍니다. 15초 안에 대화가 열리지 않으면 보통 방식으로 넘어갑니다. app-server 여럿이 함께 보내면 서버가 429로 거절해 25초 넘게 기다렸다 다시 하므로, 긴 글을 동시에 번역할 때는 첫 조각만 이 방식으로 하고 나머지는 `codex exec`로 합니다(`one_at_a_time`).

**Antigravity**: 나오는 글은 `step_update` 줄의 `text_delta`로 받습니다. CLI 설정에 `session_cmd`가 있으면 그 명령을 한 번 띄워 두고, 번역마다 표준 입력으로 `{"event":"user","message":{"content":"<요청문>"}}` 한 줄을 보낸 뒤 `{"event":"result",...}` 줄의 `response`를 결과로 씁니다. agy는 실행마다 로그인 확인·모델 목록 받기에 약 4초를 쓰므로 이것을 없애려는 것입니다.

- 미리 띄우기: 화면이 1초에 한 번, 고른 CLI에 맞는 것이 없으면 띄웁니다. 번역 중(`BUSY`)에는 띄우지 않습니다. 모델을 바꾸면 명령이 달라지므로 새로 띄웁니다.
- 도구 막기: `--settings AGY_DENY`의 거부 규칙(`command(*)`, `write_file(*)`, `read_file(*)`, `mcp(*)`, `read_url(*)`, `execute_url(*)`, `download_url(*)`). 이번 실행에만 적용되고 agy 설정 파일에 저장되지 않습니다. 시험: 이 규칙으로 파일 만들기·셸 명령·파일 읽기가 모두 거부되고 번역은 됩니다.
- 실패 쉬기: 띄운 지 30초 안에 끝났거나 띄우지 못한 명령은 60초(`RETRY_AFTER`) 동안 다시 띄우지 않습니다. 창이 숨어 있을 때는 10분(`RETRY_AFTER_HIDDEN`)입니다.
- 숨은 창: 숨으면 화면이 거의 그려지지 않으므로, 따로 도는 스레드(`keep_warm`)가 10초마다 보고 오래 쉰 것을 새로 띄웁니다. 시험할 때는 `TRANSLATOR_IDLE_SECS`로 쉬는 시간을 줄입니다.
- 사용 한도: CLI의 오류 글에 한도 문구가 있으면(`runner::says_limit`) 보통 방식으로도, 조각 단위로도 다시 하지 않고 바로 알립니다. 잠깐 뒤 풀리는 429 거절은 한도로 보지 않습니다. 중지(`taskkill`)는 다른 스레드에서 합니다. 번역기가 끝날 때는 그것을 기다리지 못하므로, CLI를 실행할 때마다 `session::Job`에 넣어 함께 꺼지게 합니다.
- 다시 하기: 시간 초과·취소는 보통 방식으로 다시 하지 않습니다. 보내기 전에 앞 번역 뒤에 남은 줄을 비웁니다.
- 새로 띄우기: 10번 번역(`MAX_TURNS`), 마지막 입력 토큰 4만(`MAX_INPUT_TOKENS`), 20분 쉼(`MAX_IDLE`, Codex는 10분 `MAX_IDLE_CODEX`. 19분 쉰 뒤 답이 오지 않은 적이 있다). 한 대화에 번역이 쌓이면 말투가 굳고 보내는 양이 늘기 때문입니다. 요청문 앞에는 "앞 메시지와 상관없다"는 한 줄(`SESSION_NOTE`)을 붙입니다.
- 실패하면(취소 제외) 보통 방식(`cmd`)으로 한 번 더 합니다. 취소하면 띄워 둔 것을 끝냅니다.
- 끝낼 때 `session::shutdown()`. 갑자기 끝나도 남지 않게 Windows 작업 묶음(Job, 닫히면 안의 프로세스를 끝냄)에 넣습니다.
- 설정 판 6에서 예전 기본 agy 명령을 그대로 쓰던 경우에만 `session_cmd`를 채웁니다. 비우면 예전 방식으로 돌아갑니다.

### 이미지 번역 (`src/picture.rs`, `runner::translate_image`)

- 그림을 RGBA로 읽고(`image` 크레이트, 클립보드는 `arboard`), 고른 영역을 잘라 긴 변 2000px 이하 PNG로 만든다.
- 설정 `runners[].image_cmd`(판 8에서 추가)로 CLI를 부른다. `image_input`이 `stream_json`이면 표준 입력에 base64 그림을 넣고(Claude, `--tools ""` 그대로), `arg`면 임시 PNG 경로를 `{image}`에 넣는다(Codex `-i`, `-s read-only`). 임시 파일은 끝나면 지운다.
- 답은 "원문 / `---` / 번역"으로 받아 나눈다(`split_image_answer`).
- Antigravity는 비워 둔다: stream-json이 글만 받고, 파일 읽기를 폴더 하나로만 허용하는 규칙(allow)은 다른 파일 읽기를 막지 못했다(시험 확인). 모두 막으면 그림도 못 읽는다.
- 시험용: `cli-translator --image <그림> [x,y,w,h]`.

### 파일 번역 (`src/doc.rs`)

- 읽기: docx는 `word/document.xml`, 머리글·바닥글, 각주·미주, pptx는 슬라이드(번호 순)와 슬라이드 노트의 XML에서 문단(`w:p`/`a:p`)마다 글 조각(`w:t`/`a:t`)을 찾아 이어 붙인 것을 한 문단으로 봅니다. 글자가 없는(숫자·기호뿐) 문단은 번역하지 않습니다. 글상자처럼 문단 안의 문단은 따로 셉니다.
- 쓰기: 원본 zip을 그대로 복사하면서(그 밖의 파일은 압축된 채 복사) 고친 XML만 다시 씁니다. 문단 안쪽은 `rich.rs`가 새로 만듭니다. `.part`에 다 쓴 뒤 바꿔 넣으므로 실패·취소하면 결과 파일이 생기지 않습니다.
- 문단 안 서식(`src/rich.rs`): 문단에서 가장 많이 쓴 모양은 그냥 글로, 다른 모양과 링크는 `<g1>…</g1>`로, 탭·줄바꿈·각주 번호·쪽 번호는 `<x1/>`로 보냅니다. 맞춤법 언어처럼 눈에 띄지 않는 차이로는 나누지 않고, 문단 앞뒤에 붙은 것은 보내지 않고 제자리에 둡니다. 표시의 짝이 어긋난 번역은 모두 기본 모양으로 넣고, 빠뜨린 `<x…/>`는 문단 끝에 붙여 각주 등이 사라지지 않게 합니다. 표시가 40개를 넘거나 다룰 수 없는 구조(콘텐츠 컨트롤 등)의 문단은 첫 글 조각에 번역을 모두 넣습니다.
- PDF 변환(`src/pdf_word.rs`): 창 없는 PowerShell에 `pdf_to_docx.ps1`을 넘겨 Word를 따로 띄우고, PDF를 docx로 저장한 것을 메모리로 읽어 docx와 같은 방법으로 번역합니다. PDF는 임시 폴더의 고유한 이름의 사본으로 엽니다(Word는 전에 열다 실패한 파일 이름을 기억해 확인 창을 띄우고 멈춘다). 변환 부품 `PDFREFLOW.EXE`가 멈춘 채 남으면 다음 변환까지 막히므로, 3분이 넘으면 여기서 띄운 Word와 그 뒤에 뜬 `PDFREFLOW`를 끕니다. 깨진 PDF는 Word가 파일 내용을 글로 여니 `%PDF-`로 시작하는 결과를 거릅니다.
- 링크 안의 조각을 다시 만들 때 이어진 같은 링크는 하나로 둡니다(`join_links`). 나누면 안의 쪽 번호 필드가 링크 경계에 걸쳐 Word가 파일을 열지 못합니다. 이 구조를 고치면 결과를 꼭 Word에서 열어 보세요. XML이 올바른 것만으로는 모릅니다.
- Word로 바꾸지 못한 PDF: `pdf-extract`로 쪽마다 글을 꺼내 빈 줄로 문단을 나누고, 줄 끝에서 나눈 낱말과 소문자로 이어지는 줄을 붙입니다. 결과는 최소한의 docx(문단, 쪽 나눔)로 씁니다.
- 원본이 바뀐 때: `Doc`이 읽은 때의 고친 시각과 크기를 기억합니다. 번역을 시작할 때 다르면(`is_stale`) 다시 읽습니다. 번역하는 동안에는 시작할 때 읽어 둔 원본으로 결과를 만들어 글과 그림의 짝이 맞습니다.
- 병렬 번역(`runner::translate_segments`): 문단을 `chunk_chars`자(300~6000) 또는 40개까지 묶고, 묶음을 `⟦번호⟧ 문단` 줄로 만들어 "번호를 그대로 두고 문단마다 번역하라"는 요청문으로 보냅니다(`Request::segmented`). 답을 번호로 나눠 개수가 맞지 않으면 그 묶음만 문단 하나씩 다시 번역합니다. 일꾼 `file_parallel`개가 묶음 대기열에서 꺼내 처리하고, 요청이 실패하면 한 번 더 하고(사용 한도는 빼고), 또 실패하면 나머지를 끊습니다. 띄워 두기는 CLI 하나뿐이라 파일 번역에서는 쓰지 않습니다(매번 새로 실행).
- 시험(120문단 docx, Codex): 동시 1개 127.8초 → 3개 43.9초. Claude 3개 18.6초, Antigravity 3개 44.8초. 세 CLI 모두 번호가 맞아 다시 번역한 묶음이 없었습니다.

## 5. 빌드와 시험

- 빌드: `cargo build --release` → `target\release\cli-translator.exe`. 릴리스 빌드는 콘솔 창이 없습니다. 배포용은 `release-build.ps1`로 빌드해 exe에 빌드한 PC의 경로가 남지 않게 합니다.
- 시험: `cargo test`. 긴 글 나누기(이어 붙이면 원문과 같음, 조각 길이, 문단 경계, 0이면 나누지 않음), 조각 번호와 앞 조각 문맥이 든 요청문, 문맥 끝부분 자르기, 번역 기록(더하기·바꾸기·넘침·다시 읽기·지우기, 임시 폴더에서), 자리 채우기, Antigravity의 추론 수준 빼기, Codex의 모델별 추론 수준 맞추기, 결과 정리, 끝난 조각 다시 쓰기와 다시 하기, 사용 한도 알아보기, 세 CLI의 띄워 두기 답 읽기, 용어집과 CSV, 문서 읽고 쓰기와 문단 안 서식, 그림 자르기, 설정 판 올리기, 업데이트 노트(순서·쉬운 말), `VERSION`과 `Cargo.toml`의 버전 일치를 봅니다. AI CLI는 부르지 않습니다.
- 실제 번역: 디버그 빌드로 `TRANSLATOR_CONFIG_DIR=<임시 폴더>`(실제 설정·기록·창 상태 대신 그 폴더를 씀), `TRANSLATOR_DEBUG=1`(띄워 두기로 했는지, 입력 토큰), `TRANSLATOR_RUNNER=<id>`(CLI), `TRANSLATOR_CHUNK=<글자 수>`(긴 글 나누기), `TRANSLATOR_CONTEXT=<글자 수>`(조각 사이 문맥), `TRANSLATOR_PARALLEL=<수>`(긴 글 동시 번역) 환경 변수와 `--once "<글>"`(여러 문장을 `|`로 나누면 차례로 번역하고 하나마다 걸린 시간을 적음)을 주면 그 CLI로 번역해 출력합니다. `--file <문서> [결과 경로]`는 그 문서를 파일 번역해 결과 경로를 출력합니다(언어는 자동, 동시 실행 수는 설정). 설정 판이 낮으면 읽으면서 올려 저장하므로, 실제 설정을 건드리지 않으려면 `TRANSLATOR_CONFIG_DIR`을 함께 씁니다.
- 설치된 Rust가 1.93이어서 egui는 0.33을 씁니다(0.38은 1.95 이상 필요). `.cargo/config.toml`의 설정으로 다른 의존성도 이 Rust에 맞는 버전을 고릅니다.

## 6. 알려진 제약

- 번역 기록은 쓸 때마다 파일 전체를 다시 씁니다. 수천 개를 넘기면 느려질 수 있습니다.
- 트레이로 숨긴 동안에는 할 일이 생겼을 때(번역이 끝남 등)만 화면을 한 번 그립니다. `Ctrl+C` 두 번·트레이 처리기는 창을 먼저 띄운 뒤 신호를 보냅니다.
- 파일 번역: 문단 안 서식의 자리는 AI가 정하므로 옆 낱말에 붙거나 빠질 수 있습니다(시험에서 Codex가 색 한 곳을 굵게로 바꿔 붙임). 콘텐츠 컨트롤이 든 문단은 첫 모양으로 통일됩니다. PDF는 Word가 바꿔 준 모양까지만 남고, Word 없이는 글만 남습니다. 차트·SmartArt·도형 안 WordArt의 글은 번역하지 않습니다. 옛 형식(.doc, .ppt)은 받지 않습니다.
- 긴 글을 동시에 번역하면 앞 조각의 번역을 참고하지 못해 조각마다 용어·말투가 조금 다를 수 있습니다. 차례로 번역해도 앞 조각의 끝부분만 넘기므로, 훨씬 앞에서 정한 용어는 이어지지 않을 수 있습니다.
- Codex는 짧은 동안 요청이 몰리면 서버가 429로 거절해 가끔 한 조각이 30~50초 늦습니다. `codex exec`만 쓰던 때도 같았습니다.
- 사용 한도 문구는 CLI마다 다르고 업데이트로 바뀔 수 있습니다. 모르는 문구면 보통 실패로 보고 한 번 더 합니다.
- `codex app-server`의 주고받는 형식은 Codex가 업데이트되면 바뀔 수 있습니다. 맞지 않으면 보통 방식으로 넘어갑니다.
- 긴 글을 고쳐 나누는 자리가 밀리면 뒤 조각도 다시 번역합니다.
- 실행 파일이 약 46MB입니다(언어 인식 모델 포함).

## 7. 해 보았지만 효과가 없었던 개선

적을 때는 기대 / 한 것 / 확인 / 왜 / 교훈 순서로 적습니다.

### 도는 표시를 덜 그려서 숨은 창의 CPU 줄이기 (1.2.2)

- 기대: 번역 중 도는 표시가 쉬지 않고 다시 그려서 CPU를 많이 쓰는 것으로 보았고, 1초에 10번만 그리면 줄 것으로 기대했다.
- 한 것: egui의 `Spinner`를 1초에 10번만 그리는 것으로 바꿨다.
- 확인: 보이는 창에서는 조금 줄었지만, 숨은 창에서는 98%에서 95%로 그대로였다.
- 왜: 자주 그려서가 아니라, 숨은 창에 예약한 다시 그리기가 끝나지 않아 eframe이 쉬지 않고 돈 것이었다. 예약이 한 번만 있어도 생긴다.
- 교훈: 코드만 읽고 고치지 말고 먼저 재현하고, 고친 뒤 같은 방법으로 다시 잰다.
