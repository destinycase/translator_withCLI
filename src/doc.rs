//! 파일 번역: Word(.docx)·PowerPoint(.pptx)·PDF에서 번역할 글을 꺼내고, 번역한 글로 새 파일을 만든다.
//!
//! - docx/pptx: 원본을 그대로 복사하고 문단 안의 글만 바꾼다(모양·그림·표는 그대로).
//!   한 문단 안에서 글자 모양이 여러 번 바뀌면, 번역은 그 문단의 첫 글 조각 모양을 따른다.
//! - pdf: 쪽마다 글을 꺼내 문단으로 나누고, 번역한 글을 새 Word 파일(.docx)로 만든다(배치·그림은 없음).

use anyhow::{anyhow, bail, Context, Result};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Docx,
    Pptx,
    Pdf,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Kind> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "docx" => Some(Kind::Docx),
            "pptx" => Some(Kind::Pptx),
            "pdf" => Some(Kind::Pdf),
            _ => None,
        }
    }
    /// 결과 파일의 확장자 (PDF는 Word로 만든다)
    pub fn out_ext(self) -> &'static str {
        match self {
            Kind::Pptx => "pptx",
            _ => "docx",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Kind::Docx => "Word",
            Kind::Pptx => "PowerPoint",
            Kind::Pdf => "PDF",
        }
    }
}

/// 문단 하나에 속한 글 조각(XML 안의 위치)
struct Para {
    /// (파트 번호, 글 조각들: (태그 시작, 글 시작, 글 끝))
    part: usize,
    runs: Vec<(usize, usize, usize)>,
}

pub struct Doc {
    pub kind: Kind,
    pub path: PathBuf,
    /// 번역할 글 (문단 하나가 하나)
    pub segments: Vec<String>,
    /// docx/pptx: 고칠 XML 파트 (zip 안 이름, 내용)
    parts: Vec<(String, String)>,
    paras: Vec<Para>,
    /// pdf: 쪽마다 몇 번째 문단에서 시작하는지
    page_starts: Vec<usize>,
}

pub fn load(path: &Path) -> Result<Doc> {
    let kind = Kind::of(path).ok_or_else(|| anyhow!("지원하는 파일이 아닙니다 (docx, pptx, pdf)"))?;
    match kind {
        Kind::Pdf => load_pdf(path),
        _ => load_office(path, kind),
    }
}

/// 고칠 XML 파트인지 (docx: 본문·머리글·바닥글·각주 / pptx: 슬라이드·슬라이드 노트)
fn is_text_part(kind: Kind, name: &str) -> bool {
    let xml = name.ends_with(".xml");
    match kind {
        Kind::Docx => {
            xml && (name == "word/document.xml"
                || name.starts_with("word/header")
                || name.starts_with("word/footer")
                || name == "word/footnotes.xml"
                || name == "word/endnotes.xml")
        }
        Kind::Pptx => xml && (name.starts_with("ppt/slides/slide") || name.starts_with("ppt/notesSlides/notesSlide")),
        Kind::Pdf => false,
    }
}

fn load_office(path: &Path, kind: Kind) -> Result<Doc> {
    let f = std::fs::File::open(path).with_context(|| format!("파일을 열지 못했습니다: {}", path.display()))?;
    let mut zip = zip::ZipArchive::new(f).context("문서 파일이 아니거나 손상되었습니다")?;
    let mut names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.to_string())).filter(|n| is_text_part(kind, n)).collect();
    // 슬라이드는 번호 순서로 (slide2 다음 slide10)
    names.sort_by_key(|n| {
        let num: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
        (n.chars().filter(|c| !c.is_ascii_digit()).collect::<String>(), num.parse::<u64>().unwrap_or(0))
    });
    let (p_tag, t_tag) = match kind {
        Kind::Docx => ("w:p", "w:t"),
        _ => ("a:p", "a:t"),
    };
    let mut parts = vec![];
    let mut paras = vec![];
    let mut segments = vec![];
    for name in names {
        let mut xml = String::new();
        zip.by_name(&name)?.read_to_string(&mut xml).with_context(|| format!("{name}을(를) 읽지 못했습니다"))?;
        let part = parts.len();
        for runs in scan_paragraphs(&xml, p_tag, t_tag) {
            let text: String = runs.iter().map(|&(_, s, e)| unescape(&xml[s..e])).collect();
            if needs_translation(&text) {
                segments.push(text.trim().to_string());
                paras.push(Para { part, runs });
            }
        }
        parts.push((name, xml));
    }
    Ok(Doc { kind, path: path.to_path_buf(), segments, parts, paras, page_starts: vec![] })
}

