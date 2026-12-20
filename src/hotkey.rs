//! 전역 단축키와 Ctrl+C 두 번 감지

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub enum Trigger {
    /// 클립보드 글을 번역
    Clipboard,
    /// 창 보이기
    Show,
    /// 번역 기록 열기
    History,
    /// 프로그램 끝내기
    Quit,
}

/// Ctrl+C 두 번 감지기. 다른 프로그램의 Ctrl+C를 막지 않도록 키 상태만 살핀다(훅을 걸지 않음).
pub struct DoubleCopy {
    pub enabled: Arc<AtomicBool>,
    pub window_ms: Arc<AtomicU64>,
}

impl DoubleCopy {
    pub fn start(tx: Sender<Trigger>, wake: impl Fn() + Send + 'static, enabled: bool, window_ms: u64) -> Self {
        let en = Arc::new(AtomicBool::new(enabled));
        let ms = Arc::new(AtomicU64::new(window_ms));
        #[cfg(windows)]
        {
            let en = en.clone();
            let ms = ms.clone();
            std::thread::spawn(move || {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
                let down = |vk: i32| unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 };
                let mut c_was_down = false;
                let mut last: Option<Instant> = None;
                loop {
                    std::thread::sleep(Duration::from_millis(15));
                    if !en.load(Ordering::Relaxed) {
                        last = None;
                        continue;
                    }
                    let c_down = down(b'C' as i32);
                    if c_down && !c_was_down && down(VK_CONTROL as i32) {
                        let now = Instant::now();
                        match last {
                            Some(t) if now.duration_since(t) <= Duration::from_millis(ms.load(Ordering::Relaxed)) => {
                                last = None;
                                // 두 번째 복사가 클립보드에 들어갈 시간을 준다
                                std::thread::sleep(Duration::from_millis(150));
                                crate::window::show();
                                let _ = tx.send(Trigger::Clipboard);
                                wake();
                            }
                            _ => last = Some(now),
                        }
                    }
                    c_was_down = c_down;
                }
            });
        }
        #[cfg(not(windows))]
        let _ = (tx, wake);
        Self { enabled: en, window_ms: ms }
    }
}

/// 지금 Ctrl과 V가 함께 눌려 있는지 (창이 앞에 있을 때 이미지 붙여넣기 감지용)
pub fn ctrl_v_down() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
        let down = |vk: i32| unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 };
        down(VK_CONTROL as i32) && down(b'V' as i32)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
