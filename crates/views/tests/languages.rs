//! (ui-more-languages) Japanese, Korean, Spanish, French and German through the same tables as English and Chinese: every word that has its
//! Chinese has its word in every language, of that language, with its placeholders; the language follows the system and Settings, at once; numbers
//! and dates follow it; nothing is cut or overlaps in the smallest main window in any language.
//!
//! What a word of the interface is: a text of the sources that stands beside its Chinese (the guards of English and Chinese hold that every word
//! has its Chinese). The sources are read as `src/words.rs` of pn-ui reads them for the lists: string literals outside tests, each Chinese one with
//! the English before it; a pattern without English of its own (`"{} is …", "", "…"`) is its own English, numbered.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, listed, set_thread_lang};
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The languages that have lists of their own.
const LISTED: [Lang; 5] = [Lang::Ja, Lang::Ko, Lang::Es, Lang::Fr, Lang::De];
/// Not words of the interface: the manual (not translated), readings of Chinese characters, words that searches understand in both languages,
/// what files and test material say.
const SKIP: &[&str] = &[
    // (names of files: sounds that come with Pounce, in English and Chinese for everybody)
    "audio/src/sfx.rs",
    "commands/src/help.rs",
    "commands/src/help_zh.rs",
    "render/src/titles_readings.rs",
    "story/",
    "speech/",
    "vision/src/text.rs",
    "vision/src/mask/named.rs",
    "vision/src/words.rs",
    "engine/src/sounds.rs",
    "engine/src/query.rs",
    // (words that find things, never shown)
    "views/src/palette/known.rs",
    "testgen/",
    "bench/",
    "e2e/",
    "pounce/src/main.rs",
    "interchange/",
    "engine/src/plug.rs",
    "commands/src/tools/subtitles/make.rs",
];
/// What of them is: the names of languages that a recogniser knows, the names of formats of files.
const KEEP: &[&str] = &["speech/src/language.rs", "interchange/src/format.rs"];

