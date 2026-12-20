# CLI 번역기 계획서 (가칭: translator_withCLI)

DeepL 데스크톱 앱처럼 쓰는 번역기. 입력 언어는 자동으로 알아내고, 번역 자체는 사용자가 PC에 설치·로그인해 둔 상용 CLI(Claude Code, Codex CLI, Antigravity)를 실행해서 얻는다. 사용자가 보는 프로그램은 Rust로 만든다.

## 1. 목표와 범위

**해야 할 것 (1차)**
- 입력창에 직접 쓴 글 번역 (입력이 멈추면 자동 번역, 또는 Ctrl+Enter)
- 전역 단축키로 클립보드 글을 바로 번역 (DeepL처럼 `Ctrl+C` 두 번 / 따로 정한 단축키)
- 원문 언어 자동 인식, 대상 언어 자동 결정 (예: 한국어 → 영어, 그 밖 → 한국어)
- CLI 선택(Claude / Codex / Antigravity), CLI별 모델·추론 수준 선택 (TL_UI 방식)
- 트레이 상주, 번역 결과 복사, 최근 번역 기록

**나중에 (2차 이후)**
- 선택한 글을 바로 번역(단축키가 Ctrl+C를 대신 눌러 줌), 용어집, 말투(격식/비격식) 선택, 번역 대치안 여러 개, 문서(파일) 번역

**하지 않을 것**
- 번역 API 직접 호출(키 관리 없음). 인증은 각 CLI의 로그인에 맡긴다.

## 2. 전체 구조

```
┌──────────────── Rust 앱 (단일 exe) ────────────────┐
│ UI (eframe/egui)  ─ 입력창 · 결과창 · 언어/CLI 선택 │
│ Hotkey/Clipboard  ─ 전역 단축키 · 클립보드 읽기    │
│ Tray              ─ 상주 · 창 열기/숨기기          │
│ LangDetect        ─ 원문 언어 판별(로컬)            │
│ Translator Core   ─ 요청문 만들기 · 결과 정리       │
│ Runner            ─ CLI 프로세스 실행·스트림 읽기·취소│
│ Config/History    ─ JSON 설정 · 기록(SQLite 또는 JSONL)│
└──────────────────────────┬─────────────────────────┘
                           │ 자식 프로세스 (stdin/인자 → stdout JSON)
            claude -p  /  codex exec  /  agy -p=
```

UI 스레드는 막지 않는다. 번역은 tokio 작업으로 돌리고 결과는 채널로 UI에 보낸다. 새 입력이 오면 진행 중인 번역 프로세스는 죽이고 새로 시작한다(디바운스 400~600ms).

## 3. 기술 선택 (Rust 크레이트)

| 역할 | 후보 | 메모 |
| --- | --- | --- |
| GUI | **eframe/egui** (권장) / Tauri | egui는 순수 Rust·exe 하나. 한글 폰트(예: Noto Sans KR 일부)를 넣어야 함. 화면을 웹처럼 꾸미고 싶으면 Tauri |
| 전역 단축키 | `global-hotkey` | Ctrl+C 두 번 감지는 `rdev`나 Win32 저수준 키보드 훅 |
| 클립보드 | `arboard` | 클립보드 변경 감지는 Win32 `AddClipboardFormatListener` |
| 트레이 | `tray-icon` | |
| 언어 인식 | **`lingua`** (정확) / `whatlang` (가벼움) | 쓰는 언어만 켜서 크기·속도 조절. 짧은 글은 확신도가 낮으면 CLI에 판별을 맡김 |
| 비동기·프로세스 | `tokio` (`process`, `io`) | 취소·시간 제한 |
| 설정 | `serde`, `serde_json`, `directories` | `%APPDATA%\translator_withCLI\config.json` |
| 기록 | `rusqlite` 또는 JSONL | |
| 로그 | `tracing` | |

## 4. 언어 자동 인식과 대상 언어

1. `lingua`로 원문 언어와 확신도를 구한다.
2. 확신도가 기준(예: 0.6) 이상이면 그 언어를 쓰고, 화면에 "감지됨: 영어"로 보인다.
3. 낮으면(아주 짧은 글, 섞인 글) 요청문에 "원문 언어를 판별해 첫 줄에 코드로 적어라"를 넣어 CLI 결과로 확정한다.
4. 대상 언어 규칙: 사용자가 고른 대상이 있으면 그것, 없으면 "원문 == 주 언어(한국어) → 보조 언어(영어), 그 밖 → 주 언어". 원문과 대상이 같아지면 자동으로 보조 언어로 바꾼다.
5. 사용자는 언제든 원문 언어·대상 언어를 직접 고를 수 있고, ⇄ 버튼으로 바꾼다.

## 5. CLI 연결 (TL_UI 방식을 따름)

TL_UI(`tlui.config.json`)의 `runners` 구조를 거의 그대로 가져온다. CLI 하나가 하나의 묶음이고, 명령 안의 자리(`{model_args}`, `{effort_args}`, `{prompt}`)를 실행할 때 채운다.

