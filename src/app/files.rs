//! 파일 번역 탭: 파일 목록과, 위에서부터 하나씩 차례로 번역하기.
//!
//! 번역은 한 번에 한 파일만 한다(한 파일 안의 문단 묶음은 동시에 번역한다). 파일 읽기도 한 번에 하나씩이며,
//! 번역하는 동안 뒤 파일을 미리 읽어 둔다. 다음 일 고르기는 `file_pump`가 매번 화면을 그릴 때 한다.

use super::*;
use std::path::{Path, PathBuf};

/// 파일 번역 스레드가 화면에 보내는 소식
pub(super) enum FileMsg {
    /// 파일을 읽음 (문서, 알아낸 언어)
    Loaded(anyhow::Result<(Arc<crate::doc::Doc>, Option<(&'static str, f64)>)>),
    Progress(usize, usize),
    Done(anyhow::Result<PathBuf>, Duration),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    /// 차례를 기다림
    Wait,
    Run,
    Done,
    Fail,
    /// 번역하다가 사용자가 멈춤
    Stop,
}

/// 목록의 파일 하나
struct Item {
    id: u64,
    path: PathBuf,
    step: Step,
    /// 읽은 문서. 번역이 끝나면 비운다
    doc: Option<Arc<crate::doc::Doc>>,
    detected: Option<(&'static str, f64)>,
    /// 저장할 파일 이름 (폴더는 설정의 `file_dir`)
    out: String,
    /// 파일 이름을 사용자가 직접 바꿈 (언어나 폴더가 바뀌어도 그대로 둔다)
    out_custom: bool,
    /// 파일 이름을 정할 때의 대상 언어와 폴더
    out_for: Option<(String, String)>,
    /// 번역해 만든 결과. **다시**로 번역하면 이 파일은 덮어쓴다
    made: Option<PathBuf>,
    /// 결과나 오류를 알리는 글
    text: String,
}

#[derive(Default)]
pub(super) struct Files {
    items: Vec<Item>,
    next_id: u64,
    /// 목록을 차례로 번역하는 중
    pub active: bool,
    /// 지금 번역하는 파일
    current: Option<u64>,
    /// 지금 읽는 파일
    reading: Option<u64>,
    progress: (usize, usize),
    started: Option<Instant>,
    /// 시작이나 중지 단추를 누른 때 (`settled`)
    pressed: Option<Instant>,
    /// 시작한 뒤 끝낸 파일 수
    finished: usize,
    /// 지금 번역하는 파일이 끝나면 남길 기록
    pending: Option<history::Entry>,
    pub message: String,
    pub error: bool,
}

/// 파일을 그 형식의 프로그램으로 연다. 파일이 없으면 거짓
pub(super) fn open_file(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    let mut c = std::process::Command::new("explorer");
    // 빈칸이 없어도 따옴표로 감싸야 쉼표가 든 경로를 연다
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut c, format!("\"{}\"", p.display()));
    c.spawn().is_ok()
}

/// 탐색기에서 폴더를 열고 그 파일을 고른다. 파일이 없으면 폴더만 연다. 폴더도 없으면 거짓
pub(super) fn show_in_folder(p: &Path) -> bool {
    let mut c = std::process::Command::new("explorer");
    if p.is_file() {
        // 경로만 따옴표로 감싸야 빈칸이나 쉼표가 있어도 고른다
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/select,\"{}\"", p.display()));
    } else {
        match p.parent() {
            Some(d) if d.is_dir() => c.arg(d),
            _ => return false,
        };
    }
    c.spawn().is_ok()
}

pub(super) fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

impl Files {
    pub fn busy(&self) -> bool {
        self.active || self.current.is_some() || self.reading.is_some()
    }

    fn note(&mut self, text: impl Into<String>, error: bool) {
        self.message = text.into();
        self.error = error;
    }