fn han(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3000}'..='\u{303f}').contains(&c) || ('\u{ff00}'..='\u{ffef}').contains(&c))
}
/// String literals of a source outside `#[cfg(test)]`, with where they begin.
fn literals(src: &str) -> Vec<(usize, String)> {
    let b = src.as_bytes();
    let n = b.len();
    // tokens: Some(text) a literal, None one of { } ; (for the extent of a test module), and the places of #[cfg(test)]
    let mut toks: Vec<(usize, Option<String>, u8)> = vec![];
    let mut i = 0;
    let ident = |i: usize| i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
    while i < n {
        let c = b[i];
        if src[i..].starts_with("//") {
            i = src[i..].find('\n').map_or(n, |k| i + k);
            continue;
        }
        if src[i..].starts_with("/*") {
            let mut d = 1;
            i += 2;
            while i < n && d > 0 {
                if src[i..].starts_with("/*") {
                    d += 1;
                    i += 2;
                } else if src[i..].starts_with("*/") {
                    d -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if src[i..].starts_with("#[cfg(test)]") {
            toks.push((i, None, b'T'));
            i += 12;
            continue;
        }
        // raw strings
        let raw = if c == b'r' {
            Some(i + 1)
        } else if c == b'b' && i + 1 < n && b[i + 1] == b'r' {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw.filter(|_| !ident(i)) {
            let hashes = src[j..].bytes().take_while(|x| *x == b'#').count();
            j += hashes;
            if j < n && b[j] == b'"' {
                let close = format!("\"{}", "#".repeat(hashes));
                let end = src[j + 1..].find(&close).map_or(n, |k| j + 1 + k);
                toks.push((i, Some(src[j + 1..end].to_string()), 0));
                i = end + close.len();
                continue;
            }
        }
        let quote = c == b'"' || (c == b'b' && i + 1 < n && b[i + 1] == b'"' && !ident(i));
        if quote {
            let start = i;
            if c == b'b' {
                i += 1;
            }
            let mut j = i + 1;
            let mut out = String::new();
            while j < n && b[j] != b'"' {
                if b[j] == b'\\' {
                    let e = b[j + 1];
                    match e {
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'0' => out.push('\0'),
                        b'u' => {
                            let k = src[j..].find('}').map_or(n, |k| j + k);
                            out.extend(u32::from_str_radix(&src[j + 3..k], 16).ok().and_then(char::from_u32));
                            j = k + 1;
                            continue;
                        }
                        b'\n' => {
                            j += 2;
                            while j < n && matches!(b[j], b' ' | b'\t' | b'\n') {
                                j += 1;
                            }
                            continue;
                        }
                        e => out.push(e as char),
                    }
                    j += 2;
                } else {
                    let ch = src[j..].chars().next().unwrap_or(' ');
                    out.push(ch);
                    j += ch.len_utf8();
                }
            }
            toks.push((start, Some(out), 0));
            i = j + 1;
            continue;
        }
        if c == b'\'' {
            // a character, or a lifetime
            let rest = &src[i + 1..];
            let mut k = rest.chars();
            let len = match (k.next(), k.next()) {
                (Some('\\'), _) => rest.find('\'').map(|x| x + 2),
                (Some(ch), Some('\'')) => Some(ch.len_utf8() + 2),
                _ => None,
            };
            i += len.unwrap_or(1);
            continue;
        }
        if matches!(c, b'{' | b'}' | b';') {
            toks.push((i, None, c));
        }
        i += 1;
    }
    let mut keep = vec![];
    let mut k = 0;
    while k < toks.len() {
        if toks[k].2 == b'T' {
            k += 1;
            while k < toks.len() && !matches!(toks[k].2, b'{' | b';') {
                k += 1;
            }
            if k < toks.len() && toks[k].2 == b'{' {
                let mut d = 0;
                while k < toks.len() {
                    match toks[k].2 {
                        b'{' => d += 1,
                        b'}' => {
                            d -= 1;
                            if d == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    k += 1;
                }
            }
            k += 1;
            continue;
        }
        if let (at, Some(s), _) = &toks[k] {
            keep.push((*at, s.clone()));
        }
        k += 1;
    }
    keep
}
/// A text without what is filled in: the names there are no words ("{what} · to {to}").
fn without_holes(s: &str) -> String {
    s.split('{').enumerate().map(|(i, p)| if i == 0 { p } else { p.split_once('}').map_or(p, |x| x.1) }).collect()
}
/// Words that a search understands and descriptions for agents, beside the English they follow: "text words type caption 文字 标题".
fn search_words(s: &str) -> bool {
    const STOPS: [&str; 23] = [
        "the", "and", "of", "to", "is", "are", "or", "with", "for", "it", "in", "on", "by", "that", "this", "its", "an", "be", "as", "at",
        "from", "what", "you",
    ];
    let w: Vec<String> = without_holes(s).split(|c: char| !c.is_ascii_alphabetic()).map(str::to_lowercase).collect();
    let two = s.split(' ').take(2).collect::<Vec<_>>();
    (two.len() == 2 && two.iter().all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_lowercase())))
        || w.iter().filter(|x| STOPS.contains(&x.as_str())).count() >= 2
}
fn keyish(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.:/-".contains(&c))
        && (s.contains('.') || s.contains('_'))
}
fn letters(s: &str) -> bool {
    s.bytes().any(|c| c.is_ascii_alphabetic())
}
/// "{} is {}" as "{0} is {1}".
fn numbered(p: &str) -> String {
    let mut o = String::new();
    for (i, part) in p.split("{}").enumerate() {
        if i > 0 {
            o += &format!("{{{}}}", i - 1);
        }
        o += part;
    }
    o
}
/// Every English text of the sources beside its Chinese, with the file it stands in.
fn words() -> BTreeMap<(String, String), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = vec![];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if !matches!(p.file_name().and_then(|n| n.to_str()), Some("tests" | "examples" | "benches" | "bin" | "target")) {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") && p.file_name().is_some_and(|n| n != "tests.rs") {
                out.push(p);
            }
        }
    }
    walk(&root, &mut files);
    let mut out = BTreeMap::new();
    for f in files {
        let rel = f.strip_prefix(&root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        if (SKIP.iter().any(|s| rel.starts_with(s)) && !KEEP.contains(&rel.as_str())) || !rel.contains("/src/") {
            continue;
        }
        let src = std::fs::read_to_string(&f).unwrap_or_default();
        if !han(&src) {
            continue;
        }
        let l = literals(&src);
        for a in 1..l.len() {
            let s = &l[a].1;
            // (a name that stays: "ja", "日本語", "日本語")
            if !han(s) || s.starts_with("{\"") || search_words(s) || l.get(a + 1).is_some_and(|x| x.1 == *s) {
                continue;
            }
            let p = &l[a - 1].1;
            if l[a].0 - l[a - 1].0 > 600 || han(p) {
                continue;
            }
            let en = if p.is_empty() && a >= 2 && !han(&l[a - 2].1) && letters(&l[a - 2].1) {
                numbered(&l[a - 2].1)
            } else if a + 1 < l.len()
                && p.chars().all(|c| !c.is_uppercase())
                && l[a + 1].1 != *p
                && l[a + 1].1.to_lowercase() == p.to_lowercase()
            {
                l[a + 1].1.clone()
            } else if p.is_empty() || keyish(p) || !letters(p) {
                continue;
            } else {
                numbered(p)
            };
            out.entry((en, s.clone())).or_insert(rel.clone());
        }
    }
    out
}

// ------------------------------------------------------------------ of which language a text is
/// Characters that only Chinese writes (Japanese has 選, 設, 時, 間, 個 …).
const SIMPLIFIED: &str = "这选设时间个们没为从对处应该无开关显页线轨视频调键帧编辑删换转场输让动认识读进还过两样种现图层级闭";
fn kana(c: char) -> bool {
    ('\u{3040}'..='\u{30ff}').contains(&c)
}
fn hangul(c: char) -> bool {
    ('\u{ac00}'..='\u{d7af}').contains(&c) || ('\u{1100}'..='\u{11ff}').contains(&c) || ('\u{3130}'..='\u{318f}').contains(&c)
}
fn cjk(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}
/// Words of names of products, formats, platforms, colour spaces and makers, and units, that stay in every language.
const NAMES: &[&str] = &[
    "Advanced",
    "Alpha",
    "Apple",
    "Audio",
    "Avid",
    "Bilibili",
    "Canon",
    "Channels",
    "Cine",
    "Control",
    "DaVinci",
    "Douyin",
    "Exchange",
    "Fujifilm",
    "Gamut",
    "Log",
    "Lossless",
    "Nikon",
    "Picture",
    "Pounce",
    "Proxy",
    "Rec",
    "Shorts",
    "Sony",
    "SubStation",
    "Text",
    "Timed",
    "Units",
    "WeChat",
    "Web",
    "Weibo",
    "Wide",
    "Xiaohongshu",
    "Xor",
    "YouTube",
    "iCloud",
    "iTunes",
    "fps",
    "oct",
    "bit",
    "bits",
];
/// Words of English: what a name, a code (`key=value`, `color_md`), a unit or a placeholder is not.
fn english_words(s: &str) -> usize {
    let mut t = String::with_capacity(s.len());
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = (depth - 1).max(0),
            c if depth == 0 => t.push(c),
            _ => {}
        }
    }
    t.split_whitespace()
        .filter(|tok| !tok.contains(['=', '_']))
        .flat_map(|tok| tok.split(|c: char| !c.is_ascii_alphabetic()))
        .filter(|w| w.len() >= 3 && w.chars().skip(1).all(|c| c.is_ascii_lowercase()) && !NAMES.contains(w))
        .count()
}
const STOP: [(&str, &[&str]); 4] = [
    (
        "en",
        &[
            "the", "is", "of", "and", "to", "with", "for", "this", "that", "are", "not", "it", "by", "from", "can", "has", "have", "was",
            "will", "which", "there", "what", "when", "its", "be",
        ],
    ),
    (
        "es",
        &[
            "el", "la", "los", "las", "de", "del", "y", "que", "no", "se", "es", "un", "una", "por", "con", "para", "al", "lo", "su",
            "está", "hay", "o",
        ],
    ),
    (
        "fr",
        &[
            "le", "la", "les", "de", "des", "du", "et", "est", "un", "une", "se", "pour", "dans", "que", "qui", "pas", "ne", "sur", "avec",
            "au", "aux", "ce", "il", "n’est", "ou",
        ],
    ),
    (
        "de",
        &[
            "der", "die", "das", "den", "dem", "des", "und", "ist", "es", "nicht", "ein", "eine", "mit", "für", "auf", "im", "zu", "von",
            "sich", "wird", "kein", "keine", "oder",
        ],
    ),
];
/// Why a text is not of its language; None: it is.
fn wrong(l: Lang, en: &str, own: &str) -> Option<String> {
    let kept = own == en;
    match l {
        Lang::Ja | Lang::Ko if kept && english_words(en) > 0 => Some("left in English".into()),
        Lang::Ja if own.chars().any(hangul) => Some("Korean letters".into()),
        Lang::Ja if own.chars().any(|c| SIMPLIFIED.contains(c)) => Some("characters of Chinese".into()),
        Lang::Ja if !kept && !own.chars().any(|c| kana(c) || cjk(c)) && english_words(own) > 0 => Some("no Japanese in it".into()),
        Lang::Ko if own.chars().any(|c| kana(c) || cjk(c)) => Some("Japanese or Chinese characters".into()),
        Lang::Ko if !kept && !own.chars().any(hangul) && english_words(own) > 0 => Some("no Korean in it".into()),
        Lang::Es | Lang::Fr | Lang::De => {
            if own.chars().any(|c| kana(c) || cjk(c) || hangul(c)) {
                return Some("letters of Asia".into());
            }
            let words: Vec<String> = without_holes(own)
                .split(|c: char| !c.is_alphabetic() && c != '’')
                .filter(|w| !w.is_empty())
                .map(str::to_lowercase)
                .collect();
            if kept && english_words(en) >= 3 {
                return Some("left in English".into());
            }
            if words.len() < 4 {
                return None;
            }
            let score = |k: usize| words.iter().filter(|w| STOP[k].1.contains(&w.as_str())).count();
            let me = STOP.iter().position(|s| s.0 == l.code()).unwrap_or(0);
            let (best, most) = (0..4).map(|k| (k, score(k))).max_by_key(|x| x.1).unwrap_or((me, 0));
            (best != me && most > score(me) + 1).then(|| format!("reads as {}", STOP[best].0))
        }
        _ => None,
    }
}
/// `{0}`, `{name}`: what is filled in.
fn holes(s: &str) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        let Some(j) = rest[i..].find('}') else { break };
        let h = &rest[i..i + j + 1];
        if h.len() <= 12 && h[1..h.len() - 1].chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            *m.entry(h.to_string()).or_default() += 1;
        }
        rest = &rest[i + j + 1..];
    }
    m
}