/// 글자(문자)가 하나라도 있어야 번역한다. 숫자·기호뿐인 칸은 그대로 둔다.
fn needs_translation(s: &str) -> bool {
    s.chars().any(|c| c.is_alphabetic())
}

/// 문단(`<p_tag>`)마다 그 안의 글 조각(`<t_tag>…</t_tag>`)의 위치를 찾는다.
/// 문단 안의 문단(글상자)은 따로 센다. 반환: 문단마다 (태그 시작, 글 시작, 글 끝).
fn scan_paragraphs(xml: &str, p_tag: &str, t_tag: &str) -> Vec<Vec<(usize, usize, usize)>> {
    let mut out: Vec<Vec<(usize, usize, usize)>> = vec![];
    let mut stack: Vec<usize> = vec![];
    let b = xml.as_bytes();
    let mut i = 0;
    let close_p = format!("</{p_tag}>");
    let close_t = format!("</{t_tag}>");
    while let Some(off) = xml[i..].find('<') {
        let at = i + off;
        let end = match xml[at..].find('>') {
            Some(e) => at + e + 1,
            None => break,
        };
        let tag = &xml[at..end];
        let is_name = |name: &str| {
            tag.len() > name.len() + 1 && &tag[1..1 + name.len()] == name && matches!(b[at + 1 + name.len()], b'>' | b' ' | b'/' | b'\t' | b'\r' | b'\n')
        };
        if tag == close_p {
            stack.pop();
        } else if is_name(p_tag) && !tag.ends_with("/>") {
            out.push(vec![]);
            stack.push(out.len() - 1);
        } else if is_name(t_tag) && !tag.ends_with("/>") {
            if let Some(close) = xml[end..].find(&close_t) {
                if let Some(&p) = stack.last() {
                    out[p].push((at, end, end + close));
                }
                i = end + close + close_t.len();
                continue;
            }
        }
        i = end;
    }
    out
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let after = &rest[p..];
        let Some(semi) = after.find(';').filter(|&n| n <= 10) else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let ent = &after[1..semi];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML에 쓸 수 없는 제어 문자는 뺀다
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

// ---------- PDF ----------

fn load_pdf(path: &Path) -> Result<Doc> {
    let bytes = std::fs::read(path).with_context(|| format!("파일을 열지 못했습니다: {}", path.display()))?;
    // pdf-extract는 이상한 PDF에서 panic할 수 있어 막아 둔다
    let pages = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(&bytes))
        .map_err(|_| anyhow!("PDF에서 글을 꺼내지 못했습니다 (지원하지 않는 형식)"))?
        .map_err(|e| anyhow!("PDF에서 글을 꺼내지 못했습니다: {e}"))?;
    let mut segments = vec![];
    let mut page_starts = vec![];
    for page in &pages {
        page_starts.push(segments.len());
        for p in pdf_paragraphs(page) {
            segments.push(p);
        }
    }
    if segments.iter().all(|s| !needs_translation(s)) {
        bail!("PDF에서 글을 찾지 못했습니다 (그림으로 된 스캔 문서는 번역할 수 없습니다)");
    }
    Ok(Doc { kind: Kind::Pdf, path: path.to_path_buf(), segments, parts: vec![], paras: vec![], page_starts })
}

