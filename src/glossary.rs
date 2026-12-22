//! 용어집: "이 단어는 이렇게" 짝을 읽어 요청문에 넣을 부분을 만든다

/// 이 글자 수까지는 용어를 모두 보낸다(낱말 꼴이 바뀌어도 맞게). 넘으면 글에 나오는 것만 보낸다
const SEND_ALL_CHARS: usize = 2000;

pub type Terms = Vec<(String, String)>;

/// 한 줄에 하나씩 `원문 = 번역`. 반환: (짝들, 읽지 못한 줄 수). 빈 줄은 세지 않는다
pub fn parse(text: &str) -> (Terms, usize) {
    let mut terms = vec![];
    let mut bad = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.split_once('=').map(|(a, b)| (a.trim(), b.trim())) {
            Some((a, b)) if !a.is_empty() && !b.is_empty() => terms.push((a.to_string(), b.to_string())),
            _ => bad += 1,
        }
    }
    (terms, bad)
}

/// 패널에서 한 줄씩 고칠 목록. `parse`와 달리 아직 한쪽이 빈 줄도 남긴다
pub fn rows(text: &str) -> Terms {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (a, b) = l.split_once('=').unwrap_or((l, ""));
            (a.trim().to_string(), b.trim().to_string())
        })
        .collect()
}

/// 목록을 설정에 저장할 글로. 양쪽이 모두 빈 줄은 뺀다. `=`는 짝을 나누는 글자라 왼쪽 낱말에는 쓸 수 없다
pub fn to_text(rows: &[(String, String)]) -> String {
    rows.iter()
        .map(|(a, b)| (a.replace('=', " "), b.trim()))
        .filter(|(a, b)| !a.trim().is_empty() || !b.is_empty())
        .map(|(a, b)| format!("{} = {}", a.trim(), b))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 요청문에 넣을 용어집 부분. 보낼 용어가 없으면 빈 글.
/// `text`가 비어 있으면(이미지처럼 글을 미리 알 수 없을 때) 앞에서부터 들어가는 만큼 보낸다
pub fn section(terms: &[(String, String)], text: &str, target: &str) -> String {
    let len = |t: &(String, String)| t.0.chars().count() + t.1.chars().count() + 4;
    let small = terms.iter().map(len).sum::<usize>() <= SEND_ALL_CHARS;
    let lower = text.to_lowercase();
    let mut room = SEND_ALL_CHARS;
    let lines: Vec<String> = terms
        .iter()
        .filter(|t| {
            if small {
                return true;
            }
            if text.is_empty() {
                let fits = len(t) <= room;
                room = room.saturating_sub(len(t));
                return fits;
            }
            lower.contains(&t.0.to_lowercase()) || lower.contains(&t.1.to_lowercase())
        })
        .map(|(a, b)| format!("{a} = {b}"))
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    format!(
        "Glossary: each line below is a pair of equivalent terms chosen by the user. When a term from either side appears in the text \
         (in any inflected form), use the side that fits {target} for it, adjusting only grammar such as particles or plurals. \
         Do not add glossary terms that the text does not contain, and do not output the glossary.\n\
         <glossary>\n{}\n</glossary>\n",
        lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pairs_and_counts_bad_lines() {
        let (t, bad) = parse("harbor = 나루\n\n  Lumen=루멘 \n짝 없음\n= 빈\n");
        assert_eq!(t, vec![("harbor".into(), "나루".into()), ("Lumen".into(), "루멘".into())]);
        assert_eq!(bad, 2);
    }

    #[test]
    fn rows_round_trip_and_keep_half_filled() {
        let r = rows("harbor = 나루\n\n짝 없음\nLumen=루멘");
        assert_eq!(r, vec![("harbor".into(), "나루".into()), ("짝 없음".into(), "".into()), ("Lumen".into(), "루멘".into())]);
        let t = to_text(&r);
        assert_eq!(rows(&t), r);
        // 한쪽이 빈 줄은 목록에는 남지만 번역에는 쓰지 않는다
        assert_eq!(parse(&t).0.len(), 2);
        assert_eq!(to_text(&[("a=b".into(), " c ".into()), (" ".into(), "".into())]), "a b = c");
    }

    #[test]
    fn section_sends_all_when_small_and_matches_when_big() {
        let (t, _) = parse("harbor = 나루\nLumen = 루멘");
        assert!(section(&t, "아무 글", "Korean").contains("harbor = 나루\nLumen = 루멘"));
        assert_eq!(section(&[], "글", "Korean"), "");
        let mut big = t.clone();
        big.extend((0..400).map(|i| (format!("term{i:03}x"), format!("용어{i:03}끝"))));
        let s = section(&big, "The HARBOR and 용어007끝", "Korean");
        assert!(s.contains("harbor = 나루") && s.contains("term007x"));
        assert!(!s.contains("Lumen") && !s.contains("term008x"));
        assert_eq!(section(&big, "none", "Korean"), "");
        let img = section(&big, "", "Korean");
        assert!(img.contains("harbor") && !img.contains("term399x"));
    }
}
