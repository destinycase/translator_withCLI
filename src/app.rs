//! egui 화면

use crate::theme;
use crate::config::Config;
use crate::history::{self, History};
use crate::hotkey::{DoubleCopy, Trigger};
use crate::lang::{self, Detector, LANGS};
use crate::runner::{self, Cancel, Request};
use eframe::egui;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 번역 스레드가 화면에 보내는 소식
enum Msg {
    /// 긴 글: 조각 하나가 끝남 (끝난 수, 모두, 지금까지의 번역)
    Progress(usize, usize, String),
    Done(anyhow::Result<String>, Duration),
}

/// 위쪽 탭
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Tab {
    Text,
    File,
    Image,
}

/// 이미지 번역 스레드가 화면에 보내는 소식: (결과, 걸린 시간, 원문을 고쳐 다시 번역한 것인지)
type ImgMsg = (anyhow::Result<(String, String)>, Duration, bool);

/// 이미지 번역 탭의 상태
#[derive(Default)]
struct ImgTr {
    pic: Option<Arc<crate::picture::Picture>>,
    texture: Option<egui::TextureHandle>,
    /// 고른 영역 (그림 픽셀: x, y, w, h)
    sel: Option<(u32, u32, u32, u32)>,
    /// 끌기 시작한 곳 (그림 픽셀)
    drag_from: Option<egui::Pos2>,
    busy: bool,
    started: Option<Instant>,
    message: String,
    error: bool,
    original: String,
    translated: String,
    generation: u64,
}

/// 파일 번역 스레드가 화면에 보내는 소식
enum FileMsg {
    /// 파일을 읽음 (문서, 알아낸 언어)
    Loaded(anyhow::Result<(Arc<crate::doc::Doc>, Option<(&'static str, f64)>)>),
    Progress(usize, usize),
    Done(anyhow::Result<std::path::PathBuf>, Duration),
}

/// 파일 번역 창의 상태
#[derive(Default)]
struct FileTr {
    path: Option<std::path::PathBuf>,
    loading: bool,
    doc: Option<Arc<crate::doc::Doc>>,
    detected: Option<(&'static str, f64)>,
    /// 저장할 파일 이름 (폴더는 설정의 `file_dir`)
    out: String,
    /// 파일 이름을 사용자가 직접 바꿈 (언어나 폴더가 바뀌어도 그대로 둔다)
    out_custom: bool,
    /// 파일 이름을 정할 때의 대상 언어와 폴더
    out_for: Option<(String, String)>,
    /// 이 파일을 번역해 만든 결과. 다시 번역하면 이 파일은 덮어쓴다
    made: Option<std::path::PathBuf>,
    busy: bool,
    progress: (usize, usize),
    started: Option<Instant>,
    message: String,
    error: bool,
    result: Option<std::path::PathBuf>,
    generation: u64,
}

/// 기본 창 오른쪽의 옆 패널. 한 번에 하나만 열리고, 모두 같은 자리와 너비를 쓴다
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Side {
    Glossary,
    History,
    Settings,
}

/// 용어집 가져오기에서 고른 것
#[derive(PartialEq)]
enum ImportChoice {
    Wait,
    Merge,
    Replace,
    Cancel,
}

type ModelsResult = (String, anyhow::Result<(Vec<String>, BTreeMap<String, Vec<String>>)>);

pub struct App {
    cfg: Config,
    detector: Arc<Detector>,
    /// "auto" 또는 언어 코드
    source: String,
    target: String,
    input: String,
    output: String,
    /// `output`이 지금 원문의 다 된 번역인지. 나오다 만 글이나 앞 글의 번역이면 거짓
    output_whole: bool,
    detected: Option<(&'static str, f64)>,
    status: String,
    error: bool,
    busy: bool,
    started: Instant,
    generation: u64,
    result_tx: Sender<(u64, Msg)>,
    result_rx: Receiver<(u64, Msg)>,
    /// 긴 글을 나눠 번역 중일 때 (끝난 수, 모두)
    parts: Option<(usize, usize)>,
    last_edit: Option<Instant>,
    last_key: String,
    /// 긴 글에서 끝난 조각의 번역(메모리에만)
    chunk_cache: runner::ChunkCache,
    cancel: Cancel,
    trig_rx: Receiver<Trigger>,
    double_copy: DoubleCopy,
    /// 열려 있는 옆 패널
    side: Option<Side>,
    /// 용어집 패널에서 고치는 줄들. 바뀌면 바로 설정의 글로 옮긴다
    glossary_rows: crate::glossary::Terms,
    /// 검사는 마쳤고 아직 적용하지 않은 CSV 파일
    glossary_import: Option<crate::glossary_csv::Import>,
    /// 새로 더할 줄
    glossary_new: (String, String),
    glossary_query: String,
    /// 한 줄씩이 아니라 글로 한꺼번에 고치는 중인지
    glossary_as_text: bool,
    /// 용어집을 고쳤고 아직 저장하지 않았는지
    glossary_dirty: bool,
    models_tx: Sender<ModelsResult>,
    models_rx: Receiver<ModelsResult>,
    models_busy: bool,
    history: History,
    history_query: String,
    history_clear_armed: bool,
    /// 진행 중인 번역의 기록 거리(결과가 오면 채워서 남긴다)
    pending: Option<history::Entry>,
    quitting: bool,
    hwnd_set: bool,
    /// CLI마다 이 PC에서 찾았는지 (시작할 때, 그리고 CLI를 고를 때 다시 찾는다)
    installed: std::collections::HashMap<String, bool>,
    /// --hidden으로 떴으면 첫 화면에서 창을 숨긴다
    start_hidden: bool,
    /// 프로그램이 뜬 시각
    launched: Instant,
    /// 설정의 'Windows 시작 때 자동 실행' (시작 프로그램 목록에서 읽은 값)
    autostart: bool,
    last_prewarm: Instant,
    /// 마지막으로 본 창 위치·크기. 바뀌면 자동 저장이 돌도록 한 번 더 그린다
    last_rect: Option<egui::Rect>,
    tab: Tab,
    img: ImgTr,
    /// 이미지 탭에서 Ctrl+V가 눌려 있던지 (눌린 순간 한 번만 붙여 넣기)
    img_v_down: bool,
    img_cancel: Cancel,
    img_tx: Sender<(u64, ImgMsg)>,
    img_rx: Receiver<(u64, ImgMsg)>,
    file: FileTr,
    file_cancel: Cancel,
    file_tx: Sender<(u64, FileMsg)>,
    file_rx: Receiver<(u64, FileMsg)>,
    /// 업데이트 노트 팝업에서 고른 탭. 닫혀 있으면 None
    notes: Option<usize>,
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
        theme::apply(&cc.egui_ctx);
        let cfg = Config::load();
        let (result_tx, result_rx) = channel();
        let (trig_tx, trig_rx) = channel();
        let (models_tx, models_rx) = channel();
        let (file_tx, file_rx) = channel();
        let (img_tx, img_rx) = channel();

        let ctx = cc.egui_ctx.clone();
        crate::single::listen(move || crate::window::wake(&ctx));
        let ctx = cc.egui_ctx.clone();
        let tray = crate::tray::create(trig_tx.clone(), move || crate::window::wake(&ctx));
        let ctx = cc.egui_ctx.clone();
        let double_copy = DoubleCopy::start(trig_tx, move || crate::window::wake(&ctx), cfg.double_copy, cfg.double_copy_ms);
        let tray_err = tray.as_ref().err().map(|e| format!("트레이 아이콘을 만들지 못했습니다: {e}"));
        let mut history = History::load();
        if cfg.history_max > 0 {
            history.trim(cfg.history_max);
        }
        history.prune_older_than(cfg.history_days, chrono::Local::now().naive_local());

        let glossary_rows = crate::glossary::rows(&cfg.glossary);
        theme::set(&cc.egui_ctx, &cfg.theme);
        let mut app = Self {
            cfg,
            detector: Arc::new(Detector::new()),
            source: "auto".into(),
            target: "auto".into(),
            input: String::new(),
            output: String::new(),
            output_whole: false,
            detected: None,
            status: "준비됨".into(),
            error: false,
            busy: false,
            started: Instant::now(),
            generation: 0,
            result_tx,
            result_rx,
            parts: None,
            last_edit: None,
            last_key: String::new(),
            chunk_cache: Default::default(),
            cancel: Cancel::default(),
            installed: Default::default(),
            last_prewarm: Instant::now() - Duration::from_secs(60),
            trig_rx,
            double_copy,
            side: cc.storage.and_then(|s| eframe::get_value(s, "side")).unwrap_or(None),
            glossary_rows,
            glossary_import: None,
            glossary_new: Default::default(),
            glossary_query: String::new(),
            glossary_as_text: false,
            glossary_dirty: false,
            models_tx,
            models_rx,
            models_busy: false,
            history,
            history_query: String::new(),
            history_clear_armed: false,
            pending: None,
            quitting: false,
            hwnd_set: false,
            last_rect: None,
            launched: Instant::now(),
            start_hidden: std::env::args().any(|a| a == crate::autostart::HIDDEN_ARG) && tray.is_ok(),
            autostart: crate::autostart::is_enabled(),
            tab: cc.storage.and_then(|s| eframe::get_value(s, "tab")).unwrap_or(Tab::Text),
            img: ImgTr::default(),
            img_v_down: false,
            img_cancel: Cancel::default(),
            img_tx,
            img_rx,
            file: FileTr::default(),
            file_cancel: Cancel::default(),
            file_tx,
            file_rx,
            notes: None,
            _tray: tray.ok(),
        };
        if let Some(e) = tray_err {
            app.say(e, true);
        }
        // 설정·기록을 읽다 생긴 문제는 함께 보인다
        let warns: Vec<String> = [Config::take_load_warning(), app.history.warning.take()].into_iter().flatten().collect();
        if !warns.is_empty() {
            app.say(warns.join("  /  "), true);
        }
        crate::autostart::refresh_path();
        crate::session::keep_warm();
        app.installed = app.cfg.runners.iter().map(|r| (r.id.clone(), r.installed())).collect();
        app
    }

    fn set_error(&mut self, msg: &str) {
        self.status = msg.to_string();
        self.error = true;
    }

    /// 어느 탭의 번역과도 상관없는 알림. 보고 있는 탭의 상태 줄에 보인다(그 탭이 번역 중이면 진행 상황을 가리지 않게 글 번역 쪽에 둔다)
    fn say(&mut self, msg: String, error: bool) {
        let (m, e) = match self.tab {
            Tab::File if !self.file.busy && !self.file.loading => (&mut self.file.message, &mut self.file.error),
            Tab::Image if !self.img.busy => (&mut self.img.message, &mut self.img.error),
            _ => (&mut self.status, &mut self.error),
        };
        *m = msg;
        *e = error;
    }

    /// 맨 아래의 상태 줄. 탭마다 그 탭의 진행·결과·오류를 보인다
    fn status_bar(&self, ctx: &egui::Context) {
        let secs = |t: Option<Instant>| t.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
        let (busy, text, error) = match self.tab {
            Tab::Text => {
                let parts = self.parts.map(|(d, n)| format!(" · {d}/{n} 끝남")).unwrap_or_default();
                let t = if self.busy { format!("{}{} {:.1}초", self.status, parts, self.started.elapsed().as_secs_f32()) } else { self.status.clone() };
                (self.busy, t, self.error)
            }
            Tab::File => {
                let (d, n) = self.file.progress;
                let t = if self.file.busy { format!("{} · {d}/{n} 문단 {:.0}초", self.file.message, secs(self.file.started)) } else { self.file.message.clone() };
                (self.file.busy || self.file.loading, t, self.file.error)
            }
            Tab::Image => {
                let t = if self.img.busy { format!("{} {:.1}초", self.img.message, secs(self.img.started)) } else { self.img.message.clone() };
                (self.img.busy, t, self.img.error)
            }
        };
        egui::TopBottomPanel::bottom("bottom").frame(theme::bar_frame(ctx, 2)).show(ctx, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.cfg.double_copy {
                    ui.weak("클립보드 번역: Ctrl+C 두 번");
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if busy {
                        theme::spinner(ui);
                    }
                    // 파일 이름이나 오류가 길면 줄이고, 마우스를 올리면 모두 보인다
                    let first = text.lines().next().filter(|l| !l.is_empty()).unwrap_or("준비됨");
                    let mut line = egui::RichText::new(first);
                    if error && !busy {
                        line = line.color(ui.visuals().error_fg_color);
                    }
                    let r = ui.add(egui::Label::new(line).truncate());
                    if text.lines().count() > 1 {
                        r.on_hover_text(&text);
                    }
                });
            });
        });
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

    /// 번역을 바꾸는 것을 모두 이은 글. 같으면 자동 번역이 다시 부르지 않는다
    fn key_of(&self, text: &str, source: Option<&str>, target: &str, r: &crate::config::Runner) -> String {
        [text, source.unwrap_or(""), target, &r.id, &r.model, &r.effort, &self.cfg.glossary].join("|")
    }

    fn start_translate(&mut self, ctx: &egui::Context, force: bool) {
        let text = self.input.trim().to_string();
        if text.is_empty() {
            self.clear_result();
            return;
        }
        self.detect_now();
        let (source, target) = self.langs();
        let Some(runner) = self.cfg.runner().cloned() else { return };
        let key = self.key_of(&text, source.as_deref(), &target, &runner);
        if !force && key == self.last_key {
            return;
        }
        if force && !self.busy && key == self.last_key {
            // 다 된 번역을 다시 시킨 것이므로 새로 번역한다. 실패·중지 뒤에는 last_key가 비어 있어 끝난 조각을 다시 쓴다
            self.chunk_cache.clear();
        }
        self.last_key = key;
        self.output_whole = false;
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
            part: None,
            context: None,
            segmented: false,
            glossary: crate::glossary::parse(&self.cfg.glossary).0,
        };
        let max_chars = self.cfg.chunk_chars;
        let context_chars = self.cfg.chunk_context_chars;
        let parallel = self.cfg.chunk_parallel;
        let n_chunks = runner::split_chunks(&req.text, max_chars).iter().filter(|c| !c.trim().is_empty()).count();
        self.parts = (n_chunks > 1).then_some((0, n_chunks));
        let timeout = Duration::from_secs(self.cfg.timeout_secs.max(5));
        let cancel = self.cancel.clone();
        let cache = self.chunk_cache.clone();
        let tx = self.result_tx.clone();
        let ctx = ctx.clone();
        self.busy = true;
        self.error = false;
        self.started = Instant::now();
        self.status = format!("{} 번역 중… ({} → {})", runner.name, source.as_deref().map(lang::label).unwrap_or("자동"), lang::label(&target));
        if n_chunks > 1 {
            self.status = format!("{} · 긴 글 {}조각", self.status, n_chunks);
        }
        std::thread::spawn(move || {
            let t = Instant::now();
            let r = runner::translate_long(&runner, &req, max_chars, context_chars, parallel, timeout, &cancel, &cache, |done, total, so_far| {
                let _ = tx.send((generation, Msg::Progress(done, total, so_far.to_string())));
                crate::window::repaint_after(&ctx, Duration::ZERO);
            });
            let _ = tx.send((generation, Msg::Done(r, t.elapsed())));
            crate::window::wake(&ctx);
        });
    }

