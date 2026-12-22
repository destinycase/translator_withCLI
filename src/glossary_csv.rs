//! 용어집을 CSV 파일로 내보내고, 고친 파일을 검사해서 가져온다

use crate::glossary::Terms;

const HEADER: (&str, &str) = ("원문", "번역");
/// 용어집으로 보기에는 너무 큰 파일은 읽지 않는다
const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// 가져올 수 없어 걸러낸 줄
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// 파일의 줄 번호 (1부터)
    pub line: usize,
    pub duplicate: bool,
    pub reason: String,
    pub text: String,
}

/// 검사를 마친 파일
#[derive(Debug, Default)]
pub struct Import {
    pub name: String,
    pub terms: Terms,
    pub issues: Vec<Issue>,
}

/// 지금 용어집과 견준 결과 (용어 수)
#[derive(Debug, PartialEq)]
pub struct Diff {
    pub new: usize,
    pub changed: usize,
    pub same: usize,
    /// 지금 용어집에만 있는 것
    pub missing: usize,
}

/// 엑셀이 한글을 깨뜨리지 않게 BOM을 붙인 UTF-8
pub fn to_csv(rows: &[(String, String)]) -> String {
    let cell = |s: &str| {
        if s.contains([',', '"', '\t', ';']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = format!("\u{feff}{},{}\r\n", HEADER.0, HEADER.1);
    for (a, b) in rows {
        out += &format!("{},{}\r\n", cell(a), cell(b));
    }
    out
}

pub fn load(path: &std::path::Path) -> anyhow::Result<Import> {
    anyhow::ensure!(std::fs::metadata(path)?.len() <= MAX_BYTES, "파일이 너무 큽니다(5MB까지)");
    let mut import = check(&decode(&std::fs::read(path)?)?);
    import.name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Ok(import)
}

/// 메모장·엑셀이 저장하는 인코딩: UTF-8, UTF-16, 그 밖이면 Windows의 기본 코드 페이지(한국어 Windows는 CP949)
fn decode(bytes: &[u8]) -> anyhow::Result<String> {
    let utf16 = |b: &[u8], f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect();
        String::from_utf16(&units).map_err(|_| anyhow::anyhow!("글자를 읽지 못했습니다(UTF-16)"))
    };
    if let Some(b) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(b, u16::from_le_bytes);
    }
    if let Some(b) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(b, u16::from_be_bytes);
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.trim_start_matches('\u{feff}').to_string());
    }
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MB_ERR_INVALID_CHARS};
    let len = i32::try_from(bytes.len())?;
    // SAFETY: 첫 호출은 길이만 재고, 둘째 호출은 그 길이만큼 잡은 버퍼에 쓴다
    let wide = unsafe {
        let n = MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes.as_ptr(), len, std::ptr::null_mut(), 0);
        let mut wide = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes.as_ptr(), len, wide.as_mut_ptr(), n);
        wide
    };
    anyhow::ensure!(!wide.is_empty(), "글자를 읽지 못했습니다. UTF-8로 저장한 뒤 다시 가져오세요");
    Ok(String::from_utf16_lossy(&wide))
}

/// 한 줄을 칸으로 나눈다. 따옴표가 맞지 않으면 None
fn split_line(line: &str, sep: char) -> Option<Vec<String>> {
    let mut cells = vec![];
    let mut chars = line.chars().peekable();
    loop {
        let mut cell = String::new();
        while chars.peek().is_some_and(|c| *c == ' ') {
            chars.next();
        }
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next()? {
                    '"' if chars.next_if_eq(&'"').is_some() => cell.push('"'),
                    '"' => break,
                    c => cell.push(c),
                }
            }
            while chars.next_if(|c| *c == ' ' && *c != sep).is_some() {}
            if chars.peek().is_some_and(|c| *c != sep) {
                return None;
            }
        } else {
            while let Some(c) = chars.next_if(|c| *c != sep) {
                cell.push(c);
            }
        }
        cells.push(cell.trim().to_string());
        if chars.next().is_none() {
            return Some(cells);
        }
    }
}