/// The names of the model's tables as they are when the program runs: also those that a macro puts together (`concat!`), which no reading
/// of the sources sees.
fn tables() -> BTreeMap<(String, String), String> {
    use pn_model::schemas;
    let mut out = BTreeMap::new();
    let mut add = |en: &str, zh: &str, at: &str| {
        if en != zh && han(zh) {
            out.entry((en.to_string(), zh.to_string())).or_insert_with(|| at.to_string());
        }
    };
    let mut all: Vec<&pn_model::ParamSchema> = schemas::all_video_fx()
        .chain(schemas::AUDIO_FX.iter())
        .chain(schemas::all_transitions())
        .chain(schemas::all_generators())
        .collect();
    all.extend([
        schemas::clip_video(),
        schemas::clip_audio(),
        schemas::node(),
        schemas::track_audio(),
        schemas::title(),
        schemas::window(),
        schemas::output_sizing(),
    ]);
    all.extend(pn_model::comp_kinds::all().iter().filter_map(|k| pn_model::comp_kinds::kind(k)).map(|k| k.schema));
    for k in pn_model::comp_kinds::all().iter().filter_map(|k| pn_model::comp_kinds::kind(k)) {
        add(k.en, k.zh, "model: kinds of nodes");
    }
    for s in all {
        add(s.en, s.zh, "model: schemas");
        for d in s.defs {
            add(d.en, d.zh, "model: parameters");
        }
    }
    out
}
/// Every word that has its Chinese has its word in every language, of that language, with the places for what is filled in.
#[test]
fn every_word_in_every_language() {
    let mut all = words();
    for (k, at) in tables() {
        all.entry(k).or_insert(at);
    }
    assert!(all.len() > 9000, "{} words: the sources were not read", all.len());
    let mut bad: BTreeMap<Lang, Vec<String>> = BTreeMap::new();
    let mut counts = vec![];
    for l in LISTED {
        let mut missing = 0;
        for ((en, zh), at) in &all {
            let Some(own) = listed(l, en, zh) else {
                missing += 1;
                bad.entry(l).or_default().push(format!("missing ({at}): {en}"));
                continue;
            };
            if let Some(why) = wrong(l, en, own) {
                bad.entry(l).or_default().push(format!("{why} ({at}): {en} → {own}"));
            }
            if holes(en) != holes(own) {
                bad.entry(l).or_default().push(format!("placeholders ({at}): {en} → {own}"));
            }
        }
        counts.push(format!("{}: {} of {}", l.code(), all.len() - missing, all.len()));
    }
    let n: usize = bad.values().map(Vec::len).sum();
    let shown: Vec<String> = bad.iter().flat_map(|(l, v)| v.iter().take(400).map(move |x| format!("{}: {x}", l.code()))).collect();
    assert!(n == 0, "{n} ({}):\n{}", counts.join(", "), shown.join("\n"));
}
/// The test above sees a word that is missing, one of another language and one without its placeholders.
#[test]
fn the_guard_sees_what_is_wrong() {
    assert_eq!(
        wrong(Lang::De, "Remove the clip from the timeline", "Remove the clip from the timeline").as_deref(),
        Some("left in English")
    );
    assert_eq!(
        wrong(Lang::Fr, "The clip is not in the timeline", "Der Clip ist nicht in der Timeline und nicht im Projekt").as_deref(),
        Some("reads as de")
    );
    assert!(wrong(Lang::Ja, "Select all", "选择全部").is_some());
    assert!(wrong(Lang::Ko, "Select all", "すべてを選択").is_some());
    assert!(wrong(Lang::Ja, "Select all", "Select all").is_some());
    assert_eq!(wrong(Lang::De, "Timeline", "Timeline"), None);
    assert_eq!(wrong(Lang::Ja, "ProRes 422 HQ", "ProRes 422 HQ"), None);
    assert_eq!(wrong(Lang::Ja, "Select all", "すべてを選択"), None);
    assert_ne!(holes("{0} of {n}"), holes("{0} de"));
    // the reading of the sources: a table of three, a pattern without English of its own, a name after its Chinese, a test module
    let src = r#"const A: &[E] = &[("k.a", "Cut", "剪切"), ("{} is {}", "", "{0} 是 {1}")];
const B: L = lab("apricot", "杏", "Apricot");
#[cfg(test)]
mod tests { const C: &str = "Nope"; const D: &str = "不"; }"#;
    let l = literals(src);
    assert_eq!(
        l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(),
        ["k.a", "Cut", "剪切", "{} is {}", "", "{0} 是 {1}", "apricot", "杏", "Apricot"]
    );
}