/// 쪽의 글을 빈 줄 기준으로 문단으로 나누고, 문단 안의 줄바꿈은 이어 붙인다.
fn pdf_paragraphs(page: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    for line in page.lines().map(str::trim) {
        if line.is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if cur.is_empty() {
            cur.push_str(line);
        } else if cur.ends_with('-') && cur.chars().rev().nth(1).is_some_and(|c| c.is_alphabetic()) {
            // 줄 끝에서 나눈 낱말 (exam-\nple)
            cur.pop();
            cur.push_str(line);
        } else {
            cur.push(' ');
            cur.push_str(line);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    // PDF는 줄마다 빈 줄을 끼워 내보내기도 한다. 앞 문단이 문장 끝으로 끝나지 않고 다음이 소문자로 시작하면 한 문단으로 잇는다
    let mut merged: Vec<String> = vec![];
    for p in out {
        let joins = merged.last().is_some_and(|prev: &String| {
            !prev.trim_end().ends_with(['.', '!', '?', ':', ';', '。', '！', '？', '」', '"'])
                && p.chars().next().is_some_and(|c| c.is_lowercase())
        });
        if joins {
            let prev = merged.last_mut().unwrap();
            prev.push(' ');
            prev.push_str(&p);
        } else {
            merged.push(p);
        }
    }
    merged
}

// ---------- 쓰기 ----------

/// 번역한 글(`translated[i]`는 `segments[i]`의 번역)로 새 파일을 만든다.
pub fn write(doc: &Doc, translated: &[String], out: &Path) -> Result<()> {
    if translated.len() != doc.segments.len() {
        bail!("번역한 문단 수가 맞지 않습니다");
    }
    // 다 만든 뒤 바꿔 넣어, 실패해도 반쯤 쓴 파일이 남지 않게 한다
    let tmp = out.with_extension(format!("{}.part", doc.kind.out_ext()));
    let r = match doc.kind {
        Kind::Pdf => write_pdf_as_docx(doc, translated, &tmp),
        _ => write_office(doc, translated, &tmp),
    };
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        anyhow!("결과 파일을 저장하지 못했습니다 (파일이 열려 있으면 닫아 주세요): {e}")
    })
}

fn write_office(doc: &Doc, translated: &[String], out: &Path) -> Result<()> {
    // 파트마다 바꿀 곳: (시작, 끝, 새 내용)
    let mut edits: Vec<Vec<(usize, usize, String)>> = vec![vec![]; doc.parts.len()];
    for (para, text) in doc.paras.iter().zip(translated) {
        let xml = &doc.parts[para.part].1;
        for (k, &(tag_start, s, e)) in para.runs.iter().enumerate() {
            if k == 0 {
                // 첫 조각에 번역을 넣고, 앞뒤 공백이 지워지지 않게 xml:space를 붙인다
                let tag = &xml[tag_start..s];
                if !tag.contains("xml:space") && doc.kind == Kind::Docx {
                    let new_tag = format!("{} xml:space=\"preserve\">", &tag[..tag.len() - 1]);
                    edits[para.part].push((tag_start, s, new_tag));
                }
                edits[para.part].push((s, e, escape(text)));
            } else {
                edits[para.part].push((s, e, String::new()));
            }
        }
    }
    let new_parts: Vec<(String, String)> = doc
        .parts
        .iter()
        .zip(edits)
        .map(|((name, xml), mut ed)| {
            ed.sort_by_key(|e| e.0);
            let mut s = String::with_capacity(xml.len());
            let mut pos = 0;
            for (a, b, t) in ed {
                s.push_str(&xml[pos..a]);
                s.push_str(&t);
                pos = b;
            }
            s.push_str(&xml[pos..]);
            (name.clone(), s)
        })
        .collect();

    let src = std::fs::File::open(&doc.path).with_context(|| format!("원본을 다시 열지 못했습니다: {}", doc.path.display()))?;
    let mut zin = zip::ZipArchive::new(src)?;
    let f = std::fs::File::create(out).with_context(|| format!("결과 파일을 만들지 못했습니다: {}", out.display()))?;
    let mut zout = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    // 원본의 파일 순서대로 (이름은 미리 모아 둔다)
    let mut order: Vec<(usize, String)> = vec![];
    for i in 0..zin.len() {
        let e = zin.by_index_raw(i)?;
        order.push((i, e.name().map_err(|e| anyhow!("{e}"))?.to_string()));
    }
    for (i, name) in order {
        if let Some((_, xml)) = new_parts.iter().find(|(n, _)| *n == name) {
            zout.start_file(name, opts)?;
            zout.write_all(xml.as_bytes())?;
        } else {
            zout.raw_copy_file(zin.by_index_raw(i)?)?;
        }
    }
    zout.finish()?;
    Ok(())
}

