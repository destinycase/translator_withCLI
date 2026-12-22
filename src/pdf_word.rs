//! PC에 설치된 Word로 PDF를 Word 문서로 바꾼다. 그림·표·배치가 대체로 남는다.
//!
//! 창 없는 PowerShell이 Word를 숨겨서 띄우고(`pdf_to_docx.ps1`), 다 되면 끈다. PDF는 PC 밖으로 나가지 않는다.
//! 사용자가 열어 둔 Word와는 따로 뜬다. 멈추면 여기서 띄운 Word만 끈다.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const TIMEOUT: Duration = Duration::from_secs(180);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, PartialEq)]
pub enum Error {
    /// Word가 설치되어 있지 않다
    NoWord,
    Failed,
}

/// PDF를 바꾼 docx의 내용
pub fn to_docx(pdf: &Path) -> Result<Vec<u8>, Error> {
    // 변환 부품(PDFREFLOW)은 하나를 함께 쓰므로 한 번에 하나씩 한다
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join("translator_withCLI-pdf");
    clean_old(&root);
    // 고유한 이름의 사본으로 연다. Word는 전에 열다 실패한 파일 이름을 기억해 두고 확인 창을 띄운다
    let id = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = root.join(format!("{}-{id}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|_| Error::Failed)?;
    let r = convert(pdf, &dir, id);
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn convert(pdf: &Path, dir: &Path, id: u128) -> Result<Vec<u8>, Error> {
    use std::os::windows::process::CommandExt;
    let (src, out): (PathBuf, PathBuf) = (dir.join(format!("{id}.pdf")), dir.join(format!("{id}.docx")));
    std::fs::copy(pdf, &src).map_err(|_| Error::Failed)?;
    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("pdf_to_docx.ps1")])
        .env("TW_PDF", &src)
        .env("TW_DOCX", &out)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| Error::Failed)?;
    // 스크립트가 알려 주는 창 번호로, 멈췄을 때 끌 Word를 안다
    let word: Arc<Mutex<u32>> = Arc::default();
    if let Some(o) = child.stdout.take() {
        let word = word.clone();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(o).lines().map_while(Result::ok) {
                if let Ok(hwnd) = line.trim().parse::<isize>() {
                    let mut pid = 0u32;
                    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd as _, &mut pid) };
                    *word.lock().unwrap() = pid;
                }
            }
        });
    }
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                stop_word(*word.lock().unwrap(), started.elapsed());
                return Err(Error::Failed);
            }
        }
    };
    match status.code() {
        Some(0) => std::fs::read(&out).map_err(|_| Error::Failed),
        Some(3) => Err(Error::NoWord),
        _ => Err(Error::Failed),
    }
}

/// 여기서 띄운 Word와, 그 뒤에 뜬 변환 부품을 끈다. 남으면 다음 변환까지 막는다
fn stop_word(pid: u32, age: Duration) {
    use std::os::windows::process::CommandExt;
    let script = format!(
        "$t=(Get-Date).AddSeconds(-{}); Get-Process WINWORD -EA 0 | ? Id -eq {pid} | Stop-Process -Force; Get-Process PDFREFLOW -EA 0 | ? StartTime -ge $t | Stop-Process -Force",
        age.as_secs() + 1
    );
    let _ = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).status();
}

/// 변환 중에 프로그램이 꺼져 남은 사본(하루 지난 것)을 지운다
fn clean_old(root: &Path) {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(86400));
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}