/// The names of the parameters of one thing are told apart in every language where English and Chinese tell them apart.
#[test]
fn names_of_parameters_are_told_apart() {
    use pn_model::schemas;
    let mut all: Vec<&pn_model::ParamSchema> =
        schemas::all_video_fx().chain(schemas::AUDIO_FX.iter()).chain(schemas::all_transitions()).collect();
    all.extend([
        schemas::clip_video(),
        schemas::clip_audio(),
        schemas::node(),
        schemas::track_audio(),
        schemas::title(),
        schemas::window(),
    ]);
    let mut bad = BTreeSet::new();
    for l in LISTED {
        for s in &all {
            let mut by: BTreeMap<&str, (BTreeSet<&str>, BTreeSet<&str>)> = BTreeMap::new();
            for d in s.defs {
                let in_lang = |l| {
                    set_thread_lang(Some(l));
                    pn_views::params::param_name(d)
                };
                let names = by.entry(in_lang(l)).or_default();
                names.0.insert(in_lang(Lang::En));
                names.1.insert(in_lang(Lang::Zh));
            }
            bad.extend(
                by.into_iter()
                    .filter(|x| x.1.0.len() > 1 && x.1.1.len() > 1)
                    .map(|(own, x)| format!("{} {}: '{own}' is {:?}", l.code(), s.id, x.0)),
            );
        }
    }
    set_thread_lang(None);
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.into_iter().collect::<Vec<_>>().join("\n"));
}
/// The space bar and the preset of a job by their words; agents are told keys in English.
#[test]
fn keys_and_presets_have_their_words() {
    pn_views::strings::register();
    let space = Shortcut::parse("shift+space").unwrap();
    for (l, key, preset) in [
        (Lang::En, "⇧Space", "Preset"),
        (Lang::Zh, "⇧空格", "预设"),
        (Lang::Ja, "⇧スペース", "プリセット"),
        (Lang::De, "⇧Leertaste", "Vorgabe"),
    ] {
        set_thread_lang(Some(l));
        assert_eq!((space.label().as_str(), pn_views::params::title_of("job:0.preset", None).as_str()), (key, preset));
        assert_eq!(space.label_in(Lang::En), "⇧Space");
    }
    // one English, a thing here and a verb there
    set_thread_lang(Some(Lang::De));
    let split = pn_views::registry::CMDS.iter().find(|c| c.id == "cut.split").unwrap();
    let transition = pn_model::schemas::transition("split").unwrap();
    assert_eq!((split.name(), pn_ui::i18n::pick(transition.en, transition.zh)), ("Teilen", "Teilung"));
    assert_eq!((pn_ui::i18n::tr("nodes.group").text, pn_ui::i18n::tr("capture.go").text), ("Gruppe", "Aufnehmen"));
    // the page and the pace that are both "Quick" in English: the page bar says the page, short, as the palette means it
    assert_eq!((pn_ui::i18n::tr("page.cut").text, pn_ui::i18n::tr("assemble.quick").text), ("Schnell", "Zügig"));
    set_thread_lang(None);
}
/// A word that a list has for one place (`§key`) has its place: a text of the interface, or a command.
#[test]
fn words_for_one_place_have_their_place() {
    pn_views::strings::register();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/words");
    for l in LISTED {
        let t = std::fs::read_to_string(root.join(format!("{}.tsv", l.code()))).unwrap();
        for key in t.lines().filter_map(|x| x.strip_prefix('§')?.split('\t').next()) {
            let key: &'static str = key.to_string().leak();
            let there = pn_ui::i18n::other(key) != key || pn_views::registry::CMDS.iter().any(|c| c.id == key);
            assert!(there, "{}: §{key} is nowhere", l.code());
        }
    }
}
/// What macOS says of the application (why it asks for the microphone, what a file is) has its words in every language, and so has what macOS draws
/// for it: its panels and alerts take a language that Info.plist names.
#[test]
fn what_macos_says_is_in_every_language() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    let plist = read("tools/Info.plist");
    let strings = |after: &str| {
        plist.split(after).skip(1).filter_map(|x| x.trim_start().strip_prefix("<string>")?.split('<').next()).collect::<Vec<_>>()
    };
    let asks: Vec<&str> =
        plist.split("<key>").filter_map(|x| x.split("</key>").next()).filter(|k| k.ends_with("UsageDescription")).collect();
    assert!(asks.len() >= 6, "{asks:?}");
    // (a permission by its key, a kind of file by its English)
    let mut want: BTreeMap<&str, &str> = asks.iter().map(|k| (*k, strings(&format!("<key>{k}</key>"))[0])).collect();
    want.extend(["CFBundleTypeName", "UTTypeDescription"].iter().flat_map(|k| strings(&format!("<key>{k}</key>"))).map(|n| (n, n)));
    let spoken = plist.split("<key>CFBundleLocalizations</key>").nth(1).and_then(|x| x.split("</array>").next()).unwrap_or("");
    for l in Lang::ALL {
        let code = if l == Lang::Zh { "zh-Hans" } else { l.code() };
        assert!(spoken.contains(&format!("<string>{code}</string>")), "macOS does not know that Pounce speaks {code}");
        let t = read(&format!("assets/lproj/{code}.lproj/InfoPlist.strings"));
        let own: BTreeMap<&str, &str> = t.lines().filter_map(|x| x.strip_prefix('"')?.strip_suffix("\";")?.split_once("\" = \"")).collect();
        assert_eq!(own.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>(), "{code}");
        for (k, en) in &want {
            match l {
                Lang::En => assert_eq!(&own[k], en),
                Lang::Zh => assert!(han(own[k]), "{k}: {}", own[k]),
                l => assert!(own[k] != *en && wrong(l, en, own[k]).is_none(), "{code} {k}: {} {:?}", own[k], wrong(l, en, own[k])),
            }
        }
    }
    assert!(read("tools/bundle.sh").contains("cp -R assets/lproj/*.lproj \"$APP/Contents/Resources/\""), "they are not in the application");
}
/// Numbers that a person reads are written by `num!` (or `NumFmt`, `digits`), which give them the decimal comma of the language: `format!("{x:.1}")` alone
/// does not. What is no text for people, or is worked on before it is shown, stands here.
#[test]
fn numbers_for_people_follow_the_language() {
    const FILES: [&str; 6] = [
        "ui/src/core/audit.rs",
        "ui/src/shell/probe.rs",
        "ui/src/widgets/dock.rs",
        "views/src/objects.rs",
        "views/src/browser/previews.rs",
        "views/src/timeline/gfx.rs",
    ];
    const PLACES: [(&str, &str); 9] = [
        ("ui/src/core/value.rs", "{:.*}"),
        ("ui/src/widgets/curve.rs", "{:.4} {:.4}"),
        ("ui/src/widgets/sheet.rs", "{v:.6}"),
        ("views/src/palette.rs", "{v:.6}"),
        ("views/src/viewer/transport.rs", "{v:.2}"),
        ("views/src/bars.rs", "{f:.3}"),
        ("views/src/inspector/item.rs", "{f:.3}"),
        ("views/src/timeline/keyrows_paint.rs", "{:.*}"),
        // (the shape of a crop that a command is asked for)
        ("views/src/photo_frame.rs", "{now:.6}:1"),
    ];
    // ("{x:.1}", "{:+.2}", "{v:.digits$}", "{:.*}")
    let name = |n: &str| n.chars().all(|c| c.is_ascii_alphanumeric() || "_$*".contains(c));
    let decimals = |s: &str| {
        let mut holes = s.split('{').skip(1).filter_map(|h| h.split_once('}')?.0.split_once(':'));
        holes.any(|(x, f)| {
            name(x) && f.trim_start_matches('+').split_once('.').is_some_and(|(w, n)| name(w) && name(n) && !n.is_empty() && n != "0")
        })
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (mut bad, mut seen) = (vec![], 0);
    let mut dirs = vec![root.join("ui/src"), root.join("views/src")];
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            let rel = p.strip_prefix(&root).unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            if !rel.ends_with(".rs") || rel.ends_with("tests.rs") || FILES.contains(&rel.as_str()) {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            for (at, text) in literals(&src).into_iter().filter(|x| decimals(&x.1)) {
                let before = src[..at].trim_end();
                seen += 1;
                if !before.ends_with("num!(") && !before.ends_with("digits(format!(") && !PLACES.contains(&(&*rel, &*text)) {
                    bad.push(format!("{rel}:{}: {text}", src[..at].lines().count()));
                }
            }
        }
    }
    assert!(seen > 90, "{seen} numbers: the sources were not read");
    assert!(bad.is_empty(), "{} numbers with a decimal point in every language:\n{}", bad.len(), bad.join("\n"));
}

