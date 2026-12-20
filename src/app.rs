//! egui 화면

use crate::config::Config;
use crate::history::{self, History};
use crate::hotkey::{DoubleCopy, Trigger};
use crate::lang::{self, Detector, LANGS};
use crate::runner::{self, Cancel, Request};
use eframe::egui;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

type ModelsResult = (String, anyhow::Result<(Vec<String>, BTreeMap<String, Vec<String>>)>);

pub struct App {
    cfg: Config,
    detector: Arc<Detector>,
    /// "auto" 또는 언어 코드
    source: String,
    target: String,
    input: String,
    output: String,
    detected: Option<(&'static str, f64)>,
    status: String,
    error: bool,
    busy: bool,
    started: Instant,
    generation: u64,
    result_tx: Sender<(u64, anyhow::Result<String>, Duration)>,
    result_rx: Receiver<(u64, anyhow::Result<String>, Duration)>,
    last_edit: Option<Instant>,
    last_key: String,
    cancel: Cancel,
    trig_rx: Receiver<Trigger>,
    hk_manager: Option<GlobalHotKeyManager>,
    hk_current: Option<HotKey>,
    hk_text: String,
    double_copy: DoubleCopy,
    settings_open: bool,
    models_tx: Sender<ModelsResult>,
    models_rx: Receiver<ModelsResult>,
    models_busy: bool,
    history: History,
    history_open: bool,
    history_query: String,
    history_clear_armed: bool,
    /// 진행 중인 번역의 기록 거리(결과가 오면 채워서 남긴다)
    pending: Option<history::Entry>,
    quitting: bool,
    hwnd_set: bool,
    _tray: Option<crate::tray::Tray>,
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        ("malgun", r"C:\Windows\Fonts\malgun.ttf"),
        ("yugoth", r"C:\Windows\Fonts\YuGothM.ttc"),
        ("msyh", r"C:\Windows\Fonts\msyh.ttc"),
    ];
    let mut names = vec![];
    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
            names.push(name.to_string());
        }
    }
    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let list = fonts.families.entry(fam).or_default();
        for (i, n) in names.iter().enumerate() {
            list.insert(i, n.clone());
        }
    }
    ctx.set_fonts(fonts);
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let cfg = Config::load();
        let (result_tx, result_rx) = channel();
        let (trig_tx, trig_rx) = channel();
        let (models_tx, models_rx) = channel();

        // 전역 단축키: 눌리면 신호를 보내고 화면을 깨운다
        {
            let tx = trig_tx.clone();
            let ctx = cc.egui_ctx.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state == HotKeyState::Pressed {
                    crate::window::show();
                    let _ = tx.send(Trigger::Clipboard);
                    ctx.request_repaint();
                }
            }));
        }
        let ctx = cc.egui_ctx.clone();
        let tray = crate::tray::create(trig_tx.clone(), move || ctx.request_repaint());
        let ctx = cc.egui_ctx.clone();
        let double_copy = DoubleCopy::start(trig_tx, move || ctx.request_repaint(), cfg.double_copy, cfg.double_copy_ms);
        let tray_err = tray.as_ref().err().map(|e| format!("트레이 아이콘을 만들지 못했습니다: {e}"));
        let mut history = History::load();
        history.trim(cfg.history_max.max(1));

        let mut app = Self {
            hk_text: cfg.hotkey.clone(),
            cfg,
            detector: Arc::new(Detector::new()),
            source: "auto".into(),
            target: "auto".into(),
            input: String::new(),
            output: String::new(),
            detected: None,
            status: "준비됨".into(),
            error: false,
            busy: false,
            started: Instant::now(),
            generation: 0,
            result_tx,
            result_rx,
            last_edit: None,
            last_key: String::new(),
            cancel: Cancel::default(),
            trig_rx,
            hk_manager: GlobalHotKeyManager::new().ok(),
            hk_current: None,
            double_copy,
            settings_open: false,
            models_tx,
            models_rx,
            models_busy: false,
            history,
            history_open: false,
            history_query: String::new(),
            history_clear_armed: false,
            pending: None,
            quitting: false,
            hwnd_set: false,
            _tray: tray.ok(),
        };
        if let Some(e) = tray_err {
            app.set_error(&e);
        }
        app.apply_hotkey();
        app
    }

    fn apply_hotkey(&mut self) {
        let Some(m) = &self.hk_manager else {
            self.set_error("전역 단축키를 쓸 수 없습니다");
            return;
        };
        if let Some(old) = self.hk_current.take() {
            let _ = m.unregister(old);
        }
        match HotKey::from_str(&self.cfg.hotkey) {
            Ok(hk) => match m.register(hk) {
                Ok(()) => self.hk_current = Some(hk),
                Err(e) => self.set_error(&format!("단축키 '{}' 등록 실패: {e} (다른 프로그램이 쓰는 중일 수 있음)", self.cfg.hotkey)),
            },
            Err(e) => self.set_error(&format!("단축키 형식 오류 '{}': {e}", self.cfg.hotkey)),
        }
    }

    fn set_error(&mut self, msg: &str) {
        self.status = msg.to_string();
        self.error = true;
    }

    fn detect_now(&mut self) {
        self.detected = self.detector.detect(&self.input).map(|d| (d.code, d.confidence));
    }

    /// 지금 쓸 원문 언어(None = 불확실)와 대상 언어
    fn langs(&self) -> (Option<String>, String) {
        let source = if self.source == "auto" {
            self.detected.filter(|(_, c)| *c >= lang::SURE).map(|(c, _)| c.to_string())
        } else {
            Some(self.source.clone())
        };
        let target = if self.target == "auto" {
            let guess = source.clone().or(self.detected.map(|(c, _)| c.to_string())).unwrap_or_default();
            lang::auto_target(&guess, &self.cfg.primary_lang, &self.cfg.secondary_lang)
        } else {
            self.target.clone()
        };
        (source, target)
    }

    fn start_translate(&mut self, ctx: &egui::Context, force: bool) {
        let text = self.input.trim().to_string();
        if text.is_empty() {
            self.output.clear();
            return;
        }
        self.detect_now();
        let (source, target) = self.langs();
        let Some(runner) = self.cfg.runner().cloned() else { return };
        let key = format!("{}|{}|{}|{}|{}|{}", text, source.clone().unwrap_or_default(), target, runner.id, runner.model, runner.effort);
        if !force && key == self.last_key {
            return;
        }
        self.last_key = key;
        self.cancel.kill();
        self.cancel = Cancel::default();
        self.generation += 1;
        let generation = self.generation;
        let english = |c: &str| lang::by_code(c).map(|l| l.english.to_string()).unwrap_or_else(|| c.to_string());
        let fallback = if target == self.cfg.primary_lang { &self.cfg.secondary_lang } else { &self.cfg.primary_lang };
        self.pending = Some(history::Entry {
            time: String::new(),
            source: source.clone().unwrap_or_else(|| self.detected.map(|(c, _)| c.to_string()).unwrap_or_default()),
            target: target.clone(),
            runner: runner.id.clone(),
            model: runner.model.clone(),
            input: text.clone(),
            output: String::new(),
        });
        let req = Request {
            text,
            source_english: source.as_deref().map(english),
            target_english: english(&target),
            fallback_english: english(fallback),
        };
        let timeout = Duration::from_secs(self.cfg.timeout_secs.max(5));
        let cancel = self.cancel.clone();
        let tx = self.result_tx.clone();
        let ctx = ctx.clone();
        self.busy = true;
        self.error = false;
        self.started = Instant::now();
        self.status = format!("{} 번역 중… ({} → {})", runner.name, source.as_deref().map(lang::label).unwrap_or("자동"), lang::label(&target));
        std::thread::spawn(move || {
            let t = Instant::now();
            let r = runner::translate(&runner, &req, timeout, &cancel);
            let _ = tx.send((generation, r, t.elapsed()));
            ctx.request_repaint();
        });
    }

    fn stop(&mut self) {
        self.cancel.kill();
        self.generation += 1;
        self.busy = false;
        self.last_key.clear();
        self.status = "중지함".into();
    }

    fn from_clipboard(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Ok(t) if !t.trim().is_empty() => {
                self.input = t;
                self.last_edit = None;
                self.start_translate(ctx, true);
            }
            _ => self.set_error("클립보드에 번역할 글이 없습니다"),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(t) = self.trig_rx.try_recv() {
            match t {
                Trigger::Clipboard => self.from_clipboard(ctx),
                Trigger::Show => {}
                Trigger::History => self.history_open = true,
                Trigger::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        while let Ok((g, r, took)) = self.result_rx.try_recv() {
            if g != self.generation {
                continue;
            }
            self.busy = false;
            match r {
                Ok(t) => {
                    if let Some(mut e) = self.pending.take() {
                        e.time = history::now();
                        e.output = t.clone();
                        self.history.add(e, self.cfg.history_max);
                    }
                    self.output = t;
                    self.error = false;
                    self.status = format!("완료 · {:.1}초", took.as_secs_f32());
                }
                Err(e) => {
                    self.last_key.clear();
                    self.set_error(&format!("{e:#}"));
                }
            }
        }
        while let Ok((id, r)) = self.models_rx.try_recv() {
            self.models_busy = false;
            match r {
                Ok((models, by_model)) => {
                    if let Some(rn) = self.cfg.runners.iter_mut().find(|x| x.id == id) {
                        rn.models = models;
                        if !by_model.is_empty() {
                            rn.efforts_by_model = by_model;
                        }
                        if !rn.models.contains(&rn.model) {
                            rn.model = rn.models[0].clone();
                        }
                        rn.fix_effort();
                        self.status = format!("{} 모델 {}개를 받았습니다", rn.name, rn.models.len());
                        self.error = false;
                    }
                    self.cfg.save();
                }
                Err(e) => self.set_error(&format!("모델 목록 받기 실패: {e:#}")),
            }
        }
        // 입력이 멈추면 자동 번역
        if self.cfg.auto_translate {
            if let Some(t) = self.last_edit {
                let wait = Duration::from_millis(self.cfg.debounce_ms);
                if t.elapsed() >= wait {
                    self.last_edit = None;
                    self.start_translate(ctx, false);
                } else {
                    ctx.request_repaint_after(wait - t.elapsed());
                }
            }
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn lang_combo(ui: &mut egui::Ui, id: &str, value: &mut String, auto_text: String) -> bool {
        let before = value.clone();
        let shown = if value == "auto" { auto_text.clone() } else { lang::label(value).to_string() };
        egui::ComboBox::from_id_salt(id).selected_text(shown).width(150.0).show_ui(ui, |ui| {
            ui.selectable_value(value, "auto".to_string(), auto_text);
            for l in LANGS {
                ui.selectable_value(value, l.code.to_string(), l.label);
            }
        });
        *value != before
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        ui.horizontal(|ui| {
            let auto_src = match self.detected {
                Some((c, conf)) if conf >= lang::SURE => format!("자동 감지: {}", lang::label(c)),
                Some((c, _)) => format!("자동 감지: {}?", lang::label(c)),
                None => "자동 감지".to_string(),
            };
            changed |= Self::lang_combo(ui, "src", &mut self.source, auto_src);
            if ui.button("⇄").on_hover_text("원문과 번역 언어 바꾸기").clicked() {
                let (s, t) = self.langs();
                self.source = t;
                self.target = s.unwrap_or_else(|| "auto".into());
                if !self.output.is_empty() {
                    self.input = std::mem::take(&mut self.output);
                }
                changed = true;
            }
            let (_, t) = self.langs();
            changed |= Self::lang_combo(ui, "tgt", &mut self.target, format!("자동: {}", lang::label(&t)));

            ui.separator();
            // CLI 선택
            let before = self.cfg.active_runner.clone();
            let cur_name = self.cfg.runner().map(|r| r.name.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("runner").selected_text(cur_name).show_ui(ui, |ui| {
                for r in &self.cfg.runners {
                    ui.selectable_value(&mut self.cfg.active_runner, r.id.clone(), &r.name);
                }
            });
            let mut cfg_changed = before != self.cfg.active_runner;

            if let Some(r) = self.cfg.runner_mut() {
                let m_before = r.model.clone();
                let shown = if r.model.is_empty() { "(기본 모델)".to_string() } else { r.model.clone() };
                egui::ComboBox::from_id_salt("model").selected_text(shown).width(210.0).height(480.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut r.model, String::new(), "(기본 모델)");
                    for m in r.models.clone() {
                        ui.selectable_value(&mut r.model, m.clone(), m);
                    }
                });
                if r.model != m_before {
                    r.fix_effort();
                    cfg_changed = true;
                }
                let efforts = r.efforts_for_model().to_vec();
                if !efforts.is_empty() {
                    let e_before = r.effort.clone();
                    egui::ComboBox::from_id_salt("effort").selected_text(format!("추론: {}", r.effort)).show_ui(ui, |ui| {
                        for e in efforts {
                            ui.selectable_value(&mut r.effort, e.clone(), e);
                        }
                    });
                    cfg_changed |= r.effort != e_before;
                } else {
                    ui.weak("추론: 모델에 포함").on_hover_text("Antigravity는 모델 이름에 추론 수준이 들어 있습니다");
                }
                if !r.models_cmd.is_empty() {
                    let btn = ui.add_enabled(!self.models_busy, egui::Button::new("↻ 모델"));
                    if btn.on_hover_text("CLI에서 모델 목록 새로 받기").clicked() {
                        self.models_busy = true;
                        let rc = r.clone();
                        let tx = self.models_tx.clone();
                        let ctx = ctx.clone();
                        self.status = format!("{} 모델 목록 받는 중…", rc.name);
                        self.error = false;
                        std::thread::spawn(move || {
                            let res = runner::fetch_models(&rc);
                            let _ = tx.send((rc.id.clone(), res));
                            ctx.request_repaint();
                        });
                    }
                }
            }
            if cfg_changed {
                self.cfg.save();
                changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("⚙ 설정").clicked() {
                    self.settings_open = !self.settings_open;
                }
                if ui.button("기록").on_hover_text("번역 기록").clicked() {
                    self.history_open = !self.history_open;
                }
            });
        });
        if changed && !self.input.trim().is_empty() {
            self.start_translate(ctx, false);
        }
    }

    fn history_window(&mut self, ctx: &egui::Context) {
        let mut open = self.history_open;
        let mut load: Option<usize> = None;
        let mut remove: Option<usize> = None;
        let mut clear = false;
        egui::Window::new("번역 기록").open(&mut open).default_size([520.0, 420.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("찾기");
                ui.add(egui::TextEdit::singleline(&mut self.history_query).hint_text("원문이나 번역문의 글").desired_width(220.0));
                ui.weak(format!("{}개", self.history.entries.len()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if self.history_clear_armed { "정말 모두 지우기" } else { "모두 지우기" };
                    let b = ui.add_enabled(!self.history.entries.is_empty(), egui::Button::new(label));
                    if b.clicked() {
                        if self.history_clear_armed {
                            clear = true;
                        }
                        self.history_clear_armed = !self.history_clear_armed;
                    }
                });
            });
            if self.cfg.history_max == 0 {
                ui.weak("기록을 남기지 않는 중입니다(설정의 '남길 번역 기록 수'가 0).");
            }
            ui.separator();
            let q = self.history_query.to_lowercase();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, e) in self.history.entries.iter().enumerate().rev() {
                    if !q.is_empty() && !e.input.to_lowercase().contains(&q) && !e.output.to_lowercase().contains(&q) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.weak(format!("{} · {} → {} · {} {}", e.time, lang::label(&e.source), lang::label(&e.target), e.runner, e.model));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("지우기").clicked() {
                                remove = Some(i);
                            }
                            if ui.small_button("불러오기").on_hover_text("원문과 번역을 칸에 넣습니다").clicked() {
                                load = Some(i);
                            }
                        });
                    });
                    let one = |s: &str| {
                        let line: String = s.lines().next().unwrap_or("").chars().take(80).collect();
                        if line.chars().count() < s.chars().count() { format!("{line}…") } else { line }
                    };
                    ui.label(one(&e.input));
                    ui.label(egui::RichText::new(one(&e.output)).strong());
                    ui.separator();
                }
            });
        });
        self.history_open = open;
        if let Some(i) = load {
            let e = self.history.entries[i].clone();
            self.input = e.input;
            self.output = e.output;
            self.detect_now();
            self.target = e.target;
            self.last_edit = None;
            self.status = format!("기록을 불러왔습니다 ({})", e.time);
            self.error = false;
            // 불러온 내용은 다시 번역하지 않는다
            let (src, tgt) = self.langs();
            if let Some(r) = self.cfg.runner() {
                self.last_key = format!("{}|{}|{}|{}|{}|{}", self.input.trim(), src.unwrap_or_default(), tgt, r.id, r.model, r.effort);
            }
        }
        if let Some(i) = remove {
            self.history.remove(i);
        }
        if clear {
            self.history.clear();
            self.history_clear_armed = false;
            self.status = "번역 기록을 모두 지웠습니다".into();
            self.error = false;
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        let mut save = false;
        let mut hotkey_apply = false;
        egui::Window::new("설정").open(&mut open).resizable(false).show(ctx, |ui| {
            egui::Grid::new("settings").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("주 언어");
                save |= pick_lang(ui, "pl", &mut self.cfg.primary_lang);
                ui.end_row();
                ui.label("보조 언어");
                save |= pick_lang(ui, "sl", &mut self.cfg.secondary_lang);
                ui.end_row();
                ui.label("");
                ui.weak("주 언어로 쓴 글 → 보조 언어, 그 밖 → 주 언어");
                ui.end_row();

                ui.label("클립보드 번역 단축키");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.hk_text).desired_width(170.0));
                    if ui.button("적용").clicked() {
                        hotkey_apply = true;
                    }
                });
                ui.end_row();
                ui.label("");
                ui.weak("예: control+alt+KeyT, control+shift+KeyY, alt+F2");
                ui.end_row();

                ui.label("Ctrl+C 두 번");
                if ui.checkbox(&mut self.cfg.double_copy, "클립보드 글 바로 번역").changed() {
                    self.double_copy.enabled.store(self.cfg.double_copy, Ordering::Relaxed);
                    save = true;
                }
                ui.end_row();
                ui.label("두 번 누르는 간격(ms)");
                if ui.add(egui::DragValue::new(&mut self.cfg.double_copy_ms).range(200..=1500)).changed() {
                    self.double_copy.window_ms.store(self.cfg.double_copy_ms, Ordering::Relaxed);
                    save = true;
                }
                ui.end_row();

                ui.label("입력 중 자동 번역");
                save |= ui.checkbox(&mut self.cfg.auto_translate, "입력이 멈추면 번역").changed();
                ui.end_row();
                ui.label("기다리는 시간(ms)");
                save |= ui.add(egui::DragValue::new(&mut self.cfg.debounce_ms).range(200..=3000)).changed();
                ui.end_row();
                ui.label("시간 제한(초)");
                save |= ui.add(egui::DragValue::new(&mut self.cfg.timeout_secs).range(10..=600)).changed();
                ui.end_row();

                ui.label("창을 닫으면");
                save |= ui.checkbox(&mut self.cfg.close_to_tray, "끝내지 않고 트레이로 숨김").changed();
                ui.end_row();
                ui.label("남길 번역 기록 수");
                if ui.add(egui::DragValue::new(&mut self.cfg.history_max).range(0..=5000)).on_hover_text("0이면 기록을 남기지 않습니다").changed() {
                    if self.cfg.history_max > 0 {
                        self.history.trim(self.cfg.history_max);
                    }
                    save = true;
                }
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.weak(format!("설정 파일: {}", Config::path().display()));
                if ui.small_button("열기").clicked() {
                    let _ = std::process::Command::new("explorer").arg(Config::path()).spawn();
                }
            });
            ui.weak("CLI 명령·모델 목록은 설정 파일의 runners에서 고칠 수 있습니다.");
        });
        self.settings_open = open;
        if hotkey_apply {
            self.cfg.hotkey = self.hk_text.trim().to_string();
            self.error = false;
            self.status = format!("단축키: {}", self.cfg.hotkey);
            self.apply_hotkey();
            save = true;
        }
        if save {
            self.cfg.save();
        }
    }
}

