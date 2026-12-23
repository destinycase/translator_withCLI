//! 설정 파일. CLI 묶음(runners)은 TL_UI의 tlui.config.json 구조를 따른다.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Runner {
    pub id: String,
    pub name: String,
    /// 실행 명령. `{model_args}`, `{effort_args}`, `{prompt}`, `{last}` 자리를 채운다.
    pub cmd: Vec<String>,
    /// 요청문을 표준 입력으로 줄지(참) / 명령 인자(`{prompt}`)로 줄지(거짓)
    pub stdin: bool,
    /// 결과를 어디서 읽을지: "stdout" 또는 "last"(`{last}` 파일)
    pub output: String,
    pub model: String,
    pub model_args: Vec<String>,
    pub models: Vec<String>,
    /// 모델 목록을 받아 오는 명령(선택)
    pub models_cmd: Vec<String>,
    /// models_cmd 출력 형식: "lines"(줄마다 첫 단어), "codex_json", "claude_json"(시작 요청을 표준 입력으로 보내고 받은 답)
    pub models_format: String,
    pub effort: String,
    pub effort_args: Vec<String>,
    pub efforts: Vec<String>,
    pub efforts_by_model: BTreeMap<String, Vec<String>>,
    pub env: BTreeMap<String, String>,
    pub note: String,
    /// 한 번 띄워 두고 번역마다 한 줄(stream-json)씩 보낼 명령. 비어 있으면 번역마다 `cmd`를 새로 실행한다.
    pub session_cmd: Vec<String>,
    /// 띄워 두기의 주고받는 형식: ""(Antigravity, 여러 번 다시 씀) "claude", "codex"(한 번 쓰고 새로 띄움)
    pub session_format: String,
    /// 이미지 번역 명령. 비어 있으면 이 CLI로는 이미지를 번역하지 않는다. `{image}`는 이미지 파일 경로
    pub image_cmd: Vec<String>,
    /// 이미지를 넘기는 방법: "arg"(`{image}` 파일 경로를 명령에) 또는 "stream_json"(표준 입력에 base64로, Claude)
    pub image_input: String,
}

impl Default for Runner {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            cmd: vec![],
            stdin: true,
            output: "stdout".into(),
            model: String::new(),
            model_args: vec![],
            models: vec![],
            models_cmd: vec![],
            models_format: "lines".into(),
            effort: String::new(),
            effort_args: vec![],
            efforts: vec![],
            efforts_by_model: BTreeMap::new(),
            env: BTreeMap::new(),
            note: String::new(),
            session_cmd: vec![],
            session_format: String::new(),
            image_cmd: vec![],
            image_input: String::new(),
        }
    }
}

impl Runner {
    /// 실행 명령의 첫 단어(프로그램)가 PATH에 있는지
    pub fn installed(&self) -> bool {
        self.cmd.first().map(|p| which::which(p).is_ok()).unwrap_or(false)
    }

    /// 지금 모델에서 고를 수 있는 추론 수준
    pub fn efforts_for_model(&self) -> &[String] {
        self.efforts_by_model
            .get(&self.model)
            .map(|v| v.as_slice())
            .unwrap_or(&self.efforts)
    }

