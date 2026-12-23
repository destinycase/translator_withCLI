#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod config;
mod doc;
mod glossary;
mod glossary_csv;
mod history;
mod hotkey;
mod lang;
mod notes;
mod pdf_word;
mod picture;
mod rich;
mod runner;
mod session;
mod single;
mod theme;
mod tray;
mod window;

fn main() -> eframe::Result<()> {
    // 시험용: cli-translator --once "Hello"  → 콘솔에 번역 결과
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--once") {
        // 문장을 "|"로 나누면 차례로 번역하고 하나마다 걸린 시간을 적는다 (띄워 두기 시험용)
        let texts: Vec<String> = args[2..].join(" ").split('|').map(|t| t.trim().to_string()).collect();
        let mut cfg = config::Config::load();
        if let Ok(id) = std::env::var("TRANSLATOR_RUNNER") {
            cfg.active_runner = id;
        }
        if let Some(n) = std::env::var("TRANSLATOR_CHUNK").ok().and_then(|v| v.parse().ok()) {
            cfg.chunk_chars = n;
        }
        if let Some(n) = std::env::var("TRANSLATOR_CONTEXT").ok().and_then(|v| v.parse().ok()) {
            cfg.chunk_context_chars = n;
        }
        if let Some(n) = std::env::var("TRANSLATOR_PARALLEL").ok().and_then(|v| v.parse().ok()) {
            cfg.chunk_parallel = n;
        }
        let debug = std::env::var_os("TRANSLATOR_DEBUG").is_some();
        let det = lang::Detector::new();
        let cache = runner::ChunkCache::default();
        for text in texts {
        let started = std::time::Instant::now();
        let d = det.detect(&text);
        let src = d.as_ref().filter(|d| d.confidence >= lang::SURE).map(|d| d.code);
        let tgt = lang::auto_target(src.unwrap_or(""), &cfg.primary_lang, &cfg.secondary_lang);
        let en = |c: &str| lang::by_code(c).map(|l| l.english.to_string()).unwrap_or_default();
        let req = runner::Request {
            text,
            source_english: src.map(en),
            target_english: en(&tgt),
            fallback_english: en(if tgt == cfg.primary_lang { &cfg.secondary_lang } else { &cfg.primary_lang }),
            part: None,
            context: None,
            segmented: false,
            glossary: glossary::parse(&cfg.glossary).0,
        };
        let r = cfg.runner().unwrap();
        eprintln!("[{} {} {}] {:?} -> {}", r.name, r.model, r.effort, src, tgt);
        // (끝난 조각 수, 처음 글이 보였는지)
        let seen = std::sync::Mutex::new((0, false));
        let show = |d: usize, n: usize, t: &str| {
            let mut s = seen.lock().unwrap();
            if debug && !s.1 && !t.is_empty() {
                s.1 = true;
                eprintln!("  첫 글 {:.1}초", started.elapsed().as_secs_f32());
            }
            if d > s.0 {
                s.0 = d;
                eprintln!("  조각 {d}/{n} 끝남 {:.1}초", started.elapsed().as_secs_f32());
            }
        };
        match runner::translate_long(r, &req, cfg.chunk_chars, cfg.chunk_context_chars, cfg.chunk_parallel, std::time::Duration::from_secs(cfg.timeout_secs), &runner::Cancel::default(), &cache, show) {
            Ok(t) => println!("{t}"),
            Err(e) => eprintln!("오류: {e:#}"),
        }
        eprintln!("  {:.1}초", started.elapsed().as_secs_f32());
        }
        session::shutdown();
        return Ok(());
    }

    // 시험용: cli-translator --file <문서> [결과 경로]  → 파일 번역 (설정의 CLI, 자동 언어)
    if args.get(1).map(String::as_str) == Some("--file") {
        let mut cfg = config::Config::load();
        if let Ok(id) = std::env::var("TRANSLATOR_RUNNER") {
            cfg.active_runner = id;
        }
        let src = std::path::PathBuf::from(args.get(2).cloned().unwrap_or_default());
        let started = std::time::Instant::now();
        let r = (|| -> anyhow::Result<std::path::PathBuf> {
            let d = doc::load(&src)?;
            let det = lang::Detector::new();
            let found = det.detect(&doc::sample(&d));
            let s = found.as_ref().filter(|d| d.confidence >= lang::SURE).map(|d| d.code);
            let tgt = lang::auto_target(s.unwrap_or(""), &cfg.primary_lang, &cfg.secondary_lang);
            let en = |c: &str| lang::by_code(c).map(|l| l.english.to_string()).unwrap_or_default();
            let out = match args.get(3) {
                Some(p) => std::path::PathBuf::from(p),
                None => doc::default_out_path(&src, d.kind, cfg.file_dir().ok_or_else(|| anyhow::anyhow!("저장할 폴더가 지정되지 않았습니다"))?, &tgt),
            };
            let runner = cfg.runner().cloned().ok_or_else(|| anyhow::anyhow!("CLI 없음"))?;
            eprintln!("[{} {}] {} 문단 {}개, {:?} -> {}, 동시 {}", runner.name, runner.model, d.kind.label(), d.segments.len(), s, tgt, cfg.file_parallel);
            eprintln!("{}", d.note);
            let job = doc::Job {
                runner,
                request: runner::Request {
                    text: String::new(),
                    source_english: s.map(en),
                    target_english: en(&tgt),
                    fallback_english: en(if tgt == cfg.primary_lang { &cfg.secondary_lang } else { &cfg.primary_lang }),
                    part: None,
                    context: None,
                    segmented: false,
                    glossary: glossary::parse(&cfg.glossary).0,
                },
                batch_chars: cfg.chunk_chars,
                parallel: cfg.file_parallel,
                timeout: std::time::Duration::from_secs(cfg.timeout_secs.max(5)),
            };
            doc::translate_file(&d, &job, &out, &runner::Cancel::default(), |a, b| eprintln!("  {a}/{b}"))?;
            Ok(out)
        })();
        match r {
            Ok(p) => println!("{}", p.display()),
            Err(e) => eprintln!("오류: {e:#}"),
        }
        eprintln!("  {:.1}초", started.elapsed().as_secs_f32());
        session::shutdown();
        return Ok(());
    }

    // 시험용: cli-translator --image <그림> [x,y,w,h]  → 이미지 번역 (설정의 CLI, 주 언어로)
    if args.get(1).map(String::as_str) == Some("--image") {
        let mut cfg = config::Config::load();
        if let Ok(id) = std::env::var("TRANSLATOR_RUNNER") {
            cfg.active_runner = id;
        }
        let started = std::time::Instant::now();
        let r = (|| -> anyhow::Result<(String, String)> {
            let pic = picture::Picture::load(std::path::Path::new(args.get(2).map(String::as_str).unwrap_or("")))?;
            let rect = args.get(3).and_then(|s| {
                let v: Vec<u32> = s.split(',').filter_map(|n| n.trim().parse().ok()).collect();
                (v.len() == 4).then(|| (v[0], v[1], v[2], v[3]))
            });
            let png = pic.crop_png(rect, 2000)?;
            let runner = cfg.runner().cloned().ok_or_else(|| anyhow::anyhow!("CLI 없음"))?;
            let en = |c: &str| lang::by_code(c).map(|l| l.english.to_string()).unwrap_or_default();
            eprintln!("[{} {}] 그림 {}x{}, 영역 {:?}", runner.name, runner.model, pic.width, pic.height, rect);
            let req = runner::Request {
                text: String::new(),
                source_english: None,
                target_english: en(&cfg.primary_lang),
                fallback_english: en(&cfg.secondary_lang),
                part: None,
                context: None,
                segmented: false,
                glossary: glossary::parse(&cfg.glossary).0,
            };
            runner::translate_image(&runner, &req, &png, std::time::Duration::from_secs(cfg.timeout_secs.max(5)), &runner::Cancel::default())
        })();
        match r {
            Ok((o, t)) => println!("{o}\n---\n{t}"),
            Err(e) => eprintln!("오류: {e:#}"),
        }
        eprintln!("  {:.1}초", started.elapsed().as_secs_f32());
        return Ok(());
    }

    // 이미 실행 중이면 그 창을 불러오고 끝낸다
    let hidden = args.iter().any(|a| a == autostart::HIDDEN_ARG);
    if !single::acquire(!hidden) {
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(concat!("CLI 번역기 v", env!("CARGO_PKG_VERSION")))
            .with_inner_size([1040.0, 640.0])
            .with_min_inner_size([800.0, 440.0])
            .with_icon(eframe::egui::IconData {
                rgba: include_bytes!("../assets/icon/icon-64.rgba").to_vec(),
                width: 64,
                height: 64,
            }),
        // 창 위치·크기와 화면 상태를 설정 폴더의 window.ron에 남기고 다음 실행 때 되살린다
        persist_window: true,
        persistence_path: Some(config::Config::path().with_file_name("window.ron")),
        ..Default::default()
    };
    eframe::run_native("translator_withCLI", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

#[cfg(test)]
mod version_tests {
    /// VERSION 파일이 버전의 원본이다. Cargo.toml의 version이 같아야 한다.
    #[test]
    fn version_file_matches_cargo() {
        let v = include_str!("../VERSION").trim();
        assert_eq!(v, env!("CARGO_PKG_VERSION"), "VERSION과 Cargo.toml의 version을 맞추세요");
    }
}