fn pick_lang(ui: &mut egui::Ui, id: &str, value: &mut String) -> bool {
    let before = value.clone();
    egui::ComboBox::from_id_salt(id).selected_text(lang::label(value)).show_ui(ui, |ui| {
        for l in LANGS {
            ui.selectable_value(value, l.code.to_string(), l.label);
        }
    });
    *value != before
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.hwnd_set {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = frame.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    crate::window::set_hwnd(w.hwnd.get());
                    self.hwnd_set = true;
                }
            }
        }
        // 창 닫기 → 트레이로 숨김 (끝내기는 트레이 메뉴)
        if ctx.input(|i| i.viewport().close_requested()) && self.cfg.close_to_tray && !self.quitting && self._tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::window::hide();
        }
        self.poll(ctx);

        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)) {
            self.start_translate(ctx, true);
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui, ctx);
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.busy {
                    ui.spinner();
                    ui.label(format!("{} {:.1}초", self.status, self.started.elapsed().as_secs_f32()));
                } else if self.error {
                    ui.colored_label(ui.visuals().error_fg_color, self.status.lines().next().unwrap_or(""))
                        .on_hover_text(&self.status);
                } else {
                    ui.label(&self.status);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let hk = self.cfg.hotkey.replace("control", "Ctrl").replace("alt", "Alt").replace("shift", "Shift").replace("Key", "");
                    let dc = if self.cfg.double_copy { " / Ctrl+C 두 번" } else { "" };
                    ui.weak(format!("클립보드 번역: {hk}{dc}"));
                });
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let h = ui.available_height() - 34.0;
            ui.columns(2, |cols| {
                // 원문
                let ui = &mut cols[0];
                egui::ScrollArea::vertical().id_salt("in").max_height(h).show(ui, |ui| {
                    let r = ui.add_sized(
                        [ui.available_width(), h],
                        egui::TextEdit::multiline(&mut self.input)
                            .hint_text("번역할 글을 입력하거나 붙여 넣으세요 (Ctrl+Enter: 바로 번역)")
                            .font(egui::TextStyle::Body)
                            .desired_width(f32::INFINITY),
                    );
                    if r.changed() {
                        self.last_edit = Some(Instant::now());
                        if self.input.trim().is_empty() {
                            self.output.clear();
                            self.detected = None;
                            self.last_key.clear();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.weak(format!("{}자", self.input.chars().count()));
                    if ui.small_button("지우기").clicked() {
                        self.input.clear();
                        self.output.clear();
                        self.detected = None;
                        self.last_key.clear();
                    }
                    if ui.small_button("붙여넣고 번역").clicked() {
                        self.from_clipboard(ui.ctx());
                    }
                });

                // 번역 결과
                let ui = &mut cols[1];
                egui::ScrollArea::vertical().id_salt("out").max_height(h).show(ui, |ui| {
                    let mut out = self.output.as_str();
                    ui.add_sized(
                        [ui.available_width(), h],
                        egui::TextEdit::multiline(&mut out).font(egui::TextStyle::Body).desired_width(f32::INFINITY),
                    );
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.output.is_empty(), egui::Button::new("복사")).clicked() {
                        ui.ctx().copy_text(self.output.clone());
                        self.status = "번역문을 복사했습니다".into();
                        self.error = false;
                    }
                    if ui.add_enabled(!self.input.trim().is_empty() && !self.busy, egui::Button::new("다시")).clicked() {
                        let ctx = ui.ctx().clone();
                        self.start_translate(&ctx, true);
                    }
                    if ui.add_enabled(self.busy, egui::Button::new("중지")).clicked() {
                        self.stop();
                    }
                });
            });
        });

        if self.settings_open {
            self.settings_window(ctx);
        }
        if self.history_open {
            self.history_window(ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cancel.kill();
        self.cfg.save();
    }
}
