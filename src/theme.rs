//! 화면 모양: 색·여백·크기와, 탭과 패널이 함께 쓰는 칸·단추. 모양을 바꿀 때는 여기만 고친다.

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, StrokeKind, Theme};

/// 단추·고르기·한 줄 입력 칸의 높이
pub const CONTROL_H: f32 = 28.0;
/// 패널 머리와 가장자리의 여백
pub const EDGE: i8 = 12;
const RADIUS: u8 = 6;
/// 칸 테두리와 안쪽 글 사이
const PANE_PAD: f32 = 8.0;

/// 가장 중요한 단추, 고른 탭, 입력 중인 칸에 쓰는 강조색
const ACCENT: Color32 = Color32::from_rgb(15, 118, 110);

pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        // 스크롤이 생기면 스크롤 바를 늘 보이게 한다(마우스를 올려야 나타나는 얇은 막대 대신)
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        // 가로는 설정의 숫자 칸 너비를 맞춘다
        s.spacing.interact_size = egui::vec2(64.0, CONTROL_H);
        for (style, size) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 13.5), (egui::TextStyle::Small, 12.0), (egui::TextStyle::Heading, 18.0)] {
            s.text_styles.insert(style, egui::FontId::proportional(size));
        }
        let v = &mut s.visuals;
        let r = CornerRadius::same(RADIUS);
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = r;
    });
    let gray = Color32::from_gray;
    ctx.style_mut_of(Theme::Light, |s| {
        let v = &mut s.visuals;
        v.panel_fill = Color32::from_rgb(243, 244, 246);
        v.window_fill = Color32::from_rgb(250, 250, 251);
        v.extreme_bg_color = Color32::WHITE;
        v.faint_bg_color = Color32::from_rgb(250, 251, 252);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, gray(208));
        v.widgets.noninteractive.fg_stroke.color = gray(45);
        v.widgets.inactive.fg_stroke.color = gray(40);
        v.widgets.inactive.weak_bg_fill = Color32::WHITE;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, gray(188));
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(232, 243, 241);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(208, 231, 227);
        v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        v.widgets.open.weak_bg_fill = Color32::WHITE;
        v.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
        v.selection.bg_fill = Color32::from_rgb(200, 230, 225);
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(11, 88, 82));
        v.error_fg_color = Color32::from_rgb(190, 35, 35);
    });
    ctx.style_mut_of(Theme::Dark, |s| {
        let v = &mut s.visuals;
        let light = Color32::from_rgb(94, 200, 188);
        v.panel_fill = gray(30);
        v.window_fill = gray(36);
        v.extreme_bg_color = gray(20);
        v.faint_bg_color = gray(25);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, gray(66));
        v.widgets.noninteractive.fg_stroke.color = gray(205);
        v.widgets.inactive.fg_stroke.color = gray(215);
        v.widgets.inactive.weak_bg_fill = gray(46);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, gray(84));
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, light);
        v.widgets.active.bg_stroke = Stroke::new(1.0, light);
        v.widgets.open.bg_stroke = Stroke::new(1.0, light);
        v.error_fg_color = Color32::from_rgb(255, 128, 122);
        v.selection.bg_fill = Color32::from_rgb(20, 83, 78);
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(205, 240, 235));
    });
}

/// 고를 수 있는 테마 (설정 값, 화면 이름)
pub const THEMES: [(&str, &str); 3] = [("system", "Windows 설정 따름"), ("light", "밝게"), ("dark", "어둡게")];

/// 테마를 바꾼다. 창의 제목 줄도 함께 바꾼다. 모르는 값이면 Windows 설정을 따른다
pub fn set(ctx: &egui::Context, name: &str) {
    let (pref, title) = match name {
        "light" => (egui::ThemePreference::Light, egui::SystemTheme::Light),
        "dark" => (egui::ThemePreference::Dark, egui::SystemTheme::Dark),
        _ => (egui::ThemePreference::System, egui::SystemTheme::SystemDefault),
    };
    ctx.set_theme(pref);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(title));
}