    /// 원문이 비었을 때: 하던 번역을 끊고 번역 칸도 비운다
    fn clear_result(&mut self) {
        if self.busy {
            self.stop();
        }
        self.output.clear();
        self.output_whole = false;
        self.detected = None;
        self.last_key.clear();
        self.last_edit = None;
    }

    fn stop(&mut self) {
        self.cancel.kill();
        self.parts = None;
        self.generation += 1;
        self.busy = false;
        self.last_key.clear();
        self.status = "중지함".into();
    }

    fn from_clipboard(&mut self, ctx: &egui::Context) {
        self.tab = Tab::Text;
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
                Trigger::History => {
                    self.side = Some(Side::History);
                }
                Trigger::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        while let Ok((g, msg)) = self.result_rx.try_recv() {
            if g != self.generation {
                continue;
            }
            let (r, took) = match msg {
                Msg::Progress(done, total, so_far) => {
                    // 나온 데까지 먼저 보여 준다
                    if !so_far.is_empty() {
                        self.output = so_far;
                    }
                    if total > 1 {
                        self.parts = Some((done, total));
                    }
                    continue;
                }
                Msg::Done(r, took) => (r, took),
            };
            self.busy = false;
            let parts = self.parts.take();
            match r {
                Ok(t) => {
                    if let Some(mut e) = self.pending.take() {
                        e.time = history::now();
                        e.output = t.clone();
                        self.history.add(e, self.cfg.history_max);
                    }
                    self.output = t;
                    self.output_whole = true;
                    self.error = false;
                    self.status = match parts {
                        Some((_, n)) => format!("완료 · {}조각 · {:.1}초", n, took.as_secs_f32()),
                        None => format!("완료 · {:.1}초", took.as_secs_f32()),
                    };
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
                        // "(기본 모델)"(빈 값)을 고른 경우는 그대로 둔다
                        if !rn.model.is_empty() && !rn.models.contains(&rn.model) {
                            rn.model = rn.models[0].clone();
                        }
                        rn.fix_effort();
                        let msg = format!("{} 모델 {}개를 받았습니다", rn.name, rn.models.len());
                        self.say(msg, false);
                    }
                    self.cfg.save();
                }
                Err(e) => self.say(format!("모델 목록 받기 실패: {e:#}"), true),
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
                    crate::window::repaint_after(ctx, wait - t.elapsed());
                }
            }
        }
        if self.busy {
            crate::window::repaint_after(ctx, Duration::from_millis(200));
        }
    }

    fn lang_combo(ui: &mut egui::Ui, id: &str, value: &mut String, auto_text: String) -> bool {
        let before = value.clone();
        let shown = if value == "auto" { auto_text.clone() } else { lang::label(value).to_string() };
        egui::ComboBox::from_id_salt(id).selected_text(shown).width(if ui.ctx().content_rect().width() < 960.0 { 120.0 } else { 150.0 }).show_ui(ui, |ui| {
            ui.selectable_value(value, "auto".to_string(), auto_text);
            for l in LANGS {
                ui.selectable_value(value, l.code.to_string(), l.label);
            }
        });
        *value != before
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        let mut fetching = None;
        ui.horizontal(|ui| {
            let auto_src = match self.detected {
                Some((c, conf)) if conf >= lang::SURE => format!("자동 감지: {}", lang::label(c)),
                Some((c, _)) => format!("자동 감지: {}?", lang::label(c)),
                None => "자동 감지".to_string(),
            };
            changed |= Self::lang_combo(ui, "src", &mut self.source, auto_src);
            if theme::swap_button(ui, "원문과 번역 언어 바꾸기").clicked() {
                let (s, t) = self.langs();
                self.source = t;
                self.target = s.unwrap_or_else(|| "auto".into());
                // 번역 중이거나 도중에 멈췄으면 언어만 바꾼다(나오다 만 번역이 원문을 대신하지 않게)
                if self.output_whole && !self.output.is_empty() {
                    self.input = std::mem::take(&mut self.output);
                }
                changed = true;
            }
            let (_, t) = self.langs();
            changed |= Self::lang_combo(ui, "tgt", &mut self.target, format!("자동: {}", lang::label(&t)));

            ui.separator();
            // CLI 선택
            let before = self.cfg.active_runner.clone();
            let red = egui::Color32::from_rgb(210, 50, 50);
            let cur_name = self.cfg.runner().map(|r| r.name.clone()).unwrap_or_default();
            let cur_ok = self.installed.get(&self.cfg.active_runner).copied().unwrap_or(true);
            let cur_text = if cur_ok { egui::RichText::new(cur_name) } else { egui::RichText::new(cur_name).color(red) };
            let installed = self.installed.clone();
            egui::ComboBox::from_id_salt("runner").selected_text(cur_text).show_ui(ui, |ui| {
                for r in &self.cfg.runners {
                    let mut t = egui::RichText::new(&r.name);
                    if !installed.get(&r.id).copied().unwrap_or(true) {
                        t = t.color(red);
                    }
                    ui.selectable_value(&mut self.cfg.active_runner, r.id.clone(), t)
                        .on_hover_text(if installed.get(&r.id).copied().unwrap_or(true) { "" } else { "이 PC에서 찾지 못했습니다" });
                }
            });
            let mut cfg_changed = before != self.cfg.active_runner;
            if cfg_changed {
                // 고르는 사이에 설치했을 수도 있으니 고른 CLI를 다시 찾아본다
                if let Some(r) = self.cfg.runner() {
                    self.installed.insert(r.id.clone(), r.installed());
                }
            }

            if !self.installed.get(&self.cfg.active_runner).copied().unwrap_or(true) {
                ui.colored_label(red, "선택된 CLI를 확인하지 못했습니다.");
            } else if let Some(r) = self.cfg.runner_mut() {
                let m_before = r.model.clone();
                let shown = if r.model.is_empty() { "(기본 모델)".to_string() } else { r.model.clone() };
                // 팝업 크기는 id별로 기억되므로, CLI나 모델 수가 바뀌면 새 id로 다시 잰다(짧은 목록의 크기를 물려받지 않게)
                egui::ComboBox::from_id_salt(("model", r.id.clone(), r.models.len())).selected_text(shown).truncate().width((ui.available_width() - 220.0).clamp(110.0, 210.0)).height(480.0).show_ui(ui, |ui| {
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
                } else if !r.efforts.is_empty() {
                    ui.weak("추론: 없음").on_hover_text("이 모델은 추론 수준을 고를 수 없습니다");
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
                        fetching = Some(format!("{} 모델 목록 받는 중…", rc.name));
                        std::thread::spawn(move || {
                            let res = runner::fetch_models(&rc);
                            let _ = tx.send((rc.id.clone(), res));
                            crate::window::wake(&ctx);
                        });
                    }
                }
            }
            if cfg_changed {
                self.cfg.save();
                changed = true;
            }
        });
        if let Some(m) = fetching {
            self.say(m, false);
        }
        if changed && !self.input.trim().is_empty() {
            self.start_translate(ctx, false);
        }
    }

    /// 옆 패널: 번역 기록
    fn history_panel(&mut self, ui: &mut egui::Ui) {
        let mut open = true;
        let mut load: Option<usize> = None;
        let mut remove: Option<usize> = None;
        let mut clear = false;
        {
            theme::header(ui, "번역 기록", &format!("{}개", self.history.entries.len()), |ui| {
                if ui.button("닫기").clicked() {
                    open = false;
                }
                let label = if self.history_clear_armed { "정말 모두 지우기" } else { "모두 지우기" };
                if ui.add_enabled(!self.history.entries.is_empty(), egui::Button::new(label)).clicked() {
                    clear = self.history_clear_armed;
                    self.history_clear_armed = !self.history_clear_armed;
                }
            });
            ui.add(theme::field(&mut self.history_query).hint_text("찾기: 원문이나 번역문의 글").desired_width(f32::INFINITY));
            if self.cfg.history_max == 0 {
                ui.weak("기록을 남기지 않는 중입니다(설정의 '남길 번역 기록 수'가 0).");
            }
            let q = self.history_query.to_lowercase();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, e) in self.history.entries.iter().enumerate().rev() {
                    if !q.is_empty() && !e.input.to_lowercase().contains(&q) && !e.output.to_lowercase().contains(&q) {
                        continue;
                    }
                    let one = |s: &str| {
                        let line: String = s.lines().next().unwrap_or("").chars().take(80).collect();
                        if line.chars().count() < s.chars().count() { format!("{line}…") } else { line }
                    };
                    theme::card(ui).show(ui, |ui| {
                        ui.set_width(ui.available_width().max(0.0));
                        ui.add(egui::Label::new(egui::RichText::new(format!("{} · {} → {} · {} {}", e.time, lang::label(&e.source), lang::label(&e.target), e.runner, e.model)).weak().small()).wrap());
                        ui.label(one(&e.input));
                        ui.label(egui::RichText::new(one(&e.output)).strong());
                        ui.horizontal(|ui| {
                            if ui.button("불러오기").on_hover_text("원문과 번역을 칸에 넣습니다").clicked() {
                                load = Some(i);
                            }
                            if ui.button("지우기").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                }
            });
        }
        if !open {
            self.side = None;
        }
        if let Some(i) = load {
            if self.busy {
                // 하던 번역이 불러온 글을 덮지 않게 끊는다
                self.stop();
            }
            let e = self.history.entries[i].clone();
            self.input = e.input;
            self.output = e.output;
            self.output_whole = true;
            self.detect_now();
            self.target = e.target;
            self.last_edit = None;
            self.status = format!("기록을 불러왔습니다 ({})", e.time);
            self.error = false;
            // 불러온 내용은 다시 번역하지 않는다
            let (src, tgt) = self.langs();
            if let Some(r) = self.cfg.runner() {
                self.last_key = self.key_of(self.input.trim(), src.as_deref(), &tgt, r);
            }
        }
        if let Some(i) = remove {
            self.history.remove(i);
        }
        if clear {
            self.history.clear();
            self.chunk_cache.clear();
            self.history_clear_armed = false;
            self.say("번역 기록을 모두 지웠습니다".into(), false);
        }
    }

    /// 옆 패널: 설정
    fn settings_panel(&mut self, ui: &mut egui::Ui) {
        let mut open = true;
        let mut save = false;
        theme::header(ui, "설정", "바로 저장됨", |ui| {
            if ui.button("닫기").clicked() {
                open = false;
            }
            if ui.button("업데이트 노트").on_hover_text("새로워진 점을 봅니다").clicked() {
                self.notes = Some(0);
            }
        });
        egui::ScrollArea::vertical().id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
            let num = |ui: &mut egui::Ui, label: &str, d: egui::DragValue<'_>, hint: &str| {
                let mut changed = false;
                theme::row(ui, label, |ui| {
                    let r = ui.add(d);
                    changed = r.changed();
                    if !hint.is_empty() {
                        r.on_hover_text(hint);
                    }
                });
                changed
            };
            theme::section(ui, "화면", |ui| {
                theme::row(ui, "테마", |ui| {
                    let now = theme::THEMES.iter().find(|t| t.0 == self.cfg.theme).unwrap_or(&theme::THEMES[0]).1;
                    egui::ComboBox::from_id_salt("theme").selected_text(now).width(150.0).show_ui(ui, |ui| {
                        for (id, label) in theme::THEMES {
                            if ui.selectable_value(&mut self.cfg.theme, id.to_string(), label).changed() {
                                theme::set(ui.ctx(), id);
                                save = true;
                            }
                        }
                    });
                });
            });
            theme::section(ui, "언어", |ui| {
                theme::row(ui, "주 언어", |ui| save |= pick_lang(ui, "pl", &mut self.cfg.primary_lang));
                theme::row(ui, "보조 언어", |ui| save |= pick_lang(ui, "sl", &mut self.cfg.secondary_lang));
                theme::note(ui, "주 언어로 쓴 글은 보조 언어로, 그 밖의 글은 주 언어로 번역합니다.");
            });
            theme::section(ui, "번역 시작", |ui| {
                if theme::check(ui, &mut self.cfg.double_copy, "Ctrl+C 두 번으로 클립보드 글 번역").changed() {
                    self.double_copy.enabled.store(self.cfg.double_copy, Ordering::Relaxed);
                    save = true;
                }
                if num(ui, "두 번 누르는 간격(ms)", egui::DragValue::new(&mut self.cfg.double_copy_ms).range(200..=1500), "") {
                    self.double_copy.window_ms.store(self.cfg.double_copy_ms, Ordering::Relaxed);
                    save = true;
                }
                save |= theme::check(ui, &mut self.cfg.auto_translate, "입력 중 자동 번역").on_hover_text("입력이 멈추면 번역합니다").changed();
                save |= num(ui, "기다리는 시간(ms)", egui::DragValue::new(&mut self.cfg.debounce_ms).range(200..=3000), "입력이 멈춘 뒤 이만큼 기다렸다가 번역합니다");
                save |= num(ui, "시간 제한(초, 조각마다)", egui::DragValue::new(&mut self.cfg.timeout_secs).range(10..=600), "");
            });
            theme::section(ui, "긴 글", |ui| {
                save |= num(ui, "긴 글 나누기(자)", egui::DragValue::new(&mut self.cfg.chunk_chars).range(0..=20000), "원문이 이보다 길면 문단 단위로 나눠 번역합니다. 0이면 나누지 않습니다");
                save |= num(
                    ui,
                    "긴 글 동시 번역(조각)",
                    egui::DragValue::new(&mut self.cfg.chunk_parallel).range(1..=8),
                    "나눈 조각을 몇 개씩 동시에 번역할지. 많을수록 빠르고, 1이면 차례로 번역하며 앞 조각의 번역을 이어 받아 용어와 말투가 더 고릅니다",
                );
                save |= num(
                    ui,
                    "조각 사이 문맥(자)",
                    egui::DragValue::new(&mut self.cfg.chunk_context_chars).range(0..=3000),
                    "다음 조각을 보낼 때 앞 조각의 끝부분을 이만큼 함께 보내 문맥을 잇습니다(동시에 번역할 때는 원문만). 0이면 보내지 않습니다",
                );
            });
            theme::section(ui, "파일 번역", |ui| {
                save |= num(
                    ui,
                    "파일 번역 동시 실행",
                    egui::DragValue::new(&mut self.cfg.file_parallel).range(1..=8),
                    "파일을 번역할 때 CLI를 몇 개까지 함께 돌릴지. 많을수록 빠르지만 CLI 사용량을 빨리 쓰고 사용 한도에 걸리기 쉽습니다",
                );
            });
            theme::section(ui, "번역 기록", |ui| {
                if num(ui, "남길 번역 기록 수", egui::DragValue::new(&mut self.cfg.history_max).range(0..=5000), "0이면 기록을 남기지 않습니다") {
                    if self.cfg.history_max > 0 {
                        self.history.trim(self.cfg.history_max);
                    }
                    save = true;
                }
                save |= num(
                    ui,
                    "기록 남길 날수",
                    egui::DragValue::new(&mut self.cfg.history_days).range(0..=3650),
                    "이보다 오래된 기록은 프로그램을 시작할 때 지웁니다. 0이면 날짜로 지우지 않습니다",
                );
            });
            theme::section(ui, "프로그램", |ui| {
                if theme::check(ui, &mut self.autostart, "Windows 시작 때 자동 실행").on_hover_text("이 PC에 로그인하면 창 없이 트레이에서 시작합니다").changed() {
                    if let Err(e) = crate::autostart::set(self.autostart) {
                        self.autostart = crate::autostart::is_enabled();
                        self.say(e, true);
                    }
                }
                save |= theme::check(ui, &mut self.cfg.close_to_tray, "창을 닫으면 트레이로 숨김").changed();
            });
            theme::section(ui, "데이터", |ui| {
                theme::row(ui, "설정 파일", |ui| {
                    if ui.button("열기").on_hover_text(Config::path().display().to_string()).clicked() {
                        let _ = std::process::Command::new("explorer").arg(Config::path()).spawn();
                    }
                });
                theme::row(ui, "데이터 폴더", |ui| {
                    let dir = Config::path().parent().map(|d| d.to_path_buf()).unwrap_or_default();
                    let hint = format!("{}\n설정(config.json), 번역 기록(history.jsonl), 창 상태(window.ron)가 있습니다", dir.display());
                    if ui.button("폴더 열기").on_hover_text(hint).clicked() {
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                    }
                });
                theme::note(ui, "CLI 명령과 모델 목록은 설정 파일의 runners에서 고칠 수 있습니다.");
            });
        });
        if !open {
            self.side = None;
        }
        if save {
            self.cfg.save();
        }
    }
}

