# CLI 번역기 — 에이전트 공용 지침

이 파일은 어떤 AI CLI(Claude Code, Codex CLI, Antigravity `agy` 등)로 이 저장소를 열든 따라야 하는 **기준 문서**다. `CLAUDE.md`, `GEMINI.md`는 이 파일을 가리키기만 한다. 사용자와의 대화는 한국어로 한다.

## 프로젝트

입력한 글의 언어를 자동으로 알아내서, PC에 설치된 상용 AI CLI(Claude Code, Codex CLI, Antigravity)로 번역하는 Windows용 Rust(egui) 프로그램이다. 화면은 DeepL 데스크톱 앱을 참고했다. 사용자는 글을 직접 입력하거나, `Ctrl+C` 두 번이나 트레이 메뉴로 클립보드 글을 번역한다. 긴 글은 나눠서 동시에(설정에 따라 차례로) 번역한다. CLI별 모델·추론 수준 선택은 TL_UI 프로젝트(`tlui.config.json`의 `runners`)와 같은 구조를 쓴다.

## 반드시 지킬 것

1. **확인한 것만 완료라고 말한다.** 빌드·시험·실제 번역·화면을 직접 확인하지 못했으면 "확인하지 못함"이라고 보고한다.
2. **번역할 때 CLI에 주는 권한은 최소로 둔다.** 번역에는 파일 편집이 필요 없다. Claude는 `--tools ""`, Codex는 `-s read-only`, Antigravity는 `--settings`의 거부 규칙(`config::AGY_DENY`: 명령 실행·파일 읽고 쓰기·MCP·웹 도구), 실행 폴더는 빈 임시 폴더. (agy의 `--mode plan`, `--sandbox`로는 파일 쓰기가 막히지 않았다.) 권한을 넓히는 변경은 사용자 지시가 있을 때만 한다.
3. **사용자가 번역한 글을 밖으로 보내지 않는다.** 고른 CLI 말고는 어디에도 보내지 않고, 시험 기록·보고서에 사용자의 실제 글을 옮기지 않는다(시험 문장은 지어낸 것만 쓴다).
4. 이 PC의 설정 파일과 번역 기록(`%APPDATA%\translator_withCLI\config\` 아래 `config.json`, `history.jsonl`)을 시험 때문에 고치지 않는다. 시험 중에 기록이 생겼으면 시험 전 상태로 되돌린다. 시험은 `TRANSLATOR_RUNNER` 같은 환경 변수나 임시 설정으로 한다.
5. 커밋·버전·문서·배포 묶음을 다루거나 프로그램을 고칠 때는 `MAINTAINING.md`를 읽고 그대로 따른다.

## 폴더

| 경로 | 내용 | git |
| --- | --- | --- |
| `src/` | 프로그램 코드(화면 `app.rs`와 파일 번역 탭 `app/files.rs`, 화면 모양 `theme.rs`, 설정 `config.rs`, 언어 인식 `lang.rs`, CLI 실행 `runner.rs`, 단축키 `hotkey.rs`, 트레이 `tray.rs`, 창 다루기 `window.rs`, 번역 기록 `history.rs`, 띄워 두기 `session.rs`, 하나만 실행 `single.rs`, 자동 실행 `autostart.rs`, 파일 번역 `doc.rs`, 문단 안 서식 지키기 `rich.rs`, PDF를 Word로 바꾸기 `pdf_word.rs`·`pdf_to_docx.ps1`, 용어집 `glossary.rs`·`glossary_csv.rs`, 이미지 번역의 그림 `picture.rs`, 업데이트 노트 팝업 `notes.rs`) | 포함 |
| `assets/` | 프로그램에 들어가는 자료(업데이트 노트 `update_notes.json`, 아이콘 `icon/`과 만드는 스크립트 `make_icon.py`) | 포함 |
| `build.rs` | 실행 파일에 아이콘 넣기 | 포함 |
| `release-build.ps1` | 배포용 릴리스 빌드(exe에서 빌드한 PC의 경로 지우기) | 포함 |
| `docs/` | 프로젝트 문서(가이드, 용어 사전, 변경 이력, 기준판 문서) | 포함 |
| `docs_dev/` | 내부 조사·검수·작업 보고서, 제안서 | 포함 |
| `VERSION` | 버전 한 줄(원본) | 포함 |
| `dist/` | 배포 묶음 | 제외 |
| `work/` | 확인용 임시 묶음 등 작업 폴더. 지워도 된다 | 제외 |
| `target/` | Cargo 빌드 결과 | 제외 |

자세한 구조와 절차는 `docs/developer-guide.md`, 사용법은 `docs/user-guide.md`, 공통 이름은 `docs/Glossary.md`에 있다.