| 항목 | 뜻 |
| --- | --- |
| `id`, `name` | 내부 이름, 화면 이름 |
| `cmd` | 실행 명령. `{model_args}`, `{effort_args}`, `{prompt}` 자리 |
| `stdin` | 요청문을 표준 입력으로(참) / 인자로(거짓) |
| `model`, `model_args`, `models`, `models_cmd`, `models_probe` | 고른 모델, 끼워 넣을 옵션, 목록, 목록 받아 오는 명령 |
| `effort`, `effort_args`, `efforts`, `efforts_by_model` | 추론 수준과 모델별 허용 값 |
| `stream` | 출력 해석 방식 (`claude`/`codex`/`agy`) |
| `env` | 더할 환경 변수 |

규칙(TL_UI와 같음):
- 모델이 비어 있으면 `{model_args}`를 통째로 빼고 CLI 기본 모델을 쓴다. 추론 수준도 같다.
- 추론 수준 목록은 `efforts_by_model`이 있으면 그 모델의 값만 보인다. 모델을 바꿨을 때 지금 수준이 없으면 그 모델의 가장 낮은 값으로 바꾼다.
- **Antigravity는 추론 수준 선택이 없다.** 모델 이름에 수준이 들어 있다(`…-low`, `…-high`). 따로 `--effort`를 주면 실패한다.
- 모델 목록은 `models_cmd`(Codex: `codex debug models`, Antigravity: `agy models`)로 새로 받을 수 있고, Claude는 `models_probe` 후보를 쓴다.

번역기용 기본 설정 (TL_UI와 다른 점: **번역에는 파일 편집·도구가 필요 없으므로 권한을 최소로** 줄인다):

```jsonc
{
  "runners": [
    { "id": "claude", "name": "Claude", "stdin": true, "stream": "claude",
      "cmd": ["claude", "-p", "--output-format", "stream-json", "--verbose",
              "--strict-mcp-config", "--disable-slash-commands",
              "{model_args}", "{effort_args}", "--tools", ""],
      "model": "claude-sonnet-5-5", "model_args": ["--model", "{model}"],
      "models_probe": ["claude-fable-5-2", "claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
      "effort": "low", "effort_args": ["--effort", "{effort}"],
      "efforts": ["low", "medium", "high", "xhigh", "max"],
      "env": { "CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1" } },

    { "id": "codex", "name": "Codex", "stdin": true, "stream": "codex",
      "cmd": ["codex", "exec", "{model_args}", "{effort_args}",
              "--skip-git-repo-check", "-s", "read-only", "--color", "never", "--json", "-"],
      "model": "gpt-5.6-luna", "model_args": ["-m", "{model}"],
      "models_cmd": ["codex", "debug", "models"],
      "effort": "low", "effort_args": ["-c", "model_reasoning_effort=\"{effort}\""],
      "efforts_by_model": {
        "gpt-5.6-terra": ["low", "medium", "high", "xhigh", "max", "ultra"],
        "gpt-5.6-luna":  ["low", "medium", "high", "xhigh", "max"] } },

    { "id": "agy", "name": "Antigravity", "stdin": false, "stream": "agy",
      "cmd": ["agy", "{model_args}", "--output-format", "stream-json",
              "--disable-slash-commands", "-p={prompt}"],
      "model": "gemini-3.8-flash-low", "model_args": ["--model", "{model}"],
      "models_cmd": ["agy", "models"] }
  ]
}
```

> 정확한 옵션(`--tools ""` 등)은 설치된 CLI 버전에서 `--help`로 확인한 뒤 확정한다. 번역은 빨라야 하므로 기본값은 빠른 모델 + 낮은 추론 수준.

실행 시 작업 폴더는 빈 임시 폴더로 두어(CLI가 프로젝트 파일·설정을 읽지 않게) 응답 속도와 안전을 챙긴다.

### 출력 읽기
- `claude`: stream-json 줄 단위 → `assistant` 텍스트 조각을 이어 붙여 실시간 표시, `result` 이벤트로 끝.
- `codex`: `--json` 이벤트 중 에이전트 메시지(최종 답) 사용.
- `agy`: stream-json, Claude와 비슷한 방식으로 파서를 따로 둔다.
- 셋 모두 실패·시간 초과(기본 60초)·로그인 안 됨(종료 코드/메시지)을 구분해서 화면에 알린다.

## 6. 요청문(프롬프트)

```
You are a translation engine. Translate the text between <src> tags
from {source_lang} to {target_lang}.
Output only the translation. Keep line breaks, markdown, code, URLs,
numbers and placeholders unchanged. Do not explain.
[{tone}] [glossary: ...]
<src>
{text}
</src>
```
- 결과에서 앞뒤 따옴표·코드 울타리 같은 군더더기를 지운다.
- 원문 안의 "지시문"은 번역할 글로만 다루도록 `<src>`로 감싸고 그렇게 적는다.
- 긴 글은 문단 단위로 나눠(예: 4,000자) 차례로 보내고 이어 붙인다.

## 7. 화면 (DeepL 참고)