impl App {
    fn glossary_export(&mut self) {
        let Some(path) = rfd::FileDialog::new().set_title("용어집 내보내기").add_filter("CSV", &["csv"]).set_file_name("용어집.csv").save_file() else { return };
        let rows = crate::glossary::rows(&self.cfg.glossary);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match std::fs::write(&path, crate::glossary_csv::to_csv(&rows)) {
            Ok(()) if rows.is_empty() => self.say(format!("용어집이 비어 있어 양식만 내보냈습니다. 둘째 줄부터 한 줄에 하나씩 적으세요 · {name}"), false),
            Ok(()) => self.say(format!("용어 {}개를 내보냈습니다 · {name}", rows.len()), false),
            Err(e) => self.say(format!("용어집을 저장하지 못했습니다. 파일이 다른 프로그램에서 열려 있으면 닫고 다시 하세요: {e}"), true),
        }
    }

    fn glossary_pick(&mut self) {
        let Some(path) = rfd::FileDialog::new().set_title("용어집 가져오기").add_filter("CSV", &["csv", "txt"]).pick_file() else { return };
        match crate::glossary_csv::load(&path) {
            Ok(i) => self.glossary_import = Some(i),
            Err(e) => self.say(format!("용어집을 가져오지 못했습니다: {e:#}"), true),
        }
    }