fn write_pdf_as_docx(doc: &Doc, translated: &[String], out: &Path) -> Result<()> {
    let mut body = String::new();
    for (i, t) in translated.iter().enumerate() {
        // 새 쪽의 첫 문단 앞에 쪽 나눔 (첫 쪽 제외)
        let page_break = i > 0 && doc.page_starts.contains(&i);
        if page_break {
            body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
        }
        body.push_str("<w:p><w:r><w:t xml:space=\"preserve\">");
        body.push_str(&escape(t));
        body.push_str("</w:t></w:r></w:p>");
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}\
<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr>\
</w:body></w:document>"
    );
    let files: [(&str, &str); 3] = [
        (
            "[Content_Types].xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
</Types>",
        ),
        (
            "_rels/.rels",
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>",
        ),
        ("word/document.xml", &document),
    ];
    let f = std::fs::File::create(out).with_context(|| format!("결과 파일을 만들지 못했습니다: {}", out.display()))?;
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, content) in files {
        z.start_file(name, opts)?;
        z.write_all(content.as_bytes())?;
    }
    z.finish()?;
    Ok(())
}

/// 기본 결과 경로: 폴더(비면 원본 폴더)/원본이름_<언어>.<확장자>. 같은 이름이 있으면 (2), (3)…을 붙인다.
pub fn default_out_path(src: &Path, kind: Kind, out_dir: &str, lang: &str) -> PathBuf {
    let dir = if out_dir.trim().is_empty() { src.parent().map(Path::to_path_buf).unwrap_or_default() } else { PathBuf::from(out_dir.trim()) };
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "translated".into());
    let ext = kind.out_ext();
    let mut p = dir.join(format!("{stem}_{lang}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem}_{lang} ({n}).{ext}"));
        n += 1;
    }
    p
}

/// 파일 번역 한 번에 필요한 값
pub struct Job {
    pub runner: crate::config::Runner,
    pub request: crate::runner::Request,
    pub batch_chars: usize,
    pub parallel: usize,
    pub timeout: std::time::Duration,
}

/// 언어 인식에 쓸 앞부분 (최대 약 3000자)
pub fn sample(doc: &Doc) -> String {
    let mut s = String::new();
    for seg in &doc.segments {
        if s.chars().count() > 3000 {
            break;
        }
        s.push_str(seg);
        s.push('\n');
    }
    s
}

/// 문서를 번역해 `out`에 저장한다. `progress(끝난 문단, 모두)`
pub fn translate_file(doc: &Doc, job: &Job, out: &Path, cancel: &crate::runner::Cancel, progress: impl Fn(usize, usize) + Sync) -> Result<()> {
    if doc.segments.is_empty() {
        bail!("파일에서 번역할 글을 찾지 못했습니다");
    }
    if same_file(out, &doc.path) {
        bail!("원본과 같은 파일에는 저장할 수 없습니다");
    }
    let t = crate::runner::translate_segments(&job.runner, &job.request, &doc.segments, job.batch_chars, job.parallel, job.timeout, cancel, progress)?;
    write(doc, &t, out)
}

