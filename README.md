# CLI 번역기 (cli-translator)

**입력한 글의 언어를 자동으로 알아내서, PC에 설치된 AI CLI(Claude Code, Codex CLI, Antigravity)로 번역하는 Windows용 프로그램입니다.** 화면은 DeepL 데스크톱 앱을 참고했고, Rust(egui)로 만들었습니다.

현재 버전은 **v1.1.15**입니다. 2차 안정 버전은 v1.1.1입니다. 기준판 문서: [docs/baseline-v1.1.1.md](docs/baseline-v1.1.1.md).

## 할 수 있는 일

- 원문 칸에 쓰면 입력이 멈춘 뒤 자동으로 번역합니다(`Ctrl+Enter`로 바로 번역).
- 어디서든 `Ctrl+C`를 빠르게 두 번 누르면 클립보드 글을 바로 번역합니다.
- 긴 글은 문단 단위로 나눠 여러 조각을 동시에 번역하고, 앞에서부터 나온 데까지 보여 줍니다. 설정에서 차례로 번역하게 바꾸면 앞 조각의 번역을 이어 받습니다.
- Word·PowerPoint·PDF 파일을 그림·표·서식을 살려 통째로 번역해 새 파일로 저장합니다(PDF는 Word 파일로 저장하며, 모양을 살리려면 PC에 Word가 있어야 합니다).
- 그림에서 고른 곳의 글을 읽어 번역합니다(Claude, Codex).
- 용어집에 적어 둔 이름과 용어를 번역에 씁니다. CSV 파일로 내보내고 가져올 수 있습니다.
- 원문 언어를 자동으로 알아내고, 한국어 글은 영어로, 그 밖의 글은 한국어로 번역합니다(설정에서 바꿈).
- CLI·모델·추론 수준을 골라 번역을 맡깁니다(TL_UI와 같은 설정 구조).
- 트레이에 상주하고, 번역 기록을 남겨 찾아보고 다시 불러옵니다.

## 실행

```powershell
cargo run --release
```
만들어진 파일은 `target\release\cli-translator.exe`(파일 하나)입니다. 쓸 CLI는 미리 설치하고 로그인해 두어야 합니다.

## 문서

| 문서 | 내용 |
| --- | --- |
| [사용자 가이드](docs/user-guide.md) | 설치와 화면 사용법 |
| [개발자 가이드](docs/developer-guide.md) | 동작 흐름, 구성 요소, 폴더 구조, 설정 파일, 빌드와 시험 |
| [용어 사전](docs/Glossary.md) | 화면 요소와 개념의 공통 이름 |
| [변경 이력](docs/history.md) | 버전별 변경 |
| `AGENTS.md`, `MAINTAINING.md` | AI CLI가 따르는 작업 규칙, 버전·문서 관리 규칙 |
| `docs_dev/` | 내부 보고서와 계획서 |