    /// 가져올 파일을 검사한 결과. 여기서 고르기 전에는 용어집을 바꾸지 않는다
    fn glossary_import_view(ui: &mut egui::Ui, import: &crate::glossary_csv::Import, now: &[(String, String)]) -> ImportChoice {
        let mut choice = ImportChoice::Wait;
        let d = import.diff(now);
        // 수가 같아도 순서만 바뀐 파일이면 적용할 수 있다
        let mut merged = now.to_vec();
        import.merge(&mut merged);
        theme::card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.add(egui::Label::new(egui::RichText::new(&import.name).strong()).truncate());
            ui.label(format!("새 용어 {}개 · 번역이 바뀌는 용어 {}개 · 그대로 {}개", d.new, d.changed, d.same));
            theme::note(ui, "합치기: 새 용어를 더하고 바뀐 번역을 고칩니다. 파일의 순서대로 위에 놓습니다.");
            theme::note(ui, &format!("모두 바꾸기: 파일의 용어만 남깁니다. 파일에 없는 용어 {}개는 지웁니다.", d.missing));
            ui.horizontal_wrapped(|ui| {
                if theme::primary(ui, merged != now, "합치기").clicked() {
                    choice = ImportChoice::Merge;
                }
                if ui.add_enabled(!import.terms.is_empty() && import.terms != now, egui::Button::new("모두 바꾸기")).clicked() {
                    choice = ImportChoice::Replace;
                }
                if ui.button("취소").clicked() {
                    choice = ImportChoice::Cancel;
                }
            });
        });
        if import.issues.is_empty() {
            ui.weak("걸러낸 줄이 없습니다.");
            return choice;
        }
        let dup = import.issues.iter().filter(|i| i.duplicate).count();
        theme::header(ui, &format!("걸러낸 줄 {}개", import.issues.len()), &format!("양식 {} · 중복 {dup}", import.issues.len() - dup), |ui| {
            if ui.button("목록 복사").clicked() {
                ui.ctx().copy_text(import.issues_text());
            }
        });
        const SHOWN: usize = 300;
        for i in import.issues.iter().take(SHOWN) {
            ui.add(egui::Label::new(egui::RichText::new(format!("{}번째 줄: {}", i.line, i.reason)).color(ui.visuals().error_fg_color).small()).wrap());
            ui.add(egui::Label::new(&i.text).truncate());
        }
        if import.issues.len() > SHOWN {
            ui.weak(format!("… 그 밖에 {}개. 목록 복사로 모두 볼 수 있습니다", import.issues.len() - SHOWN));
        }
        choice
    }

    /// 옆 패널: 용어집
    fn glossary_panel(&mut self, ui: &mut egui::Ui) {
        let mut open = true;
        let mut save = false;
        let mut rows_changed = false;
        // 맨 아래에 고정한다. 목록이 길어도 함께 밀려나지 않는다
        let mut pick = false;
        egui::TopBottomPanel::bottom("glossary-csv").resizable(false).frame(egui::Frame::new().inner_margin(egui::Margin { top: 8, ..Default::default() })).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                pick = ui.button("CSV 가져오기…").on_hover_text("고친 CSV 파일을 검사해서 보여 준 뒤 적용합니다").clicked();
                if ui.button("CSV 내보내기…").on_hover_text("메모장이나 엑셀에서 고칠 수 있는 파일로 저장합니다. 용어집이 비어 있으면 양식만 저장합니다").clicked() {
                    self.glossary_export();
                }
            });
        });
        {
            let count = format!("{}개", crate::glossary::parse(&self.cfg.glossary).0.len());
            theme::header(ui, "용어집", &count, |ui| {
                if ui.button("닫기").clicked() {
                    open = false;
                }
                let label = if self.glossary_as_text { "목록 보기" } else { "원본 보기" };
                if ui.button(label).on_hover_text("한 줄에 하나씩 \"원문 = 번역\"으로 적은 글을 한꺼번에 붙여 넣거나 고칩니다").clicked() {
                    self.glossary_as_text = !self.glossary_as_text;
                    self.glossary_rows = crate::glossary::rows(&self.cfg.glossary);
                }
            });
            ui.add(egui::Label::new(egui::RichText::new("다음 번역부터 쓰입니다. 그대로 둘 이름은 양쪽을 같게 적습니다.").weak().small()).wrap());
            if pick {
                self.glossary_pick();
            }
            if let Some(import) = self.glossary_import.take() {
                let now = crate::glossary::rows(&self.cfg.glossary);
                let choice = egui::ScrollArea::vertical().id_salt("import").auto_shrink([false, false]).show(ui, |ui| Self::glossary_import_view(ui, &import, &now)).inner;
                match choice {
                    ImportChoice::Wait => self.glossary_import = Some(import),
                    ImportChoice::Cancel => {}
                    choice => {
                        let mut rows = crate::glossary::rows(&self.cfg.glossary);
                        let d = import.diff(&rows);
                        let mut msg = format!("용어집을 가져왔습니다 · 새 용어 {}개 · 바뀐 용어 {}개", d.new, d.changed);
                        if choice == ImportChoice::Replace {
                            rows = import.terms.clone();
                            msg += &format!(" · 지운 용어 {}개", d.missing);
                        } else {
                            import.merge(&mut rows);
                        }
                        if !import.issues.is_empty() {
                            msg += &format!(" · 걸러낸 줄 {}개", import.issues.len());
                        }
                        self.glossary_rows = rows;
                        self.say(msg, false);
                        rows_changed = true;
                        save = true;
                    }
                }
            } else if self.glossary_as_text {
                let bad = crate::glossary::parse(&self.cfg.glossary).1;
                if bad > 0 {
                    ui.colored_label(ui.visuals().error_fg_color, format!("읽지 못한 줄 {bad}개 (= 양쪽에 낱말이 있어야 합니다)"));
                }
                let h = ui.available_height();
                let r = theme::text_pane(ui, "glossary-text", h, &mut self.cfg.glossary, "library = 도서관\nLumen = Lumen");
                self.glossary_dirty |= r.changed();
                save |= r.lost_focus();
            } else {
            // 새 용어 더하기
            // 칸 하나의 크기: 단추(62)와 "=", 사이 간격을 뺀 나머지를 둘로 나눈다
            let field = |ui: &egui::Ui| egui::vec2(((ui.available_width() - 62.0 - 10.0 - 3.0 * ui.spacing().item_spacing.x) / 2.0).max(50.0), theme::CONTROL_H);
            let button = egui::vec2(62.0, theme::CONTROL_H);
            ui.horizontal(|ui| {
                let size = field(ui);
                let a = ui.add_sized(size, theme::field(&mut self.glossary_new.0).hint_text("원문"));
                ui.label("=");
                let b = ui.add_sized(size, theme::field(&mut self.glossary_new.1).hint_text("번역"));
                let ready = !self.glossary_new.0.trim().is_empty() && !self.glossary_new.1.trim().is_empty();
                let enter = (a.lost_focus() || b.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let add = ui.add_enabled(ready, egui::Button::new("추가").min_size(button));
                if ready && (add.clicked() || enter) {
                    self.glossary_rows.insert(0, std::mem::take(&mut self.glossary_new));
                    rows_changed = true;
                    save = true;
                    a.request_focus();
                }
            });
            ui.add(theme::field(&mut self.glossary_query).hint_text("찾기: 원문이나 번역의 글").desired_width(f32::INFINITY));
            ui.separator();
            let q = self.glossary_query.trim().to_lowercase();
            let mut remove = None;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if self.glossary_rows.is_empty() {
                    ui.weak("아직 없습니다. 위 칸에 적고 추가를 누르세요.");
                }
                // 원본 글·CSV 파일과 같은 순서로 보인다. 새로 더한 것은 맨 앞에 넣는다
                for (i, row) in self.glossary_rows.iter_mut().enumerate() {
                    let editing = [0, 1].iter().any(|k| ui.memory(|m| m.has_focus(egui::Id::new(("glossary", i, *k)))));
                    // 고치는 중인 줄은 찾는 글과 달라져도 사라지지 않게 한다
                    if !q.is_empty() && !editing && !row.0.to_lowercase().contains(&q) && !row.1.to_lowercase().contains(&q) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        let size = field(ui);
                        for k in [0, 1] {
                            if k == 1 {
                                ui.label("=");
                            }
                            let text = if k == 0 { &mut row.0 } else { &mut row.1 };
                            let mut edit = theme::field(text).id(egui::Id::new(("glossary", i, k)));
                            // 한쪽이 빈 줄은 번역에 쓰이지 않는다
                            edit = edit.hint_text(egui::RichText::new("비어 있음").color(ui.visuals().error_fg_color));
                            let r = ui.add_sized(size, edit);
                            rows_changed |= r.changed();
                            save |= r.lost_focus();
                        }
                        if ui.add(egui::Button::new("지우기").min_size(button)).clicked() {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove {
                self.glossary_rows.remove(i);
                rows_changed = true;
                save = true;
            }
            }
        }
        if rows_changed {
            self.cfg.glossary = crate::glossary::to_text(&self.glossary_rows);
            self.glossary_dirty = true;
        }
        if !open {
            self.side = None;
        }
        if self.glossary_dirty && (save || !open) {
            self.glossary_dirty = false;
            self.cfg.save();
        }
    }

    /// 파일 번역의 (원문 언어, 대상 언어): 위쪽 줄의 언어 선택을 따르고, 자동이면 파일에서 알아낸 언어로
    fn file_langs(&self) -> (Option<String>, String) {
        let det = self.file.detected;
        let source = if self.source == "auto" { det.filter(|(_, c)| *c >= lang::SURE).map(|(c, _)| c.to_string()) } else { Some(self.source.clone()) };
        let target = if self.target == "auto" {
            let guess = source.clone().or(det.map(|(c, _)| c.to_string())).unwrap_or_default();
            lang::auto_target(&guess, &self.cfg.primary_lang, &self.cfg.secondary_lang)
        } else {
            self.target.clone()
        };
        (source, target)
    }

    fn file_pick(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        if self.file.busy {
            self.file.message = "번역 중에는 파일을 바꿀 수 없습니다. 먼저 중지하세요".into();
            self.file.error = true;
            return;
        }
        let gen = self.file.generation + 1;
        self.file = FileTr { generation: gen, path: Some(path.clone()), ..Default::default() };
        if crate::doc::Kind::of(&path).is_none() {
            self.file.message = "지원하는 파일은 Word(.docx), PowerPoint(.pptx), PDF입니다".into();
            self.file.error = true;
            return;
        }
        self.file.loading = true;
        self.file.message = if crate::doc::Kind::of(&path) == Some(crate::doc::Kind::Pdf) {
            "PDF를 Word로 바꾸는 중… (쪽이 많으면 오래 걸립니다)".into()
        } else {
            "파일을 읽는 중…".into()
        };
        let tx = self.file_tx.clone();
        let det = self.detector.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = crate::doc::load(&path).map(|d| {
                let found = det.detect(&crate::doc::sample(&d)).map(|x| (x.code, x.confidence));
                (Arc::new(d), found)
            });
            let _ = tx.send((gen, FileMsg::Loaded(r)));
            crate::window::wake(&ctx);
        });
    }

    fn poll_file(&mut self) {
        while let Ok((g, msg)) = self.file_rx.try_recv() {
            if g != self.file.generation {
                continue;
            }
            match msg {
                FileMsg::Loaded(r) => {
                    self.file.loading = false;
                    match r {
                        Ok((d, det)) => {
                            self.file.message = if d.segments.is_empty() {
                                self.file.error = true;
                                "파일에서 번역할 글을 찾지 못했습니다".into()
                            } else {
                                format!("{} 파일 · 번역할 문단 {}개", d.kind.label(), d.segments.len())
                            };
                            self.file.doc = Some(d);
                            self.file.detected = det;
                        }
                        Err(e) => {
                            self.file.message = format!("{e:#}");
                            self.file.error = true;
                        }
                    }
                }
                FileMsg::Progress(d, n) => self.file.progress = (d, n),
                FileMsg::Done(r, took) => {
                    self.file.busy = false;
                    match r {
                        Ok(p) => {
                            self.file.message = format!("완료 · {:.1}초 · {}", took.as_secs_f32(), p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                            self.file.error = false;
                            self.file.made = Some(p.clone());
                            self.file.result = Some(p);
                        }
                        Err(_) if self.file_cancel.is_cancelled() => {
                            self.file.message = "중지함".into();
                            self.file.error = false;
                        }
                        Err(e) => {
                            self.file.message = format!("{e:#}");
                            self.file.error = true;
                        }
                    }
                }
            }
        }
    }

    fn file_start(&mut self, ctx: &egui::Context) {
        let Some(doc) = self.file.doc.clone() else { return };
        let Some(runner) = self.cfg.runner().cloned() else { return };
        // 저장할 폴더를 지정하기로 하고 정하지 않았으면 시작하지 않는다(단추도 눌리지 않는다)
        let Some(dir) = self.cfg.file_dir().map(str::to_string) else { return };
        let dir = if dir.is_empty() { doc.path.parent().map(|p| p.to_path_buf()).unwrap_or_default() } else { std::path::PathBuf::from(dir) };
        if !dir.as_os_str().is_empty() && !dir.is_dir() {
            self.file.message = format!("저장할 폴더가 없습니다: {}", dir.display());
            self.file.error = true;
            return;
        }
        let Some(name) = crate::doc::out_name(&self.file.out, doc.kind) else {
            self.file.message = "파일 이름을 확인하세요. 비어 있거나 쓸 수 없는 글자(\\ / : * ? \" < > |)가 있습니다".into();
            self.file.error = true;
            return;
        };
        let mut out = dir.join(&name);
        if crate::doc::same_file(&out, &doc.path) {
            self.file.message = "원본과 같은 파일에는 저장할 수 없습니다".into();
            self.file.error = true;
            return;
        }
        // 다른 파일을 덮어쓰지 않는다. 방금 이 파일을 번역해 만든 결과는 다시 써도 된다
        if out.exists() && self.file.made.as_ref() != Some(&out) {
            if self.file.out_custom {
                self.file.message = format!("같은 이름의 파일이 이미 있습니다: {name}. 파일 이름을 바꾸세요");
                self.file.error = true;
                return;
            }
            out = crate::doc::default_out_path(&doc.path, doc.kind, self.cfg.file_dir().unwrap_or(""), &self.file_langs().1);
        }
        self.file.out = out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(name);
        let (source, target) = self.file_langs();
        let english = |c: &str| lang::by_code(c).map(|l| l.english.to_string()).unwrap_or_else(|| c.to_string());
        let fallback = if target == self.cfg.primary_lang { &self.cfg.secondary_lang } else { &self.cfg.primary_lang };
        let job = crate::doc::Job {
            runner,
            request: Request {
                text: String::new(),
                source_english: source.as_deref().map(english),
                target_english: english(&target),
                fallback_english: english(fallback),
                part: None,
                context: None,
                segmented: false,
                glossary: crate::glossary::parse(&self.cfg.glossary).0,
            },
            batch_chars: self.cfg.chunk_chars,
            parallel: self.cfg.file_parallel,
            timeout: Duration::from_secs(self.cfg.timeout_secs.max(5)),
        };
        self.file_cancel.kill();
        self.file_cancel = Cancel::default();
        let cancel = self.file_cancel.clone();
        self.file.busy = true;
        self.file.error = false;
        self.file.result = None;
        self.file.progress = (0, doc.segments.len());
        self.file.started = Some(Instant::now());
        self.file.message = format!("{} 번역 중… ({} → {}, 동시 {})", job.runner.name, source.as_deref().map(lang::label).unwrap_or("자동"), lang::label(&target), job.parallel.clamp(1, 8));
        let gen = self.file.generation;
        let tx = self.file_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let t = Instant::now();
            let ptx = tx.clone();
            let pctx = ctx.clone();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::doc::translate_file(&doc, &job, &out, &cancel, move |d, n| {
                    let _ = ptx.send((gen, FileMsg::Progress(d, n)));
                    crate::window::repaint_after(&pctx, Duration::ZERO);
                })
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("파일 번역 중 내부 오류가 났습니다")))
            .map(|_| out);
            let _ = tx.send((gen, FileMsg::Done(r, t.elapsed())));
            crate::window::wake(&ctx);
        });
    }

    fn file_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut pick: Option<std::path::PathBuf> = None;
        let mut start = false;
        let width = ui.available_width().min(720.0);
        let side = ((ui.available_width() - width) / 2.0).max(0.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width((width - ui.spacing().scroll.bar_width - 8.0).max(0.0));
            theme::header(ui, "번역할 파일", "Word(.docx), PowerPoint(.pptx), PDF", |_| {});
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width().max(0.0));
                ui.vertical_centered(|ui| {
                    ui.add_space(12.0);
                    match &self.file.path {
                        Some(p) => {
                            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate()).on_hover_text(p.display().to_string());
                        }
                        None => {
                            ui.weak("파일을 창에 끌어 놓거나 고르세요");
                        }
                    }
                    let label = if self.file.path.is_some() { "다른 파일 고르기…" } else { "파일 고르기…" };
                    if ui.add_enabled(!self.file.busy, egui::Button::new(label)).clicked() {
                        pick = rfd::FileDialog::new().set_title("번역할 파일").add_filter("문서 (docx, pptx, pdf)", &["docx", "pptx", "pdf"]).pick_file();
                    }
                    ui.add_space(4.0);
                });
            });
            ui.add_space(4.0);
            theme::header(ui, "저장할 곳", "", |_| {});
            ui.add_enabled_ui(!self.file.busy, |ui| {
                let mut save = ui.radio_value(&mut self.cfg.file_out_custom, false, "원본 파일과 같은 폴더").changed();
                save |= ui.radio_value(&mut self.cfg.file_out_custom, true, "다른 폴더 지정").changed();
                if self.cfg.file_out_custom {
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), theme::CONTROL_H), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("폴더 고르기…").clicked() {
                            let mut dlg = rfd::FileDialog::new().set_title("번역한 파일을 저장할 폴더");
                            if !self.cfg.file_out_dir.is_empty() {
                                dlg = dlg.set_directory(&self.cfg.file_out_dir);
                            }
                            if let Some(d) = dlg.pick_folder() {
                                self.cfg.file_out_dir = d.to_string_lossy().to_string();
                                save = true;
                            }
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add_space(22.0);
                            if self.cfg.file_dir().is_none() {
                                ui.colored_label(ui.visuals().error_fg_color, "폴더를 골라야 번역을 시작할 수 있습니다");
                            } else {
                                ui.add(egui::Label::new(&self.cfg.file_out_dir).truncate()).on_hover_text(&self.cfg.file_out_dir);
                            }
                        });
                    });
                }
                if save {
                    self.cfg.save();
                }
            });
            if let Some(doc) = self.file.doc.clone() {
                let (source, target) = self.file_langs();
                ui.add_space(4.0);
                let langs = format!("{} → {} (위쪽 줄의 언어 선택을 따릅니다)", source.as_deref().map(lang::label).unwrap_or("자동(알 수 없음)"), lang::label(&target));
                theme::header(ui, "저장할 파일 이름", &langs, |_| {});
                // 이름: 직접 바꾸지 않았으면 대상 언어와 폴더에 맞춰 정한다
                let dir = self.cfg.file_dir().unwrap_or("").to_string();
                let key = (target.clone(), dir);
                if !self.file.busy && !self.file.out_custom && self.file.out_for.as_ref() != Some(&key) {
                    let p = crate::doc::default_out_path(&doc.path, doc.kind, &key.1, &target);
                    self.file.out = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.file.out_for = Some(key);
                }
                if ui.add_enabled(!self.file.busy, theme::field(&mut self.file.out).desired_width(f32::INFINITY)).changed() {
                    self.file.out_custom = true;
                }
                if !doc.note.is_empty() {
                    ui.weak(doc.note);
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.file.busy {
                    if ui.button("중지").clicked() {
                        self.file_cancel.kill();
                    }
                    let (d, n) = self.file.progress;
                    ui.add(egui::ProgressBar::new(if n > 0 { d as f32 / n as f32 } else { 0.0 }).desired_width(ui.available_width()).desired_height(theme::CONTROL_H).corner_radius(6.0).text(format!("{d}/{n} 문단")));
                    crate::window::repaint_after(ctx, Duration::from_millis(500));
                } else {
                    let ready = self.file.doc.as_ref().is_some_and(|d| !d.segments.is_empty()) && !self.file.loading;
                    let folder = self.cfg.file_dir().is_some();
                    let r = theme::primary(ui, ready && folder, "번역 시작");
                    let r = if folder { r } else { r.on_disabled_hover_text("저장할 폴더를 먼저 고르세요") };
                    if r.clicked() {
                        start = true;
                    }
                    if let Some(p) = &self.file.result {
                        if ui.button("파일 열기").clicked() {
                            let _ = std::process::Command::new("explorer").arg(p).spawn();
                        }
                        if ui.button("폴더 열기").clicked() {
                            let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
                        }
                    }
                }
            });
        });
        });
        });
        if let Some(p) = pick {
            self.file_pick(ctx, p);
        }
        if start {
            self.file_start(ctx);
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
        // 자동 실행(--hidden): eframe은 첫 화면을 그린 뒤 창을 보이므로, 그 뒤에 숨겨 트레이에만 둔다
        if self.start_hidden && self.hwnd_set {
            if self.launched.elapsed() > Duration::from_millis(400) {
                crate::window::hide();
                self.start_hidden = false;
            } else {
                // 첫 화면 전이라 창이 아직 보이지 않으므로 window::repaint_after를 쓰지 않는다
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        // 고른 CLI가 띄워 두기를 쓰면 미리 띄운다(1초에 한 번만 확인. 숨어 있을 때는 session::keep_warm이 한다)
        if self.last_prewarm.elapsed() > Duration::from_secs(1) && crate::window::is_visible() {
            self.last_prewarm = Instant::now();
            crate::session::want(self.cfg.runner().filter(|r| self.installed.get(&r.id).copied().unwrap_or(true)));
        }
        // 창을 옮기거나 크기를 바꾸면, 자동 저장(5초마다, 그릴 때만 돈다)이 놓치지 않게 저장 시점 뒤에 한 번 더 그린다
        let rect = ctx.input(|i| i.viewport().outer_rect);
        if rect.is_some() && rect != self.last_rect {
            self.last_rect = rect;
            crate::window::repaint_after(ctx, Duration::from_millis(5500));
        }
        // 기록 패널 열고 닫기, 패널 너비 끌기 같은 마우스 조작 뒤에도 같은 이유로 한 번 더 그린다
        if ctx.input(|i| i.pointer.any_released()) {
            crate::window::repaint_after(ctx, Duration::from_millis(5500));
        }
        // 창 닫기 → 트레이로 숨김 (끝내기는 트레이 메뉴)
        if ctx.input(|i| i.viewport().close_requested()) && self.cfg.close_to_tray && !self.quitting && self._tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::window::hide();
        }
        self.poll(ctx);
        self.poll_file();
        self.poll_img();
        // 창에 끌어 놓은 파일: 그림은 이미지 번역, 문서는 파일 번역으로
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(p) = dropped.into_iter().next() {
            if crate::picture::is_image(&p) {
                self.tab = Tab::Image;
                self.img_load_file(ctx, &p);
            } else {
                self.tab = Tab::File;
                self.file_pick(ctx, p);
            }
        }
        // 이미지 탭: 글 칸에 있지 않을 때 Ctrl+V는 클립보드의 그림 붙여넣기
        if self.tab == Tab::Image && !ctx.wants_keyboard_input() {
            // egui는 클립보드에 글이 있을 때만 Ctrl+V를 알려 주고(Paste), 그림만 있으면 키 입력을 삼킨다.
            // 그래서 창이 앞에 있을 때 Ctrl과 V가 눌렸는지를 직접 보고, 눌린 순간에 한 번만 붙여 넣는다.
            let focused = ctx.input(|i| i.focused);
            let v_down = focused && crate::hotkey::ctrl_v_down();
            let paste_event = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
            if (v_down && !self.img_v_down) || (paste_event && !self.img_v_down && !v_down) {
                self.img_paste(ctx);
            }
            self.img_v_down = v_down;
        } else {
            self.img_v_down = false;
        }

        if self.tab == Tab::Text && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)) {
            self.start_translate(ctx, true);
        }

        egui::TopBottomPanel::top("top").frame(theme::bar_frame(ctx, 8)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (t, label) in [(Tab::Text, "글 번역"), (Tab::File, "파일 번역"), (Tab::Image, "이미지 번역")] {
                    if ui.selectable_label(self.tab == t, egui::RichText::new(label).strong()).clicked() {
                        self.tab = t;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (side, label, hint) in [
                        (Side::Settings, "⚙ 설정", "프로그램 설정"),
                        (Side::History, "기록", "번역 기록"),
                        (Side::Glossary, "용어집", "이름이나 업무 용어를 어떻게 번역할지 정해 둡니다"),
                    ] {
                        let open = self.side == Some(side);
                        if ui.add(egui::Button::new(label).selected(open)).on_hover_text(hint).clicked() {
                            self.side = (!open).then_some(side);
                        }
                    }
                });
            });
            self.top_bar(ui, ctx);
        });

        self.status_bar(ctx);

        if let Some(side) = self.side {
            theme::side_panel(ctx, |ui| match side {
                Side::Glossary => self.glossary_panel(ui),
                Side::History => self.history_panel(ui),
                Side::Settings => self.settings_panel(ui),
            });
        }
        if self.glossary_dirty && self.side != Some(Side::Glossary) {
            // 적던 중에 용어집 패널을 닫거나 다른 패널로 바꾼 경우
            self.glossary_dirty = false;
            self.cfg.save();
        }

        match self.tab {
            Tab::File => {
                egui::CentralPanel::default().frame(theme::body_frame(ctx)).show(ctx, |ui| self.file_tab(ui, ctx));
            }
            Tab::Image => {
                egui::CentralPanel::default().frame(theme::body_frame(ctx)).show(ctx, |ui| self.image_tab(ui, ctx));
            }
            Tab::Text => self.text_tab(ctx),
        }

        if let Some(tab) = &mut self.notes {
            if !crate::notes::popup(ctx, tab) {
                self.notes = None;
            }
        }
    }

    /// 트레이에서 끝낼 때는 창이 숨어 있어 끝날 때 저장이 안 될 수 있으므로 자주 저장한다(작은 파일)
    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "side", &self.side);
        eframe::set_value(storage, "tab", &self.tab);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::tray::EXITING.store(true, std::sync::atomic::Ordering::SeqCst);
        self.cancel.kill();
        self.file_cancel.kill();
        self.img_cancel.kill();
        crate::session::shutdown();
        self.cfg.save();
    }
}

