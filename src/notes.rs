//! 업데이트 노트: `assets/update_notes.json`을 안정 버전마다 탭 하나로 보여 주는 팝업 (설정의 단추로 연다)

use crate::theme;
use eframe::egui;
use std::sync::OnceLock;

#[derive(serde::Deserialize)]
struct Notes {
    /// 새 버전부터
    notes: Vec<Note>,
}

#[derive(serde::Deserialize)]
struct Note {
    /// 안정 버전 (x.y.1). 아직 선언하지 않았으면 다음에 선언할 번호
    version: String,
    sections: Vec<Section>,
}

#[derive(serde::Deserialize)]
struct Section {
    head: String,
    items: Vec<String>,
}

fn notes() -> &'static [Note] {
    static NOTES: OnceLock<Notes> = OnceLock::new();
    &NOTES.get_or_init(|| serde_json::from_str(include_str!("../assets/update_notes.json")).unwrap_or(Notes { notes: vec![] })).notes
}

/// "1.1.14"에서 앞의 두 숫자
fn line(version: &str) -> (u32, u32) {
    let mut n = version.split('.').map(|x| x.parse().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

/// 탭 이름. 아직 안정 버전으로 나오지 않은 노트는 지금 버전의 것이다
fn tab_label(note: &str, current: &str) -> String {
    if line(note) > line(current) {
        format!("지금 버전 ({current})")
    } else {
        note.to_string()
    }
}

/// 탭 이름과 그 탭에 보일 노트. 셋째 탭부터는 하나로 모아 지난 버전을 한 번에 보인다
fn tabs<'a>(notes: &'a [Note], current: &str) -> Vec<(String, &'a [Note])> {
    let (recent, old) = notes.split_at(notes.len().min(2));
    let mut tabs: Vec<_> = recent.iter().map(|n| (tab_label(&n.version, current), std::slice::from_ref(n))).collect();
    if !old.is_empty() {
        tabs.push(("이전 버전".into(), old));
    }
    tabs
}

/// 업데이트 노트 팝업. 고른 탭은 `tab`에 둔다. 닫으면 거짓을 돌려준다
pub fn popup(ctx: &egui::Context, tab: &mut usize) -> bool {
    let mut open = true;
    let screen = ctx.content_rect().size();
    let size = egui::vec2((screen.x - 80.0).clamp(280.0, 600.0), (screen.y - 100.0).clamp(200.0, 560.0));
    let frame = egui::Frame::popup(&ctx.style()).inner_margin(theme::EDGE + 4);
    let modal = egui::Modal::new("update_notes".into()).frame(frame).show(ctx, |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        theme::header(ui, "업데이트 노트", "새로워진 점", |ui| {
            if ui.button("닫기").clicked() {
                open = false;
            }
        });
        let tabs = tabs(notes(), env!("CARGO_PKG_VERSION"));
        ui.horizontal_wrapped(|ui| {
            for (i, (label, _)) in tabs.iter().enumerate() {
                ui.selectable_value(tab, i, egui::RichText::new(label).strong());
            }
        });
        ui.separator();
        let Some((label, shown)) = tabs.get(*tab) else { return };
        egui::ScrollArea::vertical().id_salt(("notes", *tab)).auto_shrink([false, false]).show(ui, |ui| {
            for (i, note) in shown.iter().enumerate() {
                // 여러 버전을 모은 탭에서는 어느 버전의 것인지 적는다
                if *label == "이전 버전" {
                    if i > 0 {
                        ui.add_space(8.0);
                        ui.separator();
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&note.version).strong().size(20.0).color(ui.visuals().hyperlink_color));
                }
                for s in &note.sections {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&s.head).strong().size(16.0));
                    for item in &s.items {
                        ui.horizontal_top(|ui| {
                            ui.label("•");
                            ui.add(egui::Label::new(item).wrap());
                        });
                    }
                    ui.add_space(6.0);
                }
            }
        });
    });
    open && !modal.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_and_covers_this_version() {
        let v: Vec<_> = notes().iter().map(|n| line(&n.version)).collect();
        assert!(!v.is_empty() && v.windows(2).all(|w| w[0] > w[1]), "{v:?}");
        assert!(v[0] >= line(env!("CARGO_PKG_VERSION")), "이 버전의 노트가 없다");
        // 버전은 세 자리로 적는다
        assert!(notes().iter().all(|n| n.version.split('.').count() == 3 && n.version.ends_with(".1")));
        assert_eq!(tab_label("1.2.1", "1.1.15"), "지금 버전 (1.1.15)");
        assert_eq!(tab_label("1.2.1", "1.2.1"), "1.2.1");
        assert_eq!(tab_label("1.2.1", "1.2.3"), "1.2.1");
        assert_eq!(tab_label("1.1.1", "1.1.15"), "1.1.1");
    }

    #[test]
    fn third_tab_gathers_the_rest() {
        let notes: Vec<Note> = ["1.3.1", "1.2.1", "1.1.1", "1.0.1"].iter().map(|v| Note { version: v.to_string(), sections: vec![] }).collect();
        let show = |n: &[Note]| tabs(n, "1.2.3").into_iter().map(|(l, n)| (l, n.len())).collect::<Vec<_>>();
        let t = |l: &str, n: usize| (l.to_string(), n);
        assert_eq!(show(&notes), [t("지금 버전 (1.2.3)", 1), t("1.2.1", 1), t("이전 버전", 2)]);
        assert_eq!(show(&notes[2..]), [t("1.1.1", 1), t("1.0.1", 1)]);
    }

    /// 프로그래밍을 모르는 사용자가 읽는 글이다
    #[test]
    fn plain_words_only() {
        let hard = ["CLI", "모델", "추론", "트레이", "클립보드", "조각", "CSV", "JSON", "인코딩", "프롬프트", "토큰", "세션", "캐시", "스크립트", "명령", "경로", "폴더 경로", "빌드", "오류 코드", "XML", "API", "**", "`"];
        for n in notes() {
            for text in n.sections.iter().flat_map(|s| s.items.iter().chain([&s.head])) {
                for w in hard {
                    assert!(!text.contains(w), "{}: 어려운 말 \"{w}\": {text}", n.version);
                }
                assert!(text.chars().count() <= 90, "{}: 너무 길다: {text}", n.version);
            }
        }
    }
}