// ------------------------------------------------------------------ the language of the system and of Settings
#[test]
fn the_language_follows_the_system_and_settings() {
    use pn_views::prefs::{LANGUAGES, first_spoken, language_value};
    // the first language of the system that the interface has
    assert_eq!(first_spoken("(\n    \"it-IT\",\n    \"fr-CA\",\n    \"en-US\"\n)"), Lang::Fr);
    assert_eq!(first_spoken("(\n    \"ja-JP\"\n)"), Lang::Ja);
    assert_eq!(first_spoken("(\n    ko,\n    en\n)"), Lang::Ko);
    assert_eq!(first_spoken("(\n    \"zh-Hans-CN\",\n    \"de-DE\"\n)"), Lang::Zh);
    assert_eq!(first_spoken("(\n    \"it-IT\"\n)"), Lang::En);
    // every language can be chosen, by its own name; the values of the file stay what they were (0 the system, 1 Chinese, 2 English)
    let d = pn_views::prefs::find("language").unwrap();
    assert_eq!(d.choices.iter().map(|c| c.0).collect::<Vec<_>>(), ["system", "zh", "en", "ja", "ko", "es", "fr", "de"]);
    for (i, l) in LANGUAGES.iter().enumerate() {
        assert_eq!(l.map(|l| Lang::parse(d.choices[i].0) == Some(l)), l.map(|_| true));
        if let Some(l) = l {
            assert_eq!((language_value(*l) as usize, d.choices[i].1), (i, l.own_name()));
        }
    }
    assert_eq!((language_value(Lang::Zh), language_value(Lang::En)), (1, 2));
}