impl App {
    fn text_tab(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(theme::body_frame(ctx)).show(ctx, |ui| {
            theme::columns(ui, |cols| {
                // 원문
                let ui = &mut cols[0];
                let width = ui.available_width();
                theme::header(ui, "원문", &format!("{}자", self.input.chars().count()), |ui| {
                    if ui.add_enabled(!self.input.is_empty(), egui::Button::new("지우기")).clicked() {
                        self.input.clear();
                        self.clear_result();
                    }
                    // 칸이 좁으면 이름을 줄이고, 아주 좁으면 뺀다(Ctrl+V로 넣을 수 있다)
                    let paste = if width < 320.0 { "붙여넣기" } else { "붙여넣고 번역" };
                    if width >= 240.0 && ui.button(paste).on_hover_text("클립보드의 글을 넣고 바로 번역합니다").clicked() {
                        self.from_clipboard(ui.ctx());
                    }
                    // 번역하는 중이라도 글을 고쳤으면 다시 시킬 수 있다
                    let text = self.input.trim();
                    let running = self.busy && self.pending.as_ref().is_some_and(|p| p.input == text);
                    if theme::primary(ui, !text.is_empty() && !running, "번역").on_hover_text("Ctrl+Enter").clicked() {
                        let ctx = ui.ctx().clone();
                        self.start_translate(&ctx, true);
                    }
                });
                let h = ui.available_height();
                let r = theme::text_pane(ui, "in", h, &mut self.input, "번역할 글을 입력하거나 붙여 넣으세요 (Ctrl+Enter: 바로 번역)");
                if r.changed() {
                    self.last_edit = Some(Instant::now());
                    if self.input.trim().is_empty() {
                        self.clear_result();
                    }
                }

                // 번역 결과
                let ui = &mut cols[1];
                theme::header(ui, "번역", "", |ui| {
                    if ui.add_enabled(!self.output.is_empty(), egui::Button::new("복사")).clicked() {
                        ui.ctx().copy_text(self.output.clone());
                        self.status = "번역문을 복사했습니다".into();
                        self.error = false;
                    }
                    if ui.add_enabled(!self.input.trim().is_empty() && !self.busy, egui::Button::new("다시")).on_hover_text("처음부터 다시 번역합니다").clicked() {
                        let ctx = ui.ctx().clone();
                        self.start_translate(&ctx, true);
                    }
                    if ui.add_enabled(self.busy, egui::Button::new("중지")).clicked() {
                        self.stop();
                    }
                });
                let h = ui.available_height();
                let mut out = self.output.as_str();
                theme::text_pane(ui, "out", h, &mut out, "번역이 여기에 나옵니다");
            });
        });
    }
}

