//! Languages by the names that files, people and Apple give them.
use pn_model::transcript::is_wide;

/// BCP 47 language: "zh-Hans", "zh-Hant", "en", "ja", "en-GB".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    pub id: String,
    /// Locale of the recogniser: "zh-CN".
    pub locale: String,
    pub en: String,
    pub zh: String,
}
const KNOWN: [(&str, &str, &str, &str); 16] = [
    ("zh-Hans", "zh-CN", "Chinese (Simplified)", "简体中文"),
    ("zh-Hant", "zh-TW", "Chinese (Traditional)", "繁体中文"),
    ("yue", "zh-HK", "Cantonese", "粤语"),
    ("en", "en-US", "English", "英语"),
    ("ja", "ja-JP", "Japanese", "日语"),
    ("ko", "ko-KR", "Korean", "韩语"),
    ("fr", "fr-FR", "French", "法语"),
    ("de", "de-DE", "German", "德语"),
    ("es", "es-ES", "Spanish", "西班牙语"),
    ("it", "it-IT", "Italian", "意大利语"),
    ("pt", "pt-BR", "Portuguese", "葡萄牙语"),
    ("ru", "ru-RU", "Russian", "俄语"),
    ("th", "th-TH", "Thai", "泰语"),
    ("vi", "vi-VN", "Vietnamese", "越南语"),
    ("id", "id-ID", "Indonesian", "印度尼西亚语"),
    ("ar", "ar-SA", "Arabic", "阿拉伯语"),
];
/// Names that files use.
const ALIASES: [(&str, &str); 27] = [
    ("zh", "zh-Hans"),
    ("zh-cn", "zh-Hans"),
    ("zh-sg", "zh-Hans"),
    ("cmn", "zh-Hans"),
    ("cmn-hans", "zh-Hans"),
    ("chi", "zh-Hans"),
    ("zho", "zh-Hans"),
    ("zh-tw", "zh-Hant"),
    ("zh-mo", "zh-Hant"),
    ("cmn-hant", "zh-Hant"),
    ("zh-hk", "yue"),
    ("yue-cn", "yue"),
    ("yue-hk", "yue"),
    ("eng", "en"),
    ("en-us", "en"),
    ("jpn", "ja"),
    ("ja-jp", "ja"),
    ("kor", "ko"),
    ("ko-kr", "ko"),
    ("fra", "fr"),
    ("fre", "fr"),
    ("deu", "de"),
    ("ger", "de"),
    ("spa", "es"),
    ("ita", "it"),
    ("por", "pt"),
    ("rus", "ru"),
];
impl Language {
    /// Any spelling of a language; None when it is not one. Regions that are not in the list keep their name ("en-GB").
    pub fn find(s: &str) -> Option<Language> {
        let s = s.trim().replace('_', "-");
        let low = s.to_ascii_lowercase();
        let id = ALIASES.iter().find(|a| a.0 == low).map_or(low.as_str(), |a| a.1);
        if let Some((id, locale, en, zh)) = KNOWN.iter().find(|k| k.0.eq_ignore_ascii_case(id) || k.1.eq_ignore_ascii_case(id)) {
            return Some(Language { id: id.to_string(), locale: locale.to_string(), en: en.to_string(), zh: zh.to_string() });
        }
        let parts: Vec<&str> = s.split('-').collect();
        let base = KNOWN.iter().find(|k| k.0.eq_ignore_ascii_case(parts[0]));
        match (base, &parts[..]) {
            (Some(k), [l, r]) if r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic()) => {
                let (l, r) = (l.to_ascii_lowercase(), r.to_ascii_uppercase());
                Some(Language {
                    id: format!("{l}-{r}"),
                    locale: format!("{l}-{r}"),
                    en: format!("{} ({r})", k.2),
                    zh: format!("{}({r})", k.3),
                })
            }
            _ => None,
        }
    }
    pub fn all() -> Vec<Language> {
        KNOWN.iter().filter_map(|k| Language::find(k.0)).collect()
    }
    /// Written without spaces, in full-width characters.
    pub fn wide(&self) -> bool {
        wide(&self.id)
    }
}
pub fn wide(id: &str) -> bool {
    ["zh", "ja", "yue"].contains(&id.split('-').next().unwrap_or(""))
}
/// Whether most of a text is written in full-width characters.
pub fn looks_wide(text: &str) -> bool {
    let (w, n) = text.chars().filter(|c| c.is_alphanumeric()).fold((0, 0), |(w, n), c| (w + is_wide(c) as usize, n + 1));
    w * 2 > n
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for (s, id, locale) in [
            ("zh", "zh-Hans", "zh-CN"),
            ("ZH_cn", "zh-Hans", "zh-CN"),
            ("zh-hant", "zh-Hant", "zh-TW"),
            ("zh-HK", "yue", "zh-HK"),
            ("en-US", "en", "en-US"),
            ("en-gb", "en-GB", "en-GB"),
            ("jpn", "ja", "ja-JP"),
        ] {
            let l = Language::find(s).unwrap();
            assert_eq!((l.id.as_str(), l.locale.as_str()), (id, locale), "{s}");
        }
        for bad in ["", "xx", "klingon", "en-", "en-1234", "zh-Hans-CN-x"] {
            assert_eq!(Language::find(bad), None, "{bad}");
        }
        assert!(Language::find("ja").unwrap().wide() && !Language::find("ko").unwrap().wide());
        assert!(looks_wide("用Rust写的剪辑软件") && !looks_wide("Hello 世界 again"));
    }
}