/// 줄마다 검사한다. 용어는 여러 줄에 걸칠 수 없으므로 따옴표도 한 줄 안에서 닫혀야 한다
/// (따옴표 하나가 빠졌다고 뒤의 멀쩡한 줄까지 삼키지 않는다)
fn check(text: &str) -> Import {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let sep = [',', '\t', ';'].into_iter().find(|c| first.contains(*c)).unwrap_or(',');
    let mut out = Import::default();
    // 원문 → (나온 줄, 번역)
    let mut seen: std::collections::HashMap<String, (usize, String)> = Default::default();
    let mut header_possible = true;
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        if raw.trim().is_empty() {
            continue;
        }
        let mut issue = |duplicate: bool, reason: String| out.issues.push(Issue { line, duplicate, reason, text: raw.trim().to_string() });
        let maybe_header = std::mem::take(&mut header_possible);
        let Some(mut cells) = split_line(raw, sep) else {
            issue(false, "따옴표(\")가 맞지 않습니다".into());
            continue;
        };
        // 엑셀은 빈 칸을 덧붙이기도 한다
        while cells.len() > 2 && cells.last().is_some_and(|c| c.is_empty()) {
            cells.pop();
        }
        if cells.iter().all(|c| c.is_empty()) {
            continue;
        }
        if cells.len() > 2 {
            issue(false, format!("칸이 {}개입니다. 쉼표가 든 용어는 큰따옴표로 감싸세요", cells.len()));
            continue;
        }
        let b = if cells.len() == 2 { cells.pop().unwrap_or_default() } else { String::new() };
        let a = cells.pop().unwrap_or_default();
        if maybe_header && (a.as_str(), b.as_str()) == HEADER {
            continue;
        }
        if a.is_empty() {
            issue(false, "원문이 비어 있습니다".into());
        } else if b.is_empty() {
            issue(false, "번역이 비어 있습니다".into());
        } else if a.contains('=') {
            issue(false, "원문에는 = 를 쓸 수 없습니다".into());
        } else if let Some((at, before)) = seen.get(&a) {
            let reason = if *before == b { format!("{at}번째 줄과 같습니다") } else { format!("{at}번째 줄과 원문이 같습니다. 먼저 나온 번역 \"{before}\"을(를) 씁니다") };
            issue(true, reason);
        } else {
            seen.insert(a.clone(), (line, b.clone()));
            out.terms.push((a, b));
        }
    }
    out
}

impl Import {
    pub fn diff(&self, now: &[(String, String)]) -> Diff {
        let mut d = Diff { new: 0, changed: 0, same: 0, missing: 0 };
        let old: std::collections::HashMap<&str, &str> = now.iter().rev().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        for (a, b) in &self.terms {
            match old.get(a.as_str()) {
                None => d.new += 1,
                Some(x) if x == b => d.same += 1,
                Some(_) => d.changed += 1,
            }
        }
        d.missing = old.len() - d.changed - d.same;
        d
    }

    /// 파일의 용어를 파일 순서대로 앞에 놓고, 지금 용어집에만 있는 것은 그 뒤에 그대로 둔다
    pub fn merge(&self, now: &mut Terms) {
        let in_file: std::collections::HashSet<&str> = self.terms.iter().map(|t| t.0.as_str()).collect();
        now.retain(|t| !in_file.contains(t.0.as_str()));
        now.splice(0..0, self.terms.iter().cloned());
    }

    /// 걸러낸 줄을 글로 (복사용)
    pub fn issues_text(&self) -> String {
        self.issues.iter().map(|i| format!("{}번째 줄: {} | {}", i.line, i.reason, i.text)).collect::<Vec<_>>().join("\r\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn export_then_import_gives_the_same_terms() {
        let rows = vec![t("harbor", "나루"), t("salt, pepper", "소금과 \"후추\""), t("a;b", "가=나")];
        let r = check(&decode(to_csv(&rows).as_bytes()).unwrap());
        assert_eq!(r.terms, rows);
        assert!(r.issues.is_empty());
    }

    #[test]
    fn reports_malformed_and_duplicate_lines() {
        let r = check("원문,번역\nharbor,나루\n\nlantern\n,빈칸\na,b,c\n\"open,열림\nLumen,Lumen,,\nx=y,값\nharbor,나루\nharbor,항구\n , \n끝,end");
        assert_eq!(r.terms, vec![t("harbor", "나루"), t("Lumen", "Lumen"), t("끝", "end")]);
        let got: Vec<(usize, bool)> = r.issues.iter().map(|i| (i.line, i.duplicate)).collect();
        assert_eq!(got, vec![(4, false), (5, false), (6, false), (7, false), (9, false), (10, true), (11, true)]);
        assert!(r.issues[6].reason.contains("나루"));
    }

    #[test]
    fn reads_other_encodings_and_separators() {
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("원문\t번역\r\nharbor\t나루".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(check(&decode(&utf16).unwrap()).terms, vec![t("harbor", "나루")]);
        assert_eq!(check("harbor;나루").terms, vec![t("harbor", "나루")]);
        // CP949의 "나루" (한국어 Windows에서만)
        if unsafe { windows_sys::Win32::Globalization::GetACP() } == 949 {
            assert_eq!(check(&decode(b"harbor,\xb3\xaa\xb7\xe7").unwrap()).terms, vec![t("harbor", "나루")]);
        }
    }

    #[test]
    fn diff_and_merge() {
        let mut now = vec![t("harbor", "나루"), t("Lumen", "Lumen"), t("old", "옛것")];
        let i = check("harbor,항구\nLumen,Lumen\nnew,새것");
        assert_eq!(i.diff(&now), Diff { new: 1, changed: 1, same: 1, missing: 1 });
        i.merge(&mut now);
        // 파일의 순서대로, 파일에 없는 것은 그 뒤에
        assert_eq!(now, vec![t("harbor", "항구"), t("Lumen", "Lumen"), t("new", "새것"), t("old", "옛것")]);
        // 빈 용어집을 내보낸 것은 양식(첫 줄)만 있고, 그대로 가져와도 문제가 없다
        let empty = check(&decode(to_csv(&[]).as_bytes()).unwrap());
        assert!(empty.terms.is_empty() && empty.issues.is_empty());
    }
}