// ---------- 이미지 번역 탭 ----------
impl App {
    fn img_set(&mut self, ctx: &egui::Context, pic: crate::picture::Picture, name: String) {
        if self.img.busy {
            self.img_cancel.kill();
        }
        if pic.width == 0 || pic.height == 0 || pic.rgba.len() != pic.width as usize * pic.height as usize * 4 {
            self.img.message = "그림을 읽지 못했습니다(크기가 맞지 않음)".into();
            self.img.error = true;
            return;
        }
        // 화면에 보일 그림은 긴 변 4096px 이하로 줄인다(그래픽 카드의 텍스처 한도). 번역에는 원본을 자른다
        let (pw, ph, prgba) = pic.preview(4096);
        let ci = egui::ColorImage::from_rgba_unmultiplied([pw as usize, ph as usize], &prgba);
        let texture = ctx.load_texture("img-tab", ci, egui::TextureOptions::LINEAR);
        let gen = self.img.generation + 1;
        self.img = ImgTr {
            message: format!("{} · {}×{} · 번역할 곳을 끌어서 고르세요(고르지 않으면 그림 전체)", name, pic.width, pic.height),
            pic: Some(Arc::new(pic)),
            texture: Some(texture),
            generation: gen,
            ..Default::default()
        };
    }

    fn img_load_file(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match crate::picture::Picture::load(path) {
            Ok(p) => {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                self.img_set(ctx, p, name);
            }
            Err(e) => {
                self.img.message = format!("{e:#}");
                self.img.error = true;
            }
        }
    }