    fn get(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    fn count(&self, step: Step) -> usize {
        self.items.iter().filter(|i| i.step == step).count()
    }

    /// 목록 끝에 더한다. 이미 기다리거나 번역 중인 파일은 건너뛰고, 끝난 파일은 새로 번역하게 맨 뒤로 옮긴다
    fn add(&mut self, paths: Vec<PathBuf>) {
        let (mut added, mut dup, mut bad) = (0, 0, 0);
        for path in paths {
            if crate::doc::Kind::of(&path).is_none() {
                bad += 1;
                continue;
            }
            if let Some(i) = self.items.iter().position(|i| crate::doc::same_file(&i.path, &path)) {
                if matches!(self.items[i].step, Step::Wait | Step::Run) {
                    dup += 1;
                    continue;
                }
                self.items.remove(i);
            }
            self.next_id += 1;
            added += 1;
            self.items.push(Item { id: self.next_id, path, step: Step::Wait, doc: None, detected: None, out: String::new(), out_custom: false, out_for: None, made: None, text: String::new() });
        }
        let mut parts = vec![];
        if added > 0 {
            parts.push(format!("파일 {added}개를 넣었습니다"));
        }
        if dup > 0 {
            parts.push(format!("이미 목록에 있는 파일 {dup}개는 건너뛰었습니다"));
        }
        if bad > 0 {
            parts.push(format!("지원하지 않는 파일 {bad}개는 넣지 않았습니다 (Word .docx, PowerPoint .pptx, PDF만 됩니다)"));
        }
        // 번역 중에는 진행 상황을 가리지 않는다. 넣지 못한 것이 있을 때만 알린다
        if !self.active || bad > 0 {
            self.note(parts.join(" · "), bad > 0);
        }
    }

    /// 다음에 읽을 파일: 아직 읽지 않은 맨 앞의 기다리는 파일
    fn next_read(&self) -> Option<u64> {
        if self.reading.is_some() {
            return None;
        }
        self.items.iter().find(|i| i.step == Step::Wait && i.doc.is_none()).map(|i| i.id)
    }

    /// 다음에 번역할 파일: 맨 앞의 기다리는 파일. 아직 읽는 중이면 순서를 바꾸지 않고 기다린다
    fn next_run(&self) -> Option<u64> {
        if !self.active || self.current.is_some() {
            return None;
        }
        self.items.iter().find(|i| i.step == Step::Wait).filter(|i| i.doc.is_some()).map(|i| i.id)
    }

    /// 번역 시작: 실패하거나 멈춘 파일도 다시 차례를 기다리게 한다
    fn start(&mut self) {
        for i in &mut self.items {
            if matches!(i.step, Step::Fail | Step::Stop) {
                i.step = Step::Wait;
                i.text.clear();
            }
        }
        self.active = true;
        self.finished = 0;
        self.started = Some(Instant::now());
    }

    fn fail(&mut self, id: u64, text: String) {
        if let Some(i) = self.get(id) {
            i.step = Step::Fail;
            i.text = text;
        }
    }

    /// 기다리는 파일이 없으면 끝낸다
    fn finish_if_empty(&mut self) {
        if !self.active || self.current.is_some() || self.count(Step::Wait) > 0 {
            return;
        }
        self.active = false;
        let (done, fail) = (self.finished, self.count(Step::Fail));
        let secs = self.started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
        if done + fail == 0 {
            return self.note("번역할 파일이 남지 않았습니다", false);
        }
        let text = if fail > 0 { format!("완료 {done}개 · 실패 {fail}개 · {secs:.1}초") } else { format!("파일 {done}개 완료 · {secs:.1}초") };
        self.note(text, fail > 0);
    }

    pub fn status(&self) -> String {
        if self.current.is_none() {
            return self.message.clone();
        }
        let (d, n) = self.progress;
        format!("{} · {} · {d}/{n} 문단 {:.0}초", self.place(), self.message, self.started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0))
    }