/// 양쪽 화살표 단추. 글꼴의 ⇄는 세로 가운데에 오지 않아 직접 그린다
pub fn swap_button(ui: &mut egui::Ui, hint: &str) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(36.0, CONTROL_H), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), hint));
    let v = ui.style().interact(&r);
    ui.painter().rect(rect, v.corner_radius, v.weak_bg_fill, v.bg_stroke, StrokeKind::Inside);
    let line = Stroke::new(1.4, v.fg_stroke.color);
    let c = rect.center();
    // 위는 오른쪽, 아래는 왼쪽 화살표
    for side in [1.0, -1.0] {
        let at = |x: f32, y: f32| egui::pos2(c.x + side * x, c.y - side * y);
        let tip = at(7.0, 3.5);
        ui.painter().line_segment([at(-7.0, 3.5), tip], line);
        ui.painter().line_segment([at(3.5, 6.5), tip], line);
        ui.painter().line_segment([at(3.5, 0.5), tip], line);
    }
    r.on_hover_text(hint)
}

/// 일하는 중임을 알리는 도는 표시. 1초에 10번만 다시 그린다(egui의 `Spinner`는 쉬지 않고 다시 그린다).
pub fn spinner(ui: &mut egui::Ui) {
    const STEPS: usize = 10;
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::new(egui::WidgetType::ProgressIndicator));
    if !ui.is_rect_visible(rect) {
        return;
    }
    crate::window::repaint_after(ui.ctx(), std::time::Duration::from_millis(1000 / STEPS as u64));
    // 점 열 개가 둘러서고, 진한 점이 한 바퀴를 1초에 돈다
    let head = (ui.input(|i| i.time) * STEPS as f64) as usize % STEPS;
    let color = ui.visuals().strong_text_color();
    for i in 0..STEPS {
        let age = (head + STEPS - i) % STEPS;
        let dir = egui::Vec2::angled(std::f32::consts::TAU * i as f32 / STEPS as f32 - std::f32::consts::FRAC_PI_2);
        ui.painter().circle_filled(rect.center() + dir * 6.0, 1.4, color.gamma_multiply(1.0 - age as f32 * 0.09));
    }
}

/// 위·아래 줄과 옆 패널의 틀
pub fn bar_frame(ctx: &egui::Context, vertical: i8) -> egui::Frame {
    egui::Frame::side_top_panel(&ctx.style()).inner_margin(Margin::symmetric(EDGE, vertical))
}

/// 탭 내용의 틀
pub fn body_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::central_panel(&ctx.style()).inner_margin(Margin::same(EDGE))
}

/// 기본 창 오른쪽의 옆 패널. 어느 패널을 열든 이름 하나를 쓰므로 끌어서 바꾼 너비가 모두에 이어지고, 다음 실행 때도 남는다
pub fn side_panel(ctx: &egui::Context, add: impl FnOnce(&mut egui::Ui)) {
    // 번역하는 칸이 너무 좁아지지 않게 자리를 남긴다
    let max = (ctx.content_rect().width() - 440.0).clamp(300.0, 900.0);
    egui::SidePanel::right("side_panel").resizable(true).default_width(340.0).width_range(300.0..=max).frame(bar_frame(ctx, EDGE)).show(ctx, |ui| {
        // egui는 내용의 크기로 패널 너비를 다시 기억한다. 내용에 따라 너비가 달라지지 않게 자리를 먼저 다 차지한다
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, egui::Sense::hover());
        add(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min))));
    });
}

/// 설정의 한 줄: 왼쪽에 이름, 오른쪽 끝에 고르는 것
pub fn row(ui: &mut egui::Ui, label: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), CONTROL_H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        control(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(label).truncate()));
    });
}

/// 설정의 묶음: 이름과 상자
pub fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title).strong());
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width().max(0.0));
        add(ui);
    });
}