// ------------------------------------------------------------------ a window in every language
struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new(w: f32, h: f32) -> Rig {
        set_thread_lang(None);
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..3 {
            call(
                "place",
                json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}),
            );
        }
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.host.set_limit(Duration::from_secs(180));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// A call of the person, which the window answers.
    fn person(&mut self, tool: &'static str, args: Value) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = pn_base::sys::spawn("test.asks", pn_base::sys::Qos::UserInitiated, move || {
            let ctx = Ctx { actor: "person", ..Ctx::none() };
            let _ = tx.send(app.call(&ctx, tool, args).map(|o| o.json).map_err(|e| format!("{e:#}")));
        });
        let t = std::time::Instant::now();
        while !call.is_finished() {
            assert!(t.elapsed().as_secs() < 240, "no answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(1));
        }
        call.join().unwrap();
        self.settle();
        answer.recv().unwrap()
    }
}
/// Settings and agents choose a language; it is there in the next frame, in every word, without a restart; it is a setting of this Mac, not of the
/// project; numbers and dates follow it, what agents are told does not.
#[test]
fn a_language_is_chosen_and_seen_at_once() {
    let mut r = Rig::new(1728.0, 1117.0);
    let before = r.sh.s.f.rev;
    for (id, l, edit) in [
        ("ja", Lang::Ja, "編集"),
        ("ko", Lang::Ko, "편집"),
        ("es", Lang::Es, "Edición"),
        ("fr", Lang::Fr, "Montage"),
        ("de", Lang::De, "Schnitt"),
        ("en", Lang::En, "Edit"),
    ] {
        r.person("prefs", json!({"op": "set", "values": {"language": id}})).unwrap();
        assert_eq!(pn_ui::i18n::lang(), l);
        assert!(r.h.tree().nodes.iter().any(|n| n.label == edit), "{id}: no page called {edit}");
        // (a project that nobody named yet has no name of English)
        let none = pn_ui::i18n::tr("doc.untitled").text;
        let Rig { sh, h, .. } = &mut r;
        assert!(h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).iter().any(|t| t.text == none), "{id}: no project called {none}");
        // what an agent is told stays English
        let got = r.person("prefs", json!({"op": "get", "keys": ["language"]})).unwrap();
        assert!(got.to_string().contains(id), "{got}");
        let e = r.person("prefs", json!({"op": "set", "values": {"language": "klingon"}})).unwrap_err();
        assert!(e.contains("ja") && e.contains("de") && e.is_ascii(), "{e}");
    }
    assert_eq!(r.sh.s.f.rev, before, "the language is no change of the project");
}
/// A clip and a project that nobody named are called in the language that is shown. The project keeps its English names, also when their fields are
/// opened and left; what is typed is the name in every language.
#[test]
fn what_nobody_named_is_called_in_the_language() {
    let mut r = Rig::new(1728.0, 1117.0);
    set_thread_lang(Some(Lang::De));
    let clip = r.sh.s.seq().unwrap().video[0].clips[0].id;
    let stored = |r: &Rig| (r.sh.s.seq().unwrap().clip(clip).unwrap().name.to_string(), r.sh.s.app.engine.doc.snapshot().name.clone());
    // what is typed into the field of the name, which says `shown`
    let keys = |r: &mut Rig, o: pn_views::Obj, shown: &str, keys: &str| {
        r.sh.s.click(o, None);
        for _ in 0..3 {
            r.settle();
            for k in pn_views::inspector::grid::known(&mut r.h.ui) {
                r.h.ui.persist.set_bool(&format!("section/{k}"), k.contains("general"));
            }
        }
        r.settle();
        let field = r.h.tree().nodes.iter().find(|n| n.role == Role::Field && n.value == shown).map(|n| n.path.clone());
        let field = field.unwrap_or_else(|| panic!("no field with {shown}"));
        let Rig { sh, h, .. } = r;
        h.run(&format!("click {field}\n{keys}\nkey enter\nwait 0.1"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        r.settle();
    };
    let (was, rev) = (stored(&r), r.sh.s.app.engine.doc.revision());
    assert_eq!((was.0.as_str(), was.1.as_str()), ("Solid Colour", "Untitled"));
    keys(&mut r, pn_views::Obj::Clip(clip), "Volltonfarbe", "wait 0.1");
    keys(&mut r, pn_views::Obj::Project, "Ohne Titel", "wait 0.1");
    assert_eq!((stored(&r), r.sh.s.app.engine.doc.revision()), (was, rev), "the fields were left as they were");
    keys(&mut r, pn_views::Obj::Clip(clip), "Volltonfarbe", "key cmd+a\ntype Himmel");
    keys(&mut r, pn_views::Obj::Project, "Ohne Titel", "key cmd+a\ntype Film");
    assert_eq!(stored(&r), ("Himmel".into(), "Film".into()));
    set_thread_lang(None);
}
/// What is drawn of each page in the smallest main window, in every language: no text cut off, none over another, no text smaller than 10, and
/// nothing of English that has a word of its own in that language.
#[test]
fn every_language_fits_the_smallest_window() {
    let mut r = Rig::new(1180.0, 720.0);
    let all = words();
    let english: BTreeSet<&str> = all
        .keys()
        .filter(|(en, zh)| english_words(en) >= 2 && listed(Lang::De, en, zh).is_some_and(|own| own != en))
        .map(|(en, _)| en.as_str())
        .collect();
    let mut bad = BTreeSet::new();
    let first = r.sh.s.seq().unwrap().video[0].clips[0].id;
    // nothing chosen, a clip chosen (its parameters), each panel that the page can show or hide, the settings
    const PANELS: [&str; 14] = [
        "panel.browser",
        "panel.inspector",
        "panel.timeline",
        "panel.nodes",
        "panel.scopes",
        "panel.keyframes",
        "panel.mixer",
        "panel.queue",
        "panel.history",
        "panel.loudness",
        "panel.meters",
        "panel.assemble",
        "panel.extensions",
        "panel.assistant",
    ];
    let states = pn_views::PAGES.into_iter().flat_map(|p| [(p, 0), (p, 1)].into_iter().chain((0..PANELS.len()).map(move |k| (p, 3 + k))));
    for (page, state) in states.chain([(Page::Edit, 2)]) {
        r.sh.s.page = page;
        match state {
            0 => r.h.ui.run("selection.none"),
            1 => r.sh.s.click(pn_views::Obj::Clip(first), None),
            2 => r.h.ui.run("app.settings"),
            k => {
                r.settle();
                // (one that cannot be shown here says why: nothing to measure)
                if r.h.ui.cmds.reason(PANELS[k - 3]).is_some() {
                    continue;
                }
                r.h.ui.run(PANELS[k - 3])
            }
        }
        r.settle();
        let page = format!(
            "{page:?} {}",
            match state {
                0 => "",
                1 => "with a clip",
                2 => "with the settings",
                k => PANELS[k - 3],
            }
        );
        let Rig { sh, h, .. } = &mut r;
        // (with a panel shown or hidden some panels overlap in every language, English too: that is the layout's, and is compared below)
        let audit = if state < 3 { h.consistency_audit(&mut |ui: &mut Ui| sh.ui(ui)) } else { vec![] };
        for v in audit {
            // (which tabs stand in a row and which in its menu follows the width of their names: G-16 is not asked here)
            if ["1.1.9", "2.15"].contains(&v.rule) {
                bad.insert(format!("{page}: {v}"));
            }
        }
        // what English shows whole
        set_thread_lang(Some(Lang::En));
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
        // (a place is where its text begins: the layout is the same in every language)
        let at = |t: &pn_ui::core::audit::Drawn| (t.rect.x.round() as i32, t.rect.y.round() as i32);
        let runs: Vec<pn_ui::core::audit::Drawn> =
            h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().filter(|t| t.visible.w > 1.0).collect();
        let whole: BTreeMap<(i32, i32), String> = runs.iter().filter(|t| !t.text.ends_with('…')).map(|t| (at(t), t.text.clone())).collect();
        let places: BTreeMap<(i32, i32), pn_base::Rect> = runs.iter().map(|t| (at(t), t.visible)).collect();
        let meet = |a: pn_base::Rect, b: pn_base::Rect| {
            let x = a.intersect(&b);
            x.w > 2.0 && x.h > 2.0
        };
        for l in LISTED {
            set_thread_lang(Some(l));
            h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
            let drawn = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui));
            for t in drawn.iter().filter(|t| t.visible.w > 1.0) {
                let text = t.text.trim();
                if english.contains(text) {
                    bad.insert(format!("{page} {}: '{text}' in English", l.code()));
                }
                // a word shortened with dots where its English is shown whole
                if let (true, Some(en)) = (text.ends_with('…'), whole.get(&at(t))) {
                    bad.insert(format!("{page} {}: '{text}' where English has '{en}'", l.code()));
                }
                // a word over another of its row, where their English do not meet
                for u in drawn.iter().filter(|u| u.visible.w > 1.0 && (u.rect.y - t.rect.y).abs() < 1.0 && u.rect.x > t.rect.x) {
                    if let (true, Some(a), Some(b)) = (meet(t.visible, u.visible), places.get(&at(t)), places.get(&at(u))) {
                        if !meet(*a, *b) {
                            bad.insert(format!("{page} {}: '{text}' runs into '{}'", l.code(), u.text.trim()));
                        }
                    }
                }
            }
        }
        set_thread_lang(None);
        // (the panel as it was)
        if state >= 3 {
            r.h.ui.run(PANELS[state - 3]);
            r.settle();
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(80).cloned().collect::<Vec<_>>().join("\n"));
}
