//! 띄워 둔 CLI로 번역하기 (Claude, Codex, Antigravity).
//!
//! CLI는 실행할 때마다 준비 시간을 쓴다(Claude·Codex 약 1초, agy 약 4초). 미리 띄워 두고 글을 한 줄(JSON)로 보내면 그 시간이 없어진다.
//! - Claude(`session_format` = "claude"): 한 번 쓰면 버리고 바로 새로 띄운다. 앞 번역이 섞이지 않는다. 나오는 대로 글을 받는다.
//! - Codex("codex"): `codex app-server`와 JSON-RPC로 주고받는다(`codex exec`는 답이 끝나야 글을 준다). 띄울 때 대화를 읽기 전용으로
//!   열어 두고, 번역할 때 글을 보낸다. Claude처럼 한 번 쓰고 버린다.
//! - agy: 띄우는 데 오래 걸려 여러 번 다시 쓴다. 대화가 쌓이면 말투가 굳고 보내는 양이
//!   늘므로 정해진 횟수·토큰·쉰 시간을 넘으면 버리고 새로 띄운다.

use crate::config::Runner;
use crate::runner::{self, Cancel};
use anyhow::{Context, Result};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 이만큼 번역하면 새로 띄운다
pub const MAX_TURNS: usize = 10;
/// 마지막 답의 입력 토큰이 이보다 많으면 새로 띄운다
pub const MAX_INPUT_TOKENS: u64 = 40_000;
/// 이만큼 쉬었으면 쓰지 않고 새로 띄운다 (로그인 만료 등을 피하려고)
const MAX_IDLE: Duration = Duration::from_secs(20 * 60);
/// Codex는 19분 쉰 뒤 답이 오지 않은 적이 있어 짧게 둔다 (15분 반까지는 바로 답했다)
const MAX_IDLE_CODEX: Duration = Duration::from_secs(10 * 60);

/// 쉬게 둘 시간. 시험할 때는 `TRANSLATOR_IDLE_SECS`로 줄인다
fn max_idle(f: Format) -> Duration {
    static V: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    V.get_or_init(|| std::env::var("TRANSLATOR_IDLE_SECS").ok().and_then(|v| v.parse().ok()).map(Duration::from_secs))
        .unwrap_or(if f == Format::Codex { MAX_IDLE_CODEX } else { MAX_IDLE })
}

struct Session {
    key: Vec<String>,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    turns: usize,
    last_used: Instant,
    started: Instant,
    #[cfg(windows)]
    _job: Job,
}

