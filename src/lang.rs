//! 원문 언어 인식(lingua)과 대상 언어 결정

use lingua::{Language, LanguageDetector, LanguageDetectorBuilder};

pub struct Lang {
    pub code: &'static str,
    /// 화면 이름
    pub label: &'static str,
    /// 요청문에 쓰는 영어 이름
    pub english: &'static str,
    pub lingua: Language,
}

pub const LANGS: &[Lang] = &[
    Lang { code: "ko", label: "한국어", english: "Korean", lingua: Language::Korean },
    Lang { code: "en", label: "영어", english: "English", lingua: Language::English },
    Lang { code: "ja", label: "일본어", english: "Japanese", lingua: Language::Japanese },
    Lang { code: "zh", label: "중국어(간체)", english: "Simplified Chinese", lingua: Language::Chinese },
    Lang { code: "fr", label: "프랑스어", english: "French", lingua: Language::French },
    Lang { code: "de", label: "독일어", english: "German", lingua: Language::German },
    Lang { code: "es", label: "스페인어", english: "Spanish", lingua: Language::Spanish },
    Lang { code: "it", label: "이탈리아어", english: "Italian", lingua: Language::Italian },
    Lang { code: "pt", label: "포르투갈어", english: "Portuguese", lingua: Language::Portuguese },
    Lang { code: "ru", label: "러시아어", english: "Russian", lingua: Language::Russian },
    Lang { code: "vi", label: "베트남어", english: "Vietnamese", lingua: Language::Vietnamese },
];

pub fn by_code(code: &str) -> Option<&'static Lang> {
    LANGS.iter().find(|l| l.code == code)
}

pub fn label(code: &str) -> &'static str {
    by_code(code).map(|l| l.label).unwrap_or("?")
}

pub struct Detection {
    pub code: &'static str,
    pub confidence: f64,
}

/// 이 값보다 낮으면 '불확실'로 보고 CLI에게도 원문 언어를 스스로 확인하게 한다.
pub const SURE: f64 = 0.5;

pub struct Detector {
    inner: LanguageDetector,
}

impl Detector {
    pub fn new() -> Self {
        let langs: Vec<Language> = LANGS.iter().map(|l| l.lingua).collect();
        Self { inner: LanguageDetectorBuilder::from_languages(&langs).build() }
    }

    pub fn detect(&self, text: &str) -> Option<Detection> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        // 한글이 많으면 바로 한국어 (짧은 글에서 오인식 방지)
        let letters = t.chars().filter(|c| c.is_alphabetic()).count().max(1);
        let hangul = t.chars().filter(|c| ('\u{AC00}'..='\u{D7A3}').contains(c) || ('\u{3130}'..='\u{318F}').contains(c)).count();
        if hangul * 2 > letters {
            return Some(Detection { code: "ko", confidence: 1.0 });
        }
        let values = self.inner.compute_language_confidence_values(t);
        let (lang, conf) = values.first()?;
        let l = LANGS.iter().find(|l| l.lingua == *lang)?;
        Some(Detection { code: l.code, confidence: *conf })
    }
}

/// 대상 언어: 원문이 주 언어면 보조 언어, 아니면 주 언어
pub fn auto_target(source: &str, primary: &str, secondary: &str) -> String {
    if source == primary { secondary.to_string() } else { primary.to_string() }
}
