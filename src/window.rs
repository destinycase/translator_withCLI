//! 창 보이기·숨기기. 숨긴 창은 egui가 다시 그리지 않으므로 Win32로 직접 다룬다.
//! 트레이·단축키 처리기는 화면 스레드 밖에서 불리므로 창 핸들을 원자 값으로 나눠 갖는다.

use std::sync::atomic::{AtomicIsize, Ordering};

static HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_hwnd(h: isize) {
    HWND.store(h, Ordering::Relaxed);
}

pub fn show() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
        let h = HWND.load(Ordering::Relaxed);
        if h == 0 {
            return;
        }
        let hwnd = h as windows_sys::Win32::Foundation::HWND;
        ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
        SetForegroundWindow(hwnd);
    }
}

pub fn hide() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        let h = HWND.load(Ordering::Relaxed);
        if h != 0 {
            ShowWindow(h as windows_sys::Win32::Foundation::HWND, SW_HIDE);
        }
    }
}

pub fn is_visible() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        let h = HWND.load(Ordering::Relaxed);
        return h != 0 && IsWindowVisible(h as windows_sys::Win32::Foundation::HWND) != 0;
    }
    #[allow(unreachable_code)]
    true
}