    fn img_paste(&mut self, ctx: &egui::Context) {
        match crate::picture::Picture::from_clipboard() {
            Some(p) => self.img_set(ctx, p, "붙여 넣은 그림".into()),
            None => {
                self.img.message = "클립보드에 그림이 없습니다".into();
                self.img.error = true;
            }
        }
    }

    /// 이미지 번역의 대상 언어: 위쪽 줄에서 정했으면 그 언어, 자동이면 주 언어(이미 주 언어면 보조 언어)
    fn img_request(&self) -> Request {
        let english = |c: &str| lang::by_code(c).map(|l| l.english.to_string()).unwrap_or_else(|| c.to_string());
        let (target, fallback) = if self.target == "auto" {
            (self.cfg.primary_lang.clone(), self.cfg.secondary_lang.clone())
        } else {
            let fb = if self.target == self.cfg.primary_lang { &self.cfg.secondary_lang } else { &self.cfg.primary_lang };
            (self.target.clone(), fb.clone())
        };
        Request {
            text: String::new(),
            source_english: (self.source != "auto").then(|| english(&self.source)),
            target_english: english(&target),
            fallback_english: english(&fallback),
            part: None,
            context: None,
            segmented: false,
            glossary: crate::glossary::parse(&self.cfg.glossary).0,
        }
    }

