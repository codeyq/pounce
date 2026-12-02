//! Search by name: 中文, pinyin, pinyin initials, English.
use pn_ui::text::latin::to_latin;
use pn_ui::widgets::latin_initials;

/// What a name can be found by, lower case.
pub fn words_of(parts: &[&str]) -> String {
    let mut s = String::new();
    for p in parts.iter().filter(|p| !p.is_empty()) {
        s.push_str(&p.to_lowercase());
        s.push('\n');
        if !p.is_ascii() {
            let l = to_latin(p).to_lowercase();
            s.push_str(&l.split_whitespace().collect::<String>());
            s.push('\n');
            s.push_str(&l);
            s.push('\n');
            s.push_str(&latin_initials(p));
            s.push('\n');
        }
    }
    s
}
/// All words of the query occur.
pub fn matches(query: &str, words: &str) -> bool {
    query.split_whitespace().all(|w| words.contains(&w.to_lowercase()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn by_any_spelling() {
        let w = words_of(&["高斯模糊", "Gaussian Blur", "gaussian_blur"]);
        for q in ["高斯", "gaosi", "gsmh", "blur", "Gauss blur", "gaosimohu", ""] {
            assert!(matches(q, &w), "{q}");
        }
        assert!(!matches("sharpen", &w));
        assert!(!matches("gaosi sharpen", &w));
    }
}