impl Session {
    fn spawn(r: &Runner) -> Result<Self> {
        let key = key_of(r);
        let full = runner::expand_cmd_with(r, &r.session_cmd, "", "");
        let (program, args) = full.split_first().context("띄워 둘 명령이 비어 있습니다")?;
        let mut c = runner::command_for(program, args)?;
        c.current_dir(runner::work_dir())
            .envs(&r.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().with_context(|| format!("{} 띄우기 실패", r.name))?;
        #[cfg(windows)]
        let job = Job::attach(&child);
        let mut stdin = child.stdin.take().context("stdin")?;
        if format_of(r) == Format::Codex {
            // 대화까지 열어 두고 글을 기다린다. 곧바로 끝나는 CLI면 쓰기가 실패할 수 있는데, 그때는 번역할 때 알게 된다
            let hello = codex_hello(r);
            let _ = stdin.write_all(hello.as_bytes()).and_then(|_| stdin.flush());
        }
        let out = child.stdout.take().context("stdout")?;
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines() {
                let Ok(l) = l else { break };
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        Ok(Self { key, child, stdin, lines, turns: 0, last_used: Instant::now(), started: Instant::now(), #[cfg(windows)] _job: job })
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// 끝낸다. taskkill을 기다리지 않도록 다른 스레드에서 한다(화면 스레드에서 불려도 멈추지 않게).
    fn kill(self) {
        std::thread::spawn(move || {
            let mut s = self;
            runner::kill_tree(s.child.id());
            let _ = s.child.wait();
        });
    }
}

static POOL: Mutex<Option<Session>> = Mutex::new(None);
/// 미리 띄운 것이 곧바로 끝나거나 띄우지 못한 명령과 그 시각. 한동안 다시 띄우지 않는다
/// (로그인이 풀렸거나 모델 이름이 틀린 경우 1초마다 다시 띄우지 않게).
static FAILED: Mutex<Option<(Vec<String>, Instant)>> = Mutex::new(None);
/// 띄운 지 이 안에 끝나면 실패로 본다
const EARLY_EXIT: Duration = Duration::from_secs(30);
/// 실패한 명령을 다시 띄우기까지 기다리는 시간
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// 화면이 멈춰 있을 때(숨은 창) 실패한 명령을 다시 띄우기까지 기다리는 시간. 로그인이 풀린 채 쉬지 않고 띄우지 않게 길게 둔다
const RETRY_AFTER_HIDDEN: Duration = Duration::from_secs(10 * 60);
/// 숨은 창에서도 띄워 둘 CLI
static WANT: Mutex<Option<Runner>> = Mutex::new(None);

/// 띄워 둔 것이 지금 설정과 맞는지 가리는 값. Codex는 모델·추론 수준을 명령이 아니라 메시지로 주므로 함께 넣는다
fn key_of(r: &Runner) -> Vec<String> {
    let mut k = runner::expand_cmd_with(r, &r.session_cmd, "", "");
    k.push(r.model.clone());
    k.push(r.effort.clone());
    k
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Format {
    Agy,
    Claude,
    Codex,
}

fn format_of(r: &Runner) -> Format {
    match r.session_format.as_str() {
        "claude" => Format::Claude,
        "codex" => Format::Codex,
        _ => Format::Agy,
    }
}

/// Codex: 인사와 대화 열기. 권한은 보통 명령(`-s read-only`, `--ephemeral`)과 같게 하고, 승인을 묻지 않고 거부하게 한다
fn codex_hello(r: &Runner) -> String {
    let mut p = serde_json::json!({
        "sandbox": "read-only", "approvalPolicy": "never", "ephemeral": true, "cwd": runner::work_dir().to_string_lossy(),
    });
    if !r.model.is_empty() {
        p["model"] = r.model.clone().into();
    }
    let hello = serde_json::json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "cli-translator", "version": env!("CARGO_PKG_VERSION")}}});
    let open = serde_json::json!({"id": 2, "method": "thread/start", "params": p});
    format!("{hello}\n{{\"method\":\"initialized\"}}\n{open}\n")
}

/// Codex: 열린 대화에 번역할 글 보내기
fn codex_turn(r: &Runner, thread: &str, prompt: &str) -> serde_json::Value {
    let mut p = serde_json::json!({"threadId": thread, "input": [{"type": "text", "text": prompt}]});
    if !r.effort.is_empty() && !r.efforts_for_model().is_empty() {
        p["effort"] = r.effort.clone().into();
    }
    serde_json::json!({"id": 3, "method": "turn/start", "params": p})
}

/// Codex가 이 안에 대화를 열지 못하면 보통 방식으로 넘어간다
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);

fn failed_recently(key: &[String], wait: Duration) -> bool {
    matches!(&*FAILED.lock().unwrap(), Some((k, t)) if k == key && t.elapsed() < wait)
}

fn mark_failed(key: Vec<String>) {
    *FAILED.lock().unwrap() = Some((key, Instant::now()));
}
/// 번역 중에는 세션이 POOL 밖에 있으므로, 그동안 미리 띄우기가 하나 더 띄우지 않게 한다
/// (긴 글은 여럿이 동시에 번역하므로 수를 센다)
static BUSY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

fn take_ready(r: &Runner) -> Option<Session> {
    let key = key_of(r);
    let mut s = POOL.lock().unwrap().take()?;
    if s.key == key && s.alive() && s.last_used.elapsed() < max_idle(format_of(r)) {
        Some(s)
    } else {
        s.kill();
        None
    }
}

/// 고른 CLI가 띄워 두기를 쓰면 미리 띄운다. 이미 맞는 것이 있거나 번역 중이면 아무것도 하지 않는다.
pub fn prewarm(r: &Runner) {
    prewarm_with(r, RETRY_AFTER);
}

/// 화면이 그려질 때마다 지금 고른 CLI를 알린다. 창이 숨어 화면을 그리지 않는 동안에도 `keep_warm`이 이것을 띄워 둔다
pub fn want(r: Option<&Runner>) {
    let mut w = WANT.lock().unwrap();
    if w.as_ref().map(key_of) != r.map(key_of) {
        *w = r.cloned();
    }
    drop(w);
    if let Some(r) = r {
        prewarm(r);
    }
}

/// 오래 쉰 것을 새로 띄워 두는 스레드를 시작한다 (프로그램이 뜰 때 한 번)
pub fn keep_warm() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(10).min(max_idle(Format::Agy) / 2));
        let r = WANT.lock().unwrap().clone();
        if let Some(r) = r {
            prewarm_with(&r, RETRY_AFTER_HIDDEN);
        }
    });
}

