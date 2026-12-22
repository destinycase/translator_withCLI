//! 문단 안의 서식 지키기: Word·PowerPoint 문단을 글과 표시로 바꿔 번역하고, 번역문의 표시 자리에 서식을 되돌린다.
//!
//! - 문단에서 가장 많이 쓴 모양은 그냥 글로, 다른 모양(굵게, 색, 링크)은 `<g1>…</g1>`로 보낸다.
//! - 탭, 줄바꿈, 각주 번호, 쪽 번호처럼 글이 아닌 것은 `<x1/>`로 보낸다. 문단 앞뒤에 붙은 것은 보내지 않고 제자리에 둔다.
//! - 다룰 수 없는 문단이면 `None`을 돌려주고, 부르는 쪽이 예전 방식(첫 글 조각에 모두 넣기)으로 한다.

use crate::doc::{escape, unescape};

/// 표시가 이보다 많은 문단은 번역이 오히려 어긋나므로 예전 방식으로 한다
const MAX_TAGS: usize = 40;

/// 새 XML의 조각: 새로 만든 글이거나 원본의 범위(안에 글상자의 문단이 들어 있을 수 있다)
#[derive(Clone, Debug)]
pub enum Chunk {
    New(String),
    Source(usize, usize),
    /// 감싸는 링크의 시작과 끝. 이어진 같은 링크는 `join_links`가 하나로 잇는다
    Open(String),
    Close(String),
}

/// 링크를 조각마다 나누어 두면, 안의 쪽 번호 필드가 링크 경계에 걸쳐 Word가 파일을 열지 못한다
fn join_links(chunks: Vec<Chunk>) -> Vec<Chunk> {
    let mut out: Vec<Chunk> = vec![];
    let mut cur = String::new();
    for c in chunks {
        if let Chunk::Open(o) = &c {
            if *o == cur && matches!(out.last(), Some(Chunk::Close(_))) {
                out.pop();
                continue;
            }
            cur = o.clone();
        }
        out.push(c);
    }
    out
}

/// 글을 감싸는 앞뒤 XML
#[derive(Clone, Debug, Default, PartialEq)]
struct Wrap {
    open: String,
    close: String,
}

impl Wrap {
    fn around(&self, inner: Vec<Chunk>) -> Vec<Chunk> {
        if self.open.is_empty() {
            return inner;
        }
        let mut v = vec![Chunk::Open(self.open.clone())];
        v.extend(inner);
        v.push(Chunk::Close(self.close.clone()));
        v
    }
}

/// 글 조각의 모양: 감싸는 링크와, 조각의 앞뒤 XML
#[derive(Clone, Debug, Default)]
struct Style {
    link: Wrap,
    run: Wrap,
}

impl Style {
    fn text(&self, t: &str) -> Vec<Chunk> {
        self.link.around(vec![Chunk::New(format!("{}{}{}", self.run.open, escape(t), self.run.close))])
    }
}

#[derive(Debug)]
pub struct Rich {
    /// 번역기로 보낼 글 (표시가 들어 있을 수 있다)
    pub text: String,
    /// 표시를 뺀 글
    pub plain: String,
    /// 원문 앞뒤의 공백 (각주 번호 뒤의 띄어쓰기 등). 보내지 않고 되돌린다
    space: (String, String),
    front: Vec<Chunk>,
    back: Vec<Chunk>,
    base: Style,
    styles: Vec<Style>,
    objects: Vec<Vec<Chunk>>,
}

struct Node<'a> {
    name: &'a str,
    start: usize,
    /// 여는 태그의 끝
    inner: usize,
    /// 닫는 태그의 시작
    close: usize,
    end: usize,
}

/// `from`부터 다음 태그의 (시작, 끝). 속성 값 안의 `>`에 속지 않는다
fn next_tag(xml: &str, from: usize, to: usize) -> Option<(usize, usize)> {
    let b = xml.as_bytes();
    let start = from + xml[from..to].find('<')?;
    let mut quote = 0u8;
    for (i, &c) in b[start..to].iter().enumerate() {
        match c {
            b'"' | b'\'' if quote == 0 => quote = c,
            _ if c == quote => quote = 0,
            b'>' if quote == 0 => return Some((start, start + i + 1)),
            _ => {}
        }
    }
    None
}

