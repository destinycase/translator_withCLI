//! Windows 시작 때 자동 실행. 이 사용자의 시작 프로그램 목록(HKCU\...\Run)에 이 실행 파일을 적거나 지운다.
//! 자동 실행으로 뜰 때는 `--hidden`을 붙여 창 없이 트레이에서 시작한다.

const VALUE: &str = "translator_withCLI";
#[cfg(windows)]
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub const HIDDEN_ARG: &str = "--hidden";

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 지금 실행 파일로 적을 값
fn command_line() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" {HIDDEN_ARG}", exe.display()))
}

/// 시작 프로그램 목록에 적힌 값
#[cfg(windows)]
fn read() -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    unsafe {
        let mut size: u32 = 0;
        let key = wide(RUN_KEY);
        let name = wide(VALUE);
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) != 0 {
            return None;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

pub fn is_enabled() -> bool {
    #[cfg(windows)]
    return read().is_some();
    #[allow(unreachable_code)]
    false
}

/// 켜거나 끈다. 실패하면 Err(알림 글)
pub fn set(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Registry::*;
        let key = wide(RUN_KEY);
        let name = wide(VALUE);
        let rc = if on {
            let v = wide(&command_line().ok_or("실행 파일 위치를 알 수 없습니다")?);
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr() as *const _, (v.len() * 2) as u32)
        } else {
            let rc = RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
            if rc == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND { 0 } else { rc }
        };
        if rc != 0 {
            return Err(format!("시작 프로그램 목록을 바꾸지 못했습니다 (오류 {rc})"));
        }
    }
    Ok(())
}

/// 켜져 있는데 실행 파일을 옮겼으면 지금 위치로 다시 적는다
pub fn refresh_path() {
    #[cfg(windows)]
    if let (Some(cur), Some(want)) = (read(), command_line()) {
        if cur != want {
            let _ = set(true);
        }
    }
}
