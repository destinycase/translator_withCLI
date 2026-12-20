//! 하나만 실행하기. 이미 실행 중이면 그 창을 불러오라고 알리고 새 프로그램은 끝난다.
//!
//! 이름 붙은 뮤텍스로 실행 중인지 알고, 이름 붙은 이벤트로 "창을 보여 달라"를 알린다.
//! 먼저 뜬 프로그램은 이벤트를 기다리는 스레드를 두고, 신호가 오면 창을 Win32로 보인다
//! (트레이에 숨은 창은 egui가 그리지 않으므로 화면 스레드에 맡길 수 없다).

#[cfg(windows)]
use windows_sys::Win32::{Foundation::*, System::Threading::*};

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const MUTEX: &str = "Local\\translator_withCLI.single";
const EVENT: &str = "Local\\translator_withCLI.show";

/// 첫 실행이면 참. 이미 실행 중이면 그 창을 불러오라고 알리고 거짓.
/// 뮤텍스 핸들은 프로그램이 끝날 때까지 열어 둔다(닫히면 다음 실행이 첫 실행이 된다).
pub fn acquire(show_existing: bool) -> bool {
    #[cfg(windows)]
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, wide(MUTEX).as_ptr());
        if m.is_null() {
            return true; // 알 수 없으면 막지 않는다
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !show_existing {
                // 자동 실행(--hidden)으로 또 뜬 경우: 있는 창을 띄우지 않고 조용히 끝난다
                CloseHandle(m);
                return false;
            }
            // 방금 사용자가 띄운 이 프로그램이 앞 창이므로, 먼저 뜬 프로그램이 창을 앞으로 가져올 수 있게 허락한다
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
            let e = OpenEventW(EVENT_MODIFY_STATE, 0, wide(EVENT).as_ptr());
            if !e.is_null() {
                SetEvent(e);
                CloseHandle(e);
            }
            CloseHandle(m);
            return false;
        }
        let _ = m; // 닫지 않고 둔다
    }
    true
}

/// 먼저 뜬 프로그램: 다른 실행이 보낸 "창을 보여 달라"를 기다린다.
pub fn listen(wake: impl Fn() + Send + 'static) {
    #[cfg(windows)]
    unsafe {
        let e = CreateEventW(std::ptr::null(), 0, 0, wide(EVENT).as_ptr());
        if e.is_null() {
            return;
        }
        let e = e as isize;
        std::thread::spawn(move || loop {
            if WaitForSingleObject(e as HANDLE, INFINITE) != WAIT_OBJECT_0 {
                break;
            }
            crate::window::show();
            wake();
        });
    }
}