/// 범위 바로 아래의 요소들. 짝이 맞지 않으면 None
fn children(xml: &str, a: usize, b: usize) -> Option<Vec<Node<'_>>> {
    let mut out: Vec<Node> = vec![];
    let mut depth = 0;
    let mut pos = a;
    while let Some((s, e)) = next_tag(xml, pos, b) {
        pos = e;
        let tag = &xml[s..e];
        if tag.starts_with("<!") || tag.starts_with("<?") {
            return None;
        }
        if tag.starts_with("</") {
            if depth == 0 {
                return None;
            }
            depth -= 1;
            if depth == 0 {
                let n = out.last_mut()?;
                (n.close, n.end) = (s, e);
            }
            continue;
        }
        let empty = tag.ends_with("/>");
        if depth == 0 {
            let name = tag[1..].split(|c: char| c.is_whitespace() || c == '/' || c == '>').next()?;
            out.push(Node { name, start: s, inner: e, close: e, end: e });
        }
        if !empty {
            depth += 1;
        }
    }
    (depth == 0).then_some(out)
}

#[derive(PartialEq, Clone, Copy)]
enum Field {
    Begin,
    Instr,
    Separate,
    End,
}

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Tab,
    Field,
    Other,
}

enum Item {
    Text { wrap: Wrap, rpr: String, text: String },
    Object(Kind, Vec<Chunk>),
    /// 여러 조각에 걸친 필드(쪽 번호, 날짜, 링크 등)의 부품
    Part(Field, Vec<Chunk>),
    Front(Vec<Chunk>),
    Back(Vec<Chunk>),
}

struct Reader<'a> {
    xml: &'a str,
    word: bool,
    items: Vec<Item>,
}