fn prewarm_with(r: &Runner, retry_after: Duration) {
    if r.session_cmd.is_empty() || BUSY.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        return;
    }
    let key = key_of(r);
    let Ok(mut pool) = POOL.try_lock() else { return };
    if let Some(s) = pool.as_mut() {
        let alive = s.alive();
        if s.key == key && alive && s.last_used.elapsed() < max_idle(format_of(r)) {
            return;
        }
        if !alive && s.turns == 0 && s.started.elapsed() < EARLY_EXIT {
            mark_failed(s.key.clone());
        }
        pool.take().unwrap().kill();
    }
    if failed_recently(&key, retry_after) {
        return;
    }
    match Session::spawn(r) {
        Ok(s) => *pool = Some(s),
        Err(_) => mark_failed(key),
    }
}

/// 띄워 둔 것을 모두 끝낸다 (프로그램을 끝낼 때)
pub fn shutdown() {
    *WANT.lock().unwrap() = None;
    if let Ok(mut p) = POOL.lock() {
        if let Some(s) = p.take() {
            s.kill();
        }
    }
}

/// 띄워 둔 CLI로 한 번 번역한다. 실패하면 Err((오류, 보통 방식으로 다시 해 볼 만한지)).
/// 취소·시간 초과는 다시 하지 않는다(다시 하면 기다림이 두 배가 된다).
/// 나오는 대로 받는 CLI면 `partial(지금까지의 글)`을 부른다.
pub fn translate(r: &Runner, prompt: &str, timeout: Duration, cancel: &Cancel, partial: &mut dyn FnMut(&str)) -> std::result::Result<String, (anyhow::Error, bool)> {
    let res = translate_inner(r, prompt, timeout, cancel, partial);
    if once(r) {
        // 쓴 것은 버렸으므로(취소·실패 포함) 다음 번역을 위해 바로 새로 띄워 둔다
        prewarm(r);
    }
    res
}

/// 한 번 쓰고 버리는 CLI인지
pub fn once(r: &Runner) -> bool {
    format_of(r) != Format::Agy
}

/// 동시에 하나만 쓸 CLI인지. Codex는 짧은 동안 요청이 몰리면 서버가 429로 거절해 25초 넘게 지난 뒤 다시 한다.
/// app-server 셋을 함께 쓰면 잴 때마다 걸렸고(3번 중 3번), 하나만 쓰고 나머지를 `codex exec`로 하면 가끔 걸렸다(exec만 쓸 때도 가끔 걸린다)
pub fn one_at_a_time(r: &Runner) -> bool {
    format_of(r) == Format::Codex
}

/// CLI가 보낸 한 줄의 뜻
#[derive(Debug, PartialEq)]
enum Line {
    /// Codex: 대화가 열렸다 (대화 id)
    Opened(String),
    /// 새로 나온 글 조각 (어느 답의 것인지, 글). 답이 바뀌면 처음부터 다시 모은다
    Delta(String, String),
    /// Codex: 답 하나가 완성됐다
    Message(String),
    /// 끝: (글, 오류, 입력 토큰). Codex는 글이 비어 있고 마지막 Message가 결과다
    Done(std::result::Result<String, String>, u64),
    Other,
}

fn parse_line(f: Format, l: &str) -> Line {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else { return Line::Other };
    let text = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    match f {
        Format::Claude => match v["type"].as_str() {
            Some("stream_event") if v["event"]["delta"]["type"] == "text_delta" => Line::Delta(String::new(), text(&v["event"]["delta"]["text"])),
            Some("result") => {
                let t = text(&v["result"]);
                let ok = v["is_error"].as_bool() != Some(true) && !t.trim().is_empty();
                Line::Done(if ok { Ok(t) } else { Err(t) }, 0)
            }
            _ => Line::Other,
        },
        Format::Codex => {
            let p = &v["params"];
            if v["error"].is_object() && v["id"].is_number() {
                return Line::Done(Err(text(&v["error"]["message"])), 0);
            }
            if v["id"] == 2 && v["result"]["thread"]["id"].is_string() {
                return Line::Opened(text(&v["result"]["thread"]["id"]));
            }
            match v["method"].as_str() {
                Some("item/agentMessage/delta") => Line::Delta(text(&p["itemId"]), text(&p["delta"])),
                Some("item/completed") if p["item"]["type"] == "agentMessage" => Line::Message(text(&p["item"]["text"])),
                Some("turn/completed") => {
                    let t = &p["turn"];
                    Line::Done(if t["status"] == "completed" { Ok(String::new()) } else { Err(text(&t["error"]["message"])) }, 0)
                }
                _ => Line::Other,
            }
        }
        Format::Agy => {
            let u = &v["step_update"];
            if v["event"] == "result" {
                let v = &v["result"];
                let t = text(&v["response"]);
                let ok = v["status"] == "SUCCESS" && !t.trim().is_empty();
                Line::Done(if ok { Ok(t) } else { Err(text(&v["error"])) }, v["usage"]["input_tokens"].as_u64().unwrap_or(0))
            } else if v["event"] == "step_update" && u["step_type"] == "agent_response" && u["text_delta"].is_string() {
                Line::Delta(u["step_index"].to_string(), text(&u["text_delta"]))
            } else {
                Line::Other
            }
        }
    }
}

