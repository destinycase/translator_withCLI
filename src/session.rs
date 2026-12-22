//! 띄워 둔 CLI로 번역하기 (Claude, Antigravity).
//!
//! CLI는 실행할 때마다 준비 시간을 쓴다(Claude 약 1초, agy 약 4초). 미리 띄워 두고 글을 한 줄(JSON)로 보내면 그 시간이 없어진다.
//! - Claude(`session_format` = "claude"): 한 번 쓰면 버리고 바로 새로 띄운다. 앞 번역이 섞이지 않는다. 나오는 대로 글을 받는다.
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
pub const MAX_IDLE: Duration = Duration::from_secs(20 * 60);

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
        let key = runner::expand_cmd_with(r, &r.session_cmd, "", "");
        let (program, args) = key.split_first().context("띄워 둘 명령이 비어 있습니다")?;
        let mut c = runner::command_for(program, args)?;
        c.current_dir(runner::work_dir())
            .envs(&r.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().with_context(|| format!("{} 띄우기 실패", r.name))?;
        #[cfg(windows)]
        let job = Job::attach(&child);
        let stdin = child.stdin.take().context("stdin")?;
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
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

fn failed_recently(key: &[String]) -> bool {
    matches!(&*FAILED.lock().unwrap(), Some((k, t)) if k == key && t.elapsed() < RETRY_AFTER)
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
    let key = runner::expand_cmd_with(r, &r.session_cmd, "", "");
    let mut s = POOL.lock().unwrap().take()?;
    if s.key == key && s.alive() && s.last_used.elapsed() < MAX_IDLE {
        Some(s)
    } else {
        s.kill();
        None
    }
}

/// 고른 CLI가 띄워 두기를 쓰면 미리 띄운다. 이미 맞는 것이 있거나 번역 중이면 아무것도 하지 않는다.
pub fn prewarm(r: &Runner) {
    if r.session_cmd.is_empty() || BUSY.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        return;
    }
    let key = runner::expand_cmd_with(r, &r.session_cmd, "", "");
    let Ok(mut pool) = POOL.try_lock() else { return };
    if let Some(s) = pool.as_mut() {
        let alive = s.alive();
        if s.key == key && alive && s.last_used.elapsed() < MAX_IDLE {
            return;
        }
        if !alive && s.turns == 0 && s.started.elapsed() < EARLY_EXIT {
            mark_failed(s.key.clone());
        }
        pool.take().unwrap().kill();
    }
    if failed_recently(&key) {
        return;
    }
    match Session::spawn(r) {
        Ok(s) => *pool = Some(s),
        Err(_) => mark_failed(key),
    }
}

/// 띄워 둔 것을 모두 끝낸다 (프로그램을 끝낼 때)
pub fn shutdown() {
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
    r.session_format == "claude"
}

/// CLI가 보낸 한 줄의 뜻
#[derive(Debug, PartialEq)]
enum Line {
    /// 새로 나온 글 조각
    Delta(String),
    /// 끝: (글, 오류, 입력 토큰)
    Done(std::result::Result<String, String>, u64),
    Other,
}

fn parse_line(claude: bool, l: &str) -> Line {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else { return Line::Other };
    let text = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
    if claude {
        match v["type"].as_str() {
            Some("stream_event") if v["event"]["delta"]["type"] == "text_delta" => Line::Delta(text(&v["event"]["delta"]["text"])),
            Some("result") => {
                let t = text(&v["result"]);
                let ok = v["is_error"].as_bool() != Some(true) && !t.trim().is_empty();
                Line::Done(if ok { Ok(t) } else { Err(t) }, 0)
            }
            _ => Line::Other,
        }
    } else if v["event"] == "result" {
        let v = &v["result"];
        let t = text(&v["response"]);
        let ok = v["status"] == "SUCCESS" && !t.trim().is_empty();
        Line::Done(if ok { Ok(t) } else { Err(text(&v["error"])) }, v["usage"]["input_tokens"].as_u64().unwrap_or(0))
    } else {
        Line::Other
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
    // 앞 번역 뒤에 늦게 온 줄이 이번 답으로 읽히지 않게 비운다
    while s.lines.try_recv().is_ok() {}
    cancel.set_pid(Some(s.child.id()));
    let claude = once(r);
    let msg = if claude {
        serde_json::json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": prompt}]}})
    } else {
        serde_json::json!({"event": "user", "message": {"content": prompt}})
    };
    if writeln!(s.stdin, "{msg}").and_then(|_| s.stdin.flush()).is_err() {
        cancel.set_pid(None);
        s.kill();
        return Err(retry(anyhow::anyhow!("띄워 둔 CLI에 보내지 못했습니다")));
    }
    let start = Instant::now();
    let mut so_far = String::new();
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
        match s.lines.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => match parse_line(claude, &l) {
                Line::Delta(t) => {
                    so_far.push_str(&t);
                    partial(&so_far);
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
            return Err(retry(anyhow::anyhow!("{} 실패: {}", r.name, e)));
        }
    };
    if std::env::var_os("TRANSLATOR_DEBUG").is_some() {
        eprintln!("  [띄워 두기] {}번째, 입력 토큰 {}, 답 {:.1}초", s.turns + 1, tokens, start.elapsed().as_secs_f32());
    }
    if claude {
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
struct Job(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
unsafe impl Send for Job {}
#[cfg(windows)]
impl Job {
    fn attach(child: &Child) -> Self {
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
    fn parses_lines_of_both_clis() {
        let d = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"안녕"}}}"#;
        assert_eq!(parse_line(true, d), Line::Delta("안녕".into()));
        let think = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"x"}}}"#;
        assert_eq!(parse_line(true, think), Line::Other);
        assert_eq!(parse_line(true, r#"{"type":"result","is_error":false,"result":"끝"}"#), Line::Done(Ok("끝".into()), 0));
        assert_eq!(parse_line(true, r#"{"type":"result","is_error":true,"result":"한도"}"#), Line::Done(Err("한도".into()), 0));
        let a = r#"{"event":"result","result":{"status":"SUCCESS","response":"끝","usage":{"input_tokens":7}}}"#;
        assert_eq!(parse_line(false, a), Line::Done(Ok("끝".into()), 7));
        assert_eq!(parse_line(false, "not json"), Line::Other);
    }
}