impl Reader<'_> {
    fn has_text(&self, n: &Node) -> bool {
        let s = &self.xml[n.start..n.end];
        if self.word { s.contains("<w:t>") || s.contains("<w:t ") } else { s.contains("<a:t>") || s.contains("<a:t ") }
    }

    fn walk(&mut self, a: usize, b: usize, wrap: &Wrap) -> Option<()> {
        for n in children(self.xml, a, b)? {
            let whole = || wrap.around(vec![Chunk::Source(n.start, n.end)]);
            let name = n.name.split_once(':').map_or(n.name, |x| x.1);
            match name {
                "pPr" => self.items.push(Item::Front(whole())),
                "endParaRPr" => self.items.push(Item::Back(whole())),
                "r" => self.run(&n, wrap)?,
                "proofErr" => {}
                "hyperlink" | "ins" | "moveTo" | "smartTag" if self.word => {
                    let inner = Wrap {
                        open: format!("{}{}", wrap.open, &self.xml[n.start..n.inner]),
                        close: format!("{}{}", &self.xml[n.close..n.end], wrap.close),
                    };
                    self.walk(n.inner, n.close, &inner)?;
                }
                // 책갈피·메모 범위는 문단 전체를 감싸게 한다
                _ if self.word && name.ends_with("Start") => self.items.push(Item::Front(whole())),
                _ if self.word && name.ends_with("End") => self.items.push(Item::Back(whole())),
                "fldSimple" if !self.xml[n.start..n.inner].contains("HYPERLINK") => self.items.push(Item::Object(Kind::Field, whole())),
                "fld" => self.items.push(Item::Object(Kind::Field, whole())),
                "del" | "moveFrom" => self.items.push(Item::Object(Kind::Other, whole())),
                _ if self.has_text(&n) => return None,
                _ => self.items.push(Item::Object(Kind::Other, whole())),
            }
        }
        Some(())
    }

    fn run(&mut self, run: &Node, wrap: &Wrap) -> Option<()> {
        let r = if self.word { "w:r" } else { "a:r" };
        let mut rpr = String::new();
        for n in children(self.xml, run.inner, run.close)? {
            let name = n.name.split_once(':').map_or(n.name, |x| x.1);
            let src = &self.xml[n.start..n.end];
            let text = |t: String| Item::Text { wrap: wrap.clone(), rpr: rpr.clone(), text: t };
            let whole = || wrap.around(vec![Chunk::New(format!("<{r}>{rpr}")), Chunk::Source(n.start, n.end), Chunk::New(format!("</{r}>"))]);
            let item = match name {
                "rPr" => {
                    rpr = src.to_string();
                    continue;
                }
                "t" => text(unescape(&self.xml[n.inner..n.close])),
                "noBreakHyphen" => text("\u{2011}".into()),
                "softHyphen" | "lastRenderedPageBreak" => continue,
                "tab" => Item::Object(Kind::Tab, whole()),
                "fldChar" => {
                    let kind = if src.contains("\"begin\"") {
                        Field::Begin
                    } else if src.contains("\"separate\"") {
                        Field::Separate
                    } else {
                        Field::End
                    };
                    Item::Part(kind, whole())
                }
                "instrText" => Item::Part(Field::Instr, whole()),
                _ => Item::Object(Kind::Other, whole()),
            };
            self.items.push(item);
        }
        Some(())
    }

    fn t_tag(&self) -> (&'static str, &'static str) {
        if self.word { ("<w:t xml:space=\"preserve\">", "</w:t></w:r>") } else { ("<a:t>", "</a:t></a:r>") }
    }

    fn style(&self, wrap: &Wrap, rpr: &str) -> Style {
        let (open, close) = self.t_tag();
        Style { link: wrap.clone(), run: Wrap { open: format!("{}{rpr}{open}", if self.word { "<w:r>" } else { "<a:r>" }), close: close.into() } }
    }

    fn raw(&self, chunks: &[Chunk]) -> String {
        chunks.iter().map(|c| match c { Chunk::New(s) | Chunk::Open(s) | Chunk::Close(s) => s.as_str(), Chunk::Source(a, b) => &self.xml[*a..*b] }).collect()
    }

    /// 여러 조각에 걸친 필드를 하나로 묶는다. 링크 필드면 안의 글을 그 링크로 감싼다
    fn join_fields(&mut self) -> Option<()> {
        let items = std::mem::take(&mut self.items);
        let mut out: Vec<Item> = vec![];
        let mut rest: std::collections::VecDeque<Item> = items.into();
        while let Some(it) = rest.pop_front() {
            let Item::Part(kind, first) = it else {
                out.push(it);
                continue;
            };
            if kind != Field::Begin {
                // 앞 문단에서 시작한 필드(목차 등)의 끝
                out.push(Item::Back(first));
                continue;
            }
            let mut depth = 1;
            let end = rest.iter().position(|x| {
                match x {
                    Item::Part(Field::Begin, _) => depth += 1,
                    Item::Part(Field::End, _) => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            let Some(end) = end else {
                // 다음 문단에서 끝나는 필드(목차 등): 글이 나오기 전의 부품을 앞에 둔다
                if out.iter().any(|x| matches!(x, Item::Text { .. })) {
                    return None;
                }
                out.push(Item::Front(first));
                while let Some(Item::Part(k, _)) = rest.front() {
                    if *k == Field::Begin {
                        break;
                    }
                    let Some(Item::Part(k, c)) = rest.pop_front() else { break };
                    out.push(Item::Front(c));
                    if k == Field::Separate {
                        break;
                    }
                }
                continue;
            };
            let body: Vec<Item> = rest.drain(..=end).collect();
            let sep = body.iter().position(|x| matches!(x, Item::Part(Field::Separate, _)));
            let instr: String = body.iter().filter_map(|x| if let Item::Part(Field::Instr, c) = x { Some(self.raw(c)) } else { None }).collect();
            match sep {
                Some(sep) if instr.contains("HYPERLINK") => {
                    let mut link = Wrap { open: self.raw(&first), close: String::new() };
                    for (i, x) in body.into_iter().enumerate() {
                        match x {
                            Item::Part(_, c) if i <= sep => link.open += &self.raw(&c),
                            Item::Part(Field::End, c) if i == end => link.close = self.raw(&c),
                            Item::Part(..) => return None,
                            Item::Text { wrap, rpr, text } if i > sep && wrap == Wrap::default() => out.push(Item::Text { wrap: Wrap { open: "\0".into(), close: String::new() }, rpr, text }),
                            _ => return None,
                        }
                    }
                    for x in out.iter_mut() {
                        if let Item::Text { wrap, .. } = x {
                            if wrap.open == "\0" {
                                *wrap = link.clone();
                            }
                        }
                    }
                }
                _ => {
                    let mut all = first;
                    for x in body {
                        match x {
                            Item::Text { wrap, rpr, text } => {
                                all.extend(self.style(&wrap, &rpr).text(&text));
                            }
                            Item::Object(_, c) | Item::Part(_, c) | Item::Front(c) | Item::Back(c) => all.extend(c),
                        }
                    }
                    out.push(Item::Object(Kind::Field, all));
                }
            }
        }
        self.items = out;
        Some(())
    }
}

/// 모양이 같은지 가릴 값. 맞춤법 검사 언어나 글자 사이 간격처럼 눈에 띄지 않는 차이는 뺀다
fn look(rpr: &str, word: bool) -> String {
    let Some(node) = children(rpr, 0, rpr.len()).and_then(|v| v.into_iter().next()) else { return String::new() };
    let mut out = String::new();
    if !word {
        for part in rpr[node.start..node.inner].trim_end_matches(['>', '/']).split_whitespace().skip(1) {
            if !["lang=", "altLang=", "dirty=", "err=", "smtClean=", "noProof=", "kern=", "spc="].iter().any(|k| part.starts_with(k)) {
                out += part;
                out.push(' ');
            }
        }
    }
    for n in children(rpr, node.inner, node.close).unwrap_or_default() {
        let src = &rpr[n.start..n.end];
        let hidden = matches!(n.name, "w:lang" | "w:noProof" | "w:spacing" | "w:kern" | "w:w" | "w:webHidden") || (n.name == "w:rFonts" && !["ascii", "hAnsi", "eastAsia=", "cs="].iter().any(|k| src.contains(k)));
        if !hidden {
            out += src;
        }
    }
    out
}

/// 문단 안쪽(`a..b`)을 읽는다. 다룰 수 없으면 None
pub fn parse(xml: &str, a: usize, b: usize, word: bool) -> Option<Rich> {
    let mut rd = Reader { xml, word, items: vec![] };
    rd.walk(a, b, &Wrap::default())?;
    rd.join_fields()?;
    let (mut front, mut back) = (vec![], vec![]);
    // 글과 글이 아닌 것만 남긴다. 모양이 같은 이웃한 글은 잇는다
    enum Piece {
        Text(String, Style, String),
        Object(Kind, Vec<Chunk>),
    }
    let mut pieces: Vec<Piece> = vec![];
    for it in std::mem::take(&mut rd.items) {
        match it {
            Item::Front(c) => front.extend(c),
            Item::Back(c) => back.extend(c),
            Item::Part(..) => return None,
            Item::Object(k, c) => pieces.push(Piece::Object(k, c)),
            Item::Text { wrap, rpr, text } => {
                if text.is_empty() {
                    continue;
                }
                let key = format!("{}\0{}", wrap.open, look(&rpr, word));
                let blank = text.trim().is_empty() && !rpr.contains("<w:u ") && !rpr.contains(" u=\"");
                match pieces.last_mut() {
                    Some(Piece::Text(k, _, t)) if *k == key || blank => *t += &text,
                    _ => pieces.push(Piece::Text(key, rd.style(&wrap, &rpr), text)),
                }
            }
        }
    }
    // 앞뒤에 붙은 것은 보내지 않는다. 필드는 문장의 일부일 수 있어 둔다(탭 뒤의 쪽 번호는 빼고)
    let lead = pieces.iter().position(|p| !matches!(p, Piece::Object(k, _) if *k != Kind::Field)).unwrap_or(pieces.len());
    for p in pieces.drain(..lead) {
        if let Piece::Object(_, c) = p {
            front.extend(c);
        }
    }
    let mut tail = vec![];
    while let Some(Piece::Object(k, _)) = pieces.last() {
        let after_tab = pieces.len() >= 2 && matches!(pieces[pieces.len() - 2], Piece::Object(Kind::Tab, _));
        if *k == Kind::Field && !after_tab {
            break;
        }
        if let Some(Piece::Object(_, c)) = pieces.pop() {
            tail.push(c);
        }
    }
    let mut end: Vec<Chunk> = tail.into_iter().rev().flatten().collect();
    end.append(&mut back);

    let mut count: Vec<(&str, usize)> = vec![];
    for p in &pieces {
        if let Piece::Text(k, _, t) = p {
            let n = t.chars().count();
            match count.iter_mut().find(|c| c.0 == k) {
                Some(c) => c.1 += n,
                None => count.push((k, n)),
            }
        }
    }
    let most = count.iter().map(|c| c.1).max()?;
    let base_key = count.iter().find(|c| c.1 == most)?.0.to_string();
    let mut out = Rich { text: String::new(), plain: String::new(), space: Default::default(), front, back: end, base: Style::default(), styles: vec![], objects: vec![] };
    let single = pieces.len() == 1;
    for p in pieces {
        match p {
            Piece::Text(k, style, t) => {
                // 원문에 표시와 같은 글이 있으면 되돌릴 때 헷갈린다
                if !single && ["<g", "</g", "<x"].iter().any(|m| t.contains(m)) {
                    return None;
                }
                out.plain += &t;
                if k == base_key {
                    if out.base.run.open.is_empty() {
                        out.base = style;
                    }
                    out.text += &t;
                } else {
                    out.styles.push(style);
                    out.text += &format!("<g{0}>{t}</g{0}>", out.styles.len());
                }
            }
            Piece::Object(_, c) => {
                out.objects.push(c);
                out.text += &format!("<x{}/>", out.objects.len());
            }
        }
    }
    if out.styles.len() + out.objects.len() > MAX_TAGS {
        return None;
    }
    let t = out.text.trim().to_string();
    if let Some((a, b)) = out.text.split_once(&t).filter(|_| !t.is_empty()) {
        out.space = (a.to_string(), b.to_string());
    }
    out.text = t;
    Some(out)
}

enum Mark {
    Open(usize),
    Close(usize),
    Object(usize),
}

/// 글을 (글, 표시) 차례로 나눈다. 표시가 아닌 `<…>`는 글로 둔다
fn marks(s: &str) -> Vec<(String, Option<Mark>)> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut rest = s;
    while let Some(p) = rest.find('<') {
        cur += &rest[..p];
        rest = &rest[p..];
        let mark = rest.find('>').filter(|e| *e < 12).and_then(|e| {
            let t = rest[1..e].trim();
            let num = |t: &str| t.trim().parse::<usize>().ok().filter(|n| *n > 0).map(|n| n - 1);
            let m = if let Some(t) = t.strip_prefix("/g") {
                Mark::Close(num(t)?)
            } else if let Some(t) = t.strip_prefix('g') {
                Mark::Open(num(t)?)
            } else {
                Mark::Object(num(t.strip_prefix('x')?.trim_end_matches('/'))?)
            };
            Some((e, m))
        });
        match mark {
            Some((e, m)) => {
                out.push((std::mem::take(&mut cur), Some(m)));
                rest = &rest[e + 1..];
            }
            None => {
                cur.push('<');
                rest = &rest[1..];
            }
        }
    }
    cur += rest;
    out.push((cur, None));
    out
}

/// 표시를 뺀 글
pub fn strip(s: &str) -> String {
    marks(s).into_iter().map(|m| m.0).collect()
}

/// 표시가 든 글인지 (요청문에 설명을 넣을지)
pub fn is_tagged(s: &str) -> bool {
    s.contains("<g1>") || s.contains("<x1/>")
}

impl Rich {
    /// 번역한 글로 문단 안쪽을 새로 만든다.
    /// 표시의 짝이 어긋났으면 모두 기본 모양으로 넣고, 빠뜨린 것(각주 번호 등)은 끝에 붙인다.
    pub fn fill(&self, translated: &str) -> Vec<Chunk> {
        let translated = &format!("{}{}{}", self.space.0, translated.trim(), self.space.1);
        let mut out = self.front.clone();
        let mut used = vec![false; self.objects.len()];
        let put = |out: &mut Vec<Chunk>, w: &Style, t: &str| {
            if !t.is_empty() {
                out.extend(w.text(t));
            }
        };
        if self.styles.is_empty() && self.objects.is_empty() {
            put(&mut out, &self.base, translated);
            out.extend(self.back.iter().cloned());
            return join_links(out);
        }
        let list = marks(translated);
        let mut open: Option<usize> = None;
        let ok = list.iter().all(|(_, m)| match m {
            Some(Mark::Open(n)) => *n < self.styles.len() && open.replace(*n).is_none(),
            Some(Mark::Close(n)) => open.take() == Some(*n),
            _ => true,
        }) && open.is_none();
        let mut style = &self.base;
        for (t, m) in &list {
            put(&mut out, style, t);
            match m {
                Some(Mark::Open(n)) if ok => style = &self.styles[*n],
                Some(Mark::Close(_)) => style = &self.base,
                Some(Mark::Object(n)) if *n < used.len() && !used[*n] => {
                    used[*n] = true;
                    out.extend(self.objects[*n].iter().cloned());
                }
                _ => {}
            }
        }
        for (o, _) in self.objects.iter().zip(&used).filter(|(_, u)| !**u) {
            out.extend(o.iter().cloned());
        }
        out.extend(self.back.iter().cloned());
        join_links(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(xml: &str, word: bool, tr: impl Fn(&str) -> String) -> (String, String) {
        let r = parse(xml, 0, xml.len(), word).unwrap();
        let out = r.fill(&tr(&r.text)).iter().map(|c| match c { Chunk::New(s) | Chunk::Open(s) | Chunk::Close(s) => s.clone(), Chunk::Source(a, b) => xml[*a..*b].to_string() }).collect();
        (r.text, out)
    }
    fn run(rpr: &str, t: &str) -> String {
        format!("<w:r>{rpr}<w:t xml:space=\"preserve\">{t}</w:t></w:r>")
    }

    #[test]
    fn bold_and_link_move_with_words() {
        let b = "<w:rPr><w:b/></w:rPr>";
        let link = format!("<w:hyperlink r:id=\"rId1\">{}</w:hyperlink>", run("", "site"));
        // 언어 표시만 다른 조각은 나누지 않는다
        let xml = format!("<w:pPr/>{}{}{}{link}{}", run("", "Please "), run("<w:rPr><w:lang w:val=\"en-US\"/></w:rPr>", "do "), run(b, "not"), run("", "."));
        let (text, out) = build(&xml, true, |_| "<g2>사이트</g2>를 열지 <g1>마세요</g1> & 끝".into());
        assert_eq!(text, "Please do <g1>not</g1><g2>site</g2>.");
        assert_eq!(out, format!("<w:pPr/><w:hyperlink r:id=\"rId1\">{}</w:hyperlink>{}{}{}", run("", "사이트"), run("", "를 열지 "), run(b, "마세요"), run("", " &amp; 끝")));
        // 짝이 어긋나면 기본 모양으로
        let (_, out) = build(&xml, true, |_| "가 <g1>나".into());
        assert_eq!(out, format!("<w:pPr/>{}{}", run("", "가 "), run("", "나")));
    }

    #[test]
    fn objects_keep_their_place_or_go_last() {
        let note = "<w:r><w:footnoteReference w:id=\"2\"/></w:r>";
        let xml = format!("{}{note}{}<w:r><w:br/></w:r>", run("", "One"), run("", " two."));
        let (text, out) = build(&xml, true, |_| "둘 하나<x1/>.".into());
        assert_eq!(text, "One<x1/> two.");
        assert_eq!(out, format!("{}{note}{}<w:r><w:br/></w:r>", run("", "둘 하나"), run("", ".")));
        let (text, out) = build(&run("", " Note"), true, |_| "각주".into());
        assert_eq!((text.as_str(), out), ("Note", run("", " 각주")));
        let (_, out) = build(&xml, true, |_| "빠뜨림".into());
        assert_eq!(out, format!("{}{note}<w:r><w:br/></w:r>", run("", "빠뜨림")));
    }

    #[test]
    fn fields_stay_whole() {
        let f = |k: &str| format!("<w:r><w:fldChar w:fldCharType=\"{k}\"/></w:r>");
        let page = format!("{}<w:r><w:instrText>PAGE</w:instrText></w:r>{}{}{}", f("begin"), f("separate"), run("", "3"), f("end"));
        let (text, out) = build(&format!("{}{page}{}", run("", "Page "), run("", " only")), true, |_| "<x1/>쪽만".into());
        assert_eq!(text, "Page <x1/> only");
        assert_eq!(out, format!("{page}{}", run("", "쪽만")));
        // 목차 줄: 탭 뒤의 쪽 번호는 보내지 않는다. 문단을 넘는 필드의 시작은 앞에, 끝은 뒤에
        let toc = format!("{}<w:r><w:instrText>TOC</w:instrText></w:r>{}{}<w:r><w:tab/></w:r>{page}", f("begin"), f("separate"), run("", "Intro"));
        let (text, out) = build(&toc, true, |_| "소개".into());
        assert_eq!(text, "Intro");
        assert_eq!(out, toc.replace("Intro", "소개"));
        // 링크 안의 목차 줄: 링크가 나뉘지 않는다
        let line = format!("<w:hyperlink w:anchor=\"a\">{}<w:r><w:tab/></w:r>{page}</w:hyperlink>", run("", "Intro"));
        assert_eq!(build(&line, true, |_| "소개".into()), ("Intro".into(), line.replace("Intro", "소개")));
        // 링크 필드
        let link = format!("{}<w:r><w:instrText>HYPERLINK \"a\"</w:instrText></w:r>{}{}{}", f("begin"), f("separate"), run("", "here"), f("end"));
        let (text, out) = build(&format!("{}{link}", run("", "Click it ")), true, |_| "<g1>여기</g1> 누르기".into());
        assert_eq!(text, "Click it <g1>here</g1>");
        assert_eq!(out, format!("{}{}", link.replace("here", "여기"), run("", " 누르기")));
    }

    #[test]
    fn slides_and_unknown() {
        let xml = "<a:pPr/><a:r><a:rPr lang=\"en-US\" dirty=\"0\"/><a:t>Big </a:t></a:r><a:r><a:rPr lang=\"ko-KR\" b=\"1\"/><a:t>deal</a:t></a:r><a:br/><a:r><a:t>now it is</a:t></a:r><a:endParaRPr/>";
        let (text, out) = build(xml, false, |s| s.to_string());
        assert_eq!(text, "Big <g1>deal</g1><x1/>now it is");
        assert!(out.starts_with("<a:pPr/><a:r>") && out.ends_with("now it is</a:t></a:r><a:endParaRPr/>") && out.contains("<a:br/>"));
        let sdt = "<w:sdt><w:r><w:t>a</w:t></w:r></w:sdt>";
        assert!(parse(sdt, 0, sdt.len(), true).is_none());
        assert_eq!(strip("a <g1>b</g1><x1/> < 3 <g>"), "a b < 3 <g>");
    }
}
