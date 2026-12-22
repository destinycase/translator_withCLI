//! 창 보이기·숨기기와 다시 그리기. 숨긴 창은 egui가 다시 그리지 않으므로 Win32로 직접 다룬다.
//!
//! 숨은 창에는 egui의 다시 그리기를 예약하지 않는다. eframe(0.33)은 그릴 때가 되면 쉬지 않고 돌며 창이 그려지기를
//! 기다리는데, Windows는 숨은 창에 그리기 신호를 보내지 않아서 창을 다시 열 때까지 CPU 코어 하나를 다 쓴다.
//! 그래서 다시 그리기는 모두 `wake`와 `repaint_after`로 하고, 숨은 창에는 그리기 신호를 직접 보낸다.
//! egui 안에서 예약하는 것도 있으므로, 숨어 있는 동안은 `settle_hidden`이 eframe을 쉬는 상태로 되돌린다.
//! 트레이·단축키 처리기는 화면 스레드 밖에서 불리므로 창 핸들을 원자 값으로 나눠 갖는다.

use eframe::egui;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

static HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_hwnd(h: isize) {
    if HWND.swap(h, Ordering::Relaxed) == 0 {
        std::thread::spawn(settle_hidden);
    }
}

/// 다른 스레드에서 할 일이 생겼을 때 화면을 깨운다. 숨어 있어도 처리된다
pub fn wake(ctx: &egui::Context) {
    if is_visible() {
        ctx.request_repaint();
    } else {
        paint_hidden();
    }
}

/// 잠시 뒤 다시 그린다. 숨어 있으면 예약하지 않는다
pub fn repaint_after(ctx: &egui::Context, d: Duration) {
    if is_visible() {
        ctx.request_repaint_after(d);
    }
}

/// 숨은 창에 그리기 신호를 한 번 보낸다
fn paint_hidden() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_PAINT};
        let h = HWND.load(Ordering::Relaxed);
        if h != 0 {
            PostMessageW(h as windows_sys::Win32::Foundation::HWND, WM_PAINT, 0, 0);
        }
    }
}

/// 숨어 있는 동안 eframe을 쉬는 상태로 되돌린다. 숨기 전에 예약된 다시 그리기나, 숨은 창을 한 번 그렸을 때
/// egui가 스스로 예약하는 것이 뒤늦게 때가 되어도 0.25초 안에 멈춘다
fn settle_hidden() {
    loop {
        std::thread::sleep(Duration::from_millis(250));
        if !is_visible() {
            rest();
        }
    }
}

/// eframe의 이벤트 고리에 "입력 장치가 빠졌다"는 빈 이벤트를 보낸다. eframe은 이 이벤트로 아무것도 하지 않고,
/// 처리한 뒤 쉬는 상태로 돌아간다(그리지 않으므로 새 예약이 생기지 않는다)
fn rest() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{HWND as Handle, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetClassNameW, GetWindowThreadProcessId, PostMessageW, GIDC_REMOVAL, WM_INPUT_DEVICE_CHANGE};
        // winit이 창이 아닌 이벤트를 받으려고 화면 스레드에 하나 만드는, 화면에 나오지 않는 창
        unsafe extern "system" fn post(h: Handle, _: LPARAM) -> i32 {
            let mut name = [0u16; 64];
            let n = GetClassNameW(h, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
            if String::from_utf16_lossy(&name[..n]) == "Winit Thread Event Target" {
                PostMessageW(h, WM_INPUT_DEVICE_CHANGE, GIDC_REMOVAL as usize, 0);
                return 0;
            }
            1
        }
        let h = HWND.load(Ordering::Relaxed);
        if h != 0 {
            let thread = GetWindowThreadProcessId(h as Handle, std::ptr::null_mut());
            EnumThreadWindows(thread, Some(post), 0);
        }
    }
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
