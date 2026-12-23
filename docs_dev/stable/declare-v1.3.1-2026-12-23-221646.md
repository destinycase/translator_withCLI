# 4차 안정 버전 v1.3.1 선언 기록

- 사용자 지시로 v1.3.1을 4차 안정 버전으로 선언했다. 1.2.8에서 바뀐 기능은 없다.
- 선언 전 검사: `docs_dev/archive/until-v1.3.1/v1.2.8/audit-v1.2.8-*`(3차 뒤에 바뀐 코드 전체와 문서. 고칠 것은 1.2.8에서 고침).
- 고정 문서: `docs/baseline-v1.3.1.md`. 업데이트 노트의 탭이 1.3.1, 1.2.1, 이전 버전으로 보이는 것을 시험용 빌드의 화면에서 확인.
- 배포 묶음 `dist/CLI_Translator_v1.3.1.zip`: 무결성, exe가 빌드와 같음. 풀어 낸 exe로 글(Claude 1.9초, Codex 6.3초, Antigravity 13.9초), 이미지(Claude 3.2초, Codex 5.3초), 작은 Word 3.0초·PDF 9.2초(Claude), PowerPoint 4.9초(Codex). 결과 문서의 글을 확인했고 Word에서 열어 보지는 않았다. `cargo test` 59/59.
- 배포 exe의 창은 띄우지 않았다(쓰고 있는 번역기가 켜져 있으면 두 번째 창이 뜨지 않는다). 창 제목과 화면은 같은 코드의 시험용 빌드로 확인했다.
- `release-build.ps1`이 `CARGO_TARGET_DIR`을 따르게 했다. 번역기가 켜져 있어도 다른 폴더에 배포용 exe를 만들 수 있다.
- 보고서 정리: `docs_dev/v1.2.2`~`v1.2.8` → `docs_dev/archive/until-v1.3.1/`.
- 정리한 개발 묶음(2026-12-23 사용자 확인 뒤 지움): `dist/CLI_Translator_v1.2.2.zip`, SHA-256 `175EB1E49EDDA779ABC5EC1A0A215149E34B8BF67487C9D2263BDBDF58BB2FCE`. 같은 묶음이 GitHub 릴리스 v1.2.2에 있다.
