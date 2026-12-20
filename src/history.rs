//! 번역 기록. 설정 폴더의 history.jsonl에 한 줄에 하나씩, 이 PC에만 남는다.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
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
}

impl History {
    pub fn path() -> PathBuf {
        crate::config::Config::path().with_file_name("history.jsonl")
    }

    pub fn load() -> Self {
        Self::load_from(Self::path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let entries = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        Self { entries, path }
    }

    /// 기록을 더한다. 같은 원문·번역 언어·CLI의 마지막 기록이면 새로 쓰지 않고 바꾼다.
    /// `max`를 넘으면 오래된 것부터 지운다. `max == 0`이면 남기지 않는다.
    pub fn add(&mut self, e: Entry, max: usize) {
        if max == 0 {
            return;
        }
        match self.entries.last_mut() {
            Some(last) if last.input == e.input && last.target == e.target && last.runner == e.runner && last.model == e.model => *last = e,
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
        Entry { time: now(), source: "en".into(), target: "ko".into(), runner: "claude".into(), model: "m".into(), input: input.into(), output: "o".into() }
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