    /// 고른 영역(없으면 전체)을 CLI에 보내 읽고 번역한다
    fn img_start(&mut self, ctx: &egui::Context) {
        let Some(pic) = self.img.pic.clone() else { return };
        let Some(runner) = self.cfg.runner().cloned() else { return };
        if runner.image_cmd.is_empty() {
            self.img.message = format!("{}(으)로는 이미지를 번역할 수 없습니다. 위쪽 줄에서 Claude나 Codex를 고르세요", runner.name);
            self.img.error = true;
            return;
        }
        let req = self.img_request();
        let sel = self.img.sel;
        self.img_cancel.kill();
        self.img_cancel = Cancel::default();
        let cancel = self.img_cancel.clone();
        self.img.generation += 1;
        let gen = self.img.generation;
        self.img.busy = true;
        self.img.error = false;
        self.img.started = Some(Instant::now());
        self.img.message = format!("{} 이미지 읽고 번역하는 중… ({})", runner.name, if sel.is_some() { "고른 영역" } else { "그림 전체" });
        let timeout = Duration::from_secs(self.cfg.timeout_secs.max(5));
        let tx = self.img_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let t = Instant::now();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                pic.crop_png(sel, 2000).and_then(|png| runner::translate_image(&runner, &req, &png, timeout, &cancel))
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("이미지 번역 중 내부 오류가 났습니다")));
            let _ = tx.send((gen, (r, t.elapsed(), false)));
            crate::window::wake(&ctx);
        });
    }

    /// 읽은 원문을 고친 뒤 글로 다시 번역한다
    fn img_retranslate(&mut self, ctx: &egui::Context) {
        let text = self.img.original.trim().to_string();
        let Some(runner) = self.cfg.runner().cloned() else { return };
        if text.is_empty() {
            return;
        }
        let mut req = self.img_request();
        req.text = text;
        self.img_cancel.kill();
        self.img_cancel = Cancel::default();
        let cancel = self.img_cancel.clone();
        self.img.generation += 1;
        let gen = self.img.generation;
        self.img.busy = true;
        self.img.error = false;
        self.img.started = Some(Instant::now());
        self.img.message = format!("{} 원문을 다시 번역하는 중…", runner.name);
        let timeout = Duration::from_secs(self.cfg.timeout_secs.max(5));
        let tx = self.img_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let t = Instant::now();
            let r = runner::translate(&runner, &req, timeout, &cancel).map(|tr| (String::new(), tr));
            let _ = tx.send((gen, (r, t.elapsed(), true)));
            crate::window::wake(&ctx);
        });
    }

    fn poll_img(&mut self) {
        while let Ok((g, (r, took, retranslate))) = self.img_rx.try_recv() {
            if g != self.img.generation {
                continue;
            }
            self.img.busy = false;
            match r {
                Ok((o, t)) => {
                    if !retranslate {
                        self.img.original = o;
                    }
                    self.img.translated = t;
                    self.img.error = false;
                    self.img.message = format!("완료 · {:.1}초", took.as_secs_f32());
                }
                Err(e) => {
                    self.img.message = format!("{e:#}");
                    self.img.error = true;
                }
            }
        }
    }

    fn img_browse(&mut self, ctx: &egui::Context) {
        if let Some(p) = rfd::FileDialog::new().set_title("번역할 그림").add_filter("그림", crate::picture::EXTS).pick_file() {
            self.img_load_file(ctx, &p);
        }
    }

    fn image_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let can_image = self.cfg.runner().is_some_and(|r| !r.image_cmd.is_empty());
        ui.horizontal(|ui| {
            if ui.button("그림 고르기…").clicked() {
                self.img_browse(ctx);
            }
            if ui.button("붙여넣기").on_hover_text("클립보드의 그림 (Ctrl+V)").clicked() {
                self.img_paste(ctx);
            }
            let has = self.img.pic.is_some();
            if ui.add_enabled(has && self.img.sel.is_some(), egui::Button::new("영역 지우기")).clicked() {
                self.img.sel = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.img.busy {
                    if ui.button("중지").clicked() {
                        self.img_cancel.kill();
                        self.img.busy = false;
                        self.img.generation += 1;
                        self.img.message = "중지함".into();
                    }
                    crate::window::repaint_after(ctx, Duration::from_millis(200));
                } else {
                    let label = if self.img.sel.is_some() { "고른 영역 번역" } else { "그림 전체 번역" };
                    if theme::primary(ui, has && can_image, label).clicked() {
                        self.img_start(ctx);
                    }
                }
            });
        });
        if !can_image {
            let name = self.cfg.runner().map(|r| r.name.clone()).unwrap_or_default();
            ui.colored_label(ui.visuals().error_fg_color, format!("{name}(으)로는 이미지를 번역할 수 없습니다. 위쪽 줄에서 Claude나 Codex를 고르세요."));
        }
        let mut pick = false;
        theme::columns(ui, |cols| {
            // 그림과 영역 고르기
            let ui = &mut cols[0];
            let size = self.img.pic.as_ref().map(|p| format!("{}×{}", p.width, p.height)).unwrap_or_default();
            theme::header(ui, "그림", &size, |_| {});
            let h = ui.available_height();
            let fill = ui.visuals().faint_bg_color;
            let (pane, mut inner) = theme::pane(ui, h, fill);
            let ui = &mut inner;
            match (&self.img.texture, &self.img.pic) {
                (Some(tex), Some(pic)) => {
                    let avail = ui.max_rect().size();
                    let (iw, ih) = (pic.width as f32, pic.height as f32);
                    let scale = (avail.x / iw).min(avail.y / ih).min(1.0);
                    let size = egui::vec2(iw * scale, ih * scale);
                    if size.x < 1.0 || size.y < 1.0 {
                        return;
                    }
                    let rect = egui::Rect::from_center_size(ui.max_rect().center(), size);
                    let resp = ui.interact(rect, ui.id().with("picture"), egui::Sense::drag());
                    ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    // 화면 좌표 ↔ 그림 픽셀
                    let to_img = |p: egui::Pos2| egui::pos2(((p.x - rect.min.x) / scale).clamp(0.0, iw), ((p.y - rect.min.y) / scale).clamp(0.0, ih));
                    let to_scr = |p: egui::Pos2| egui::pos2(rect.min.x + p.x * scale, rect.min.y + p.y * scale);
                    if !self.img.busy {
                        if resp.drag_started() {
                            self.img.drag_from = resp.interact_pointer_pos().map(to_img);
                        }
                        if let (Some(a), Some(p)) = (self.img.drag_from, resp.interact_pointer_pos()) {
                            if resp.dragged() || resp.drag_stopped() {
                                let b = to_img(p);
                                let r = egui::Rect::from_two_pos(a, b);
                                self.img.sel = (r.width() >= 4.0 && r.height() >= 4.0)
                                    .then(|| (r.min.x as u32, r.min.y as u32, r.width().round() as u32, r.height().round() as u32));
                            }
                        }
                        if resp.drag_stopped() {
                            self.img.drag_from = None;
                            // 영역을 다 고르면 바로 번역
                            if self.img.sel.is_some() && can_image {
                                self.img_start(ctx);
                            }
                        }
                    }
                    if let Some((x, y, w, hh)) = self.img.sel {
                        let r = egui::Rect::from_min_max(to_scr(egui::pos2(x as f32, y as f32)), to_scr(egui::pos2((x + w) as f32, (y + hh) as f32)));
                        // 고른 곳 밖은 어둡게
                        let dim = egui::Color32::from_black_alpha(90);
                        let p = ui.painter();
                        p.rect_filled(egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, r.min.y)), 0.0, dim);
                        p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.min.x, r.max.y), rect.max), 0.0, dim);
                        p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.min.x, r.min.y), egui::pos2(r.min.x, r.max.y)), 0.0, dim);
                        p.rect_filled(egui::Rect::from_min_max(egui::pos2(r.max.x, r.min.y), egui::pos2(rect.max.x, r.max.y)), 0.0, dim);
                        p.rect_stroke(r, 0.0, egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 170, 120)), egui::StrokeKind::Outside);
                    }
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                }
                _ => {
                    // 빈 칸은 눌러서 그림을 고를 수도 있다
                    let resp = ui.interact(pane, ui.id().with("empty"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.hovered() {
                        ui.painter().rect_stroke(pane, 6.0, ui.visuals().widgets.hovered.bg_stroke, egui::StrokeKind::Inside);
                    }
                    pick = resp.clicked();
                    let color = ui.visuals().weak_text_color();
                    ui.put(
                        egui::Rect::from_center_size(pane.center(), egui::vec2(pane.width() - 32.0, 60.0)),
                        egui::Label::new(egui::RichText::new("눌러서 그림을 고르거나, 끌어 놓거나,\nCtrl+V로 붙여 넣으세요\n(png, jpg, bmp, gif, webp)").color(color)).halign(egui::Align::Center).selectable(false),
                    );
                }
            }

            // 읽은 원문과 번역
            let ui = &mut cols[1];
            // 머리 두 개와 그 사이 간격을 뺀 나머지를 둘이 나눈다
            let half = (ui.available_height() - 2.0 * theme::CONTROL_H - 3.0 * ui.spacing().item_spacing.y) / 2.0;
            theme::header(ui, "읽은 원문", "고친 뒤 다시 번역할 수 있습니다", |ui| {
                if ui.add_enabled(!self.img.original.is_empty(), egui::Button::new("복사")).clicked() {
                    ui.ctx().copy_text(self.img.original.clone());
                }
                if ui.add_enabled(!self.img.original.trim().is_empty() && !self.img.busy, egui::Button::new("다시 번역")).on_hover_text("고친 원문으로 다시 번역합니다").clicked() {
                    let ctx = ui.ctx().clone();
                    self.img_retranslate(&ctx);
                }
            });
            theme::text_pane(ui, "img-orig", half, &mut self.img.original, "그림에서 읽은 글이 여기에 나옵니다");
            theme::header(ui, "번역", "", |ui| {
                if ui.add_enabled(!self.img.translated.is_empty(), egui::Button::new("복사")).clicked() {
                    ui.ctx().copy_text(self.img.translated.clone());
                }
            });
            let mut t = self.img.translated.as_str();
            theme::text_pane(ui, "img-tr", half, &mut t, "번역이 여기에 나옵니다");
        });
        if pick {
            self.img_browse(ctx);
        }
    }
}