    /// 모델을 바꾼 뒤 지금 추론 수준이 그 모델에 없으면 가장 낮은 값으로 맞춘다.
    pub fn fix_effort(&mut self) {
        let list = self.efforts_for_model().to_vec();
        if list.is_empty() {
            return;
        }
        if !list.contains(&self.effort) {
            self.effort = list[0].clone();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub config_version: u32,
    pub runners: Vec<Runner>,
    pub active_runner: String,
    /// 주 언어: 이 언어가 아닌 글은 이 언어로 번역
    pub primary_lang: String,
    /// 보조 언어: 주 언어로 된 글은 이 언어로 번역
    pub secondary_lang: String,
    /// Ctrl+C 두 번으로 클립보드 번역
    pub double_copy: bool,
    pub double_copy_ms: u64,
    pub timeout_secs: u64,
    pub auto_translate: bool,
    pub debounce_ms: u64,
    /// 창을 닫으면 끝내지 않고 트레이로 숨김
    pub close_to_tray: bool,
    /// 남길 번역 기록 수. 0이면 남기지 않음
    pub history_max: usize,
    /// 이 날수보다 오래된 기록은 시작할 때 지운다. 0이면 날짜로 지우지 않음
    pub history_days: u32,
    /// 원문이 이 글자 수보다 길면 나눠서 번역. 0이면 나누지 않음
    pub chunk_chars: usize,
    /// 긴 글: 다음 조각에 함께 보낼 앞 조각의 끝부분 길이(원문·번역 각각). 0이면 보내지 않음
    pub chunk_context_chars: usize,
    /// 긴 글: 동시에 번역할 조각 수 (1~8). 1이면 차례로 번역하며 앞 조각의 번역을 이어 받는다
    pub chunk_parallel: usize,
    /// 파일 번역: 동시에 돌릴 CLI 수 (1~8)
    pub file_parallel: usize,
    /// 파일 번역: 참이면 지정한 폴더(file_out_dir)에, 거짓이면 원본 파일과 같은 폴더에 저장
    pub file_out_custom: bool,
    /// 파일 번역: 지정한 폴더. 원본 폴더로 바꿔도 남겨 두어 다시 고를 때 쓴다
    pub file_out_dir: String,
    /// 용어집. 한 줄에 하나씩 `원문 = 번역`
    pub glossary: String,
    /// 화면 테마: system(Windows 설정을 따름), light, dark
    pub theme: String,
}

/// 설정 파일을 읽지 못한 실행에서는 저장하지 않는다
static SAVE_BLOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LOAD_WARNING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub const CONFIG_VERSION: u32 = 12;

/// Antigravity가 번역 중에 명령 실행·파일 읽고 쓰기·MCP·웹 도구를 쓰지 못하게 하는 이번 실행만의 설정.
/// (`--mode plan`, `--sandbox`로는 막히지 않았다. 사용자의 agy 설정 파일에는 저장되지 않는다.)
pub const AGY_DENY: &str = r#"{"permissions":{"deny":["command(*)","write_file(*)","read_file(*)","mcp(*)","read_url(*)","execute_url(*)","download_url(*)"]}}"#;

/// 판 6까지의 기본 agy 명령 (판 7 이전 단계에서 비교용)
fn agy_cmd_v6() -> Vec<String> {
    s(&["agy", "{model_args}", "--output-format", "text", "--disable-slash-commands", "--print-timeout", "5m", "-p={prompt}"])
}
fn agy_session_v6() -> Vec<String> {
    s(&["agy", "{model_args}", "--input-format", "stream-json", "--output-format", "stream-json", "--disable-slash-commands", "-p="])
}

fn codex_cmd() -> Vec<String> {
    s(&[
        "codex", "exec", "{model_args}", "{effort_args}", "--skip-git-repo-check",
        "--ephemeral", "-s", "read-only", "--color", "never", "-o", "{last}", "-",
    ])
}

fn claude_cmd() -> Vec<String> {
    s(&[
        "claude", "-p", "--output-format", "text", "--tools", "",
        "--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence",
        "{model_args}", "{effort_args}",
    ])
}

/// Claude 띄워 두기: 보통 명령과 같은 권한(도구 없음)으로, 글을 표준 입력(stream-json)으로 기다린다
/// 모델 목록 받기. 번역할 글 없이 시작 요청만 보내므로 사용량을 쓰지 않는다
fn claude_models_cmd() -> Vec<String> {
    s(&[
        "claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
        "--tools", "", "--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence",
    ])
}
fn claude_session_cmd() -> Vec<String> {
    s(&[
        "claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
        "--tools", "", "--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence", "{model_args}", "{effort_args}",
    ])
}

/// Claude 이미지 번역: 도구를 끈 채, 이미지를 표준 입력(stream-json)에 base64로 넣는다
fn claude_image_cmd() -> Vec<String> {
    s(&[
        "claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--tools", "",
        "--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence", "{model_args}", "{effort_args}",
    ])
}

/// Codex 이미지 번역: 읽기 전용으로, 이미지 파일을 -i로 붙인다
fn codex_image_cmd() -> Vec<String> {
    s(&[
        "codex", "exec", "{model_args}", "{effort_args}", "--skip-git-repo-check", "--ephemeral", "-s", "read-only",
        "--color", "never", "-i", "{image}", "-o", "{last}", "-",
    ])
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

impl Default for Config {
    fn default() -> Self {
        let five = s(&["low", "medium", "high", "xhigh", "max"]);
        let claude = Runner {
            id: "claude".into(),
            name: "Claude".into(),
            cmd: claude_cmd(),
            stdin: true,
            model: "claude-sonnet-5-5".into(),
            model_args: s(&["--model", "{model}"]),
            models: s(&["claude-fable-5-2", "claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]),
            effort: "low".into(),
            effort_args: s(&["--effort", "{effort}"]),
            efforts: five.clone(),
            env: BTreeMap::from([("CLAUDE_CODE_DISABLE_AUTO_MEMORY".into(), "1".into())]),
            note: "도구를 모두 끄고(--tools \"\") 글만 받는다.".into(),
            session_cmd: claude_session_cmd(),
            session_format: "claude".into(),
            models_cmd: claude_models_cmd(),
            models_format: "claude_json".into(),
            image_cmd: claude_image_cmd(),
            image_input: "stream_json".into(),
            ..Default::default()
        };
        let codex = Runner {
            id: "codex".into(),
            name: "Codex".into(),
            cmd: codex_cmd(),
            // 모델·추론 수준·읽기 전용은 session.rs가 메시지로 준다
            session_cmd: s(&["codex", "app-server"]),
            session_format: "codex".into(),
            stdin: true,
            output: "last".into(),
            model: "gpt-5.6-luna".into(),
            model_args: s(&["-m", "{model}"]),
            models: s(&["gpt-5.6-terra", "gpt-5.6-luna"]),
            models_cmd: s(&["codex", "debug", "models"]),
            models_format: "codex_json".into(),
            image_cmd: codex_image_cmd(),
            image_input: "arg".into(),
            effort: "low".into(),
            effort_args: s(&["-c", "model_reasoning_effort=\"{effort}\""]),
            efforts: five.clone(),
            efforts_by_model: BTreeMap::from([
                ("gpt-5.6-terra".into(), s(&["low", "medium", "high", "xhigh", "max", "ultra"])),
                ("gpt-5.6-luna".into(), five.clone()),
            ]),
            note: "읽기 전용 샌드박스. 마지막 답은 -o 파일로 받는다.".into(),
            ..Default::default()
        };
        let agy = Runner {
            id: "agy".into(),
            name: "Antigravity".into(),
            cmd: s(&[
                "agy", "{model_args}", "--output-format", "text", "--disable-slash-commands",
                "--settings", AGY_DENY, "--print-timeout", "5m", "-p={prompt}",
            ]),
            stdin: false,
            model: "gemini-4-neon-low".into(),
            model_args: s(&["--model", "{model}"]),
            models: s(&[
                "gemini-4-neon-low", "gemini-4-neon-medium", "gemini-4-neon-high",
                "gemini-4-carbon-low", "gemini-4-carbon-medium", "gemini-4-carbon-high",
                "gemini-4-hydrogen-low", "gemini-4-hydrogen-medium", "gemini-4-hydrogen-high",
                "claude-sonnet-5-5-low", "claude-opus-5-5-low",
            ]),
            models_cmd: s(&["agy", "models"]),
            session_cmd: s(&[
                "agy", "{model_args}", "--input-format", "stream-json", "--output-format", "stream-json",
                "--disable-slash-commands", "--settings", AGY_DENY, "-p=",
            ]),
            note: "추론 수준은 모델 이름에 들어 있다(…-low, …-high). --effort를 따로 주지 않는다.".into(),
            ..Default::default()
        };
        Self {
            config_version: CONFIG_VERSION,
            runners: vec![claude, codex, agy],
            active_runner: "claude".into(),
            primary_lang: "ko".into(),
            secondary_lang: "en".into(),
            chunk_chars: 2000,
            chunk_context_chars: 500,
            chunk_parallel: 3,
            file_parallel: 3,
            file_out_custom: false,
            file_out_dir: String::new(),
            glossary: String::new(),
            theme: "system".into(),
            double_copy: true,
            double_copy_ms: 500,
            timeout_secs: 90,
            auto_translate: true,
            debounce_ms: 700,
            close_to_tray: true,
            history_max: 200,
            history_days: 30,
        }
    }
}

impl Config {
    /// 시작할 때 설정을 읽다 생긴 문제 (화면이 한 번 꺼내 보인다)
    pub fn take_load_warning() -> Option<String> {
        LOAD_WARNING.lock().unwrap().take()
    }

    pub fn path() -> PathBuf {
        // 시험용: 실제 설정·기록·창 상태 파일 대신 다른 폴더를 쓴다
        if let Some(d) = std::env::var_os("TRANSLATOR_CONFIG_DIR") {
            return PathBuf::from(d).join("config.json");
        }
        directories::ProjectDirs::from("", "", "translator_withCLI")
            .map(|d| d.config_dir().join("config.json"))
            .unwrap_or_else(|| PathBuf::from("config.json"))
    }

    pub fn load() -> Self {
        Self::load_at(&Self::path())
    }

    /// 설정을 읽는다. 파일이 **없을 때만** 처음 실행으로 보고 기본값을 저장한다.
    /// 읽지 못하거나(잠김, UTF-8이 아님) 형식이 틀리면 원본을 `.broken-<시각>.bak`으로 남기고,
    /// 기본 설정으로 시작하되 이번 실행 동안은 설정 파일을 쓰지 않는다(원본을 덮어쓰지 않게).
    pub fn load_at(p: &std::path::Path) -> Self {
        let problem = match std::fs::read(p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut c = Config::default();
                c.pick_first_runner(|r| r.installed());
                c.save_to(p);
                return c;
            }
            Err(e) => format!("파일을 열지 못했습니다: {e}"),
            Ok(bytes) => match String::from_utf8(bytes) {
                Err(_) => "UTF-8 글자가 아닙니다(메모장에서 다른 인코딩으로 저장했을 수 있습니다)".to_string(),
                Ok(text) => match serde_json::from_str::<Config>(&text) {
                    Err(e) => format!("형식이 틀렸습니다: {e}"),
                    Ok(mut c) => {
                        let changed = c.config_version < CONFIG_VERSION;
                        c.migrate();
                        // 기본 CLI가 빠져 있으면 채운다 (사용자가 더한 CLI는 그대로)
                        for d in Config::default().runners {
                            if !c.runners.iter().any(|r| r.id == d.id) {
                                c.runners.push(d);
                            }
                        }
                        if changed {
                            // 고치기 전의 파일을 남긴다 (TL_UI와 같은 방식)
                            let _ = std::fs::copy(p, p.with_extension(format!("json.before-v{CONFIG_VERSION}.bak")));
                            c.save_to(p);
                        }
                        return c;
                    }
                },
            },
        };
        SAVE_BLOCKED.store(true, std::sync::atomic::Ordering::SeqCst);
        let keep = p.with_extension(format!("json.broken-{}.bak", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        let kept = std::fs::copy(p, &keep).is_ok();
        *LOAD_WARNING.lock().unwrap() = Some(format!(
            "설정 파일을 읽지 못해 기본 설정으로 시작했습니다({problem}). 원래 파일은 건드리지 않았고{}, 이번 실행에서는 설정을 저장하지 않습니다. 파일을 고친 뒤 프로그램을 다시 시작하세요.",
            if kept { format!(" {}에 사본도 남겼습니다", keep.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()) } else { String::new() }
        ));
        Config::default()
    }

    /// 처음 설정할 때 고를 CLI 순서
    pub const FIRST_RUNNER_ORDER: [&'static str; 3] = ["codex", "claude", "agy"];

    /// 설치된 CLI를 정해진 순서(codex, claude, agy, 그 밖)로 찾아 고른다. 하나도 없으면 그대로 둔다.
    pub fn pick_first_runner(&mut self, installed: impl Fn(&Runner) -> bool) {
        let rank = |id: &str| Self::FIRST_RUNNER_ORDER.iter().position(|x| *x == id).unwrap_or(usize::MAX);
        let mut list: Vec<&Runner> = self.runners.iter().collect();
        list.sort_by_key(|r| rank(&r.id));
        if let Some(r) = list.into_iter().find(|r| installed(r)) {
            self.active_runner = r.id.clone();
        }
    }

    /// 예전 설정 판을 지금 판으로 올린다. 기존 값을 바꾸는 단계는 판 번호마다 적는다.
    pub fn migrate(&mut self) {
        // 판 3: Claude 기본 모델 haiku → sonnet. 예전 기본값을 그대로 쓰던 경우만 바꾼다.
        if self.config_version < 3 {
            if let Some(r) = self.runners.iter_mut().find(|r| r.id == "claude") {
                if r.model == "claude-haiku-5-5" {
                    r.model = "claude-sonnet-5-5".into();
                }
            }
        }
        // 판 4: 클립보드 번역 단축키(hotkey) 항목을 없앴다. 읽을 때 무시되고 다시 쓸 때 빠진다. 긴 글 나누기(chunk_chars)를 더했다.
        // 판 5: 조각 사이 문맥(chunk_context_chars)을 더했다. 없으면 기본값 500으로 채워진다.
        // 판 6: Antigravity를 띄워 두고 번역(session_cmd). 예전 기본 명령을 그대로 쓰던 경우만 채운다.
        if self.config_version < 6 {
            let d = Config::default();
            let _ = d;
            if let Some(r) = self.runners.iter_mut().find(|r| r.id == "agy") {
                if r.cmd == agy_cmd_v6() && r.session_cmd.is_empty() {
                    r.session_cmd = agy_session_v6();
                }
            }
        }
        // 판 7: Antigravity에 도구 막기(--settings AGY_DENY)를 더했다. 예전 기본 명령을 그대로 쓰던 경우만 바꾼다.
        if self.config_version < 7 {
            let d = Config::default();
            let da = d.runners.iter().find(|r| r.id == "agy").unwrap();
            if let Some(r) = self.runners.iter_mut().find(|r| r.id == "agy") {
                if r.cmd == agy_cmd_v6() {
                    r.cmd = da.cmd.clone();
                }
                if r.session_cmd == agy_session_v6() {
                    r.session_cmd = da.session_cmd.clone();
                }
            }
        }
        // 판 8: 이미지 번역 명령을 더했다. 비어 있는 기본 CLI(claude, codex)에만 채운다
        if self.config_version < 8 {
            let d = Config::default();
            for r in self.runners.iter_mut() {
                if let Some(dr) = d.runners.iter().find(|x| x.id == r.id) {
                    if r.image_cmd.is_empty() && !dr.image_cmd.is_empty() {
                        r.image_cmd = dr.image_cmd.clone();
                        r.image_input = dr.image_input.clone();
                    }
                }
            }
        }
        // 판 9: Claude를 띄워 두고 번역. 기본 명령을 그대로 쓰던 경우만 채운다. 긴 글 동시 번역(chunk_parallel)은 없으면 기본값
        if self.config_version < 9 {
            if let Some(r) = self.runners.iter_mut().find(|r| r.id == "claude") {
                if r.cmd == claude_cmd() && r.session_cmd.is_empty() {
                    r.session_cmd = claude_session_cmd();
                    r.session_format = "claude".into();
                }
            }
        }
        // 판 10: Codex도 띄워 두고 번역(app-server). 기본 명령을 그대로 쓰던 경우만 채운다
        if self.config_version < 10 {
            if let Some(r) = self.runners.iter_mut().find(|r| r.id == "codex") {
                if r.cmd == codex_cmd() && r.session_cmd.is_empty() {
                    r.session_cmd = s(&["codex", "app-server"]);
                    r.session_format = "codex".into();
                }
            }
        }
        // 판 11: Claude도 모델 목록을 받는다. 기본 명령을 그대로 쓰던 경우만 채운다
        if self.config_version < 11 {
            if let Some(r) = self.runners.iter_mut().find(|r| r.id == "claude") {
                if r.cmd == claude_cmd() && r.models_cmd.is_empty() {
                    r.models_cmd = claude_models_cmd();
                    r.models_format = "claude_json".into();
                }
            }
        }
        // 판 12: 저장할 곳을 고르는 항목(file_out_custom)을 더했다. 폴더를 정해 두었던 경우 그대로 쓴다
        if self.config_version < 12 {
            self.file_out_custom = !self.file_out_dir.trim().is_empty();
        }
        self.config_version = CONFIG_VERSION;
    }

    /// 파일 번역 결과를 저장할 폴더. 빈 글이면 원본 파일과 같은 폴더, None이면 지정하기로 하고 아직 정하지 않은 것
    pub fn file_dir(&self) -> Option<&str> {
        match (self.file_out_custom, self.file_out_dir.trim()) {
            (false, _) => Some(""),
            (true, "") => None,
            (true, dir) => Some(dir),
        }
    }

    pub fn save(&self) {
        self.save_to(&Self::path());
    }

    fn save_to(&self, p: &std::path::Path) {
        if SAVE_BLOCKED.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let p = p.to_path_buf();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(t) = serde_json::to_string_pretty(self) {
            // 쓰는 도중 끊겨도 파일이 깨지지 않게 임시 파일에 쓴 뒤 바꿔 넣는다
            let tmp = p.with_extension("json.part");
            if std::fs::write(&tmp, t).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    }

    pub fn runner(&self) -> Option<&Runner> {
        self.runners.iter().find(|r| r.id == self.active_runner).or(self.runners.first())
    }

    pub fn runner_mut(&mut self) -> Option<&mut Runner> {
        let id = self.active_runner.clone();
        let idx = self.runners.iter().position(|r| r.id == id).unwrap_or(0);
        self.runners.get_mut(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_v7_adds_agy_deny_to_old_default_only() {
        let mut c = Config::default();
        c.config_version = 6;
        c.runners[2].cmd = agy_cmd_v6();
        c.runners[2].session_cmd = agy_session_v6();
        c.migrate();
        assert!(c.runners[2].cmd.iter().any(|a| a == AGY_DENY));
        assert!(c.runners[2].session_cmd.iter().any(|a| a == AGY_DENY));
        let mut c = Config::default();
        c.config_version = 6;
        c.runners[2].cmd = vec!["agy".into(), "-p={prompt}".into()];
        c.migrate();
        assert_eq!(c.runners[2].cmd, vec!["agy".to_string(), "-p={prompt}".to_string()]);
    }

    #[test]
    fn unreadable_config_is_kept_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("tw-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("config.json");
        // CP949로 저장된 듯한 UTF-8이 아닌 바이트
        let bad: &[u8] = b"{\"timeout_secs\": 77, \"note\": \"\xb8\xde\xb8\xf0\"}";
        std::fs::write(&p, bad).unwrap();
        let c = Config::load_at(&p);
        assert_eq!(c.timeout_secs, Config::default().timeout_secs);
        c.save_to(&p); // 막혀 있어야 한다
        assert_eq!(std::fs::read(&p).unwrap(), bad);
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("broken")));
        SAVE_BLOCKED.store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = Config::take_load_warning();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_runner_order() {
        let pick = |have: &[&str]| {
            let mut c = Config::default();
            c.pick_first_runner(|r| have.contains(&r.id.as_str()));
            c.active_runner
        };
        assert_eq!(pick(&["agy", "claude", "codex"]), "codex");
        assert_eq!(pick(&["agy", "claude"]), "claude");
        assert_eq!(pick(&["agy"]), "agy");
        assert_eq!(pick(&[]), Config::default().active_runner);
    }

    #[test]
    fn migrate_v6_adds_agy_session_only_for_default_cmd() {
        let mut c = Config::default();
        c.config_version = 5;
        c.runners[2].cmd = agy_cmd_v6();
        c.runners[2].session_cmd.clear();
        c.migrate();
        assert!(c.runners[2].session_cmd.iter().any(|a| a == AGY_DENY));
        // 사용자가 명령을 바꾼 경우는 그대로 둔다
        let mut c = Config::default();
        c.config_version = 5;
        c.runners[2].cmd = agy_cmd_v6();
        c.runners[2].session_cmd.clear();
        c.runners[2].cmd.push("--my-flag".into());
        c.migrate();
        assert!(c.runners[2].session_cmd.is_empty());
    }

    #[test]
    fn migrate_v3_moves_old_default_only() {
        let mut c = Config::default();
        c.config_version = 2;
        c.runners[0].model = "claude-haiku-5-5".into();
        c.migrate();
        assert_eq!(c.runners[0].model, "claude-sonnet-5-5");
        assert_eq!(c.config_version, CONFIG_VERSION);

        // 사용자가 직접 고른 다른 모델은 그대로
        let mut c = Config::default();
        c.config_version = 2;
        c.runners[0].model = "claude-opus-5-5".into();
        c.migrate();
        assert_eq!(c.runners[0].model, "claude-opus-5-5");
    }

    #[test]
    fn migrate_v9_fills_claude_session_only_for_default_cmd() {
        let mut c = Config::default();
        c.config_version = 8;
        c.runners[0].session_cmd.clear();
        c.runners[0].session_format.clear();
        let mut custom = c.clone();
        custom.runners[0].cmd.push("--mine".into());
        c.migrate();
        custom.migrate();
        assert_eq!(c.runners[0].session_cmd, claude_session_cmd());
        assert_eq!(c.runners[0].session_format, "claude");
        assert!(custom.runners[0].session_cmd.is_empty());
        // 띄워 두기도 도구 없이
        let i = claude_session_cmd().iter().position(|a| a == "--tools").unwrap();
        assert_eq!(claude_session_cmd()[i + 1], "");
    }

    #[test]
    fn save_folder_choice() {
        // 예전에 폴더를 정해 두었으면 그 폴더를 그대로 쓴다
        for (dir, want) in [("", Some("")), ("X:\\out", Some("X:\\out"))] {
            let mut c = Config { config_version: 11, file_out_dir: dir.into(), ..Default::default() };
            c.migrate();
            assert_eq!(c.file_dir(), want);
        }
        let mut c = Config { file_out_custom: true, ..Default::default() };
        assert_eq!(c.file_dir(), None);
        c.file_out_dir = "X:\\out".into();
        assert_eq!(c.file_dir(), Some("X:\\out"));
        c.file_out_custom = false;
        assert_eq!(c.file_dir(), Some(""));
    }

    #[test]
    fn migrate_v11_fills_claude_models_only_for_default_cmd() {
        for custom in [false, true] {
            let mut c = Config { config_version: 10, ..Default::default() };
            let r = c.runners.iter_mut().find(|r| r.id == "claude").unwrap();
            r.models_cmd.clear();
            r.models_format = "lines".into();
            if custom {
                r.cmd = s(&["my-claude"]);
            }
            c.migrate();
            let r = c.runners.iter().find(|r| r.id == "claude").unwrap();
            assert_eq!(r.models_cmd.is_empty(), custom);
            assert_eq!(r.models_format, if custom { "lines" } else { "claude_json" });
        }
    }

    #[test]
    fn migrate_v10_fills_codex_session_only_for_default_cmd() {
        let mut c = Config::default();
        c.config_version = 9;
        c.runners[1].session_cmd.clear();
        c.runners[1].session_format.clear();
        let mut custom = c.clone();
        custom.runners[1].cmd.push("--mine".into());
        c.migrate();
        custom.migrate();
        assert_eq!(c.runners[1].session_format, "codex");
        assert!(!c.runners[1].session_cmd.is_empty());
        assert!(custom.runners[1].session_cmd.is_empty());
    }

    #[test]
    fn migrate_v8_fills_image_cmd_only_when_empty() {
        let mut c = Config::default();
        c.config_version = 7;
        for r in c.runners.iter_mut() {
            r.image_cmd.clear();
            r.image_input.clear();
        }
        c.runners[1].image_cmd = vec!["mine".into()];
        c.migrate();
        assert_eq!(c.runners[0].image_cmd, claude_image_cmd());
        assert_eq!(c.runners[0].image_input, "stream_json");
        assert_eq!(c.runners[1].image_cmd, vec!["mine".to_string()]);
        assert!(c.runners[2].image_cmd.is_empty());
    }

    #[test]
    fn default_claude_is_sonnet() {
        assert_eq!(Config::default().runner().unwrap().model, "claude-sonnet-5-5");
    }
}
