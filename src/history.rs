//! 번역 기록. 설정 폴더의 history.jsonl에 한 줄에 하나씩, 이 PC에만 남는다.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;

/// 무엇을 번역한 기록인지
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Text,
    /// 파일 번역. `input`은 원본 파일, `output`은 결과 파일의 경로(내용은 남기지 않는다)
    File,
    /// 이미지 번역. `input`은 그림에서 읽은 원문(그림은 남기지 않는다)
    Image,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Entry {
    /// 없으면(예전 기록) 글 번역
    #[serde(default)]
    pub kind: Kind,
    /// 한국 시간 등 이 PC의 지역 시각, "YYYY-MM-DD HH:MM:SS"
    pub time: String,
    pub source: String,
    pub target: String,
    pub runner: String,
    pub model: String,
    pub input: String,
    pub output: String,
}

pub struct History {
    pub entries: Vec<Entry>,
    path: PathBuf,
    /// 파일을 읽지 못한 실행에서는 기록 파일을 쓰지 않는다(원래 기록을 덮어쓰지 않게)
    read_only: bool,
    /// 시작할 때 생긴 문제 (화면이 꺼내 보인다)
    pub warning: Option<String>,
}

impl History {
    pub fn path() -> PathBuf {
        crate::config::Config::path().with_file_name("history.jsonl")
    }

    pub fn load() -> Self {
        Self::load_from(Self::path())
    }