fn retry(e: anyhow::Error) -> (anyhow::Error, bool) {
    (e, true)
}
fn no_retry(e: anyhow::Error) -> (anyhow::Error, bool) {
    (e, false)
}

fn translate_inner(r: &Runner, prompt: &str, timeout: Duration, cancel: &Cancel, partial: &mut dyn FnMut(&str)) -> std::result::Result<String, (anyhow::Error, bool)> {
    BUSY.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let _busy = BusyGuard;
    let mut s = match take_ready(r) {
        Some(s) => s,
        None => Session::spawn(r).map_err(retry)?,
    };
    let f = format_of(r);
    // 앞 번역 뒤에 늦게 온 줄이 이번 답으로 읽히지 않게 비운다 (한 번만 쓰는 것은 앞 번역이 없고, Codex는 대화가 열렸다는 줄이 와 있을 수 있다)
    while f == Format::Agy && s.lines.try_recv().is_ok() {}
    cancel.set_pid(Some(s.child.id()));
    let first = match f {
        Format::Claude => Some(serde_json::json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": prompt}]}})),
        Format::Agy => Some(serde_json::json!({"event": "user", "message": {"content": prompt}})),
        // 대화가 열렸다는 줄을 받은 뒤에 보낸다
        Format::Codex => None,
    };
    let mut opened = first.is_some();
    if first.is_some_and(|m| writeln!(s.stdin, "{m}").and_then(|_| s.stdin.flush()).is_err()) {
        cancel.set_pid(None);
        s.kill();
        return Err(retry(anyhow::anyhow!("띄워 둔 CLI에 보내지 못했습니다")));
    }
    let start = Instant::now();
    let mut so_far = String::new();
    let mut so_far_of = String::new();
    let mut message = String::new();
    let (result, tokens) = loop {
        if cancel.is_cancelled() {
            cancel.set_pid(None);
            s.kill();
            return Err(no_retry(anyhow::anyhow!("취소됨")));
        }
        if start.elapsed() > timeout {
            cancel.set_pid(None);
            s.kill();
            return Err(no_retry(anyhow::anyhow!("시간 초과 ({}초)", timeout.as_secs())));
        }
        if !opened && start.elapsed() > OPEN_TIMEOUT {
            cancel.set_pid(None);
            s.kill();
            return Err(retry(anyhow::anyhow!("띄워 둔 CLI가 대화를 열지 못했습니다")));
        }
        match s.lines.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => match parse_line(f, &l) {
                Line::Opened(id) => {
                    opened = true;
                    // 쓰지 못했으면 CLI가 끝난 것이므로 아래에서 줄이 끊긴 것으로 알게 된다
                    let _ = writeln!(s.stdin, "{}", codex_turn(r, &id, prompt)).and_then(|_| s.stdin.flush());
                }
                Line::Delta(of, t) => {
                    if of != so_far_of {
                        so_far.clear();
                        so_far_of = of;
                    }
                    so_far.push_str(&t);
                    partial(&so_far);
                }
                Line::Message(t) => message = t,
                Line::Done(Ok(t), tokens) if t.is_empty() => {
                    let m = std::mem::take(&mut message);
                    break (if m.trim().is_empty() { Err("답이 비어 있습니다".to_string()) } else { Ok(m) }, tokens);
                }
                Line::Done(res, tokens) => break (res, tokens),
                Line::Other => {}
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                cancel.set_pid(None);
                if cancel.is_cancelled() {
                    return Err(no_retry(anyhow::anyhow!("취소됨")));
                }
                s.kill();
                return Err(retry(anyhow::anyhow!("띄워 둔 CLI가 끝났습니다")));
            }
        }
    };
    cancel.set_pid(None);
    let text = match result {
        Ok(t) => t,
        Err(e) => {
            s.kill();
            let e = runner::failure(r, "실패", &e);
            // 사용 한도에 걸렸으면 보통 방식으로 다시 해도 같다
            return Err(if runner::is_limit(&e) { no_retry(e) } else { retry(e) });
        }
    };
    if std::env::var_os("TRANSLATOR_DEBUG").is_some() {
        eprintln!("  [띄워 두기] {}번째, 입력 토큰 {}, 답 {:.1}초", s.turns + 1, tokens, start.elapsed().as_secs_f32());
    }
    if f != Format::Agy {
        s.kill();
        return Ok(runner::clean(&text));
    }
    s.turns += 1;
    s.last_used = Instant::now();
    if s.turns >= MAX_TURNS || tokens >= MAX_INPUT_TOKENS {
        // 쌓인 대화를 버리고, 다음 번역이 기다리지 않게 바로 새로 띄워 둔다
        s.kill();
        let mut pool = POOL.lock().unwrap();
        if pool.is_none() {
            *pool = Session::spawn(r).ok();
        }
    } else {
        let mut pool = POOL.lock().unwrap();
        if pool.is_none() {
            *pool = Some(s);
        } else {
            // 동시에 번역하던 다른 것이 먼저 자리를 차지했다
            s.kill();
        }
    }
    Ok(runner::clean(&text))
}

