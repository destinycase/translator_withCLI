//! 트레이 아이콘과 메뉴

use crate::hotkey::Trigger;
use std::sync::mpsc::Sender;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// 트레이 아이콘: assets/icon/make_icon.py가 만든 32×32 RGBA (S2 시안)
fn icon() -> Icon {
    Icon::from_rgba(include_bytes!("../assets/icon/icon-32.rgba").to_vec(), 32, 32).expect("tray icon")
}

/// 정상 끝내기(on_exit)가 시작됐는지. 시작했으면 강제 끝내기가 저장을 자르지 않게 기다린다
pub static EXITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct Tray {
    _icon: TrayIcon,
}

/// 트레이를 만든다. 메뉴·아이콘 이벤트는 다른 스레드에서 오므로 창은 Win32로 바로 띄우고 신호를 보낸다.
pub fn create(tx: Sender<Trigger>, wake: impl Fn() + Send + Sync + Clone + 'static) -> anyhow::Result<Tray> {
    let open = MenuItem::new("열기", true, None);
    let clip = MenuItem::new("클립보드 번역", true, None);
    let history = MenuItem::new("번역 기록", true, None);
    let quit = MenuItem::new("끝내기", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &clip, &history, &PredefinedMenuItem::separator(), &quit])?;
    let (open_id, clip_id, history_id, quit_id) = (open.id().clone(), clip.id().clone(), history.id().clone(), quit.id().clone());

    let icon = TrayIconBuilder::new()
        .with_tooltip(concat!("CLI 번역기 v", env!("CARGO_PKG_VERSION")))
        .with_icon(icon())
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;

    {
        let tx = tx.clone();
        let wake = wake.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            let t = if e.id == open_id {
                Trigger::Show
            } else if e.id == clip_id {
                Trigger::Clipboard
            } else if e.id == history_id {
                Trigger::History
            } else if e.id == quit_id {
                Trigger::Quit
            } else {
                return;
            };
            if !matches!(t, Trigger::Quit) {
                crate::window::show();
            }
            let _ = tx.send(t);
            wake();
            if matches!(t, Trigger::Quit) {
                // 화면이 숨어 있어 신호를 못 받을 때를 대비한 끝내기
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    if EXITING.load(std::sync::atomic::Ordering::SeqCst) {
                        // 정상으로 끝나는 중: 설정·창 상태를 다 쓸 시간을 더 준다
                        std::thread::sleep(std::time::Duration::from_secs(5));
                    }
                    crate::session::shutdown();
                    std::process::exit(0);
                });
            }
        }));
    }
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            if crate::window::is_visible() {
                crate::window::hide();
            } else {
                crate::window::show();
                let _ = tx.send(Trigger::Show);
            }
            wake();
        }
    }));
    Ok(Tray { _icon: icon })
}