/// 같은 파일인지 (Windows는 대소문자·경로 표기를 가리지 않으므로 실제 경로로 비교)
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.to_string_lossy().to_lowercase().replace('/', "\\") == b.to_string_lossy().to_lowercase().replace('/', "\\"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_zip(path: &Path, files: &[(&str, &str)]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        for (n, c) in files {
            z.start_file(*n, o).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    fn read_part(path: &Path, name: &str) -> String {
        let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut s = String::new();
        z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn same_file_ignores_case_and_slashes() {
        let d = std::env::temp_dir().join("translator_withCLI_same_test");
        let _ = std::fs::create_dir_all(&d);
        let f = d.join("Doc.docx");
        std::fs::write(&f, b"x").unwrap();
        let upper = std::path::PathBuf::from(f.to_string_lossy().to_uppercase().replace('\\', "/"));
        assert!(same_file(&upper, &f));
        assert!(!same_file(&d.join("other.docx"), &f));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn docx_round_trip_keeps_structure() {
        let dir = std::env::temp_dir().join(format!("tw-doc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.docx");
        let body = "<w:document><w:body>\
<w:p><w:pPr><w:pStyle w:val=\"Title\"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Hello </w:t></w:r><w:r><w:t xml:space=\"preserve\">big &amp; small</w:t></w:r></w:p>\
<w:p><w:r><w:t>2024</w:t></w:r></w:p>\
<w:p/>\
<w:p><w:r><w:t>Second</w:t></w:r><w:proofErr/><w:r><w:t/></w:r></w:p>\
</w:body></w:document>";
        make_zip(&src, &[("[Content_Types].xml", "<Types/>"), ("word/document.xml", body), ("word/media/x.bin", "IMG")]);
        let doc = load(&src).unwrap();
        assert_eq!(doc.segments, vec!["Hello big & small", "Second"]);
        let out = dir.join("b.docx");
        write(&doc, &["안녕 <크고> 작게".into(), "둘째".into()], &out).unwrap();
        let x = read_part(&out, "word/document.xml");
        assert!(x.contains("<w:pStyle w:val=\"Title\"/>"));
        assert!(x.contains("<w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">안녕 &lt;크고&gt; 작게</w:t>"));
        assert!(x.contains("<w:t xml:space=\"preserve\"></w:t>"));
        assert!(x.contains("<w:t>2024</w:t>"));
        assert!(x.contains("둘째"));
        assert_eq!(read_part(&out, "word/media/x.bin"), "IMG");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pptx_slides_in_number_order() {
        let dir = std::env::temp_dir().join(format!("tw-ppt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.pptx");
        let s = |t: &str| format!("<p:sld><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>");
        make_zip(&src, &[("ppt/slides/slide10.xml", &s("Ten")), ("ppt/slides/slide2.xml", &s("Two")), ("ppt/slideLayouts/slideLayout1.xml", &s("Layout"))]);
        let doc = load(&src).unwrap();
        assert_eq!(doc.segments, vec!["Two", "Ten"]);
        let out = dir.join("b.pptx");
        write(&doc, &["둘".into(), "열".into()], &out).unwrap();
        assert!(read_part(&out, "ppt/slides/slide10.xml").contains("<a:t>열</a:t>"));
        assert!(read_part(&out, "ppt/slideLayouts/slideLayout1.xml").contains("Layout"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_paragraph_join() {
        assert_eq!(pdf_paragraphs("Line one\ncontin-\nues here\n\n\nNext para\n"), vec!["Line one continues here", "Next para"]);
        assert_eq!(pdf_paragraphs("Title \n\nOne bed for \n\nthe season. \n\nNext."), vec!["Title", "One bed for the season.", "Next."]);
    }

    #[test]
    fn unescape_entities() {
        assert_eq!(unescape("a &amp; b &#65;&#x42; &bogus; &"), "a & b AB &bogus; &");
    }
}