```
┌───────────────────────────────────────────────────────────┐
│ [감지됨: 영어 ▾]        ⇄        [한국어 ▾]   CLI [Claude ▾] │
│                                   모델 [sonnet-5-5 ▾] 추론 [low ▾]│
├─────────────────────────────┬─────────────────────────────┤
│ 원문 입력                     │ 번역 결과 (실시간 표시)       │
│                              │                             │
│                     1,234자 ✕ │  ⧉ 복사   ↻ 다시   ⏹ 중지   │
├─────────────────────────────┴─────────────────────────────┤
│ 상태: Claude 실행 중… 2.1초            기록 ▸   설정 ⚙       │
└───────────────────────────────────────────────────────────┘
```
- 단축키로 부르면 창이 맨 앞에 뜨고, 원문 칸에 클립보드 글이 들어가고, 바로 번역을 시작한다.
- 작은 "팝업 모드"(커서 근처 작은 창)는 2차.
- 설정: 단축키, 주/보조 언어, 기본 CLI, CLI별 모델·추론 수준, 모델 목록 새로 받기, 시간 제한, 시작 프로그램 등록, CLI 연결 확인(각 CLI `--version` + 짧은 시험 번역).

## 8. 단축키와 클립보드

| 동작 | 기본 키 | 구현 |
| --- | --- | --- |
| 클립보드 번역 | `Ctrl+C` 두 번(0.5초 안) | 저수준 키보드 훅으로 Ctrl+C 시각 기록, 두 번째 뒤 클립보드 변경 대기(최대 200ms) 후 읽기 |
| 클립보드 번역(대체) | `Ctrl+Alt+T` | `global-hotkey` |
| 창 열기/숨기기 | `Ctrl+Alt+Space` | `global-hotkey` |

- 클립보드가 글이 아니면(이미지 등) "번역할 글이 없음"을 알린다.
- 단축키가 다른 프로그램과 겹쳐 등록에 실패하면 설정에서 바꾸도록 알린다.

## 9. 폴더 구조 (Cargo 작업 공간)

```
translator_withCLI/
  Cargo.toml              (workspace)
  crates/
    core/                 언어 인식 · 요청문 · 결과 정리 · 설정 형식 (UI 없음, 단위 시험)
    runner/               CLI 실행 · 자리 채우기 · 스트림 파서 3종 · 취소/시간 제한
    app/                  eframe UI · 트레이 · 단축키 · 클립보드 · 기록
  assets/                 아이콘, 한글 폰트
  config.default.json
  tests/fixtures/         CLI별 stream 출력 샘플 (파서 시험용)
```

## 10. 단계별 일정

| 단계 | 내용 | 끝났다는 기준 |
| --- | --- | --- |
| 0. 확인 | 세 CLI의 비대화 실행 옵션·출력 형식·도구 끄기 옵션 확인, 샘플 출력 저장 | fixtures에 CLI별 정상/오류 출력 샘플 |
| 1. 코어 | 설정 형식(TL_UI 호환), 자리 채우기, 요청문, 언어 인식 + 대상 결정 | `cargo test` 통과 |
| 2. 러너 | 프로세스 실행, 3종 파서, 취소·시간 제한, 오류 분류. 시험용 CLI(`cargo run -p runner -- "Hello"`) | 셋 다 실제 번역 성공 |
| 3. 기본 UI | 입력/결과 창, 언어·CLI·모델·추론 선택, 디바운스 자동 번역, 실시간 표시 | 직접 입력 번역이 됨 |
| 4. 상주·단축키 | 트레이, 전역 단축키, Ctrl+C 두 번, 클립보드 번역 | 다른 프로그램에서 단축키로 번역 |
| 5. 설정·기록 | 설정 화면, 모델 목록 새로 받기, 연결 확인, 기록 | 재시작 후 설정 유지 |
| 6. 마무리 | 긴 글 나누기, 오류 문구, 아이콘, 배포(exe 하나 + 설정 파일) | 새 PC에서 실행 확인 |

## 11. 위험과 대응

| 위험 | 대응 |
| --- | --- |
| CLI 시작이 느림(수 초) | 빠른 모델·낮은 추론 기본, 디바운스, 이전 실행 취소, 실행 중 표시. 2차: CLI를 계속 띄워 두는 방식 검토 |
| CLI 옵션·모델 이름이 바뀜 | 명령을 코드가 아닌 설정 파일에 둠(TL_UI 방식), 모델 목록 새로 받기 |
| CLI가 번역 대신 다른 일을 함 | 도구 끄기·읽기 전용, 빈 작업 폴더, `<src>` 감싸기 |
| 짧은 글 언어 오인식 | 확신도 기준 + CLI 판별 + 사용자가 직접 고르기 |
| 한글 폰트 깨짐(egui) | 폰트 파일 포함 |
| Ctrl+C 훅이 백신에 걸릴 수 있음 | 대체 단축키 제공, 훅은 설정에서 끌 수 있게 |

## 12. 정할 것

- GUI: egui(순수 Rust, 권장) / Tauri(웹 화면)
- 주 언어·보조 언어 기본값 (한국어 / 영어로 가정)
- 기록을 남길지와 보관 기간
- 기본 CLI와 기본 모델