    /// 기록을 읽는다. 파일이 없으면 빈 기록.
    /// 읽지 못하면(잠김, UTF-8이 아님) 이번 실행 동안 기록 파일을 쓰지 않는다.
    /// 읽지 못한 줄이 있으면, 다시 쓸 때 사라지지 않게 먼저 원본 사본을 남긴다.
    pub fn load_from(path: PathBuf) -> Self {
        let keep_name = |p: &PathBuf| p.with_extension(format!("jsonl.broken-{}.bak", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        let text = match std::fs::read(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                return Self { entries: vec![], path, read_only: true, warning: Some(format!("번역 기록을 열지 못해 이번 실행에서는 기록을 남기지 않습니다: {e}")) };
            }
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(t) => t,
                Err(_) => {
                    let _ = std::fs::copy(&path, keep_name(&path));
                    return Self { entries: vec![], path, read_only: true, warning: Some("번역 기록 파일이 UTF-8 글자가 아니어서 이번 실행에서는 기록을 남기지 않습니다(원래 파일은 그대로 두었습니다)".into()) };
                }
            },
        };
        let mut entries = vec![];
        let mut bad = 0;
        for l in text.lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str(l) {
                Ok(e) => entries.push(e),
                Err(_) => bad += 1,
            }
        }
        let mut warning = None;
        if bad > 0 {
            let keep = keep_name(&path);
            if std::fs::copy(&path, &keep).is_ok() {
                warning = Some(format!(
                    "번역 기록에서 읽지 못한 줄 {bad}개를 건너뛰었습니다. 원래 파일은 {}에 남겼습니다.",
                    keep.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                ));
            } else {
                return Self { entries, path, read_only: true, warning: Some(format!("번역 기록에서 읽지 못한 줄 {bad}개가 있어 이번 실행에서는 기록 파일을 쓰지 않습니다")) };
            }
        }
        Self { entries, path, read_only: false, warning }
    }

    /// 기록을 더한다. 같은 원문·번역 언어·CLI의 마지막 기록이면 새로 쓰지 않고 바꾼다.
    /// 파일은 결과 파일까지 같을 때만(덮어썼을 때) 바꾼다.
    /// `max`를 넘으면 오래된 것부터 지운다. `max == 0`이면 남기지 않는다.
    pub fn add(&mut self, e: Entry, max: usize) {
        if max == 0 {
            return;
        }
        match self.entries.last_mut() {
            Some(last) if last.kind == e.kind && (e.kind != Kind::File || last.output == e.output) && last.input == e.input && last.target == e.target && last.runner == e.runner && last.model == e.model => *last = e,
            _ => self.entries.push(e),
        }
        if self.entries.len() > max {
            let cut = self.entries.len() - max;
            self.entries.drain(..cut);
            self.rewrite();
        } else {
            self.rewrite_or_append();
        }
    }

    pub fn remove(&mut self, idx: usize) {
        if idx < self.entries.len() {
            self.entries.remove(idx);
            self.rewrite();
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        if self.read_only {
            return;
        }
        let _ = std::fs::remove_file(&self.path);
    }

    pub fn trim(&mut self, max: usize) {
        if self.entries.len() > max {
            let cut = self.entries.len() - max;
            self.entries.drain(..cut);
            self.rewrite();
        }
    }

    /// `days`일보다 오래된 기록을 지우고 지운 수를 돌려준다. 시각을 읽지 못한 기록은 남긴다.
    pub fn prune_older_than(&mut self, days: u32, now: chrono::NaiveDateTime) -> usize {
        if days == 0 {
            return 0;
        }
        let limit = now - chrono::Duration::days(days as i64);
        let before = self.entries.len();
        self.entries.retain(|e| match chrono::NaiveDateTime::parse_from_str(&e.time, "%Y-%m-%d %H:%M:%S") {
            Ok(t) => t >= limit,
            Err(_) => true,
        });
        let cut = before - self.entries.len();
        if cut > 0 {
            self.rewrite();
        }
        cut
    }

    fn rewrite_or_append(&self) {
        // 마지막 줄을 바꾼 경우도 있으므로 짧은 기록에서는 통째로 다시 쓰는 편이 단순하다
        self.rewrite();
    }

    fn rewrite(&self) {
        if self.read_only {
            return;
        }
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = self.path.with_extension("jsonl.part");
        if let Ok(mut f) = std::fs::File::create(&tmp) {
            for e in &self.entries {
                if let Ok(s) = serde_json::to_string(e) {
                    let _ = writeln!(f, "{s}");
                }
            }
            drop(f);
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }
}

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(input: &str) -> Entry {
        Entry { kind: Kind::Text, time: now(), source: "en".into(), target: "ko".into(), runner: "claude".into(), model: "m".into(), input: input.into(), output: "o".into() }
    }

    #[test]
    fn unreadable_history_is_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("tw-hist-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
        let bad: &[u8] = b"{\"input\": \"\xb0\xa1\"}\n";
        std::fs::write(&path, bad).unwrap();
        let mut h = History::load_from(path.clone());
        assert!(h.warning.is_some());
        h.add(entry("new"), 10);
        h.clear();
        assert_eq!(std::fs::read(&path).unwrap(), bad);

        // 읽지 못한 줄이 섞이면 사본을 남긴 뒤 쓴다
        let mixed = format!("{}\nnot json\n", serde_json::to_string(&entry("ok")).unwrap());
        std::fs::write(&path, &mixed).unwrap();
        let mut h = History::load_from(path.clone());
        assert_eq!(h.entries.len(), 1);
        h.add(entry("more"), 10);
        let kept = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains("broken")).count();
        assert!(kept >= 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn kinds_are_kept_apart() {
        let dir = std::env::temp_dir().join(format!("tw-hist-kind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
        // 종류가 없는 예전 기록은 글 번역이다
        std::fs::write(&path, "{\"time\":\"2026-12-01 10:00:00\",\"source\":\"en\",\"target\":\"ko\",\"runner\":\"claude\",\"model\":\"m\",\"input\":\"a\",\"output\":\"b\"}\n").unwrap();
        let mut h = History::load_from(path.clone());
        assert!(h.warning.is_none() && h.entries[0].kind == Kind::Text);
        let file = |out: &str| Entry { kind: Kind::File, output: out.into(), ..entry("X:\\a.docx") };
        h.add(Entry { kind: Kind::Image, ..entry("a") }, 10);
        h.add(file("a_ko.docx"), 10);
        h.add(file("a_ko (2).docx"), 10); // 다른 결과 파일 → 따로 남긴다
        h.add(file("a_ko (2).docx"), 10); // 덮어씀 → 바꾼다
        let kinds: Vec<Kind> = History::load_from(path).entries.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, [Kind::Text, Kind::Image, Kind::File, Kind::File]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_trim_replace_and_reload() {
        let dir = std::env::temp_dir().join(format!("tw-hist-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let _ = std::fs::remove_dir_all(&dir);
        let mut h = History::load_from(path.clone());
        h.add(entry("a"), 3);
        h.add(entry("a"), 3); // 같은 글 → 바꿈
        h.add(entry("b"), 3);
        h.add(entry("c"), 3);
        h.add(entry("d"), 3); // 넘침 → a 지움
        assert_eq!(h.entries.iter().map(|e| e.input.as_str()).collect::<Vec<_>>(), ["b", "c", "d"]);
        let h2 = History::load_from(path.clone());
        assert_eq!(h2.entries.len(), 3);
        let mut h3 = h2;
        h3.add(entry("x"), 0); // 0이면 남기지 않음
        assert_eq!(h3.entries.len(), 3);
        // 날짜로 지우기: 31일 전 것은 지우고 29일 전 것은 남긴다
        let t = |s: &str| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap();
        h3.entries[0].time = "2026-11-19 10:00:00".into();
        h3.entries[1].time = "2026-11-21 10:00:00".into();
        assert_eq!(h3.prune_older_than(0, t("2026-12-20 10:00:00")), 0);
        assert_eq!(h3.prune_older_than(30, t("2026-12-20 10:00:00")), 1);
        assert_eq!(History::load_from(path.clone()).entries.len(), 2);
        h3.clear();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
