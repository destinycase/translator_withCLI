//! 띄워 둔 CLI로 번역하기 (지금은 Antigravity).
//!
//! agy는 실행할 때마다 로그인 확인·모델 목록 받기에 약 4초를 쓴다. `--input-format stream-json`으로
//! 한 번 띄워 두고 번역마다 한 줄씩 보내면 그 시간이 없어진다. 대화가 쌓이면 말투가 굳고 보내는 양이
//! 늘므로 정해진 횟수·토큰·쉰 시간을 넘으면 버리고 새로 띄운다.

use crate::config::Runner;
use crate::runner::{self, Cancel};
use anyhow::{bail, Context, Result};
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
        Ok(Self { key, child, stdin, lines, turns: 0, last_used: Instant::now(), #[cfg(windows)] _job: job })
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn kill(mut self) {
        runner::kill_tree(self.child.id());
        let _ = self.child.wait();
    }
}

static POOL: Mutex<Option<Session>> = Mutex::new(None);
/// 번역 중에는 세션이 POOL 밖에 있으므로, 그동안 미리 띄우기가 하나 더 띄우지 않게 한다
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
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
    if r.session_cmd.is_empty() || BUSY.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let key = runner::expand_cmd_with(r, &r.session_cmd, "", "");
    let Ok(mut pool) = POOL.try_lock() else { return };
    if let Some(s) = pool.as_mut() {
        if s.key == key && s.alive() && s.last_used.elapsed() < MAX_IDLE {
            return;
        }
        pool.take().unwrap().kill();
    }
    if let Ok(s) = Session::spawn(r) {
        *pool = Some(s);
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

/// 띄워 둔 CLI로 한 번 번역한다. 실패하면 Err (부르는 쪽이 보통 방식으로 다시 한다).
pub fn translate(r: &Runner, prompt: &str, timeout: Duration, cancel: &Cancel) -> Result<String> {
    BUSY.store(true, std::sync::atomic::Ordering::SeqCst);
    let _busy = BusyGuard;
    let mut s = match take_ready(r) {
        Some(s) => s,
        None => Session::spawn(r)?,
    };
    cancel.set_pid(Some(s.child.id()));
    let msg = serde_json::json!({"event": "user", "message": {"content": prompt}});
    if writeln!(s.stdin, "{msg}").and_then(|_| s.stdin.flush()).is_err() {
        cancel.set_pid(None);
        s.kill();
        bail!("띄워 둔 CLI에 보내지 못했습니다");
    }
    let start = Instant::now();
    let result = loop {
        if cancel.is_cancelled() {
            cancel.set_pid(None);
            s.kill();
            bail!("취소됨");
        }
        if start.elapsed() > timeout {
            cancel.set_pid(None);
            s.kill();
            bail!("시간 초과 ({}초)", timeout.as_secs());
        }
        match s.lines.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
                if v["event"] == "result" {
                    break v["result"].clone();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                cancel.set_pid(None);
                if cancel.is_cancelled() {
                    bail!("취소됨");
                }
                s.kill();
                bail!("띄워 둔 CLI가 끝났습니다");
            }
        }
    };
    cancel.set_pid(None);
    let text = result["response"].as_str().unwrap_or_default().to_string();
    if result["status"] != "SUCCESS" || text.trim().is_empty() {
        let err = result["error"].as_str().unwrap_or_default().to_string();
        s.kill();
        bail!("{} 실패: {}", r.name, err);
    }
    if std::env::var_os("TRANSLATOR_DEBUG").is_some() {
        eprintln!("  [띄워 두기] {}번째, 입력 토큰 {}, 답 {:.1}초", s.turns + 1, result["usage"]["input_tokens"], start.elapsed().as_secs_f32());
    }
    s.turns += 1;
    s.last_used = Instant::now();
    let tokens = result["usage"]["input_tokens"].as_u64().unwrap_or(0);
    if s.turns >= MAX_TURNS || tokens >= MAX_INPUT_TOKENS {
        // 쌓인 대화를 버리고, 다음 번역이 기다리지 않게 바로 새로 띄워 둔다
        s.kill();
        if let Ok(n) = Session::spawn(r) {
            *POOL.lock().unwrap() = Some(n);
        }
    } else {
        *POOL.lock().unwrap() = Some(s);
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
