//! 트레이 아이콘과 메뉴

use crate::hotkey::Trigger;
use std::sync::mpsc::Sender;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// 32×32 아이콘을 코드로 그린다(파란 둥근 사각형 안에 흰 글자 모양 두 줄).
fn icon() -> Icon {
    let n = 32u32;
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let i = ((y * n + x) * 4) as usize;
            let (fx, fy) = (x as f32 - 15.5, y as f32 - 15.5);
            // 둥근 사각형
            let d = (fx.abs() - 11.0).max(0.0).hypot((fy.abs() - 11.0).max(0.0));
            if d > 4.0 {
                continue;
            }
            let mut c = [37u8, 99, 235, 255];
            // 위 줄: 가로획 "A", 아래 줄: 짧은 가로획 "가" 느낌의 막대 두 개
            let bar1 = (8..=23).contains(&x) && (9..=11).contains(&y) || (14..=17).contains(&x) && (9..=17).contains(&y);
            let bar2 = (8..=23).contains(&x) && (20..=22).contains(&y);
            if bar1 || bar2 {
                c = [255, 255, 255, 255];
            }
            rgba[i..i + 4].copy_from_slice(&c);
        }
    }
    Icon::from_rgba(rgba, n, n).expect("tray icon")
}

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