/// 덧붙이는 작은 설명
pub fn note(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).weak().small()).wrap());
}

/// 관련된 것을 묶는 상자
pub fn card(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(RADIUS)
        .inner_margin(Margin::same(EDGE))
}

/// 그 화면에서 가장 중요한 단추. 화면마다 하나만 쓴다
pub fn primary(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let button = if enabled {
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong()).fill(ACCENT).stroke(Stroke::new(1.0, ACCENT))
    } else {
        egui::Button::new(text)
    };
    ui.add_enabled(enabled, button)
}

/// 켜고 끄는 네모 칸. 꺼졌을 때도 빈 네모로 보이게 한다
pub fn check(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().icon_width = 16.0;
        let on_now = *on;
        let v = ui.visuals_mut();
        let empty = v.extreme_bg_color;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.corner_radius = CornerRadius::same(3);
            w.bg_fill = empty;
            w.fg_stroke.width = 2.0;
            if on_now {
                w.bg_stroke = Stroke::new(1.5, ACCENT);
            }
        }
        ui.checkbox(on, label)
    })
    .inner
}

/// 한 줄 입력 칸. 단추와 높이가 같다
pub fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(Margin::symmetric(8, 4)).min_size(egui::vec2(0.0, CONTROL_H)).vertical_align(egui::Align::Center)
}

/// 좌우 두 칸. 칸 사이는 단추 사이보다 넓게 벌린다
pub fn columns(ui: &mut egui::Ui, add: impl FnOnce(&mut [egui::Ui])) {
    // 그릴 자리가 없으면(창이 아주 작을 때) 건너뛴다. egui는 너비가 음수면 멈춘다
    if ui.available_width() < 80.0 {
        return;
    }
    let gap = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 16.0;
    ui.columns(2, |cols| {
        for c in cols.iter_mut() {
            c.spacing_mut().item_spacing.x = gap;
        }
        add(cols)
    });
    ui.spacing_mut().item_spacing.x = gap;
}

/// 칸의 머리: 왼쪽에 이름과 덧붙이는 글, 오른쪽에 단추(오른쪽 것부터 적는다). 자리가 모자라면 글을 줄인다
pub fn header(ui: &mut egui::Ui, title: &str, note: &str, buttons: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), CONTROL_H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        buttons(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(title).strong()).truncate());
            if !note.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(note).weak().small()).truncate());
            }
        });
    });
}

/// 테두리가 있는 칸을 그리고 안쪽에 쓸 자리를 돌려준다
pub fn pane(ui: &mut egui::Ui, height: f32, fill: Color32) -> (egui::Rect, egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(24.0), height.max(40.0)), egui::Sense::hover());
    ui.painter().rect(rect, RADIUS, fill, ui.visuals().widgets.noninteractive.bg_stroke, StrokeKind::Inside);
    let child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(PANE_PAD)));
    (rect, child)
}

/// 테두리가 있는 여러 줄 글 칸. 칸 전체를 눌러 쓸 수 있고, 쓰는 중이면 테두리가 강조색이 된다
pub fn text_pane(ui: &mut egui::Ui, id: &str, height: f32, text: &mut dyn egui::TextBuffer, hint: &str) -> egui::Response {
    let editable = text.is_mutable();
    let fill = if editable { ui.visuals().extreme_bg_color } else { ui.visuals().faint_bg_color };
    let (rect, mut inner) = pane(ui, height, fill);
    let r = egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(&mut inner, |ui| {
            let size = egui::vec2(ui.available_width(), (rect.height() - 2.0 * PANE_PAD).max(0.0));
            ui.add(egui::TextEdit::multiline(text).frame(false).margin(Margin::ZERO).hint_text(hint).desired_width(f32::INFINITY).desired_rows(1).min_size(size))
        })
        .inner;
    if r.has_focus() && editable {
        ui.painter().rect_stroke(rect, RADIUS, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
    }
    r
}