/// 프로그램이 갑자기 끝나도 띄워 둔 CLI가 남지 않게, 닫히면 안의 프로세스를 끝내는 작업 묶음에 넣는다.
#[cfg(windows)]
pub(crate) struct Job(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
unsafe impl Send for Job {}
#[cfg(windows)]
impl Job {
    pub(crate) fn attach(child: &Child) -> Self {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if !h.is_null() {
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(h, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of_val(&info) as u32);
                AssignProcessToJobObject(h, child.as_raw_handle() as _);
            }
            Job(h)
        }
    }
}
#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lines_of_each_cli() {
        let c = |l: &str| parse_line(Format::Claude, l);
        assert_eq!(c(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"안녕"}}}"#), Line::Delta("".into(), "안녕".into()));
        assert_eq!(c(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"x"}}}"#), Line::Other);
        assert_eq!(c(r#"{"type":"result","is_error":false,"result":"끝"}"#), Line::Done(Ok("끝".into()), 0));
        assert_eq!(c(r#"{"type":"result","is_error":true,"result":"한도"}"#), Line::Done(Err("한도".into()), 0));

        let a = |l: &str| parse_line(Format::Agy, l);
        assert_eq!(a(r#"{"event":"result","result":{"status":"SUCCESS","response":"끝","usage":{"input_tokens":7}}}"#), Line::Done(Ok("끝".into()), 7));
        assert_eq!(a(r#"{"event":"step_update","step_update":{"step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"가"}}"#), Line::Delta("1".into(), "가".into()));
        assert_eq!(a(r#"{"event":"step_update","step_update":{"step_index":0,"state":"DONE","step_type":"user_input"}}"#), Line::Other);
        assert_eq!(a("not json"), Line::Other);

        let x = |l: &str| parse_line(Format::Codex, l);
        assert_eq!(x(r#"{"id":2,"result":{"thread":{"id":"t1"}}}"#), Line::Opened("t1".into()));
        assert_eq!(x(r#"{"id":2,"error":{"code":-1,"message":"모델 없음"}}"#), Line::Done(Err("모델 없음".into()), 0));
        assert_eq!(x(r#"{"method":"item/agentMessage/delta","params":{"itemId":"m1","delta":"가"}}"#), Line::Delta("m1".into(), "가".into()));
        assert_eq!(x(r#"{"method":"item/completed","params":{"item":{"type":"agentMessage","text":"가나"}}}"#), Line::Message("가나".into()));
        assert_eq!(x(r#"{"method":"item/completed","params":{"item":{"type":"reasoning"}}}"#), Line::Other);
        assert_eq!(x(r#"{"method":"turn/completed","params":{"turn":{"status":"completed"}}}"#), Line::Done(Ok("".into()), 0));
        assert_eq!(x(r#"{"method":"turn/completed","params":{"turn":{"status":"failed","error":{"message":"한도"}}}}"#), Line::Done(Err("한도".into()), 0));
    }

    #[test]
    fn codex_opens_read_only_and_key_follows_model() {
        let c = crate::config::Config::default();
        let mut r = c.runners.iter().find(|r| r.id == "codex").unwrap().clone();
        let open: serde_json::Value = serde_json::from_str(codex_hello(&r).lines().nth(2).unwrap()).unwrap();
        assert_eq!(open["params"]["sandbox"], "read-only");
        assert_eq!(open["params"]["approvalPolicy"], "never");
        assert_eq!(open["params"]["ephemeral"], true);
        assert_eq!(open["params"]["model"], r.model.as_str());
        let k = key_of(&r);
        r.effort = "high".into();
        assert_ne!(k, key_of(&r));
    }
}