    /// "파일 2/5": 지금 번역하는 파일이 목록에서 몇 번째인지
    fn place(&self) -> String {
        let at = self.items.iter().position(|i| Some(i.id) == self.current).map_or(0, |i| i + 1);
        format!("파일 {at}/{}", self.items.len())
    }
}

/// 목록의 단추가 부탁한 일
enum Ask {
    Remove(u64),
    Again(u64),
}

impl App {
    /// 파일의 (원문 언어, 대상 언어): 위쪽 줄의 언어 선택을 따르고, 자동이면 파일에서 알아낸 언어로
    fn file_langs(&self, det: Option<(&'static str, f64)>) -> (Option<String>, String) {
        let source = if self.source == "auto" { det.filter(|(_, c)| *c >= lang::SURE).map(|(c, _)| c.to_string()) } else { Some(self.source.clone()) };
        let target = if self.target == "auto" {
            let guess = source.clone().or(det.map(|(c, _)| c.to_string())).unwrap_or_default();
            lang::auto_target(&guess, &self.cfg.primary_lang, &self.cfg.secondary_lang)
        } else {
            self.target.clone()
        };
        (source, target)
    }

    pub(super) fn file_add(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.files.add(paths);
        self.file_pump(ctx);
    }

    /// 멈추기: 번역하던 파일은 버리고, 기다리는 파일은 목록에 남긴다
    pub(super) fn file_stop(&mut self) {
        self.files.active = false;
        self.file_cancel.kill();
        if self.files.current.is_none() {
            self.files.note("중지함", false);
        }
    }

    pub(super) fn poll_file(&mut self, ctx: &egui::Context) {
        while let Ok((id, msg)) = self.file_rx.try_recv() {
            match msg {
                FileMsg::Loaded(r) => {
                    if self.files.reading == Some(id) {
                        self.files.reading = None;
                    }
                    match r {
                        Ok((d, _)) if d.segments.is_empty() => self.files.fail(id, "번역할 글을 찾지 못했습니다".into()),
                        Ok((d, det)) => {
                            if let Some(i) = self.files.get(id) {
                                i.doc = Some(d);
                                i.detected = det;
                            }
                        }
                        Err(e) => self.files.fail(id, format!("{e:#}")),
                    }
                }
                FileMsg::Progress(d, n) => {
                    if self.files.current == Some(id) {
                        self.files.progress = (d, n);
                    }
                }
                FileMsg::Done(r, took) => {
                    self.files.current = None;
                    let entry = self.files.pending.take();
                    match r {
                        Ok(p) => {
                            if let Some(e) = entry {
                                let e = history::Entry { time: history::now(), output: p.to_string_lossy().to_string(), ..e };
                                self.history.add(e, self.cfg.history_max);
                            }
                            self.files.finished += 1;
                            if let Some(i) = self.files.get(id) {
                                i.step = Step::Done;
                                i.text = format!("완료 · {:.1}초", took.as_secs_f32());
                                i.made = Some(p);
                                i.doc = None;
                            }
                            if !self.files.active {
                                self.files.note("중지함", false);
                            }
                        }
                        Err(_) if self.file_cancel.is_cancelled() => {
                            if let Some(i) = self.files.get(id) {
                                i.step = Step::Stop;
                                i.text = "중지함".into();
                            }
                            self.files.note("중지함", false);
                        }
                        Err(e) => {
                            // 사용 한도에 걸렸으면 다음 파일도 같으므로 멈춘다. 그 밖의 실패는 다음 파일로 넘어간다
                            if runner::is_limit(&e) {
                                self.files.active = false;
                                self.files.note(format!("{e:#}"), true);
                            }
                            self.files.fail(id, format!("{e:#}"));
                        }
                    }
                }
            }
        }
        self.file_pump(ctx);
    }

    /// 할 일이 있으면 다음 파일을 읽거나 번역하기 시작한다
    fn file_pump(&mut self, ctx: &egui::Context) {
        // 이름이 잘못된 파일 등은 바로 실패하므로 시작되는 파일이 나올 때까지 본다
        while let Some(id) = self.files.next_run() {
            self.file_run(ctx, id);
        }
        if let Some(id) = self.files.next_read() {
            self.files.reading = Some(id);
            let path = self.files.get(id).map(|i| i.path.clone()).unwrap_or_default();
            let (tx, det, ctx) = (self.file_tx.clone(), self.detector.clone(), ctx.clone());
            std::thread::spawn(move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::doc::load(&path).map(|d| {
                        let found = det.detect(&crate::doc::sample(&d)).map(|x| (x.code, x.confidence));
                        (Arc::new(d), found)
                    })
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("파일을 읽다가 내부 오류가 났습니다")));
                let _ = tx.send((id, FileMsg::Loaded(r)));
                crate::window::wake(&ctx);
            });
        }
        self.files.finish_if_empty();
    }

    /// 이름을 직접 바꾸지 않았으면 대상 언어와 폴더에 맞춰 정한다
    fn file_set_name(&mut self, id: u64) {
        let Some(dir) = self.cfg.file_dir().map(str::to_string) else { return };
        // 번역 중인 파일의 이름은 시작할 때 정한 그대로 보인다
        let Some(det) = self.files.get(id).filter(|i| i.step != Step::Run).map(|i| i.detected) else { return };
        let key = (self.file_langs(det).1, dir);
        let Some(i) = self.files.get(id) else { return };
        if i.out_custom || i.out_for.as_ref() == Some(&key) {
            return;
        }
        if let Some(kind) = crate::doc::Kind::of(&i.path) {
            i.out = file_name(&crate::doc::default_out_path(&i.path, kind, &key.1, &key.0));
            i.out_for = Some(key);
        }
    }

    /// 파일 하나의 번역을 시작한다. 시작할 수 없으면 그 파일을 실패로 두거나 목록 전체를 멈춘다
    fn file_run(&mut self, ctx: &egui::Context, id: u64) {
        // 저장할 폴더를 지정하기로 하고 정하지 않았으면 시작하지 않는다(단추도 눌리지 않는다)
        let (Some(set), Some(runner)) = (self.cfg.file_dir().map(str::to_string), self.cfg.runner().cloned()) else {
            self.files.active = false;
            return;
        };
        if !set.is_empty() && !Path::new(&set).is_dir() {
            self.files.active = false;
            self.files.note(format!("저장할 폴더가 없습니다: {set}"), true);
            return;
        }
        // 목록에 넣은 뒤 원본을 고쳤으면 다시 읽는다(읽고 나면 `file_pump`가 이어서 번역한다)
        if let Some(i) = self.files.get(id).filter(|i| i.doc.as_ref().is_some_and(|d| d.is_stale())) {
            i.doc = None;
            return;
        }
        self.file_set_name(id);
        let Some(item) = self.files.get(id) else { return };
        let Some(doc) = item.doc.clone() else { return };
        let (det, custom, made, typed) = (item.detected, item.out_custom, item.made.clone(), item.out.clone());
        let (source, target) = self.file_langs(det);
        let dir = if set.is_empty() { doc.path.parent().map(Path::to_path_buf).unwrap_or_default() } else { PathBuf::from(&set) };
        let Some(name) = crate::doc::out_name(&typed, doc.kind) else {
            return self.files.fail(id, "파일 이름을 확인하세요. 비어 있거나 쓸 수 없는 글자(\\ / : * ? \" < > |)가 있습니다".into());
        };
        let mut out = dir.join(&name);
        if crate::doc::same_file(&out, &doc.path) {
            return self.files.fail(id, "원본과 같은 파일에는 저장할 수 없습니다".into());
        }
        // 다른 파일을 덮어쓰지 않는다. 앞서 이 파일을 번역해 만든 결과는 다시 써도 된다
        if out.exists() && made.as_ref() != Some(&out) {
            if custom {
                return self.files.fail(id, format!("같은 이름의 파일이 이미 있습니다: {name}. 파일 이름을 바꾸세요"));
            }
            out = crate::doc::default_out_path(&doc.path, doc.kind, &set, &target);
        }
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
        if let Some(i) = self.files.get(id) {
            i.step = Step::Run;
            i.out = file_name(&out);
        }
        self.file_cancel = Cancel::default();
        let cancel = self.file_cancel.clone();
        self.files.current = Some(id);
        self.files.pending = Some(history::Entry {
            kind: history::Kind::File,
            source: source.clone().or(det.map(|(c, _)| c.to_string())).unwrap_or_default(),
            target: target.clone(),
            runner: job.runner.id.clone(),
            model: job.runner.model.clone(),
            input: doc.path.to_string_lossy().to_string(),
            ..Default::default()
        });
        self.files.progress = (0, doc.segments.len());
        let text = format!("{} 번역 중… ({} → {}, 최대 {}부분 동시)", job.runner.name, source.as_deref().map(lang::label).unwrap_or("자동"), lang::label(&target), job.parallel.clamp(1, 8));
        self.files.note(text, false);
        let tx = self.file_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let t = Instant::now();
            let ptx = tx.clone();
            let pctx = ctx.clone();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::doc::translate_file(&doc, &job, &out, &cancel, move |d, n| {
                    let _ = ptx.send((id, FileMsg::Progress(d, n)));
                    crate::window::repaint_after(&pctx, Duration::ZERO);
                })
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("파일 번역 중 내부 오류가 났습니다")))
            .map(|_| out);
            let _ = tx.send((id, FileMsg::Done(r, t.elapsed())));
            crate::window::wake(&ctx);
        });
    }

    pub(super) fn file_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let width = ui.available_width().min(720.0);
        let side = ((ui.available_width() - width) / 2.0).max(0.0);
        let bar = ui.spacing().scroll.bar_width + 8.0;
        // 시작·중지는 맨 아래에 고정한다. 목록이 길어도 함께 밀려나지 않는다
        egui::TopBottomPanel::bottom("file-run").resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { top: 8, ..Default::default() })).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(side);
                // 남은 너비에서 자리를 새로 잡아야 위의 목록과 왼쪽 끝이 맞는다
                ui.allocate_ui_with_layout(egui::vec2((width - bar).max(0.0), theme::CONTROL_H), egui::Layout::left_to_right(egui::Align::Center), |ui| self.file_run_bar(ui, ctx));
            });
        });
        let mut pick = false;
        let mut ask = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width((width - bar).max(0.0));
                    self.file_place(ui);
                    ui.add_space(4.0);
                    self.file_list(ui, &mut pick, &mut ask);
                });
            });
        });
        match ask {
            Some(Ask::Remove(id)) => {
                if self.may_remove() {
                    self.files.items.retain(|i| i.id != id);
                }
            }
            Some(Ask::Again(id)) => {
                if let Some(i) = self.files.get(id) {
                    i.step = Step::Wait;
                    i.text.clear();
                }
                self.file_pump(ctx);
            }
            None => {}
        }
        if pick {
            if let Some(p) = rfd::FileDialog::new().set_title("번역할 파일 (여러 개 고를 수 있습니다)").add_filter("문서 (docx, pptx, pdf)", &["docx", "pptx", "pdf"]).pick_files() {
                self.file_add(ctx, p);
            }
        }
    }

    fn file_run_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.files.active || self.files.current.is_some() {
            // 시작 단추와 같은 자리에 나오므로 단추의 id를 따로 둔다(키보드 초점을 이어받지 않는다)
            let settled = settled(self.files.pressed);
            let stop = ui.push_id("stop", |ui| ui.add_enabled(self.files.active && settled, egui::Button::new("중지"))).inner;
            if stop.on_hover_text("번역하던 파일을 멈춥니다. 기다리는 파일은 목록에 남습니다").clicked() {
                self.files.pressed = Some(Instant::now());
                self.file_stop();
            }
            let (d, n) = self.files.progress;
            let (part, text) = match self.files.current {
                Some(_) => (if n > 0 { d as f32 / n as f32 } else { 0.0 }, format!("{} · {d}/{n} 문단", self.files.place())),
                None => (0.0, "파일을 읽는 중…".into()),
            };
            ui.add(egui::ProgressBar::new(part).desired_width(ui.available_width()).desired_height(theme::CONTROL_H).corner_radius(6.0).text(text));
            crate::window::repaint_after(ctx, Duration::from_millis(500));
            return;
        }
        let left = self.files.items.len() - self.files.count(Step::Done);
        let folder = self.cfg.file_dir().is_some();
        let ready = settled(self.files.pressed);
        if !ready {
            crate::window::repaint_after(ctx, Duration::from_millis(200));
        }
        let r = theme::primary(ui, left > 0 && folder && ready, "번역 시작");
        let r = if folder { r } else { r.on_disabled_hover_text("저장할 폴더를 먼저 고르세요") };
        if left > 0 {
            ui.weak(format!("번역할 파일 {left}개"));
        }
        if r.clicked() {
            self.files.pressed = Some(Instant::now());
            self.files.start();
            self.file_pump(ctx);
        }
    }

    /// 저장할 곳 고르기
    fn file_place(&mut self, ui: &mut egui::Ui) {
        theme::header(ui, "저장할 곳", "", |_| {});
        ui.add_enabled_ui(!self.files.active && self.files.current.is_none(), |ui| {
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
    }

    fn file_list(&mut self, ui: &mut egui::Ui, pick: &mut bool, ask: &mut Option<Ask>) {
        let done = self.files.count(Step::Done);
        let count = if self.files.items.is_empty() { "Word(.docx), PowerPoint(.pptx), PDF".to_string() } else { format!("{}개 · 위에서부터 차례로 번역합니다", self.files.items.len()) };
        theme::header(ui, "번역할 파일", &count, |ui| {
            if !self.files.items.is_empty() {
                *pick |= ui.button("파일 넣기…").on_hover_text("여러 개를 한꺼번에 고르거나, 창에 끌어 놓아도 됩니다. 번역 중에도 넣을 수 있습니다").clicked();
                if done > 0 && ui.button("끝난 파일 빼기").on_hover_text("목록에서만 뺍니다. 저장한 파일은 그대로입니다").clicked() {
                    self.files.items.retain(|i| i.step != Step::Done);
                }
            }
        });
        if self.files.items.is_empty() {
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width().max(0.0));
                ui.vertical_centered(|ui| {
                    ui.add_space(12.0);
                    ui.weak("파일을 창에 끌어 놓거나 고르세요. 여러 개를 한꺼번에 넣을 수 있습니다");
                    *pick |= ui.button("파일 넣기…").clicked();
                    ui.add_space(4.0);
                });
            });
            return;
        }
        for id in self.files.items.iter().map(|i| i.id).collect::<Vec<_>>() {
            self.file_set_name(id);
            let reading = self.files.reading == Some(id);
            let det = self.files.get(id).and_then(|i| i.detected);
            let (source, target) = self.file_langs(det);
            let progress = self.files.progress;
            let Some(item) = self.files.get(id) else { continue };
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width().max(0.0));
                ui.push_id(id, |ui| Self::file_row(ui, item, reading, progress, source.as_deref(), &target, ask));
            });
        }
    }

    fn file_row(ui: &mut egui::Ui, item: &mut Item, reading: bool, progress: (usize, usize), source: Option<&str>, target: &str, ask: &mut Option<Ask>) {
        let line = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), theme::CONTROL_H), egui::Layout::right_to_left(egui::Align::Center), |ui| add(ui));
        };
        let red = ui.visuals().error_fg_color;
        line(ui, &mut |ui| {
            if ui.add_enabled(item.step != Step::Run, egui::Button::new("빼기")).on_hover_text("목록에서 뺍니다. 파일은 지우지 않습니다").clicked() {
                *ask = Some(Ask::Remove(item.id));
            }
            match (item.step, &item.doc) {
                (Step::Wait, Some(d)) => {
                    ui.weak(format!("문단 {}개 · {} → {}", d.segments.len(), source.map(lang::label).unwrap_or("자동"), lang::label(target)));
                }
                (Step::Wait, None) => {
                    ui.weak(match reading {
                        true if crate::doc::Kind::of(&item.path) == Some(crate::doc::Kind::Pdf) => "PDF를 Word로 바꾸는 중…",
                        true => "읽는 중…",
                        false => "기다림",
                    });
                }
                (Step::Run, _) => {
                    ui.label(egui::RichText::new(format!("번역 중 {}/{}", progress.0, progress.1)).color(ui.visuals().hyperlink_color).strong());
                }
                (Step::Fail, _) => {
                    ui.colored_label(red, "실패");
                }
                (Step::Done | Step::Stop, _) => {
                    ui.weak(&item.text);
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(file_name(&item.path)).strong()).truncate()).on_hover_text(item.path.display().to_string());
            });
        });
        if item.step == Step::Fail {
            ui.add(egui::Label::new(egui::RichText::new(&item.text).color(red).small()).wrap());
        }
        match item.step {
            Step::Done => {
                let mut found = true;
                line(ui, &mut |ui| {
                if ui.button("다시").on_hover_text("다시 차례를 기다리게 합니다. 번역하면 앞서 만든 파일을 덮어씁니다").clicked() {
                    *ask = Some(Ask::Again(item.id));
                }
                let Some(p) = &item.made else { return };
                if ui.button("폴더 열기").clicked() {
                    found = show_in_folder(p);
                }
                if ui.button("파일 열기").clicked() {
                    found = open_file(p);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(format!("→ {}", file_name(p))).truncate()).on_hover_text(p.display().to_string());
                });
                });
                if !found {
                    item.text = "파일이 없습니다(옮겼거나 지웠습니다)".into();
                }
            }
            Step::Run => {
                ui.add(egui::Label::new(format!("→ {}", item.out)).truncate());
            }
            // 이름은 언어를 알아낸 뒤(파일을 읽은 뒤) 정해진다
            _ if item.doc.is_some() => {
                line(ui, &mut |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label("→");
                        if ui.add(theme::field(&mut item.out).id_salt("out").desired_width(f32::INFINITY)).on_hover_text("저장할 파일 이름").changed() {
                            item.out_custom = true;
                        }
                    });
                });
                if let Some(d) = item.doc.as_ref().filter(|d| !d.note.is_empty()) {
                    ui.add(egui::Label::new(egui::RichText::new(d.note).weak().small()).wrap());
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|n| PathBuf::from(format!("X:\\없는 폴더\\{n}"))).collect()
    }

    fn doc(name: &str) -> Arc<crate::doc::Doc> {
        Arc::new(crate::doc::Doc::empty(PathBuf::from(name)))
    }

    #[test]
    fn adds_in_order_and_skips_duplicates_and_unsupported() {
        let mut f = Files::default();
        f.add(paths(&["b.docx", "a.pdf", "B.DOCX", "note.txt"]));
        let names = |f: &Files| f.items.iter().map(|i| file_name(&i.path)).collect::<Vec<_>>();
        assert_eq!(names(&f), ["b.docx", "a.pdf"]);
        assert!(f.error && f.message.contains("2개를 넣었") && f.message.contains("건너뛰") && f.message.contains("지원하지 않는 파일 1개"));
        // 끝난 파일을 다시 넣으면 새로 번역한다. 앞서 만든 결과는 덮어쓰지 않는다
        f.items[0].step = Step::Done;
        f.items[0].made = Some("X:\\b_ko.docx".into());
        f.add(paths(&["b.docx"]));
        assert_eq!(names(&f), ["a.pdf", "b.docx"]);
        assert!(f.items[1].step == Step::Wait && f.items[1].made.is_none());
    }

    #[test]
    fn runs_one_at_a_time_in_order() {
        let mut f = Files::default();
        f.add(paths(&["1.docx", "2.docx", "3.docx"]));
        let id: Vec<u64> = f.items.iter().map(|i| i.id).collect();
        assert_eq!((f.next_read(), f.next_run()), (Some(id[0]), None));
        // 뒤 파일을 먼저 읽었어도 순서를 바꾸지 않는다
        f.items[1].doc = Some(doc("2.docx"));
        f.start();
        assert_eq!(f.next_run(), None);
        f.items[0].doc = Some(doc("1.docx"));
        assert_eq!(f.next_run(), Some(id[0]));
        // 번역 중에는 다음 파일을 시작하지 않고, 읽기만 미리 한다
        f.items[0].step = Step::Run;
        f.current = Some(id[0]);
        assert_eq!((f.next_run(), f.next_read()), (None, Some(id[2])));
        f.reading = Some(id[2]);
        assert_eq!(f.next_read(), None);
        // 실패해도 다음 파일로 넘어간다
        f.current = None;
        f.fail(id[0], "오류".into());
        assert_eq!(f.next_run(), Some(id[1]));
    }

    #[test]
    fn finishes_and_retries_only_what_is_left() {
        let mut f = Files::default();
        f.add(paths(&["1.docx", "2.docx", "3.docx"]));
        f.start();
        f.items[0].step = Step::Done;
        f.items[1].step = Step::Fail;
        f.finish_if_empty();
        assert!(f.active, "기다리는 파일이 있다");
        f.items[2].step = Step::Stop;
        f.finish_if_empty();
        assert!(!f.active && f.error && f.message.contains("실패 1개"));
        // 다시 시작하면 앞서 끝난 파일은 세지 않는다
        f.finished = 1;
        f.start();
        assert_eq!(f.finished, 0);
        assert_eq!(f.items.iter().map(|i| i.step).collect::<Vec<_>>(), [Step::Done, Step::Wait, Step::Wait]);
    }
}
